#!/usr/bin/env python3
"""Paired live-index rebuild benchmark on stable, existing Linux directories.
Read-only; no cache writes or file mutations. Run from project root.
"""
import argparse
import json
from pathlib import Path
import queue
import statistics
import subprocess
import threading
import time

KEYS = ('added', 'removed', 'modified', 'type_changed', 'unchanged')

def counts(d):
    return tuple(d[k] for k in KEYS)

def read_hwm(pid):
    for line in Path(f'/proc/{pid}/status').read_text().splitlines():
        if line.startswith('VmHWM:'):
            return int(line.split()[1]) / 1024
    raise RuntimeError('VmHWM unavailable')

def session(exe, args, expected):
    cmd = [str(exe), str(args.left), str(args.right), '--summary', '--json',
           '--threads', str(args.threads), '--watch', '--watch-paths',
           '--reconcile-seconds', str(args.interval), '--watch-batch-ms', '2']
    q = queue.Queue()
    start = time.perf_counter()
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, text=True, bufsize=1)
    def reader():
        try:
            for line in proc.stdout:
                q.put((time.perf_counter(), json.loads(line)))
        except Exception as e:
            q.put((time.perf_counter(), e))
        finally:
            q.put((time.perf_counter(), None))
    t = threading.Thread(target=reader, daemon=True)
    t.start()
    try:
        first = None
        rebuilds = []
        hwm = 0.0
        generation = 0
        while len(rebuilds) < args.periodic:
            try:
                stamp, report = q.get(timeout=args.timeout)
            except queue.Empty:
                raise TimeoutError('timed out waiting for live report') from None
            if report is None:
                raise RuntimeError(f'watcher exited: {proc.poll()}')
            if isinstance(report, Exception):
                raise report
            if report['generation'] <= generation:
                raise AssertionError('generation not increasing')
            generation = report['generation']
            if counts(report) != expected:
                raise AssertionError(f'counts changed or engine mismatch: {report}')
            if report.get('indexed_paths') != sum(expected):
                raise AssertionError(f'indexed path count mismatch: {report}')
            hwm = max(hwm, read_hwm(proc.pid))
            reason = report['reason']
            if first is None and reason == 'initial':
                first = (stamp - start) * 1000
            elif first is not None and reason == 'periodic':
                rebuilds.append(report['refresh_ms'])
            else:
                raise RuntimeError(f'unexpected {reason!r}; keep both directories idle and retry')
        return first, statistics.median(rebuilds), hwm
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill(); proc.wait()
        t.join(timeout=2)

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--old', type=Path, required=True)
    ap.add_argument('--new', type=Path, default=Path('target/release/diffzero'))
    ap.add_argument('--left', type=Path, required=True)
    ap.add_argument('--right', type=Path, required=True)
    ap.add_argument('--runs', type=int, default=5)
    ap.add_argument('--periodic', type=int, default=2)
    ap.add_argument('--interval', type=int, default=2)
    ap.add_argument('--threads', type=int, default=4)
    ap.add_argument('--timeout', type=float, default=60)
    args = ap.parse_args()
    if min(args.runs, args.periodic, args.interval, args.threads, args.timeout) <= 0 or args.interval > 86400:
        ap.error('invalid arguments')
    args.old, args.new, args.left, args.right = [p.resolve(strict=True) for p in (args.old, args.new, args.left, args.right)]
    if not args.left.is_dir() or not args.right.is_dir() or args.left == args.right or args.left in args.right.parents or args.right in args.left.parents:
        ap.error('roots must be distinct, non-overlapping directories')
    exact = subprocess.run([str(args.old), str(args.left), str(args.right), '--summary', '--stream-summary', '--json', '--threads', str(args.threads)], capture_output=True, text=True, timeout=args.timeout)
    if exact.returncode not in (0, 1):
        raise RuntimeError(exact.stderr)
    expected = counts(json.loads(exact.stdout))
    print(f'Expected counts: {dict(zip(KEYS, expected))}; {sum(expected)} indexed paths', flush=True)
    pairs = []
    for i in range(args.runs):
        if i % 2 == 0:
            old = session(args.old, args, expected); new = session(args.new, args, expected)
        else:
            new = session(args.new, args, expected); old = session(args.old, args, expected)
        pairs.append((old, new))
        print(f'trial {i+1:2d}: startup {old[0]:8.2f} -> {new[0]:8.2f} ms | periodic {old[1]:8.2f} -> {new[1]:8.2f} ms | HWM {old[2]:.2f} -> {new[2]:.2f} MiB', flush=True)
    for j, label in enumerate(('Startup wall time (ms)', 'Periodic internal time (ms)', 'Peak resident memory (MiB)')):
        old = [p[0][j] for p in pairs]; new = [p[1][j] for p in pairs]
        print(f'{label}: old median {statistics.median(old):.2f}; new median {statistics.median(new):.2f}; median paired old/new {statistics.median(a/b for a,b in zip(old,new)):.2f}x')
    print('Counts validated at startup and every periodic report. Warmed, stable roots; not a cold-cache or mutation benchmark.')

if __name__ == '__main__':
    main()

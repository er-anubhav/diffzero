#!/usr/bin/env python3
"""Linux-only event-to-report latency, with independent exact-summary validation."""
import argparse
import json
import os
from pathlib import Path
import queue
import statistics
import subprocess
import tempfile
import threading
import time

KEYS = ('added', 'removed', 'modified', 'type_changed', 'unchanged')

def counts(d):
    return tuple(d[k] for k in KEYS)

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--files', type=int, default=10000)
    ap.add_argument('--runs', type=int, default=20)
    ap.add_argument('--threads', type=int, default=4)
    ap.add_argument('--batch-ms', type=int, default=15)
    ap.add_argument('--workdir', type=Path)
    ap.add_argument('--exe', type=Path, default=Path('target/release/diffzero'))
    args = ap.parse_args()
    if min(args.files, args.runs, args.threads) < 1:
        ap.error('positive files, runs and threads required')
    if not 0 <= args.batch_ms <= 1000: ap.error('batch-ms must be 0..1000')
    exe = args.exe.resolve()
    with tempfile.TemporaryDirectory(prefix='diffzero-watch-', dir=args.workdir) as td:
        a, b = Path(td)/'left', Path(td)/'right'
        a.mkdir(); b.mkdir()
        for i in range(args.files):
            name = f'{i:08d}.bin'
            for p in (a,b): (p/name).write_bytes(b'A'*1024)
        cmd = [str(exe), str(a), str(b), '--summary', '--json', '--threads', str(args.threads)]
        def exact():
            start = time.perf_counter()
            r = subprocess.run(cmd+['--stream-summary'], capture_output=True, check=False)
            elapsed = (time.perf_counter()-start)*1000
            if r.returncode not in (0,1): raise RuntimeError(r.stderr.decode(errors='replace'))
            return counts(json.loads(r.stdout)), elapsed
        start = time.perf_counter()
        proc = subprocess.Popen(cmd+['--watch','--reconcile-seconds','3600','--watch-batch-ms',str(args.batch_ms)], stdout=subprocess.PIPE, text=True, bufsize=1)
        q = queue.Queue()
        def reader():
            try:
                for line in proc.stdout: q.put(json.loads(line))
            except Exception as exc: q.put(exc)
            finally: q.put(None)
        threading.Thread(target=reader, daemon=True).start()
        def receive(expected):
            deadline = time.monotonic()+20
            while True:
                item = q.get(timeout=max(0.001,deadline-time.monotonic()))
                if item is None: raise RuntimeError('watch process exited')
                if isinstance(item, Exception): raise item
                if counts(item)==expected: return item
                if time.monotonic()>=deadline: raise TimeoutError('expected counts not received')
        try:
            first = receive((0,0,0,0,args.files))
            print(f'Initial setup and scan: {(time.perf_counter()-start)*1000:.2f} ms; {first["indexed_branches"]} branches', flush=True)
            latencies, full = [], []
            p = b/'00000000.bin'
            for i in range(args.runs):
                changed = i%2==0
                expected = (0,0,int(changed),0,args.files-int(changed))
                start = time.perf_counter()
                p.write_bytes((b'B' if changed else b'A')*1024)
                update = receive(expected)
                latency = (time.perf_counter()-start)*1000
                verified, elapsed = exact()
                if verified != expected: raise AssertionError((verified, expected))
                latencies.append(latency); full.append(elapsed)
                print(f'trial {i+1:2d}: event-to-report {latency:8.2f} ms | exact one-shot {elapsed:8.2f} ms | {update["refreshed_branches"]} refreshed', flush=True)
            print(f'Median event-to-report: {statistics.median(latencies):.2f} ms; exact one-shot: {statistics.median(full):.2f} ms')
            print('Includes event batching and IPC; live session setup excluded from incremental latency. Counts validated after each edit.')
        finally:
            proc.terminate()
            try: proc.wait(timeout=5)
            except subprocess.TimeoutExpired: proc.kill(); proc.wait()
if __name__=='__main__': main()

#!/usr/bin/env python3
"""Paired A/B comparison of DiffZero engines on the same stable directory trees."""
import argparse
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import tempfile
import time

COUNTS = ('added', 'removed', 'modified', 'type_changed', 'unchanged',
          'cache_hits', 'checked_file_pairs', 'bytes_read')


def measure(binary, left, right, threads, cache=None, stream=False, binary_cache=False):
    cmd = [str(binary), str(left), str(right), '--summary', '--json', '--threads', str(threads)]
    if stream:
        cmd.append("--stream-summary")
    if cache is not None:
        cmd += ['--cache', str(cache)]
    if binary_cache:
        cmd.append('--binary-cache')
    start = time.perf_counter_ns()
    p = subprocess.run(cmd, capture_output=True)
    elapsed = (time.perf_counter_ns() - start) / 1e6
    if p.returncode not in (0, 1):
        raise RuntimeError(f'{binary}: exit {p.returncode}: {p.stderr.decode(errors="replace")}')
    r = json.loads(p.stdout)
    expected = int(any(r[k] for k in COUNTS[:4]))
    if p.returncode != expected or r['changes'] or not r['summary_only']:
        raise RuntimeError('unexpected report or exit status')
    return elapsed, r


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--old', type=Path, required=True)
    ap.add_argument('--new', type=Path, default=Path('target/release/diffzero'))
    ap.add_argument('--left', type=Path)
    ap.add_argument('--right', type=Path)
    ap.add_argument('--files', type=int, default=10000, help='files per synthetic tree')
    ap.add_argument('--kib', type=int, default=4)
    ap.add_argument('--overlap', type=int, default=100, help='percent of matching synthetic paths')
    ap.add_argument("--branches", type=int, default=1, help="number of synthetic top-level directories; 1 keeps flat layout")
    ap.add_argument('--threads', type=int, default=4)
    ap.add_argument('--runs', type=int, default=10)
    ap.add_argument("--stream", action="store_true", help="use experimental streaming summary on new binary only")
    ap.add_argument('--binary-cache', action='store_true', help='binary cache for new executable only')
    ap.add_argument('--cached', action='store_true', help='prime separate caches and compare repeated runs')
    ap.add_argument('--workdir', type=Path, help='existing directory outside real trees for temporary data/cache')
    a = ap.parse_args()
    if a.binary_cache and not a.cached:
        ap.error("--binary-cache requires --cached")
    if a.stream and a.cached:
        ap.error("--stream is incompatible with --cached")
    if (a.left is None) != (a.right is None):
        ap.error('--left and --right must be supplied together')
    if min(a.files, a.kib, a.threads, a.runs, a.branches) < 1 or not 0 <= a.overlap <= 100:
        ap.error('positive files, kib, threads, runs and overlap in 0..100 required')
    if not a.old.is_file() or not a.new.is_file():
        ap.error('build both release binaries first')
    bins = {'old': a.old.resolve(), 'new': a.new.resolve()}
    with tempfile.TemporaryDirectory(prefix='diffzero-ab-', dir=a.workdir) as tmp:
        root = Path(tmp).resolve()
        if a.left is None:
            left, right = root/'left', root/'right'
            left.mkdir(); right.mkdir()
            size = a.kib*1024
            if shutil.disk_usage(root).free < 2*a.files*size + 64*1024**2:
                ap.error('insufficient free space for the synthetic dataset')
            shared = a.files*a.overlap//100
            def path(base, index):
                if a.branches > 1:
                    base = base / f'branch-{index % a.branches:04}'
                    base.mkdir(exist_ok=True)
                return base / f'{index:08}.bin'
            for i in range(a.files):
                data = os.urandom(size)
                path(left, i).write_bytes(data)
                path(right, i if i < shared else i+a.files).write_bytes(data)
            print(f'{a.files} files/tree, {size} bytes/file, {shared} shared paths')
        else:
            left, right = a.left.resolve(strict=True), a.right.resolve(strict=True)
            if not left.is_dir() or not right.is_dir():
                ap.error('both real paths must be directories')
            if root.is_relative_to(left) or root.is_relative_to(right):
                ap.error('temporary directory must be outside both compared trees')
            print('Using existing directory trees; keep them stable during all runs.')
        caches = {k: root/f'{k}.bin' if a.cached and a.binary_cache and k == 'new' else root/f'{k}.json' if a.cached else None for k in bins}
        # Warm the same dataset and independently prime both caches; exclude priming.
        for k, binary in bins.items():
            measure(binary, left, right, a.threads, caches[k], a.stream and k == "new", a.binary_cache and k == "new")
        times = {k: [] for k in bins}
        phases = {k: {} for k in bins}
        ratios = []
        reference = None
        rng = random.Random(42)
        # Randomize the starting order in each two-trial block; balance positions.
        for i in range(a.runs):
            if i % 2 == 0:
                order = list(bins); rng.shuffle(order)
            else:
                order.reverse()
            trial = {}
            for k in order:
                t, report = measure(bins[k], left, right, a.threads, caches[k], a.stream and k == "new", a.binary_cache and k == "new")
                counts = tuple(report[x] for x in COUNTS)
                if reference is None:
                    reference = counts
                if counts != reference:
                    raise RuntimeError(f'reports disagree or trees changed: {counts} != {reference}')
                trial[k] = t
                times[k].append(t)
                for phase, ms in report.get('phase_ms', {}).items():
                    phases[k].setdefault(phase, []).append(ms)
            ratios.append(trial['old']/trial['new'])
            print(f"trial {i+1:2}: old {trial['old']:9.2f} ms | new {trial['new']:9.2f} ms | {ratios[-1]:.2f}x", flush=True)
        if a.stream:
            print("New engine: experimental streaming summary")
        print(f'\nMode: {"cached" if a.cached else "full"}; {a.threads} threads; {a.runs} paired trials')
        for k, ts in times.items():
            print(f'{k}: median {statistics.median(ts):.2f} ms; range {min(ts):.2f}–{max(ts):.2f} ms')
        print(f'Median paired old/new speedup: {statistics.median(ratios):.2f}x')
        print('Validated counters:', dict(zip(COUNTS, reference)))
        for k, timings in phases.items():
            print(f'{k} phase medians (internal ms, excludes output):')
            for phase, ts in timings.items():
                print(f'  {phase:12} {statistics.median(ts):9.2f}')
        if a.cached:
            for k, path in caches.items():
                print(f'{k} cache size: {path.stat().st_size:,} bytes' if path.exists() else f'{k}: no cache file')
        print('Same dataset, warmed as much as possible; not a cold-cache benchmark.')


if __name__ == '__main__':
    main()

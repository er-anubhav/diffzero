#!/usr/bin/env python3
"""Compare end-to-end warm-process timings; Linux GNU diff required."""
import argparse
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import tempfile
import time


def timed(cmd, expected, parse=False):
    start = time.perf_counter()
    p = subprocess.run(cmd, capture_output=True, text=True)
    elapsed = time.perf_counter() - start
    if p.returncode != expected:
        raise RuntimeError(f"Expected {expected}, got {p.returncode}: {p.stderr}\n{p.stdout}")
    return elapsed, json.loads(p.stdout) if parse else p.stdout


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--binary', default='target/release/diffzero')
    ap.add_argument('--files', type=int, default=256)
    sizes = ap.add_mutually_exclusive_group()
    sizes.add_argument('--mib', type=int)
    sizes.add_argument('--kib', type=int)
    ap.add_argument('--edit-position', choices=['first', 'middle', 'last'], default='first')
    ap.add_argument('--runs', type=int, default=5)
    ap.add_argument('--workdir', type=Path, default=None, help='existing directory for temporary dataset')
    args = ap.parse_args()
    size = args.kib * 1024 if args.kib is not None else (args.mib if args.mib is not None else 4) * 1024**2
    if min(args.files, size, args.runs) < 1:
        ap.error('files, mib and runs must be positive')
    binary = str(Path(args.binary).resolve())
    diff = shutil.which('diff')
    if not diff or not Path(binary).is_file():
        ap.error('build the release binary first and install GNU diffutils')
    with tempfile.TemporaryDirectory(prefix='diffzero-bench-', dir=args.workdir) as temp:
        root = Path(temp)
        a, b, cache = root/'left', root/'right', root/'cache.json'
        a.mkdir(); b.mkdir()
        free = shutil.disk_usage(root).free
        if free < args.files * size * 2 + 64 * 1024**2:
            ap.error('not enough free disk space for the benchmark')
        print(f'{args.files} files/tree × {size} bytes = {2*args.files*size/1024**2:g} MiB total; edit={args.edit_position}', flush=True)
        for i in range(args.files):
            payload = os.urandom(size)
            (a/f'{i:06}.bin').write_bytes(payload)
            (b/f'{i:06}.bin').write_bytes(payload)
        base = [binary, str(a), str(b), '--json']
        full = base
        refresh = base + ['--cache', str(cache), '--verify']
        offset = {'first': 0, 'middle': size//2, 'last': size-1}[args.edit_position]
        warm = base + ['--cache', str(cache)]
        baseline = [diff, '-qr', '--no-dereference', str(a), str(b)]
        initial, first = timed(refresh, 0, True)
        assert first['cache_hits'] == 0 and first['unchanged'] == args.files
        # Warm both applications/filesystem before measurement, no drop_caches/root required.
        timed(baseline, 0); timed(warm, 0, True)
        for scenario in ['unchanged', 'one fresh same-size edit per trial']:
            expect = int(scenario != 'unchanged')
            timings = {k: [] for k in ['GNU diff', 'DiffZero full', 'DiffZero cached', 'DiffZero refresh']}
            for i in range(args.runs):
                # Flip a byte in the SAME file before each sparse-edit trial;
                # alternate distinct bytes that never equal the original.
                if expect:
                    file = b/'000000.bin'
                    original = (a/'000000.bin').open('rb')
                    with original:
                        original.seek(offset)
                        byte = original.read(1)[0]
                    with file.open('r+b') as f:
                        f.seek(offset)
                        f.write(bytes([(byte + 1 + i % 2) % 256])); f.flush(); os.fsync(f.fileno())
                # Cached comparison must run before explicit cache refresh.
                # Rotate baseline position to reduce ordering bias.
                if i % 2 == 0:
                    d, _ = timed(baseline, expect); timings['GNU diff'].append(d)
                t, cached = timed(warm, expect, True); timings['DiffZero cached'].append(t)
                t, verified = timed(full, expect, True); timings['DiffZero full'].append(t)
                t, refreshed = timed(refresh, expect, True); timings['DiffZero refresh'].append(t)
                assert refreshed['changes'] == verified['changes']
                if i % 2 != 0:
                    d, _ = timed(baseline, expect); timings['GNU diff'].append(d)
                assert cached['changes'] == verified['changes']
                assert cached['modified'] == expect
                assert cached['cache_hits'] == args.files - expect
                if expect:
                    assert cached['changes'] == [{'path': '000000.bin', 'status': 'modified'}]
            med = {k: statistics.median(v) for k, v in timings.items()}
            print(f'\n{scenario}: median of {args.runs} runs')
            for k, v in med.items():
                print(f'  {k:20} {v*1000:10.2f} ms')
            print(f"  GNU diff / full: {med['GNU diff']/med['DiffZero full']:.2f}x")
            print(f"  GNU diff / cached: {med['GNU diff']/med['DiffZero cached']:.2f}x")
            print(f"  DiffZero full / cached: {med['DiffZero full']/med['DiffZero cached']:.2f}x")
        print(f'\nInitial verified scan (after data generation): {initial:.3f} s')
        print('Results apply only to this hardware, workload and cache state.')

if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""Compare all three exact desktop strategies; stable roots, warmed caches, rotated order."""
import argparse
import itertools
import json
from pathlib import Path
import statistics
import subprocess
import time

KEYS = ('added', 'removed', 'modified', 'type_changed', 'unchanged')
MODES = {'files': [], 'summary': ['--summary'], 'stream': ['--summary', '--stream-summary']}

def run(engine, left, right, threads, exclusions, mode):
    args = [str(engine), str(left), str(right), '--json', '--threads', str(threads), *MODES[mode], *(f"--exclude-name={name}" for name in exclusions)]
    start = time.perf_counter_ns()
    result = subprocess.run(args, capture_output=True)
    ms = (time.perf_counter_ns() - start) / 1e6
    if result.returncode not in (0, 1):
        raise RuntimeError(result.stderr.decode(errors='replace'))
    report = json.loads(result.stdout)
    if report.get('excluded_names', []) != exclusions:
        raise RuntimeError('Engine did not confirm the requested exclusion rules')
    counts = tuple(report[k] for k in KEYS)
    if report['summary_only'] != (mode != 'files') or result.returncode != int(any(counts[:4])):
        raise RuntimeError('Invalid mode or exit status')
    if len(report['changes']) != (sum(counts[:4]) if mode == 'files' else 0):
        raise RuntimeError('Wrong result length')
    return ms, len(result.stdout), counts, report['elapsed_ms'], report['phase_ms']

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--engine', type=Path, default=Path('target/release/diffzero'))
    p.add_argument('--left', type=Path, required=True)
    p.add_argument('--right', type=Path, required=True)
    p.add_argument('--threads', type=int, default=4)
    p.add_argument('--runs', type=int, default=6)
    p.add_argument('--exclude-name', action='append', default=[], help='Exact entry name, repeatable')
    a = p.parse_args()
    if a.runs < 1 or a.threads < 1:
        p.error('runs and threads must be positive')
    roots = a.engine.resolve(strict=True), a.left.resolve(strict=True), a.right.resolve(strict=True), a.threads, a.exclude_name
    print('Keep both roots stable; warm-up all modes, rotate order. Not a cold-cache benchmark.')
    print('Excluded names:', a.exclude_name)
    baseline = run(*roots, 'files')[2]
    for mode in ('summary', 'stream'):
        if run(*roots, mode)[2] != baseline:
            raise RuntimeError('Warm-up counts differ')
    samples = {mode: [] for mode in MODES}
    orders = list(itertools.permutations(MODES))
    for i in range(a.runs):
        pair = {}
        for mode in orders[i % len(orders)]:
            pair[mode] = run(*roots, mode)
            if pair[mode][2] != baseline:
                raise RuntimeError('Roots changed or engine modes disagree')
            samples[mode].append(pair[mode])
        print(f'Trial {i+1}: ' + ' | '.join(f'{mode} {pair[mode][0]:.2f} ms' for mode in MODES))
    for mode in MODES:
        rows = samples[mode]
        print(f'{mode}: wall median {statistics.median(x[0] for x in rows):.2f} ms; range {min(x[0] for x in rows):.2f}–{max(x[0] for x in rows):.2f} ms; JSON {rows[0][1]:,} bytes')
        print('  median engine phases (ms): ' + ', '.join(f'{key}={statistics.median(x[4][key] for x in rows):.2f}' for key in rows[0][4]))
    for mode in ('summary','stream'):
        print(f'Paired file-list/{mode} median: {statistics.median(x[0]/y[0] for x,y in zip(samples["files"],samples[mode])):.2f}x')
    print('Validated counts:', dict(zip(KEYS, baseline)))
    print('CLI wall time includes JSON output; excludes Python parsing, GUI filtering and rendering.')

if __name__ == '__main__':
    main()

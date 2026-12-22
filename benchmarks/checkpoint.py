#!/usr/bin/env python3
"""Paired exact vs checkpoint restart on disposable matched file trees."""
import argparse
import json
import os
from pathlib import Path
import re
import signal
import statistics
import subprocess
import tempfile
import time

KEYS = ('added', 'removed', 'modified', 'type_changed', 'unchanged')

def counts(report):
    return tuple(report[k] for k in KEYS)

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--exe', type=Path, default=Path('target/release/diffzero'))
    p.add_argument('--files', type=int, default=256)
    p.add_argument('--mib', type=int, default=4)
    p.add_argument('--runs', type=int, default=5)
    args = p.parse_args()
    if min(args.files, args.mib, args.runs) < 1 or args.files < 2:
        p.error('need at least two files and positive size/runs')
    exe = str(args.exe.resolve(strict=True))
    with tempfile.TemporaryDirectory(prefix='od-cp-') as d:
        root = Path(d)
        a, b, exact_session, cp_session = [root / n for n in ('a', 'b', 'exact', 'checkpoint')]
        for side in (a, b): side.mkdir()
        payload = os.urandom(args.mib * 1024 * 1024)
        for i in range(args.files):
            for side in (a, b): (side / f'{i:08d}').write_bytes(payload)
        base = [exe, str(a), str(b), '--summary', '--json', '--threads', '4']
        def exact_counts():
            result = subprocess.run(base, capture_output=True, text=True, timeout=120)
            assert result.returncode in (0, 1), result.stderr
            return counts(json.loads(result.stdout))
        def run(session, cached, resume):
            command = base + ['--watch', '--watch-paths', '--watch-batch-ms', '2', '--reconcile-seconds', '3600', '--session-dir', str(session)]
            if cached: command += ['--session-checkpoint']
            if resume: command += ['--session-resume']
            with tempfile.TemporaryFile(mode='w+') as log:
                start = time.perf_counter()
                proc = subprocess.Popen(command, stdout=log, stderr=log)
                try:
                    deadline = time.monotonic() + 120
                    while time.monotonic() < deadline:
                        if proc.poll() is not None:
                            log.seek(0); raise RuntimeError(log.read())
                        if (session / 'status.sock').exists():
                            q = subprocess.run([exe, '--session-status', str(session)], capture_output=True, text=True, timeout=4)
                            if q.returncode == 0:
                                value = json.loads(q.stdout)
                                assert value['server_pid'] == proc.pid
                                assert value['freshness'] == 'ready'
                                assert value['startup_verification'] == ('metadata_validated_checkpoint' if cached else 'exact')
                                elapsed = (time.perf_counter() - start) * 1000
                                report = value['last_report']
                                break
                        time.sleep(.002)
                    else: raise TimeoutError('session did not become ready')
                finally:
                    if proc.poll() is None:
                        proc.send_signal(signal.SIGINT)
                        try: proc.wait(timeout=5)
                        except subprocess.TimeoutExpired: proc.kill(); proc.wait(); raise
                log.seek(0); output = log.read()
            m = re.search(r'checkpoint hits=(\d+) verified=(\d+) bytes_read=(\d+)', output)
            if cached: assert m, output
            return elapsed, report, tuple(map(int, m.groups())) if m else None
        _, initial, first = run(cp_session, True, False)
        assert first[:2] == (0, args.files), first
        assert counts(initial) == exact_counts()
        _, initial, _ = run(exact_session, False, False)
        assert counts(initial) == exact_counts()
        old, new = [], []
        for i in range(args.runs):
            # Edit the last byte while stopped, restore mtime to exercise ctime validation.
            target = b / f'{i % args.files:08d}'
            stat = target.stat()
            time.sleep(.01)
            with target.open('r+b') as f:
                f.seek(-1, os.SEEK_END); val = f.read(1); f.seek(-1, os.SEEK_END); f.write(bytes([val[0] ^ 1]))
            os.utime(target, ns=(stat.st_atime_ns, stat.st_mtime_ns))
            results = {}
            for cached in ([False, True] if i % 2 == 0 else [True, False]):
                results[cached] = run(cp_session if cached else exact_session, cached, True)
            expected = exact_counts()
            assert counts(results[False][1]) == counts(results[True][1]) == expected
            hits, verified, bytes_read = results[True][2]
            assert (hits, verified) == (args.files - 1, 1), results[True]
            old.append(results[False][0]); new.append(results[True][0])
            print(f'trial {i+1}: exact {old[-1]:.2f} ms | checkpoint {new[-1]:.2f} ms | hits {hits} | verified {verified} | bytes {bytes_read} | PASS', flush=True)
        print(f'Median restart wall time: exact {statistics.median(old):.2f} ms; checkpoint {statistics.median(new):.2f} ms')
        print(f'Median paired speedup: {statistics.median(a/b for a,b in zip(old,new)):.2f}x')
        checkpoint = cp_session / 'verified-pairs.bin'
        checkpoint.write_bytes(b'corrupt')
        _, report, stats = run(cp_session, True, True)
        assert counts(report) == exact_counts() and stats[:2] == (0, args.files)
        print('PASS: corrupt checkpoint fell back to fresh verification; offline edits and all restart summaries validated')

if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""Validate bounded recent-event IPC previews against exact file comparisons."""
import argparse
import json
import subprocess
import tempfile
import time
from pathlib import Path


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--exe', type=Path, default=Path('target/release/diffzero'))
    a = p.parse_args()
    exe = str(a.exe.resolve(strict=True))
    with tempfile.TemporaryDirectory(prefix='od-recent-') as td:
        root = Path(td)
        left, right, session = (root / n for n in ('a', 'b', 's'))
        for side in (left, right):
            (side / 'nested').mkdir(parents=True)
            (side / 'nested' / 'sample').write_bytes(b'original')
        base = [exe, str(left), str(right), '--json', '--threads', '4']
        with (root / 'log').open('w+') as log:
            proc = subprocess.Popen(base + ['--summary', '--watch', '--watch-paths', '--watch-batch-ms', '2', '--reconcile-seconds', '3600', '--session-dir', str(session)], stdout=log, stderr=log)
            def await_status(predicate):
                deadline = time.monotonic() + 20
                while time.monotonic() < deadline:
                    if proc.poll() is not None:
                        raise RuntimeError('watch process exited')
                    r = subprocess.run([exe, '--session-status', str(session)], capture_output=True, timeout=4)
                    if r.returncode in (0, 1):
                        assert len(r.stdout) < 65536
                        v = json.loads(r.stdout)
                        if v['freshness'] == 'ready' and predicate(v):
                            return v
                    time.sleep(.01)
                raise TimeoutError('expected recent event not observed')
            def exact_status(path):
                r = subprocess.run(base, capture_output=True, timeout=10, check=False)
                assert r.returncode in (0, 1), r.stderr
                changes = {row['path']: row['status'] for row in json.loads(r.stdout)['changes']}
                if path in changes:
                    return changes[path]
                return 'unchanged' if (left / path).exists() and (right / path).exists() else None
            try:
                v = await_status(lambda v: v['last_report']['generation'] >= 1)
                assert v['recent_event'] is None
                generation = v['last_report']['generation']
                target = right / 'nested' / 'sample'
                for label, mutation, path, expected in [
                    ('nested edit', lambda: target.write_bytes(b'changed!'), 'nested/sample', 'modified'),
                    ('restore original', lambda: target.write_bytes(b'original'), 'nested/sample', 'unchanged'),
                    ('right-only creation', lambda: (right / 'new').write_bytes(b'x'), 'new', 'added'),
                    ('right-only deletion', lambda: (right / 'new').unlink(), 'new', None),
                    ('shared file deletion', target.unlink, 'nested/sample', 'removed'),
                ]:
                    mutation()
                    def matches(v):
                        e = v.get('recent_event') or {}
                        return e.get('generation', 0) > generation and any(row['path'] == path and row['status'] == expected for row in e.get('paths', []))
                    v = await_status(matches)
                    e = v['recent_event']; generation = v['last_report']['generation']
                    assert e['generation'] <= generation
                    assert len(e['paths']) <= 32
                    assert sum(len(row['path'].encode()) for row in e['paths']) <= 6144
                    assert exact_status(path) == expected
                    print(f'{label}: {path} -> {expected} | generation {e["generation"]} | PASS')
                print('PASS: recent-event IPC statuses validated against exact comparison')
            finally:
                proc.terminate()
                try: proc.wait(timeout=5)
                except subprocess.TimeoutExpired: proc.kill(); proc.wait()
                if proc.returncode not in (-15, 0):
                    log.seek(0); print(log.read()[-4000:])


if __name__ == '__main__':
    main()

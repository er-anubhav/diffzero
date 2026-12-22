#!/usr/bin/env python3
"""Exercise background session management using isolated disposable trees."""
import argparse
import json
import subprocess
import tempfile
import time
from pathlib import Path

KEYS = ('added', 'removed', 'modified', 'type_changed', 'unchanged')


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--exe', type=Path, default=Path('target/release/diffzero'))
    exe = str(p.parse_args().exe.resolve(strict=True))
    with tempfile.TemporaryDirectory(prefix='od-mgr-') as td:
        root = Path(td)
        sessions = root / 'sessions'
        sessions.mkdir(mode=0o700)
        a, b, c, d = (root / x for x in ('a', 'b', 'c', 'd'))
        for path in (a, b, c, d):
            path.mkdir()
            (path / 'sample').write_bytes(b'original')
        first, second = sessions / 'first', sessions / 'second'

        def call(*args, codes=(0,), timeout=20):
            r = subprocess.run([exe, *map(str, args)], capture_output=True, text=True, timeout=timeout)
            assert r.returncode in codes, (args, r.returncode, r.stderr)
            return json.loads(r.stdout) if r.stdout.strip() else None

        def ready(session, generation=1):
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                status = call('--session-status', session, codes=(0, 1, 2))
                if status and status['freshness'] == 'ready' and status['last_report']['generation'] >= generation:
                    return status
                time.sleep(.02)
            raise TimeoutError(f'{session}: no ready report')

        def exact(left, right, report):
            truth = call(left, right, '--json', '--summary', '--stream-summary', codes=(0, 1))
            assert tuple(report[k] for k in KEYS) == tuple(truth[k] for k in KEYS), (report, truth)

        def reject(*args):
            assert call(*args, codes=(2,)) is None

        try:
            launched = call('--session-start', first, a, b, '--threads', '2', '--watch-batch-ms', '2', '--session-checkpoint')
            s1 = ready(first)
            assert launched['server_pid'] == s1['server_pid']
            assert launched['instance_id'] == s1['instance_id']
            assert Path(launched['log']).is_file()
            assert Path(launched['log']).stat().st_mode & 0o077 == 0
            exact(a, b, s1['last_report'])
            reject('--session-start', first, a, b)
            reject('--session-restart', first)
            assert ready(first)['instance_id'] == s1['instance_id']
            print('Background launch, private log, duplicate ownership PASS', flush=True)

            call('--session-start', second, c, d, '--branch-index', '--threads', '2')
            s2 = ready(second)
            rows = call('--session-list', sessions)['sessions']
            assert len(rows) == 2 and all(x['freshness'] == 'ready' for x in rows)
            (b / 'sample').write_bytes(b'changed!')
            u1 = ready(first, s1['last_report']['generation'] + 1)
            exact(a, b, u1['last_report'])
            exact(c, d, ready(second)['last_report'])
            print('Two independent sessions, listing, live mutation PASS', flush=True)

            result = call('--session-stop', first)
            assert result['stopped'] and result['server_pid'] == s1['server_pid']
            reject('--session-status', first)
            reject('--session-stop', first)
            assert ready(second)['instance_id'] == s2['instance_id']
            rows = {Path(x['session']).name: x for x in call('--session-list', sessions)['sessions']}
            assert rows['first']['freshness'] == 'unreachable' and rows['second']['freshness'] == 'ready'
            (a / 'offline').write_bytes(b'new')
            call('--session-restart', first, '--session-checkpoint')
            resumed = ready(first)
            assert resumed['instance_id'] != s1['instance_id']
            exact(a, b, resumed['last_report'])
            print('Confirmed stop, offline edits, verified restart, independent session PASS', flush=True)
            call('--session-stop', second)
            call('--session-stop', first)
            reject('--session-status', first)
            reject('--session-status', second)
            print('PASS: background session management lifecycle', flush=True)
        finally:
            # Only private, test-created endpoints are targeted. Never use process-name matching.
            for session in (first, second):
                if session.exists():
                    subprocess.run([exe, '--session-stop', str(session)], capture_output=True, timeout=10)


if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""Check SIGINT, SIGKILL, exclusive ownership and safe restart on disposable trees."""
import argparse
import json
import signal
import subprocess
import tempfile
import time
from pathlib import Path

KEYS = ('added', 'removed', 'modified', 'type_changed', 'unchanged')

def counts(report):
    return tuple(report[k] for k in KEYS)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--exe', type=Path, default=Path('target/release/diffzero'))
    args = parser.parse_args()
    exe = str(args.exe.resolve(strict=True))
    with tempfile.TemporaryDirectory(prefix='od-life-') as td:
        root = Path(td)
        left, right, session = (root / name for name in ('a', 'b', 's'))
        for directory in (left, right):
            directory.mkdir()
            (directory / 'file').write_bytes(b'initial')
        base = [exe, str(left), str(right), '--summary', '--json', '--threads', '4']
        cmd = base + ['--watch', '--watch-paths', '--watch-batch-ms', '2',
                      '--reconcile-seconds', '3600', '--session-dir', str(session)]
        def query():
            result = subprocess.run([exe, '--session-status', str(session)],
                                    capture_output=True, text=True, timeout=4)
            if result.returncode == 2:
                assert not result.stdout.strip(), 'dead session emitted a summary'
                return None
            assert result.returncode in (0, 1), result.stderr
            value = json.loads(result.stdout)
            assert (result.returncode == 0) == (value['freshness'] == 'ready')
            return value
        def exact():
            result = subprocess.run(base + ['--stream-summary'], capture_output=True,
                                    text=True, timeout=10)
            assert result.returncode in (0, 1), result.stderr
            return counts(json.loads(result.stdout))
        def ready(proc, minimum=1):
            deadline = time.monotonic() + 20
            while time.monotonic() < deadline:
                assert proc.poll() is None, 'watch process exited early'
                value = query()
                if value:
                    assert value['server_pid'] == proc.pid, value
                    if value['freshness'] == 'ready' and value['last_report']['generation'] >= minimum:
                        return value
                time.sleep(.01)
            raise TimeoutError('no ready report')
        def rejected(command):
            result = subprocess.run(command, capture_output=True, timeout=5)
            assert result.returncode == 2, result.stderr
        previous_instance = None
        config_bytes = None
        for cycle, stop_signal in enumerate((signal.SIGINT, signal.SIGKILL, signal.SIGINT)):
            if cycle:
                # Change a matched file while no service is running.
                (right / 'file').write_bytes(f'offline-{cycle}'.encode())
                (left / f'new-{cycle}').write_bytes(b'left only')
            log_path = root / f'watch-{cycle}.log'
            with log_path.open('w+') as log:
                proc = subprocess.Popen(cmd + (['--session-resume'] if cycle else []),
                                        stdout=log, stderr=log)
                try:
                    value = ready(proc)
                    assert counts(value['last_report']) == exact()
                    assert value['instance_id'] != previous_instance
                    previous_instance = value['instance_id']
                    if config_bytes is None:
                        config_bytes = (session / 'config.json').read_bytes()
                    assert (session / 'config.json').read_bytes() == config_bytes
                    rejected(cmd + ['--session-resume'])
                    assert query()['instance_id'] == previous_instance
                    generation = value['last_report']['generation']
                    (right / f'live-{cycle}').write_bytes(b'new')
                    updated = ready(proc, generation + 1)
                    assert counts(updated['last_report']) == exact()
                    print(f'Cycle {cycle+1}: PID {proc.pid}; live updates, ownership and verified startup PASS', flush=True)
                finally:
                    if proc.poll() is None:
                        proc.send_signal(stop_signal)
                        try:
                            proc.wait(timeout=5)
                        except subprocess.TimeoutExpired:
                            proc.kill(); proc.wait(); raise
            assert query() is None, 'stopped session returned a report'
            assert (session / 'config.json').read_bytes() == config_bytes
            print(f'{stop_signal.name}: dead endpoint rejected; configuration retained PASS', flush=True)
        # A stopped session must also reject changed options, without deleting the saved config.
        wrong = cmd.copy(); wrong[wrong.index('--threads') + 1] = '2'
        rejected(wrong + ['--session-resume'])
        assert (session / 'config.json').read_bytes() == config_bytes
        assert query() is None
        print('PASS: stopped-session rejection, offline changes, new instance identity, and safe restart')

if __name__ == '__main__':
    main()

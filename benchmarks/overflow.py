#!/usr/bin/env python3
"""Linux-only inotify loss stress: pause only our child, flood disposable roots.
No sysctl changes or elevated privileges. Require recovery and a subsequent live update.
"""
import argparse
import json
import os
from pathlib import Path
import queue
import signal
import subprocess
import tempfile
import threading
import time
from diffzero_watch_stress import oracle, counts


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--exe', type=Path, default=Path('target/release/diffzero'))
    ap.add_argument('--rounds', type=int, choices=(1, 2), default=2)
    ap.add_argument('--events', type=int, help='number of distinct create/delete pairs per round (default: queue limit + 256)')
    ap.add_argument('--timeout', type=float, default=60)
    ap.add_argument('--workdir', type=Path)
    ap.add_argument('--branch-index', action='store_true')
    args = ap.parse_args()
    if not Path('/proc/sys/fs/inotify/max_queued_events').exists():
        ap.error('Linux with inotify required')
    limit = int(Path('/proc/sys/fs/inotify/max_queued_events').read_text())
    n = args.events if args.events is not None else limit + 256
    if n <= limit or n > 250000 or args.timeout <= 0:
        ap.error('events must exceed the kernel queue limit and be at most 250000; timeout must be positive')
    exe = args.exe.resolve(strict=True)
    print(f'Kernel queue limit: {limit}; distinct create/delete pairs per round: {n}', flush=True)
    with tempfile.TemporaryDirectory(prefix='diffzero-overflow-', dir=args.workdir) as td:
        base = Path(td); a = base/'left'; b = base/'right'
        for root in (a,b):
            (root/'flood').mkdir(parents=True)
            (root/'nested').mkdir()
            (root/'nested'/'anchor').write_bytes(b'original')
        cmd = [str(exe),str(a),str(b),'--summary','--json','--threads','4']
        q = queue.Queue(); last_generation = 0
        with (base/'watch.stderr').open('w+') as err:
            proc = subprocess.Popen(cmd+['--watch','--watch-batch-ms','2','--reconcile-seconds','3600']+([] if args.branch_index else ['--watch-paths']), stdout=subprocess.PIPE, stderr=err, text=True, bufsize=1)
            def read():
                try:
                    for line in proc.stdout:
                        q.put((time.monotonic(),json.loads(line)))
                except Exception as exc:
                    q.put((time.monotonic(),exc))
                finally:
                    q.put((time.monotonic(),None))
            threading.Thread(target=read,daemon=True).start()
            def receive(reason, expected, after=0):
                nonlocal last_generation
                end=time.monotonic()+args.timeout
                skipped=0
                while True:
                    remaining=end-time.monotonic()
                    if remaining<=0: raise TimeoutError(f'no {reason} report with expected counts {expected}')
                    try: stamp,item=q.get(timeout=remaining)
                    except queue.Empty: raise TimeoutError(f'no {reason} report with expected counts {expected}') from None
                    if item is None: raise RuntimeError(f'watcher exited (status {proc.poll()})')
                    if isinstance(item,Exception): raise item
                    if item['generation'] <= last_generation: raise AssertionError('non-monotonic generation')
                    last_generation=item['generation']
                    if stamp>=after and item['reason']==reason:
                        if counts(item)!=expected: raise AssertionError(f'{reason} counters: {counts(item)} != {expected}')
                        return stamp,skipped
                    skipped+=1
            def verify(expected):
                if oracle(a,b)!=expected: raise AssertionError('Python oracle changed')
                r=subprocess.run(cmd+['--stream-summary'],capture_output=True,text=True,timeout=args.timeout)
                if r.returncode not in (0,1): raise RuntimeError(r.stderr)
                if counts(json.loads(r.stdout))!=expected: raise AssertionError('exact engine disagrees')
            def pause_child():
                proc.send_signal(signal.SIGSTOP)
                deadline=time.monotonic()+5
                while time.monotonic()<deadline:
                    if proc.poll() is not None: raise RuntimeError('watcher exited before pause')
                    status=Path(f'/proc/{proc.pid}/status').read_text()
                    state=next(line for line in status.splitlines() if line.startswith('State:')).split()[1]
                    if state=='T': return
                    time.sleep(.005)
                raise TimeoutError('watcher did not enter stopped state')
            try:
                expected=oracle(a,b); receive('initial',expected); verify(expected)
                print('Initial index verified',flush=True)
                for i in range(args.rounds):
                    try:
                        pause_child()
                        for j in range(n):
                            p=b/'flood'/f'event-{i}-{j}'
                            p.touch(exist_ok=False); p.unlink()
                        # Leave visible, distinct differences after the lost events.
                        (b/'nested'/f'sentinel-{i}').write_bytes(b'new')
                        (b/'nested'/'anchor').write_bytes(f'changed-{i}'.encode())
                        expected=oracle(a,b)
                    finally:
                        if proc.poll() is None: proc.send_signal(signal.SIGCONT)
                    start=time.monotonic()
                    stamp,skipped=receive('recovered',expected)
                    verify(expected)
                    print(f'Round {i+1}: recovered in {(stamp-start)*1000:.2f} ms (approx. after resume); generation {last_generation}; intervening reports {skipped}; PASS',flush=True)
                    # New mutation in the reinstalled watcher must be handled without polling.
                    start=time.monotonic()
                    (b/'nested'/f'post-recovery-{i}').write_bytes(b'live')
                    expected=oracle(a,b)
                    stamp,_=receive('event',expected,start)
                    verify(expected)
                    print(f'Round {i+1}: post-recovery live edit {(stamp-start)*1000:.2f} ms; PASS',flush=True)
                print('PASS: loss recovery and post-recovery notifications validated against Python oracle and exact engine.',flush=True)
            finally:
                if proc.poll() is None:
                    proc.send_signal(signal.SIGCONT)
                    proc.terminate()
                    try: proc.wait(timeout=5)
                    except subprocess.TimeoutExpired: proc.kill(); proc.wait()
                err.seek(0)
                diagnostic=err.read().strip()
                if diagnostic: print('Watcher diagnostics:\n'+diagnostic,flush=True)

if __name__=='__main__': main()

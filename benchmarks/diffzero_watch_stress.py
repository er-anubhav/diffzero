#!/usr/bin/env python3
"""Exercise DiffZero live updates on disposable nested Linux trees.
Independent Python oracle; no user directory is modified. Run from project root.
"""
import argparse
import json
import os
from pathlib import Path
import queue
import shutil
import statistics
import subprocess
import tempfile
import threading
import time

KEYS = ('added', 'removed', 'modified', 'type_changed', 'unchanged')

def snapshot(root):
    out = {}
    def visit(folder):
        with os.scandir(folder) as entries:
            for e in entries:
                p = Path(e.path)
                key = p.relative_to(root)
                if e.is_symlink(): out[key] = ('link', os.readlink(p))
                elif e.is_dir(follow_symlinks=False):
                    out[key] = ('dir', None)
                    visit(p)
                elif e.is_file(follow_symlinks=False): out[key] = ('file', p.read_bytes())
                else: raise RuntimeError(f'unsupported fixture: {p}')
    visit(root)
    return out

def oracle(a, b):
    a, b = snapshot(a), snapshot(b)
    c = dict.fromkeys(KEYS, 0)
    for p in a.keys() | b.keys():
        if p not in a: k = 'added'
        elif p not in b: k = 'removed'
        elif a[p][0] != b[p][0]: k = 'type_changed'
        elif a[p] != b[p]: k = 'modified'
        else: k = 'unchanged'
        c[k] += 1
    return tuple(c[k] for k in KEYS)

def counts(d): return tuple(d[k] for k in KEYS)

def percentile(values, p):
    import math
    return sorted(values)[max(0, math.ceil(p*len(values))-1)]

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--exe', type=Path, default=Path('target/release/diffzero'))
    ap.add_argument('--path-index', action='store_true', help='use experimental per-path watch engine')
    ap.add_argument('--files', type=int, default=10000, help='files per tree in one large top-level branch')
    ap.add_argument('--runs', type=int, default=10, help='alternating edits inside large branch')
    ap.add_argument('--batch-ms', type=int, default=2)
    ap.add_argument('--threads', type=int, default=4)
    ap.add_argument('--timeout', type=float, default=30)
    ap.add_argument('--workdir', type=Path)
    args = ap.parse_args()
    if min(args.files, args.runs, args.threads, args.timeout) <= 0 or not 0 <= args.batch_ms <= 1000: ap.error('invalid arguments')
    exe = args.exe.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix='diffzero-stress-', dir=args.workdir) as td:
        a, b = Path(td)/'left', Path(td)/'right'
        for root in (a,b):
            (root/'large').mkdir(parents=True)
            (root/'other').mkdir()
            for i in range(args.files): (root/'large'/f'{i:08d}.bin').write_bytes(b'A'*1024)
            (root/'other'/'anchor').write_bytes(b'anchor')
        cmd = [str(exe),str(a),str(b),'--summary','--json','--threads',str(args.threads)]
        q = queue.Queue()
        t0 = time.perf_counter()
        proc = subprocess.Popen(cmd+['--watch','--watch-batch-ms',str(args.batch_ms),'--reconcile-seconds','3600']+(['--watch-paths'] if args.path_index else []),stdout=subprocess.PIPE,text=True,bufsize=1)
        def reader():
            try:
                for line in proc.stdout: q.put((time.perf_counter(),json.loads(line)))
            except Exception as e: q.put((time.perf_counter(),e))
            finally: q.put((time.perf_counter(),None))
        threading.Thread(target=reader,daemon=True).start()
        generation=0
        def receive(expected, after):
            nonlocal generation
            deadline=time.monotonic()+args.timeout
            recent=None
            while True:
                remaining=deadline-time.monotonic()
                if remaining<=0: raise TimeoutError(f'expected {expected}; last report {recent}')
                try: timestamp,item=q.get(timeout=remaining)
                except queue.Empty: raise TimeoutError(f'expected {expected}; last report {recent}') from None
                if item is None: raise RuntimeError('watcher exited')
                if isinstance(item,Exception): raise item
                if item['generation']<=generation: raise AssertionError('generation not increasing')
                generation=item['generation']; recent=item
                if timestamp>=after and counts(item)==expected: return timestamp,item
        def verify_exact(expected):
            r=subprocess.run(cmd+['--stream-summary'],capture_output=True,text=True,timeout=args.timeout)
            if r.returncode not in (0,1): raise RuntimeError(r.stderr)
            if counts(json.loads(r.stdout))!=expected: raise AssertionError('exact engine disagrees with independent oracle')
        try:
            expected=oracle(a,b)
            stamp,first=receive(expected,t0)
            verify_exact(expected)
            print(f'Initial: {(stamp-t0)*1000:.2f} ms, {first["indexed_branches"]} top-level branches; oracle verified',flush=True)
            lat=[]
            def step(name, change, timed=False):
                before=oracle(a,b)
                start=time.perf_counter(); change()
                expected=oracle(a,b)
                if expected==before: raise AssertionError(f'fixture {name} must change aggregate counts')
                stamp,item=receive(expected,start)
                verify_exact(expected)
                elapsed=(stamp-start)*1000
                if timed: lat.append(elapsed)
                print(f'{name:30s} {elapsed:9.2f} ms | {item["reason"]:9s} | {item.get("refreshed_paths", item["refreshed_branches"])} scopes refreshed | PASS',flush=True)
            p=b/'large'/'00000000.bin'
            for i in range(args.runs):
                step(f'nested edit {i+1}',lambda i=i: p.write_bytes((b'B' if i%2==0 else b'A')*1024),True)
            x=b/'other'/'new'; step('create file',lambda:x.write_bytes(b'new'))
            step('delete file',x.unlink)
            anchor=b/'other'/'anchor'; renamed=b/'large'/'moved-anchor'
            step('cross-branch rename',lambda:anchor.rename(renamed))
            step('rename back',lambda:renamed.rename(anchor))
            def atomic_replace():
                tmp=b/'other'/'temp'; tmp.write_bytes(b'replacement'); os.replace(tmp,anchor)
            step('atomic replacement',atomic_replace)
            def create_subtree():
                sub=b/'other'/'nested'/'deeper'; sub.mkdir(parents=True); (sub/'payload').write_bytes(b'payload')
            step('create nested subtree',create_subtree)
            step('edit new watched subtree',lambda:(b/'other'/'nested'/'deeper'/'extra').write_bytes(b'extra'))
            step('delete nested subtree',lambda:shutil.rmtree(b/'other'/'nested'))
            def type_change(): anchor.unlink(); anchor.mkdir(); (anchor/'child').write_bytes(b'x')
            step('file to directory',type_change)
            def restore_type(): shutil.rmtree(anchor); anchor.write_bytes(b'anchor')
            step('directory to file',restore_type)
            link=b/'other'/'link'
            step('create symlink',lambda:link.symlink_to('anchor'))
            step('delete symlink',link.unlink)
            def burst():
                for i in range(1000): (b/'other'/f'burst-{i:04d}').write_bytes(b'x')
            step('burst of 1000 creates',burst)
            def delete_burst():
                for i in range(1000): (b/'other'/f'burst-{i:04d}').unlink()
            step('burst of 1000 deletes',delete_burst)
            print(f'Nested edits: median {statistics.median(lat):.2f} ms | p95 {percentile(lat,.95):.2f} ms | max {max(lat):.2f} ms')
            print(f'PASS: {args.runs+14} mutations checked against Python oracle and exact engine. Not an overflow-injection test.')
        finally:
            proc.terminate()
            try: proc.wait(timeout=5)
            except subprocess.TimeoutExpired: proc.kill(); proc.wait()
if __name__=='__main__': main()

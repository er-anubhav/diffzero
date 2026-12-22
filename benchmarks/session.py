#!/usr/bin/env python3
"""Validate local IPC queries against exact one-shot counts and time query latency."""
import argparse
import json
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

KEYS = ('added','removed','modified','type_changed','unchanged')
def counts(x): return tuple(x[k] for k in KEYS)

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--exe', type=Path, default=Path('target/release/diffzero'))
    p.add_argument('--files', type=int, default=10000)
    p.add_argument('--runs', type=int, default=20)
    a = p.parse_args()
    if min(a.files,a.runs)<1: p.error('positive files and runs required')
    exe = str(a.exe.resolve(strict=True))
    with tempfile.TemporaryDirectory(prefix='od-ipc-') as td:
        root=Path(td); left=root/'a'; right=root/'b'; session=root/'s'
        for d in (left,right):
            (d/'nested').mkdir(parents=True)
            for i in range(a.files): (d/'nested'/str(i)).write_bytes(b'A'*1024)
        base=[exe,str(left),str(right),'--summary','--json','--threads','4']
        def query():
            start=time.perf_counter()
            r=subprocess.run([exe,'--session-status',str(session)],capture_output=True,text=True,timeout=4)
            elapsed=(time.perf_counter()-start)*1000
            if r.returncode==2: return None,elapsed
            if r.returncode not in (0,1): raise RuntimeError(r.stderr)
            v=json.loads(r.stdout)
            assert (r.returncode==0)==(v['freshness']=='ready')
            return v,elapsed
        def wait_ready(expected, minimum=0):
            end=time.monotonic()+30
            while time.monotonic()<end:
                if proc.poll() is not None: raise RuntimeError('watch exited')
                v,_=query()
                if v and v['freshness']=='ready' and v['last_report']['generation']>=minimum and counts(v['last_report'])==expected:
                    return v
                time.sleep(.005)
            raise TimeoutError('expected ready summary not observed')
        def exact():
            r=subprocess.run(base+['--stream-summary'],capture_output=True,text=True,timeout=30)
            if r.returncode not in (0,1): raise RuntimeError(r.stderr)
            return counts(json.loads(r.stdout))
        with (root/'watch.log').open('w+') as log:
            proc=subprocess.Popen(base+['--watch','--watch-paths','--watch-batch-ms','2','--reconcile-seconds','3600','--session-dir',str(session)],stdout=log,stderr=log)
            try:
                initial=wait_ready((0,0,0,0,a.files+1)); assert counts(initial['last_report'])==exact()
                assert (session.stat().st_mode & 0o777)==0o700
                assert json.loads((session/'config.json').read_text())['watch_paths'] is True
                generation=initial['last_report']['generation']; lat=[]
                for i in range(a.runs):
                    v,t=query(); assert v['freshness']=='ready' and v['last_report']['generation']==generation
                    lat.append(t)
                print(f'Idle CLI query: median {statistics.median(lat):.3f} ms; max {max(lat):.3f} ms; {a.runs} queries')
                for i in range(4):
                    changed=i%2==0
                    (right/'nested'/'0').write_bytes((b'B' if changed else b'A')*1024)
                    v=wait_ready((0,0,int(changed),0,a.files+1-int(changed)),generation+1)
                    assert counts(v['last_report'])==exact(); generation=v['last_report']['generation']
                print('PASS: 4 live changes verified against exact engine')
                # Reject duplicate use of an existing directory without affecting running session.
                duplicate=subprocess.run(base+['--watch','--session-dir',str(session)],capture_output=True,timeout=5)
                assert duplicate.returncode==2
                v,_=query(); assert v['freshness']=='ready'
            finally:
                proc.terminate()
                try: proc.wait(timeout=5)
                except subprocess.TimeoutExpired: proc.kill(); proc.wait()
                log.seek(0); print(log.read()[-3000:])
        v,_=query(); assert v is None, 'dead service must not return an offline summary'
        print('PASS: duplicate session rejected; stopped session not served; configuration retained')
if __name__=='__main__': main()

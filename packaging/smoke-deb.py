#!/usr/bin/env python3
"""Validate a real built package without installing it or launching a GUI."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('package', type=Path)
a = p.parse_args()
with tempfile.TemporaryDirectory(prefix='diffzero-deb-smoke-') as tmp:
    root = Path(tmp)
    subprocess.run(['dpkg-deb', '-x', str(a.package.resolve()), str(root)], check=True)
    engine = root/'usr/bin/diffzero-beta'
    desktop = root/'usr/lib/diffzero-beta/diffzero-desktop'
    version = subprocess.check_output([engine, '--version'], text=True).strip().split()[-1]
    assert subprocess.check_output([desktop, '--version'], text=True).strip() == 'diffzero-desktop '+version
    assert (root/'usr/share/applications/diffzero-beta.desktop').is_file()
    packaged_icon = root/'usr/share/icons/hicolor/scalable/apps/diffzero-beta.svg'
    assert packaged_icon.read_bytes() == (Path(__file__).resolve().parents[1]/'branding/app-icon.svg').read_bytes()
    assert 'Icon=diffzero-beta' in (root/'usr/share/applications/diffzero-beta.desktop').read_text()
    left, right = root/'left', root/'right'
    left.mkdir(); right.mkdir()
    (left/'only-left').write_text('left')
    (right/'only-right').write_text('right')
    (left/'same').write_text('same'); (right/'same').write_text('same')
    (left/'changed').write_text('abc'); (right/'changed').write_text('xyz')
    for flags in ([], ['--summary'], ['--summary','--stream-summary']):
        r = subprocess.run([engine, left, right, '--json', *flags], capture_output=True, text=True)
        assert r.returncode == 1, r.stderr
        data = json.loads(r.stdout)
        expected = dict(added=1, removed=1, modified=1, unchanged=1, type_changed=0)
        for key,value in expected.items():
            assert data[key] == value, (key,data)
    print(f'PASS: packaged {version} binaries, desktop assets and all three comparison modes')

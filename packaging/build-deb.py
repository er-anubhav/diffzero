#!/usr/bin/env python3
"""Package existing release binaries for the local Debian/Ubuntu architecture."""
import argparse
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = 'diffzero-beta'
RUNTIME = 'libgl1, libegl1, libxkbcommon0, libwayland-client0, libx11-6, libxcursor1, libxi6, libxrandr2'


def run(*args, cwd=None):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def verify_elf(path, arch):
    with path.open('rb') as f:
        h = f.read(64)
    expected = {'amd64': 62, 'arm64': 183}
    if arch not in expected:
        raise SystemExit(f'Unsupported package architecture: {arch}')
    if len(h) < 64 or h[:6] != b'\x7fELF\x02\x01' or struct.unpack_from('<H', h, 18)[0] != expected[arch]:
        raise SystemExit(f'Not a matching 64-bit Linux ELF executable: {path}')


def copy(src, dst, mode=0o644):
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)
    dst.chmod(mode)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--engine', type=Path, default=ROOT/'target/release/diffzero')
    p.add_argument('--desktop', type=Path, default=ROOT/'desktop/target/release/diffzero-desktop')
    p.add_argument('--out-dir', type=Path, default=ROOT/'dist')
    a = p.parse_args()
    if os.sys.platform != 'linux':
        p.error('Build this Debian package on Linux.')
    for tool in ('dpkg', 'dpkg-deb', 'dpkg-shlibdeps'):
        if not shutil.which(tool):
            p.error(f'Missing {tool}; install dpkg-dev.')
    arch = run('dpkg', '--print-architecture')
    version = tomllib.loads((ROOT/'Cargo.toml').read_text())['package']['version']
    desktop_version = tomllib.loads((ROOT/'desktop/Cargo.toml').read_text())['package']['version']
    if version != desktop_version:
        p.error('Engine and desktop manifest versions differ.')
    deb_version = version.replace('-', '~', 1)
    engine, desktop = a.engine.resolve(), a.desktop.resolve()
    for binary in (engine, desktop):
        if not binary.is_file() or not os.access(binary, os.X_OK):
            p.error(f'Missing executable {binary}; build release binaries first.')
        verify_elf(binary, arch)
    if run(str(engine), '--version') != f'diffzero {version}':
        p.error('Engine version does not match manifest.')
    if run(str(desktop), '--version') != f'diffzero-desktop {version}':
        p.error('Desktop version does not match manifest.')
    a.out_dir.mkdir(parents=True, exist_ok=True)
    output = a.out_dir.resolve()/f'{PACKAGE}_{deb_version}_{arch}.deb'
    with tempfile.TemporaryDirectory(prefix='diffzero-package-') as tmp:
        base = Path(tmp)
        stage = base/'debian'/PACKAGE
        # dpkg-shlibdeps discovers ELF-linked libraries and minimum versions.
        # Some graphics/windowing libraries are loaded dynamically, so list them too.
        (base/'debian').mkdir()
        (base/'debian/control').write_text(f'Source: {PACKAGE}\nSection: utils\nPriority: optional\nMaintainer: DiffZero contributors <er.tripathianubhav@gmail.com>\n\nPackage: {PACKAGE}\nArchitecture: any\nDescription: DiffZero Linux beta\n')
        copy(engine, stage/'usr/bin/diffzero-beta', 0o755)
        copy(desktop, stage/'usr/lib/diffzero-beta/diffzero-desktop', 0o755)
        copy(ROOT/'packaging/diffzero-desktop-beta', stage/'usr/bin/diffzero-desktop-beta', 0o755)
        copy(ROOT/'packaging/diffzero-beta.desktop', stage/'usr/share/applications/diffzero-beta.desktop')
        copy(ROOT/'packaging/diffzero-beta.svg', stage/'usr/share/icons/hicolor/scalable/apps/diffzero-beta.svg')
        copy(ROOT/'LICENSE', stage/'usr/share/doc/diffzero-beta/copyright')
        linked = run('dpkg-shlibdeps', '-O', '-e'+str(stage/'usr/bin/diffzero-beta'), '-e'+str(stage/'usr/lib/diffzero-beta/diffzero-desktop'), cwd=base)
        deps = next((line.split('=',1)[1] for line in linked.splitlines() if line.startswith('shlibs:Depends=')), '')
        depends = ', '.join(x for x in (deps, RUNTIME) if x)
        control = stage/'DEBIAN/control'
        control.parent.mkdir(parents=True)
        control.write_text(f'Package: {PACKAGE}\nVersion: {deb_version}\nSection: utils\nPriority: optional\nArchitecture: {arch}\nMaintainer: DiffZero contributors <er.tripathianubhav@gmail.com>\nDepends: {depends}\nDescription: Read-only directory comparison and Linux live monitoring (beta)\n Native Rust desktop and command-line comparison utilities.\n')
        control.chmod(0o644)
        subprocess.run(['dpkg-deb','--root-owner-group','--build',str(stage),str(output)],check=True)
    print(output)


if __name__ == '__main__':
    main()

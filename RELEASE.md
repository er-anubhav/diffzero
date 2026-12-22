# DiffZero 1.0.0-beta.2 — Linux beta candidate

Read-only, local directory comparison and event-driven monitoring, written in Rust. This candidate rebrands the OrbitDiff v0.9.6 engine without changing its comparison algorithms; it is not yet a production release. Windows one-shot comparison remains a separate validation target, and native live sessions are Linux-only.

## Build on Debian/Ubuntu

Use a current stable Rust toolchain, Python 3.11 or newer, and the distribution's native toolchain. Build on the same distribution version as your intended users; compatibility with older distributions is not guaranteed.

```sh
sudo apt install build-essential pkg-config dpkg-dev desktop-file-utils libgl1-mesa-dev libegl1-mesa-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev
cargo test
cargo build --release
cargo test --manifest-path desktop/Cargo.toml
cargo build --release --manifest-path desktop/Cargo.toml
python3 packaging/build-deb.py
python3 packaging/smoke-deb.py dist/*.deb
```

If Python 3.11+ is installed under a versioned executable, substitute that executable for `python3`. The packager requires local package dependency metadata and fails rather than guessing missing ELF-linked dependencies.

## Install and launch

For the x86-64 build:

```sh
sudo apt install './dist/diffzero-beta_1.0.0~beta.2_amd64.deb'
diffzero-beta --version
diffzero-desktop-beta
```

The launcher also appears as **DiffZero Beta** in the desktop application menu. The package uses distinct command names and an explicit engine path, so an existing `~/.local/bin/orbitdiff` or `~/.local/bin/diffzero` is not overwritten. No automatic service startup, syncing or file deletion is enabled. Remove the package with `sudo apt remove diffzero-beta`; session settings/checkpoints/logs in the user's home are retained. Stop background sessions explicitly before upgrading or uninstalling (e.g. `diffzero-beta --session-stop PATH`).

## Rename and session migration

The default desktop session location is now `~/.cache/diffzero`. Existing OrbitDiff sessions under `~/.cache/orbitdiff` are left untouched. Stop old background workers using the old executable and start new sessions in the new location; no automatic migration or deletion occurs. Binary cache and IPC formats are unchanged by this rename. The original MIT copyright notice is retained. Beta.2 replaces the legacy icon with the DiffZero minus/plus mark. See branding/GUIDELINES.md.

Working name only: an unrelated diff checker already uses DiffZero at diffzero.dev. Resolve naming and trademark availability before public release.

## Release gates

See [the release checklist](docs/RELEASE-CHECKLIST.md) for current evidence and outstanding gates.

- Build and run engine and desktop tests, manager/session/recent-event/overflow checks on Linux.
- Smoke-test the built Debian package, then install on a clean matching distro and launch from its app menu. Verify both themes, Options, picker, navigation, shortcuts, inspection and session controls. Check uninstall and coexistence with earlier CLI.
- Run `benchmarks/desktop_modes.py` on stable roots with and without exclusions (separate workloads); do not compare unrelated cold/warm sessions. Use synthetic datasets for public screenshots/logs, not personal filenames.
- Capture `Cargo.lock` and `desktop/Cargo.lock` generated on the build machine and commit them before tagging. Future release builds should use `--locked`.
- Publish only after tests, package installation, visual checks and documentation review pass. CI produces a downloadable artifact, not an automatic public GitHub release.

## Performance evidence (historical local benchmarks)

Intel Core i5-1135G7, 4 physical cores/8 threads, 7.6 GiB RAM, WD PC SN530 NVMe, Linux. Results are workload-specific and from earlier builds, not independently reproduced beta measurements.

| Workload | Observed result |
|---|---|
| v0.1 cached comparison, 8 GiB unchanged | 1.82 ms vs GNU diff 7,441.39 ms (~4,091x); metadata-validated reuse versus full comparison |
| v0.4 streaming summary, 421,146 mostly unmatched entries | 210.60 ms median; 3.06 MiB peak RSS in a separate run; warm filesystem cache, no content reads |
| v0.7 nested single-file edit, 100K pairs | 2.44 ms median vs v0.6.1 1,138.74 ms in a separate equivalent stress run |
| v0.8.2 checkpoint-assisted restart, 8 GiB | 24.33x median paired speedup; one changed file pair, metadata validation |
| v0.9.4 filtered directory comparison | 23.61 ms streaming median, 55.72 ms full-list median; 38,086 reported differences |

No universal 20x speedup is claimed. Exact full comparisons, cache hits and live queries are distinct operations.

## Known limitations

Snapshots are not atomic; keep trees stable for exact comparisons. Cache/checkpoint modes trust filesystem metadata; use exact mode when required. Live data is eventually consistent, and the recent-event preview is bounded, not a complete history. Full-list results retain all differences in memory. Text inspection is bounded, exact-name exclusions are snapshot-only, themes reset on restart, and live sessions do not restart on reboot. Developer screenshots show beta.1 and beta.2 launching from the local application menu. Package smoke logs and clean-distro installation evidence are still required. No Windows installer is included.

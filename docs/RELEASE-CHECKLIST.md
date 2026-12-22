# Linux beta release checklist

Current release: `v1.0.0-beta.2` (Public Beta, Linux).

## Evidence available

- Engine unit & CLI tests: 11 unit tests + 14 CLI integration tests passed on `v1.0.0-beta.2`.
- Desktop unit tests: 12 tests passed on `v1.0.0-beta.2`.
- Packaging smoke test: `packaging/smoke-deb.py` passed on `dist/diffzero-beta_1.0.0~beta.2_amd64.deb`; AppImage `--version` returned `diffzero-desktop 1.0.0-beta.2`.
- GitHub Actions: `Rust CI` (`ubuntu-latest` and `windows-latest`, plus Linux `manager.py`, `recent_events.py`, `.deb` build & smoke test) and `Publish Container Image` (`ghcr.io`) passed on `main`.
- Earlier historical benchmarks and stress runs are documented in [BENCHMARKS.md](BENCHMARKS.md).

## Completed

- [x] Replace the Debian maintainer placeholder `maintainers@diffzero.invalid` with `er.tripathianubhav@gmail.com` in `packaging/build-deb.py`.
- [x] Commit both generated `Cargo.lock` files from the tested build (`Dockerfile` uses `--locked`).
- [x] Run engine/desktop tests and Linux `manager.py` + `recent_events.py` harnesses via CI.
- [x] Generate real `.deb` and run `packaging/smoke-deb.py` against it.
- [x] Build and verify x86-64 AppImage (`--version` check) and attach to release.
- [x] Capture public screenshots and a 16-second demo GIF on synthetic roots (`/tmp/diffzero-demo/service-v1.0` and `service-v1.1`), with no personal paths or filenames.
- [x] Bundle SIL OFL 1.1 license text (`desktop/assets/fonts/OFL.txt`) for embedded Google Sans / Google Sans Code fonts and update `branding/GUIDELINES.md`.
- [x] Publish public repository (`er-anubhav/diffzero`), tag `v1.0.0-beta.2` as a pre-release, attach `.deb`, `AppImage`, and `SHA256SUMS.txt`.
- [x] Add community files (`SECURITY.md`, `CODE_OF_CONDUCT.md`, `ROADMAP.md`, issue/PR templates), repository topics, and updated description.
- [x] Publish CLI container image workflow (`ghcr.io/er-anubhav/diffzero`).

## Remaining before `1.0.0` stable

- [ ] Investigate and resolve the naming conflict with the existing browser-based diff tool at `diffzero.dev` before investing heavily in marketing (repository, package, domain, and trademark availability).
- [ ] Update `.github/workflows/ci.yml` build/test commands to pass `--locked`.
- [ ] Run session lifecycle, overflow, and checkpoint harnesses on `v1.0.0-beta.2` and retain raw logs.
- [ ] Test `.deb` install/uninstall on a clean Ubuntu/Debian VM, including dependency resolution, application-menu launcher, and both themes.
- [ ] Verify folder picker, search/filter, exclusions, text preview, keyboard shortcuts, and live-session start/status/stop/restart on the installed binaries.
- [ ] Rerun `benchmarks/` on `v1.0.0-beta.2` with stable synthetic datasets; record full metadata and raw outputs.
- [ ] Audit dependency licenses and security advisories across both Cargo manifests.
- [ ] Upload `docs/assets/social-preview.png` (`1280 × 640`) in GitHub repository **Settings → Social preview**.
- [ ] Note: Windows CI builds are experimental, not a validated supported platform declaration.

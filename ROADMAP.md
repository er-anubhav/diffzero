# DiffZero Roadmap

## Current Release — `1.0.0-beta.2` (Linux Beta)
- Exact parallel directory comparison (`diffzero`) with `--json`, `--summary`, `--stream-summary`, and `--exclude-name`.
- Opt-in metadata-verified cache and startup checkpoints.
- Linux-only Live Watch (`inotify`) detached background workers with sub-millisecond IPC status queries.
- Native Rust `egui` desktop client (`diffzero-desktop`) with Light/Dark themes, folder tree navigation, search/filter pills, bounded UTF-8 side-by-side preview, and Live Watch UI.
- Linux `.deb`, `AppImage`, and `ghcr.io` CLI container distribution.

## Next — `1.0.0` Stable (Linux)
- [ ] Resolve final naming/trademark clearance for public distribution.
- [ ] Complete clean-VM installation and GUI/CLI verification across Debian and Ubuntu LTS releases.
- [ ] Re-run and publish full `1.0.0` benchmark suite results (`benchmarks/`).
- [ ] Publish `diffzero` CLI crate to `crates.io` (`cargo install diffzero`).

## Future
- [ ] Exclusion pattern support (`--exclude-name` / glob rules) in cached and Live Watch modes.
- [ ] Validate and support Windows and macOS desktop builds.
- [ ] Cross-platform file watcher backends (macOS FSEvents / Windows ReadDirectoryChangesW) for Live Watch.
- [ ] Exportable comparison reports (CSV / Markdown) from the desktop UI.

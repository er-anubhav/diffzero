> Beta.2 uses the shared DiffZero brand raster in the header, help panel and native viewport; the Debian launcher uses the matching SVG. Historical notes follow.

# DiffZero v0.9.6 — Desktop polish preview

The CLI comparison, cache, watcher and session source files are unchanged from v0.9.5. This update changes desktop styling only (plus keyboard navigation and a native window icon). The existing comparison, exclusion and session semantics remain unchanged.

Desktop changes:
- Compact single-row navigation, denser metrics and less vertical spacing.
- Options toggle hides worker count editing and exclusion controls by default; active rule count is always shown. No default exclusions are applied.
- Light/dark toggle with shared row, status and preview colors. Theme choice lasts for this run only; dark is the initial theme.
- Orbit mark in the header and native viewport icon (whether it appears in the system taskbar depends on platform/window manager; installer integration is not included).
- Ctrl+1/2 switch workspace, Ctrl+Enter compares files, Ctrl+F focuses the search when the file list is available, F1 opens shortcut help. Shortcuts are disabled while text input has focus or the folder chooser is open.

Build as before. Smoke-test both themes in empty, full-list, summary, folder picker, selected text preview and live-session views. Verify Options and developer preset, keyboard navigation, readability at minimum window size, and that an active worker continues after closing the UI. Run `cargo test` and `cargo test --manifest-path desktop/Cargo.toml`. A new unit test checks the native icon dimensions. No Rust compiler or GUI runtime is available in the authoring environment; compilation and visual validation remain required.

# DiffZero Desktop 0.9.1 preview

Native Rust desktop client built with egui/eframe (OpenGL). The existing CLI is a separate executable; no comparison algorithms were changed. No Electron, web server, or browser runtime is required. GUI dependencies do not affect the existing CLI build.

## Linux (Ubuntu/Debian)

Install the native development packages if needed:

```sh
sudo apt install build-essential pkg-config libgl1-mesa-dev libegl1-mesa-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev
```

From the root of this archive:

```sh
cargo test
cargo build --release
cargo test --manifest-path desktop/Cargo.toml
cargo build --release --manifest-path desktop/Cargo.toml
mkdir -p ~/.cache/diffzero
./desktop/target/release/diffzero-desktop --engine "$PWD/target/release/diffzero"
```

The engine flag is optional if `diffzero` is installed on PATH. Use a trusted DiffZero binary (0.8.3 or later). The application calls it directly with argument vectors, not shell commands. Enter absolute directory paths (no shell expansion of `~`).

## Smoke test

1. Compare two small test folders; verify added/right-only, removed/left-only, modified and unchanged counts against `diffzero LEFT RIGHT --json`.
2. Search and filter the results. Click a row and choose Inspect text to compare current file contents. Try a missing directory; the app must report the error and retain any prior snapshot as historical.
3. Compare Documents and Downloads. Scroll the virtualized list and check UI responsiveness; the CLI still materializes a complete JSON difference list and the desktop client stores it, so this is NOT the 3 MiB streaming-summary workload.
4. Select a session path such as the existing `~/.cache/diffzero/my-session` (enter the expanded path). Click Status. List sessions via their existing parent directory. For a new session use a non-existing name outside both compared roots; click Start, then wait for ready. Change a disposable file in one root and confirm summary counts update. Use Stop and Restart as needed.
5. Closing the GUI leaves the independent background workers running; stop them explicitly.

## Semantics and limits

- Exact comparisons are point-in-time snapshots from the CLI, not atomic filesystem snapshots. File rows do not update from the live session; click Compare exactly again to refresh them. Live sidebar reports are separate, eventually consistent and explicitly marked with freshness and report age at query time.
- No file writes, synchronization or copy/delete actions. Text inspection aligns UTF-8 lines in bounded previews (128 KiB and 250 lines per side, each displayed line limited to 1024 characters). Binary files, missing files, directories and symlinks show explanatory messages. Preview reads current content, not stored snapshot content; ordinary path validation is not a security sandbox against concurrent hostile path replacement. Session operations may create private state and logs outside the roots. Metadata-assisted session startup is opt-in.
- GUI renders only visible rows, but the complete snapshot and filtered indices reside in memory. Search is case-insensitive substring matching; large filters can briefly block UI. Session/compare subprocess calls execute on worker threads; a running exact comparison is not cancellable from this preview.
- Desktop one-shot comparisons are intended for Linux and Windows; background sessions are Linux-only. Windows build/runtime and Linux GUI runtime must still be validated.
- The separate desktop crate includes three model tests and three new preview tests and a CI build/test job. No Rust toolchain or display available in the authoring environment; compilation and UI behavior unverified there.

## Changes in 0.9.1

- Separate Compare and Live sessions pages; expanded spacing, contrast, and summary cards.
- Session auto-polling runs only while the Live sessions page is visible. Background workers continue independently.
- Bounded text diff is performed off the GUI thread. File rows remain snapshot results, not live file changes.
- The CLI engine is intentionally unchanged at 0.9.0. Desktop version is 0.9.1.
- Directory paths are still entered manually.

## v0.9.2 — Compact comparison workspace

- Compare files: exact snapshot with all difference paths, search and inspection.
- Quick summary: existing exact streaming engine (`--json --summary --stream-summary`), returning only counts. No rows are retained or available to search. This is distinct from a metadata-assisted cache or a live session.
- Both modes show engine time and request time (process launch, JSON transfer, parsing and validation); the latter excludes UI filtering and painting.
- Browse opens a built-in read-only folder chooser; navigate, then choose the current folder. The chooser lists local subdirectories synchronously, so slow or very large directories may briefly pause the UI. Hidden folders are optional; symlink aliases can be typed manually. It is not a system-native dialog.
- Swap folders, compact left-aligned rows, alternating backgrounds and double-click text inspection. The original preview limits and snapshot semantics are retained.
- Full-list mode still retains all difference paths in memory. Virtualized rendering is not a paginated data store. Live summaries remain separate; no live individual path feed has been added.

Benchmark the existing engine modes on the same stable trees from the repository root:

```sh
python3 benchmarks/desktop_modes.py --left ~/Documents --right ~/Downloads --runs 5
```

This measures CLI wall time and JSON payload size, not GUI paint time or RAM. Both modes must agree on all counters. No changes to engine Rust source were made in this version.

## v0.9.3 — Folder navigation and explicit summary strategies

Compare files opens the snapshot in Folders mode: click a virtual group to drill into matching descendant paths; Root/Up return to ancestors. All paths restores the flat results. Search and status filters apply globally before grouping; changing filters returns to the root. A folder's own difference record, if present, is shown separately from its descendant group. Group rows are not filesystem entries and do not claim presence on either side. Empty or unchanged folders may not appear in this differences-only view. Folder navigation uses the retained snapshot, not another disk scan. The view preparation timing covers filtering/grouping but excludes rendering. The entire result is still retained in memory; regrouping is linear in the number of filtered results and runs on the UI thread.

Summary uses standard exact traversal without change-path output. Low-memory summary uses the existing opt-in streaming traversal. Neither guarantees faster wall time; use `python3 benchmarks/desktop_modes.py --left ~/Documents --right ~/Downloads --runs 6` to compare all three strategies on stable roots.

The core engine source is unchanged; this is a desktop-only refinement. No Windows live support or exclusions are added in this release.

## v0.9.4 exclusion controls

Enter comma-separated exact entry names or select Developer preset. Rules
apply to all three one-shot modes, not live sessions. The snapshot header
records applied rules even if the input subsequently changes. Clear the
rules and rerun to compare all entries. Rebuild both the CLI and desktop
for this version; the desktop validates the engine's reported scope.

## v0.9.5 — Recent live event preview

The Live sessions tab shows the most recently published event batch from a v0.9.5
path-index session, with relative paths and status at the event generation. The
preview is bounded and historical, not a complete live file list. Existing status
polling (once per second while enabled) is retained. Restart an old worker with
the updated engine to see this field. The snapshot workspace is unchanged.

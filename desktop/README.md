# DiffZero Desktop

Native Rust GUI using egui/eframe and OpenGL. The desktop invokes the engine directly using argument vectors. See [build instructions](../RELEASE.md).

```sh
cargo build --release
cargo build --release --manifest-path desktop/Cargo.toml
./desktop/target/release/diffzero-desktop --engine "$PWD/target/release/diffzero"
```

Run from the repository root. Choose absolute directory paths or use Browse. Compare files retains the detailed list; Summary and Low-memory summary retain only counts. Navigate folders or all paths, filter results and inspect bounded UTF-8 text previews. Options contains worker count and explicit exact-name exclusions. Live sessions have a separate page and do not refresh the snapshot list. Stop background workers explicitly; closing the window leaves them active.

Shortcuts: Ctrl+1 Compare, Ctrl+2 Live sessions, Ctrl+Enter Compare files, Ctrl+F search, F1 help. Light/dark choice resets on restart. Preview reads current contents, not snapshot bytes; binary and oversized files have limited inspection. Full lists occupy memory despite virtualized rendering. Windows runtime remains unvalidated. See [desktop history](../docs/DESKTOP-HISTORY.md) for detailed development notes and smoke scenarios.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/wordmark-dark.png">
    <img src="branding/wordmark-light.png" alt="DiffZero" width="360">
  </picture>
</p>

<h3 align="center">Find the difference. Not the delay.</h3>
<p align="center">Fast, incremental, local directory comparison — built in Rust.</p>

<p align="center">
  <img alt="Version" src="https://img.shields.io/badge/version-1.0.0--beta.2-3B82F6">
  <img alt="Platform" src="https://img.shields.io/badge/platform-Linux-0B1220">
  <img alt="License" src="https://img.shields.io/badge/license-MIT-A855F7">
</p>

> **Private beta candidate.** Linux is the tested target; Windows support is not yet validated. Public distribution is pending naming clearance and release validation. Developed under the working name DiffZero, formerly OrbitDiff.

## See DiffZero in action

<p align="center">
  <img src="docs/assets/demo.gif" alt="DiffZero desktop demonstration — compare two folders, inspect side-by-side diffs, and open Live Watch" width="880">
</p>

### Desktop comparison workspace
Browse differences by folder or flat path, filter by **Added**, **Removed**, or **Edited**, and search relative paths instantly.

![DiffZero desktop comparison workspace](docs/assets/desktop-workspace.png)

### Side-by-side file differences
Inspect bounded UTF-8 text differences side by side with line numbers and clear read-only indicators.

![DiffZero side-by-side file differences](docs/assets/side-by-side-diff.png)

### Live monitoring in action
Track live counts in the background on Linux via native filesystem watches (`inotify`) without rescanning the entire tree.

![DiffZero live monitoring](docs/assets/live-monitoring.png)

## Why DiffZero?

Comparing the same large directory trees repeatedly should not require reading all the same bytes every time. DiffZero combines exact one-shot comparison with opt-in metadata-assisted caching and an event-driven live index. Use the native desktop interface for exploration, or the CLI for scripts and automation.

- **Exact comparison:** match relative paths, entry types, regular-file bytes and symlink targets.
- **Low-memory summary:** traverse and count without retaining a full difference list.
- **Incremental monitoring:** refresh notified paths or affected subtrees, with periodic full reconciliation and recovery from detected event loss.
- **Persistent checkpoints:** optionally reuse verified file pairs after restart on trusted local filesystems.
- **Desktop workspace:** folder navigation, search, status filters, bounded text previews and light/dark themes.
- **Local background sessions:** start, query, list, stop and restart independent Linux workers.
- **Developer exclusions:** skip exact entry names such as `target` or `.git` before snapshot traversal. No exclusions by default.

## Performance at a glance

| Historical workload | Result |
|---|---:|
| Cached comparison of unchanged 8 GiB dataset vs GNU diff | 4,091× ratio of median times |
| Nested edit in 100K indexed file pairs | 2.44 ms median live update |
| Live session query, 100K file pairs | 0.632 ms median |
| Streaming summary, mostly unmatched ~421K entries | 210.60 ms median |
| Streaming peak resident memory, separate run | 3.06 MiB |
| Checkpoint-assisted 8 GiB restart, one changed pair | 24.33× median paired speedup |

These are historical results from specific workloads on one Linux laptop, not independent measurements of beta.2. Cached comparisons and live queries do different work from fresh byte comparisons. See [benchmark methodology and limitations](docs/BENCHMARKS.md) for baselines, commands and exact timings.

## Install on Linux

Download the **AppImage** or **Debian package** from [GitHub Releases](https://github.com/er-anubhav/diffzero/releases/tag/v1.0.0-beta.2):

- **AppImage (x86-64):**
  ```sh
  chmod +x DiffZero-1.0.0-beta.2-x86_64.AppImage
  ./DiffZero-1.0.0-beta.2-x86_64.AppImage
  ```
- **Debian / Ubuntu (`.deb`):**
  ```sh
  sudo apt install ./diffzero-beta_1.0.0.beta.2_amd64.deb
  diffzero-desktop-beta
  ```

Or launch **DiffZero Beta** from the application menu. The installed CLI is `diffzero-beta`; the source-built executable is `diffzero`. Existing OrbitDiff installations are not overwritten.

- **Docker CLI (`ghcr.io`):**
  ```sh
  docker run --rm -v /path/to/left:/left:ro -v /path/to/right:/right:ro ghcr.io/er-anubhav/diffzero:latest /left /right
  ```

## Build from source

Use stable Rust, Python 3.11+ for packaging, and the native libraries listed in [RELEASE.md](RELEASE.md).

```sh
cargo test
cargo build --release
cargo test --manifest-path desktop/Cargo.toml
cargo build --release --manifest-path desktop/Cargo.toml
./desktop/target/release/diffzero-desktop --engine "$PWD/target/release/diffzero"
```

## CLI quick start

The following commands use the source-built engine. Replace `./target/release/diffzero` with `diffzero-beta` for a packaged installation.

```sh
# Full exact comparison
./target/release/diffzero ./left ./right
# Low-memory exact counts
./target/release/diffzero ./left ./right --summary --stream-summary
# Structured output, skipping generated files and dependencies
./target/release/diffzero ./left ./right --json --exclude-name=target --exclude-name=node_modules
```

Exit status: `0` identical, `1` differences, `2` error. Right-only entries are `added`; left-only entries are `removed`. Directories count as entries too.

For live monitoring on Linux:

```sh
mkdir -p -m 700 ~/.cache/diffzero
./target/release/diffzero --session-start ~/.cache/diffzero/demo ./left ./right --threads 4 --watch-batch-ms 2
./target/release/diffzero --session-status ~/.cache/diffzero/demo
./target/release/diffzero --session-stop ~/.cache/diffzero/demo
```

Use a new session name and keep the session directory outside both comparison roots. `ready` means no known pending changes, not an atomic snapshot. Closing the desktop does not stop workers. See the [architecture notes](docs/ARCHITECTURE.md) for state and consistency boundaries.

## Desktop

Choose two directories, then select **Compare files**, **Summary**, or **Low-memory summary**. Browse the hierarchy or switch to All paths. Search and filter differences, and inspect supported text files. The Live sessions workspace is independent of the snapshot view.

[Desktop guide](desktop/README.md) · [Brand assets](branding/GUIDELINES.md)

## Scope and safety

DiffZero does not synchronize, merge, copy or delete compared files. Explicit caches, sessions and logs write state outside the compared roots. Exact mode assumes stable trees and is not an atomic filesystem snapshot. Cache/checkpoint modes trust metadata and are not security or integrity proofs. Live results are eventually consistent; periodic verification is retained. Exclusions are exact case-sensitive names and are currently unsupported in live or cached mode. Full-list desktop mode retains results in memory. Windows builds and live monitoring are not supported release claims.

## Development and release

[Architecture](docs/ARCHITECTURE.md) · [Benchmarks](docs/BENCHMARKS.md) · [Release checklist](docs/RELEASE-CHECKLIST.md) · [Build and packaging](RELEASE.md) · [Contributing](CONTRIBUTING.md) · [Historical development notes](docs/DEVELOPMENT-HISTORY.md)

Licensed under the [MIT License](LICENSE). An Orbitron Labs project. The original copyright notice is retained.

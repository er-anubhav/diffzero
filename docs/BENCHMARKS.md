# Benchmark evidence and reproduction

All numbers below are developer-reported historical Linux runs, before the DiffZero rename. They have not been independently reproduced or remeasured on beta.2. Hardware: Intel Core i5-1135G7 (4 cores, 8 threads), 7.6 GiB reported RAM, WD PC SN530 NVMe 512 GB. Exact OS/kernel, compiler and power settings were not captured for every historical run.

| Version and workload | Baseline median | Optimized median | Interpretation |
|---|---:|---:|---|
| v0.1, 32 × 128 MiB files per tree (8 GiB total), unchanged, 5 runs | GNU diff 7441.39 ms | Cached 1.82 ms | 4091.54× ratio of medians; verified-cache reuse vs full baseline |
| Same test, full verification | GNU diff 7441.39 ms | Full 3730.37 ms | ~1.99× ratio; no persistent cache |
| v0.1, same-size edit, same dataset | GNU diff 7692.62 ms | Cached 3.67 ms | 2094.75× ratio; initial verified scan excluded |
| v0.4, ~421K mostly unmatched paths, warmed, 10 trials | v0.3 443.41 ms | Streaming summary 210.60 ms | 2.11× median paired speedup; separate time -v sample 3136 KiB peak RSS |
| v0.7, 100K nested pairs, 10 edits | v0.6.1 1138.74 ms | Path index 2.44 ms | ~467× ratio across separate stress runs; not a paired A/B |
| v0.8, 100K pairs, 20 idle status queries | Not measured | 0.632 ms | CLI startup and IPC; no new filesystem scan |
| v0.8.2, 32 × 128 MiB per tree, one offline changed pair, 5 trials | Exact restart 3635.23 ms | Checkpoint 152.01 ms | 24.33× median paired speedup; metadata-assisted restart |
| v0.9.4, developer exclusions, 6 rotated trials | Full list 55.72 ms | Streaming 23.61 ms | 2.29× median paired speedup; 38,086 differences, same scope |

## Reproduce on the current candidate

Build the release engine first. Python 3.11+, GNU diffutils and sufficient temporary disk space are needed. These commands are from the current harnesses, not a promise of identical results.

```sh
cargo build --release
RAYON_NUM_THREADS=4 python3 benchmarks/compare.py --files 256 --mib 4 --runs 5
RAYON_NUM_THREADS=4 python3 benchmarks/compare.py --files 32 --mib 128 --runs 5
python3 benchmarks/diffzero_watch_stress.py --files 100000 --runs 10 --path-index
python3 benchmarks/session.py --files 100000 --runs 20
python3 benchmarks/checkpoint.py --files 32 --mib 128 --runs 5
```

`compare.py` compares GNU `diff -qr --no-dereference`, exact engine, warmed verified cache and explicit refresh. It generates separate trees, warms the operating-system cache and checks results after edits. The 8 GiB case needs at least 8 GiB plus overhead free. Initial scan is reported separately. The stress test compares live counts with Python and exact-engine results. Session queries measure already-maintained summary state. Checkpoint tests include a changed offline pair, restored mtime and corruption fallback.

For stable, non-sensitive test roots:

```sh
python3 benchmarks/desktop_modes.py --left /path/to/test-left --right /path/to/test-right --runs 6
```

Repeat with exclusions as a separate workload. The script rotates order and validates counts, but does not time GUI rendering. Do not use personal directories for published path listings.

## Reporting rules

Record release commit, both Cargo lockfiles, `rustc -Vv`, `cargo -V`, `diff --version`, OS/kernel, CPU, RAM, storage/filesystem, power mode, worker count, dataset sizes, overlap, change distribution, cache state, timing scope and output format. Retain raw trial logs. Report median, ranges and paired speedups when available. Measure memory separately (e.g. `/usr/bin/time -v` on Linux), and specify whether it covers CLI, GUI, or worker. Avoid comparing filtered vs unfiltered results as equal work. Do not label warm OS-cache measurements cold-disk tests. Validate identical result semantics; GNU diff and DiffZero do not report all entry types and counts identically in general. No WinMerge or Meld head-to-head result is available. Do not advertise a universal 20× or 4,091× claim.

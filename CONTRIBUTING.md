# Contributing

DiffZero is a read-only comparison utility in beta. Contributions should preserve correctness and clear consistency boundaries.

Use minimal reproducible examples with disposable folders. Include OS, filesystem, release version, exact command, expected vs actual results, exit code and sanitized logs. Do not include private filenames or session metadata in public issues. For potential security problems, use a private maintainer channel once one is established rather than publishing exploit details.

Before submitting a change, run `cargo test` and `cargo test --manifest-path desktop/Cargo.toml`. For watcher or session changes, run the relevant harnesses under `benchmarks/` on Linux. Report performance changes against the same workload and verify comparison counters. Include regression tests for fixes, and keep new dependencies justified. Do not weaken exact verification, event-loss handling or read-only behavior just to improve timings.

See [architecture](docs/ARCHITECTURE.md) and [benchmark methodology](docs/BENCHMARKS.md).

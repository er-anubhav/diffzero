## Summary
<!-- Briefly describe what this PR changes and why. -->

## Type of Change
- [ ] Bug fix
- [ ] Feature / UX improvement
- [ ] Performance / benchmark improvement
- [ ] Documentation / packaging

## Verification Checklist
- [ ] `cargo test` passes
- [ ] `cargo test --manifest-path desktop/Cargo.toml` passes
- [ ] Preserves DiffZero's strictly read-only guarantees (no file modification, sync, or deletion)
- [ ] Regression tests included for bug fixes
- [ ] For watcher, cache, or performance changes: relevant `benchmarks/` harness run and reported on the same workload

# Architecture

```mermaid
flowchart TD
  U[Desktop egui client] -->|argument vectors / JSON| C[CLI]
  C --> E[Exact snapshot engine]
  E --> S[Concurrent tree scans]
  S --> M[Sorted merge and parallel byte comparison]
  E --> L[Streaming summary alternative]
  E --> B[Optional metadata cache]
  C --> W[Linux background session worker]
  W --> N[Native filesystem notifications]
  N --> I[Branch or path index]
  I --> P[Periodic exact reconciliation and loss recovery]
  I --> Q[Private Unix socket status]
  Q --> C
  W --> K[Optional startup checkpoint]
```

## Source map

| File | Responsibility |
|---|---|
| `src/main.rs` | CLI parsing, directory scanning, exact comparison, exclusions, streaming summary and report serialization |
| `src/binary_cache.rs` | Compact cache encoding and validation |
| `src/watch.rs` | Native watch orchestration, batching, branch index and loss recovery |
| `src/watch_paths.rs` | Path-level comparison index, subtree invalidation and startup checkpoints |
| `src/session_ipc.rs` | Session configuration, ownership, freshness and status endpoint |
| `src/session_manager.rs` | Linux background worker lifecycle |
| `desktop/src/` | Separate egui/eframe client, model, picker, text preview and theme |
| `tests/`, `benchmarks/` | CLI tests, independent oracles, performance and lifecycle harnesses |

## Comparison and consistency

Exact mode compares entries by relative path and type, and regular-file content when needed. One-sided paths and different-size files can be classified without reading payload bytes. A sorted merge and parallel comparisons avoid needless work. Streaming mode counts entries without retaining a complete change list. Explicit cache and checkpoint reuse is based on metadata, not proof of byte identity; use exact verification for untrusted data.

Live workers maintain a branch or path index after installing native watches. A single notified file may refresh only that path; subtree changes and detected hardlink cases can require larger reconciliation. Lost events invalidate the prior summary and trigger bounded recovery. Reports are eventually consistent. A status query returns existing state with freshness, generation, age, process identity and optionally a bounded recent-event preview. That preview is not a complete change history. The GUI snapshot file list is separate from live summaries. Checkpoints persist previously compared file-pair metadata at startup, not the full index or a journal. Exact restart remains the default.

## Boundaries

The local session directory and same-user process are the trust boundary. No network server or cloud service is required. No synchronization or automatic file removal is implemented. Stable directory trees are required for a reliable exact comparison; concurrent hostile path replacement is outside the safety model. See the historical notes for detailed compatibility and CLI semantics.

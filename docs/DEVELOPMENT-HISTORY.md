# DiffZero 1.0.0-beta.2 — Linux beta candidate

![DiffZero](../branding/wordmark-light.png)

Beta.2 introduces the new DiffZero identity in the desktop header, help panel, window and launcher. See [brand guidelines](../branding/GUIDELINES.md).

See [RELEASE.md](../RELEASE.md) for Debian/Ubuntu packaging, installation, benchmark evidence and release gates. The comparison algorithms are unchanged from the OrbitDiff v0.9.6 engine. DiffZero is the new working name. The sections below are historical development notes; command names have been updated for this beta. Historical benchmarks were measured under the original name.

# DiffZero v0.9.6 — Desktop polish preview

The CLI comparison, cache, watcher and session source files are unchanged from v0.9.5. This update changes desktop styling only (plus keyboard navigation and a native window icon). The existing comparison, exclusion and session semantics remain unchanged.

Desktop changes:
- Compact single-row navigation, denser metrics and less vertical spacing.
- Options toggle hides worker count editing and exclusion controls by default; active rule count is always shown. No default exclusions are applied.
- Light/dark toggle with shared row, status and preview colors. Theme choice lasts for this run only; dark is the initial theme.
- Orbit mark in the header and native viewport icon (whether it appears in the system taskbar depends on platform/window manager; installer integration is not included).
- Ctrl+1/2 switch workspace, Ctrl+Enter compares files, Ctrl+F focuses the search when the file list is available, F1 opens shortcut help. Shortcuts are disabled while text input has focus or the folder chooser is open.

Build as before. Smoke-test both themes in empty, full-list, summary, folder picker, selected text preview and live-session views. Verify Options and developer preset, keyboard navigation, readability at minimum window size, and that an active worker continues after closing the UI. Run `cargo test` and `cargo test --manifest-path desktop/Cargo.toml`. A new unit test checks the native icon dimensions. No Rust compiler or GUI runtime is available in the authoring environment; compilation and visual validation remain required.

# Desktop update v0.9.1

The desktop UI has been revised and now includes bounded UTF-8 text inspection. The CLI engine is unchanged at v0.9.0. See [desktop/README.md](../desktop/README.md).

# Desktop preview v0.9

The CLI engine from v0.8.3 is retained. A separate native Rust desktop application is included in [`desktop/`](../desktop/README.md). See its README for build instructions, smoke tests, and limitations. Live session summaries and exact snapshot file lists are deliberately separate.

# DiffZero

A Rust directory comparison engine for Windows and Linux. The initial goal is a measurable 20× speedup on repeated comparisons against a full-content baseline, not a universal 20× claim.

## Build

Install stable Rust from https://rustup.rs/ (Windows may also need the MSVC C++ build tools). From the project directory:

```sh
cargo test
cargo build --release
```

Linux: `./target/release/diffzero --help`
Windows PowerShell: ` .\target\release\diffzero.exe --help`

## Usage

```sh
# Exact comparison of stable directory trees, no cache
./target/release/diffzero ./left ./right
# Initial verified comparison and later incremental runs
./target/release/diffzero ./left ./right --cache ./comparison.cache.json
./target/release/diffzero ./left ./right --cache ./comparison.cache.json
# Recheck all matching file pairs, replacing the cache
./target/release/diffzero ./left ./right --cache ./comparison.cache.json --verify
# Summary without listing every difference
./target/release/diffzero ./left ./right --summary --threads 4
# Structured output and custom worker count
./target/release/diffzero ./left ./right --json --threads 4
```

Exit codes: 0 identical, 1 differences, 2 runtime error (argument errors are also 2). The cache must be outside the two trees, and its parent must exist. Use a dedicated cache filename; the tool replaces that file. The compared files are not modified. `added` means present only on the right; `removed` means present only on the left. Directories are counted as entries as well. Comparison is by relative path (case-sensitive), entry type, regular-file bytes and symlink target. No permission, ownership, timestamp-only, ACL or alternate data stream comparison. JSON `bytes_read` counts file payload bytes actually read, excluding cache and filesystem metadata.

## Engine

1. Scan both directory trees concurrently; record entry type. Obtain regular-file stamps only for paths common to both trees (Windows still inspects metadata during enumeration to reject unsupported reparse points).
2. Merge the sorted directory maps in linear time, counting one-sided entries directly without allocating a comparison job for each. For same-size file pairs without reusable results, compare exact bytes in parallel, stopping early at a mismatch. Different sizes need no content reads.
3. If an explicit cache is enabled, reuse prior equal/different results only when both file stamps match. Persist a versioned JSON cache atomically in its own directory, skipping writes for unchanged pairs.
4. Produce a deterministic change list (or omit paths with `--summary`) and counters for cache hits, checked pairs, bytes and elapsed time.

### Correctness boundaries

The default no-cache mode and `--verify` read matching same-size files regardless of cached stamps. The opt-in cache is a metadata heuristic, not a filesystem journal or proof of content identity. Timestamps can be preserved or have coarse resolution; Windows stamps in particular do not include file ID/change time. Untrusted caches, restored timestamps, some network filesystems, or simultaneous changes can cause false cache hits. Use `--verify` or no cache for important or untrusted comparisons. Directory trees should remain stable during the scan; this is not an atomic filesystem snapshot. No symlink traversal is intended, but this is not hardened against adversarial path changes. Non-UTF-8 paths and special files are rejected; Windows non-symlink reparse points are rejected. Cache files may contain paths and metadata; keep them private. No GUI, syncing or automatic deletion is implemented. Experimental Linux live mode is described below.

## Benchmark (Linux)

```sh
python3 benchmarks/compare.py --files 256 --mib 4 --runs 5
```

Requires Python 3 and GNU diffutils; the default dataset needs about 2 GiB free space. Optional `--workdir /path/to/disk` selects the test filesystem. The script creates separate identical files, then measures identical and sparse-edit comparisons. Use `--kib 4` for small files, or `--edit-position middle` / `--edit-position last` for late mismatches. It records the initial scan separately and reports medians for GNU `diff -qr`, full DiffZero verification without cache, a cached DiffZero run, and explicit cache refresh including its durable write. Cached output is checked against full verification and expected modifications. It includes process startup, filesystem traversal and cache overhead, and uses warm OS caches (not cold-disk measurements). It does not claim feature parity with WinMerge or measure it. Windows benchmarking against WinMerge is a subsequent task.

## Development status

v0.3 experimental source update: deferred file metadata, direct one-sided entry accounting, per-phase JSON timings, and a shared-dataset A/B harness. Prior v0.2 update: linear sorted-map merge, reusable comparison buffers, summary-only mode, buffered output, and expanded benchmarks. v0.1 and v0.2 were run on a Linux laptop; v0.3 is not compiled or benchmarked in the authoring environment, which lacks Rust. Run cargo test and cargo build --release before benchmarking. Existing v1 JSON cache format remains compatible. JSON reports now include summary_only; in summary mode changes is empty even if differences exist. GitHub Actions is configured to build and test Linux and Windows on push. No published release yet. Future steps: compact cache, larger and more varied benchmarks, Windows USN Journal, Linux watcher with overflow recovery, then GUI.

MIT license (proposed initial project license).

## Paired A/B benchmark (v0.2 vs v0.3)

Run from v0.3 after building both releases:

```sh
python3 benchmarks/ab.py --old ../diffzero-v0.2/target/release/diffzero --left ~/Documents --right ~/Downloads --runs 10
python3 benchmarks/ab.py --old ../diffzero-v0.2/target/release/diffzero --files 10000 --kib 4 --overlap 100 --runs 10
```

Use `--cached` for a separate warm-cache test, or `--overlap 0` for disjoint synthetic trees. Both versions use identical JSON summary output mode, a common dataset, independent caches, balanced order, and validation of counts and comparison metrics. JSON phase timings are internal milliseconds, excluding output. Existing JSON cache schema unchanged. Deferred metadata is expected to help Linux one-sided trees most; Windows may perform additional metadata calls for matched paths. No speedup is yet claimed.

## v0.4 experiment: streaming tree summary

The default engine is unchanged in behavior. `--summary --stream-summary` selects an experimental no-cache engine. It compares immediate child names per shared directory, counts unmatched descendants without retaining global path records, and retains only matched regular-file paths for the existing exact comparison engine. Independent top-level directory branches use Rayon; deep branches are walked iteratively. A single dominant branch or a huge flat shared directory can limit the benefit. The `scan` phase includes local name matching; `merge` is zero for this engine. `--stream-summary` requires `--summary` and rejects `--cache`. The existing JSON cache and detailed change list remain available using the default engine. No additional dependencies.

```sh
cargo test
cargo build --release
python3 benchmarks/ab.py --old ../diffzero-v0.3/target/release/diffzero --left ~/Documents --right ~/Downloads --runs 10 --stream
python3 benchmarks/ab.py --old ../diffzero-v0.3/target/release/diffzero --files 10000 --kib 4 --branches 16 --overlap 0 --runs 10 --stream
python3 benchmarks/ab.py --old ../diffzero-v0.3/target/release/diffzero --files 10000 --kib 4 --branches 16 --overlap 100 --runs 10 --stream
/usr/bin/time -v ./target/release/diffzero ~/Documents ~/Downloads --summary --stream-summary --threads 4
```

The same correctness boundaries as the default engine apply. The experimental engine is uncompiled and unbenchmarked in the authoring environment. Run the new nested/type-change, symlink and CLI flag tests before comparing performance. v0.3 user measurements showed a 2.26x paired median traversal speedup over v0.2, while cached small-file performance remained variable. Binary cache experiments are deliberately deferred to isolate the scanner change.

## v0.5 experimental binary cache

The default JSON cache and v0.4 streaming summary engine are unchanged. Opt in with
`--binary-cache` alongside `--cache PATH`. Use a separate cache path for each format;
`--verify` can explicitly rebuild a cache in the selected format. Binary files use
versioned little-endian records, platform/root identifiers, the same metadata stamps,
and a non-cryptographic corruption checksum. They are for trusted local use only;
metadata validation does not replace full verification. The binary loader reads the
whole cache into memory, which may increase peak RSS on very large caches. Windows
uses its existing metadata semantics. No new dependencies.

Compare JSON and binary using the same executable, dataset and worker count:

```sh
cargo test
cargo build --release
python3 benchmarks/ab.py --old target/release/diffzero --new target/release/diffzero \
  --files 10000 --kib 4 --cached --binary-cache --runs 20
```

The harness reports both phase medians and cache sizes, excludes priming and checks
identical counters. It measures unchanged cached runs, not cold-cache or changed-file
performance. Keep the original JSON path separate from the binary cache path.

## v0.6 experiment: live branch index (Linux only)

`--watch --summary` starts a long-running live comparison. Add `--json` for
newline-delimited update objects; the schema differs from one-shot reports.
Ctrl-C stops the process. It registers recursive native watches using `notify`,
performs an initial exact comparison, and retains per-top-level-branch counts.
Events invalidate affected branches; only those branches are rescanned and their
matching file contents verified. Flat files count as individual branches. A
15 ms event batching window is included in update latency. Every 60 seconds
(default, configurable with `--reconcile-seconds`) a full exact reconciliation
is performed. Backend errors, reported lost events, queue overflow, or a
replaced root cause termination rather than silently reusing the previous state.
No cache or streaming flag may be combined with watch mode. Existing one-shot
modes are unchanged; Windows watch mode is intentionally rejected.

Live results are **eventually consistent observations, not atomic snapshots**.
Events may be delayed, omitted (e.g. memory-mapped writes or external hardlink
aliases), or arrive during a refresh. Periodic reconciliation limits stale
state on quiescent local trees but does not guarantee a strict freshness bound.
Watches on newly created directories can race with writes; a full reconcile
checks current contents. A dominant top-level branch may make updates expensive.
Use a one-shot no-cache comparison for important verification; do not rely on
watch mode for auditing, adversarial trees or network filesystems. Linux watch
limits may prevent startup. The prototype is not a persistent disk index, and
must be running to receive notifications. Stop/restart if the root or watch
configuration changes. No reported performance claim yet.

```sh
cargo test
cargo build --release
python3 benchmarks/watch.py --files 10000 --runs 20
python3 benchmarks/watch.py --files 100000 --runs 10
./target/release/diffzero ./left ./right --summary --watch --threads 4
```

The harness uses a flat synthetic tree and verifies each alternating same-size
edit against an independent no-cache streaming comparison. Initial setup is
reported separately. Event-to-report latency and fresh one-shot latency are
different operations; don't claim they have equivalent consistency guarantees.
The source is uncompiled in the authoring environment. Existing 12 integration
tests and a new branch-index unit test should be run before watch benchmarks.

## v0.6.1 experimental watcher hotfix

Uses notify 9.0 and its native event-kind filtering on Linux: CORE plus
close-after-write, without read/open events, and disables recursive symlink
following. This aims to reduce self-generated inotify events during startup.
A reported rescan/lost-event signal or overflow of the application queue now
invalidates the session, drops the native watcher, reinstalls it and rebuilds
the entire index. At most two recovery attempts are allowed per invocation.
Diagnostics go to stderr; the next successful summary has reason `recovered`
and the generation remains monotonic. Consumers must treat previous results as
stale on an invalidation warning. Other backend and filesystem errors still
stop the process. Root identity is checked across retries. Recovery is not an
atomic snapshot; events may still arrive during scanning or be delayed.

If the native watcher cannot operate, explicitly use `--watch-poll-seconds 2`
with `--watch --summary`. This performs an exact scan, emits a `poll` update,
then sleeps for the requested interval; it is not event-driven. The scan time
is additional to the interval. It does not change any kernel settings.

The default batch window remains 15 ms. `--watch-batch-ms 2` is experimental;
smaller windows may trigger extra refreshes during bursts. `watch.py` accepts
`--batch-ms 2` to measure this separately. Run with stable roots; don't redirect
watch output into either compared directory. The dependency upgrade requires a
recent Rust toolchain (use stable). No Rust compiler is available in the
source-authoring environment; the patch and regression unit test are uncompiled.

```sh
cargo test
cargo build --release
./target/release/diffzero ~/Documents ~/Downloads --summary --watch --threads 4
python3 benchmarks/watch.py --files 10000 --runs 20 --batch-ms 2
```

Linux diagnostics (read-only):
`sysctl fs.inotify.max_queued_events fs.inotify.max_user_watches fs.inotify.max_user_instances`

## v0.7 experimental per-path live index (Linux)

The default branch-based watcher and all one-shot modes are retained. Opt in:

```sh
diffzero LEFT RIGHT --summary --watch --watch-paths --threads 4 --watch-batch-ms 2
```

The path index records one exact status per union path plus directory flags on both sides. An event on a stable leaf invalidates its pair; subtree events refresh the relevant subtree. Ancestor directory/type changes promote the scope, and overlapping scopes are coalesced. Counts are updated by removing old records and inserting verified replacements. A detected write to a multiply linked regular file triggers a full rebuild to account for aliases. Hardlinks modified via unwatched names still need reconciliation. Periodic reconciliation and bounded lost-event recovery are inherited from v0.6.1. JSON lines expose `indexed_paths` and `refreshed_paths` (the latter counts coalesced scopes on events, not the number of files read; full scans report index size); `refreshed_branches` in path mode counts affected top-level notification branches, not work performed.

The path index uses more memory and may take longer to initialize than branch mode. It is not persisted and has no daemon/socket. It is eventually consistent, not an atomic filesystem snapshot; no protection against adversarial concurrent symlink swaps, unreported writes, or all hardlink alias cases. Errors may terminate the session rather than publish inaccurate state. Root replacement still requires restart. Periodic scans continue. Windows watch is not supported.

Run the same disposable fixtures with both engines (separate sessions, not paired trials):

```sh
cargo test
cargo build --release
python3 benchmarks/diffzero_watch_stress.py --files 10000 --runs 20 --path-index
python3 benchmarks/diffzero_watch_stress.py --files 100000 --runs 10 --path-index
python3 benchmarks/diffzero_watch_stress.py --files 10000 --runs 20
```

Stress tests verify aggregate counts against an independent Python oracle and the exact engine. They do not inject kernel overflow. A final report timestamp is captured by a reader thread, independently of oracle runtime. Compare repeated runs on stable hardware; report initialization and memory overhead alongside latency. This release is an experiment and has not been compiled in the authoring environment.

## v0.7.1 experimental rebuild optimization

The path index now consumes its two sorted maps using a linear merge, avoiding
an intermediate union set, repeated key lookups, and duplicate key allocation.
Only matching regular files are sent to parallel content verification. Exact
verification, notification invalidation, periodic reconciliation and the
branch-mode fallback remain unchanged. This does not eliminate full scans or
change the reconciliation interval. Bulk-event performance remains a separate
optimization target.

Build with `cargo test && cargo build --release`. With both trees idle, run:

```bash
python3 benchmarks/reconcile.py --old ../diffzero-v0.7/target/release/diffzero \
  --left ~/Documents --right ~/Downloads --runs 5
```

The harness checks counts against the existing exact streaming engine, measures
startup wall time, periodic rebuild time and Linux peak resident memory, and
alternates version order. It reads but does not mutate the roots. Run on stable
non-overlapping directories. If there are active filesystem writers it may
abort rather than compare unlike states. This is not an overflow-injection test.

Repeat the existing nested mutation stress tests with `--path-index` before
adopting the update. No performance results are claimed until measured.

### v0.7.2: watcher loss validation (experimental)

The native callback now marks known rescan notifications immediately in an
atomic flag rather than enqueueing them behind ordinary events. The existing
bounded recovery policy remains: discard the old session, reinstall watches,
rebuild, and publish a `recovered` report. This narrows a race but is not an
atomic filesystem snapshot; loss that has not yet been delivered to the callback
cannot be detected by this flag.

On Linux, run `python3 benchmarks/overflow.py --rounds 2` after building release.
The harness pauses its own child process with SIGSTOP, issues distinct create/
delete pairs in disposable trees exceeding the configured kernel queue limit,
resumes it, checks recovery against an independent oracle and exact engine, then
checks a new live mutation. No kernel tuning or privileges are needed. It tests
end-to-end loss recovery, not isolation of kernel versus application queue loss;
intervening reports are counted, not asserted to be atomic. A timeout or exit
without recovery is a test failure. The existing two-retry budget is per process.
Run `--branch-index` to test the legacy watcher as well.

## v0.8 experimental local sessions (Linux)

The existing one-shot and watch commands are retained. A foreground watch can now
serve read-only live summaries over a Unix domain socket, without triggering a
new scan for each client. Run multiple sessions by using different directories.

```sh
mkdir -p "$HOME/.cache/diffzero"
diffzero ~/Documents ~/Downloads --summary --watch --watch-paths \
  --watch-batch-ms 2 --threads 4 --session-dir "$HOME/.cache/diffzero/session-1"
# in another terminal
diffzero --session-status "$HOME/.cache/diffzero/session-1"
```

The session directory must be new, with an existing parent, outside the compared
roots; short paths are needed for Unix sockets. It is created with permissions
0700 (subject to a restrictive umask). It contains `config.json` and `status.sock`.
The query emits JSON and returns 0 for `ready`, 1 for a non-ready state, and 2 for
an unavailable endpoint or error. `ready` means no known pending notifications at
publication, NOT an atomic filesystem snapshot. `last_report` is historical
unless freshness is `ready`, and even then the kernel can deliver notifications
later. The age refers to the most recent publication, not a guarantee of freshness.
During overflow the endpoint marks the previous report as invalid/recovering; the
existing bounded recovery algorithm rebuilds before publishing again. The socket
may remain after forced termination; a query to a stopped process fails, and a
new session requires a new directory. Never use a socket or directory from an
untrusted owner. Do not redirect watcher output into either compared tree.

This is a foreground session service, not a system-installed daemon. The config
is retained for manual restart but the full index is not persisted or reused;
restart requires a full verified initial scan. Windows IPC is not implemented.

```sh
cargo test
cargo build --release
python3 benchmarks/session.py --files 10000 --runs 20
python3 benchmarks/session.py --files 100000 --runs 20
python3 benchmarks/overflow.py --rounds 2
```

`benchmarks/session.py` measures end-to-end client process startup plus IPC and
validates summaries after four mutations against the exact engine. It checks
that duplicate directory creation fails and dead sessions cannot be queried.
It is not a crash-consistency or exhaustive concurrent query test. No new
runtime dependencies are introduced.

## v0.8.1: verified session restart (Linux)

Status responses retain protocol 1 and add `server_pid` and `instance_id`.
Generation numbers reset on restart; use the instance ID to distinguish runs.
The owner lock uses Linux `flock` and remains held for the service lifetime.
A stopped session can be reopened using the original roots and options plus
`--session-resume`. The existing configuration must match exactly. The new
process never loads a historical summary as live state: it installs watches,
rebuilds the index and reports freshness using the existing protocol.

```sh
diffzero ~/Documents ~/Downloads --summary --watch --watch-paths \
  --watch-batch-ms 2 --threads 4 --session-dir "$HOME/.cache/diffzero/session-1" \
  --session-resume
```

This also supports stopped v0.8 session directories. A live legacy socket or
held lock prevents resume. Only an owned Unix socket that refuses connections
is removed during resume. Use a private local directory and do not delete its
lock file while a service could be running. A failed initial creation may leave
an incomplete session directory; use a fresh name rather than overwriting it.
`Ctrl+C` or SIGKILL may leave the socket pathname, but no historical report is
served by a dead process. The new process performs a complete scan, not a
persistent index restore. No daemon management or cross-platform IPC is added.

```sh
cargo test
cargo build --release
python3 benchmarks/session_lifecycle.py
python3 benchmarks/session.py --files 100000 --runs 20
```

The lifecycle harness uses temporary directories, verifies SIGINT and SIGKILL
stop behavior, reopens the session after offline changes, validates live results
against exact comparisons and rejects conflicting session owners/configuration.

## v0.8.2 — experimental startup checkpoints (Linux)

The existing exact restart remains the default. With `--session-checkpoint`, a
path-index session saves a private binary file (`verified-pairs.bin`) beside
its session configuration. The checkpoint contains prior regular-file pair
comparison results and metadata stamps, not the full live index or a journal.

On resume, DiffZero installs the native watches, enumerates both current trees,
checks entry types and validates both file stamps (length, mtime, device, inode,
ctime). Matching stamps can reuse the previous comparison; changed/new pairs
are compared exactly. Directories, links and one-sided entries are reconstructed
from the current filesystem. The binary format is checksummed; corrupted regular
checkpoint files are ignored and replaced. A failed save is logged, not fatal.
Native event-loss recovery and periodic reconciliation still perform exact
rebuilds. The checkpoint is refreshed at startup only, not after every event.

**Safety boundary:** this mode is explicitly opt-in for trusted local filesystems
and private checkpoint files. Metadata equality is not mathematical proof of
content equality (e.g., restored disk images or filesystems with unusual metadata
semantics). Do not use it as a security/integrity proof. Use an ordinary exact
restart by omitting the flag when correctness requires fresh byte verification.
Status responses expose the selected startup verification policy. No atomic
filesystem snapshot is guaranteed. The checkpoint may add memory and startup
cost on small-file workloads; predominantly unmatched trees will not gain much.

```sh
mkdir -p ~/.cache/diffzero
./target/release/diffzero /path/a /path/b --summary --watch --watch-paths \
  --threads 4 --watch-batch-ms 2 --session-dir ~/.cache/diffzero/cp-session \
  --session-checkpoint
# Stop the process with Ctrl+C, then use the same options plus --session-resume.
python3 benchmarks/checkpoint.py --files 256 --mib 4 --runs 5
```

The benchmark alternates exact and checkpoint restart on the same stable trees,
changes the last byte of a file offline and restores its mtime, checks summary
counts against the exact engine, asserts that only the changed pair is reverified,
and checks recovery from a corrupt checkpoint. It times launch until the socket
reports ready, including watcher installation, enumeration and checkpoint I/O.

## v0.8.3: local background session management (Linux)

This is a per-session background worker model, not a central daemon or an OS
service. Each worker runs the same tested watcher as foreground mode. Session
state and logs are local. No automatic restart after reboot or process failure
is provided. Keep the session parent outside both compared roots and use a
short Unix socket path. Prefer a private parent directory.

```sh
mkdir -p ~/.cache/diffzero
chmod 700 ~/.cache/diffzero
diffzero --session-start ~/.cache/diffzero/project ~/Projects ~/Backup \
  --threads 4 --watch-batch-ms 2
diffzero --session-status ~/.cache/diffzero/project
diffzero --session-list ~/.cache/diffzero
diffzero --session-stop ~/.cache/diffzero/project
diffzero --session-restart ~/.cache/diffzero/project
```

Start defaults to path indexing; `--branch-index` selects the earlier engine.
`--session-checkpoint` is opt-in for start or restart (exact startup is the
default). Restart loads the saved roots, index mode, worker count, batching
window and reconciliation interval, then uses the existing exclusive ownership
and verification logic. It does not silently stop a currently running session.

Start returns JSON including the worker PID, instance ID, initial freshness and
a unique private log path. This confirms socket availability, not completion of
indexing. Query the status until `freshness` is `ready`. Start may fail before
or after returning if the watcher cannot initialize. Inspect the log. Logs are
not rotated automatically; remove old logs manually when no worker uses them.
List inspects direct child session directories and reports unreachable endpoints
as `unreachable`, not as a trusted offline summary. Stop verifies the Unix
peer credentials and instance identity, opens a Linux pidfd and sends SIGTERM
via that handle; it confirms process exit before reporting success. Requires
kernel pidfd support (Linux 5.3+ for pidfd_open, appropriate syscall permissions).
No force-kill fallback to a numeric PID. Configuration and checkpoint files
remain on disk after stopping; restart handles the stale socket. SIGTERM is
process termination, not a graceful checkpoint flush. No full index is saved
on stop. The same-user private directory is the trust boundary. Live status
remains eventually consistent.

```sh
python3 benchmarks/manager.py
python3 benchmarks/session_lifecycle.py
python3 benchmarks/session.py --files 100000 --runs 20
```

The manager test uses two independent temporary sessions, verifies live counts
against exact comparisons, tests duplicate ownership, stops/restarts one worker
without disturbing the other, and checks changes made while offline.

### v0.9.2 desktop update

Adds an in-app directory chooser, compact virtualized table, and a counts-only Quick summary mode using the existing streaming engine. See `desktop/README.md` for details and `benchmarks/desktop_modes.py` for a paired engine/JSON-output benchmark. Desktop compilation and visual verification are pending.

### v0.9.3 desktop update

The desktop adds folder drill-down navigation over the exact difference snapshot, an All paths toggle, global filters, and separate standard and low-memory summary options. The updated `benchmarks/desktop_modes.py` rotates all three comparison modes, validates counts, and reports CLI timing, payload and engine phases. See `desktop/README.md`. Core engine source is unchanged.

## v0.9.4 — Explicit snapshot exclusions (experimental)

All three one-shot modes accept repeatable `--exclude-name NAME` arguments.
Names are exact, case-sensitive entry basenames at any depth under either
root, including regular files, symlinks and directories. A matching directory
and all its descendants are omitted before traversal; roots themselves are
never excluded. This is not a glob, a path pattern or `.gitignore` syntax.
No names are excluded by default. The JSON report echoes `excluded_names`,
and text output labels the selected scope before the usual counters.

```sh
diffzero ~/Documents ~/Downloads --summary --stream-summary \
  --exclude-name=.git --exclude-name=target --exclude-name=node_modules
```

Cached and live/watch comparisons reject exclusions rather than risk mixing
scopes. Existing sessions remain unfiltered. The desktop has an editable
comma-separated list and an opt-in Developer preset; the snapshot shows the
rules actually applied, not the current text box contents. Entries with
commas or leading/trailing spaces require the CLI. Exclusions may hide real
differences; clear them for a full comparison. No files are removed.

Run `cargo test`, desktop tests, and `benchmarks/desktop_modes.py` with and
without exclusions on the same stable roots. The benchmark verifies that
all three strategies agree within each scope. Rust compilation and new
runtime tests were not performed in the packaging environment.

## v0.9.5 — Bounded recent live event preview (experimental)

Linux path-index sessions include an optional `recent_event` object in the existing
`--session-status DIR` JSON response. It includes the generation, number of distinct
notified relative paths, a truncation indicator, and up to 32 paths (at most 6144
raw UTF-8 path bytes) with comparison status at that generation. `null` status
means that the path is no longer indexed on either side. This is a bounded preview
of the latest event-driven report, not a complete list of current differences or an
operation history. Notifications need not enumerate every changed descendant or
hardlink alias. Periodic reports retain the historical preview; initialization,
full rescan and detected event loss clear it. Freshness remains eventually consistent.
The desktop Live sessions page displays this preview when present. Existing workers
must be restarted using the updated executable to expose the field. Branch-index
sessions and old servers do not provide path previews. Snapshot exclusions do not
apply to live sessions. No comparison algorithm has been replaced.

```sh
cargo test
cargo build --release
python3 benchmarks/recent_events.py
python3 benchmarks/session.py --files 100000 --runs 20
python3 benchmarks/overflow.py --rounds 2
```

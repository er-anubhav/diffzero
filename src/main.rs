mod binary_cache;
mod watch;
#[cfg(target_os = "linux")]
mod session_ipc;
#[cfg(target_os = "linux")]
mod session_manager;

use anyhow::{bail, Context, Result};
use clap::Parser;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File, Metadata},
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Parser, Debug)]
#[command(version, about, after_help = "Linux sessions: --session-start DIR LEFT RIGHT; --session-status DIR; --session-list PARENT; --session-stop DIR; --session-restart DIR")]
struct Args {
    /// Left directory
    left: PathBuf,
    /// Right directory
    right: PathBuf,
    /// Save and reuse verified results when file metadata matches (trusted filesystem only)
    #[arg(long)]
    cache: Option<PathBuf>,
    /// Use experimental binary cache encoding (requires --cache; use a separate path)
    #[arg(long, requires = "cache")]
    binary_cache: bool,
    /// Ignore cached comparisons and verify contents again
    #[arg(long)]
    verify: bool,
    /// Emit structured JSON instead of text
    #[arg(long)]
    json: bool,
    /// Omit individual change paths; retain counts and exit status
    #[arg(long)]
    summary: bool,
    /// Experimental streaming tree summary (requires --summary, no cache)
    #[arg(long, requires = "summary", conflicts_with = "cache")]
    stream_summary: bool,
    /// Experimental Linux live summary, JSON lines with --json; Ctrl-C to stop
    #[arg(long, requires = "summary", conflicts_with_all = ["cache", "stream_summary", "verify"])]
    watch: bool,
    /// Experimental per-path live index (native Linux watcher only)
    #[arg(long, requires = "watch", conflicts_with = "watch_poll_seconds")]
    watch_paths: bool,
    /// Full reconciliation interval for live mode (seconds)
    #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..=86400))]
    reconcile_seconds: u64,
    /// Native watch batching window in milliseconds (default 15)
    #[arg(long, default_value_t = 15, value_parser = clap::value_parser!(u64).range(0..=1000))]
    watch_batch_ms: u64,
    /// Use full polling comparisons instead of native notifications (Linux watch only)
    #[arg(long, requires = "watch", value_parser = clap::value_parser!(u64).range(1..=86400))]
    watch_poll_seconds: Option<u64>,
    /// Serve read-only live queries in a NEW private directory outside both roots (Linux only)
    #[arg(long, requires = "watch", conflicts_with = "watch_poll_seconds")]
    session_dir: Option<PathBuf>,
    /// Reopen a stopped session with the same configuration; rebuild the index
    #[arg(long, requires = "session_dir")]
    session_resume: bool,
    /// Opt in to a metadata-validated binary checkpoint for session startup (trusted local filesystems only)
    #[arg(long, requires_all = ["session_dir", "watch_paths"])]
    session_checkpoint: bool,
    /// Exclude an exact entry name anywhere under either root (repeatable, case-sensitive).
    /// Excluded directories are pruned. Not supported in cached or live comparisons.
    #[arg(long = "exclude-name", value_parser = exclusion_name, conflicts_with_all = ["cache", "watch"])]
    exclude_names: Vec<String>,
    /// Number of comparison workers (default: Rayon auto)
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
    threads: Option<u16>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified_ns: Option<i128>,
    #[cfg(unix)]
    unix_identity: (u64, u64, i64, i64),
    #[cfg(windows)]
    created_ns: Option<i128>,
}

fn nanos(t: SystemTime) -> i128 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    }
}

impl Stamp {
    fn from(m: &Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: m.len(),
            modified_ns: m.modified().ok().map(nanos),
            #[cfg(unix)]
            unix_identity: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
            #[cfg(windows)]
            created_ns: m.created().ok().map(nanos),
        }
    }
    fn reusable(&self) -> bool { self.modified_ns.is_some() }
}

#[derive(Clone, Debug)]
enum Entry { Dir, File, Link(PathBuf) }

// The CLI uses UTF-8 paths to keep cache and report formats portable.
fn utf8(p: &Path) -> Result<&str> {
    p.to_str().with_context(|| format!("non-UTF-8 path unsupported: {p:?}"))
}

// Keep entry validation identical for both traversal engines.
fn classify(item: &fs::DirEntry) -> Result<Entry> {
    #[cfg(not(windows))]
    let ft = item.file_type()?;
    #[cfg(windows)]
    let ft = {
        use std::os::windows::fs::MetadataExt;
        let full = item.path();
        let m = fs::symlink_metadata(&full)?;
        let ft = m.file_type();
        if m.file_attributes() & 0x400 != 0 && !ft.is_symlink() {
            bail!("unsupported Windows reparse point: {}", full.display());
        }
        ft
    };
    if ft.is_symlink() { Ok(Entry::Link(fs::read_link(item.path())?)) }
    else if ft.is_dir() { Ok(Entry::Dir) }
    else if ft.is_file() { Ok(Entry::File) }
    else { bail!("unsupported special file: {}", item.path().display()) }
}

fn exclusion_name(name: &str) -> std::result::Result<String, String> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\\') {
        return Err("expected one literal entry name, not a path".into());
    }
    Ok(name.to_owned())
}
fn excluded(name: &std::ffi::OsStr, names: &[String]) -> bool {
    names.iter().any(|n| name == std::ffi::OsStr::new(n))
}
fn scan(root: &Path) -> Result<BTreeMap<String, Entry>> { scan_filtered(root, &[]) }
fn scan_filtered(root: &Path, names: &[String]) -> Result<BTreeMap<String, Entry>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![PathBuf::new()];
    while let Some(rel) = todo.pop() {
        let dir = root.join(&rel);
        for item in fs::read_dir(&dir).with_context(|| format!("reading {}", dir.display()))? {
            let item = item?;
            let name = item.file_name();
            if excluded(&name, names) { continue; }
            let child = rel.join(name);
            let key = utf8(&child)?.to_owned();
            let entry = classify(&item)?;
            if matches!(&entry, Entry::Dir) { todo.push(child); }
            out.insert(key, entry);
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Cached { left: Stamp, right: Stamp, equal: bool }
#[derive(Serialize, Deserialize)]
struct Cache {
    version: u32,
    platform: String,
    left: String,
    right: String,
    pairs: BTreeMap<String, Cached>,
}

impl Cache {
    fn new(left: String, right: String) -> Self {
        Self { version: 1, platform: std::env::consts::OS.into(), left, right, pairs: BTreeMap::new() }
    }
}

fn load_cache(path: &Path, left: &str, right: &str, binary: bool) -> Result<Cache> {
    match File::open(path) {
        Ok(mut f) => {
            if binary {
                let mut bytes = Vec::new();
                f.read_to_end(&mut bytes)?;
                return binary_cache::decode(&bytes, left, right)
                    .context("invalid binary cache; remove it or use --verify to replace it");
            }
            let c: Cache = serde_json::from_reader(std::io::BufReader::new(f))
                .context("invalid cache; remove it or use --verify to replace it")?;
            if c.version == 1 && c.platform == std::env::consts::OS && c.left == left && c.right == right {
                Ok(c)
            } else { Ok(Cache::new(left.into(), right.into())) }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Cache::new(left.into(), right.into())),
        Err(e) => Err(e).context("opening cache"),
    }
}

fn save_cache(path: &Path, c: &Cache, binary: bool) -> Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut f = tempfile::NamedTempFile::new_in(dir)?;
    {
        let mut w = BufWriter::new(f.as_file_mut());
        if binary { w.write_all(&binary_cache::encode(c)?)?; }
        else { serde_json::to_writer(&mut w, c)?; }
        w.flush()?;
    }
    f.as_file().sync_all()?;
    f.persist(path).context("replacing cache")?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Status { Added, Removed, Modified, TypeChanged, Unchanged }
#[derive(Serialize)]
struct Change { path: String, status: Status }
struct Outcome { status: Status, cached: Option<Cached>, reused: bool, verified: bool, bytes_read: u64 }
impl Outcome {
    fn simple(status: Status) -> Self {
        Self { status, cached: None, reused: false, verified: false, bytes_read: 0 }
    }
}

fn check_stamp(m: &Metadata, expected: &Stamp, path: &Path) -> Result<()> {
    if !m.is_file() || Stamp::from(m) != *expected {
        bail!("file changed during scan; retry with stable directories: {}", path.display());
    }
    Ok(())
}

// Reuse read buffers across comparisons in each Rayon job; allocate lazily.
#[derive(Default)]
struct Buffers { a: Vec<u8>, b: Vec<u8> }

// Exact byte comparison, stopping at the first difference. No hash collisions.
fn compare_files(left: &Path, right: &Path, a: &Stamp, b: &Stamp, buffers: &mut Buffers) -> Result<(bool, u64)> {
    if a.len != b.len {
        check_stamp(&fs::symlink_metadata(left)?, a, left)?;
        check_stamp(&fs::symlink_metadata(right)?, b, right)?;
        return Ok((false, 0));
    }
    let mut lf = File::open(left).with_context(|| format!("opening {}", left.display()))?;
    let mut rf = File::open(right).with_context(|| format!("opening {}", right.display()))?;
    check_stamp(&lf.metadata()?, a, left)?;
    check_stamp(&rf.metadata()?, b, right)?;
    let capacity = a.len.min(256 * 1024) as usize;
    if buffers.a.len() < capacity {
        buffers.a.resize(capacity, 0);
        buffers.b.resize(capacity, 0);
    }
    let ab = &mut buffers.a;
    let bb = &mut buffers.b;
    let mut remaining = a.len;
    let mut read = 0;
    let mut equal = true;
    while remaining > 0 {
        let n = remaining.min(ab.len() as u64) as usize;
        lf.read_exact(&mut ab[..n])?;
        rf.read_exact(&mut bb[..n])?;
        read += 2 * n as u64;
        if ab[..n] != bb[..n] { equal = false; break; }
        remaining -= n as u64;
    }
    check_stamp(&lf.metadata()?, a, left)?;
    check_stamp(&rf.metadata()?, b, right)?;
    check_stamp(&fs::symlink_metadata(left)?, a, left)?;
    check_stamp(&fs::symlink_metadata(right)?, b, right)?;
    Ok((equal, read))
}

fn compare_entry(key: &str, a: Option<&Entry>, b: Option<&Entry>, left: &Path, right: &Path, old: Option<&Cached>, buffers: &mut Buffers) -> Result<Outcome> {
    Ok(match (a, b) {
        (None, Some(_)) => Outcome::simple(Status::Added),
        (Some(_), None) => Outcome::simple(Status::Removed),
        (Some(Entry::Dir), Some(Entry::Dir)) => Outcome::simple(Status::Unchanged),
        (Some(Entry::Link(a)), Some(Entry::Link(b))) => Outcome::simple(if a == b { Status::Unchanged } else { Status::Modified }),
        (Some(Entry::File), Some(Entry::File)) => {
            let lp = left.join(key);
            let rp = right.join(key);
            let lm = fs::symlink_metadata(&lp)?;
            let rm = fs::symlink_metadata(&rp)?;
            if !lm.is_file() || !rm.is_file() {
                bail!("file type changed during scan; retry with stable directories: {key}");
            }
            let a = Stamp::from(&lm);
            let b = Stamp::from(&rm);
            let hit = old.filter(|c| a.reusable() && b.reusable() && c.left == a && c.right == b);
            let (equal, bytes_read, reused) = match hit {
                Some(c) => (c.equal, 0, true),
                None => { let (eq, bytes) = compare_files(&lp, &rp, &a, &b, buffers)?; (eq, bytes, false) }
            };
            Outcome {
                status: if equal { Status::Unchanged } else { Status::Modified },
                cached: Some(Cached { left: a, right: b, equal }),
                reused,
                verified: !reused,
                bytes_read,
            }
        }
        (Some(_), Some(_)) => Outcome::simple(Status::TypeChanged),
        (None, None) => unreachable!(),
    })
}

#[derive(Default, Serialize)]
struct PhaseTimings {
    cache_load: f64, scan: f64, merge: f64, compare: f64,
    finalize: f64, cache_save: f64,
}
fn ms(start: Instant) -> f64 { start.elapsed().as_secs_f64() * 1000.0 }

#[derive(Default, Serialize)]
struct Report {
    added: usize, removed: usize, modified: usize, type_changed: usize, unchanged: usize,
    cache_hits: usize, checked_file_pairs: usize, bytes_read: u64, elapsed_ms: u128,
    changes: Vec<Change>,
    summary_only: bool,
    excluded_names: Vec<String>,
    phase_ms: PhaseTimings,
}
impl Report {
    fn record(&mut self, key: &str, status: Status) {
        match status {
            Status::Added => self.added += 1,
            Status::Removed => self.removed += 1,
            Status::Modified => self.modified += 1,
            Status::TypeChanged => self.type_changed += 1,
            Status::Unchanged => self.unchanged += 1,
        }
        if !self.summary_only && status != Status::Unchanged {
            self.changes.push(Change { path: key.to_owned(), status });
        }
    }
}

// Experimental no-cache summary engine. Keep only matched file paths and
// local directory maps, never a global map of one-sided entries.
#[derive(Default)]
struct StreamScan {
    added: usize, removed: usize, modified: usize, type_changed: usize,
    unchanged: usize, files: Vec<String>,
}
impl StreamScan {
    fn absorb(&mut self, other: Self) {
        self.added += other.added;
        self.removed += other.removed;
        self.modified += other.modified;
        self.type_changed += other.type_changed;
        self.unchanged += other.unchanged;
        self.files.extend(other.files);
    }
    fn one(&mut self, right: bool, n: usize) {
        if right { self.added += n; } else { self.removed += n; }
    }
}

enum WalkJob { Pair(PathBuf), One(PathBuf, bool) }

fn local_entries(dir: &Path, names: &[String]) -> Result<BTreeMap<String, Entry>> {
    let mut out = BTreeMap::new();
    for item in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let item = item?;
        let name = item.file_name();
        if excluded(&name, names) { continue; }
        let key = name.to_str().with_context(|| format!("non-UTF-8 path unsupported: {name:?}"))?;
        out.insert(key.to_owned(), classify(&item)?);
    }
    Ok(out)
}

// Count descendants (not the directory itself), retaining only pending dirs.
fn count_descendants(root: &Path, rel: &Path) -> Result<usize> { count_descendants_filtered(root, rel, &[]) }
fn count_descendants_filtered(root: &Path, rel: &Path, names: &[String]) -> Result<usize> {
    let mut todo = vec![root.join(rel)];
    let mut count = 0;
    while let Some(dir) = todo.pop() {
        for item in fs::read_dir(&dir).with_context(|| format!("reading {}", dir.display()))? {
            let item = item?;
            let name = item.file_name();
            if excluded(&name, names) { continue; }
            if name.to_str().is_none() { bail!("non-UTF-8 path unsupported: {name:?}"); }
            if matches!(classify(&item)?, Entry::Dir) { todo.push(item.path()); }
            count += 1;
        }
    }
    Ok(count)
}

fn pair_dir(left: &Path, right: &Path, rel: &Path, out: &mut StreamScan, todo: &mut Vec<WalkJob>) -> Result<()> {
    pair_dir_filtered(left, right, rel, out, todo, &[])
}
fn pair_dir_filtered(left: &Path, right: &Path, rel: &Path, out: &mut StreamScan, todo: &mut Vec<WalkJob>, names: &[String]) -> Result<()> {
    let a = local_entries(&left.join(rel), names)?;
    let mut b = local_entries(&right.join(rel), names)?;
    for (name, av) in a {
        let bv = b.remove(&name);
        match (av, bv) {
            (Entry::Dir, Some(Entry::Dir)) => {
                out.unchanged += 1;
                todo.push(WalkJob::Pair(rel.join(&name)));
            }
            (Entry::File, Some(Entry::File)) => {
                out.files.push(utf8(&rel.join(&name))?.to_owned());
            }
            (Entry::Link(a), Some(Entry::Link(b))) => {
                if a == b { out.unchanged += 1; } else { out.modified += 1; }
            }
            (entry, None) => {
                out.removed += 1;
                if matches!(entry, Entry::Dir) { todo.push(WalkJob::One(rel.join(&name), false)); }
            }
            (a, Some(b)) => {
                out.type_changed += 1;
                if matches!(a, Entry::Dir) { todo.push(WalkJob::One(rel.join(&name), false)); }
                if matches!(b, Entry::Dir) { todo.push(WalkJob::One(rel.join(&name), true)); }
            }
        }
    }
    for (name, entry) in b {
        out.added += 1;
        if matches!(entry, Entry::Dir) { todo.push(WalkJob::One(rel.join(name), true)); }
    }
    Ok(())
}

fn stream_scan(left: &Path, right: &Path, names: &[String]) -> Result<StreamScan> {
    let mut out = StreamScan::default();
    let mut jobs = Vec::new();
    pair_dir_filtered(left, right, Path::new(""), &mut out, &mut jobs, names)?;
    // Independent top-level branches share the configured Rayon pool.
    // Deeper branches are iterative, so deep trees do not grow the call stack.
    let parts: Vec<Result<StreamScan>> = jobs.into_par_iter().map(|job| {
        let mut part = StreamScan::default();
        let mut todo = vec![job];
        while let Some(job) = todo.pop() {
            match job {
                WalkJob::Pair(rel) => pair_dir_filtered(left, right, &rel, &mut part, &mut todo, names)?,
                WalkJob::One(rel, on_right) => {
                    let root = if on_right { right } else { left };
                    part.one(on_right, count_descendants_filtered(root, &rel, names)?);
                }
            }
        }
        Ok(part)
    }).collect();
    for part in parts { out.absorb(part?); }
    Ok(out)
}

fn run_stream(args: &Args, left: &Path, right: &Path, start: Instant) -> Result<bool> {
    let phase = Instant::now();
    let scan = stream_scan(left, right, &args.exclude_names)?;
    let mut report = Report { summary_only: true, added: scan.added, removed: scan.removed,
        modified: scan.modified, type_changed: scan.type_changed, unchanged: scan.unchanged,
        ..Report::default() };
    // Local matching happens during traversal; merge is included in scan time.
    report.phase_ms.scan = ms(phase);
    let phase = Instant::now();
    let file = Entry::File;
    let results: Vec<Result<Outcome>> = scan.files.par_iter().map_init(Buffers::default, |buffers, key| {
        compare_entry(key, Some(&file), Some(&file), left, right, None, buffers)
            .with_context(|| format!("comparing {key}"))
    }).collect();
    report.phase_ms.compare = ms(phase);
    let phase = Instant::now();
    for (key, outcome) in scan.files.iter().zip(results) {
        let o = outcome?;
        report.record(key, o.status);
        if o.verified { report.checked_file_pairs += 1; }
        report.bytes_read += o.bytes_read;
    }
    report.phase_ms.finalize = ms(phase);
    finish(args, report, start)
}

fn root(p: &Path) -> Result<PathBuf> {
    let p = fs::canonicalize(p).with_context(|| format!("resolving {}", p.display()))?;
    if !p.is_dir() { bail!("not a directory: {}", p.display()); }
    Ok(p)
}

fn run(args: Args) -> Result<bool> {
    let start = Instant::now();
    let left = root(&args.left)?;
    let right = root(&args.right)?;
    if args.watch {
        return watch::run(&args, &left, &right);
    }
    if args.stream_summary {
        utf8(&left)?; utf8(&right)?;
        return run_stream(&args, &left, &right, start);
    }
    let l = utf8(&left)?.to_owned();
    let r = utf8(&right)?.to_owned();
    // Keep the cache outside both trees, so it cannot become a difference itself.
    let cache_path = args.cache.as_ref().map(|p| -> Result<PathBuf> {
        let parent = p.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let name = p.file_name().context("cache must be a file path")?;
        let full = fs::canonicalize(parent)?.join(name);
        if full.starts_with(&left) || full.starts_with(&right) { bail!("cache must be outside both compared directories"); }
        if fs::symlink_metadata(&full).is_ok_and(|m| !m.is_file() || m.file_type().is_symlink()) { bail!("cache path must be a regular file, not a symlink"); }
        Ok(full)
    }).transpose()?;
    let mut report = Report { summary_only: args.summary, ..Report::default() };
    let phase = Instant::now();
    let old = match &cache_path {
        Some(p) if !args.verify => load_cache(p, &l, &r, args.binary_cache)?,
        _ => Cache::new(l.clone(), r.clone()),
    };
    report.phase_ms.cache_load = ms(phase);
    let phase = Instant::now();
    let (a, b) = rayon::join(|| scan_filtered(&left, &args.exclude_names), || scan_filtered(&right, &args.exclude_names));
    let (a, b) = (a?, b?);
    report.phase_ms.scan = ms(phase);
    let phase = Instant::now();
    // Merge sorted maps in linear time rather than constructing a second tree
    // and looking up each path again. Preserve deterministic output order.
    let mut ai = a.iter().peekable();
    let mut bi = b.iter().peekable();
    let mut pairs = Vec::new();
    loop {
        match (ai.peek(), bi.peek()) {
            (Some((ak, _)), Some((bk, _))) => match ak.cmp(bk) {
                std::cmp::Ordering::Less => {
                    let (k, _) = ai.next().unwrap(); report.record(k, Status::Removed);
                }
                std::cmp::Ordering::Greater => {
                    let (k, _) = bi.next().unwrap(); report.record(k, Status::Added);
                }
                std::cmp::Ordering::Equal => {
                    let (k, av) = ai.next().unwrap();
                    let (_, bv) = bi.next().unwrap(); pairs.push((k, Some(av), Some(bv)));
                }
            },
            (Some(_), None) => {
                let (k, _) = ai.next().unwrap(); report.record(k, Status::Removed);
            }
            (None, Some(_)) => {
                let (k, _) = bi.next().unwrap(); report.record(k, Status::Added);
            }
            (None, None) => break,
        }
    }
    report.phase_ms.merge = ms(phase);
    let phase = Instant::now();
    let results: Vec<Result<Outcome>> = pairs.par_iter().map_init(Buffers::default, |buffers, &(k, av, bv)| {
        compare_entry(k, av, bv, &left, &right, old.pairs.get(k), buffers)
            .with_context(|| format!("comparing {k}"))
    }).collect();
    report.phase_ms.compare = ms(phase);
    let phase = Instant::now();
    let mut new_cache = Cache::new(l, r);
    for ((key, _, _), outcome) in pairs.into_iter().zip(results) {
        let o = outcome?;
        report.record(key, o.status);
        if o.reused { report.cache_hits += 1; }
        if o.verified { report.checked_file_pairs += 1; }
        report.bytes_read += o.bytes_read;
        if cache_path.is_some() {
            if let Some(c) = o.cached { new_cache.pairs.insert(key.clone(), c); }
        }
    }
    // Unmatched paths are recorded during the merge, matched paths afterward.
    // Keep the public report's deterministic lexicographic ordering.
    if !args.summary { report.changes.sort_unstable_by(|a, b| a.path.cmp(&b.path)); }
    report.phase_ms.finalize = ms(phase);
    let phase = Instant::now();
    if let Some(p) = cache_path {
        if args.verify || !p.exists() || old.pairs != new_cache.pairs { save_cache(&p, &new_cache, args.binary_cache)?; }
    }
    report.phase_ms.cache_save = ms(phase);
    finish(&args, report, start)
}

fn finish(args: &Args, mut report: Report, start: Instant) -> Result<bool> {
    report.excluded_names = args.exclude_names.clone();
    report.elapsed_ms = start.elapsed().as_millis();
    let stdout = std::io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    if args.json {
        serde_json::to_writer(&mut out, &report)?;
        writeln!(out)?;
    } else {
        if !report.excluded_names.is_empty() { writeln!(out, "Excluded exact names: {:?}", report.excluded_names)?; }
        for c in &report.changes { writeln!(out, "{:?}\t{}", c.status, c.path)?; }
        writeln!(out, "{} added | {} removed | {} modified | {} type changes | {} unchanged", report.added, report.removed, report.modified, report.type_changed, report.unchanged)?;
        writeln!(out, "{} ms | {} cache hits | {} checked pairs | {} bytes read", report.elapsed_ms, report.cache_hits, report.checked_file_pairs, report.bytes_read)?;
    }
    out.flush()?;
    Ok(report.added + report.removed + report.modified + report.type_changed != 0)
}

fn main() -> std::process::ExitCode {
    // Reserved explicit query syntax; legacy positional comparisons remain unchanged.
    let raw: Vec<_> = std::env::args_os().collect();
    if raw.get(1).is_some_and(|a| a == "--session-status") {
        if raw.len() != 3 { eprintln!("usage: diffzero --session-status DIRECTORY"); return std::process::ExitCode::from(2); }
        #[cfg(target_os = "linux")]
        return match session_ipc::query(Path::new(&raw[2])) {
            Ok(false) => std::process::ExitCode::SUCCESS,
            Ok(true) => std::process::ExitCode::from(1),
            Err(e) => { eprintln!("diffzero: {e:#}"); std::process::ExitCode::from(2) }
        };
        #[cfg(not(target_os = "linux"))]
        { eprintln!("session queries are Linux-only"); return std::process::ExitCode::from(2); }
    }
    if raw.get(1).and_then(|a| a.to_str()).is_some_and(|a| matches!(a, "--session-start" | "--session-stop" | "--session-restart" | "--session-list")) {
        #[cfg(target_os = "linux")]
        return match session_manager::run(&raw) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => { eprintln!("diffzero: {e:#}"); std::process::ExitCode::from(2) }
        };
        #[cfg(not(target_os = "linux"))]
        { eprintln!("session management is Linux-only"); return std::process::ExitCode::from(2); }
    }
    let args = Args::parse();
    if let Some(n) = args.threads {
        if let Err(e) = rayon::ThreadPoolBuilder::new().num_threads(n.into()).build_global() {
            eprintln!("diffzero: {e}");
            return std::process::ExitCode::from(2);
        }
    }
    match run(args) {
        Ok(false) => std::process::ExitCode::SUCCESS,
        Ok(true) => std::process::ExitCode::from(1),
        Err(e) => { eprintln!("diffzero: {e:#}"); std::process::ExitCode::from(2) }
    }
}

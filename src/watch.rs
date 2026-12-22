//! Experimental Linux live summary. Notifications are invalidation hints, not a journal.
use super::*;
#[path = "watch_paths.rs"]
mod paths;
use paths::PathIndex;
use notify::{Event, EventKind, RecursiveMode, Watcher};
use notify::event::{AccessKind, AccessMode};
use std::{collections::BTreeSet, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc}, time::Duration};

#[derive(Clone, Copy, Default, Debug, Serialize, PartialEq, Eq)]
struct Counts { added: usize, removed: usize, modified: usize, type_changed: usize, unchanged: usize }
impl Counts {
    fn add(&mut self, b: Self) { self.added += b.added; self.removed += b.removed; self.modified += b.modified; self.type_changed += b.type_changed; self.unchanged += b.unchanged; }
    fn sub(&mut self, b: Self) { self.added -= b.added; self.removed -= b.removed; self.modified -= b.modified; self.type_changed -= b.type_changed; self.unchanged -= b.unchanged; }
    fn record(&mut self, s: Status) { match s { Status::Added => self.added += 1, Status::Removed => self.removed += 1, Status::Modified => self.modified += 1, Status::TypeChanged => self.type_changed += 1, Status::Unchanged => self.unchanged += 1 } }
}

fn entry(path: &Path) -> Result<Option<Entry>> {
    let m = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    let ft = m.file_type();
    if ft.is_symlink() { Ok(Some(Entry::Link(fs::read_link(path)?))) }
    else if ft.is_dir() { Ok(Some(Entry::Dir)) }
    else if ft.is_file() { Ok(Some(Entry::File)) }
    else { bail!("unsupported special file: {}", path.display()) }
}

// An independent top-level subtree contributes its own summary. A flat file
// is a subtree of size one. No directory-wide path map is kept in live mode.
fn branch(left: &Path, right: &Path, name: &str) -> Result<Option<Counts>> {
    let rel = Path::new(name);
    let a = entry(&left.join(rel))?;
    let b = entry(&right.join(rel))?;
    if a.is_none() && b.is_none() { return Ok(None); }
    let mut c = Counts::default();
    match (&a, &b) {
        (Some(Entry::Dir), Some(Entry::Dir)) => {
            let mut scan = StreamScan::default();
            let mut todo = vec![WalkJob::Pair(rel.to_path_buf())];
            while let Some(job) = todo.pop() {
                match job {
                    WalkJob::Pair(rel) => pair_dir(left, right, &rel, &mut scan, &mut todo)?,
                    WalkJob::One(rel, r) => scan.one(r, count_descendants(if r { right } else { left }, &rel)?),
                }
            }
            c = Counts { added: scan.added, removed: scan.removed, modified: scan.modified, type_changed: scan.type_changed, unchanged: scan.unchanged + 1 };
            let file = Entry::File;
            let mut buffers = Buffers::default();
            for key in scan.files {
                c.record(compare_entry(&key, Some(&file), Some(&file), left, right, None, &mut buffers)?.status);
            }
        }
        _ => {
            let mut buffers = Buffers::default();
            c.record(compare_entry(name, a.as_ref(), b.as_ref(), left, right, None, &mut buffers)?.status);
            if matches!(a, Some(Entry::Dir)) { c.removed += count_descendants(left, rel)?; }
            if matches!(b, Some(Entry::Dir)) { c.added += count_descendants(right, rel)?; }
        }
    }
    Ok(Some(c))
}

#[derive(Default)]
struct Index { branches: BTreeMap<String, Counts>, total: Counts }
impl Index {
    fn refresh(&mut self, left: &Path, right: &Path, names: BTreeSet<String>) -> Result<()> {
        let names: Vec<String> = names.into_iter().collect();
        let parts: Vec<Result<Option<Counts>>> = names.par_iter().map(|n| branch(left, right, n)).collect();
        // Collect successful results before mutating the previous state.
        let parts: Vec<Option<Counts>> = parts.into_iter().collect::<Result<_>>()?;
        for (name, next) in names.into_iter().zip(parts) {
            if let Some(prev) = self.branches.remove(&name) { self.total.sub(prev); }
            if let Some(next) = next { self.total.add(next); self.branches.insert(name, next); }
        }
        Ok(())
    }
    fn rebuild(left: &Path, right: &Path) -> Result<Self> {
        let mut names = BTreeSet::new();
        for dir in [left, right] {
            for item in fs::read_dir(dir)? {
                let name = item?.file_name();
                names.insert(name.to_str().context("non-UTF-8 top-level name")?.to_owned());
            }
        }
        let mut idx = Self::default();
        idx.refresh(left, right, names)?;
        Ok(idx)
    }
}

enum LiveIndex { Branch(Index), Paths(PathIndex) }
impl LiveIndex {
    fn rebuild(args: &Args, left: &Path, right: &Path) -> Result<Self> {
        if args.watch_paths { Ok(Self::Paths(PathIndex::rebuild(left, right)?)) }
        else { Ok(Self::Branch(Index::rebuild(left, right)?)) }
    }
    fn refresh(&mut self, left: &Path, right: &Path, names: BTreeSet<String>) -> Result<usize> {
        match self {
            Self::Branch(idx) => { let n = names.len(); idx.refresh(left, right, names)?; Ok(n) }
            Self::Paths(idx) => idx.refresh(left, right, names),
        }
    }
    fn total(&self) -> Counts { match self { Self::Branch(idx) => idx.total, Self::Paths(idx) => idx.total } }
    fn branches(&self) -> usize { match self { Self::Branch(idx) => idx.branches.len(), Self::Paths(idx) => idx.top_count } }
    fn paths(&self) -> Option<usize> { match self { Self::Branch(_) => None, Self::Paths(idx) => Some(idx.len()) } }
}

// Bound both record count and raw UTF-8 bytes. JSON escaping can expand each
// byte to at most six bytes; this fits the existing 64 KiB status protocol.
// These are notified relative paths, not an exhaustive list of changes.
#[cfg(target_os = "linux")]
fn recent_paths(names: &BTreeSet<String>) -> (usize, Vec<String>) {
    let mut remaining = 6144usize;
    let mut paths = Vec::new();
    for name in names {
        if paths.len() == 32 { break; }
        if name.len() > remaining { continue; }
        remaining -= name.len();
        paths.push(name.clone());
    }
    (names.len(), paths)
}
#[cfg(target_os = "linux")]
fn recent_event(index: &LiveIndex, generation: u64, notified: usize, paths: Vec<String>) -> Option<serde_json::Value> {
    let LiveIndex::Paths(idx) = index else { return None; };
    let rows: Vec<_> = paths.iter().map(|path| serde_json::json!({"path":path,"status":idx.status_at(path)})).collect();
    Some(serde_json::json!({"generation":generation,"notified_paths":notified,"truncated":rows.len()<notified,"paths":rows}))
}

#[derive(Serialize)]
struct Update<'a> {
    generation: u64, reason: &'a str, refreshed_branches: usize,
    indexed_branches: usize, #[serde(skip_serializing_if = "Option::is_none")] indexed_paths: Option<usize>, #[serde(skip_serializing_if = "Option::is_none")] refreshed_paths: Option<usize>, refresh_ms: f64, #[serde(flatten)] counts: Counts,
}
fn publish(args: &Args, index: &LiveIndex, generation: u64, reason: &str, refreshed: usize, scopes: usize, start: Instant) -> Result<()> {
    let u = Update { generation, reason, refreshed_branches: refreshed, indexed_branches: index.branches(), indexed_paths: index.paths(), refreshed_paths: index.paths().map(|_| scopes), refresh_ms: ms(start), counts: index.total() };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    if args.json { serde_json::to_writer(&mut out, &u)?; }
    else { write!(out, "#{} {} | {} added | {} removed | {} modified | {} type changes | {} unchanged | {} branches refreshed | {:.2} ms", generation, reason, u.counts.added, u.counts.removed, u.counts.modified, u.counts.type_changed, u.counts.unchanged, refreshed, u.refresh_ms)?; }
    if !args.json && args.watch_paths { write!(out, " | {} path scopes refreshed", scopes)?; }
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

#[derive(Debug)]
struct WatchLost(&'static str);
impl std::fmt::Display for WatchLost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(self.0) }
}
impl std::error::Error for WatchLost {}

fn ignore_access(event: &Event) -> bool {
    matches!(event.kind, EventKind::Access(_)) &&
        !matches!(event.kind, EventKind::Access(AccessKind::Close(AccessMode::Write)))
}

// Mark a known loss immediately on the callback thread, rather than waiting
// for a loss marker to reach the consumer through an already busy queue.
fn enqueue_event(tx: &mpsc::SyncSender<notify::Result<Event>>, lost: &AtomicBool, e: notify::Result<Event>) {
    if matches!(&e, Ok(ev) if ev.need_rescan()) {
        lost.store(true, Ordering::Release);
        return;
    }
    if matches!(&e, Ok(ev) if ignore_access(ev)) { return; }
    if let Err(mpsc::TrySendError::Full(_)) = tx.try_send(e) {
        lost.store(true, Ordering::Release);
    }
}

fn event_paths(event: Event, left: &Path, right: &Path, names: &mut BTreeSet<String>, full: &mut bool, path_mode: bool) -> Result<()> {
    if event.need_rescan() { return Err(WatchLost("native watcher reported lost events").into()); }
    // Ignore read-only access; close-after-write also invalidates a branch.
    if ignore_access(&event) { return Ok(()); }
    if event.paths.is_empty() { *full = true; }
    for p in event.paths {
        let rel = p.strip_prefix(left).or_else(|_| p.strip_prefix(right));
        let Ok(rel) = rel else { *full = true; continue; };
        if let Some(std::path::Component::Normal(n)) = rel.components().next() {
            if path_mode {
                if !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) { *full = true; continue; }
                names.insert(utf8(rel)?.to_owned());
            } else { names.insert(n.to_str().context("non-UTF-8 event path")?.to_owned()); }
        } else { *full = true; }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn root_id(p: &Path) -> Result<(u64,u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(p)?;
    if !m.is_dir() { bail!("watched root no longer a directory: {}", p.display()); }
    Ok((m.dev(), m.ino()))
}

#[cfg(not(target_os = "linux"))]
pub(super) fn run(_: &Args, _: &Path, _: &Path) -> Result<bool> { bail!("experimental watch mode currently supports Linux only") }

#[cfg(target_os = "linux")]
pub(super) fn run(args: &Args, left: &Path, right: &Path) -> Result<bool> {
    if left.starts_with(right) || right.starts_with(left) { bail!("watch requires separate, non-overlapping roots"); }
    let ids = (root_id(left)?, root_id(right)?);
    let server = args.session_dir.as_ref().map(|dir| crate::session_ipc::Server::start(dir, args, left, right)).transpose()?;
    let handle = server.as_ref().map(|s| &s.handle);
    let checkpoint_path = if args.session_checkpoint { server.as_ref().map(|s| s.checkpoint_path()) } else { None };
    let mut generation = 0;
    if let Some(seconds) = args.watch_poll_seconds {
        eprintln!("diffzero: polling mode; full exact scan every {seconds}s (not native live monitoring)");
        loop {
            let start = Instant::now();
            if (root_id(left)?, root_id(right)?) != ids { bail!("watched root replaced; restart"); }
            let index = LiveIndex::rebuild(args, left, right)?;
            if (root_id(left)?, root_id(right)?) != ids { bail!("watched root replaced; restart"); }
            generation += 1;
            publish(args, &index, generation, "poll", index.branches(), index.branches(), start)?;
            std::thread::sleep(Duration::from_secs(seconds));
        }
    }
    // Bounded retries: never continue using an index from a lossy watcher.
    // A fresh native instance and a full scan are required before publishing again.
    for attempt in 0..=2 {
        match session(args, left, right, ids, &mut generation, attempt > 0, handle, checkpoint_path.as_deref()) {
            Err(e) if e.downcast_ref::<WatchLost>().is_some() => {
                if let Some(h) = handle { h.phase("recovering"); }
                eprintln!("diffzero: {e}; previous live summary invalidated");
                if attempt == 2 { bail!("watch recovery exhausted; use --watch-poll-seconds 2 for explicit polling or inspect inotify limits"); }
                eprintln!("diffzero: reinstalling watches and rebuilding full index (retry {}/2)", attempt + 1);
                std::thread::sleep(Duration::from_millis(250));
            }
            other => return other,
        }
    }
    unreachable!()
}

#[cfg(target_os = "linux")]
fn session(args: &Args, left: &Path, right: &Path, ids: ((u64,u64),(u64,u64)), generation: &mut u64, recovered: bool, handle: Option<&crate::session_ipc::Handle>, checkpoint_path: Option<&Path>) -> Result<bool> {
    let startup = Instant::now();
    if (root_id(left)?, root_id(right)?) != ids { bail!("watched root replaced; restart"); }
    let (tx, rx) = mpsc::sync_channel::<notify::Result<Event>>(8192);
    let overflow = Arc::new(AtomicBool::new(false));
    let flag = overflow.clone();
    let callback_handle = handle.cloned();
    let mut watcher = notify::RecommendedWatcher::new(move |e: notify::Result<Event>| {
        if matches!(&e, Ok(ev) if ignore_access(ev)) { return; }
        if let Some(h) = &callback_handle {
            h.observe(|| { enqueue_event(&tx, &flag, e); flag.load(Ordering::Acquire) });
        } else { enqueue_event(&tx, &flag, e); }
    }, notify::Config::default()
        .with_follow_symlinks(false)
        .with_event_kinds(notify::EventKindMask::CORE | notify::EventKindMask::ACCESS_CLOSE))?;
    watcher.watch(left, RecursiveMode::Recursive)?;
    watcher.watch(right, RecursiveMode::Recursive)?;
    let interval = Duration::from_secs(args.reconcile_seconds);
    let mut index = match checkpoint_path {
        Some(path) if !recovered => LiveIndex::Paths(PathIndex::rebuild_checkpoint(left, right, path, args.session_resume)?),
        _ => LiveIndex::rebuild(args, left, right)?,
    };
    // Rebuild if events arrived during installation / initial scan before reporting.
    let mut full = false;
    let mut names = BTreeSet::new();
    let mut next_full = Instant::now() + interval;
    let mut initial = true;
    let mut start = startup;
    loop {
        if !initial {
            let wait = next_full.saturating_duration_since(Instant::now()).min(Duration::from_secs(1));
            match rx.recv_timeout(wait) {
                Ok(e) => { event_paths(e?, left, right, &mut names, &mut full, args.watch_paths)?; start = Instant::now(); }
                Err(mpsc::RecvTimeoutError::Timeout) => { start = Instant::now(); }
                Err(mpsc::RecvTimeoutError::Disconnected) => bail!("watch channel disconnected; restart"),
            }
        }
        // A fixed batching window bounds time spent draining a busy queue.
        let deadline = Instant::now() + Duration::from_millis(args.watch_batch_ms);
        while Instant::now() < deadline {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(e) => event_paths(e?, left, right, &mut names, &mut full, args.watch_paths)?,
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => bail!("watch channel disconnected; restart"),
            }
        }
        // Drain a bounded number already queued, including when batch-ms=0.
        let checkpoint = handle.map(|h| h.checkpoint()).unwrap_or(0);
        let mut drained = false;
        for _ in 0..8192 {
            match rx.try_recv() {
                Ok(e) => event_paths(e?, left, right, &mut names, &mut full, args.watch_paths)?,
                Err(mpsc::TryRecvError::Empty) => { drained = true; break; },
                Err(mpsc::TryRecvError::Disconnected) => bail!("watch channel disconnected; restart"),
            }
        }
        if overflow.load(Ordering::Acquire) { return Err(WatchLost("native event loss or application watch queue overflow").into()); }
        if (root_id(left)?, root_id(right)?) != ids { bail!("watched root replaced; restart"); }
        let periodic = Instant::now() >= next_full;
        if initial || full || periodic || !names.is_empty() {
            let reason = if initial { if recovered { "recovered" } else { "initial" } } else if full { "rescan" } else if periodic { "periodic" } else { "event" };
            let preview = if reason == "event" && handle.is_some() && args.watch_paths { Some(recent_paths(&names)) } else { None };
            let refreshed;
            let scopes;
            if full || periodic {
                if let Some(h) = handle { h.phase("reconciling"); }
                // Reconcile current state; lost-event signals instead restart the native session.
                index = LiveIndex::rebuild(args, left, right)?;
                refreshed = index.branches();
                scopes = index.paths().unwrap_or(refreshed);
                next_full = Instant::now() + interval;
            } else if initial {
                index.refresh(left, right, std::mem::take(&mut names))?;
                refreshed = index.branches();
                scopes = index.paths().unwrap_or(refreshed);
            } else {
                refreshed = names.iter().filter_map(|s| s.split('/').next()).collect::<BTreeSet<_>>().len();
                scopes = index.refresh(left, right, std::mem::take(&mut names))?;
            }
            names.clear(); full = false;
            if overflow.load(Ordering::Acquire) { return Err(WatchLost("native event loss or application watch queue overflow").into()); }
            if (root_id(left)?, root_id(right)?) != ids { bail!("watched root replaced; restart"); }
            *generation += 1;
            if let Some(h) = handle {
                let u = Update { generation: *generation, reason, refreshed_branches: refreshed, indexed_branches: index.branches(), indexed_paths: index.paths(), refreshed_paths: index.paths().map(|_| scopes), refresh_ms: ms(start), counts: index.total() };
                let event = preview.and_then(|(notified, paths)| recent_event(&index, *generation, notified, paths));
                h.publish_event(Some(serde_json::to_value(&u)?), event, checkpoint, drained);
            }
            publish(args, &index, *generation, reason, refreshed, scopes, start)?;
            initial = false;
        } else if let Some(h) = handle {
            h.publish(None, checkpoint, drained);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lost_event_invalidates_index_and_close_write_is_kept() {
        let left = Path::new("/left"); let right = Path::new("/right");
        let mut names = BTreeSet::new(); let mut full = false;
        let lost = Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan);
        let err = event_paths(lost, left, right, &mut names, &mut full, false).unwrap_err();
        assert!(err.downcast_ref::<WatchLost>().is_some());
        let open = Event::new(EventKind::Access(AccessKind::Open(AccessMode::Any))).add_path(left.join("branch/file"));
        event_paths(open, left, right, &mut names, &mut full, false).unwrap();
        assert!(names.is_empty());
        let close = Event::new(EventKind::Access(AccessKind::Close(AccessMode::Write))).add_path(left.join("branch/file"));
        event_paths(close, left, right, &mut names, &mut full, false).unwrap();
        assert!(names.contains("branch"));
        names.clear();
        let close = Event::new(EventKind::Access(AccessKind::Close(AccessMode::Write))).add_path(left.join("branch/file"));
        event_paths(close, left, right, &mut names, &mut full, true).unwrap();
        #[cfg(target_os = "linux")]
        assert!(names.contains("branch/file"));
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn event_preview_is_bounded_and_uses_index_status() {
        let names: BTreeSet<String> = (0..100).map(|n| format!("{n:03}-{}", "x".repeat(400))).collect();
        let (count, selected) = recent_paths(&names);
        assert_eq!(count, 100);
        assert!(selected.len() <= 32);
        assert!(selected.iter().map(String::len).sum::<usize>() <= 6144);
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a"); let b = t.path().join("b");
        fs::create_dir(&a).unwrap(); fs::create_dir(&b).unwrap();
        fs::write(a.join("left"), b"x").unwrap();
        let idx = LiveIndex::Paths(PathIndex::rebuild(&a, &b).unwrap());
        let v = recent_event(&idx, 7, 3, vec!["left".into(), "gone".into()]).unwrap();
        assert_eq!(v["generation"], 7);
        assert_eq!(v["paths"][0]["status"], "removed");
        assert!(v["paths"][1]["status"].is_null());
        assert_eq!(v["truncated"], true);
    }
    #[test]
    fn callback_marks_loss_even_when_queue_is_full() {
        let (tx, rx) = mpsc::sync_channel(1);
        let lost = AtomicBool::new(false);
        enqueue_event(&tx, &lost, Ok(Event::new(EventKind::Other)));
        assert!(!lost.load(Ordering::Acquire));
        enqueue_event(&tx, &lost, Ok(Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan)));
        assert!(lost.load(Ordering::Acquire));
        assert!(rx.try_recv().is_ok());
        assert!(rx.try_recv().is_err());
        lost.store(false, Ordering::Release);
        enqueue_event(&tx, &lost, Ok(Event::new(EventKind::Other)));
        enqueue_event(&tx, &lost, Ok(Event::new(EventKind::Other)));
        assert!(lost.load(Ordering::Acquire));
    }
    #[test]
    fn branch_index_updates_counts() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a"); let b = t.path().join("b");
        for p in [&a, &b] { fs::create_dir_all(p.join("shared")).unwrap(); fs::write(p.join("shared/file"), b"same").unwrap(); }
        fs::write(a.join("one"), b"one").unwrap();
        let mut idx = Index::rebuild(&a, &b).unwrap();
        assert_eq!(idx.total, Counts { removed: 1, unchanged: 2, ..Counts::default() });
        fs::write(b.join("shared/file"), b"edit").unwrap();
        fs::remove_file(a.join("one")).unwrap();
        fs::write(b.join("new"), b"new").unwrap();
        idx.refresh(&a, &b, ["shared", "one", "new"].into_iter().map(str::to_owned).collect()).unwrap();
        assert_eq!(idx.total, Counts { added: 1, modified: 1, unchanged: 1, ..Counts::default() });
        assert_eq!(idx.total, Index::rebuild(&a, &b).unwrap().total);
        fs::remove_dir_all(b.join("shared")).unwrap();
        fs::write(b.join("shared"), b"file").unwrap();
        idx.refresh(&a, &b, ["shared".to_owned()].into_iter().collect()).unwrap();
        assert_eq!(idx.total, Counts { added: 1, removed: 1, type_changed: 1, ..Counts::default() });
    }
}

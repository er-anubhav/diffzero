//! Experimental in-memory per-path index. Events are invalidation hints.
//! Only used by the Linux native watch session; never used by one-shot mode.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Record { status: Status, left_dir: bool, right_dir: bool }

#[derive(Default)]
pub(super) struct PathIndex {
    records: BTreeMap<String, Record>,
    pub(super) total: Counts,
    pub(super) top_count: usize,
}

fn record(key: &str, a: Option<&Entry>, b: Option<&Entry>, left: &Path, right: &Path, buffers: &mut Buffers) -> Result<Record> {
    Ok(Record {
        status: compare_entry(key, a, b, left, right, None, buffers)?.status,
        left_dir: matches!(a, Some(Entry::Dir)),
        right_dir: matches!(b, Some(Entry::Dir)),
    })
}

// Both inputs already have sorted keys. Consume them directly: no union set,
// duplicate path strings or repeated map lookup. Only matched regular files
// require content I/O and parallel verification.
fn split_entries(a: BTreeMap<String, Entry>, b: BTreeMap<String, Entry>, left: &Path, right: &Path) -> Result<(Vec<(String, Record)>, Vec<String>)> {
    use std::cmp::Ordering;
    let capacity = a.len().max(b.len());
    let mut a = a.into_iter().peekable();
    let mut b = b.into_iter().peekable();
    let mut ready = Vec::with_capacity(capacity);
    let mut files = Vec::new();
    let mut buffers = Buffers::default();
    loop {
        let order = match (a.peek(), b.peek()) {
            (Some((ak, _)), Some((bk, _))) => ak.cmp(bk),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => break,
        };
        match order {
            Ordering::Less => {
                let (key, e) = a.next().unwrap();
                ready.push((key, Record { status: Status::Removed, left_dir: matches!(e, Entry::Dir), right_dir: false }));
            }
            Ordering::Greater => {
                let (key, e) = b.next().unwrap();
                ready.push((key, Record { status: Status::Added, left_dir: false, right_dir: matches!(e, Entry::Dir) }));
            }
            Ordering::Equal => {
                let (key, ae) = a.next().unwrap();
                let (_, be) = b.next().unwrap();
                if matches!((&ae, &be), (Entry::File, Entry::File)) {
                    files.push(key);
                } else {
                    let r = record(&key, Some(&ae), Some(&be), left, right, &mut buffers)?;
                    ready.push((key, r));
                }
            }
        }
    }
    Ok((ready, files))
}

fn combine(a: BTreeMap<String, Entry>, b: BTreeMap<String, Entry>, left: &Path, right: &Path) -> Result<Vec<(String, Record)>> {
    let (mut ready, files) = split_entries(a, b, left, right)?;
    let mut buffers = Buffers::default();
    let file = Entry::File;
    if files.len() <= 1 {
        for key in files {
            let r = record(&key, Some(&file), Some(&file), left, right, &mut buffers)?;
            ready.push((key, r));
        }
    } else {
        let verified: Vec<Result<(String, Record)>> = files.into_par_iter().map_init(Buffers::default, |buf, key| {
            let r = record(&key, Some(&file), Some(&file), left, right, buf)?;
            Ok((key, r))
        }).collect();
        for result in verified { ready.push(result?); }
    }
    Ok(ready)
}

// Never deliberately traverse a symlink or non-directory ancestor on either side.
// Like the one-shot engine this is not a security boundary against concurrent swaps.
fn reachable(root: &Path, key: &Path) -> Result<bool> {
    let mut parent = PathBuf::new();
    let mut parts = key.components().peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() { break; }
        parent.push(part.as_os_str());
        if !matches!(entry(&root.join(&parent))?, Some(Entry::Dir)) { return Ok(false); }
    }
    Ok(true)
}

fn subtree(root: &Path, key: &str) -> Result<BTreeMap<String, Entry>> {
    let mut out = BTreeMap::new();
    let rel = Path::new(key);
    if !reachable(root, rel)? { return Ok(out); }
    let Some(e) = entry(&root.join(rel))? else { return Ok(out); };
    let dir = matches!(e, Entry::Dir);
    out.insert(key.to_owned(), e);
    let mut todo = Vec::new();
    if dir { todo.push(rel.to_path_buf()); }
    while let Some(rel) = todo.pop() {
        for item in fs::read_dir(root.join(&rel))? {
            let item = item?;
            let child = rel.join(item.file_name());
            let name = utf8(&child)?.to_owned();
            let e = classify(&item)?;
            if matches!(e, Entry::Dir) { todo.push(child); }
            out.insert(name, e);
        }
    }
    Ok(out)
}

impl PathIndex {
    pub(super) fn len(&self) -> usize { self.records.len() }
    #[cfg(target_os = "linux")]
    pub(super) fn status_at(&self, path: &str) -> Option<Status> { self.records.get(path).map(|r| r.status) }
    fn insert(&mut self, key: String, next: Record) {
        let top = !key.contains('/');
        if let Some(old) = self.records.insert(key, next) {
            let mut c = Counts::default(); c.record(old.status); self.total.sub(c);
        } else if top { self.top_count += 1; }
        self.total.record(next.status);
    }
    fn remove(&mut self, key: &str) {
        if let Some(old) = self.records.remove(key) {
            let mut c = Counts::default(); c.record(old.status); self.total.sub(c);
            if !key.contains('/') { self.top_count -= 1; }
        }
    }
    pub(super) fn rebuild(left: &Path, right: &Path) -> Result<Self> {
        let (a,b) = rayon::join(|| scan(left), || scan(right));
        let mut idx = Self::default();
        for (key, value) in combine(a?, b?, left, right)? { idx.insert(key, value); }
        Ok(idx)
    }
    // Startup-only checkpoint. Enumerate current paths and validate metadata on
    // both sides; never reconstruct the live index from stored counters alone.
    #[cfg(target_os = "linux")]
    pub(super) fn rebuild_checkpoint(left: &Path, right: &Path, path: &Path, reuse: bool) -> Result<Self> {
        let (l, r) = (utf8(left)?, utf8(right)?);
        let old = if reuse {
            // This directory is private and locked by the session server.
            // Refuse symlinks and special files; malformed regular files are rebuilt.
            match fs::symlink_metadata(path) {
                Ok(m) if !m.is_file() => bail!("checkpoint must be a regular file"),
                Ok(m) if m.len() > 256 * 1024 * 1024 => {
                    eprintln!("diffzero: checkpoint too large to load; verifying files again");
                    Cache::new(l.into(), r.into())
                }
                Ok(_) => match load_cache(path, l, r, true) {
                    Ok(c) => c,
                    Err(e) => { eprintln!("diffzero: checkpoint rejected ({e}); verifying files again"); Cache::new(l.into(), r.into()) }
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Cache::new(l.into(), r.into()),
                Err(e) => return Err(e.into()),
            }
        } else {
            if let Ok(m) = fs::symlink_metadata(path) { if !m.is_file() { bail!("checkpoint must be a regular file"); } }
            Cache::new(l.into(), r.into())
        };
        let (a,b) = rayon::join(|| scan(left), || scan(right));
        let (ready, files) = split_entries(a?, b?, left, right)?;
        let mut idx = Self::default();
        for (key, value) in ready { idx.insert(key, value); }
        let file = Entry::File;
        let pairs: Vec<Result<(String, Outcome)>> = files.into_par_iter().map_init(Buffers::default, |buf, key| {
            let outcome = compare_entry(&key, Some(&file), Some(&file), left, right, old.pairs.get(&key), buf)?;
            Ok((key, outcome))
        }).collect();
        let mut next = Cache::new(l.into(), r.into());
        let (mut hits, mut verified, mut bytes) = (0usize, 0usize, 0u64);
        for pair in pairs {
            let (key, out) = pair?;
            hits += out.reused as usize;
            verified += out.verified as usize;
            bytes = bytes.saturating_add(out.bytes_read);
            if let Some(c) = out.cached { next.pairs.insert(key.clone(), c); }
            idx.insert(key, Record { status: out.status, left_dir: false, right_dir: false });
        }
        // The checkpoint records file identities at verification time, not a
        // trusted snapshot of the whole tree. Later mutations invalidate stamps.
        // Saving is optional; the live index does not depend on successful I/O.
        if let Err(e) = save_cache(path, &next, true) { eprintln!("diffzero: checkpoint save failed: {e}"); }
        eprintln!("diffzero: checkpoint hits={hits} verified={verified} bytes_read={bytes}");
        Ok(idx)
    }
    // Promote a notification to the first ancestor whose directory shape has changed.
    // This catches ancestor removal, new directory creation and directory/type replacement.
    fn scope(&self, left: &Path, right: &Path, key: &str) -> Result<String> {
        let mut rel = PathBuf::new();
        let mut parts = Path::new(key).components().peekable();
        let (mut la, mut rb) = (true, true);
        while let Some(part) = parts.next() {
            rel.push(part.as_os_str());
            let name = utf8(&rel)?;
            if parts.peek().is_none() { return Ok(name.to_owned()); }
            la = la && matches!(entry(&left.join(&rel))?, Some(Entry::Dir));
            rb = rb && matches!(entry(&right.join(&rel))?, Some(Entry::Dir));
            let old = self.records.get(name);
            if old.is_none() || old.is_some_and(|v| (v.left_dir, v.right_dir) != (la, rb)) || (!la && !rb) {
                return Ok(name.to_owned());
            }
        }
        bail!("empty invalidation path")
    }
    pub(super) fn refresh(&mut self, left: &Path, right: &Path, paths: BTreeSet<String>) -> Result<usize> {
        // A write through one hardlink may change other indexed paths as well.
        // Rebuild conservatively on an observed event for a multiply linked file.
        #[cfg(target_os = "linux")]
        for key in &paths {
            use std::os::unix::fs::MetadataExt;
            for root in [left, right] {
                if reachable(root, Path::new(key))? {
                    match fs::symlink_metadata(root.join(key)) {
                        Ok(m) if m.is_file() && m.nlink() > 1 => {
                            *self = Self::rebuild(left, right)?;
                            return Ok(self.len());
                        }
                        Ok(_) => {},
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
                        Err(e) => return Err(e.into()),
                    }
                }
            }
        }
        let mut scopes = BTreeSet::new();
        for key in paths { scopes.insert(self.scope(left, right, &key)?); }
        // Suppress child scopes when their ancestor is already dirty.
        let roots: Vec<String> = scopes.iter().filter(|key| {
            !Path::new(key.as_str()).ancestors().skip(1).filter_map(Path::to_str).any(|p| scopes.contains(p))
        }).cloned().collect();
        // Stage every read before mutating the index. Reuse the existing exact comparer.
        // A file edit requires only one pair; directory events can still require a subtree.
        let refresh_one = |key: &String| -> Result<Vec<(String, Record)>> {
            let a = subtree(left, key)?; let b = subtree(right, key)?;
            combine(a, b, left, right)
        };
        let changes: Vec<Result<Vec<(String, Record)>>> = if roots.len() <= 1 {
            roots.iter().map(refresh_one).collect()
        } else { roots.par_iter().map(refresh_one).collect() };
        let changes = changes.into_iter().collect::<Result<Vec<_>>>()?;
        for (key, next) in roots.iter().zip(changes) {
            self.remove(key);
            let prefix = format!("{key}/");
            let stale: Vec<String> = self.records.range(prefix.clone()..).take_while(|(k,_)| k.starts_with(&prefix)).map(|(k,_)| k.clone()).collect();
            for k in stale { self.remove(&k); }
            for (k,v) in next { self.insert(k,v); }
        }
        Ok(roots.len())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    fn dirty(paths: &[&str]) -> BTreeSet<String> { paths.iter().map(|p| p.to_string()).collect() }
    fn check(idx: &PathIndex, a: &Path, b: &Path) {
        let fresh = PathIndex::rebuild(a,b).unwrap();
        assert_eq!(idx.records, fresh.records);
        assert_eq!(idx.total, Index::rebuild(a,b).unwrap().total);
        assert_eq!(idx.top_count, fresh.top_count);
    }
    #[test]
    fn checkpoint_revalidates_offline_changes_and_corruption() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a"); let b = t.path().join("b");
        let checkpoint = t.path().join("pairs.bin");
        for root in [&a, &b] {
            fs::create_dir(root).unwrap();
            fs::write(root.join("same"), b"same").unwrap();
            fs::write(root.join("edit"), b"aaaa").unwrap();
            fs::write(root.join("delete"), b"gone").unwrap();
        }
        let first = PathIndex::rebuild_checkpoint(&a, &b, &checkpoint, false).unwrap();
        check(&first, &a, &b);
        assert_eq!(load_cache(&checkpoint, utf8(&a).unwrap(), utf8(&b).unwrap(), true).unwrap().pairs.len(), 3);
        // Ensure the change occurs after the initial filesystem timestamp tick.
        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::write(b.join("edit"), b"bbbb").unwrap();
        fs::remove_file(b.join("delete")).unwrap();
        fs::write(b.join("new"), b"new").unwrap();
        let next = PathIndex::rebuild_checkpoint(&a, &b, &checkpoint, true).unwrap();
        check(&next, &a, &b);
        assert_eq!(next.total.modified, 1);
        assert_eq!(next.total.removed, 1);
        assert_eq!(next.total.added, 1);
        fs::write(&checkpoint, b"corrupt").unwrap();
        let recovered = PathIndex::rebuild_checkpoint(&a, &b, &checkpoint, true).unwrap();
        check(&recovered, &a, &b);
    }
    #[test]
    fn linear_merge_preserves_mixed_entries() {
        use std::os::unix::fs::symlink;
        let t = tempfile::tempdir().unwrap(); let a = t.path().join("a"); let b = t.path().join("b");
        for root in [&a, &b] { fs::create_dir_all(root.join("dir")).unwrap(); fs::write(root.join("same"), b"same").unwrap(); }
        fs::write(a.join("a-only"), b"a").unwrap(); fs::write(b.join("z-only"), b"b").unwrap();
        fs::write(a.join("different"), b"a").unwrap(); fs::write(b.join("different"), b"b").unwrap();
        fs::write(a.join("kind"), b"file").unwrap(); fs::create_dir(b.join("kind")).unwrap();
        fs::write(b.join("kind/child"), b"child").unwrap();
        symlink("same", a.join("link")).unwrap(); symlink("different", b.join("link")).unwrap();
        let idx = PathIndex::rebuild(&a, &b).unwrap();
        assert_eq!(idx.total, Counts { added: 2, removed: 1, modified: 2, type_changed: 1, unchanged: 2 });
        assert_eq!(idx.len(), 8); assert_eq!(idx.top_count, 7);
        check(&idx, &a, &b);
    }
    #[test]
    fn leaf_changes_and_prefix_boundaries() {
        let t = tempfile::tempdir().unwrap(); let a=t.path().join("a"); let b=t.path().join("b");
        for p in [&a,&b] { for d in ["big","big-extra"] { fs::create_dir_all(p.join(d)).unwrap(); fs::write(p.join(d).join("file"),b"same").unwrap(); } }
        let mut idx=PathIndex::rebuild(&a,&b).unwrap();
        fs::write(b.join("big/file"),b"edit").unwrap();
        assert_eq!(idx.refresh(&a,&b,dirty(&["big/file"])).unwrap(),1); check(&idx,&a,&b);
        fs::remove_dir_all(b.join("big")).unwrap();
        idx.refresh(&a,&b,dirty(&["big/file"])).unwrap(); check(&idx,&a,&b);
        fs::create_dir_all(b.join("big/new")).unwrap(); fs::write(b.join("big/new/f"),b"x").unwrap();
        assert_eq!(idx.refresh(&a,&b,dirty(&["big/new/f","big/new"])).unwrap(),1); check(&idx,&a,&b);
    }
    #[test]
    fn hardlink_event_reconciles_aliases() {
        let t = tempfile::tempdir().unwrap(); let a=t.path().join("a"); let b=t.path().join("b");
        for p in [&a,&b] { fs::create_dir_all(p).unwrap(); fs::write(p.join("f"),b"x").unwrap(); }
        fs::hard_link(b.join("f"),b.join("alias")).unwrap(); fs::write(a.join("alias"),b"x").unwrap();
        let mut idx=PathIndex::rebuild(&a,&b).unwrap();
        fs::write(b.join("f"),b"y").unwrap(); idx.refresh(&a,&b,dirty(&["f"])).unwrap(); check(&idx,&a,&b);
        assert_eq!(idx.total.modified,2);
    }
    #[test]
    fn symlink_ancestor_is_not_followed() {
        use std::os::unix::fs::symlink;
        let t=tempfile::tempdir().unwrap(); let a=t.path().join("a"); let b=t.path().join("b"); let outside=t.path().join("outside");
        for p in [&a,&b,&outside] { fs::create_dir_all(p).unwrap(); }
        fs::write(outside.join("f"),b"secret").unwrap();
        fs::create_dir(a.join("dir")).unwrap(); fs::write(a.join("dir/f"),b"x").unwrap(); symlink(&outside,b.join("dir")).unwrap();
        let mut idx=PathIndex::rebuild(&a,&b).unwrap();
        fs::write(a.join("dir/f"),b"y").unwrap(); idx.refresh(&a,&b,dirty(&["dir/f"])).unwrap(); check(&idx,&a,&b);
        fs::remove_file(b.join("dir")).unwrap(); fs::create_dir(b.join("dir")).unwrap(); fs::write(b.join("dir/f"),b"y").unwrap();
        idx.refresh(&a,&b,dirty(&["dir/f"])).unwrap(); check(&idx,&a,&b);
    }
}

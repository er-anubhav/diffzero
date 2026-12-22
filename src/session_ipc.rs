//! Linux local, read-only query endpoint. A report is eventually consistent,
//! never an atomic filesystem snapshot. No on-disk report is trusted on restart.
use super::*;
use std::{os::unix::{fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt}, io::AsRawFd, net::{UnixListener, UnixStream}}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, thread, time::Duration};
use serde_json::{json, Value};

#[derive(Default)]
struct State { checkpoint_enabled: bool, instance_id: String, epoch: u64, freshness: &'static str, last_report: Option<Value>, recent_event: Option<Value>, published_at: Option<Instant> }
#[derive(Clone)]
pub(super) struct Handle(Arc<Mutex<State>>);
impl Handle {
    pub(super) fn observe(&self, enqueue: impl FnOnce() -> bool) {
        // Queue insertion and epoch increment are synchronized with the consumer's checkpoint.
        let mut s = self.0.lock().unwrap();
        s.epoch = s.epoch.wrapping_add(1);
        let loss = enqueue();
        if loss { s.freshness = "recovering"; s.recent_event = None; }
        else if s.freshness != "recovering" { s.freshness = "pending"; }
    }
    pub(super) fn checkpoint(&self) -> u64 { self.0.lock().unwrap().epoch }
    pub(super) fn phase(&self, phase: &'static str) {
        let mut s = self.0.lock().unwrap();
        if s.freshness != "recovering" || phase != "reconciling" { s.freshness = phase; }
        if phase == "recovering" { s.recent_event = None; }
    }
    pub(super) fn publish(&self, report: Option<Value>, epoch: u64, drained: bool) {
        self.publish_event(report, None, epoch, drained);
    }
    pub(super) fn publish_event(&self, report: Option<Value>, recent_event: Option<Value>, epoch: u64, drained: bool) {
        let mut s = self.0.lock().unwrap();
        if let Some(report) = report {
            let reason = report["reason"].as_str().unwrap_or("");
            // Do not publish an event preview across a known loss or a full rescan.
            if matches!(reason, "initial" | "recovered" | "rescan") || s.freshness == "recovering" {
                s.recent_event = None;
            } else if let Some(event) = recent_event { s.recent_event = Some(event); }
            s.last_report = Some(report); s.published_at = Some(Instant::now());
        }
        if s.epoch == epoch && drained && s.last_report.is_some() {
            s.freshness = "ready";
        } else if s.freshness != "recovering" { s.freshness = "pending"; }
    }
    fn snapshot(&self) -> Value {
        let s = self.0.lock().unwrap();
        json!({"protocol":1,"server_pid":std::process::id(),"instance_id":&s.instance_id,"freshness":s.freshness,"consistency":"eventually_consistent","startup_verification":if s.checkpoint_enabled { "metadata_validated_checkpoint" } else { "exact" },
            "last_report":&s.last_report,"recent_event":&s.recent_event,"report_age_ms":s.published_at.map(|t| t.elapsed().as_millis())})
    }
}

pub(super) struct Server { pub(super) handle: Handle, socket: PathBuf, stop: Arc<AtomicBool>, worker: Option<thread::JoinHandle<()>>, _lock: File }
impl Server {
    pub(super) fn checkpoint_path(&self) -> PathBuf {
        self.socket.with_file_name("verified-pairs.bin")
    }
    pub(super) fn start(dir: &Path, args: &Args, left: &Path, right: &Path) -> Result<Self> {
        let parent = dir.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let dir = fs::canonicalize(parent)?.join(dir.file_name().context("session directory needs a name")?);
        if dir.starts_with(left) || dir.starts_with(right) { bail!("session directory must be outside both compared roots"); }
        let socket = dir.join("status.sock");
        // Only the current user may own/access the session directory. A retained
        // advisory lock serializes new-style owners and is released on process exit.
        if !args.session_resume {
            fs::DirBuilder::new().mode(0o700).create(&dir).context("create a new private session directory (must not exist)")?;
        }
        let setup = (|| -> Result<(UnixListener, File)> {
            let meta = fs::symlink_metadata(&dir)?;
            let uid = unsafe { libc::geteuid() };
            if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
                bail!("session directory must be private, owned by this user, and not a symlink");
            }
            let lock = fs::OpenOptions::new().read(true).write(true).create(true)
                .mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(dir.join("owner.lock"))?;
            let lm = lock.metadata()?;
            if !lm.is_file() || lm.uid() != uid || lm.mode() & 0o077 != 0 {
                bail!("invalid private session lock file");
            }
            // SAFETY: flock acts on a live file descriptor; lock stays open in Server.
            if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
                return Err(std::io::Error::last_os_error()).context("cannot acquire session ownership (already running or lock error)");
            }
            let config = json!({"version":1,"left":utf8(left)?,"right":utf8(right)?,"watch_paths":args.watch_paths,
                "threads":args.threads,"watch_batch_ms":args.watch_batch_ms,"reconcile_seconds":args.reconcile_seconds});
            let config_path = dir.join("config.json");
            if args.session_resume {
                let cm = fs::symlink_metadata(&config_path)?;
                if !cm.is_file() || cm.uid() != uid || cm.len() > 65536 { bail!("invalid saved session configuration"); }
                let old: Value = serde_json::from_reader(File::open(&config_path)?)?;
                if old != config { bail!("session configuration differs; use the original roots and options or create a new session"); }
                // A legacy v0.8 owner does not hold owner.lock, so also probe its socket.
                match fs::symlink_metadata(&socket) {
                    Ok(m) => {
                        if !m.file_type().is_socket() || m.uid() != uid { bail!("session endpoint is not an owned Unix socket"); }
                        match UnixStream::connect(&socket) {
                            Ok(_) => bail!("session is already serving queries"),
                            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => fs::remove_file(&socket)?,
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
                            Err(e) => return Err(e).context("cannot establish that old session is stopped"),
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
                    Err(e) => return Err(e.into()),
                }
            } else {
                let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&config_path)?;
                serde_json::to_writer_pretty(&mut f, &config)?; f.write_all(b"\n")?; f.sync_all()?;
            }
            Ok((UnixListener::bind(&socket).context("binding session socket (use a short path)")?, lock))
        })();
        // Leave a failed new session directory for inspection; never unlink a lock inode.
        let (listener, lock) = setup?;
        let instance_id = format!("{}-{}", std::process::id(), nanos(SystemTime::now()));
        let handle = Handle(Arc::new(Mutex::new(State { checkpoint_enabled: args.session_checkpoint, instance_id, freshness: "initializing", ..State::default() })));
        let stop = Arc::new(AtomicBool::new(false));
        let h = handle.clone(); let quitting = stop.clone();
        let worker = thread::spawn(move || {
            for connection in listener.incoming() {
                if quitting.load(Ordering::Acquire) { break; }
                let Ok(mut stream) = connection else { break; };
                let _ = stream.set_write_timeout(Some(Duration::from_millis(100)));
                let _ = serde_json::to_writer(&mut stream, &h.snapshot());
                let _ = stream.write_all(b"\n");
            }
        });
        Ok(Self { handle, socket, stop, worker: Some(worker), _lock: lock })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.handle.phase("stopped");
        self.stop.store(true, Ordering::Release);
        // Wake blocking accept. If the socket was unlinked, don't block on join.
        if UnixStream::connect(&self.socket).is_ok() { if let Some(w) = self.worker.take() { let _ = w.join(); } }
        let _ = fs::remove_file(&self.socket);
    }
}

pub(super) fn query(dir: &Path) -> Result<bool> {
    let mut stream = UnixStream::connect(dir.join("status.sock")).context("session is not reachable; start a new verified session")?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut bytes = Vec::new();
    (&mut stream).take(65536).read_to_end(&mut bytes)?;
    let v: Value = serde_json::from_slice(&bytes).context("invalid session response")?;
    if v.get("protocol").and_then(Value::as_u64) != Some(1) { bail!("unsupported session protocol"); }
    println!("{}", serde_json::to_string(&v)?);
    Ok(v.get("freshness").and_then(Value::as_str) != Some("ready"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_event_is_historical_and_cleared_on_loss() {
        let h = Handle(Arc::new(Mutex::new(State { freshness:"initializing", ..State::default() })));
        let e = h.checkpoint(); h.publish(Some(json!({"generation":1,"reason":"initial"})), e, true);
        h.observe(|| false);
        let e = h.checkpoint(); h.publish_event(Some(json!({"generation":2,"reason":"event"})), Some(json!({"generation":2})), e, true);
        assert_eq!(h.snapshot()["recent_event"]["generation"], 2);
        h.publish(Some(json!({"generation":3,"reason":"periodic"})), e, true);
        assert_eq!(h.snapshot()["recent_event"]["generation"], 2);
        h.observe(|| true);
        assert!(h.snapshot()["recent_event"].is_null());
        h.publish_event(Some(json!({"generation":4,"reason":"event"})), Some(json!({"generation":4})), e, true);
        assert!(h.snapshot()["recent_event"].is_null());
        assert_eq!(h.snapshot()["freshness"], "recovering");
    }
    #[test]
    fn pending_and_loss_are_not_overwritten_by_old_checkpoint() {
        let h = Handle(Arc::new(Mutex::new(State { freshness:"initializing", ..State::default() })));
        let e = h.checkpoint(); h.publish(Some(json!({"generation":1})), e, true);
        assert_eq!(h.snapshot()["freshness"], "ready");
        h.observe(|| false); h.publish(Some(json!({"generation":2})), e, true);
        assert_eq!(h.snapshot()["freshness"], "pending");
        let e = h.checkpoint(); h.observe(|| true); h.publish(None, e, true);
        assert_eq!(h.snapshot()["freshness"], "recovering");
        h.phase("reconciling");
        assert_eq!(h.snapshot()["freshness"], "recovering");
    }
}

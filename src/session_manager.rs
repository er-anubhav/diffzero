//! Linux CLI manager: one detached watcher per session, no central daemon.
use super::*;
use serde_json::{json, Value};
use std::{
    ffi::OsString,
    os::{fd::{AsRawFd, FromRawFd, OwnedFd}, unix::{fs::MetadataExt, net::UnixStream, process::CommandExt}},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

#[derive(Parser)]
#[command(name = "diffzero --session-start")]
struct Start {
    directory: PathBuf,
    left: PathBuf,
    right: PathBuf,
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
    threads: Option<u16>,
    #[arg(long, default_value_t = 15, value_parser = clap::value_parser!(u64).range(0..=1000))]
    watch_batch_ms: u64,
    #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..=86400))]
    reconcile_seconds: u64,
    #[arg(long)]
    branch_index: bool,
    #[arg(long, conflicts_with = "branch_index")]
    session_checkpoint: bool,
}
#[derive(Parser)]
#[command(name = "diffzero --session-restart")]
struct Restart {
    directory: PathBuf,
    #[arg(long)]
    session_checkpoint: bool,
}
#[derive(Deserialize)]
struct Config {
    version: u32,
    left: PathBuf,
    right: PathBuf,
    watch_paths: bool,
    threads: Option<u16>,
    watch_batch_ms: u64,
    reconcile_seconds: u64,
}
fn private_dir(dir: &Path) -> Result<()> {
    let m = fs::symlink_metadata(dir)?;
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
        bail!("session directory must be private and owned by this user (not a symlink)");
    }
    Ok(())
}
fn saved(dir: &Path) -> Result<Config> {
    private_dir(dir)?;
    let p = dir.join("config.json");
    let m = fs::symlink_metadata(&p)?;
    if !m.is_file() || m.uid() != unsafe { libc::geteuid() } || m.len() > 65536 { bail!("invalid saved configuration"); }
    let c: Config = serde_json::from_reader(File::open(p)?)?;
    if c.version != 1 { bail!("unsupported session configuration"); }
    Ok(c)
}

// Read the live endpoint and bind the claimed PID to the kernel's peer credentials.
// No PID file is trusted; no offline report is returned as live.
fn live(dir: &Path) -> Result<(Value, libc::pid_t)> {
    private_dir(dir)?;
    let mut stream = UnixStream::connect(dir.join("status.sock"))?;
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let rc = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED,
        (&mut cred as *mut libc::ucred).cast(), &mut len) };
    if rc != 0 { return Err(std::io::Error::last_os_error().into()); }
    if len as usize != std::mem::size_of::<libc::ucred>() || cred.pid <= 0 || cred.uid != unsafe { libc::geteuid() } {
        bail!("session peer identity is invalid");
    }
    let mut bytes = Vec::new();
    (&mut stream).take(65536).read_to_end(&mut bytes)?;
    let v: Value = serde_json::from_slice(&bytes)?;
    if v["protocol"].as_u64() != Some(1) || v["server_pid"].as_i64() != Some(i64::from(cred.pid)) || v["instance_id"].as_str().is_none() {
        bail!("unsupported session response or peer identity mismatch");
    }
    Ok((v, cred.pid))
}
fn endpoint_dir(dir: &Path) -> Result<PathBuf> {
    let parent = dir.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    Ok(fs::canonicalize(parent)?.join(dir.file_name().context("session directory needs a name")?))
}
fn print_json(v: Value) -> Result<()> {
    println!("{}", serde_json::to_string(&v)?);
    Ok(())
}
fn launch(dir: &Path, c: Config, resume: bool, checkpoint: bool) -> Result<()> {
    let dir = endpoint_dir(dir)?;
    let left = root(&c.left)?;
    let right = root(&c.right)?;
    utf8(&dir)?; utf8(&left)?; utf8(&right)?;
    if left.starts_with(&right) || right.starts_with(&left) { bail!("watch requires separate non-overlapping roots"); }
    if dir.starts_with(&left) || dir.starts_with(&right) { bail!("session directory must be outside both roots"); }
    if checkpoint && !c.watch_paths { bail!("checkpoint requires path index"); }
    if resume { private_dir(&dir)?; }
    else {
        match fs::symlink_metadata(&dir) {
            Ok(_) => bail!("session already exists; use --session-restart"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
            Err(e) => return Err(e.into()),
        }
    }
    // Log is created with a unique name and private permissions outside the roots.
    // Keep it even when startup fails for diagnosis. No file is overwritten.
    let (log, log_path) = tempfile::Builder::new().prefix(".diffzero-").suffix(".log")
        .tempfile_in(dir.parent().context("session parent")?)?.keep()?;
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg(&left).arg(&right).args(["--summary", "--watch", "--json", "--session-dir"]).arg(&dir)
        .arg("--watch-batch-ms").arg(c.watch_batch_ms.to_string())
        .arg("--reconcile-seconds").arg(c.reconcile_seconds.to_string());
    if c.watch_paths { cmd.arg("--watch-paths"); }
    if let Some(n) = c.threads { cmd.arg("--threads").arg(n.to_string()); }
    if resume { cmd.arg("--session-resume"); }
    if checkpoint { cmd.arg("--session-checkpoint"); }
    cmd.stdin(Stdio::null()).stdout(Stdio::from(log.try_clone()?)).stderr(Stdio::from(log));
    // SAFETY: setsid is async-signal-safe; no allocation or locking before exec.
    unsafe { cmd.pre_exec(|| {
        if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
    }); }
    let mut child = cmd.spawn().with_context(|| format!("launch failed; log: {}", log_path.display()))?;
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(status) = child.try_wait()? { bail!("watcher exited ({status}); log: {}", log_path.display()); }
        if let Ok((status, pid)) = live(&dir) {
            if pid as u32 == child.id() {
                // This only confirms the server has bound its socket, not that indexing is complete.
                return print_json(json!({"session":dir,"server_pid":pid,"instance_id":status["instance_id"],
                    "freshness":status["freshness"],"log":log_path}));
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill(); let _ = child.wait();
            bail!("watcher did not become reachable; stopped launch; log: {}", log_path.display());
        }
        thread::sleep(Duration::from_millis(20));
    }
}
fn stop(dir: &Path) -> Result<()> {
    let (before, pid) = live(dir).context("no verified live session to stop")?;
    // Open a kernel process handle. Recheck endpoint identity before signalling
    // so an exit/restart or PID reuse cannot redirect the request.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0u32) };
    if fd < 0 { return Err(std::io::Error::last_os_error()).context("pidfd_open failed; requires Linux pidfd support"); }
    let fd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    let (after, again) = live(dir)?;
    if again != pid || before["instance_id"] != after["instance_id"] { bail!("session changed during stop; retry"); }
    let rc = unsafe { libc::syscall(libc::SYS_pidfd_send_signal, fd.as_raw_fd(), libc::SIGTERM,
        std::ptr::null::<libc::siginfo_t>(), 0u32) };
    if rc < 0 { return Err(std::io::Error::last_os_error()).context("pidfd_send_signal failed"); }
    let mut p = libc::pollfd { fd:fd.as_raw_fd(), events:libc::POLLIN, revents:0 };
    let rc = unsafe { libc::poll(&mut p, 1, 5000) };
    if rc < 0 { return Err(std::io::Error::last_os_error()).context("waiting for watcher exit"); }
    if rc == 0 || p.revents & libc::POLLIN == 0 { bail!("stop requested but process exit not confirmed"); }
    print_json(json!({"stopped":true,"server_pid":pid,"instance_id":before["instance_id"],"session":dir}))
}
fn list(parent: &Path) -> Result<()> {
    let mut rows = Vec::new();
    for item in fs::read_dir(parent)? {
        let path = item?.path();
        let Ok(c) = saved(&path) else { continue; };
        let status = live(&path);
        let (state, pid, instance) = match status {
            Ok((v,pid)) => (v["freshness"].clone(), json!(pid), v["instance_id"].clone()),
            Err(_) => (json!("unreachable"), Value::Null, Value::Null),
        };
        rows.push(json!({"session":path,"left":c.left,"right":c.right,"freshness":state,"server_pid":pid,"instance_id":instance}));
    }
    rows.sort_by(|a,b| a["session"].as_str().cmp(&b["session"].as_str()));
    print_json(json!({"sessions":rows}))
}

pub(super) fn run(raw: &[OsString]) -> Result<()> {
    let name = raw[1].to_str().context("invalid session manager command")?;
    match name {
        "--session-start" => {
            let a = Start::try_parse_from(&raw[1..])?;
            launch(&a.directory, Config { version:1, left:a.left, right:a.right, watch_paths:!a.branch_index,
                threads:a.threads, watch_batch_ms:a.watch_batch_ms, reconcile_seconds:a.reconcile_seconds }, false, a.session_checkpoint)
        }
        "--session-restart" => {
            let a = Restart::try_parse_from(&raw[1..])?;
            let c = saved(&a.directory)?;
            launch(&a.directory, c, true, a.session_checkpoint)
        }
        "--session-stop" | "--session-list" => {
            if raw.len() != 3 { bail!("usage: diffzero {name} DIRECTORY"); }
            let dir = Path::new(&raw[2]);
            if name == "--session-stop" { stop(dir) } else { list(dir) }
        }
        _ => bail!("unknown session manager command"),
    }
}

use serde::Deserialize;
use serde_json::Value;
use std::{path::{Path, PathBuf}, process::Command};

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status { Added, Removed, Modified, TypeChanged }
#[derive(Debug, Deserialize)]
pub struct Change { pub path: String, pub status: Status }
#[derive(Debug, Default, Deserialize)]
pub struct Counts { pub added: usize, pub removed: usize, pub modified: usize, pub type_changed: usize, pub unchanged: usize }
#[derive(Debug, Deserialize)]
pub struct Report {
    #[serde(flatten)] pub counts: Counts,
    pub changes: Vec<Change>, pub elapsed_ms: u64, pub bytes_read: u64,
    pub summary_only: bool,
    #[serde(default)] pub excluded_names: Vec<String>,
}
impl Report {
    pub fn validate_mode(&self, summary: bool) -> Result<(), String> {
        if summary {
            if !self.summary_only || !self.changes.is_empty() { return Err("Invalid summary-only response".into()); }
            return Ok(());
        }
        self.validate()
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.summary_only { return Err("Engine returned a summary, not a file list".into()); }
        let mut totals = [0usize; 4];
        for c in &self.changes { totals[match c.status { Status::Added=>0, Status::Removed=>1, Status::Modified=>2, Status::TypeChanged=>3 }] += 1; }
        if totals != [self.counts.added, self.counts.removed, self.counts.modified, self.counts.type_changed] {
            return Err("Engine result counts do not match its file list".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode { Files, Summary, Streaming }
impl Mode {
    pub fn label(self) -> &'static str { match self { Self::Files=>"Full file list", Self::Summary=>"Standard summary", Self::Streaming=>"Low-memory summary" } }
}
pub struct Snapshot { pub left: PathBuf, pub right: PathBuf, pub report: Report, pub wall_ms: u128, pub mode: Mode }

// Virtual groups derived only from reported differences, never from live disk state.
// A direct difference at a folder path is retained separately from its descendants.
#[derive(Debug, PartialEq, Eq)]
pub enum FolderRow { Group { path: PathBuf, count: usize }, Entry(usize) }
pub fn folder_rows(report: &Report, visible: &[usize], folder: &Path) -> Vec<FolderRow> {
    use std::{collections::BTreeMap, path::Component};
    let mut groups = BTreeMap::<&std::ffi::OsStr, usize>::new();
    let mut direct = Vec::new();
    for &idx in visible {
        let Ok(tail) = Path::new(&report.changes[idx].path).strip_prefix(folder) else { continue; };
        let mut parts = tail.components();
        let Some(Component::Normal(first)) = parts.next() else { continue; };
        if parts.next().is_some() { *groups.entry(first).or_default() += 1; }
        else { direct.push(FolderRow::Entry(idx)); }
    }
    groups.into_iter().map(|(name,count)|FolderRow::Group{path:folder.join(name),count}).chain(direct).collect()
}
pub fn matching(report: &Report, query: &str, filter: Option<Status>) -> Vec<usize> {
    let q = query.to_lowercase();
    report.changes.iter().enumerate().filter_map(|(i,c)| {
        (filter.map_or(true, |s| s == c.status) && (q.is_empty() || c.path.to_lowercase().contains(&q))).then_some(i)
    }).collect()
}
fn run_json<T: serde::de::DeserializeOwned>(engine: &Path, args: &[String]) -> Result<T, String> {
    let output = Command::new(engine).args(args).output().map_err(|e| format!("Cannot launch {}: {e}", engine.display()))?;
    let code = output.status.code();
    // Exit 1 means differences or a live endpoint that is not ready yet.
    if !matches!(code, Some(0) | Some(1)) { return Err(format!("Engine exited {:?}: {}", code, String::from_utf8_lossy(&output.stderr).trim())); }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("Invalid engine JSON ({e}): {}", String::from_utf8_lossy(&output.stderr).trim()))
}
pub fn parse_exclusions(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for name in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if !names.iter().any(|n: &String| n.as_str() == name) { names.push(name.to_owned()); }
    }
    names
}
pub fn compare(engine: &Path, left: &str, right: &str, threads: u16, mode: Mode, exclusions: &[String]) -> Result<Snapshot, String> {
    let start = std::time::Instant::now();
    let left = std::fs::canonicalize(left).map_err(|e| format!("Left directory: {e}"))?;
    let right = std::fs::canonicalize(right).map_err(|e| format!("Right directory: {e}"))?;
    if !left.is_dir() || !right.is_dir() { return Err("Both roots must be directories".into()); }
    let l = left.to_str().ok_or("Left path is not UTF-8")?;
    let r = right.to_str().ok_or("Right path is not UTF-8")?;
    let mut args = vec![l.into(),r.into(),"--json".into(),"--threads".into(),threads.to_string()];
    if mode != Mode::Files { args.push("--summary".into()); }
    if mode == Mode::Streaming { args.push("--stream-summary".into()); }
    for name in exclusions { args.push(format!("--exclude-name={name}")); }
    let report: Report = run_json(engine, &args)?;
    if report.excluded_names.as_slice() != exclusions { return Err("Engine did not confirm the requested exclusion rules".into()); }
    report.validate_mode(mode != Mode::Files)?;
    Ok(Snapshot { left, right, report, wall_ms: start.elapsed().as_millis(), mode })
}
#[derive(Debug, Clone)]
pub enum Action { Start { left: String, right: String, threads: u16, checkpoint: bool }, Status, Stop, Restart { checkpoint: bool }, List }
impl Action {
    pub fn title(&self) -> &'static str { match self { Self::Start {..} => "Start", Self::Status => "Status", Self::Stop => "Stop", Self::Restart {..} => "Restart", Self::List => "List" } }
    pub fn args(&self, dir: &str) -> Result<Vec<String>, String> {
        if dir.trim().is_empty() { return Err("Enter a session path".into()); }
        let mut args: Vec<String> = match self {
            Self::Start { left, right, threads, checkpoint } => {
                if left.trim().is_empty() || right.trim().is_empty() { return Err("Enter both comparison roots".into()); }
                let mut a = vec!["--session-start".into(), dir.into(), left.clone(), right.clone(), "--threads".into(), threads.to_string(), "--watch-batch-ms".into(), "2".into()];
                if *checkpoint { a.push("--session-checkpoint".into()); } a
            },
            Self::Status => vec!["--session-status".into(),dir.into()],
            Self::Stop => vec!["--session-stop".into(),dir.into()],
            Self::Restart { checkpoint } => { let mut a=vec!["--session-restart".into(),dir.into()]; if *checkpoint { a.push("--session-checkpoint".into()); } a },
            Self::List => vec!["--session-list".into(),dir.into()],
        };
        args.shrink_to_fit(); Ok(args)
    }
}
pub fn session(engine: &Path, dir: &str, action: &Action) -> Result<Value,String> {
    let v: Value = run_json(engine, &action.args(dir)?)?;
    if matches!(action, Action::Status) && (v["protocol"].as_u64() != Some(1) || v["freshness"].as_str().is_none()) { return Err("Unsupported session status response".into()); }
    Ok(v)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn exclusion_input() {
        assert_eq!(parse_exclusions(" .git, target, ,target, node_modules "), vec![".git".to_owned(), "target".to_owned(), "node_modules".to_owned()]);
    }
    #[test] fn report_and_filter() {
        let r: Report = serde_json::from_str(r#"{"added":1,"removed":1,"modified":0,"type_changed":0,"unchanged":2,"elapsed_ms":2,"bytes_read":0,"summary_only":false,"changes":[{"path":"A.txt","status":"added"},{"path":"B.png","status":"removed"}]}"#).unwrap();
        r.validate().unwrap(); assert_eq!(matching(&r,"a.TXT",None),vec![0]); assert_eq!(matching(&r,"",Some(Status::Removed)),vec![1]);
    }
    #[test] fn rejects_incomplete_result() {
        let r: Report=serde_json::from_str(r#"{"added":1,"removed":0,"modified":0,"type_changed":0,"unchanged":0,"elapsed_ms":0,"bytes_read":0,"summary_only":false,"changes":[]}"#).unwrap(); assert!(r.validate().is_err());
    }
    #[test] fn summary_mode_distinguishes_empty_list_from_missing_data() {
        let r: Report=serde_json::from_str(r#"{"added":8,"removed":2,"modified":0,"type_changed":0,"unchanged":1,"elapsed_ms":2,"bytes_read":0,"summary_only":true,"changes":[]}"#).unwrap();
        assert!(r.validate_mode(true).is_ok()); assert!(r.validate_mode(false).is_err());
    }
    #[test] fn hierarchy_preserves_direct_entries_and_prefix_boundaries() {
        let r: Report=serde_json::from_str(r#"{"added":4,"removed":0,"modified":0,"type_changed":0,"unchanged":0,"elapsed_ms":0,"bytes_read":0,"summary_only":false,"changes":[{"path":"a","status":"added"},{"path":"a/x","status":"added"},{"path":"ab/y","status":"added"},{"path":"a/sub/z","status":"added"}]}"#).unwrap();
        // Path components, not string prefixes: a must not capture ab.
        assert_eq!(folder_rows(&r,&[0,1,2,3],Path::new("")),vec![FolderRow::Group{path:PathBuf::from("a"),count:2},FolderRow::Group{path:PathBuf::from("ab"),count:1},FolderRow::Entry(0)]);
        assert_eq!(folder_rows(&r,&[0,1,2,3],Path::new("a")),vec![FolderRow::Group{path:PathBuf::from("a").join("sub"),count:1},FolderRow::Entry(1)]);
        assert_eq!(folder_rows(&r,&[2],Path::new("a")),vec![]);
    }
    #[test] fn path_args_are_not_shell_commands() {
        let a=Action::Start {left:"/a b".into(),right:"/c;d".into(),threads:4,checkpoint:false}.args("/session").unwrap(); assert_eq!(&a[2],"/a b"); assert_eq!(&a[3],"/c;d"); assert!(!a.contains(&"--session-checkpoint".into()));
    }
}

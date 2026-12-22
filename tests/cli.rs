use std::{fs, path::Path, process::Command};
use serde_json::Value;

fn run(left: &Path, right: &Path, flags: &[&str], expected: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_diffzero"))
        .arg(left).arg(right).arg("--json").arg("--threads").arg("2")
        .args(flags).output().unwrap();
    assert_eq!(output.status.code(), Some(expected), "{}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn detects_differences_and_reuses_verified_pairs() {
    let temp = tempfile::tempdir().unwrap();
    let left = temp.path().join("left");
    let right = temp.path().join("right");
    fs::create_dir(&left).unwrap(); fs::create_dir(&right).unwrap();
    fs::write(left.join("same"), b"hello").unwrap();
    fs::write(right.join("same"), b"hello").unwrap();
    fs::write(left.join("different"), b"aaaa").unwrap();
    fs::write(right.join("different"), b"bbbb").unwrap();
    fs::write(left.join("removed"), b"x").unwrap();
    fs::write(right.join("added"), b"x").unwrap();
    fs::create_dir(left.join("type")).unwrap();
    fs::write(right.join("type"), b"x").unwrap();
    let cache = temp.path().join("cache.json");
    let flags = ["--cache", cache.to_str().unwrap()];
    let first = run(&left, &right, &flags, 1);
    for k in ["added", "removed", "modified", "type_changed", "unchanged"] { assert_eq!(first[k].as_u64(), Some(1), "{k}"); }
    assert_eq!(first["checked_file_pairs"].as_u64(), Some(2));
    let second = run(&left, &right, &flags, 1);
    assert_eq!(second["cache_hits"].as_u64(), Some(2));
    assert_eq!(second["bytes_read"].as_u64(), Some(0));
    fs::write(right.join("same"), b"different length").unwrap();
    let third = run(&left, &right, &flags, 1);
    assert_eq!(third["cache_hits"].as_u64(), Some(1));
    assert_eq!(third["modified"].as_u64(), Some(2));
    let full = run(&left, &right, &[flags[0], flags[1], "--verify"], 1);
    assert_eq!(full["cache_hits"].as_u64(), Some(0));
    assert_eq!(full["changes"], third["changes"]);
}

#[test]
fn identical_empty_and_nested_trees() {
    let temp = tempfile::tempdir().unwrap();
    let a = temp.path().join("a"); let b = temp.path().join("b");
    fs::create_dir_all(a.join("nested")).unwrap();
    fs::create_dir_all(b.join("nested")).unwrap();
    fs::write(a.join("nested/empty"), []).unwrap();
    fs::write(b.join("nested/empty"), []).unwrap();
    let r = run(&a, &b, &[], 0);
    assert_eq!(r["unchanged"].as_u64(), Some(2));
    assert_eq!(r["bytes_read"].as_u64(), Some(0));
}

#[cfg(unix)]
#[test]
fn does_not_follow_symlinks() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a"); let b = t.path().join("b");
    fs::create_dir(&a).unwrap(); fs::create_dir(&b).unwrap();
    symlink("missing", a.join("link")).unwrap();
    symlink("other", b.join("link")).unwrap();
    let r = run(&a, &b, &[], 1);
    assert_eq!(r["modified"].as_u64(), Some(1));
}

#[test]
fn rejects_cache_inside_tree() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a"); let b = t.path().join("b");
    fs::create_dir(&a).unwrap(); fs::create_dir(&b).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_diffzero")).arg(&a).arg(&b)
        .arg("--cache").arg(a.join("cache.json")).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(!a.join("cache.json").exists());
}


#[test]
fn summary_preserves_counts_and_difference_exit_code() {
    let temp = tempfile::tempdir().unwrap();
    let a = temp.path().join("a"); let b = temp.path().join("b");
    fs::create_dir(&a).unwrap(); fs::create_dir(&b).unwrap();
    fs::write(a.join("removed"), b"a").unwrap();
    fs::write(b.join("added"), b"b").unwrap();
    fs::write(a.join("same"), b"same").unwrap();
    fs::write(b.join("same"), b"same").unwrap();
    let full = run(&a, &b, &[], 1);
    let summary = run(&a, &b, &["--summary"], 1);
    for k in ["added", "removed", "modified", "type_changed", "unchanged", "bytes_read"] {
        assert_eq!(full[k], summary[k], "{k}");
    }
    assert_eq!(summary["summary_only"], true);
    assert_eq!(summary["changes"].as_array().unwrap().len(), 0);
}

#[test]
fn detects_last_byte_difference_in_large_file() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a"); let b = t.path().join("b");
    fs::create_dir(&a).unwrap(); fs::create_dir(&b).unwrap();
    let mut payload = vec![7u8; 600_000];
    fs::write(a.join("file"), &payload).unwrap();
    *payload.last_mut().unwrap() = 8;
    fs::write(b.join("file"), &payload).unwrap();
    let result = run(&a, &b, &[], 1);
    assert_eq!(result["modified"].as_u64(), Some(1));
    assert_eq!(result["bytes_read"].as_u64(), Some(1_200_000));
}

#[test]
fn interleaved_unmatched_and_matched_entries_remain_sorted() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a"); let b = t.path().join("b");
    fs::create_dir(&a).unwrap(); fs::create_dir(&b).unwrap();
    for (root, name, bytes) in [(&a, "a", b"1"), (&a, "b", b"2"),
                                (&b, "b", b"3"), (&b, "c", b"4")] {
        fs::write(root.join(name), bytes).unwrap();
    }
    let full = run(&a, &b, &[], 1);
    assert_eq!(full["changes"], serde_json::json!([
        {"path":"a","status":"removed"}, {"path":"b","status":"modified"},
        {"path":"c","status":"added"}
    ]));
    assert_eq!(full["checked_file_pairs"], 1);
    for k in ["scan", "merge", "compare", "finalize", "cache_load", "cache_save"] {
        assert!(full["phase_ms"][k].as_f64().unwrap() >= 0.0);
    }
    let summary = run(&a, &b, &["--summary"], 1);
    for k in ["added", "removed", "modified", "unchanged", "checked_file_pairs", "bytes_read"] {
        assert_eq!(full[k], summary[k]);
    }
}

#[test]
fn stream_summary_matches_default_on_nested_mixed_trees() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a"); let b = t.path().join("b");
    for d in ["common/sub", "left_only/deep", "type_to_file/child"] {
        fs::create_dir_all(a.join(d)).unwrap();
    }
    for d in ["common/sub", "right_only/deep", "type_to_dir/child"] {
        fs::create_dir_all(b.join(d)).unwrap();
    }
    for (base, path, content) in [
        (&a, "common/sub/equal", "yes"), (&b, "common/sub/equal", "yes"),
        (&a, "common/changed", "a"), (&b, "common/changed", "b"),
        (&a, "left_only/deep/file", "a"), (&b, "right_only/deep/file", "b"),
        (&a, "type_to_file/child/file", "a"), (&b, "type_to_file", "b"),
        (&a, "type_to_dir", "a"), (&b, "type_to_dir/child/file", "b"),
    ] { fs::write(base.join(path), content).unwrap(); }
    let old = run(&a, &b, &["--summary"], 1);
    let new = run(&a, &b, &["--summary", "--stream-summary"], 1);
    for k in ["added", "removed", "modified", "type_changed", "unchanged", "bytes_read", "checked_file_pairs", "cache_hits"] {
        assert_eq!(old[k], new[k], "{k}");
    }
    assert_eq!(new["changes"], serde_json::json!([]));
    assert_eq!(new["type_changed"], 2);
}

#[cfg(unix)]
#[test]
fn stream_summary_preserves_symlink_semantics() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a"); let b = t.path().join("b");
    fs::create_dir_all(a.join("only")).unwrap(); fs::create_dir(&b).unwrap();
    symlink("..", a.join("only/loop")).unwrap();
    symlink("missing", a.join("link")).unwrap();
    symlink("other", b.join("link")).unwrap();
    let old = run(&a, &b, &["--summary"], 1);
    let new = run(&a, &b, &["--summary", "--stream-summary"], 1);
    for k in ["added", "removed", "modified", "type_changed", "unchanged", "bytes_read", "checked_file_pairs"] {
        assert_eq!(old[k], new[k], "{k}");
    }
}

#[test]
fn stream_summary_rejects_cache_and_requires_summary() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a"); let b = t.path().join("b");
    fs::create_dir(&a).unwrap(); fs::create_dir(&b).unwrap();
    let cache = t.path().join("cache.json");
    for flags in [vec!["--stream-summary"], vec!["--stream-summary", "--summary", "--cache", cache.to_str().unwrap()]] {
        let output = Command::new(env!("CARGO_BIN_EXE_diffzero")).arg(&a).arg(&b).args(flags).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
    }
    assert!(!cache.exists());
    let report = run(&a, &b, &["--summary", "--stream-summary"], 0);
    assert_eq!(report["unchanged"], 0);
}

#[test]
fn binary_cache_reuse_invalidation_and_corruption() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a"); let b = t.path().join("b");
    fs::create_dir(&a).unwrap(); fs::create_dir(&b).unwrap();
    fs::write(a.join("same"), b"same").unwrap();
    fs::write(b.join("same"), b"same").unwrap();
    fs::write(a.join("changed"), b"aaaa").unwrap();
    fs::write(b.join("changed"), b"bbbb").unwrap();
    let path = t.path().join("cache.bin");
    let name = path.to_str().unwrap();
    let flags = ["--cache", name, "--binary-cache"];
    let first = run(&a, &b, &flags, 1);
    let second = run(&a, &b, &flags, 1);
    assert_eq!(first["changes"], second["changes"]);
    assert_eq!(second["cache_hits"], 2);
    assert_eq!(second["bytes_read"], 0);
    fs::write(b.join("same"), b"new length").unwrap();
    let third = run(&a, &b, &flags, 1);
    assert_eq!(third["cache_hits"], 1);
    assert_eq!(third["modified"], 2);
    let full = run(&a, &b, &[], 1);
    assert_eq!(third["changes"], full["changes"]);
    let original = fs::read(&path).unwrap();
    for bad in [original[..original.len()-1].to_vec(), {
        let mut v = original.clone(); v[12] ^= 1; v
    }] {
        fs::write(&path, bad).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_diffzero"))
            .arg(&a).arg(&b).args(flags).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
    }
    let verified = run(&a, &b, &["--cache", name, "--binary-cache", "--verify"], 1);
    assert_eq!(verified["cache_hits"], 0);
    assert_eq!(verified["changes"], full["changes"]);
    assert_eq!(run(&a, &b, &flags, 1)["cache_hits"], 2);
}

#[test]
fn binary_cache_different_roots_are_not_reused() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a"); let b = t.path().join("b"); let c = t.path().join("c");
    for p in [&a, &b, &c] { fs::create_dir(p).unwrap(); fs::write(p.join("file"), b"same").unwrap(); }
    let path = t.path().join("cache.bin");
    let flags = ["--cache", path.to_str().unwrap(), "--binary-cache"];
    run(&a, &b, &flags, 0);
    assert_eq!(run(&a, &c, &flags, 0)["cache_hits"], 0);
    assert_eq!(run(&a, &c, &flags, 0)["cache_hits"], 1);
}

#[test]
fn exclusions_prune_both_engines_and_preserve_name_boundaries() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a"); let b = t.path().join("b");
    for root in [&a, &b] {
        fs::create_dir_all(root.join("shared/target/deep")).unwrap();
        fs::write(root.join("shared/target/deep/ignored"), b"ignored").unwrap();
        fs::write(root.join("shared/keep"), b"same").unwrap();
        fs::write(root.join("shared/targeted"), b"same").unwrap();
    }
    fs::write(a.join("shared/target/deep/only-left"), b"ignored").unwrap();
    fs::create_dir_all(a.join("only-left/target")).unwrap();
    fs::write(a.join("only-left/target/ignored"), b"ignored").unwrap();
    fs::write(a.join("only-left/keep"), b"left").unwrap();
    fs::create_dir_all(b.join("only-right/target")).unwrap();
    fs::write(b.join("only-right/target/ignored"), b"ignored").unwrap();
    fs::write(b.join("only-right/keep"), b"right").unwrap();
    fs::write(a.join(".git"), b"ignored file").unwrap();
    fs::create_dir(b.join(".git")).unwrap();
    fs::write(b.join(".git/config"), b"ignored").unwrap();
    fs::write(a.join("Target"), b"case sensitive").unwrap();
    let flags = ["--exclude-name=target", "--exclude-name=.git"];
    let full = run(&a, &b, &flags, 1);
    assert_eq!(full["added"], 2); assert_eq!(full["removed"], 3);
    assert_eq!(full["unchanged"], 3); assert_eq!(full["type_changed"], 0);
    assert_eq!(full["modified"], 0);
    assert_eq!(full["excluded_names"], serde_json::json!(["target", ".git"]));
    assert_eq!(full["checked_file_pairs"], 2);
    for summary in [vec![flags[0], flags[1], "--summary"], vec![flags[0], flags[1], "--summary", "--stream-summary"]] {
        let result = run(&a, &b, &summary, 1);
        for key in ["added", "removed", "unchanged", "modified", "type_changed", "bytes_read", "checked_file_pairs", "excluded_names"] {
            assert_eq!(result[key], full[key], "{key}");
        }
        assert_eq!(result["changes"], serde_json::json!([]));
    }
    let all = run(&a, &b, &[], 1);
    assert!(all["removed"].as_u64().unwrap() > 3);
    assert_eq!(all["type_changed"], 1);
}

#[test]
fn exclusion_rejects_paths_and_incompatible_modes() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a"); let b = t.path().join("b");
    fs::create_dir(&a).unwrap(); fs::create_dir(&b).unwrap();
    let cache = t.path().join("cache.json");
    for flags in [vec!["--exclude-name=a/b"], vec!["--exclude-name=.."], vec!["--exclude-name=target", "--cache", cache.to_str().unwrap()], vec!["--exclude-name=target", "--summary", "--watch"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_diffzero")).arg(&a).arg(&b).args(flags).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
    }
}

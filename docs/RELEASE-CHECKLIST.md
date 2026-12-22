# Linux beta release gates

Candidate: 1.0.0-beta.2. This documentation update does not change Rust code or version.

## Evidence available

- Earlier v0.9.5: 25 engine and 9 desktop tests passed; five event-status cases and two overflow rounds passed on the developer laptop.
- Earlier v0.8.3: background manager lifecycle passed.
- Beta.1: developer screenshots show launcher registration and running desktop.
- Beta.2: developer screenshots show the new icon in the launcher and application header and the running light-theme UI.

## Required before publishing

- [ ] Resolve the reported existing DiffZero name in the related diff-tool category; verify repository, package, domain and trademark availability. This is a working name, not clearance.
- [ ] Replace the Debian maintainer placeholder `maintainers@diffzero.invalid` with an approved contact.
- [ ] Capture and commit both generated Cargo.lock files from the tested build. Update CI/builds to use `--locked` once present.
- [ ] Run all engine/desktop tests and manager, session lifecycle, recent-event, overflow and checkpoint harnesses on beta.2; retain logs.
- [ ] Generate real `.deb` and run `packaging/smoke-deb.py` against it; install/uninstall on a clean target Ubuntu/Debian VM, including dependency resolution, launcher and both themes.
- [ ] Verify folder picker, search/filter, exclusions, text preview, keyboard shortcuts, and live-session start/status/stop/restart on installed binaries.
- [ ] Rerun benchmarks on beta.2 with stable synthetic datasets; record metadata and raw outputs.
- [ ] Capture public screenshots on synthetic roots, with no personal paths, filenames, IPs, emails or background applications.
- [ ] Review dependency licenses, security advisories, package metadata and published artifacts; preserve MIT notice.
- [ ] Confirm CI passes; Windows jobs are experimental, not a supported platform declaration.
- [ ] Create approved public repository and tag only after clearance. Attach tested `.deb`, source archive, changelog and SHA-256 checksums. Mark release pre-release/beta.

## Local repository preparation

Start with a new private repository or a local Git repository. Do not initialize in the parent Documents/Diff directory. Inspect staged filenames before committing; never include caches, logs, real directory output or credentials. Existing `.gitignore` excludes build artifacts. No remote has been created by this documentation update.

```sh
git init -b main
git add .
git status --short
git diff --cached --stat
# Review staged content, including lockfiles and package contact, before committing.
git commit -m 'Prepare DiffZero Linux beta'
```

After all gates pass, create an approved remote and push, then tag `v1.0.0-beta.2`. Do not publish until naming clearance is resolved.

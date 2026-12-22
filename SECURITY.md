# Security Policy

## Supported Versions

| Version | Supported |
| --- | --- |
| `1.0.0-beta.2` | Yes (current Linux beta) |
| `< 1.0.0-beta.2` | No |

## Reporting a Vulnerability

**Please do not open a public GitHub issue for security vulnerabilities.**

Use one of the following private channels:
1. **GitHub Security Advisories (preferred):** [Report a vulnerability privately](https://github.com/er-anubhav/diffzero/security/advisories/new)
2. **Direct Email:** `er.tripathianubhav@gmail.com`

Include as much detail as possible:
- DiffZero version and platform/filesystem
- Minimal reproduction steps using disposable directories
- Impact assessment (e.g., symlink traversal escape, IPC privilege boundary, cache/preview bypass)

We aim to acknowledge reports within **72 hours** and provide a status update or remediation plan within **7 days**.

## Security & Trust Model

- **Read-only by design:** DiffZero never writes, moves, syncs, or deletes files in compared roots.
- **Symlinks & previews:** Symbolic links are not followed during comparison or bounded text preview (`O_NOFOLLOW` on Linux).
- **Metadata caches & checkpoints:** Opt-in `--cache` and `--session-checkpoint` modes trust filesystem metadata on local drives and are not cryptographic integrity proofs; use exact mode for untrusted data.
- **Local IPC boundary:** Live Watch Unix sockets and session directories rely on same-user filesystem permissions and must be placed outside compared roots.

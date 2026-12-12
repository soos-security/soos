# `soos-companion-state` Crate — Owner-Checked State Files of the Remote Companion

## 1. Purpose

`soos-companion-state` (`crates/companion-state`) holds the owner-checked state-file primitives of the remote
companion `soos-remote`: the bounded read of a file owned by the companion's user, the check of its parent directory,
the atomic write and the exclusive lock on `<path>.lock`. It also holds the two seam aliases the companion's stores and
pollers share, `UnixClock` and `BoxFuture`. It is PR 8 of the split of `soos-remote` (GitHub #671, spec
`AI/architect_spec_split_remote_daemon.md` sections 4 to 6, owner answer Q3, ADR 2026-12-10 "Split of `soos-remote`
Into Domain Crates", ADR 2026-12-12 "Extraction of `soos-companion-state` From `soos-remote`", matrix SPL1–SPL13). It
is the enabler of PR 9 (`soos-password-alerts`), whose alert acknowledgement file and clock need these items outside
`soos-remote`.

Its domain is "files of the companion owned by the user, written atomically under a lock". It is not a "util" crate:
its public API is the closed allow-list below, pinned by SPL13
(`soos-invariants::crate_split_contract::test_spl13_companion_state_api_is_closed`). It is a leaf business crate:
`#![forbid(unsafe_code)]`, no logging, no Tokio, no `zbus`, no process spawn, and it never creates a directory. It has
no soos dependency. Only `soos-remote`, `soos-password-alerts` (since PR 9) and
`soos-push-core` (since the push extraction) depend on it (SPL2, SPL13).

## 2. Public API (closed allow-list, SPL13)

| Item | Role | Moved from |
|---|---|---|
| `read_owned_file`, `read_owned_file_with_capacity` | open `O_RDONLY \| O_NOFOLLOW \| O_NONBLOCK \| O_CLOEXEC`; on the same descriptor require a regular file owned by the given uid with no group or world bit (`mode & 0o077 == 0`) and at most the caller's bound; bounded read through `take(bound + 1)`; a missing file is `Ok(None)`; a symlink is `Insecure` | `crates/remote/src/credentials.rs` |
| `check_parent_dir` | the parent directory exists, is owned by the uid and is neither group- nor world-writable | `crates/remote/src/credentials.rs` |
| `write_atomic` | `<name>.tmp-<8 hex>` created exclusively with mode `0600` and `O_NOFOLLOW` in the same directory, `write_all`, `sync_all`, `rename`, best-effort directory `fsync`; on failure the temp file is removed and the target is untouched | `crates/remote/src/credentials.rs` |
| `try_lock_file`, `StoreLock` | one non-blocking attempt at the exclusive `flock` of `<path>.lock` (`O_CREAT \| O_NOFOLLOW \| O_CLOEXEC`, mode `0600`, owner checked); `Ok(None)` when held elsewhere; released on drop | `crates/remote/src/credentials.rs` |
| `FileStamp` | `(dev, ino, len, mtime, mtime_nsec)` of a read; a different stamp means reload | `crates/remote/src/credentials.rs` |
| `StateFileError` | `Io`, `Insecure`, `TooLarge`: the I/O part of the credential store's `StoreError` | new name for the I/O variants of `StoreError` |
| `UnixClock` | `Arc<dyn Fn() -> u64 + Send + Sync>`, the Unix-time-in-ms clock seam | `crates/remote/src/server.rs` |
| `BoxFuture` | `Pin<Box<dyn Future<Output = T> + Send + 'a>>`, the object-safe future of the source seams | `crates/remote/src/journal.rs` |

The function bodies are the moved code; only the error type and one signature changed (section 3).

## 3. Changes made by the move

- **Error type.** The primitives returned the credential store's `StoreError`, but only ever produced its `Io`,
  `Insecure` and `TooLarge` variants. They now return `StateFileError` with exactly those three variants.
  `soos-remote` maps it onto `StoreError` variant for variant (`impl From<StateFileError> for StoreError`), so every
  `StoreError` message and every mapping of the Web Push, network-ledger and enrollment-code stores is unchanged.
- **CSPRNG parameter.** `write_atomic` took `&soos_web_crypto::RandomSource`. To keep this crate free of the web
  cryptography (spec section 4 graph: dependencies `nix` and `thiserror` only), it takes `&R` where `R` derefs to a
  `Fn(&mut [u8]) -> Result<(), E>` closure; `RandomSource` (an `Arc` of such a closure) is passed unchanged by every
  caller. A failing source is still `Io` and still creates nothing.
- **Visibility.** The primitives were `pub(crate)`; they are `pub` in this crate, bounded by the SPL13 allow-list.

## 4. Compatibility with `soos-remote`

`soos-remote` keeps every former public path through re-exports (spec rule 2): `soos_remote::credentials::{FileStamp,
StoreLock}`, `soos_remote::server::UnixClock` and `soos_remote::journal::BoxFuture`. Its modules that used the
`pub(crate)` primitives (`credentials`, `alerts`, `enroll`, `offline`, `passkey_watch`, `push`, `sessions_revoke`)
import them from `soos_companion_state`.

## 5. Tests

No test moved: every test of these primitives drives them through a store of `soos-remote` (`credentials_tests`,
`push_tests`, `offline_tests`, `enroll_tests`, `passkey_watch_tests`, `alerts_tests` and their server suites), so the
suites stay in `crates/remote/tests/it/` unchanged, with the same test count (spec rule 4). The crate's own contract is
the SPL13 invariant.

```sh
cargo test --locked -p soos-remote --all-features
cargo test --locked -p soos-invariants --all-features crate_split
```

## 6. Dependencies

`nix` (open flags, `Errno`, `Flock`) and `thiserror`, both from `[workspace.dependencies]`. No feature, no
dev-dependency.

# Walkthrough 379 — Extraction of `soos-companion-state` from `soos-remote` (PR 8 of the split)

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), PR 8 of the sequence in spec section 6 — **Branch**:
  `chore/extract-companion-state-slice`
- **Spec**: `AI/architect_spec_split_remote_daemon.md` sections 4–6 (rules 1–10, acceptance A1–A10)
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" (owner answers Q3, Q7) and 2026-12-12 "Extraction
  of `soos-companion-state` From `soos-remote`" (the decisions of this PR)
- **Matrix criteria**: SPL1–SPL9 and SPL13 implemented for this PR; SPL10 partial (agent-box figures only)

## 1. Context

Wave B of the split starts with the enabler of PR 9 (`soos-password-alerts`): `alerts.rs` writes its acknowledgement
file with `credentials::write_atomic` and reads time through `server::UnixClock`, so neither can leave `soos-remote`
while those items live there. The owner accepted a dedicated crate for them (Q3) on the condition that its public API
is a closed allow-list (SPL13), so it never becomes a catch-all.

## 2. What moved

| From | To | Change |
|---|---|---|
| `read_owned_file`, `read_owned_file_with_capacity`, `check_parent_dir`, `write_atomic`, `try_lock_file`, `StoreLock`, `FileStamp` of `crates/remote/src/credentials.rs` | `crates/companion-state/src/state_file.rs` (private module, items re-exported at the crate root) | `pub(crate)` → `pub`; the error type in their signatures is `StateFileError` (the three I/O variants they ever produced); `write_atomic` takes `&R` with `R: Deref` to a fill closure instead of `&RandomSource`, and calls `(**random)(…)`; `# Errors` doc sections added for the public lint; bodies, flags, modes, bounds and the temp-file name unchanged |
| `pub type UnixClock` of `crates/remote/src/server.rs` | `crates/companion-state/src/lib.rs` | verbatim, doc line kept |
| `pub type BoxFuture` of `crates/remote/src/journal.rs` | `crates/companion-state/src/lib.rs` | verbatim, doc line kept |

What stays in `soos-remote`:

- `StoreError`, whole: nine variants, same messages. `impl From<StateFileError> for StoreError` maps `Io`, `Insecure`
  and `TooLarge` onto themselves, so `CredentialStore::load`, `try_lock`, `update_locked` and `update` return exactly
  the errors they returned before (`load` converts with `err.into()`, `try_lock` with `map_err(StoreError::from)`, the
  rest through `?`).
- `STORE_LOCK_RETRY_MS` and every store bound (they belong to the stores, not to the primitives), the passkey store
  itself, and `RandomSource` (in `soos-web-crypto`).
- The former public paths, by re-export: `soos_remote::credentials::{FileStamp, StoreLock}`,
  `soos_remote::server::UnixClock`, `soos_remote::journal::BoxFuture`.

Caller changes (imports and error conversion only):

| Module | Change |
|---|---|
| `alerts.rs`, `sessions_revoke.rs`, `passkey_watch.rs` | import the primitives from `soos_companion_state` |
| `enroll.rs` | imports from `soos_companion_state`; `read_code_file` matches `StateFileError::{Insecure, TooLarge}` (the former `StoreError::Malformed` arm could not be produced by a read); same `EnrollError` for every input |
| `offline.rs`, `push.rs` | import from `soos_companion_state`; `from_store_error` takes `impl Into<StoreError>` and matches `err.into()`, so the `NetworkStoreError`/`PushStoreError` mapping is unchanged |
| `journal.rs` | drops the now unused `Future` and `Pin` imports |

`crates/remote/Cargo.toml` gains `soos-companion-state`; it loses nothing (`nix` and `thiserror` are still used by the
companion). The new crate depends on `nix` and `thiserror` only, both from the workspace; no feature, no
dev-dependency, no soos crate. `Cargo.lock` gains the package entry only.

## 3. Invariants

- `REMOTE_FAMILY_SRC_DIRS` gains `crates/companion-state/src`, so every family scan reads the moved code; the SPL4
  fixture plants a pattern in `crates/companion-state/src/planted.rs` and expects it caught.
- SPL1–SPL3 cover the new crate through the `EXTRACTED` table (registration, `soos_deps: &[]`, adapter ban);
  `REMOTE_SOOS_DEPS` gains `soos-companion-state`.
- SPL13, new: `test_spl13_companion_state_api_is_closed` collects every `pub` name of the crate's sources (items,
  re-exports, fields, methods; restricted visibilities excluded) and requires exactly the ten allow-listed names, all
  reachable from the crate root, no `pub mod`, no glob re-export; `[dependencies]` exactly `nix` and `thiserror`, no
  features or other tables; no `tracing`, `tokio`, `zbus`, `soos_remote`, `soos_web_crypto`, `std::process` or
  `create_dir` in the crate; no member of the remote family defines a moved item again; the three re-exports and the
  three mapping arms are present; and no manifest other than `crates/remote/Cargo.toml` depends on the crate.
  `test_spl13_public_names_parser` pins the name collector itself.
- Planned Contract Migrations (spec rule 6), same property on the new owner, nothing removed or relaxed: RBS-S6 (the
  remote `[dependencies]` key set gains `soos-companion-state`), RMC-S4 (allowed soos dependency of `crates/remote`;
  `crates/companion-state/Cargo.toml` held to the same forbidden list as the other extracted crates).
- `test_business_crates_forbid_unsafe_code` lists `companion-state` (26 → 27 crates).

## 4. Tests (SPL6)

No test file moves or changes. The primitives were `pub(crate)`, so every test reaches them through a store of
`soos-remote` (`credentials_tests`, `push_tests`, `offline_tests`, `enroll_tests`, `passkey_watch_tests`,
`alerts_tests` and the server suites), and those stay in `crates/remote/tests/it/`.

| Package | Before | After |
|---|---:|---:|
| `soos-remote` (`cargo test -p soos-remote --all-features`, all targets) | 748 | 748 |
| `soos-companion-state` | — | 0 (its contract is SPL13) |

The SPL13 checks fail on `origin/main` (the crate does not exist) and pass on this branch, as do SPL1–SPL4 with the
new `EXTRACTED` entry.

## 5. Build timings (SPL10, secondary data point)

Measured on the shared agent box, dev profile, the shared target directory already holding every dependency:
`cargo test --no-run -p soos-companion-state` builds the crate (about 270 lines of `src/`, `nix` and `thiserror` only)
in 0.8 s after touching its sources (its dependencies already built), without Tokio, `zbus` or any cryptography. The crate removes almost nothing from the `soos-remote`
unit (about 200 lines); its gain is that PR 9 can move `journal.rs` and `alerts.rs` out. The owner-laptop figures of
spec rule 9 are still to be recorded, as for PRs 1–7.

## 6. TDD

1. Architect: spec section 4 row 8 and SPL13; this PR decides the open points (ADR items 2–4): `FileStamp` joins the
   allow-list, `StoreError` stays whole with a variant-for-variant `From`, and `write_atomic` takes a `Deref` closure
   so the crate needs no `soos-web-crypto` edge.
2. Tester: SPL13 and the SPL1–SPL4 table rows, plus the RBS-S6 and RMC-S4 migrations; red on `origin/main`.
3. Auditor: no `unwrap`/`expect` added in production code; no logging; flags (`O_NOFOLLOW`, `O_NONBLOCK`,
   `O_CLOEXEC`, `O_DIRECTORY`), modes (`0600`, `0o077`, `0o022`), the `take(bound + 1)` read and the temp-file
   cleanup are byte-identical; the error mapping keeps every caller-visible variant and message; the closed API is
   pinned so the crate cannot grow into a catch-all.
4. Developer: the move, the re-exports and the two error conversions.

## 7. Commands

```sh
cargo fmt --all -- --check
cargo clippy --locked -p soos-companion-state -p soos-remote -p soos-invariants --all-targets --all-features -- -D warnings
cargo test --locked -p soos-remote -p soos-companion-state --all-features
cargo test --locked -p soos-invariants --all-features
```

The full workspace gate runs in CI.

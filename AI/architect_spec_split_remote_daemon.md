# Architect Spec — GitHub #671 (split part): Split Assessment and Plan for `soos-remote` and `soos-daemon`

- **Issue**: GitHub #671 "chore(architecture): crate-granularity rule for new features, and split assessment of
  remote and daemon" (P0). The rule part is merged (ADR 2026-12-02 "Fast Build and Test Loop and Crate
  Granularity", walkthrough 275, `AGENTS.md` "Crate Granularity"). This spec is the remaining part: the
  assessment and the plan, one ADR per split.
- **Branch**: `chore/split-remote-daemon` (first written at `origin/main` `0e0c2c6`, rebased on `42cb8d8`). This PR
  delivers the spec and the rule only: this spec, two ADR entries in `AI/DECISIONS.md`, the amended
  crate-granularity rule (owner answer Q1) in `AGENTS.md` and the architect checklist, matrix rows SPL1–SPL19 in
  `AI/VERIFICATION_MATRIX.md` (SPL18 and SPL19 verified, the rest pending their PR), the invariant module
  `tests/invariants/src/crate_split_contract.rs` and walkthrough 328. No production code, manifest or file move: the
  split itself is the follow-up PRs of section 6, and GitHub #671 stays open until they land.
- **ADRs**: "[2026-12-10] Split of `soos-remote` Into Domain Crates" and "[2026-12-10] Split of `soos-daemon`:
  Admission Crate and Test-Binary Consolidation", both **Accepted** (owner decision of 2026-12-10, every
  recommended answer of section 8).
- **Delivery**: ten follow-up PRs (section 6), each independently mergeable, each with its own branch, walkthrough
  and `cargo build --timings` evidence.

## 1. Scope and non-goals

In scope: measured baseline, module-level analysis of `crates/remote` and `crates/daemon`, the proposed crates,
their one-way dependency graph, the PR sequence with acceptance criteria, the mechanical rules every extraction PR
follows, the invariant and documentation migrations each one needs, risks, and the owner's decisions (section 8).

Not in scope: `gui` and `admin-cli` (assessed after these two, per `AGENTS.md`); the release profile and developer
accelerators (GitHub #669, branch `chore/build-perf`); any behaviour change. Every follow-up PR is a pure move: no
runtime behaviour, wire format, config key, unit file, binary name, installed path, log line or error message
changes. The binaries stay `soos-remote` and `soos-daemon`, built from `crates/remote` and `crates/daemon`.

Security invariants touched: none at runtime. The binding ones for the follow-up PRs are the static contracts that
scan or pin these two crates (section 5): they must keep asserting the same property after a move, never less
(Zero Test Weakening).

## 2. Baseline (measured at `0e0c2c6`, `wc -l` of `*.rs`, comments and blank lines included)

| Crate | `src/` | `tests/` | Total | Integration test binaries | Unit tests in `src/` |
|---|---:|---:|---:|---:|---|
| `crates/remote` | 23,220 | 46,431 | 69,651 | 60 (plus `tests/common/` helpers, 8 files) | none |
| `crates/daemon` | 15,887 | 37,701 | 53,588 | 119 (plus `tests/common/mod.rs`) | one module (`peer_origin.rs`) |

`AGENTS.md` quoted ~64,000 and ~47,000 lines. Re-measured at `42cb8d8` when this PR was rebased (`src/` / `tests/` /
total): `remote` 25,129 / 51,972 / 77,101, `daemon` 16,055 / 37,988 / 54,043 (71 and 121 test files). This PR writes
the current figures into `AGENTS.md` together with the amended rule, and every split PR refreshes them (owner
answer Q6).

Three facts drive the plan:

- **F1. Both crates are test-heavy.** Tests are 67 % of `remote` and 70 % of `daemon`. The daemon's `src/` (15.9k)
  is already below the 20,000-line threshold; only its tests put it above.
- **F2. Every file in `tests/` is its own crate and its own link.** 179 integration test binaries (192 at `42cb8d8`) are compiled and
  linked by `cargo test -p soos-remote -p soos-daemon`. Every daemon test binary links the daemon library and through
  it `soos-inference-ort`/`ort` (ONNX Runtime), `soos-vision`, `soos-camera-v4l`, both stores and `zbus`; every
  remote test binary links `tokio`, `zbus` and the RustCrypto stack. For the test loop this is the largest single
  cost in these two crates, larger than anything a source split removes.
- **F3. The release build is dominated by its final link-time optimisation step.** `main`'s `[profile.release]` is
  `lto = true`, `codegen-units = 1` (fat LTO) at `42cb8d8`; GitHub #669 (branch `chore/build-perf`, unmerged) moves
  it to thin LTO. Either way a crate split shortens dev, check and test builds and the incremental rebuild of the
  hot crate, and barely changes a release build.

## 3. Analysis

### 3.1 `crates/remote` (package `soos-remote`, lib `soos_remote` + bin)

Production modules (lines), internal edges (`use crate::…`, production code), and heavy dependencies:

| Module | Lines | Depends on (crate modules) | Heavy deps | Layer |
|---|---:|---|---|---|
| `webauthn` | 662 | — (constants only) | `p256`, `ciborium`, `sha2`, `subtle`, `base64ct`, `serde_json` | pure logic |
| `webpush` | 441 | `auth::RandomSource` | `p256`, `aes-gcm`, `hmac`, `soos-push-protocol` | pure logic |
| `http` | 707 | — (constants only) | `httparse`, tokio I/O | protocol adapter, no app state |
| `camera_jpeg` | 388 | `config::CameraWidth` | `jpeg-encoder`, `soos-protocol` | pure logic |
| `battery` | 672 | — (constants only) | tokio, `nix` | sysfs reader, no app state |
| `journal` | 1,100 | — | tokio **`process`**, `nix` | parser + `journalctl` child adapter |
| `alerts` | 1,495 | `auth`, `credentials`, `journal`, `server::UnixClock` | tokio, `nix` | aggregation + state file |
| `offline` | 1,114 | `audit`, `auth`, `credentials`, `journal`, `logind`, `server` | tokio, **`zbus`** | NetworkManager poller + ledger |
| `push` | 2,507 | `alerts`, `audit`, `auth`, `config`, `credentials`, `journal`, `offline`, `server`, `webpush` | tokio | delivery scheduler |
| `credentials` | 738 | `auth`, `passkey_watch`, `webauthn` | `p256`, `nix` | passkey store + owner-checked file primitives |
| `auth`, `challenge`, `websession`, `enroll`, `passkey_watch`, `identity`, `audit` | 3,128 | mutually entangled (see below) | tokio time, `getrandom` (only in `auth::system_random`) | auth core |
| `camera`, `camera_ipc`, `camera_slot` | 1,432 | `auth`, `audit`, `config`, `http`, `identity`, `camera_jpeg` | tokio, `soos-protocol` | camera adapter |
| `logind`, `session`, `status` | 588 | each other | **`zbus`** | D-Bus adapter |
| `config` | 1,329 | `identity`, `journal`, `webauthn` | `toml` | config |
| `server` (+ `server/ring_handlers`) | 4,029 | 26 modules | tokio, `soos-ring` | the server core |
| `routes`, `assets`, `socket`, `ring`, `lost_mode`, `process_guard`, `logging`, `main`, `lib` | 2,880 | — | `include_bytes!` of `assets/` | wiring, constants |

Findings:

- **R-A. Cycles at module level** (legal inside one crate, blocking across crates): `server` ↔ `alerts`/`offline`/`push`
  (only through the `server::UnixClock` alias `Arc<dyn Fn() -> u64 + Send + Sync>`), `auth` ↔ `credentials` ↔
  `passkey_watch`, `config` ↔ `identity`. Two seams carry most cross-module coupling: the CSPRNG seam
  (`auth::{RandomSource, RandomError, system_random}`, used by 10 modules) and the owner-checked state-file
  primitives (`credentials::{write_atomic, read_owned_file, check_parent_dir, try_lock_file}`, `pub(crate)`, used by
  `alerts`, `offline`, `push`, `enroll`, `passkey_watch`).
- **R-B. Clean leaves**: `webauthn`, `webpush` (once the CSPRNG seam moves with it), `http`, `camera_jpeg` (once
  `CameraWidth` moves with it), `battery`. Together 2,870 lines of `src/` and 4,333 lines of tests that import nothing
  else of the crate. These are wave A.
- **R-C. Dependencies that can leave `crates/remote` entirely**: `ciborium` (webauthn), `hmac` and `aes-gcm` (webpush),
  `getrandom` (the CSPRNG seam), `jpeg-encoder` (camera_jpeg), `httparse` (http). `p256`, `sha2`, `subtle`,
  `base64ct`, `zbus`, tokio and `nix` stay (still used by `credentials`, `auth`, `logind`, the server).
- **R-D. The server core is one unit.** `server.rs` (3,572 lines) and its integration suites (`server_tests`,
  `push_server_tests`, `alerts_server_tests`, `auth_server_tests`, `camera_server_tests`, `ring_server_tests`,
  `battery_server_tests`, `offline_server_tests`, `passkey_visibility_server_tests`, `lost_mode_server_tests`;
  about 17,300 lines with `tests/common/harness.rs`) drive the whole service through that harness. No extraction makes `crates/remote` drop below 20,000 lines **tests included**; after
  waves A and B it holds about 17,600 lines of `src/` and about 39,000 of tests. Owner answer Q1: the threshold
  counts `src/` only, which these extractions reach.
- **R-E. No other crate depends on `soos-remote`** (RMC-S4 forbids it). Its public API is consumed only by its own
  integration tests (`soos_remote::config` 82 references, `auth` 19, `routes` 16, `http` 15, …, and about 20 crate-root
  constants such as `soos_remote::MAX_AUTH_BODY_BYTES`).
- **R-F. `lib.rs` is the single source of every crate constant** (architect spec of #339 §3); `Docs/REMOTE_COMPANION.md`
  and `scripts/setup.sh` cite `crates/remote/src/lib.rs` by path, and 13 invariant modules read it textually.
- **R-G. Assets** (`crates/remote/assets/`, 12 files, `include_bytes!` in `assets.rs`) stay in `crates/remote`; the
  browser workflow (`.github/workflows/browser.yml`), `scripts/remote_browser_tests.sh`,
  `scripts/capture_readme_web.sh` and `tests/browser/fixtures.mjs` point at that directory.

### 3.2 `crates/daemon` (package `soos-daemon`, lib `soos_daemon` + bin)

| Group | Modules (lines) | Heavy deps | Layer |
|---|---|---|---|
| Admission | `session_policy` 806, `session` 182, `peer_origin` 503, `subordinate_ids` 279, `limits` 594, `event_gate` 194, `preview_peer` 119, `log_throttle` 91 (= 2,768) and the `PeerCredentials` struct of `peercred` | `soos-policy`, `soos-protocol`, `libc`; **no tokio** | pure logic + `/proc` and `/etc/sub[ug]id` readers |
| Presence state | `presence/{period 196, tracker 204, display 147, switch 61, config 77, account 921, mod 239}`, `lost_mode` 227 (= 2,072) | `nix`, `libc` | pure logic + file readers; coupled to `DaemonError` |
| Presence adapters | `presence/logind` 516 (`zbus`), `presence/worker` 1,136 | tokio, `zbus`, pipeline | adapter |
| Auth path | `dispatcher` 2,453, `pipeline` 861, `consensus` 428, `inference` 484, `lock_state` 287, `preview` 149, `preview_image` 425, `backoff_store` 379, `account_binding` 150, `camera_trust` 261 | `ort` via `soos-inference-ort`/`soos-vision`, `soos-camera-v4l`, both stores | core |
| Runtime | `config` 1,251, `error` 85, `socket` 440, `shutdown` 539, `sd_notify` 144, `health` 122, `logging` 83, `check_config` 131, `peercred` 63, `mlock` 199, `main` 409, `lib` 52 | tokio, `nix`, `libc` | adapter |

Findings:

- **D-A. `DaemonError` is the coupling hub.** It wraps the error types of `soos-camera-v4l`, `soos-inference-ort`,
  `soos-vision` and both stores, and `limits`, `lost_mode`, `presence/config`, `presence/account` and `peercred`
  return it. A pure crate cannot return it without depending on the whole stack.
- **D-B. Admission is clean.** The admission group imports only `peercred::PeerCredentials` (a three-field struct)
  and `crate::error::DaemonError::Config` (from `PeerLimitsConfig::validate`, never matched directly by a test:
  tests reach it through `DaemonConfig`). It never touches tokio, ort, the camera or the stores.
- **D-C. Presence state is coupled to `DaemonError` through tests.** `presence_account_tests.rs` (1,524 lines) and 13
  other presence suites name `DaemonError` (clocks typed `fn() -> Result<u64, DaemonError>`, matches on its variants); moving
  `presence/account` out changes those signatures, which is a test change (approved, owner answer Q4).
- **D-D. Almost every daemon test goes through the full stack.** At least 86 of 119 test files import `config`,
  `dispatcher`, `pipeline` or `health`. Extraction moves at most 700 lines of daemon tests (admission) or about
  3,800 (presence, PR 10). The test-binary count (F2) is the daemon's real lever.
- **D-E. No other crate depends on `soos-daemon`** (doc comments in `admin-cli`, `pam`, `protocol` and
  `inference-ort` name `soos_daemon::…` items by path; they are text, not edges).
- **D-F. Unsafe policy** (GitHub #647/#723): `lib.rs` has `#![deny(unsafe_code)]` with the single `#[allow]` on
  `mod mlock`; `main.rs` forbids it; `daemon_unsafe_contract` (DUS1–DUS3) scans `crates/daemon/src`. `mlock` stays in
  the daemon. Every extracted crate is a business crate with `#![forbid(unsafe_code)]`.
- **D-G. Features.** `soos-daemon` forwards `download-binaries` and `system-onnxruntime` to `soos-inference-ort` and
  `soos-vision`. No proposed daemon crate depends on either, so no feature forwarding is added.

### 3.3 Static contracts that pin paths of these crates

58 invariant modules name a path under `crates/remote` or `crates/daemon`. Three kinds are affected by moves:

1. **Directory scans** that would silently stop covering moved code: `rust_files("crates/remote/src")` in
   `remote_alerts_contract`, `remote_battery_contract` (2), `remote_companion_contract`, `remote_camera_contract` (3),
   `remote_cross_browser_contract`, `remote_offline_contract`, `remote_passkey_contract`; `crates/daemon/src` in
   `daemon_unsafe_contract`, `presence_unlock_contract` (8), `presence_defaults_contract`,
   `install_gdm_followups_contract`, `embedding_model_docs_contract`, `vision_threshold_contract`.
2. **File reads** of a moved file (examples): `webauthn.rs` (`android_native_contract`, `remote_passkey_contract`),
   `webpush.rs` (`remote_push_contract`), `http.rs` (six modules, including the CSP pin of `remote_android_contract`),
   `camera_jpeg.rs` (`remote_camera_contract`), `battery.rs` (`android_native_contract`, `remote_battery_contract`),
   `journal.rs`/`alerts.rs` (`remote_alerts_contract`, `remote_journal_alerts_contract`), `lib.rs` constants (13
   modules), `session_policy.rs`, `limits.rs`, `preview_peer.rs` (`remote_security_hardening_contract`,
   `remote_camera_contract`).
3. **Manifest pins** of `crates/remote/Cargo.toml`: RBS-S6 (`test_rbs_s6_no_new_dependency`, the exact
   `[dependencies]` key set), RMC-S4 (no manifest but `crates/remote` contains the text `soos-remote`; the only soos
   dependencies allowed are `soos-protocol`, `soos-push-protocol`, `soos-ring`), the passkey dependency list
   (`p256`, `sha2`, `ciborium`, `getrandom`, `base64ct`, `subtle` required in `crates/remote`), the Web Push list
   (`soos-push-protocol`, `hmac`, `aes-gcm` required in `crates/remote`), LC-2 (`jpeg-encoder = { workspace = true }`
   exactly in `crates/remote`), RMC-S27 (tokio `process` only in `crates/remote`), PAU17 (`zbus` only in the daemon,
   remote and GUI manifests), RNG-S7 (`soos-ring` only in remote and ring).
4. **Generic contracts**: `test_business_crates_forbid_unsafe_code` (list of 17),
   `test_workspace_maps_list_every_member_and_real_tests_dirs` (trees of `AGENTS.md` and `AI/ARCHITECTURE.md`),
   `licence_contract` (every member), `matrix_citations` (131 rows cite `soos-remote::…`, 69 cite `soos-daemon::…`;
   a citation's package qualifier selects the crate directory, so a moved test file invalidates its rows), the
   `deny.toml` skip-reason contracts (reasons name direct dependents).

Non-Rust references: `scripts/install_remote.sh` and the Docker/physical scripts build by package name (unchanged);
`tests/docker/system_onnxruntime_test.sh` runs `-p soos-daemon --test pad_nonface_pipeline_real_model_tests --test
system_onnxruntime_startup_tests` and `Docs/DEVELOPMENT_WORKFLOW.md` names `--test pcx_wire_routing_tests` (named
test targets, relevant to test consolidation); `nix/package.nix` copies `../crates` whole (no change); prose paths
in `Docs/` (`REMOTE_COMPANION.md`, `DAEMON.md`, `IPC_PROTOCOL.md`, `NIXOS.md`, `MEMORY_PROTECTION_AND_SWAP.md`, …)
and comments in `scripts/setup.sh` and `nix/module.nix`.

## 4. Proposed crates

Naming: no new package name contains the text `soos-remote` (RMC-S4 and the push-sender contract refuse that text in
any other manifest) or `soos-daemon`; names say the domain, not the parent.

| PR | Crate (dir, package) | Content (moved verbatim) | Direct deps | Size (src / tests) | Leaves the parent |
|---|---|---|---|---|---|
| 1 | `crates/web-crypto`, `soos-web-crypto` | `webauthn.rs`, `webpush.rs`, the CSPRNG seam (`RandomSource`, `RandomError`, `system_random`) and their 14 constants | `p256`, `sha2`, `ciborium`, `base64ct`, `subtle`, `hmac`, `aes-gcm`, `getrandom`, `zeroize`, `serde`, `serde_json`, `thiserror`, `soos-push-protocol` | ~1,170 / ~1,690 | `ciborium`, `hmac`, `aes-gcm`, `getrandom` |
| 2 | `crates/preview-jpeg`, `soos-preview-jpeg` | `camera_jpeg.rs`, `config::CameraWidth`, 6 camera constants | `soos-protocol`, `jpeg-encoder`, `zeroize`, `thiserror` | ~450 / ~630 | `jpeg-encoder` |
| 3 | `crates/companion-http`, `soos-companion-http` | `http.rs` and its 10 constants (head/body bounds, write deadline, camera stream boundary) | tokio (`io-util`, `time`), `httparse`, `zeroize`, `thiserror` | ~750 / ~950 | `httparse` |
| 4 | `crates/power-supply`, `soos-power-supply` | `battery.rs` and its 8 constants | tokio (`time`, `rt`), `nix`, `serde`, `tracing`, `thiserror` | ~700 / ~1,070 | — |
| 5 | `crates/admission`, `soos-admission` | daemon admission group (2,768 lines) + `PeerCredentials` + `DEFAULT_PROC_ROOT`; own `AdmissionConfigError` mapped by `From` to `DaemonError::Config` with the same message | `soos-policy`, `soos-protocol`, `libc`, `tracing`, `thiserror` | ~2,800 / ~700 | — (no tokio in it) |
| 8 | `crates/companion-state`, `soos-companion-state` (Q3 accepted) | owner-checked state-file primitives of `credentials.rs` (`read_owned_file*`, `check_parent_dir`, `write_atomic`, `try_lock_file`, `StoreLock`, the I/O part of `StoreError`), the `UnixClock` and `BoxFuture` aliases | `nix`, `thiserror` | ~450 / tests stay | — |
| 9 | `crates/password-alerts`, `soos-password-alerts` | `journal.rs` parser and follower trait (the `journalctl` child adapter stays in `soos-remote`: RMC-S27), `alerts.rs` | tokio (no `process`), `nix`, `serde_json`, `soos-companion-state`, `soos-web-crypto` (CSPRNG seam only) | ~2,300 / ~3,650 | — |
| 10 | `crates/presence-core`, `soos-presence-core` (Q4 accepted) | `presence/{period, tracker, display, switch, config, account}`, the presence constants of `presence/mod.rs`, `lost_mode`, the session id and state types of `presence/logind` and `worker::SkipReason` | `soos-admission` (session records), `nix`, `libc`, `tracing`, `thiserror` | ~2,100 / ~3,800 | — |

What stays: in `soos-remote`, the server core, routes, auth/challenge/websession/enroll/passkey store, identity,
config, camera adapter and slot, logind/session/status (all `zbus` code), offline, push, ring glue, lost mode,
assets and `main`; in `soos-daemon`, the auth path, presence logind adapter and worker, runtime, `mlock`, `error`.

Dependency graph after all ten PRs (arrows point to dependencies; no cycle, no crate depends on a binary crate):

```
soos-remote ──> soos-web-crypto ──> soos-push-protocol
     │  ├────> soos-preview-jpeg ──> soos-protocol
     │  ├────> soos-companion-http
     │  ├────> soos-power-supply
     │  ├────> soos-password-alerts ──> soos-companion-state
     │  │                         └──> soos-web-crypto
     │  └────> soos-companion-state, soos-protocol, soos-push-protocol, soos-ring (unchanged)
soos-daemon ──> soos-presence-core ──> soos-admission ──> soos-policy, soos-protocol
     └────────> soos-admission, and every existing dependency (unchanged)
```

Every new crate: no tokio `process`, no `zbus`, no `ort`/`soos-inference-ort`/`soos-vision`/`soos-camera-v4l`, no
egui, no `soos-ring`. Only `soos-companion-http`, `soos-power-supply` and `soos-password-alerts` use tokio, and only
for I/O traits and timers (`tokio::time::Instant` keeps paused-time tests valid). `soos-companion-state` is not a
"util" crate: its public API is a closed allow-list pinned by SPL13 and its domain is "files of the companion owned
by the user, written atomically under a lock".

Test-binary consolidation (PR 6 daemon, PR 7 remote): every integration test file becomes a module of one test
target per crate (`tests/it/main.rs` with `mod <old_file_stem>;`, the file keeping its stem so `matrix_citations`
qualifiers still resolve). Separate binaries are kept, by an explicit allow-list, for suites that change
process-global state (daemon: `core_dump_protection_tests`, `swap_protection_tests`, `status_memory_locked_tests`,
`hardening_tests`, `presence_account_tests`; remote: `process_guard_tests`, `log_filter_tests`,
`ring_server_tests`) and for targets named by scripts or docs (`pad_nonface_pipeline_real_model_tests`,
`system_onnxruntime_startup_tests`, `pcx_wire_routing_tests`). Expected count: 119 → about 9 (daemon), 60 → about 4
(remote).

## 5. Rules for every extraction PR

1. **Move, do not rewrite.** `git diff -M` shows each moved file as a rename with at most these changes: `crate::`
   paths, `pub(crate)` raised to `pub` where the parent now crosses a crate boundary, the crate-level doc comment,
   and the moved constants. No logic, bound, message, log line or `#[must_use]`/`#[non_exhaustive]` change.
2. **Facade re-exports.** `soos_remote` (resp. `soos_daemon`) keeps every moved public path working:
   `pub use soos_web_crypto::webauthn;` (module), `pub use soos_web_crypto::{MAX_SIGNATURE_BYTES, …};` (crate-root
   constants), `pub use soos_web_crypto::{RandomError, RandomSource, system_random};` inside `auth`. Tests that stay
   in the parent compile unchanged.
3. **Constants.** Each moved constant is defined once, in the new crate's `lib.rs`; the parent only re-exports it.
   Every invariant that reads its value textually reads the new file (path migration only).
4. **Tests that move.** A test file whose imports are all inside the new crate moves to `crates/<new>/tests/` with
   its function bodies byte-identical; only `use soos_remote::…` / `use soos_daemon::…` lines change. The test count
   of each moved file (from `cargo test -- --list`) is equal before and after and recorded in the walkthrough. Shared
   helpers of `tests/common/` used by both sides follow Q5.
5. **Directory scans cover the family.** `tests/invariants` gains one helper per family (`remote_family_rust_files()`,
   `daemon_family_rust_files()`) returning the files of the parent's `src/` and of every crate extracted from it; every
   scan listed in 3.3 item 1 uses it. A fixture test proves that a forbidden pattern planted in an extracted crate is
   caught (SPL4).
6. **Planned Contract Migrations** (no assertion removed or relaxed; the same property is asserted on the new owner,
   and the old owner is asserted not to regain the dependency): RBS-S6 key set (remove the departing keys, add the
   new soos crate key); RMC-S4 allowed soos dependencies of `crates/remote` (add the new crates, and assert that the
   new crates never depend on `soos-daemon`, `soos-pam`, `soos-camera-v4l`, `soos-inference-ort`, `soos-vision`, the
   stores, `soos-policy`, `ort`, `v4l`, `pam-bindings`); the passkey dependency list (moves to
   `crates/web-crypto` for `ciborium`, `getrandom`; stays on `crates/remote` for `p256`, `sha2`, `base64ct`,
   `subtle`, and is asserted on both where both use them); the Web Push list (`hmac`, `aes-gcm` move to
   `crates/web-crypto`, `soos-push-protocol` on both); LC-2 (`jpeg-encoder = { workspace = true }` exactly in
   `crates/preview-jpeg`, absent from every other manifest, the workspace pin `=0.7.1` without `simd` and the
   crate-scoped `IJG` exception unchanged); the "`getrandom::fill` is the only random source" scan follows the seam.
   Each migration is listed in the PR's tester contract and its ADR item before the tester touches the file.
7. **Registration.** `[workspace] members`, `[workspace.dependencies]` (`soos-<name> = { path = …, version =
   "0.1.0" }`), the manifest workspace keys and `[lints] workspace = true`, `#![forbid(unsafe_code)]` plus the entry in
   `test_business_crates_forbid_unsafe_code`, the trees of `AGENTS.md` and `AI/ARCHITECTURE.md` (and the
   forbid-unsafe list in `AI/ARCHITECTURE.md` §unsafe), `Docs/<NAME>_CRATE.md`, the source-of-truth lines of
   `Docs/REMOTE_COMPANION.md` or `Docs/DAEMON.md`, `project-facts.md` crate map, `deny.toml` skip reasons whose direct
   dependent changed.
8. **Matrix.** Rows citing a moved test (`soos-remote::webauthn_tests::…`) or a moved path are re-pointed in the same
   PR (`matrix_citations` must stay green); history goes in an italic annotation, the criterion text is unchanged.
9. **Evidence.** The PR description and walkthrough give, on the owner's laptop (16 threads), for the dev profile:
   `cargo build --timings --locked --workspace --all-targets` critical path and `soos-remote`/`soos-daemon` unit
   times before and after; `cargo test --no-run --locked -p <parent>` wall time; the rebuild time after touching one
   line of `server.rs` (resp. `dispatcher.rs`); plus the per-crate loop time `cargo test --locked -p <new>`. Measured
   on the 2-core agent box only as a secondary data point.
10. **One heavy build at a time**, per `AGENTS.md`; the full gate once before the commit.

## 6. PR sequence

Pure-logic crates first; each PR is mergeable alone and leaves `main` green.

| # | Branch | Change | Depends on | Expected gain (estimate, to be measured) |
|---|---|---|---|---|
| 0 | `chore/split-remote-daemon` | this spec, two Accepted ADRs, the amended rule, SPL1–SPL19 | — | none (docs and rule) |
| 1 | `chore/extract-web-crypto` | `soos-web-crypto` | 0 | ~5 % of `soos-remote` lib source leaves the hot unit with the most generic-heavy code (p256/aes-gcm monomorphizations); 3 test binaries leave `soos-remote`; `cargo test -p soos-web-crypto` builds without tokio or zbus |
| 2 | `chore/extract-preview-jpeg` | `soos-preview-jpeg` | 0 | small; JPEG tests run without tokio |
| 3 | `chore/extract-companion-http` | `soos-companion-http` | 0 | ~3 % of `soos-remote` source; HTTP framing tests isolated |
| 4 | `chore/extract-power-supply` | `soos-power-supply` | 0 | ~3 %; battery tests isolated |
| 5 | `chore/extract-admission` | `soos-admission` | 0 | ~17 % of `soos-daemon` lib source; admission tests build without `ort` |
| 6 | `chore/daemon-test-binaries` | daemon test consolidation | 5 (so moved tests are not consolidated twice) | largest daemon gain: ~110 fewer links against `ort`/`zbus`/both stores |
| 7 | `chore/remote-test-binaries` | remote test consolidation | 1–4 | largest remote gain: ~50 fewer links |
| 8 | `chore/extract-companion-state` | `soos-companion-state` (Q3) | 1 | enabler for 9; none alone |
| 9 | `chore/extract-password-alerts` | `soos-password-alerts` | 8 | ~11 % of `soos-remote` source; journal and alert tests isolated |
| 10 | `chore/extract-presence-core` | `soos-presence-core` (Q4) | 5, 6 | ~13 % of `soos-daemon` source; presence tests build without `ort` |

PRs 1–4 are independent of each other and can merge in any order (pick one at a time: one heavy build per machine).
After PR 9, `push.rs` (2,507) and `offline.rs` (1,114) are re-assessed in a new ADR; they depend on the server core
and on `zbus` and are not proposed now.
Done after PR 9: ADR 2026-12-12 "Extraction of `soos-push-core` From `soos-remote`" (spec
`AI/architect_spec_extract_push_core.md`, walkthrough 395) moves the Tokio-free part of `push.rs` and the notice
vocabulary of `offline.rs` to `soos-push-core`; the runtime, the dispatcher and the `zbus` poller stay.
Done after the push extraction, once `crates/remote/src` passed the threshold again (20,452 lines): ADR 2026-12-17
"Extraction of `soos-companion-credentials` From `soos-remote`" (spec `AI/architect_spec_extract_companion_credentials.md`,
walkthrough 430) moves `credentials.rs`, `passkey_watch.rs`, `enroll.rs` and `websession.rs` whole to
`soos-companion-credentials` (19,028 lines left).

Done when `crates/remote/src` had grown back to 19,320 lines (owner decision 2026-12-19: extract now): ADR 2026-12-19
"Extraction of `soos-companion-identity` From `soos-remote`" (spec `AI/architect_spec_extract_companion_identity.md`,
walkthrough 455) moves `identity.rs` and `challenge.rs` whole, with `TailscaleLogin` of `config.rs`, to
`soos-companion-identity` (18,431 lines left), and moves their two pure suites into its `tests/it`.

Next, under the owner decision of 2026-12-19 on LOC-S1: ADR 2026-12-19 "Pure Locate Types in `soos-locate-types` and
Extraction of `soos-companion-audit` From `soos-remote`" (spec `AI/architect_spec_extract_companion_audit.md`,
walkthrough 457) moves `LocateMode`, `LocateError` and `LocateOutcome` to the I/O-free `soos-locate-types` and
`audit.rs` whole to `soos-companion-audit` (17,415 lines left); `config.rs` stays (it reads the pinned Android release
fingerprint and about 30 crate constants, an owner decision).

Acceptance per PR (numbered; matrix rows in parentheses):

- **A1** The crate is registered completely (SPL1).
- **A2** Dependency edges are exactly those of the section 4 graph; no cycle; no forbidden dependency (SPL2, SPL3).
- **A3** Directory-scan invariants cover the family; the planted-pattern fixture fails as expected (SPL4).
- **A4** Moved code and moved tests follow rules 1 and 4; test counts equal (SPL5, SPL6).
- **A5** Constants single-sourced, parent re-exports, invariants read the new file (SPL7).
- **A6** Each Planned Contract Migration of rule 6 asserts the same property on the new owner (SPL8).
- **A7** Matrix citations re-pointed, `matrix_citations` green (SPL9).
- **A8** Timings before/after recorded (SPL10).
- **A9** Full gate green: `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets
  --all-features -- -D warnings`, `cargo test --locked --workspace --all-targets --all-features`, `cargo deny --locked
  check`, plus the CI PAM integration job and the `system-onnxruntime` job (feature forwarding unchanged).
- **A10** Crate-specific rows: SPL11 (PR 1), SPL12 (PR 2), SPL13 (PR 8), SPL14 (PR 3, 4, 9), SPL15 (PR 5),
  SPL16 (PR 6, 7), SPL17 (PR 10).

## 7. Risks

- **Feature unification.** `--all-features` workspace builds enable every feature of every member. A test-only
  feature on a new crate (Q5, e.g. `soft-authenticator`) must never appear in a `[dependencies]` table (SPL11
  pins it, like `soos-ring`'s `mock-audio`). Tokio features: the new crates ask only for what they use; workspace
  feature unification means `soos-remote` still compiles tokio with its union, which is unchanged.
- **Silent loss of invariant coverage** when a scanned directory loses files: rule 5 and SPL4.
- **Test moves read as test edits.** Rule 4 limits them to `use` lines and file location; the walkthrough lists every
  moved file with its test count; the candid review checks `git diff -M`.
- **Process-global state** in consolidated test binaries (environment, `mlockall`, `RLIMIT_CORE`, signal handlers):
  the allow-list of section 4; any suite found flaky after consolidation returns to its own binary rather than being
  changed.
- **Named test targets** in scripts, CI and docs (section 3.3): kept as separate binaries or updated in the same PR.
- **Matrix churn**: about 60 rows re-pointed over PRs 1–5 and 9–10; each PR re-points only its own.
- **Docs drift**: prose paths to moved files in `Docs/` (`REMOTE_COMPANION.md`, `DAEMON.md`, `IPC_PROTOCOL.md`,
  `POLICY_CRATE.md`, `MEMORY_PROTECTION_AND_SWAP.md`, `NIXOS.md`) and comments in `scripts/setup.sh`; a `grep -rn`
  of the old path is part of each PR's checklist.
- **`pub(crate)` widening** (state-file primitives, PR 8) makes internal helpers public API of a new crate; the
  closed allow-list of SPL13 bounds it.
- **Small crates cost too.** Each crate adds a metadata step and a link of its own test binary; crates under ~400
  lines of source are not proposed alone (`camera_jpeg` is the smallest, justified by the `jpeg-encoder` licence
  exception moving with it).
- **The release build barely changes** (F3); the gain is in dev/test builds and incremental rebuilds. The ADRs say so.
- **Branch `chore/build-perf` (#669) is unmerged** and touches `Cargo.toml` profiles and `AGENTS.md` (including the
  line-count sentence of "Crate Granularity" that this PR rewrites); whichever merges second resolves that one
  paragraph, and the follow-up PRs rebase on it after it merges (no overlap with crate members expected). The ADRs
  word the release-build consequence so that it holds for fat and thin LTO alike.

## 8. Owner decisions (2026-12-10)

The owner accepted the recommended answer of every question on 2026-12-10. They are recorded in both ADRs.

- **Q1. Threshold measure.** The split rule counts the lines of `src/` only; integration-test volume is handled by
  test-binary consolidation (PRs 6–7) and test-name filters. This PR amends ADR 2026-12-02 item (3), `AGENTS.md`
  "Crate Granularity (MANDATORY)" and the architect checklist item 8 (SPL19). Under it, `soos-remote` (about 24,600
  lines of `src/`) is above the threshold and reaches it after waves A and B; `soos-daemon` (about 16,100) is below
  it and is split for the test loop and the `DaemonError` coupling.
- **Q2. Order.** Extraction first, in the order of section 6, so matrix paths of files that move are re-pointed
  once; test-binary consolidation follows (PR 6 after PR 5, PR 7 after PRs 1–4).
- **Q3. Companion state crate.** `soos-companion-state` is accepted, with its closed public-API allow-list (SPL13).
- **Q4. Presence core.** Approved: the presence test files that move (up to ten of the 14 that name `DaemonError`)
  migrate mechanically, clock seams typed `Result<u64, DaemonError>` become `Result<u64, PresenceError>` and
  `DaemonError` matches become `PresenceError` matches with the same variants and messages; no assertion is weakened.
  PR 10 lists each migrated file in its tester contract.
- **Q5. Shared test helpers.** `tests/common/passkey.rs` and `tests/common/battery.rs` are exposed by the new crate
  behind a test-only feature (`soos-web-crypto/soft-authenticator`, `soos-power-supply/fake-sysfs`) enabled only in
  `[dev-dependencies]` tables, as `soos-ring/mock-audio` already is: one copy (SPL11 pins the feature placement).
- **Q6. Line counts in `AGENTS.md`.** Updated. Because Q1 rewrites the rule sentence that carries them, this PR
  writes the figures measured at `42cb8d8` (`src/` and total); every split PR refreshes them.
- **Q7. Names.** Confirmed: `soos-web-crypto`, `soos-preview-jpeg`, `soos-companion-http`, `soos-power-supply`,
  `soos-admission`, `soos-companion-state`, `soos-password-alerts`, `soos-presence-core` (none contains
  `soos-remote` or `soos-daemon`).

## 9. Matrix rows

Component `crate-split` (GitHub #671), rows SPL1–SPL19. SPL18 (owner decisions recorded) and SPL19 (amended rule)
are verified by this PR; SPL1–SPL17 stay `⬜ Pending` until their PR lands. Proposed evidence
module: `tests/invariants/src/crate_split_contract.rs` (one theme module, run with a test-name filter while
iterating). See `AI/VERIFICATION_MATRIX.md`.

## 10. Out of scope

`gui` (~14,800 lines of `src/`, ~28,200 total) and `admin-cli` (~10,100, ~20,900): assessed after these two. Splitting `push.rs` and `offline.rs`: re-assessed
after PR 9. Any change to the release profile (#669), to `pam_soos.so`, to IPC, to unit files or to installed paths.

# Architect Spec — Security Review Batch 1 (GitHub #478): Passkey Changes and Remote Sessions Visible to the Owner

- **Date**: 2026-11-20
- **Issue**: GitHub #478 (remediation batch 1 of the 2026-11-10 security review, tracking #477); no `AI/BACKLOG.md` id
- **Branch**: `fix/remote-passkey-visibility` (a GitHub-only review branch: not registered in `scripts/sync_issue.py`)
- **Findings**: #566 `PPHN-01`, #567 `PPHN-02`, #569 `PPHY-01`, #585 `PUID-01`, #608 `RUNL-02`, #611 `RUNLB-01`
- **Base**: `0cce947`

## 1. Scope & Blast Radius

Only `crates/remote` (lib, bin, assets), `packaging/soos-remote.service`, `tests/invariants`,
`Docs/REMOTE_COMPANION.md`, `AI/` traceability. No other crate depends on `soos-remote`; the
Android app is not touched (it keeps working: no existing route or JSON shape changes).

| Batch item ("What to change" of #478) | Decision |
|---|---|
| Push "a passkey was added" on any change of the credential set seen at store load (direct file edits included) | **Done**: `PasskeyWatch` (§2.2) + activity push (§2.4) |
| List passkeys with creation time and fingerprint in the authenticated state view | **Done** as a new authenticated route `GET /api/passkeys` (§2.5). The `GET /api/auth/state` key set is pinned by `auth_server_tests::test_rmc_funnel_login_issues_a_host_cookie_session` (exact `json_keys`), so the list cannot be added there without changing an existing test |
| Credential fingerprint and path class on the audit lines | **Done** for login, unlock, registration and a new `camera view authorized` line (§2.3). `camera view started` stays field-less: `camera_server_tests::test_rlc_camera_audit_lines` (the "an audit line carries no field" loop) pins it |
| An inherited `RUST_LOG` never silences audit events | **Done**: fixed filter in code + `UnsetEnvironment=RUST_LOG` (§2.1) |
| Push on Funnel login, unlock and camera start | **Partly**: push on every accepted **Funnel unlock** (§2.4). Funnel login push and camera-start push are **deferred as owner questions**: `android_push_tests::test_ran_worker_resubscribe_shape_is_accepted` asserts `t.count() == 0` after a Funnel login with a stored subscription, and `camera_server_tests::test_rlc_no_push_on_camera_view` plus `soos-invariants::remote_camera_contract::test_remote_camera_sends_no_push` pin the owner decision M14 (2026-10-07: a camera view sends no Web Push). Both need an owner-approved test migration |
| `enroll-code` step-up (assertion of an existing passkey or polkit root confirmation) | **Deferred with rationale** (§5): every gate a same-uid process can pass on its own; the store and the enrollment code file are plain files of the desktop uid, so a direct write bypasses any CLI step-up. The real fix is the dedicated-uid layout of PUID-01 (L effort). Detection (§2.2, §2.4) is the control delivered here |
| Name the purpose (sign in, unlock, camera) before each passkey prompt | **Done** in `assets/app.js` (§2.6), plus the QR-relay warning in the docs |

Also delivered (verifier "better fix" lists): refused unlocks, unlock lockouts and accepted remote
locks are audited (RUNL-02); `Docs/REMOTE_COMPANION.md` §2, §2a, §8 and §9 updated (sharing a
passkey grants unlock and camera; the QR relay; same-uid persistence and the response after a
compromise).

Not done (deferred, §5): `last_used_unix_s` in the store, `require_device_bound`, removal from the
web app, the dedicated-uid layout.

## 2. Types, Signatures, Constants

### 2.1 Fixed log filter (RUNLB-01, #611)

```rust
// crates/remote/src/logging.rs (new, #![forbid(unsafe_code)] via the crate root)
/// The fixed `soos-remote` log filter: `info` for every target, never read from the
/// environment (`RUST_LOG` is ignored), so no inherited variable can drop an audit line.
#[must_use]
pub fn service_filter() -> tracing_subscriber::EnvFilter; // EnvFilter::new(SERVICE_LOG_DIRECTIVE)
pub const SERVICE_LOG_DIRECTIVE: &str = "info";            // crates/remote/src/lib.rs
```

`main.rs` builds its subscriber with `service_filter()` only (no `from_default_env`,
`try_from_default_env`, `from_env`, `RUST_LOG`). `packaging/soos-remote.service` gains
`UnsetEnvironment=RUST_LOG` (defence in depth; the code fix also covers foreground runs).

### 2.2 Passkey-set watch (PPHY-01 #569, PUID-01 #585)

```rust
// crates/remote/src/passkey_watch.rs (new)
pub const PASSKEY_BASELINE_FILE_NAME: &str = "remote-passkeys-seen.json"; // lib.rs
pub const MAX_PASSKEY_BASELINE_BYTES: usize = 1024;                       // lib.rs

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasskeySetChange { pub added: u32, pub removed: u32 } // each ≤ MAX_PASSKEYS

/// Pure: the change from `known` to `current` (sets of SHA-256(credential id)); `None` when equal.
pub fn diff_passkey_sets(known: &[[u8; 32]], current: &[[u8; 32]]) -> Option<PasskeySetChange>;

pub type PasskeyChangeSink = Arc<dyn Fn(PasskeySetChange) + Send + Sync>;

pub struct PasskeyWatch { /* baseline path, uid, RandomSource, known: Option<Vec<[u8;32]>>, sink */ }
impl PasskeyWatch {
    pub fn new(baseline_path: PathBuf, uid: u32, random: RandomSource, sink: PasskeyChangeSink) -> Self;
    /// Compares `current` with the last set seen; on a difference rewrites the baseline and calls the sink once.
    pub fn observe(&mut self, current: &[[u8; 32]]);
}
// credentials.rs
impl CredentialStore { #[must_use] pub fn with_watch(self, watch: PasskeyWatch) -> Self; }
pub fn credential_fingerprint(credential_id: &[u8]) -> String; // 8 lowercase hex of SHA-256(id)
// config.rs
pub fn resolve_passkey_baseline_path(credentials_path: &Path) -> Result<PathBuf, ConfigError>;
```

Baseline file: `{"version":1,"seen":["<64 lowercase hex>",…]}`, `deny_unknown_fields`, at most
`MAX_PASSKEY_BASELINE_BYTES`, at most `MAX_PASSKEYS` entries, no duplicates, read with the same
owner/mode/`O_NOFOLLOW` checks as the credential store (`read_owned_file`), written with
`write_atomic` (0600, exclusive temp, fsync, rename).

Semantics of `observe` (called by `CredentialStore::load` after every **fresh** parse, and with
the empty set when the store file is missing):

| Situation | Effect |
|---|---|
| First observation, baseline **missing** | Baseline written with `current`; **no** notice (upgrade / first start) |
| First observation, baseline valid | `known` = baseline, then the comparison below |
| First observation, baseline unreadable (malformed, insecure, too large) | `known` = empty set: every stored passkey counts as added |
| `current` equals `known` (as sets) | Nothing |
| `current` differs | Baseline rewritten (a write failure is ignored, the notice still fires), `known` = `current`, sink called once with the counts |

The cached parse means an unchanged file never re-triggers; the server calls
`AuthState::revoke()` once right after `serve` built its shared state, so a change made while
the service was stopped is reported at start.

The sink wired by `serve`: `audit::passkey_set_changed(change)` (WARN, fields `added`,
`removed`) and, when push is active, `PushRuntime::note_activity(ActivityNotice::passkeys(change))`.

### 2.3 Audit lines (PPHN-01 #566, RUNL-02 #608)

`audit.rs` gets a second field set `["message", "path", "credential"]` and a counts field set
`["message", "added", "removed"]`. Values are fixed vocabulary only: `path` ∈ {`tailnet`,
`funnel`}, `credential` = `credential_fingerprint` (the 8-hex digest prefix `passkeys list`
already prints; never the id, key or handle).

| Function | Level | Fields | Emitted |
|---|---|---|---|
| `login_accepted(path, credential)` | INFO | path, credential | accepted Funnel login |
| `passkey_registered(credential)` | INFO | path (`tailnet`), credential | stored registration |
| `unlock_requested(path, credential)` | INFO | path, credential | right before `UnlockSession` |
| `camera_view_authorized(path, credential)` (new) | INFO | path, credential | accepted camera-start assertion |
| `unlock_refused(path)` (new) | WARN | path | counted unlock refusal (`passkey_rejected`, `bad_request`) and the lockout `429`; at most one per `UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS` = 5 000 |
| `unlock_locked_out(path)` (new) | WARN | path | the counted unlock failure that put the key into lockout (transition only) |
| `lock_requested(path)` (new) | INFO | path | right before `LockSession` |
| `passkey_set_changed(change)` (new) | WARN | added, removed | `PasskeyWatch` sink |

`unlock_flow`/`lock_flow` take the caller's `PathClass` and the unlock flow the verified
credential hash.

### 2.4 Activity push (PPHY-01, PUID-01, PPHN-01, PPHN-02)

```rust
// push.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActivityNotice { pub passkeys_added: u32, pub passkeys_removed: u32, pub funnel_unlocks: u32 }
impl ActivityNotice { pub fn merge(a: &Self, b: &Self) -> Self; /* saturating */ pub fn is_empty(&self) -> bool; }
pub fn activity_payload(notice: &ActivityNotice, previews: PushPreviews, rp_id: &str) -> Result<Vec<u8>, WebPushError>;
// PushRuntime (crate-private): fn note_activity(&self, notice: ActivityNotice)  (dropped while inactive)
pub const PUSH_ACTIVITY_TOPIC: &str = "soosactivity";          // lib.rs, 12 base64url chars
pub const ACTIVITY_PUSH_MIN_INTERVAL_MS: u64 = 60_000;         // lib.rs
```

Dispatcher: a pending notice is sent as soon as no activity notice went out in the last
`ACTIVITY_PUSH_MIN_INTERVAL_MS` (notices noted in between are merged); one attempt per
subscription (the test-notification outcome table: `Gone` removes the subscription, anything
else records the failure, no retry, no carry). It does not consume the alert budget.

Payload (Declarative Web Push, `kind: "activity"`): detailed previews → title
`Activity on your PC`, body joined by `; ` from `PC unlocked over the Internet` (`N remote
unlocks over the Internet`), `A passkey was added` (`N passkeys were added`), `A passkey was
removed` (`N passkeys were removed`); generic previews → `Update from your PC` / `Open soos for
details`. `soos` object: `v`, `kind`, `passkeys_added`, `passkeys_removed`, `funnel_unlocks`.
No fingerprint, time or identity. `sw.js` shows it under the tag `soos-activity`.

Funnel unlock: `unlock_flow` notes `funnel_unlocks = 1` after `unlock_session` returned `Ok`
for a Funnel caller.

### 2.5 `GET|HEAD /api/passkeys` (PPHY-01, PUID-01)

`Route::Passkeys`, path `PASSKEYS_PATH = "/api/passkeys"`, not Funnel-public (a Funnel caller
needs a session, as for `/api/push`). Body: `{"passkeys":[{"number":1,"created_unix_s":…,
"backup":"synced"|"sync_capable"|"device_bound","fingerprint":"<8 hex>"}]}` in store order
(the numbering of `soos-remote passkeys list|remove N`); `{"passkeys":[]}` without a file; a
store error answers `503 store_unavailable` (the existing `store_error_response`). Never a
credential id, public key, user handle, transport or counter. The web app renders the list in
a "Passkeys" card with the hint to remove an unknown one on the PC
(`soos-remote passkeys remove N`).

### 2.6 Purpose before every prompt (PPHN-02, #567)

`app.js`: `PASSKEY_PROMPTS = {login, unlock, cameraView, enroll}` is shown instead of the
bare `PASSKEY_PROMPT_TEXT` (which stays defined, pinned by RAN-S6 and RXB-S5, and ends every
entry); each text names the action ("Sign in to soos", "Unlock the PC", "Start
the camera view", "Add this device's passkey") before the platform prompt. The docs say that
soos never shows a QR code to scan and that approving a soos passkey prompt on the phone for a
QR code shown on another screen hands that screen the action.

(The key is `cameraView`, not `camera`: the top-level declaration check of
`remote_cross_browser_contract::test_rxb_s5_user_messages_are_fixed_strings` reads an object
key as a use of the later `let camera`.)

## 3. Error Taxonomy

No new HTTP error code. Baseline I/O errors never fail a request (detection only). Audit and
push are best effort; a full or inactive push runtime drops the notice silently (the WARN
audit line still records the change).

## 4. Invariants Touched

RMC25 (unlock audit, extended), RMC38 (no secrets in logs), RLC15/M14 (no camera push,
unchanged), ADR 2026-10-06 item (10) (same-uid residual, wording amended), §9 "lock/unlock
notifications out of scope" (amended: Funnel unlock notices are now in scope).
New matrix rows: `RPV1`–`RPV9` (component `soos-remote passkey visibility`).

## 5. Deferred (with rationale)

| Item | Why |
|---|---|
| `enroll-code` step-up | Any CLI or polkit gate is satisfied or bypassed by same-uid code: the store, the code file and the binary are files of the desktop uid (PUID-01). Needs the dedicated-uid layout (L) |
| Dedicated system uid for `soos-remote` | L effort, packaging and camera-preview changes; separate issue |
| Push on Funnel login and on camera start | Existing tests pin "no push" (owner decision M14; RAN tests); owner question |
| `last_used_unix_s`, `require_device_bound`, web removal | Store-format and write-budget change; not in the batch plan; audit + push now give attribution and notice |

## 6. Test Hooks for the Tester

`PasskeyWatch::observe` (pure-ish, tempdir), `diff_passkey_sets` (pure), `activity_payload`
(pure), `service_filter` (subscriber), server end to end with the shared harness plus a
`FakeTransport` (`tests/common/push.rs`), the `LogCapture` writer, invariants on `main.rs`,
the unit file, `app.js`, `sw.js` and the docs.

## 7. Documentation Drift / ADR

New ADR "Passkey-Set Notices, Remote Unlock Notices and Attributed Audit Lines in
`soos-remote`" amending ADR 2026-10-06 (Funnel/passkey item (10) wording; Remote Unlock item
(4) audit) and `Docs/REMOTE_COMPANION.md` §9 (Funnel unlock notices now in scope; camera-view
notices stay out, M14).

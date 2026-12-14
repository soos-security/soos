## Architect Spec — Issue #839 (Linear SOOS-62): set the intruder alarm threshold from the phone

Status: Phase 1, revision 2 (2026-12-14; resolves the plan evaluation `AI/plan_evaluator_report.md`, see §14). English only. Branch `feat/intruder-threshold-phone`
(from `main` 3376ac05). Consumers: plan-evaluator, tester-agent, auditor-agent, developer-agent.
Parent design: `AI/architect_spec_intruder_alarm.md` Parts 1b (§1b.2 constants, §1b.3 config,
§1b.4 state file, §1b.5 machine, §1b.7 status), 1c (§1c.2 serialized phone API, §1c.3 challenge
pools, §1c.4 routes, §1c.7 card) and 2b. Everything below was checked against the code of
3376ac05.

### 0. Owner request and binding decisions

The owner asked on 2026-12-14 (GitHub #839): the phone card shows the threshold (the number of
failed lock-screen passwords that fires the alarm, 1 to 10, default 3) and can change it; the value
survives restarts; it applies to the next failure without a restart; a remote change is never
weaker than arm/disarm; the GUI and the docs show the effective value and where it comes from.

Recorded decisions that stay binding (memory and ADR 2026-12-10): 3 failures → ring 100 % for 30 s
or until unlock; re-arm after the ring (D3); phone arm needs a signed-in caller, phone disarm a
fresh user-verified passkey (D5); range 1..=10, default 3 (D4/Q6).

**Owner rulings of 2026-12-14 (binding, recorded as given):**
- **Q1 — AUTHORIZED.** The owner authorizes all three test migrations of §7: the `accepts_body`
  route count (eleven → thirteen), the challenge-store size formula, and the `getAssertion` counts
  (6 → 7 and 8 → 9). Expected values only; no check is weakened.
- **F3 — feature first.** This PR adds the ~260 lines to `soos-remote` with the pure logic in
  `soos-intruder`; the next #671 extraction of `soos-remote` follows in a separate PR right after
  this one.

### 1. Facts established by reading the code

- **F1.** `soos_intruder::{MIN_THRESHOLD, DEFAULT_THRESHOLD, MAX_THRESHOLD}` = 1/3/10 and
  `Threshold::new(u64) -> Result<_, ThresholdError::OutOfRange>` live in `crates/intruder/src/lib.rs`.
  `IntruderMachine` holds the threshold privately, set once in `new`; there is no getter and no
  setter (`machine.rs:161,178`). The fire rule is `count + 1 >= threshold` (`machine.rs:350`).
- **F2.** `IntruderRuntime` copies the config threshold into its own `threshold` field
  (`crates/remote/src/intruder.rs:208,257`) and the status snapshot reports that copy
  (`:366`), not the machine's.
- **F3.** `ArmedState` is `deny_unknown_fields` and `read_state` rejects `v != 1`
  (`state_file.rs:36,151`). Adding a field to `remote-intruder-alarm.json` would make every older
  reader (soos-gui, soos-lights, soos-lockstatus of a mixed install, or a downgrade) see the file as
  unreadable, which **disarms** the alarm. And the GUI writes that file with a blind
  `write_state(armed, by: Pc)`: a threshold stored in it would be lost at the next GUI arm unless the
  GUI did a read-modify-write across processes, which has no lock.
- **F4.** `remote.toml` is user-written (`nix/module.nix:123`: the service reads
  `$XDG_CONFIG_HOME/soos/remote.toml`, mode 0600); on the owner's host it is a regular 0600 file, but
  on other hosts it may be a home-manager store link (read-only). `soos-remote` never writes it, and
  `scripts/setup.sh` re-renders it (carrying `intruder_alarm_threshold`, §1c.6 F-1).
- **F5.** The status document is pinned to exactly nine keys (`tests/common/intruder.rs:69`
  `STATUS_KEYS`, and `json!` equality in `intruder_status_tests.rs:49,70,352`). A new key would need a
  test migration; this spec adds none.
- **F6.** `gui::intruder_switch::IntruderSnapshot` is built with an exhaustive literal in
  `crates/gui/tests/intruder_switch_tests.rs:106`; this spec keeps the struct unchanged.
- **F7.** `accepts_body` lists **twelve** body routes but its doc comment says "eleven"
  (`routes.rs:481`): `/api/locate` (#679) was added without updating the count, and
  `test_ia1c_accepts_body_lists_disarm_not_arm` pins the phrase "true exactly for the eleven body
  routes" (`tests/invariants/src/intruder_alarm_contract.rs:511`).
- **F8.** The `ChallengeStore` doc formula `7 × MAX_PENDING_CHALLENGES + 5 ×
  MAX_PENDING_TAILNET_CHALLENGES + 4 × MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS +
  MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES` (`challenge.rs:143`) is pinned by
  `test_ia1c_challenge_cap_arm_is_explicit` and already omits the tailnet caller-bound `Login` and
  `Locate` pools and the Funnel per-session `Locate` pool (`pool_of`, `challenge.rs:185`): drift.
- **F9.** `soos-remote` `src/` is 20,192 lines (`wc -l`), past the 20,000-line line; AGENTS.md says
  the next #671 extraction is due before it grows further. Precedent: #816 (locate) grew it by ~400
  lines with its logic in a new crate.
- **F10.** Arm and disarm send **no** push; only a fire does (§1b.8).

### 2. Design decisions

**D-1. Source of truth: a separate runtime file, phone value wins while it exists.**
- New file `remote-intruder-threshold.json` next to `remote.toml` (same directory as the armed-state
  file, same owner and mode rules). It is written only by `soos-remote` (the phone route).
  `remote.toml` is never written by any soos program for this feature.
- Precedence, one pure function (§3.2): a **readable, valid** threshold file gives the effective
  threshold (source `Phone`); a **missing** file gives `intruder_alarm_threshold` of `remote.toml`
  (default 3; source `RemoteToml`); an **unreadable or invalid** file gives the `remote.toml` value
  too, flagged `file_unreadable` and audited once per transition.
- Why not extend the armed-state file: F3 (an older reader disarms; the GUI's blind write loses the
  value). Why not write `remote.toml`: F4 (possibly read-only; setup re-renders it; owner comments).
- Why "unreadable → remote.toml" and not "keep the last good value": the GUI computes the effective
  value from files alone, so the engine and the GUI must apply the same stateless rule; a
  "last good" rule would make them disagree after a restart. This holds for the threshold file
  only: the engine keeps the `remote.toml` value it read at start-up (the config is parsed once,
  pre-existing behaviour), while the GUI reads `remote.toml` live. After an edit of `remote.toml`
  without a restart of `soos-remote`, the two can differ until the restart; `Docs/GUI_APPLICATION.md`
  and `Docs/REMOTE_COMPANION.md` say so.
- Going back to `remote.toml`: delete the file (documented). The engine sees the deletion within one
  tick. A phone or GUI "reset" button is **out of scope** (possible follow-up).

**D-2. Strict validation, never a clamp on the write path.**
- The route accepts a JSON integer 1..=10 only. A value outside the range (0, 11, 255, 2^40) is
  refused `400 threshold_out_of_range`; a non-integer (float, string, negative, `null`, missing) is a
  malformed body `400 bad_request`. Nothing is written in either case.
- The file reader refuses any `threshold` outside 1..=10 as `Malformed` (it does not clamp), which
  falls back to `remote.toml` per D-1.
- `write_threshold` takes a `Threshold`, so an out-of-range value cannot reach the disk.

**D-3. Authorisation: a fresh user-verified passkey for every change, its own purpose.**
- A raised threshold weakens the alarm the way a disarm does (threshold 10 lets an intruder try nine
  passwords), so the route takes the **disarm** posture, the stricter of the two (#839: "not weaker
  than arm/disarm"). Lowering takes the same posture: one rule, no asymmetric UI.
- New `ChallengePurpose::IntruderThreshold` with its own pools (mirrors `IntruderDisarm`): an
  assertion obtained for a disarm, an unlock or a ring can never change the threshold, and the
  reverse.
- Same CSRF (Origin required, own `X-Soos-Action`), `rp_id`/host gate, shared unlock lockout key,
  bounded body (`MAX_AUTH_BODY_BYTES` through `read_request_body`), counted failures and
  rate-gated refusal audit as the disarm route. Like the disarm route, it is **not** in
  `requires_tailnet_session` (a fresh passkey per action, ADR 2026-12-12 #751).
- The kill switch never refuses a change. The alarm need not be armed.

**D-4. Effect on a count in progress: keep the count, never fire on the change itself.**
- `IntruderMachine::set_threshold(t)` stores `t`. While `Watching`, if `count >= t`, then
  `count = t - 1` (so the invariant `count < threshold` while Watching still holds). It returns no
  `Action`: a threshold change **never** starts or stops a ring by itself.
- Consequence: a lowered threshold already reached (or passed) fires at the **next** lock-screen
  failure, not immediately (non-surprising: the PC never rings while the owner holds the phone and
  nobody typed). A raised threshold keeps the failures already counted (2 counted, raised to 5 → the
  5th failure fires).
- While `Triggered`/`Ringing` the ring is untouched; the new value applies after the re-arm
  (`RingEnded` sets count 0). The Q1 expiry clock (`last_counted_mono_ms`), the floor, `flashing`,
  the lock observation and `armed` are untouched.
- Threshold 1 with a count in progress: count becomes 0; the next failure fires.

**D-5. No push notice.** Consistent with arm/disarm (F10); the owner made the change with a passkey
on the phone that would receive it. The audit line records it.

**D-6. Status document unchanged in shape.** `threshold` in `GET /api/intruder-alarm` becomes the
**effective** value (the machine's), which is what the card already reads (`app.js:2597`). The
source is not added to the status (F5); the card's hint says what the phone value does, and the GUI
shows the source.

**D-7. Crate placement.** All pure logic goes to `soos-intruder` (Tokio-free leaf crate): the file
codec, the precedence rule, `set_threshold`. `soos-remote` gets only the route, the challenge
purpose, the engine glue and the card. Budget: at most **+260 net lines** in `crates/remote/src`
(the PR states the measured figure). The #671 extraction of `soos-remote` follows in a separate PR right after this one (owner ruling
F3 of 2026-12-14); the walkthrough's "Next" section names it.
No new crate, so no `cargo build --timings` requirement.

### 3. `soos-intruder` changes

#### 3.1 Constants (`lib.rs`; single source of truth)

| Constant | Value | Note |
|---|---|---|
| `THRESHOLD_FILE_NAME` | `"remote-intruder-threshold.json"` | the literal appears only in `crates/intruder/src` |
| `THRESHOLD_FILE_VERSION` | `1` (`u32`) | the only accepted `v` |
| `MAX_THRESHOLD_FILE_BYTES` | `128` (`u64`) | the largest valid document is under 80 bytes |

`lib.rs` re-exports the new items of §3.2 and §3.3.

#### 3.2 New module `threshold_file.rs`

```rust
/// The file content (`deny_unknown_fields`). Wire form:
/// `{"v":1,"threshold":4,"changed_unix_ms":1765700000000,"by":"phone"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThresholdState {
    pub v: u32,               // == THRESHOLD_FILE_VERSION, else Malformed
    pub threshold: u8,        // 1..=10, else Malformed (a JSON value > 255, < 0, float or string fails serde → Malformed)
    pub changed_unix_ms: u64,
    pub by: ArmSource,        // who changed it; only `phone` is written today
}

/// Where the effective threshold comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThresholdSource { RemoteToml, Phone }

/// The threshold the alarm uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveThreshold {
    pub threshold: Threshold,
    pub source: ThresholdSource,
    /// The file exists but could not be used (the `remote.toml` value applies).
    pub file_unreadable: bool,
}

/// Reads the file; `Ok(None)` when missing. Same open and fstat rules as `read_state`
/// (O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK, regular file, owner `uid`, `mode & 0o077 == 0`,
/// at most MAX_THRESHOLD_FILE_BYTES through `take(max + 1)`), then strict decode, `v == 1`,
/// `Threshold::new(threshold)`.
/// Errors: every `StateFileError` but `UnsafeDir`; an out-of-range threshold is `Malformed`.
pub fn read_threshold(path: &Path, uid: u32)
    -> Result<Option<(ThresholdState, Threshold)>, StateFileError>;

/// Atomic 0600 write through the shared `write_atomic_owned(.., Durability::Synced)`.
/// Errors: `UnsafeDir`, `NotRegular`, `Io`.
pub fn write_threshold(path: &Path, uid: u32, threshold: Threshold, by: ArmSource,
    now_unix_ms: u64) -> Result<(), StateFileError>;

/// `<dir of remote_toml>/THRESHOLD_FILE_NAME`; `None` when `remote_toml` has no parent.
pub fn threshold_path_next_to(remote_toml: &Path) -> Option<PathBuf>;

/// The precedence rule of D-1 (pure, total):
/// Ok(Some((_, t))) → (t, Phone, false); Ok(None) → (config, RemoteToml, false);
/// Err(_) → (config, RemoteToml, true).
#[must_use]
pub fn effective_threshold(
    config: Threshold,
    file: Result<Option<Threshold>, StateFileError>,
) -> EffectiveThreshold;
```

Refactor (no behaviour change, existing tests untouched): the open/fstat/bounded-read body of
`read_state` becomes a private `read_owned_bounded(path, uid, max) -> Result<Option<(Vec<u8>,
FileStamp)>, StateFileError>` in `state_file.rs` (`pub(crate)`), used by both readers. `read_state`
keeps its exact error mapping and order (owner, then mode, then size).

The threshold file is never removed by soos code (deletion is the owner's reset, D-1).

#### 3.3 `machine.rs`

```rust
impl IntruderMachine {
    /// The threshold in use.
    #[must_use]
    pub fn threshold(&self) -> Threshold;

    /// D-4: stores `threshold`; while Watching, a count at or above it becomes `threshold - 1`.
    /// Never returns an action and never fires; returns whether the value changed.
    pub fn set_threshold(&mut self, threshold: Threshold) -> bool;
}
```

The transition table of §1b.5 is unchanged. New row (documented in the module doc):

| State | Call | Effect | Action |
|---|---|---|---|
| any | `set_threshold(t)` | `threshold = t`; if Watching and `count >= t`: `count = t - 1` | none, ever |

### 4. `soos-remote` changes (thin glue)

| File | Change |
|---|---|
| `src/intruder.rs` | `threshold` field → `config_threshold`; new `threshold_path: Option<PathBuf>` **derived inside `new`** from `state_path`'s directory joined with `THRESHOLD_FILE_NAME` (no `IntruderWiring` change, so the in-crate test helper literal at `intruder.rs:997` is untouched), `threshold_unreadable: AtomicBool`; `sync_threshold`; `set_threshold_from_phone`; snapshot reports `machine.threshold()` |
| `src/server/intruder_handlers.rs` | the two handlers (§4.3), or a sibling `server/intruder_threshold_handlers.rs` if that keeps `intruder_handlers.rs` under 600 lines; never in `server.rs` or `ring_handlers.rs` (scanned by `test_rdb_s2_…`, whose handler list must stay unchanged) |
| `src/server.rs` | dispatch lines only |
| `src/routes.rs` | `INTRUDER_THRESHOLD_OPTIONS_PATH`, `INTRUDER_THRESHOLD_PATH`, `Route::{IntruderThresholdOptions, IntruderThreshold}`, `post_route`, `accepts_body` (+ doc count fix, §7) |
| `src/lib.rs` | `ACTION_INTRUDER_THRESHOLD_OPTIONS = "intruder-threshold-options"`, `ACTION_INTRUDER_THRESHOLD = "intruder-threshold"` |
| `src/challenge.rs` | `ChallengePurpose::IntruderThreshold` (doc: "Change of the intruder alarm threshold (GitHub #839); its own pools, never an unlock or a disarm"), explicit `pool_of` arms, explicit cap arm, doc formula (§7) |
| `src/audit.rs` | three lines (§4.4) |
| `assets/{index.html, app.js, style.css}` | the card control (§5) |
| `src/config.rs` | **unchanged** (`intruder_alarm_threshold` keeps its rules and exit 78) |

#### 4.1 Paths

- `INTRUDER_THRESHOLD_OPTIONS_PATH = "/api/auth/intruder-alarm/threshold/options"` (POST, no body)
- `INTRUDER_THRESHOLD_PATH = "/api/intruder-alarm/threshold"` (POST, body)

Other methods → `405` with `Allow: POST` (existing `post_route` behaviour). Neither route is
Funnel-public; a Funnel caller without a session gets `403 login_required` before routing.

#### 4.2 Engine (`IntruderRuntime`)

- `IntruderWiring` is unchanged. `new` derives `threshold_path = state_path.parent().map(|d|
  d.join(THRESHOLD_FILE_NAME))` (the same directory as `threshold_path_next_to(remote.toml)`, since
  `state_path` is `state_path_next_to(remote.toml)`), keeps `config_threshold`, then
  runs the first `sync_threshold` synchronously (a bounded ≤128-byte read, like the tick's
  `read_armed`) and builds the machine with the effective value. This first sync emits no
  `changed` line; an unreadable file emits its WARN (a transition from "readable").
- `fn sync_threshold(&self)` (under the transition lock, called in `on_tick` right after
  `sync_file`, and in the phone APIs after their re-read):
  1. `read_threshold(path, uid)` (no path → treated as missing);
  2. `effective_threshold(config_threshold, …)`;
  3. `threshold_unreadable` swap; on a false→true transition: `intruder_alarm_threshold_unreadable()`;
  4. `machine.set_threshold(effective)`; if it changed, the engine audits
     `intruder_alarm_threshold_changed(source)` (§4.4). Routes change the machine under the same
     lock, so the engine never audits a route's change (same argument as §1c.2).
- `pub(crate) async fn set_threshold_from_phone(&self, threshold: Threshold, now_us: u64)
  -> PhoneThresholdOutcome`:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PhoneThresholdOutcome {
    /// Written and applied; `previous` is the effective value before.
    Set { previous: Threshold },
    /// A readable phone file already holds the request; nothing written.
    Unchanged,
    /// `write_threshold` failed (or its join failed); machine and file unchanged.
    NotSaved,
    /// No threshold path, or the transition lock not obtained within INTRUDER_ROUTE_LOCK_WAIT_MS.
    Unavailable,
}
```

  Steps: `timeout(INTRUDER_ROUTE_LOCK_WAIT_MS, transition.lock())` (else `Unavailable`); no path →
  `Unavailable`; `sync_file` + `apply_outside` + `sync_threshold` (the re-read, R4b-4); if the
  effective source is a **readable `Phone` file** holding `threshold` → `Unchanged` (nothing
  written). Otherwise (source `RemoteToml`, or the file unreadable, or a different value) it
  writes: so the card's promise "the PC keeps it" always holds, and a corrupt file is repaired
  from the phone; `write_threshold(.., ArmSource::Phone,
  now_us / 1000)` on `spawn_blocking` (error → `NotSaved`, machine not touched); then
  `machine.set_threshold(threshold)`; `sync_light(now_us)` as the arm API does. No ring action can
  result (D-4).

#### 4.3 Routes

**`POST /api/auth/intruder-alarm/threshold/options`** (mirrors disarm options):
1. `check_auth_csrf` (Origin required, `ACTION_INTRUDER_THRESHOLD_OPTIONS`; `rp_id` host when set) → `403 forbidden`
2. `config.intruder.enabled`, else `403 intruder_alarm_disabled`
3. runtime present, else `503 unavailable`
4. `rp_host_gate`
5. `issue_options(unlock_key, class, IntruderThreshold, unlock_binding, Registered)`

**`POST /api/intruder-alarm/threshold`**. Gate order (mirrors `intruder_disarm`, plus step 10):
1. CSRF (Origin required, `ACTION_INTRUDER_THRESHOLD`) → `403 forbidden`
2. enabled → `403 intruder_alarm_disabled`
3. runtime present → `503 unavailable`
4. `rp_id` set → `403 passkeys_not_configured`
5. body present → `403 passkey_required`
6. `rp_host_gate`
7. `locked_out(unlock_key)` → `429 rate_limited` (+ refused audit)
8. `read_request_body` (cap `MAX_AUTH_BODY_BYTES`; a counted refusal records a failure)
9. strict decode of `{"threshold": u64, "assertion": AssertionBody}` (`deny_unknown_fields`, both
   fields required); failure → `shared.fail(key)`, `400 bad_request` (counted, refused audit)
10. `Threshold::new(threshold)`; `Err` → `400 threshold_out_of_range` — **not counted, the
    challenge is not consumed** (no assertion check yet), no audit
11. `decode_assertion_body`; failure → counted `400 bad_request`
12. `check_assertion(.., IntruderThreshold, ..)` with user verification; `Rejected` →
    `record_failure`, `403 passkey_rejected` (refused audit); store error → `store_error_response`
13. `persist_counter`
14. `set_threshold_from_phone(threshold, now)`

Answers:

| Outcome | Status | Body |
|---|---|---|
| `Set` | 200 | `{"result":"threshold_set","threshold":N}` |
| `Unchanged` | 200 | `{"result":"threshold_unchanged","threshold":N}` (the assertion is consumed; only when a readable phone file already holds N) |
| `NotSaved` | 503 | `state_not_saved` |
| `Unavailable` | 503 | `unavailable` |

The body never echoes anything but the integer. Steps 1–7 and 10 consume and count nothing.

#### 4.4 Audit lines (`audit.rs`; fixed text; `threshold` is a `u8` field, never free text)

| Function | Level | Text and fields | Emitted by |
|---|---|---|---|
| `intruder_alarm_threshold_set_by_phone(path, credential_hash, threshold: u8)` | INFO | `intruder alarm threshold set source=phone` + `path`, `credential` (8 hex), `threshold` (new metadata with these three fields) | route on `Set` |
| `intruder_alarm_threshold_changed(source: ThresholdSource, threshold: u8)` | INFO | `intruder alarm threshold changed source=file` or `… source=remote_toml` + `threshold` | engine, a change it did not make (hand edit, deletion) |
| `intruder_alarm_threshold_unreadable()` | WARN | `intruder alarm threshold file unreadable` | engine, once per transition |

Mapping of `ThresholdSource` to the `source=` word of `intruder_alarm_threshold_changed` (the only
place it is rendered; tests pin these exact strings):

| `ThresholdSource` after the change | Message |
|---|---|
| `Phone` (a valid file the engine did not write: hand edit) | `intruder alarm threshold changed source=file` |
| `RemoteToml` (file deleted, or a valid file turned unreadable) | `intruder alarm threshold changed source=remote_toml` |

A valid file turning unreadable emits the WARN once **and**, when the effective value changes
(phone value ≠ `remote.toml` value), one `changed source=remote_toml threshold=<config>` line; when
the values are equal, the WARN only.

Refusals (429, a counted malformed body or assertion, `passkey_rejected`) emit a new
`intruder_alarm_threshold_refused(path)` WARN `intruder alarm threshold refused path=…` under the
existing `shared.intruder_refused_audit` gate (one gate for both routes); the disarm refusal line is
not reused, so the journal says which action was refused. No line for
`threshold_unchanged`, `threshold_out_of_range`, CSRF, disabled, `unavailable`, `NotSaved`.

### 5. Phone card (fixed English strings; class-only, no `innerHTML`, no new `id`)

Markup added inside `<section class="card intruder" …>`, after `.intruder-reason` and before the
buttons:

```html
<div class="intruder-threshold-row">
  <label class="intruder-threshold-label">Wrong passwords before the alarm
    <select class="intruder-threshold">
      <option value="1">1</option> … <option value="10">10</option>
    </select>
  </label>
  <button class="intruder-threshold-save secondary" type="button" disabled>Save the threshold</button>
</div>
<p class="hint intruder-threshold-hint">Changing the threshold needs your passkey. The PC keeps it and uses it instead of intruder_alarm_threshold in remote.toml.</p>
```

- The ten options are static markup (values `"1"`..`"10"`); the label wraps the select (no `for`,
  so no `id`; `test_rmc_s50` keeps 29 ids). Existing hint and strings are unchanged.
- `app.js`: `intruderThresholdSelect = intruderSection.querySelector(".intruder-threshold")`,
  `intruderThresholdSave = intruderSection.querySelector(".intruder-threshold-save")`;
  `INTRUDER_THRESHOLD_OPTIONS_PATH`, `INTRUDER_THRESHOLD_PATH`, `INTRUDER_MIN_THRESHOLD = 1`.
- Render: the select shows `boundedInteger(view.threshold, 1, 10)` unless the user changed it and
  has not saved (`intruderThresholdDirty`) or a save is in flight; Save is enabled iff the select
  differs from the status value and nothing is in flight. Polling never overwrites a pending choice.
- Save: options POST (header `X-Soos-Action: intruder-threshold-options`) → `navigator.credentials.get`
  with `PASSKEY_PROMPTS.intruderThreshold = "Change the intruder alarm threshold. " +
  PASSKEY_PROMPT_TEXT` → POST `{threshold: Number(select.value), assertion}` (header
  `intruder-threshold`) → feedback into `.intruder-feedback` → `fetchIntruder()`. Select and button are
  disabled during the ceremony. The ceremony lives in a new top-level
  `function saveIntruderThreshold(` with its own `getAssertion(options.body, true)` call (the
  registered credentials are named, like the disarm). `disarmIntruder` is untouched. This adds one
  call site: migration 3 of §7.
- Feedback (`INTRUDER_THRESHOLD_RESULTS`):
  - `threshold_set`, N ≥ 2 → `Saved: the alarm now goes off after {N} wrong passwords.`
  - `threshold_set`, N = 1 → `Saved: the alarm now goes off after 1 wrong password.`
  - `threshold_unchanged` → `Already set to {N}.`
  - `threshold_out_of_range` → `Choose a number from 1 to 10.`
  - `state_not_saved`, `unavailable`, `intruder_alarm_disabled` → the existing §1c.7 texts;
    passkey, lockout and `forbidden` → `PASSKEY_ERROR_TEXTS` and the existing rate-limit text;
    anything else → `The request was refused`.
- `style.css`: `.intruder-threshold-row` flex row with wrap and the existing gap token; the select
  meets the 44 px touch target used by the card buttons.

### 6. `soos-gui` (display only; never writes the threshold file)

In `crates/gui/src/intruder_switch.rs` (`IntruderSnapshot` unchanged in shape, F6):
- `probe_intruder_in` fills `threshold` with the **effective** value (`effective_threshold` over the
  `remote.toml` value and `read_threshold(threshold_path_next_to(..), uid)`); its field doc becomes
  "the effective threshold: the phone value when its file is valid, else `intruder_alarm_threshold`,
  else 3". With no threshold file every existing result is identical.
- New:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThresholdOrigin { Default, RemoteToml, Phone }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThresholdInfo { pub effective: u8, pub origin: ThresholdOrigin, pub config: u8, pub file_unreadable: bool }
/// `None` when `remote.toml` is missing or invalid (same as `probe_intruder`).
pub fn probe_intruder_threshold(remote_toml: &Path, uid: u32) -> Option<ThresholdInfo>;
pub fn threshold_line(info: &ThresholdInfo) -> String;
```

  `Default` = key absent or invalid and no valid file. `threshold_line` texts (n = 1 uses
  "1 wrong password"):
  - Phone: `Threshold: {n} wrong passwords, set from the phone (remote.toml: {c}).`
  - RemoteToml: `Threshold: {n} wrong passwords, from remote.toml.`
  - Default: `Threshold: {n} wrong passwords (default).`
  - `file_unreadable`: `The threshold saved from the phone could not be read; remote.toml applies ({n}).`
- `app.rs` shows `threshold_line` as a second detail line of the intruder row (probed in the same
  feature refresh, off the UI thread as today). As root it reads root's files like the switch does
  and the line is shown with the root refusal unchanged.

### 7. Contract migrations (authorized by the owner, ruling Q1 of 2026-12-14)

Migrations 1 and 2 are doc-text pins updated to the truth, migration 3 a call-site count; neither weakens a check (each keeps every existing
assertion and adds the new names):
1. `test_ia1c_accepts_body_lists_disarm_not_arm`: the phrase becomes "true exactly for the thirteen
   body routes" (fixes F7: twelve today + `/api/intruder-alarm/threshold`); the test additionally
   asserts `INTRUDER_THRESHOLD_PATH` is listed and `INTRUDER_THRESHOLD_OPTIONS_PATH` is not. The
   `accepts_body` doc comment lists `/api/intruder-alarm/threshold` (GitHub #839).
2. `test_ia1c_challenge_cap_arm_is_explicit`: the formula becomes, counted from `pool_of` after the
   change (fixes F8):
   `8 × MAX_PENDING_CHALLENGES + 8 × MAX_PENDING_TAILNET_CHALLENGES + 6 × MAX_PENDING_CHALLENGES ×
   MAX_WEB_SESSIONS + MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES`
   - authenticated (8): tailnet register, unlock, camera view, ring, lost mode, intruder disarm,
     intruder threshold; Funnel lost mode;
   - tailnet caller-bound (8): login, unlock, camera view, ring, lost mode, intruder disarm,
     intruder threshold, locate;
   - Funnel per-session (6): unlock, camera view, ring, intruder disarm, intruder threshold, locate.
   The test also asserts the explicit arm
   `ChallengePurpose::IntruderThreshold => MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES` (a separate arm;
   the existing `IntruderDisarm` arm string stays byte-identical).

3. `test_rdb_s2_unlock_and_camera_name_the_registered_credentials`
   (`tests/invariants/src/remote_direct_biometric_contract.rs:182`): `"function saveIntruderThreshold("`
   is added to the function list (its body must contain `getAssertion(options.body, true)`);
   `getAssertion(options.body, true)` count 6 → 7; `getAssertion(` count 8 → 9 with the message
   "the definition and exactly eight call sites". The handler list (`unlock_options`, …) and the
   `false` count (1) are unchanged.

Each migrated assertion carries the comment `// Contract migration (GitHub #839): …`, as #568 did.
All three are authorized by the owner (ruling Q1 of 2026-12-14).

### 8. Error taxonomy (no PAM path touched)

| Error | Where | Result |
|---|---|---|
| `ThresholdError::OutOfRange` | route step 10 | `400 threshold_out_of_range`, nothing consumed |
| serde failure | route step 9 / reader | `400 bad_request` counted / `StateFileError::Malformed` |
| `StateFileError::*` on read | engine, GUI | `remote.toml` value, `file_unreadable`, one WARN per transition |
| `StateFileError::*` on write | phone API | `NotSaved` → `503 state_not_saved` |
| `Io` from the directory fsync **after** the rename | phone API | `NotSaved` → `503 state_not_saved`, machine unchanged, but the file already holds the new value: the next tick applies it with one `changed source=file` line (same as the arm path; documented in REMOTE_COMPANION "Threshold from the phone") |
| lock wait timeout | phone API | `Unavailable` → `503 unavailable` (assertion consumed; retry needs a new one, as for disarm) |

Fail-safe notes: nothing here can start a ring (D-4) or disarm the alarm (separate file, F3). The
worst case of a corrupted file is the owner's `remote.toml` value.

### 9. Invariants touched

ITA13 (state-file rules, reused for the new file), ITA14 (status document: unchanged keys), ITA23
(card class-only), ITA1c challenge pools, RMC-S3 (purposes never rendered), RMC-S50 (29 ids), the
`#![forbid(unsafe_code)]` of `soos-intruder` (no new `unsafe`), `soos-gui` writes no `remote.toml`
key and now also no threshold file. No auth-path latency impact (no PAM, daemon or camera change).

### 10. Test contract (TDD red; deterministic; no audio, never the real alarm or siren)

Timing rule as in §1b.11: remote tests use the scripted `AlarmControl` ring double and paused Tokio
time; no test plays sound, starts `soos-ring` with a real sink or touches the owner's files. Test
names carry the matrix id.

**`crates/intruder/tests/threshold_file_tests.rs`** (new binary of the leaf crate; ITA64)
1. `test_ita64_threshold_file_constants`: name, version 1, max 128 bytes; name differs from `STATE_FILE_NAME`.
2. `test_ita64_threshold_file_round_trip_and_wire_form`: write 4 by phone → read gives 4; exact JSON keys `v, threshold, changed_unix_ms, by`; mode 0600.
3. `test_ita64_threshold_file_missing_is_none`.
4. `test_ita64_threshold_file_out_of_range_is_malformed`: `threshold` 0, 11, 255 → `Malformed` (never clamped).
5. `test_ita64_threshold_file_bad_types_are_malformed`: 256, -1, 3.5, `"4"`, `null`, missing key, unknown key, `v: 2`.
6. `test_ita64_threshold_file_symlink_fifo_dir_refused`: `NotRegular`; the FIFO case returns without blocking.
7. `test_ita64_threshold_file_owner_mode_size_refused`: wrong uid → `WrongOwner`; 0640 → `InsecureMode`; 129 bytes → `TooLarge`.
8. `test_ita64_threshold_file_unsafe_dir_leaves_no_temp`: group-writable dir → `UnsafeDir`, directory listing unchanged.
9. `test_ita64_threshold_path_next_to_remote_toml`.
10. `test_ita64_threshold_file_independent_of_armed_state`: writing the threshold file leaves the armed-state file's bytes and `read_state` result unchanged, and vice versa.

**`crates/intruder/tests/threshold_precedence_tests.rs`** (ITA65)
11. `test_ita65_effective_missing_file_is_remote_toml`.
12. `test_ita65_effective_valid_file_wins`.
13. `test_ita65_effective_unreadable_file_is_remote_toml_flagged` (every `StateFileError` variant).
14. `test_ita65_effective_precedence_proptest`: for every config 1..=10 and file outcome, the result equals the D-1 table.

**`crates/intruder/tests/machine_tests.rs`** (additive; ITA66)
15. `test_ita66_threshold_getter_and_set_reports_change`.
16. `test_ita66_lowered_threshold_already_reached_fires_at_next_failure`: threshold 5, 4 counted, set 3 → count 2, no action; next failure → `Fired` + `StartRing`.
17. `test_ita66_raised_threshold_keeps_count`: threshold 3, 2 counted, set 5 → count 2; failures 3 and 4 `Counted`, the 5th `Fired`.
18. `test_ita66_threshold_one_with_count_fires_next`: count 2, set 1 → count 0; next failure fires.
19. `test_ita66_set_threshold_while_ringing_changes_no_ring`: Triggered and Ringing keep phase, no action; after `RingEnded` the new threshold applies.
20. `test_ita66_set_threshold_while_disarmed_survives_arm`.
21. `test_ita66_set_threshold_keeps_expiry_clock`: 9 min after the last count, set a higher threshold, 1 min more → `expired` (clock not reset).
22. `test_ita66_count_below_threshold_proptest`: any interleaving of failures, ticks, ring events and `set_threshold` keeps `count < threshold` while Watching, and `set_threshold` never yields an action.

**`crates/remote/tests/it/intruder_threshold_tests.rs`** (new module of the `it` target; ITA67)
23. `test_ita67_threshold_routes_table`: both paths route POST-only (`405`, `Allow: POST`); `accepts_body` true only for `/api/intruder-alarm/threshold`; neither is Funnel-public; neither is in `requires_tailnet_session`.
24. `test_ita67_threshold_csrf_refusals`: options and set without the action header, with the other action, with no Origin, with a foreign Origin → `403 forbidden`; nothing consumed (a following valid ceremony succeeds).
25. `test_ita67_threshold_gates`: disabled → `403 intruder_alarm_disabled`; no runtime → `503 unavailable`; no `rp_id` → `403 passkeys_not_configured`; no body → `403 passkey_required`; Funnel without session → `403 login_required`.
26. `test_ita67_threshold_lockout_and_counted_refusals`: malformed JSON, unknown field, missing `threshold`, `"threshold": "4"`, `-1`, `3.5` → `400 bad_request`, each counted; at the lockout → `429 rate_limited`; refused lines rate-gated.
27. `test_ita67_threshold_out_of_range_not_counted_not_consumed`: 0 and 11 → `400 threshold_out_of_range`; no failure counted; the same assertion then sets 4 → `200 threshold_set`.
28. `test_ita67_threshold_purpose_separation`: an `IntruderDisarm` (and an `Unlock`) assertion → `403 passkey_rejected` on the threshold route; an `IntruderThreshold` assertion → rejected on the disarm route.
29. `test_ita67_threshold_set_applies_persists_and_audits`: config 3, set 4 → `200 {"result":"threshold_set","threshold":4}`; the file is 0600 with `by: phone`; status `threshold` 4 with the nine keys unchanged; one `intruder alarm threshold set source=phone` line with `path`, `credential` (8 hex) and `threshold=4`; no push sent; over five ticks no `threshold changed` line.
30. `test_ita67_threshold_unchanged_only_for_a_phone_file`: a valid phone file 4, set 4 → `threshold_unchanged`, file bytes unchanged, no audit line; no file and config 3, set 3 → `threshold_set`, file created with 3 (source becomes phone); a corrupt file and config 3, set 3 → `threshold_set`, file repaired.
31. `test_ita67_threshold_not_saved`: unsafe state directory → `503 state_not_saved`; status threshold unchanged; no file.
32. `test_ita67_threshold_lock_wait_unavailable`: the engine probe holds the transition lock past `INTRUDER_ROUTE_LOCK_WAIT_MS` → `503 unavailable`, nothing changed.
33. `test_ita67_threshold_kill_switch_never_refuses`.

**`crates/remote/tests/it/intruder_threshold_engine_tests.rs`** (ITA68; scripted ring double, paused time)
34. `test_ita68_lowered_threshold_fires_at_next_failure_not_at_change`: threshold 5, armed, locked, 3 failures; phone sets 3 → no ring start; the next failure → one start with volume 100 and duration 30.
35. `test_ita68_raised_threshold_needs_more_failures`: threshold 3, 2 failures, set 5 → failures 3 and 4 do not ring, the 5th does.
36. `test_ita68_threshold_survives_restart`: a rig started with a valid file (4) and config 3 → the first status says 4; no `changed` line at start.
37. `test_ita68_hand_edit_and_delete_apply_within_one_tick`: file edited to 6 → status 6 after one tick, one `changed source=file threshold=6` line; file deleted → status 3, one `changed source=remote_toml threshold=3` line.
38. `test_ita68_unreadable_threshold_file_falls_back_once`: corrupt, symlinked and `threshold: 11` files → status shows the config value; exactly one `threshold file unreadable` line over five ticks; a valid file 4 (config 3) turning corrupt gives that WARN plus exactly one `changed source=remote_toml` line with `threshold=3`; a valid file 3 (config 3) turning corrupt gives the WARN only; repairing it applies the file value with one `changed source=file` line.
39. `test_ita68_threshold_change_never_touches_arm_state`: the armed-state file bytes, `armed` and `flashing` are unchanged by a set.

**`crates/remote/src/challenge.rs` unit tests or `intruder_challenge_tests.rs`** (additive; ITA69)
40. `test_ita69_intruder_threshold_pools`: `(Tailnet, IntruderThreshold, Tailnet(c))` → caller pool; `(Tailnet, IntruderThreshold, None)` → authenticated; `(Funnel, IntruderThreshold, WebSession)` → per-session with cap `MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES`; any other binding → `Mismatch`.

**`crates/gui/tests/intruder_switch_tests.rs`** (additive; ITA70)
41. `test_ita70_probe_threshold_origin`: no key/no file → 3 Default; key 5 → RemoteToml 5; file 4 + key 5 → Phone 4, config 5; corrupt file → RemoteToml 5, `file_unreadable`.
42. `test_ita70_snapshot_threshold_is_effective`: file 4 → `probe_intruder(..).threshold == 4` and `subtitle_off(4)`.
43. `test_ita70_threshold_line_texts`: the four texts of §6, the singular for 1.

**`tests/invariants/src/intruder_alarm_contract.rs`** (new tests, prefix `test_ia839_`, ITA70; plus the migrations of §7)
44. `test_ia839_threshold_file_name_only_in_intruder_crate`: the literal `"remote-intruder-threshold.json"` appears only in `crates/intruder/src` (tests excluded).
45. `test_ia839_threshold_writers`: `write_threshold(` appears in `crates/*/src` only in `crates/intruder/src` and `crates/remote/src/intruder.rs`; never in `crates/gui`, `crates/lights`, `crates/lockstatus`.
46. `test_ia839_card_threshold_control`: no `id=` in the card; `.intruder-threshold` select inside a `<label>`; exactly ten options valued 1..10; `.intruder-threshold-save`; the §5 strings in the fixed tables; `PASSKEY_PROMPTS` key `intruderThreshold`; `function saveIntruderThreshold(` exists and uses both paths and both action words; no `innerHTML`.
47. `test_ia839_docs_name_the_threshold_file_and_route`: `Docs/REMOTE_COMPANION.md`, `Docs/INTRUDER_CRATE.md` and `Docs/GUI_APPLICATION.md` name `remote-intruder-threshold.json`; REMOTE_COMPANION names `/api/intruder-alarm/threshold` and the precedence sentence.
48. Migration of `test_ia1c_accepts_body_lists_disarm_not_arm` (§7.1).
49. Migration of `test_ia1c_challenge_cap_arm_is_explicit` (§7.2).
50. Migration of `test_rdb_s2_unlock_and_camera_name_the_registered_credentials` (§7.3).

Total: **50** (47 new tests, 3 authorized migrations). Every existing test stays byte-identical
except 48, 49 and 50.

### 11. Owner questions

None open. Q1 (the three migrations) is authorized and F3 (feature first, the #671 extraction of
`soos-remote` right after in a separate PR) is ruled, both on 2026-12-14 (§0).

### 12. Docs, matrix, ADR, walkthrough

- `Docs/REMOTE_COMPANION.md` §2n: new subsection "Threshold from the phone" (the route pair, the
  passkey posture, the file, the precedence rule and how to go back to `remote.toml` by deleting
  the file, the count rule of D-4, no push, the after-rename `503 state_not_saved` case of §8, and
  that the engine keeps the start-up `remote.toml` value while the GUI reads it live); the route
  table rows; the challenge purpose list.
- `Docs/INTRUDER_CRATE.md`: module `threshold_file`, the three constants, `effective_threshold`,
  `set_threshold` row; the consumers line unchanged.
- `Docs/GUI_APPLICATION.md`: the threshold line and its four texts, and the note that the GUI reads
  `remote.toml` live while `soos-remote` uses the value read at its start.
- `.agents/skills/dev-workflow/references/project-facts.md`: the `soos-intruder` line names the
  threshold file.
- `AI/VERIFICATION_MATRIX.md`: rows **ITA64** (threshold file), **ITA65** (precedence), **ITA66**
  (machine), **ITA67** (routes), **ITA68** (engine), **ITA69** (challenge pools), **ITA70** (GUI,
  card and the `test_ia839_` invariants), plus the migration notes on the rows of tests 48, 49
  and 50.
- `AI/DECISIONS.md`: new ADR "[2026-12-14] Phone-Set Intruder Alarm Threshold (GitHub #839; amends
  ADR 2026-12-10 'Intruder Alarm …' decision D4)": D-1 to D-7 in short form; consequences: the
  threshold can be weakened only with a fresh user-verified passkey; a corrupted file falls back
  to `remote.toml`; `remote.toml` stays owner-only; `400 threshold_out_of_range` is deliberately
  neither counted nor consuming (a well-formed request with a bad value is refused before any
  assertion check, leaks nothing and cannot help a brute force), unlike a malformed body; the
  engine uses the `remote.toml` value read at start-up while the GUI reads it live (pre-existing).
- Walkthrough **`AI/walkthroughs/422_intruder_threshold_phone.md`**; its "Next" section names the
  #671 extraction of `soos-remote` as the PR right after this one (owner ruling F3).
- Linear SOOS-62 / GitHub #839: closing reference in the PR.

### 13. Exit check

Every #839 line maps: phone card (§5), persistence (D-1, §3.2), effect without restart (§4.2,
D-4), authorisation (D-3, §4.3), visibility (§6 GUI, §12 docs, status `threshold` effective D-6).
Every new field is bounded: `threshold` 1..=10 (u8), `v` == 1, file ≤ 128 bytes,
`changed_unix_ms` u64, body ≤ `MAX_AUTH_BODY_BYTES`, select options 1..10.

### 14. Revision 2 (2026-12-14): resolution of the plan evaluation

| Finding | Resolution |
|---|---|
| 1 MAJOR (undeclared `getAssertion` count pin) | §5: new `function saveIntruderThreshold(`; §7.3 migration 6 → 7 and 8 → 9; test 50; authorized (Q1) |
| 2 MINOR (`IntruderWiring` literal) | §4, §4.2: the path is derived from `state_path`'s directory; no wiring field |
| 3 MINOR (#671 due) | owner ruling F3: feature first, extraction in the next PR (§0, D-7, §12) |
| 4 MINOR (`source=` mapping, test 38) | §4.4 mapping table and the unreadable-transition rule; test 38 pins both cases |
| 5 MINOR (after-rename fsync) | §8 row and REMOTE_COMPANION note |
| 6 MINOR (`Unchanged` from remote.toml) | §4.2/§4.3: `Unchanged` only for a readable phone file; otherwise written; test 30 |
| 7 MINOR (start-up vs live `remote.toml`) | D-1 note, docs, ADR consequence |
| 8 MINOR (uncounted out-of-range, matrix prefix) | ADR consequence; ITA70 row names `test_ia839_` |

# Architect Spec — GitHub #485: escalating face back-off and removal of the PAD oracles

Security review of 2026-11-10 (base `0cce947`), remediation batch 8. Tracking issue #477.
Branch `fix/face-backoff`. Findings covered: #631 `VPAD-01`, #634 `VPADB-01`, #632 `VPAD-02`,
#571 `PPHY-03`, #507 `DDEC-01` (partial), #515 `DPRS-01` (partial), #530 `EVID-03` (partial).

Attack chain broken: **CH-LOCAL-03** (HIGH, conditional on a PAD-passing artefact) — a walk-up
attacker at a locked PC gets unattended, near-silent PAD tuning with a timing oracle and a text
oracle, and an unlimited number of trials.

---

## 0. Owner decision boundary (read first)

The tracking issue records that batch 8 touches an owner decision: the **40-attempts-per-60 s
face budget** of `RateLimitConfig::DEFAULT_MAX_ATTEMPTS` (ADR 2026-10-02 "Presence Auto-Unlock
Through logind", item (8) and accepted risk (b)). **The owner has not ruled.**

This spec therefore:

- **leaves `DEFAULT_MAX_ATTEMPTS = 40` and `DEFAULT_WINDOW_DURATION_NS = 60 s` untouched**;
- adds the escalation as a **separate, additive** mechanism keyed on **spoof vetoes only**, a
  dimension the ADR never discusses (both #507 verifiers: *"What the ADR leaves out is escalation
  and lockout, and the free spoof vetoes."*);
- expresses every escalation parameter as a **configuration value** with a default, so a ruling
  changes a default, not a design;
- **does not close #507**: the numeric sliding-window budget stays the owner's call.

Everything else in this spec is independent of that ruling.

---

## 1. Scope & Blast Radius

| Crate | Module | Change |
|---|---|---|
| `soos-policy` | `src/release_floor.rs` (new) | pure `verdict_release_ns` — the constant-time denial policy (#631) |
| `soos-policy` | `src/face_backoff.rs` (new) | pure, clockless `FaceBackoff` + `FaceBackoffConfig` + text codec (#507) |
| `soos-policy` | `src/lib.rs` | re-exports |
| `soos-vision` | `src/crop.rs` | `effective_pad_scale` extracted from `pad_crop_window` (one source of truth) (#632) |
| `soos-vision` | `src/quality.rs` | `DEFAULT_MIN_PAD_CONTEXT_SCALE`, `FaceQualityRejection::TooClose` (#632) |
| `soos-vision` | `src/pipeline.rs` | `min_pad_context_scale` config field, `check_pad_context_scale` gate, `analyze_frame` reporting (#632) |
| `soos-vision` | `src/error.rs` | `VisionError::FaceTooClose` (#632) |
| `soos-vision` | `src/lib.rs` | re-exports |
| `soos-daemon` | `src/consensus.rs` | map `FaceTooClose` like `FaceTooSmall` (no pass, no veto) (#632) |
| `soos-daemon` | `src/dispatcher.rs` | post-scan denial hold (#631), `Pending(Passing)` → `Deny` (#634), back-off gate + veto recording (#507) |
| `soos-daemon` | `src/backoff_store.rs` (new) | persistence of `FaceBackoff` under `/var/lib/soos/state` (#507) |
| `soos-daemon` | `src/presence/worker.rs` | back-off gate + veto recording on the presence path (#507, #515) |
| `soos-daemon` | `src/presence/mod.rs` | — (`SkipReason` lives in `worker.rs`) |
| `soos-daemon` | `src/config.rs` | `[pipeline.face_backoff]` keys + validation (#507) |
| `soos-daemon` | `src/pipeline.rs` | build and wire the back-off store (#507) |
| `soos-daemon` | `src/lib.rs` | module registration |
| `soos-evidence-store` | `src/store.rs` | per-class keep-most-recent eviction + ring index (#571) |
| `soos-evidence-store` | `src/error.rs` | — (reuses `DailyCapExceeded`) |
| `soos-pam` | `src/lib.rs` | one denial text for every non-`Allow` outcome (#634) |
| `soos-pam` | `tests/pam_feedback_tests.rs` | `test_feedback_deny_emits_lookup_then_not_recognized` and `test_feedback_unavailable_and_protocol_error_emit_generic_text` currently *pin* the two-bucket text (lines ~130-153: `Deny` reads `"[soos] Face not recognized."`, `Unavailable`/`ProtocolError` read `"[soos] Face verification unavailable."`, matrix row PDM3, `Docs/PAM_MODULE.md:155-161`). **This is the actual pinning test that breaks** under §2.6: the second test's hard-coded `"[soos] Face verification unavailable."` expectation fails once every non-`Allow` outcome reads `"[soos] Face not recognized."`. It must be rewritten (not deleted) to assert that `Deny`, `Unavailable` and `ProtocolError` all emit the single text — the Red/Green evidence for #634 lives here, not in `tests/pam_handle_tests.rs::test_unavailable_feedback_is_a_single_generic_text`, whose `all.len() <= 2` assertion already tolerates a one-bucket design and would pass unmodified, giving zero TDD evidence (plan-evaluator finding F1) |
| `Docs/` | `PAM_MODULE.md`, `DAEMON.md`, `EVIDENCE_STORE_CRATE.md`, `LOCKSCREEN_WIDGET.md`, `POLICY_CRATE.md`, `VISION_CRATE.md` | corrected claims + new behaviour |
| `AI/` | `DECISIONS.md`, `VERIFICATION_MATRIX.md`, `walkthroughs/NN` | ADR entry, matrix rows FBO1–FBO…, walkthrough; **also update** existing rows LSF3 and PDM3 (`AI/VERIFICATION_MATRIX.md:415,597`), which currently describe the two-bucket PAM text as the verified behaviour and cite `pam_feedback_tests::test_feedback_unavailable_and_protocol_error_emit_generic_text` / `test_feedback_deny_emits_lookup_then_not_recognized`, both being rewritten (not retired) to the one-bucket behaviour |

Downstream consumers of changed public items (checked with
`grep -rn "<Item>" crates/ tests/`):

- `VisionError` — matched exhaustively in `crates/daemon/src/consensus.rs` only (one `Err(err)`
  catch-all arm elsewhere); `crates/gui` consumes `FaceQualityRejection` through
  `FrameAnalysis::quality_rejection`.
- `VisionPipelineConfig` — constructed with `..Default::default()` in the daemon, GUI,
  enrollment-cli and fixtures; a new field with a `Default` value needs no consumer change.
- `feedback_message` — `crates/pam/src/lib.rs` only, plus its unit tests.
- `EvidenceStore::store_frame_snapshot` signature is **unchanged** (the class is derived from the
  existing `CapHeadroom` argument), so no consumer changes.

Out of scope, stated as such in the PR: a `soos-remote` alert kind for face spoof vetoes,
sealing evidence on the presence path (reverses ADR 2026-10-02 decision (9)), and waking the
camera from a `PasswordFailed` event (reverses a deliberate property; see §9).

---

## 2. Types & Signatures

### 2.1 `soos-policy` — constant-time denial policy (#631)

```rust
// crates/policy/src/release_floor.rs
use soos_protocol::Verdict;

/// Monotonic instant at which a rendered `Auth` verdict may be written to the client.
///
/// `Allow` is released as soon as it is decided: a success has no reason to wait.
/// **Every** other verdict is released at `floor_ns`, whatever the instant it was decided at
/// and whatever its reason, so a presentation-attack veto (which ends the consensus loop at the
/// first spoof-classified capture), a non-match, a no-face run, a stale capture, an unavailable
/// camera and an internal abort are indistinguishable by response latency
/// (review VPAD-01, GitHub #631).
///
/// A verdict decided at or after `floor_ns` is released at once, so the floor never extends a
/// request past its own deadline.
#[must_use]
pub const fn verdict_release_ns(verdict: Verdict, decided_at_ns: u64, floor_ns: u64) -> u64;

/// Whether this verdict must be held until the floor (`true` for every non-`Allow` verdict).
#[must_use]
pub const fn verdict_waits_for_floor(verdict: Verdict) -> bool;
```

Semantics, exhaustively:

| `verdict` | `decided_at_ns` vs `floor_ns` | result |
|---|---|---|
| `Allow` | any | `decided_at_ns` |
| any other | `decided_at_ns < floor_ns` | `floor_ns` |
| any other | `decided_at_ns >= floor_ns` | `decided_at_ns` |

No arithmetic: the function only selects between its two inputs, so it cannot overflow and
`u64::MAX` is a legal `floor_ns`.

### 2.2 `soos-policy` — escalating spoof back-off (#507)

Clock domain: **CLOCK_REALTIME nanoseconds** (`now_unix_ns`), because the state must survive a
reboot, which CLOCK_MONOTONIC cannot express. The crate stays clockless: every entry point takes
`now_unix_ns` from the caller.

```rust
// crates/policy/src/face_backoff.rs

/// Tuning of the escalating per-UID face back-off (security review 2026-11-10, #507 DDEC-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceBackoffConfig {
    /// Spoof vetoes that cost no cool-down at all. `0` escalates from the first veto.
    pub free_vetoes: u32,
    /// Cool-down applied to the first charged veto, in nanoseconds. `0` disables the back-off
    /// entirely (every gate answers `Allowed`); the daemon refuses that value in its config
    /// validation unless `free_vetoes` is also meaningless, see §4.
    pub base_cooldown_ns: u64,
    /// Upper bound of one cool-down, in nanoseconds (the escalation doubles until it reaches it).
    pub max_cooldown_ns: u64,
    /// Quiet period after which the veto counter of a UID is forgotten, in nanoseconds.
    /// `0` means "never forget" (refused by the daemon config validation: it is a lockout risk).
    pub decay_ns: u64,
    /// Maximum number of UIDs tracked at once; the least recently updated entry is evicted.
    pub max_tracked_uids: usize,
}

impl FaceBackoffConfig {
    pub const DEFAULT_FREE_VETOES: u32 = 3;
    pub const DEFAULT_BASE_COOLDOWN_NS: u64 = 30_000_000_000;      // 30 s
    pub const DEFAULT_MAX_COOLDOWN_NS: u64 = 900_000_000_000;      // 15 min
    pub const DEFAULT_DECAY_NS: u64 = 3_600_000_000_000;           // 1 h
    pub const DEFAULT_MAX_TRACKED_UIDS: usize = 1024;
}

impl Default for FaceBackoffConfig { /* the constants above */ }

/// Decision of the back-off gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackoffDecision {
    /// Face verification may run.
    Allowed,
    /// Face verification is in a cool-down; `retry_after_ns` is the remaining wait
    /// (saturating, never larger than `max_cooldown_ns`).
    CoolingDown { retry_after_ns: u64, vetoes: u32 },
}

/// Per-UID escalating back-off driven by presentation-attack vetoes only.
///
/// Counts **spoof vetoes**, never non-matches, no-face captures or empty-room presence scans:
/// a passer-by, an empty room and the owner's own failed match can never arm it
/// (fix-design caveat `G202-01`). The escalation is a time-bounded cool-down that always
/// expires by itself, never a lockout: the password path is untouched and face comes back
/// without any reset signal, so no peer can either lock the owner out or forge a reset.
#[derive(Debug, Clone)]
pub struct FaceBackoff { /* config + BTreeMap<u32, FaceBackoffEntry> */ }

/// Persisted state of one UID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceBackoffEntry {
    /// Spoof vetoes counted since the last decay.
    pub vetoes: u32,
    /// CLOCK_REALTIME nanoseconds of the last counted veto.
    pub last_veto_unix_ns: u64,
    /// CLOCK_REALTIME nanoseconds at which the current cool-down ends (`0`: none).
    pub cooldown_until_unix_ns: u64,
}

impl FaceBackoff {
    #[must_use] pub fn new(config: FaceBackoffConfig) -> Self;
    #[must_use] pub const fn config(&self) -> &FaceBackoffConfig;
    #[must_use] pub fn tracked_uids(&self) -> usize;

    /// Gate consulted before any camera or vision work.
    #[must_use]
    pub fn check(&self, uid: u32, now_unix_ns: u64) -> BackoffDecision;

    /// Records one presentation-attack veto and returns the resulting cool-down.
    ///
    /// Escalation: the first `free_vetoes` vetoes return `Allowed`; veto number
    /// `free_vetoes + 1 + k` yields `min(base_cooldown_ns << k, max_cooldown_ns)`
    /// (saturating shift, so a large `k` clamps instead of wrapping).
    pub fn record_veto(&mut self, uid: u32, now_unix_ns: u64) -> BackoffDecision;

    /// Drops entries whose last veto is older than `decay_ns`.
    pub fn prune(&mut self, now_unix_ns: u64);

    /// Clears one UID (used by the explicit administrative reset only, never by IPC).
    pub fn reset_uid(&mut self, uid: u32);

    /// Current entry of a UID, decay applied.
    #[must_use]
    pub fn entry(&self, uid: u32, now_unix_ns: u64) -> Option<FaceBackoffEntry>;

    /// Serializes the live state as the line format of §5. Pure: no I/O.
    #[must_use]
    pub fn encode_state(&self, now_unix_ns: u64) -> String;

    /// Parses the line format of §5. Pure: no I/O, never panics on arbitrary input.
    ///
    /// Returns the recovered back-off and the number of lines that were skipped as malformed
    /// (the caller logs that count). A payload whose first line is not the expected version
    /// yields an empty state and `skipped = number of lines`.
    #[must_use]
    pub fn decode_state(config: FaceBackoffConfig, payload: &str, now_unix_ns: u64)
        -> (Self, usize);
}
```

Bounds and sentinel semantics:

| Input | Bound | Behaviour at the bound |
|---|---|---|
| `free_vetoes` | `u32` | `0` = escalate from the first veto |
| `base_cooldown_ns` | `u64` | `0` = back-off disabled (`check` always `Allowed`); daemon config refuses `0` |
| `max_cooldown_ns` | `u64` | clamped to `>= base_cooldown_ns` inside `FaceBackoff::new` (a smaller value would make the escalation shrink) |
| `decay_ns` | `u64` | `0` = never decay (daemon config refuses `0`) |
| `max_tracked_uids` | `usize` | `0` = track nothing (`check` always `Allowed`, fail-open by construction; daemon config refuses `0`). At capacity the eviction candidate is the oldest `last_veto_unix_ns` **among entries that are not currently cooling down** (`cooldown_until_unix_ns <= now`), after `prune`. An entry with `cooldown_until_unix_ns > now` is never evicted: `uid_hint` on the privileged PAM/greeter path is attacker-steerable to any enrolled UID (auditor finding, Phase 3, constraint 12), so an attacker who can present one spoofed artefact against `max_tracked_uids` *other* UIDs in turn could otherwise walk the real target's entry out of the table by becoming its newest `last_veto_unix_ns` neighbour, deleting its escalation level (not just its cool-down) and resetting their own target back to `vetoes = 0` — a bypass of the back-off, not a lockout, so it is the opposite failure from the one `G202-01` warns about and is excluded by construction here. If every tracked entry is currently cooling down and capacity is full, the new UID is simply **not tracked** for this call (`record_veto` still returns the correct escalation decision for the caller's own `uid`, computed as if it were inserted, but nothing is persisted for it) rather than evicting an active escalation |
| `vetoes` | `u32` | `saturating_add(1)`; the cool-down is clamped at `max_cooldown_ns` long before that |
| `now_unix_ns` going **backwards** (clock step) | — | `check` keeps the cool-down: `retry_after = min(cooldown_until - now, max_cooldown_ns)`, so a backward step can never shorten it and can never create a wait longer than one maximal cool-down. `record_veto` uses `max(now, last_veto)` as the new `last_veto` so the decay cannot be re-armed by a backward step |
| `now_unix_ns` going **forwards** | — | the cool-down expires and the counter decays; only root can step the clock, and root already owns the daemon |

### 2.3 `soos-daemon` — back-off persistence (#507)

```rust
// crates/daemon/src/backoff_store.rs

/// Directory of the daemon's persisted policy state (`0700`, `root:root`).
pub const DEFAULT_STATE_DIR: &str = "/var/lib/soos/state";

/// File name of the persisted face back-off state inside [`DEFAULT_STATE_DIR`] (`0600`).
pub const FACE_BACKOFF_FILE_NAME: &str = "face-backoff.state";

/// Upper bound of the persisted state file, in bytes. Refuses to read more.
pub const MAX_FACE_BACKOFF_FILE_BYTES: u64 = 65_536;

/// Loads, keeps and persists a [`FaceBackoff`] under `state_dir`.
pub struct FaceBackoffStore { /* path, config, Mutex<FaceBackoff>, dirty flag */ }

impl FaceBackoffStore {
    /// Opens the store, reading the persisted state when it exists.
    ///
    /// `state_dir` is validated and, if absent, created exactly like
    /// `crates/biometric-store/src/store.rs`'s `validate_store_dir` / `create_store_dir`
    /// (plan-evaluator finding F2): missing parents get default permissions, the final
    /// component is created with mode `0700` (`DirBuilder::mode`, permissions re-asserted with
    /// `set_permissions` after creation since the umask can only remove bits, never on a
    /// directory that already existed); an *existing* directory is accepted only when it is a
    /// real directory (not a symlink), owned by root or by `euid`, and carries neither the
    /// group- nor the world-writable bit — the same `FORBIDDEN_STORE_DIR_BITS` check. Without
    /// this step a plain `create_dir_all` would leave the directory at the umask-derived mode
    /// (typically `0755`), which would let any local user read the per-UID veto history and
    /// cool-down state — the directory check is what makes the `0600` file mode claim of §5
    /// actually hold.
    ///
    /// **No new error type** (plan-evaluator finding F3: an earlier draft of this contract
    /// introduced `FaceBackoffStoreError::InvalidStateDir` while keeping `open` infallible,
    /// which is self-contradictory — nothing can construct or return it). `open` stays
    /// `-> Self` and treats a failed directory validation/creation *exactly like* an unreadable,
    /// oversize or malformed state **file**: one `warn!` is logged, the returned store starts
    /// with an empty in-memory `FaceBackoff`, and the dirty flag is left such that `record_veto`
    /// attempts a write, fails the same way, logs once more, and keeps serving the in-memory
    /// escalation (§2.3's existing persistence-failure clause already covers this: "A
    /// persistence failure is logged and the in-memory escalation still applies"). A security
    /// property of the *directory* must never be a reason to refuse to start the daemon or to
    /// lock the owner out of face authentication (caveat `G202-01`): a rejected or
    /// uncreatable `state_dir` degrades gracefully to a non-persisted, in-process-only back-off
    /// instead of failing closed on the whole pipeline or failing open on the escalation.
    pub fn open(state_dir: &Path, config: FaceBackoffConfig, now_unix_ns: u64) -> Self;

    pub fn check(&self, uid: u32, now_unix_ns: u64) -> BackoffDecision;

    /// Records a veto and persists the new state (atomic `create_new` temp + `fsync` + rename,
    /// mode `0600` at creation). A persistence failure is logged and the in-memory escalation
    /// still applies.
    pub fn record_veto(&self, uid: u32, now_unix_ns: u64) -> BackoffDecision;
}
```

The store is `Send + Sync` (internal `std::sync::Mutex`) and is only ever touched off the hot
path: `check` is a map lookup under the mutex, `record_veto` is called once per vetoed request,
after the response-shaping decisions, on the blocking pool (`BlockingTasks`, the set already
used for evidence writes, so shutdown drains it).

### 2.4 `soos-vision` — effective PAD context scale (#632)

```rust
// crates/vision/src/crop.rs

/// Effective PAD context scale of a face box, after the upstream cap (review VPAD-02, #632).
///
/// This is the `scale` that [`pad_crop_window`] actually applies:
/// `min((img_h - 1) / box_h, (img_w - 1) / box_w, requested)`, where `requested` is `scale`
/// snapped to 6 decimals exactly as upstream parses it. Returns `None` on the same fail-closed
/// conditions as [`pad_crop_window`] (zero frame dimension, non-finite or non-positive box or
/// scale), so a caller that cannot compute the geometry rejects the capture.
#[must_use]
pub fn effective_pad_scale(bbox: &BoundingBox, scale: f32, img_w: u32, img_h: u32) -> Option<f32>;
```

`pad_crop_window` is refactored to call it, so the cap exists **once**.

```rust
// crates/vision/src/quality.rs

/// Default floor on the effective PAD context scale (review VPAD-02, GitHub #632).
///
/// The PAD model is trained on a 2.7x context window: the bezel of a phone, the edge of a
/// print, the hand holding it. `pad_crop_window` silently caps the scale at
/// `(img - 1) / box`, so an attacker who brings a screen or print close to the lens chooses a
/// crop that is almost the face alone and strips every one of those cues.
///
/// `1.5` rejects a face box taller or wider than `(img - 1) / 1.5` — about 319 px on the
/// 480 px height of the shipped 640x480 capture, two thirds of the frame. No genuine user
/// seated at a laptop produces such a box, while the `2.0` floor the review suggests would
/// reject a box above about 239 px (half the frame height), which a user leaning toward the
/// screen does produce: this gate denies face authentication, so a floor that is too high is a
/// lockout. `0.0` disables the gate.
pub const DEFAULT_MIN_PAD_CONTEXT_SCALE: f32 = 1.5;

pub enum FaceQualityRejection {
    TooSmall,
    Blurred,
    /// Effective PAD context scale is below `min_pad_context_scale` (or not computable):
    /// the face fills too much of the frame for the PAD context window to exist.
    TooClose,
}
```

```rust
// crates/vision/src/error.rs
/// The effective PAD context scale is below the minimum (GitHub #632).
#[error("Effective PAD context scale {scale:.2} is below the required minimum {min_scale:.2}")]
FaceTooClose { scale: f32, min_scale: f32 },
```

```rust
// crates/vision/src/pipeline.rs (VisionPipelineConfig)
/// Minimum effective PAD context scale (GitHub #632). `0.0` disables the gate.
pub min_pad_context_scale: f32,   // Default: DEFAULT_MIN_PAD_CONTEXT_SCALE
```

Gate placement — `process_frame`, immediately after `check_face_size`, **before** the landmark
read, before any crop and before any PAD or embedding inference:

```rust
self.check_face_size(&detection)?;
// Pre-PAD context gate (GitHub #632): a close-up strips the 2.7x PAD context.
self.check_pad_context_scale(&detection, frame.width, frame.height)?;
```

```rust
/// Pre-PAD context gate (GitHub #632). Fail-closed: a non-computable geometry, a non-finite
/// scale or a non-finite threshold rejects the face.
fn check_pad_context_scale(
    &self,
    detection: &FaceDetection,
    img_w: u32,
    img_h: u32,
) -> Result<(), VisionError>;
```

`analyze_frame` reports `FaceQualityRejection::TooClose` through the same path as `TooSmall`, so
enrollment and the GUI diagnostics tell the user to move back instead of silently failing.

### 2.5 `soos-evidence-store` — per-class keep-most-recent eviction (#571)

```rust
/// File name prefix of the per-UID eviction index inside a date partition
/// (`YYYY-MM-DD/.daily_ring.<uid>`, review PPHY-03, GitHub #571). Never ends in `.enc`, so it
/// is never listed as a snapshot, and retention removes it with its partition.
pub const DAILY_RING_FILE_PREFIX: &str = ".daily_ring.";

/// Upper bound of one eviction index file, in bytes.
const MAX_DAILY_RING_FILE_BYTES: u64 = 65_536;

/// Which caller wrote a snapshot, derived from the [`CapHeadroom`] of the write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotClass {
    /// Written for a reason the daemon observed itself (a presentation-attack veto): no
    /// headroom, full cap, and only this class may evict the other one.
    Observed,
    /// Written for a telemetry event an unprivileged or remote party can trigger
    /// (`PasswordFailed`): reduced cap, may only evict its own class.
    Telemetry,
}

impl CapHeadroom {
    /// The class a write with this headroom belongs to.
    #[must_use]
    pub const fn class(self) -> SnapshotClass;   // NONE => Observed, else Telemetry
}
```

Why an explicit write-order index and not file timestamps: snapshot file names are random
UUID v4 (`snapshot.rs:171`), so `list_snapshots_for_date` sorts them in a **random** order,
and the capture time lives inside the **encrypted** record whose AAD is bound to the file name
(`snapshot_binding`, `store.rs:1325`). Ordering by record time would mean decrypting every
snapshot on the write path, and renaming files to carry a timestamp would break the AAD binding.
Filesystem mtime (the source the temp sweep uses) would work but cannot tell **whose** snapshot
a file is: the UID is inside the ciphertext too. The index is therefore the only structure that
answers both "which of these is mine" and "which is oldest" without a key operation.

Behaviour inside the existing single critical section of the write path (entered from
`store_frame_snapshot_with_headroom` → `store_record`), replacing the bare refusal at
`store.rs:599-605`:

1. `used = read_daily_count(dir, uid)`, `per_uid_cap = cap - headroom.per_uid` (unchanged).
2. When `used < per_uid_cap`: unchanged path, `new_count = used + 1`, ring gets one appended
   entry.
3. When `used >= per_uid_cap`: pick a **victim** from the ring of this UID and date:
   - `Observed` writer: the oldest `Telemetry` entry, else the oldest `Observed` entry;
   - `Telemetry` writer: the oldest `Telemetry` entry, and **nothing else**.
   No victim (empty or absent ring, or no entry of an evictable class) ⇒ unchanged
   `EvidenceStoreError::DailyCapExceeded`, so a lost or truncated index can only lose the
   ability to evict, never the cap itself.
4. The new snapshot is written and renamed into place first; only then is the victim removed and
   the ring and counter persisted (`new_count = used`, global `total` unchanged). A crash
   between the two leaves one extra file, which the next write and retention clean up: the
   invariant that matters is *the newest capture is never the one that is lost*.
5. The global cap is unchanged: an eviction is one file in, one file out, so `counts.total` is
   not incremented and the global refusal of #276 still applies to genuinely new files.

Why keep-most-recent and not first-N-wins: *"An intruder who knows that soos photographs
failures covers the lens for ten wrong passwords, then uncovers it and makes the attempts that
matter; none of those is recorded"* (#571). With eviction the attempt that matters always
displaces the oldest burned frame of the same class.

### 2.6 `soos-pam` — one denial text (#634)

```rust
fn feedback_message(outcome: &Result<(Verdict, ReasonClass), ipc::IpcError>) -> &'static str {
    match outcome {
        Ok((Verdict::Allow, _)) => "[soos] Face recognized. Unlocking...",
        // One text for every non-Allow outcome (review VPADB-01, GitHub #634): the verdict
        // class itself was an oracle. `Unavailable` is reached when the last evaluated capture
        // passed PAD *and* matched the owner and only the k-of-n consensus was missing, so
        // "Face verification unavailable." certified to the person at the camera that their
        // artefact had beaten both liveness and identity.
        _ => "[soos] Face not recognized.",
    }
}
```

The `connected` gate of the call site is unchanged, so a daemon that was never reached still
shows no message at all (fail quiet, user decision 2026-10-01).

### 2.7 `soos-daemon` — dispatcher changes

**(a) #634, step 8f.** The stale-frame arm keeps its position; the `Pending(Some(Passing))`
case is rendered as a plain `Deny`:

```rust
ConsensusDecision::Pending(Some(FrameClass::Passing)) => {
    // VPADB-01 (#634): an unfinished consensus whose last capture passed PAD *and* matched
    // must not be distinguishable from a non-match. `Unavailable` stays for the cases that
    // do not depend on what was presented: no capture evaluated, a stale capture, an abort.
    (Verdict::Deny, ReasonClass::ScoreBelowThreshold)
}
```

The policy-layer mapping `ConsensusDecision::verdict()` is **not** changed (it is pinned by
`crates/policy/tests/pad_consensus_tests.rs:113`, and both #634 verifiers recommend leaving it
alone); the dispatcher is the single place that renders a verdict for the wire.

**(b) #631, the denial hold.** A private helper applied at every return path that has already
begun a scan (`lock_state.begin_scan`, step 8d-0 onward):

```rust
/// Holds a non-`Allow` verdict until the request floor so that response latency carries no
/// information about what was presented to the camera (review VPAD-01, GitHub #631).
///
/// The floor is the request deadline: `RequestDeadline::remaining` is the smaller of the
/// client bound (`deadline_monotonic_ns` minus `RESPONSE_WRITE_MARGIN_MS`) and the outer
/// `connection_timeout` bound, so the hold can never push the response past either, which
/// would make the PAM module time out and show its "unavailable" text — itself
/// distinguishable. `Allow` is never held.
async fn hold_denial_until_floor(&self, verdict: Verdict, deadline: RequestDeadline, fallback_ns: u64);
```

Implementation: `verdict_waits_for_floor(verdict)` decides *whether*, `deadline.remaining(now)`
decides *how long*, where `now` is a fresh `self.now_nanos()` falling back to `fallback_ns` (the
step-7 reading) when the clock read fails — a stale, earlier reading can only over-estimate the
client part of the budget, and the outer `Instant` bound, which needs no clock read, caps it.

Applied at: the camera-not-ready return (8d-2), `ConsensusRun::Aborted`, `ConsensusRun::Preempted`,
and the final 8f/8g path, each **after** `scan.finish(..)` and after the spoof-evidence spawn, so
neither the lock-screen board nor the blocking evidence write is delayed by the hold, and
immediately **before** `build_response`, which stamps `issued_monotonic_ns` after the wait and so
keeps the response freshness contract of ADR 2026-10-01.

Deliberately **not** held: the refusals that happen before a scan starts (wire validation, peer
credentials, local-session policy, foreign or orphaned template, rate limit, back-off, missing
template, store error, no pipeline). They do not depend on what was presented to the camera, and
holding them would let a refused peer pin a connection slot for a full deadline each time, which
is a denial-of-service trade the admission limits of batch 12 (#514) exist to prevent.

**(c) #507, the back-off gate.** New step 8c-1, immediately after the atomic attempt
reservation of 8c, so a probe during a cool-down still costs one attempt of the 40/60 s window
and the two brakes compose:

```rust
// 8c-1: Escalating presentation-attack back-off (GitHub #507). Checked after the attempt
// reservation (a probe still costs an attempt) and before the camera wake, so a cool-down
// never turns the camera on.
if let BackoffDecision::CoolingDown { retry_after_ns, vetoes } =
    self.face_backoff.check(req.uid_hint, now_unix_ns)
{ /* warn! once per throttle window, answer (ProtocolError, RateLimited) */ }
```

The refusal reuses `(Verdict::ProtocolError, ReasonClass::RateLimited)`, exactly like the
existing window refusal: **no protocol change**, and with §2.6 the user-visible text is the same
as every other denial.

**(d) #507, recording a veto.** In step 8g, next to the existing spoof-evidence capture:

```rust
if decision == ConsensusDecision::SpoofVetoed {
    self.capture_spoof_evidence(pipe, req.uid_hint, spoof_capture);
    self.record_spoof_veto(req.uid_hint);     // spawn_blocking on `evidence_writes`
}
```

### 2.8 `soos-daemon` — presence worker (#507, #515)

The presence path is where the ~43 000 hands-free trials a day come from, so it honours the same
back-off:

- a new `SkipReason::FaceBackoff` (`as_str()` = `"face_backoff"`), returned by a gate placed
  with the other gates of step 9, **before** the attempt is recorded in step 10 (a presence
  scan that cannot run must not consume the shared window);
- `ScanOutcome::SpoofVetoed` records a veto through the same store after the scan.

A presence scan of an empty room, of a passer-by or of a non-matching face yields `NoMatch` /
`NoFace`, never `Spoof`, so it can never arm the back-off (caveat `G202-01`).

---

## 3. Error Taxonomy

| Source | Variant | `FrameEvaluation` | Verdict / ReasonClass | PAM result |
|---|---|---|---|---|
| `soos-vision` | `FaceTooClose` | `no_face()` (no pass, **no veto**) | contributes `Pending(NoFace)` → `(Deny, NoFace)` | `PAM_IGNORE` |
| `soos-policy` | `BackoffDecision::CoolingDown` | — | `(ProtocolError, RateLimited)` | `PAM_IGNORE` |
| `soos-evidence-store` | `DailyCapExceeded` | — | — (off the response path) | — |
| dispatcher 8f | `Pending(Some(Passing))` | — | `(Deny, ScoreBelowThreshold)` *(was `(Unavailable, Timeout)`)* | `PAM_IGNORE` |

`FaceTooClose` must map like `FaceTooSmall`: an unusable capture, **never** a spoof veto. Mapping
it to a veto would let a user leaning toward the camera arm the escalating back-off of §2.2, and
would make the gate a lockout.

Every path still ends in a non-authorizing verdict, i.e. `PAM_IGNORE` and password fallback.

---

## 4. Constants & Config

| Name | Location | Value | Sentinel semantics |
|---|---|---|---|
| `DEFAULT_MIN_PAD_CONTEXT_SCALE` | `crates/vision/src/quality.rs` | `1.5` | `0.0` disables the gate; non-finite rejects every face (fail-closed) |
| `FaceBackoffConfig::DEFAULT_FREE_VETOES` | `crates/policy/src/face_backoff.rs` | `3` | `0` escalates from the first veto |
| `..::DEFAULT_BASE_COOLDOWN_NS` | idem | `30 s` | `0` disables the back-off |
| `..::DEFAULT_MAX_COOLDOWN_NS` | idem | `900 s` | clamped up to `base` |
| `..::DEFAULT_DECAY_NS` | idem | `3600 s` | `0` never forgets |
| `..::DEFAULT_MAX_TRACKED_UIDS` | idem | `1024` | `0` tracks nothing |
| `DEFAULT_STATE_DIR` | `crates/daemon/src/backoff_store.rs` | `/var/lib/soos/state` | — |
| `FACE_BACKOFF_FILE_NAME` | idem | `face-backoff.state` | — |
| `MAX_FACE_BACKOFF_FILE_BYTES` | idem | `65 536` | a larger file is not read (empty state + `warn!`) |
| `DAILY_RING_FILE_PREFIX` | `crates/evidence-store/src/store.rs` | `.daily_ring.` | absent ⇒ no eviction, cap refusal as today |
| `MAX_DAILY_RING_FILE_BYTES` | idem | `65 536` | a larger file is ignored (no eviction) |
| `RateLimitConfig::DEFAULT_MAX_ATTEMPTS` | `crates/policy/src/rate_limit.rs` | **40, unchanged** | owner decision, §0 |

New daemon configuration, `[pipeline.face_backoff]` in `/etc/soos/daemon.toml`, every key
optional and defaulted:

```toml
[pipeline.face_backoff]
free_vetoes = 3           # 0..=1000
base_cooldown_secs = 30   # 1..=3600
max_cooldown_secs = 900   # base..=86400
decay_secs = 3600         # 60..=604800
max_tracked_uids = 1024   # 1..=65536
```

`PipelineConfig::validate` refuses `base_cooldown_secs == 0`, `decay_secs == 0`,
`max_tracked_uids == 0` and `max_cooldown_secs < base_cooldown_secs` with a
`[pipeline.face_backoff] ...` message, exactly like the existing `[pipeline.rate_limit]`
validation: a silently disabled security control is the failure mode this validation exists for.
Turning the back-off off is still possible, but only by writing a value the operator can see.

### Escalation table (defaults)

| Spoof veto # | Cool-down | Trials available per hour at steady state |
|---|---|---|
| 1–3 | none | unchanged |
| 4 | 30 s | |
| 5 | 60 s | |
| 6 | 120 s | |
| 7 | 240 s | |
| 8 | 480 s | |
| 9 and beyond | 900 s (cap) | **4** |

~43 200 hands-free presentation trials a day becomes ~100 after the first hour, without any
change to the recorded 40/60 s budget and without a path to a sticky owner lockout.

---

## 5. Persisted state format

`/var/lib/soos/state/face-backoff.state`, mode `0600`, owner `root:root`, written atomically
(`create_new` temp file in the same directory with mode `0600` at creation, `write_all`,
`sync_all`, `rename`, then `sync_all` on the directory). Text, LF-separated, at most
`max_tracked_uids + 1` lines:

```
soos-face-backoff 1
<uid> <vetoes> <last_veto_unix_ns> <cooldown_until_unix_ns>
```

- line 1 is the exact magic and version; anything else ⇒ empty state and one `warn!`;
- each later line is four decimal `u64`/`u32` fields separated by single spaces; a line with the
  wrong field count, a non-decimal field, an out-of-range `uid` (`> u32::MAX`) or a `uid` already
  seen is skipped and counted;
- entries whose `last_veto_unix_ns` is older than `decay_ns` at load time are dropped;
- the parser allocates nothing per line beyond the split and never indexes, so arbitrary bytes
  cannot panic it (proved by a proptest).

Why this location resists a reset: `/var/lib/soos` is `0755 root:root` and `state/` is `0700
root:root`, so the file is readable and writable by root only. The attacker of CH-LOCAL-03 has
physical access and no account, so they can neither delete the file nor restart the daemon; a
reboot no longer clears the escalation, which is exactly the hole #507 names
(*"reset by daemon restart"*). An attacker who is already root does not need a PAD oracle.

Why no IPC reset exists: caveat `G202-01` (*"a reset signal any peer can send is forgeable"*).
The cool-down is time-bounded and self-healing, so no reset signal is needed at all; the only
reset is an administrator deleting the file.

---

## 6. Latency Budget

The auth path is touched, so the arithmetic is restated. `timeout_ms` is clamped to
`10..=5000`; `RequestDeadline` subtracts `RESPONSE_WRITE_MARGIN_MS` (50 ms) from the client
bound and from the outer `connection_timeout` bound and takes the smaller.

| Client | `timeout_ms` | floor = deadline | denial latency before | denial latency after |
|---|---|---|---|---|
| packaged `system-auth` | 1000 (default) | ~950 ms | spoof: camera wake + ~1 inference (~80 ms warm); non-match: ~870 ms | both ~950 ms |
| `soos-admin gdm enable` line | 2500 | ~2450 ms | spoof: ~80 ms; non-match: ~2370 ms | both ~2450 ms |
| no client deadline | — | `DECISION_BUDGET_MS` 900 ms | idem | both ~900 ms |

The hold **never** exceeds the floor, so the PAM client still receives the response inside its
own deadline and the `Response::check_freshness` contract is unchanged (`issued_monotonic_ns` is
stamped after the wait). `Allow` keeps its current latency: a success is not held.

Cost accepted: every face denial now costs the full client budget instead of one inference. On
the packaged line that is ~950 ms instead of ~80 ms for a spoof-vetoed attempt — the price of
having no timing oracle. The non-match case, which is the common one, is unchanged. The variant
`not_before + DECISION_BUDGET_MS` is **rejected**: caveat `G202-03` records that it leaves the
oracle on GDM, whose `timeout_ms` is 2500 and whose floor would then be 900 ms, well short of a
full non-matching run.

---

## 7. Invariants Touched

| ID / source | Statement | Effect |
|---|---|---|
| `AI/ARCHITECTURE.md` inv. 5 | every error path ends in `PAM_IGNORE` | preserved: back-off and `FaceTooClose` are non-authorizing |
| `Docs/PAM_MODULE.md` §8 | "every denial reads the same" | **now true for the whole table**, not only for `Deny` |
| ADR 2026-10-13, item (3) | "PAM requests are unaffected … neither is a presentation-attack oracle" | **corrected**: it was wrong for the early end after a spoof veto; the hold makes the claim true |
| `crates/daemon/src/lock_state.rs` header | an early end "is not observable at the locked screen" | corrected to say it is now not observable on the PAM path either |
| ADR 2026-09-30 "Upstream-Parity PAD Crop Geometry and Multi-Scale Fusion" | the cap is adopted for upstream parity | unchanged; the new gate rejects the geometry the cap produces instead of changing the cap |
| ADR 2026-10-02, item (8) / risk (b) | 40 attempts per 60 s, unbounded cumulative exposure | **not changed**; the spoof-veto escalation is additive (§0) |
| ADR "Combined Evidence Daily Caps" | caps are disk-exhaustion protection; a refusal consumes no quota | amended: the per-UID cap now evicts within a class instead of refusing |
| `soos-policy` crate contract | zero I/O, clockless | preserved: both new modules are pure and take the caller's clock |

---

## 8. Test Hooks for the Tester

Everything below already exists or is added by this spec as an injectable seam; no production
wiring may read a test hook (`remote_passkey_contract` style invariant applies).

| Hook | Where | Use |
|---|---|---|
| `ConnectionDispatcher::with_clock_fn(fn() -> Result<u64, DaemonError>)` | exists | drives the monotonic clock of the deadline and of `issued_monotonic_ns`, so a test reads the **emission instant of the response through the same clock the daemon used** |
| `ConnectionDispatcher::with_unix_clock_fn(fn() -> Result<u64, DaemonError>)` | **new**, mirrors the above | drives the back-off clock domain deterministically |
| `FaceBackoffStore::open(state_dir, ..)` on a `tempfile::TempDir` | new | never touches `/var/lib/soos`; happy-path persistence round-trip |
| `FaceBackoffStore::open` on a rejected `state_dir` (plan-evaluator finding F4) | new | three dedicated tests: (1) `state_dir` is a symlink to a `TempDir`, (2) an existing `state_dir` world- or group-writable (`0777`/`0770`), (3) an existing `state_dir` owned by a different UID — each must open successfully (never panic, never block startup), log the degraded-mode warning, and prove the degraded store never writes through the rejected path (assert no file appears under the symlink target / rejected dir after a `record_veto`); a fourth test proves a freshly missing `state_dir` is created at mode `0700` |
| `FaceBackoff` (pure) | new | exhaustive and property tests of the escalation, the decay, the codec |
| `verdict_release_ns` (pure, `const`) | new | **exhaustive** proof of indistinguishability over every `Verdict` variant and arbitrary instants |
| `SpyCamera`, `CountingExtractor` | `crates/daemon/tests/common/mod.rs` | assert the PAD mock is **not** called after a `TooClose` rejection (counter `== 0`) |
| mock detector returning a fixed box | `crates/vision/tests/` | 380x380 box on a 640x480 frame ⇒ `FaceTooClose` |
| `EvidenceStore` on a `TempDir` with `with_daily_cap_total` | exists | eviction, class separation, newest-retrievable |

### The distinguishability test (explicitly required)

Two layers, because an assertion that a constant exists proves nothing:

1. **Exhaustive, clockless** (`crates/policy/tests/release_floor_tests.rs`): for every pair of
   non-`Allow` verdicts and every pair of decision instants at or below the floor,
   `verdict_release_ns` returns the **same** value. Zero distinguishability by construction,
   including a proptest over arbitrary `u64` instants.
2. **Measured, injected clock** (`crates/daemon/tests/denial_timing_oracle_tests.rs`): N runs
   of a PAD-failing pipeline and N runs of a live-but-non-matching pipeline against the same
   dispatcher, with a short client deadline. The measurement is
   `response.issued_monotonic_ns - request_start_ns`, read through the injected clock, i.e. the
   instant the daemon itself stamped the response. Assertions:
   - every sample of **both** classes is at or above the common floor;
   - the two sample sets are statistically indistinguishable: `|median(spoof) -
     median(no_match)|` is below a tolerance that is a small fraction of the pre-fix gap, and
     `min(spoof)` is not below `min(no_match)` by more than that tolerance;
   - the same test on the pre-fix code fails on the first assertion (the spoof class answers
     after about one inference), which is the Red evidence to record.

---

## 9. Findings: closed, partial, deferred

| Finding | Outcome | Reason |
|---|---|---|
| #631 `VPAD-01` | **closed** | every non-`Allow` verdict of a started scan is released at the request deadline; exhaustive + measured tests |
| #634 `VPADB-01` | **closed** | one PAM text for every non-`Allow` outcome **and** `Pending(Passing)` rendered as `Deny` (defence in depth: the verdict itself no longer carries the bit) |
| #632 `VPAD-02` | **closed** | effective-scale floor before any PAD inference, reported to the GUI |
| #571 `PPHY-03` | **closed** | per-class keep-most-recent eviction: a burned quota can no longer hide the attempt that matters |
| #507 `DDEC-01` | **partial, stays open** | the persisted escalating back-off is delivered; the **numeric 40/60 s budget is an owner decision** that has not been made (§0). What remains: whether the PAM budget returns to 5/min with a separate presence quota |
| #515 `DPRS-01` | **partial, stays open** | the back-off now bounds presence presentation trials and a cool-down stops the scan stream. What remains needs ADR amendments the owner must make: sealing evidence on the presence path reverses ADR 2026-10-02 decision (9) (*"presence spoof vetoes are logged, never sealed as evidence"*), and a `soos-remote` alert kind for face spoof vetoes is a new opt-in feature |
| #530 `EVID-03` | **partial, stays open** | the ~10 s warm-camera window is now **documented** in `Docs/DAEMON.md` and `Docs/EVIDENCE_STORE_CRATE.md`, which the verifier names as *"the minimal acceptable alternative"*. Waking the camera from a `PasswordFailed` event is **not** done here: it reverses the deliberate property that *"the event cannot be used to switch the camera on covertly"*, and the event socket accepts events from any `soos`-group peer for its own UID, so it would hand that peer a quota-bounded camera-LED trigger. That is an owner decision |

---

## 10. Documentation Drift / ADR

A new ADR entry is required (it amends three existing ones) and is drafted in the
traceability phase:

- **amends** ADR 2026-10-13 "Read-Only Lock-Screen State Channel" item (3): the sentence
  "PAM requests are unaffected … neither is a presentation-attack oracle" was false for the
  early end after a spoof veto;
- **amends** the ADR "Combined Evidence Daily Caps": the per-UID cap evicts within a class
  instead of refusing;
- **amends** ADR 2026-10-02 "Presence Auto-Unlock Through logind" by **addition only**: risk (b)
  keeps its 40/60 s budget; the spoof-veto escalation is new and the numeric budget stays open;
- **does not amend** ADR 2026-09-30 "Upstream-Parity PAD Crop Geometry and Multi-Scale Fusion": the cap stays, the gate
  rejects the geometry it produces.

Prose drift found and corrected by this change: `Docs/PAM_MODULE.md` §8 (the `Unavailable` row
and the closing paragraph), `Docs/LOCKSCREEN_WIDGET.md` §2, `crates/daemon/src/lock_state.rs`
header, `Docs/EVIDENCE_STORE_CRATE.md` (cap semantics and the warm-camera window),
`Docs/DAEMON.md` (the `PasswordFailed` snapshot description and the new config section).

---

## 11. Platform constraints the new code must satisfy

Confirmed against `.github/workflows/ci.yml` and the crate map:

1. **`soos-policy` and `soos-vision` are in the portable-macOS set** (CI job `portable-macos`,
   `portable_crates_contract`). Both new policy modules and the vision gate must therefore stay
   free of Tokio, v4l, PAM, zbus and every Linux-only workspace crate — they are pure
   computation over caller-supplied values, which satisfies this by construction. The
   persistence of the back-off consequently **cannot** live in `soos-policy` (its `lib.rs`
   contract is "zero file, network, or asynchronous dependencies"), which is why
   `FaceBackoffStore` is a `soos-daemon` module.
2. **CI runs `cargo check --locked --workspace --all-targets --all-features --target
   i686-unknown-linux-gnu`.** Every count is `u32`/`u64` and every `usize` conversion goes
   through `usize::try_from(..).unwrap_or(usize::MAX)` (the pattern `rate_limit.rs:135` already
   uses), so nothing depends on a 64-bit `usize`.
3. **There is no injectable `Instant`** — `RequestDeadline::remaining` calls `Instant::now()`
   internally. The denial hold wants exactly that (real elapsed time), and the *decision* of
   whether to hold comes from the pure `verdict_waits_for_floor`, so nothing untestable is
   added. `remaining_at(now_ns, now)` remains available if a future test needs both bounds
   injected.
4. **`EventKind` has exactly one variant (`PasswordFailed`) and there is no
   `PasswordSucceeded`** anywhere in the workspace. Adding one would be a wire-protocol change
   under the strict codec ADR. This confirms the choice of §5: the back-off needs no reset
   signal at all, which also closes caveat `G202-01` (*"a reset signal any peer can send is
   forgeable"*) by construction rather than by validation.
5. **The closest existing harness** for a dispatcher-level `Auth` contract test is
   `crates/daemon/tests/rate_limit_reservation_tests.rs` (real `UnixListener` +
   `ConnectionDispatcher::with_pipeline`); the fake clock is the `test_clock!` macro of
   `crates/daemon/tests/common/mod.rs:61-81` (real `CLOCK_MONOTONIC` plus a static atomic
   offset — not a frozen clock), and `SpyCamera` re-stamps frames with it so a shifted offset
   keeps captures fresh.

## Exit criteria

Every acceptance line of #485 maps to a type, constant or behaviour above:

| #485 "What to change" | Where |
|---|---|
| Persisted escalating back-off counting spoof vetoes | §2.2, §2.3, §5 |
| Constant-time denial up to the request deadline | §2.1, §2.7(b), §6 |
| One denial text for every non-Allow outcome | §2.6 |
| Upper face-size gate so a close-up cannot strip the PAD context | §2.4 |
| Evidence capture that an early covered lens cannot exhaust | §2.5 |

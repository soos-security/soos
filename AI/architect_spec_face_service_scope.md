# Architect Spec — GitHub #486: scope face authentication by PAM service, fail-closed kill switches, locked passwords and lost mode

Remediation batch 9 of the security review of 2026-11-10 (base `0cce947`), tracking issue #477,
branch `fix/face-service-scope`. Findings covered: #512 (DIPC-04), #516 (DPRS-02), #518 (DPRSC-01),
#559 (PAM-02), #560 (PAM-03), #570 (PPHY-02), #579 (PSTKB-01). Attack chain defused: CH-LOCAL-02
(HIGH).

## 0. Owner decision boundary (read this first)

The tracking issue states that this batch changes two recorded owner decisions:

1. ADR [2026-09-30] "Local Session Binding for Facial `Auth`" — the accepted residual that
   same-uid malware can obtain root through face `sudo`. The review's cheapest breaking fix is
   *"face off by default for privilege-granting services, enforced in the daemon"*.
2. ADR [2026-10-02] "Presence Auto-Unlock Through logind" — accepted risks (a) default-on for
   every enrolled user and (c) locking while seated unlocks again.

**The owner has not ruled.** This spec therefore builds every mechanism but never flips a recorded
default. Concretely:

| Finding | Treatment in this spec | Reason |
|---|---|---|
| #559 PAM-02 | **Fixed outright** | A kill switch that fails open is a security bug, not a preference. |
| #560 PAM-03 | **Fixed outright** | An operator mitigation bypassable by an alias is a security bug. |
| #579 PSTKB-01 | **Fixed outright** | Face ignoring `passwd -l` while presence refuses it is an inconsistency bug. |
| #570 PPHY-02 | **New mechanism, enabled, additive only** | Lost mode only ever *adds* restrictions, so shipping it on changes no granted access. |
| #512 DIPC-04 | **Mechanism with a configurable default; default = today's behaviour** | Flipping the default is the owner's call. |
| #516 DPRS-02 | **Deferred, documented** | Reversing default-on presence and accepted risk (c) is purely the owner's call. |
| #518 DPRSC-01 | **Documentation of the downgrade only; behaviour deferred** | A second-factor deny-list over-refuses and reverses owner answer Q3. |

**Measured cost of the owner flipping `[auth] elevation` to `Deny`.** It is one constant
(`DEFAULT_ELEVATION_POLICY`), but it is not a one-line pull request: 30 occurrences across 21 files
under `crates/daemon/tests/` build their `Auth` request with `service: "sudo"` (for example
`template_check_order_tests.rs`, `dispatcher_tests.rs`, `rate_limit_reservation_tests.rs`,
`session_policy_tests.rs`, `peer_limits_tests.rs`), so every one of them would start receiving
`Unavailable`/`PolicyRefused` before reaching the behaviour it tests. Those files would have to move
to a non-elevation service name, or opt in explicitly. That work, plus the ADR rewrite and the
release note for existing installs, is why the flip belongs in its own pull request behind the
owner's ruling rather than inside this batch.

## 1. Scope and blast radius

| Crate / file | Change | Downstream consumers to update in the same PR |
|---|---|---|
| `crates/protocol/src/service.rs` (new) | pure PAM service canonicalisation + elevation classification | `crates/pam`, `crates/daemon` |
| `crates/protocol/src/lib.rs` | `pub mod service;` + re-exports | — |
| `crates/protocol/src/types.rs` | `RequestKind::LostMode = 4`, `ReasonClass::PolicyRefused = 13` | `crates/daemon` dispatcher, `tests/invariants` wire contracts |
| `crates/pam/src/config.rs` | fail-closed flag probing; alias-aware per-service flag | `crates/admin-cli/tests/gdm_flag_path_tests.rs` (parity test) |
| `crates/daemon/src/presence/account.rs` | `PasswordLock` + `SystemAccountGuard::password_lock` | `crates/daemon/src/account_binding.rs`, dispatcher |
| `crates/daemon/src/account_binding.rs` | `PasswordLockFn`, `system_password_lock`, `check_password_lock` | dispatcher |
| `crates/daemon/src/lost_mode.rs` (new) | runtime latch + authorization | dispatcher, `main.rs`, presence switch |
| `crates/daemon/src/presence/switch.rs` | optional runtime dir so the lost-mode latch also stops presence | `main.rs`, presence worker tests |
| `crates/daemon/src/dispatcher.rs` | Step 6e lost mode, Step 6f elevation policy, Step 8b''' password lock, elevation audit line, `LostMode` request branch | `main.rs` |
| `crates/daemon/src/config.rs` | `[auth] elevation` | `check_config.rs`, `Docs/DAEMON.md` |
| `crates/daemon/src/main.rs` | wire the runtime flag directory and the auth config | — |
| `crates/admin-cli/src/gdm.rs` | fail-closed flag probing; alias-aware `module_flag_names` | parity test |
| `crates/admin-cli/src/lost_mode.rs` (new) + `args.rs` + `main.rs` | `soos-admin lost-mode status\|arm\|clear` | — |
| `tests/invariants/src/face_service_scope_contract.rs` (new) | pins every rule below | `tests/invariants/src/lib.rs` registry |
| `AI/DECISIONS.md`, `AI/ARCHITECTURE.md`, `Docs/PAM_MODULE.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `crates/gui/src/onboarding.rs` | ADR amendments and the #518 documentation fix | — |

Crates deliberately **not** touched: `crates/remote` (see §9), `crates/policy`, `crates/vision`
(concurrent batch 8), `crates/pam/src/lib.rs` auth flow (concurrent batches 10/12).

## 2. Types and signatures

### 2.1 `soos-protocol` — pure service canonicalisation (new module, zero I/O)

```rust
// crates/protocol/src/service.rs
//! Pure PAM service-name canonicalisation and privilege classification.
//!
//! Zero I/O, no allocation on the hot path. Shared by `pam_soos.so` (disable flags) and
//! `soos-daemon` (elevation policy) so that one alias table governs both.

/// Alias -> canonical PAM service name (security review 2026-11-10, PAM-03 / GitHub #560).
///
/// An explicit table, never a suffix-stripping rule: `sudo-i` is `sudo`, but a service that
/// merely ends in `-i` is not. Exact, case-sensitive ASCII match, like `/etc/pam.d` names.
pub const SERVICE_ALIASES: [(&str, &str); 3] = [
    ("sudo-i", "sudo"),
    ("su-l", "su"),
    ("runuser-l", "runuser"),
];

/// Canonical names of the privilege-granting ("elevation") PAM services.
pub const ELEVATION_SERVICES: [&str; 4] = ["sudo", "su", "runuser", "polkit-1"];

/// The canonical name of `service`, or `service` itself when it is not a known alias.
#[must_use]
pub fn canonical_service(service: &str) -> &str;

/// `true` when `service` (or its canonical name) grants privilege.
#[must_use]
pub fn is_elevation_service(service: &str) -> bool;
```

Bounds: both functions are total over any `&str`, allocate nothing, and never index. Input is
already bounded to `MAX_SERVICE_LEN` (64 bytes) by `Request::validate` and by
`PamConfig::apply_pam_service`. The empty string is not an alias and not an elevation service.

`runuser` / `runuser-l` are in the alias table for completeness of the operator mitigation only:
`runuser` is root-only (`pam_rootok`), so it is not a user-to-root face path (#560 verifier note).
Including it means `runuser.disable` also covers `runuser-l`, which is a strict superset of what an
operator writing that flag intends, and costs nothing.

### 2.2 `soos-protocol` — two enum extensions

```rust
pub enum RequestKind {
    Auth = 0,
    Status = 1,
    PreviewFrame = 2,
    LockState = 3,
    /// Arm lost mode: the daemon stops answering face `Auth` and presence stops unlocking
    /// until an administrator clears the latch (security review 2026-11-10, PPHY-02).
    LostMode = 4,
}

pub enum ReasonClass {
    // ... 0..=12 unchanged ...
    /// Refused by an administrative policy, not by the biometric pipeline: lost mode is
    /// armed, the account's password is locked, or face is not permitted for a
    /// privilege-granting service.
    PolicyRefused = 13,
}
```

No struct field is added or reordered, so `Request`, `Event` and `Response` keep their exact
codec-v1 byte layout and their `Zeroize`/`Drop` implementations are unchanged.

### 2.3 `crates/pam` — fail-closed flag probing and alias families

```rust
/// `true` when `path` exists as any directory entry, **and** on every stat error other than
/// `NotFound` (fail closed, security review 2026-11-10, PAM-02 / GitHub #559).
///
/// `symlink_metadata` does not follow the final component, so a dangling symlink counts as
/// present. `Path::exists()` (the former rule) returned `false` on `EACCES`, `ELOOP`,
/// `ENOTDIR` and `EIO`, which silently kept face authentication enabled whenever an
/// unprivileged PAM host could not stat the operator's kill switch. Byte-for-byte the rule of
/// `soos_daemon::presence::switch::PresenceSwitch::is_engaged`.
#[must_use]
pub fn flag_present(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(err) => err.kind() != std::io::ErrorKind::NotFound,
    }
}
```

`PamConfig::is_disabled` keeps its signature and its order of checks, with every `.exists()`
replaced by `flag_present` and one new clause: after the exact `<service>.disable` check, the
canonical name's flag is probed when it differs from the service name.

**No regression on a default host.** No installer creates or chmods `/etc/soos`:
`grep -rn "etc/soos" scripts/ packaging/` finds only *reads* (`scripts/setup.sh:95,101,107,686`),
never a `mkdir`, `install -d` or `chmod`. The directory is absent on a stock install, and an absent
directory makes `symlink_metadata` fail with `ENOENT` = `NotFound` = *not present*, exactly as
`Path::exists()` did. The behaviour changes only where the stat fails for another reason, which is
the bug PAM-02 reports. A host whose administrator tightened the directory to `0750 root:root`
(rather than `root:soos`) will now disable face for unprivileged PAM hosts instead of silently
ignoring the operator's kill switch — the intended direction.

**Diagnostic, so the fail-closed path is never silent.** The silence is half of PAM-02's defect: an
operator could not tell that the switch had been ignored. `is_disabled` therefore emits one
`syslog::log_info` line when a probe is undeterminable, naming the flag file and the `io::ErrorKind`
and nothing else. The line is emitted from `crates/pam/src/config.rs` (which already logs through
`log_warnings`), **not** from `authenticate_flow` in `crates/pam/src/lib.rs`, so this change does not
touch the function that concurrent batches 10 and 12 are editing. `is_disabled` keeps returning
`bool`; no public API grows.

```rust
/// Every flag file name `is_disabled` probes for `service`, in order.
///
/// `disabled`, then `gdm.disable` for a service whose name contains `gdm`, then
/// `<service>.disable`, then `<canonical>.disable` when the canonical name differs
/// (`sudo-i` -> `sudo`). Unsafe stems are skipped, never joined.
#[must_use]
pub fn service_flag_names(service: &str) -> Vec<String>;
```

### 2.4 `crates/daemon` — password-lock check for the `Auth` path

```rust
// crates/daemon/src/presence/account.rs
/// Whether the shadow entry of an account locks its password (`passwd -l`, `usermod -L`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordLock {
    /// The password field starts with `!` or `*`.
    Locked,
    /// A single well-formed shadow line whose password field is a hash.
    NotLocked,
    /// No shadow line, several lines, a malformed line, an oversized file, a read error or a
    /// missing shadow source. **Not** a refusal on the `Auth` path (see §4).
    Undeterminable,
}

impl SystemAccountGuard {
    /// Classifies only the password lock of `user`, reusing the bounded, `O_NOFOLLOW` shadow
    /// reader of the presence account guard (`MAX_SHADOW_BYTES`, `MAX_SHADOW_LINES`).
    ///
    /// Unlike [`AccountGuard::check`] this reports expiry and faillock state nowhere and
    /// never maps an undeterminable state to a refusal: the `Auth` path must keep working for
    /// NSS-only and `systemd-homed` accounts, which have no `/etc/shadow` line at all.
    ///
    /// **Plan-evaluator amendment (2026-12-02)**: implemented as a thin wrapper over the
    /// existing `read_source(&self.shadow, MAX_SHADOW_BYTES)` + `find_shadow_entry` +
    /// `ShadowEntry::password_locked` already used by `check_shadow` — no new shadow parser.
    #[must_use]
    pub fn password_lock(&self, user: &UserName) -> PasswordLock;
}
```

```rust
// crates/daemon/src/account_binding.rs
/// Classifies the shadow password lock of an account name.
///
/// A plain function pointer, so tests inject a fixed shadow database.
pub type PasswordLockFn = fn(&str) -> PasswordLock;

/// Production classifier: `SystemAccountGuard::new().password_lock` over `/etc/shadow`.
pub fn system_password_lock(account: &str) -> PasswordLock;

/// Classifies the password lock of the account that owns `uid`.
///
/// `recorded` is the account name bound into the enrolled template. When it is `Some`, step
/// 8b' has already proven it equals the current owner of `uid`, so no account lookup runs.
/// When it is `None` (a template written before GitHub #499) one bounded lookup runs under
/// `ACCOUNT_LOOKUP_TIMEOUT_MS` and `MAX_ACCOUNT_LOOKUPS_IN_FLIGHT`, exactly like
/// [`check_template_account`]; a lookup failure, a timeout or an exhausted slot pool is
/// [`PasswordLock::Undeterminable`], never `Locked`.
pub async fn check_password_lock(
    recorded: Option<&str>,
    uid: u32,
    lookup: AccountNameFn,
    classify: PasswordLockFn,
) -> PasswordLock;
```

### 2.5 `crates/daemon` — lost mode

```rust
// crates/daemon/src/lost_mode.rs
/// Runtime lost-mode latch (security review 2026-11-10, PPHY-02 / GitHub #570).
///
/// The latch is the presence or absence of `<dir>/lost-mode`, probed fail closed. `dir` is the
/// daemon runtime directory (`/run/soos`, `0750 root:soos`): only root can create or remove an
/// entry there, so a member of the `soos` group can read the state but never clear it.
///
/// The latch is deliberately **not** persisted under `/etc/soos` (fix-design caveat `G302-05`):
/// the daemon needs no write access outside its own runtime directory, and a reboot — which
/// clears `/run` — also destroys every locked session and forces the initial login through the
/// password, because face never serves a login with no pre-existing session (ADR 2026-09-30).
#[derive(Debug, Clone)]
pub struct LostMode {
    dir: PathBuf,
}

/// Name of the latch file inside the runtime directory.
pub const LOST_MODE_FLAG: &str = "lost-mode";

/// Mode of the latch file: readable by `root:soos`, written by root only.
pub const LOST_MODE_FLAG_MODE: u32 = 0o640;

impl LostMode {
    #[must_use]
    pub const fn new(dir: PathBuf) -> Self;

    /// `true` when the latch file exists as any entry kind, and on any stat error other than
    /// `NotFound` (fail closed). Re-evaluated on every call; no cache.
    #[must_use]
    pub fn is_engaged(&self) -> bool;

    /// Creates the latch. Idempotent: an existing latch is [`LostModeArm::AlreadyArmed`].
    ///
    /// # Errors
    /// [`DaemonError::Io`] when the runtime directory is missing or the create fails.
    pub fn arm(&self) -> Result<LostModeArm, DaemonError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LostModeArm {
    /// The latch did not exist and was created.
    Armed,
    /// The latch already existed; nothing was written and nothing is logged.
    AlreadyArmed,
}

/// Decides whether `peer_uid` may arm lost mode for `requested_uid`.
///
/// Root arms it for anyone. Any other peer must declare its own UID. No local-seat session is
/// required: the owner must be able to arm lost mode from an SSH session on a machine they no
/// longer hold, and arming only ever *adds* restrictions (see §6).
pub fn authorize_lost_mode(peer_uid: u32, requested_uid: u32) -> Result<(), LostModeDenied>;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum LostModeDenied {
    #[error("peer uid {peer_uid} may not arm lost mode for uid {requested_uid}")]
    UidMismatch { peer_uid: u32, requested_uid: u32 },
}
```

`PresenceSwitch` gains an optional runtime directory so the same latch stops presence:

```rust
pub struct PresenceSwitch {
    dir: PathBuf,
    /// Runtime flag directory of the lost-mode latch. `None` disables the lost-mode clause,
    /// which is what every pre-existing test harness wants: a switch built with [`new`] reads
    /// nothing outside `dir`.
    runtime_dir: Option<PathBuf>,
}

impl PresenceSwitch {
    #[must_use] pub const fn new(dir: PathBuf) -> Self;             // unchanged behaviour
    #[must_use] pub fn with_runtime_dir(self, dir: PathBuf) -> Self; // production wiring
}
```

### 2.5bis Why the fail-closed probe is written three times instead of shared

`soos-protocol` is the only crate that `crates/pam`, `crates/daemon` and `crates/admin-cli` all
depend on at run time, and its contract is **zero I/O** ("This crate contains zero file, socket, or
network dependencies", `crates/protocol/src/lib.rs`). A `symlink_metadata` helper cannot live there.
`soos-pam` is only a `[dev-dependencies]` entry of `crates/admin-cli` (added by GitHub #581
precisely so a test can *pin* the flag rule rather than share the code), and promoting it to a real
dependency would make the administrative CLI link the PAM cdylib and its `unsafe` FFI surface.

The rule is therefore stated once and enforced three times:

- `crates/pam/src/config.rs::flag_present` (new),
- `crates/daemon/src/presence/switch.rs::PresenceSwitch::is_engaged` (already correct; the reference
  implementation) and `crates/daemon/src/lost_mode.rs::LostMode::is_engaged` (new),
- `crates/admin-cli/src/gdm.rs::module_disabled` (fixed).

Two guards keep them identical: the existing cross-crate parity test
`crates/admin-cli/tests/gdm_flag_path_tests.rs::test_pstkc01_flag_rule_matches_pam_module`, which
compares `module_disabled` against `PamConfig::is_disabled` over a matrix of services and flags and
is extended with the alias and fail-closed cases; and a new invariant in
`face_service_scope_contract.rs` asserting that none of those four files contains `.exists()` on a
flag path and that each contains the `symlink_metadata` / `ErrorKind::NotFound` pair.

### 2.6 `crates/daemon` — elevation policy

```rust
// crates/daemon/src/config.rs
/// `[auth]` face policy for privilege-granting PAM services (DIPC-04 / GitHub #512).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ElevationPolicy {
    /// Face answers `sudo`, `su`, `runuser` and `polkit-1` exactly as before. The recorded
    /// owner decision of ADR 2026-09-30; the review recommends `Deny` instead.
    #[default]
    Allow,
    /// The daemon refuses every face `Auth` whose canonical service is a privilege-granting
    /// service, before the rate-limit reservation and before any camera wake.
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AuthConfig {
    pub elevation: ElevationPolicy,
}

/// The shipped default. Changing this one constant is the whole of the owner's ruling.
pub const DEFAULT_ELEVATION_POLICY: ElevationPolicy = ElevationPolicy::Allow;
```

### 2.7 `crates/admin-cli` — `soos-admin lost-mode`

Follows the `network-lock` shape exactly (nested `#[command(subcommand)]`, one `run_*` in `main.rs`,
one module, one `AdminCliError` variant, `lib.rs` export + crate-doc bullet):

```rust
/// Lost mode: stop face authentication and presence unlock until an administrator clears it.
pub enum LostModeAction {
    /// Report whether the latch is armed (read-only; any user in group `soos`).
    Status,
    /// Arm the latch (needs root: the runtime directory is `0750 root:soos`).
    Arm,
    /// Clear the latch (needs root).
    Clear,
}

/// `--runtime-dir <dir>` on every action, default `DEFAULT_RUNTIME_FLAG_DIR` (`/run/soos`),
/// so the command is testable against a tempdir without touching the host.
```

```rust
// crates/admin-cli/src/lost_mode.rs
/// Runtime directory of the latch; equals the daemon's `[socket] socket_dir` default.
pub const DEFAULT_RUNTIME_FLAG_DIR: &str = "/run/soos";
/// Latch file name; equals `soos_daemon::lost_mode::LOST_MODE_FLAG`.
pub const LOST_MODE_FLAG: &str = "lost-mode";

/// `true` when the latch exists as any entry, and on any stat error other than `NotFound`
/// (fail closed, identical to the daemon and PAM rule).
#[must_use] pub fn is_armed(runtime_dir: &Path) -> bool;

/// Creates the latch with mode `0o640`. Idempotent.
/// # Errors
/// [`AdminCliError::LostMode`] when the directory is missing or not writable (not root).
pub fn arm(runtime_dir: &Path) -> Result<FileAction, AdminCliError>;

/// Removes the latch. Idempotent (`FileAction::Absent` when it was not armed).
/// # Errors
/// [`AdminCliError::LostMode`] when the unlink fails for a reason other than `NotFound`.
pub fn clear(runtime_dir: &Path) -> Result<FileAction, AdminCliError>;

/// Read-only report with `format_table()`, `to_json()` and `exit_code()` (0 = not armed,
/// 1 = armed), mirroring `network_lock::NetworkLockReport`.
pub struct LostModeReport { pub armed: bool, pub path: PathBuf }
```

`arm` and `clear` rely on file permissions as the real control (the `0750 root:soos` runtime
directory), with a `may_modify` usability guard that prints
"clearing lost mode needs root (use sudo)" instead of a bare `EACCES`, exactly as
`network_lock::may_modify_root` does.

## 3. Constants and config

| Name | Location | Value | Sentinel / edge semantics |
|---|---|---|---|
| `SERVICE_ALIASES` | `crates/protocol/src/service.rs` | 3 pairs | exact ASCII match; empty string is not an alias |
| `ELEVATION_SERVICES` | `crates/protocol/src/service.rs` | 4 names | canonical names only; the classifier canonicalises first |
| `RequestKind::LostMode` | `crates/protocol/src/types.rs` | `4` | a daemon older than this change rejects it as malformed (fail closed) |
| `ReasonClass::PolicyRefused` | `crates/protocol/src/types.rs` | `13` | a PAM module older than this change fails to decode the response and returns `PAM_IGNORE`, which is the intended outcome of a policy refusal anyway |
| `LOST_MODE_FLAG` | `crates/daemon/src/lost_mode.rs` | `"lost-mode"` | missing runtime directory ⇒ `ENOENT` ⇒ not engaged (a daemon with no runtime dir cannot be serving anything) |
| `LOST_MODE_FLAG_MODE` | `crates/daemon/src/lost_mode.rs` | `0o640` | group `soos` reads the state; only root writes it |
| `DEFAULT_RUNTIME_FLAG_DIR` | `crates/daemon/src/lost_mode.rs` | `"/run/soos"` | documentation and `soos-admin` default only. The daemon itself wires `config.socket.socket_dir` (same value by default, `SocketConfig::default`), so a harness daemon on another runtime directory latches consistently instead of reaching into the real `/run/soos` |
| `[auth] elevation` | `crates/daemon/src/config.rs` | `"deny"` (default since ADR 2026-12-03; was `"allow"` when this spec was written) | `"allow"` / `"deny"`, ASCII case-insensitive; **any other value is a hard config error**, never a silent default, so a typo can neither fail open nor surprise-fail closed |
| `PresenceSwitch::runtime_dir` | `crates/daemon/src/presence/switch.rs` | `None` from `new` | `None` ⇒ the lost-mode clause is not evaluated (test harnesses read nothing outside their tempdir) |

## 4. Error taxonomy

| Condition | Daemon verdict | `ReasonClass` | PAM result | Counts an attempt? | Wakes the camera? |
|---|---|---|---|---|---|
| Lost mode armed (`Auth`) | `Unavailable` | `PolicyRefused` | `PAM_IGNORE` | no | no |
| `[auth] elevation = "deny"` and the canonical service elevates | `Unavailable` | `PolicyRefused` | `PAM_IGNORE` | no | no |
| Target account's password locked (`!` / `*`) | `Unavailable` | `PolicyRefused` | `PAM_IGNORE` | no | no |
| Password lock `Undeterminable` | unchanged (request proceeds) | — | — | as before | as before |
| `LostMode` request, peer uid ≠ declared uid | `ProtocolError` | `UidMismatch` | n/a (not a PAM caller) | no | no |
| `LostMode` request, latch create fails | `Unavailable` | `InternalError` | n/a | no | no |
| `LostMode` request accepted | `Allow` | `FaceMatch` → see note | n/a | no | no |
| Kill-switch flag unstat-able in PAM | n/a — PAM returns `PAM_IGNORE` before any socket activity | — | `PAM_IGNORE` | no | no |

Note on the `LostMode` response: the request reuses the existing `Response` type, so `Verdict::Allow`
means "the latch is armed" and carries `ReasonClass::PolicyRefused` to make clear in the daemon log
that this is a policy action, never a biometric one. The response is never produced for
`RequestKind::Auth`, and `Response::is_allow` is only ever consulted by the PAM client, which never
sends `LostMode`. A dedicated `LostModeResponse` type was rejected: it would add a third bounded
response schema, a second encoder and a fuzz target for one boolean.

**Why `Undeterminable` does not refuse on the `Auth` path.** The presence guard fails closed because
it unlocks a session with no human in the loop. The `Auth` path is different in two ways: a refusal
there is not a safe no-op but a feature regression (the face path simply stops working), and the
set of accounts with no `/etc/shadow` line is large and legitimate — every NSS-only directory account
and every `systemd-homed` user. Reaching `Undeterminable` also requires root-level manipulation of
`/etc/shadow` or a directory backend; a user whose own password an administrator locked cannot make
their own shadow line disappear or duplicate. The residual is therefore: on a host whose accounts
live only in LDAP/SSSD, a `passwd -l` equivalent in the directory is not honoured by the face path.
That is recorded as a residual risk and a follow-up, not silently fixed by over-refusing.

## 5. Latency budget

The auth path gains three checks before the camera wake and before the attempt reservation:

| Step | Cost | Worst case |
|---|---|---|
| 6e lost mode | one `symlink_metadata` on `/run/soos/lost-mode` | sub-millisecond (tmpfs) |
| 6f elevation policy | two `str` comparisons over tables of 3 and 4 entries | nanoseconds, no allocation |
| 8b''' password lock, template bound (`account = Some`) | one bounded read of `/etc/shadow` (`MAX_SHADOW_BYTES`) on the blocking pool | a few hundred microseconds; **no** account lookup |
| 8b''' password lock, template unbound (`account = None`) | one `getpwuid_r` under `ACCOUNT_LOOKUP_TIMEOUT_MS` + the shadow read | 250 ms, and only for templates enrolled before GitHub #499 |

Budget arithmetic is unchanged for every template enrolled since #499: PAM `timeout_ms` (default
1000 ms) ≥ `DECISION_BUDGET_MS` (900 ms) + camera wake + IPC margin, and the three new steps add no
account lookup. For a legacy unbound template the worst case adds one 250 ms lookup, which is the
same bound the request would already have paid at step 8b' had the template been bound; it runs
before the reservation, so a timeout costs no attempt. The shadow read is on the blocking pool, so
it never blocks the reactor.

## 6. Why lost mode cannot be abused as a local denial of service

Threat: any process of the owner (member of group `soos`, able to open the socket) sends
`RequestKind::LostMode` and disables face authentication and presence unlock.

1. **It only removes convenience, never access.** With the latch armed, every path falls back to
   the password: `pam_soos.so` gets `PAM_IGNORE` and `pam_unix` prompts, and presence leaves the
   session locked for its owner to unlock by hand. The worst outcome is the pre-soos baseline.
   There is no state in which the owner is locked out of their own account.
2. **The same actor already has stronger denials.** Code running as the owner can exhaust the
   per-UID rate limit (40 attempts / 60 s, `RateLimitConfig::DEFAULT_MAX_ATTEMPTS`) in a loop, and
   can write `/etc/soos/presence.disable` if it ever reaches root. The marginal capability is nil.
3. **Clearing requires root.** `/run/soos` is `0750 root:soos`: group members traverse and read but
   cannot unlink. The owner clears the latch with `soos-admin lost-mode clear` (which demands root)
   or by rebooting.
4. **The thief cannot clear it.** On a stolen, locked machine the attacker has no code execution as
   the owner and no password, so neither the admin command nor a socket request is available to
   them. Rebooting clears the latch but also destroys the locked session, and face never answers an
   initial login (ADR 2026-09-30), so the reboot leaves them at a password prompt.
5. **Arming is audited and idempotent.** A transition to armed logs one `warn` line with the peer
   UID and the declared UID; `AlreadyArmed` logs nothing, so a request loop cannot spam the journal
   and a single `create` syscall per request is the entire cost.

## 7. Invariants touched

- ARCHITECTURE §2 invariant 1 (`PAM_SUCCESS` only on a fresh `Allow`): unchanged; three new paths
  produce `Unavailable`.
- ARCHITECTURE §2 invariant 3 (the daemon never trusts a payload identity): preserved. The password
  lock is keyed on the account name bound into the template and already proven to own `uid_hint`
  at step 8b', or on a `getpwuid_r` of the kernel-verified `uid_hint` — never on a payload string.
  The elevation policy reads `req.service`, which for a root PAM host is `PAM_SERVICE` and cannot
  be chosen by an unprivileged caller; the policy is additive (it only ever refuses), so a peer that
  *could* lie about its service can only refuse itself.

  Spelled out, because it is the load-bearing trust argument of #512: the only way to obtain root
  through face `sudo` is through the real `sudo`, which is setuid-root, is therefore a **root peer**,
  and whose `PAM_SERVICE` libpam sets from the stack file name (`sudo`, or `sudo-i` on
  Debian/Ubuntu/Fedora) — the unprivileged process that invoked it cannot choose that string. An
  unprivileged peer connecting to the socket directly may name any service it likes, but it can only
  ever authenticate itself for its own UID, and naming an elevation service merely gets it refused.
  The one way an operator can defeat the policy is by writing an explicit `service=<name>` module
  argument on the elevation stack line, which overrides `PAM_SERVICE`
  (`crates/pam/src/config.rs`, `service_from_args`); that needs root, and it is called out in
  `Docs/PAM_MODULE.md` §7 next to the policy so that nobody configures it by accident.
- ARCHITECTURE §2 invariant 5 (every error degrades to password fallback): preserved; new refusals
  are `Unavailable`.
- ARCHITECTURE §2 invariant 6 (presence preconditions): extended with the lost-mode latch.
- ADR 2026-09-30 "Local Session Binding" accepted residual: amended, see §8.
- ADR 2026-10-02 "Presence Auto-Unlock" accepted risk (d): amended with the second-factor statement
  of #518 and the lost-mode latch.
- `tests/invariants` `presence_unlock_contract`, `protocol_codec_contract`, `pam_hygiene_contract`
  and the new `face_service_scope_contract` must agree on the enum discriminants and on the
  fail-closed rule being present in all three crates.

## 8. Documentation drift and ADR amendments

1. **`AI/DECISIONS.md`, ADR 2026-09-30 "Local Session Binding for Facial `Auth`" — amendment
   (2026-12-02, security review 2026-11-10 batch 9, GitHub #486/#512/#560/#579).** Records: the
   per-service face policy now exists in the daemon (`[auth] elevation`, default `Allow` when this spec was
   written, `Deny` since ADR 2026-12-03); the disable-flag family rule; the password-lock refusal; and that
   the "equivalent to the password case" rationale is understated because the password case
   requires the user to start the elevation.
2. **`AI/DECISIONS.md`, ADR 2026-10-02 "Presence Auto-Unlock Through logind" — amendment.** Extends
   accepted risk (d) to say explicitly that presence runs **none** of the locker's auth modules, a
   configured second factor (`pam_u2f`, `pam_yubico`, `pam_oath`, smartcard modules) included, and
   records the lost-mode latch as a new stop condition next to `disabled` and `presence.disable`.
3. **New ADR line (2026-12-02) "Lost Mode Latch in the Daemon Runtime Directory"**: the latch lives
   in `/run/soos`, not `/etc/soos` (caveat `G302-05`); armed by root or by the owner's own UID over
   IPC; cleared only by root or a reboot; additive only.
4. **`Docs/PAM_MODULE.md` §7**: the flag probe is fail closed; the alias family rule; the alias
   names next to every mention of `<service>.disable`.
5. **`Docs/DAEMON.md` §3**: the three new `Auth` steps and the `LostMode` row in the
   authorization table; §1 gains `[auth]`; §6 step 1 gains the lost-mode latch.
6. **`Docs/IPC_PROTOCOL.md`**: `RequestKind::LostMode`, `ReasonClass::PolicyRefused`, and the
   compatibility statement (no field added, so codec v1 bytes are unchanged for existing messages).
   Two rows are **mandatory**, not optional: `tests/invariants/src/protocol_codec_contract.rs`
   `test_ipc_protocol_doc_wire_indices_match_code` walks every variant of `RequestKind`, `EventKind`,
   `Verdict` and `ReasonClass` and asserts the doc contains the literal row
   `` | `<Enum>::<Variant>` | <index> | ``, and
   `test_ipc_protocol_doc_enum_references_resolve` checks the reverse direction. By the
   `lock_state_contract` precedent `Docs/DAEMON.md` §3 also needs a
   `` | `RequestKind::LostMode` | `` authorization row. `crates/protocol/tests/wire_exclusivity_tests.rs`
   has a `prop_oneof!` over request kinds (already non-exhaustive: it omits `LockState`), so it is
   extended but not required to be exhaustive.
7. **`crates/gui/src/onboarding.rs`**: the presence text gains one sentence stating that presence
   does not run the locker's PAM stack, so a second factor required there is not asked for (#518).
8. **`AI/ARCHITECTURE.md`** invariant 6 gains the lost-mode clause; the threat-model bullet "The
   owner present but not consenting" gains the pointer to `[auth] elevation`.

## 9. Deliberately out of scope, with reasons

| Item | Reason |
|---|---|
| `crates/remote` companion route `POST /api/lost-mode` | **Measured blast radius, deliberately split out.** The companion has no generic daemon client: `crates/remote/src/camera_ipc.rs` hard-wires `RequestKind::PreviewFrame` into `attempt`, `exchange_on`, `decode_reply`, `exchange` and the `PreviewSource` trait, and every other consumer in the workspace (`crates/lockstatus/src/client.rs`, `crates/admin-cli/src/status.rs`) rolls its own exchange, so a second kind means a second client. On top of that the action needs a new `ChallengePurpose` variant with its own `pool_of` arms and bounds (`crates/remote/src/challenge.rs`), an options route *and* an action route, an `ACTION_LOST_MODE` CSRF value, an `accepts_body` entry, a front-end button, handler and `PASSKEY_PROMPTS` entry in `crates/remote/assets/`, and updates to the pinned contracts `remote_passkey_visibility_contract` (the prompts table), `remote_direct_biometric_contract` (the `is_funnel_public` list and the verbatim `issue_options` signature) and the `routes_tests` route tables. Two companion pull requests (#665, #666) are in flight on this crate. Designing a remote arming ceremony that cannot be abused as a denial of service against the owner is its own unit of work with its own ADR, so it ships separately; the daemon-side latch it will call lands here, complete and enforced. #570 therefore stays open. |
| A second-factor deny-list in the presence account guard (#518 behaviour) | Name-based deny-list that over-refuses (it also fires for a host using U2F only for `sudo`), and it reverses owner answer Q3. Documentation lands; behaviour waits for the ruling. |
| A presence "absence seen" arm or per-user presence opt-in (#516) | Directly reverses accepted risks (a) and (c). The verifier also warns that a zero-face capture in darkness arms it trivially, so the mechanism needs its own design. |
| An `intent` field in the `Request` struct | No producer exists. A seat-side confirmation (locker or GUI) is the only trustworthy producer and does not exist yet; a PAM conversation prompt is answerable by the malware-controlled pty that owns the `sudo` session (review DIPC-04), so it would be security theatre. Adding a field now would change the codec-v1 byte layout of every request for a value nobody sets. The documented migration, when a producer lands, is to append `intent` last, exactly as `StatusResponse::memory_locked` was appended (`Docs/IPC_PROTOCOL.md`). |
| Wiring a Web Push alert on face-approved elevations | `crates/remote/src/journal.rs` classifies journal lines through three prefix-anchored grammars behind a trust allow-list; a fourth grammar for a `soos-daemon` line needs its own ADR and trust rule, and two companion PRs are in flight. The daemon emits the stable `warn` audit line this batch; the alert is the follow-up. |
| Moving `pam_soos.so` out of the shared `system-auth` stack into per-service files | Breaks lock screens that include `system-auth` (`swaylock`, `hyprlock`) and the package backup/rollback logic (DIPC-04 verifier note). The daemon-side policy achieves the same scoping without touching installed stacks. |

## 10. Test hooks for the tester

Injectable seams (every one of them already exists or is added by this spec):

- `PamConfig { flag_dir, service, disable_file }` — build a config over a `tempfile::TempDir`;
  `flag_present` is also directly testable with a path.
- Real filesystem fixtures required by the batch brief for #559 (no mocking): a dangling symlink
  named `disabled`; a symlink loop; `flag_dir` that is a regular file (`ENOTDIR`); a directory with
  mode `0o000` so the stat of a child fails `EACCES` (skip when running as root, where `EACCES`
  cannot be produced); a symlink to a directory; and a TOCTOU case where the entry is replaced
  between two `is_disabled()` calls, asserting each call re-evaluates.
- `SystemAccountGuard::with_shadow(path)` — tempdir shadow fixtures for `password_lock`.
- `PasswordLockFn` and `AccountNameFn` function pointers — `ConnectionDispatcher::with_password_lock_fn`
  and the existing `with_account_name_fn`.
- `PresenceSwitch::with_runtime_dir(tempdir)` — lost-mode latch over a tempdir.
- `LostMode::new(tempdir)` — `is_engaged` / `arm` without `/run`.
- `authorize_lost_mode(peer_uid, requested_uid)` — pure, exhaustively testable.
- `canonical_service` / `is_elevation_service` — pure; proptest that no non-alias input is
  rewritten and that classification is invariant under aliasing.
- `ConnectionDispatcher::with_lost_mode(...)` and the existing dispatcher test harness in
  `crates/daemon/tests/common/mod.rs` for the Step 6e / 6f / 8b''' refusals.

Spy points: the daemon `warn` audit line for an armed latch and for a face-approved elevation
(assert through the tracing capture harness already used by `presence_logging_tests.rs`).

## 11. Acceptance mapping

| Finding | Acceptance | Mechanism in this spec |
|---|---|---|
| #559 | a dangling symlink, an `ENOTDIR` flag dir and an `EACCES` parent all disable face | §2.3 `flag_present` in `PamConfig::is_disabled` and in `admin-cli` `module_disabled` |
| #560 | only `sudo.disable` present ⇒ service `sudo-i` disabled; only `su.disable` ⇒ `su-l` disabled | §2.1 alias table + §2.3 `service_flag_names` |
| #579 | a `!`-prefixed shadow entry makes an otherwise-`Allow` `Auth` answer non-`Allow` | §2.4 + dispatcher step 8b''' |
| #570 | an authorized `LostMode` request makes `PresenceSwitch::is_engaged()` true and the next `Auth` non-`Allow`; only root clears it | §2.5 + dispatcher step 6e + `soos-admin lost-mode`. **Partial**: the daemon latch, both enforcement points, the authorization rule, root-only clearing and the CLI ship; the companion `POST /api/lost-mode` that arms it from the phone does not (§9). #570 is not closed. |
| #512 | with `[auth] elevation = "deny"`, an `Auth` with service `sudo` **and** with service `sudo-i` is refused in the daemon; with the default the behaviour is byte-identical to today | §2.1 + §2.6 + dispatcher step 6f |
| #516 | not delivered | §0, §9 — owner ruling required |
| #518 | the downgrade is documented in the ADR, `Docs/DAEMON.md` and the GUI presence text | §8.2, §8.7 |

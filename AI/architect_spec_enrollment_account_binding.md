# Architect Spec — GitHub #488: Bind Templates and Enrollment Targets to the Account

- **Batch**: security review 2026-11-10, remediation batch 11 (GitHub #488, tracking #477)
- **Branch**: `fix/enrollment-account-binding` (GitHub-only review findings: not registered in
  `BRANCH_TO_ISSUE`, the PR carries the `Closes` lines)
- **Findings**: #499 `BSTO-01`, #547 `GUI-01`, #524 `ENRL-01`, #500 `BSTO-02`, #551 `GUI-06`,
  #620 `SETA-02`
- **Attack chain**: CH-LOCAL-06 (a face bound to someone else's account authenticates as that
  account, then root through face `sudo`)

## Scope & Blast Radius

| Crate / file | Change | Consumers |
|---|---|---|
| `crates/biometric-store/src/template.rs` | optional account name in the template (inside the AEAD payload), validation, pure `classify_account_binding` | daemon, enrollment-cli, gui, tests (constructors unchanged) |
| `crates/biometric-store/src/store.rs` | `get_template_account` (metadata-style read, no embedding kept) | enrollment-cli `list` |
| `crates/daemon/src/account_binding.rs` (new) | account lookup type, system lookup, bounded async check | dispatcher |
| `crates/daemon/src/dispatcher.rs` | step 8b': a bound template whose account no longer owns the UID is answered `Unavailable` before the reservation and the camera | — |
| `crates/daemon/src/presence/worker.rs` | `select`: a bound template whose account differs from the logind session user is dropped (`AccountRefused`) | — |
| `crates/enrollment-cli/src/{service,error,audit,main}.rs` | bind the account at enroll/import, refuse an account-less UID in production, mock templates under a reserved model id that never replace a real template, `list` account warnings, value-free journal audit record per template write | gui (Polkit import goes through `soos-enroll import`) |
| `crates/gui/src/enrollment_target.rs` (new), `state.rs`, `app.rs`, `app/capture.rs` | username is the only target input, resolved at Save, UID shown read-only, no implicit root default, confirmation before replacing a listed template, account bound in the direct store path, audit record in the system store path | — |
| `crates/gui/src/store_mode.rs` | `--dev-store` refused when it is, contains or lies inside the system key or template directory | — |
| `scripts/setup.sh` | enrollment of an account other than the user of this session needs `--enroll-other-user` | `tests/invariants/src/setup_contract.rs` |

## Types & Signatures

### `soos-biometric-store`

```rust
/// Upper bound of a recorded account name, in bytes.
pub const MAX_ACCOUNT_NAME_LEN: usize = 256;

pub struct BiometricTemplate {
    /* existing fields unchanged */
    /// Account name the template was enrolled for (`None`: template written before the
    /// account binding, GitHub #499). Stored inside the AEAD-authenticated payload.
    pub account: Option<String>,
}
impl BiometricTemplate {
    pub fn new(/* unchanged */) -> Result<Self, BiometricStoreError>; // account = None
    pub fn with_account(self, name: impl Into<String>) -> Result<Self, BiometricStoreError>;
}
pub fn validate_account_name(name: &str) -> Result<(), BiometricStoreError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountBinding { Bound, Unbound, Mismatch, NoAccount }
impl AccountBinding { pub fn is_usable(self) -> bool /* Bound | Unbound */ }
pub fn classify_account_binding(recorded: Option<&str>, current: Option<&str>) -> AccountBinding;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateAccount { pub uid: u32, pub account: Option<String> }
impl BiometricStore {
    pub fn get_template_account(&self, uid: u32) -> Result<Option<TemplateAccount>, BiometricStoreError>;
}
```

- Bound: account name non-empty, at most `MAX_ACCOUNT_NAME_LEN` bytes, no ASCII control
  character, no `:` (passwd field separator) and no `/`. Violations: `InvalidMetadata`; a stored
  template with an invalid name is refused at read (`from_cbor`, `get_template_account`).
- Wire: `TemplateWire.account` is `#[serde(default, skip_serializing_if = "Option::is_none")]`:
  a template without an account serializes to exactly the previous bytes, a template written
  before this change reads back with `account == None`. `MetadataWire` ignores the field
  (`TemplateMetadata` is unchanged).
- AAD unchanged (`template_aad(uid)`): the account name is inside the AEAD-authenticated
  plaintext, so it cannot be changed without the key. No envelope format change, no migration
  of the AAD.
- `classify_account_binding`: `recorded == None` → `Unbound` (whatever `current`);
  `recorded == Some(_)`, `current == None` → `NoAccount`; equal → `Bound`; else `Mismatch`.
  The comparison is exact (byte equality, no case folding, no trimming).

### `soos-daemon`

```rust
// crates/daemon/src/account_binding.rs
pub type AccountNameFn = fn(u32) -> Result<Option<String>, String>;
pub const ACCOUNT_LOOKUP_TIMEOUT_MS: u64 = 250;
pub fn system_account_name(uid: u32) -> Result<Option<String>, String>; // getpwuid_r via nix
pub async fn check_template_account(recorded: Option<&str>, uid: u32, lookup: AccountNameFn) -> AccountBinding;
// ConnectionDispatcher
pub fn with_account_name_fn(self, lookup: AccountNameFn) -> Self; // default system_account_name
```

- `check_template_account`: `recorded == None` returns `Unbound` **without calling** the lookup
  (legacy templates keep their behaviour; `soos-enroll list` flags them). Otherwise the lookup
  runs on the blocking pool under `ACCOUNT_LOOKUP_TIMEOUT_MS`; a lookup error, a timeout or a
  join error is `NoAccount` (fail closed).
- Dispatcher step 8b' (after the model binding 8b, before the attempt reservation 8c and the
  camera wake): `Mismatch` / `NoAccount` → `Verdict::Unavailable`, `ReasonClass::InternalError`,
  a value-free `warn!` (UID only, no account names), no attempt recorded, no capture.
- Presence `select`: a template with `account == Some(name)` and `name != user_name` (logind
  session user) is dropped with `SkipReason::AccountRefused`. No passwd lookup in presence: the
  logind name is the session owner.

### `soos-enrollment-cli`

```rust
pub const MOCK_EMBEDDING_MODEL_ID: &str = "soos_mock_embedding";
pub type AccountLookupFn = fn(u32) -> Result<Option<String>, String>;
pub fn system_account_name(uid: u32) -> Result<Option<String>, String>;
impl EnrollmentService {
    pub fn with_account_lookup(self, lookup: AccountLookupFn) -> Self;
    pub fn with_required_account(self, required: bool) -> Self;   // production builders: !mock
    pub fn with_mock_backends(self, mock: bool) -> Self;          // production builder: cli.mock
    pub fn with_audit_sink(self, sink: AuditSink) -> Self;        // production builders: AuditSink::system()
    pub fn list_account_bindings(&self) -> Result<Vec<TemplateAccountStatus>, EnrollmentCliError>;
}
pub struct TemplateAccountStatus { pub uid: u32, pub binding: AccountBinding }
pub fn format_account_warnings(statuses: &[TemplateAccountStatus]) -> Vec<String>;
// errors
EnrollmentCliError::AccountNotFound(u32)
EnrollmentCliError::MockWouldReplaceTemplate(u32)
// crates/enrollment-cli/src/audit.rs
pub enum TemplateAuditOp { Enroll, Import, Delete }
pub struct TemplateAuditRecord { pub op, pub uid: u32, pub account: Option<String>,
    pub replaced: bool, pub invoker_uid: Option<u32>, pub tool: &'static str }
pub const TEMPLATE_AUDIT_MESSAGE_ID: &str; // 32 lowercase hex digits, fixed
pub enum AuditSink { Disabled, Socket(PathBuf) }
impl AuditSink { pub fn system() -> Self /* /run/systemd/journal/socket */ }
pub fn format_journal_record(record: &TemplateAuditRecord) -> String;
pub fn emit(sink: &AuditSink, record: &TemplateAuditRecord); // best effort, never fails the write
pub fn invoker_uid_from_env(sudo_uid: Option<&str>, pkexec_uid: Option<&str>) -> Option<u32>;
```

- Enroll and import resolve the account of the target UID with the lookup. Found → the template
  is bound (`with_account`). Not found → `AccountNotFound(uid)` when the account is required
  (production, non-mock builders), otherwise an unbound template (library constructors used by
  tests and by `--mock`). A lookup error is `AccountNotFound` when required.
- `--mock` (production builder, `with_mock_backends(true)`): the template records
  `MOCK_EMBEDDING_MODEL_ID` whatever `--model-id` says; the daemon refuses it as a foreign model
  (it never authenticates anyone); `enroll` refuses to replace an existing template whose model
  id is not `MOCK_EMBEDDING_MODEL_ID` (`MockWouldReplaceTemplate`, even with `--yes`);
  `verify` expects `MOCK_EMBEDDING_MODEL_ID`. The CI distro jobs that run
  `soos-enroll --mock enroll`/`verify` against the store of a disposable container keep working.
- Audit record (journal native protocol, one datagram, `KEY=value` lines): `MESSAGE`,
  `MESSAGE_ID`, `PRIORITY=5`, `SYSLOG_IDENTIFIER=soos-enroll` (or `soos-gui`),
  `SYSLOG_FACILITY=10` (authpriv), `SOOS_TEMPLATE_OP`, `SOOS_TEMPLATE_UID`,
  `SOOS_TEMPLATE_ACCOUNT` (only when bound), `SOOS_TEMPLATE_REPLACED`, `SOOS_INVOKER_UID` (only
  when known). Never an embedding value, a score or key material. Sent after a successful write
  (enroll, import, delete that removed a file). A missing socket or a send error is ignored.
- `list`: `soos-enroll list` prints one line per template whose binding is `Mismatch` or
  `NoAccount` (`[WARN] UID n: ... delete it with soos-enroll delete --uid n`) or `Unbound`
  (`[INFO] UID n: ... re-enroll to bind it`) on standard error, for both output formats; the
  JSON document is unchanged.

### `soos-gui`

```rust
// crates/gui/src/enrollment_target.rs
pub struct EnrollmentTarget { pub uid: u32, pub username: String }
pub enum EnrollmentTargetError { EmptyUsername, UnknownAccount(String), Lookup(String) }
pub fn resolve_enrollment_target(field: &str, lookup: &dyn Fn(&str) -> Result<Option<u32>, String>)
    -> Result<EnrollmentTarget, EnrollmentTargetError>;
pub fn default_enrollment_username(real_uid: u32, sudo_uid: Option<&str>, pkexec_uid: Option<&str>,
    name_of: &dyn Fn(u32) -> Option<String>) -> String;
pub fn replacement_needs_confirmation(target_uid: u32, enrolled: &[u32], confirmed: Option<u32>) -> bool;
pub fn system_uid_of(name: &str) -> Result<Option<u32>, String>;
// crates/gui/src/store_mode.rs
GuiStoreError::DevStoreOverlapsSystemStore(PathBuf)
```

- The trimmed username field is the only input; it is resolved with `getpwnam_r` at Save (and,
  for the read-only `name (UID n)` line, cached until the field changes). Empty → refused;
  unknown → refused; the UID is never typed.
- Default field: `resolve_default_target_uid(getuid, SUDO_UID, PKEXEC_UID)` (the CLI rule of
  GitHub #184) mapped to its name; when it refuses (root without an invoker) the field is
  empty: root is never an implicit target. Typing `root` explicitly is allowed (same rule as
  `soos-enroll --username root`).
- Save when the resolved UID is in the listed profiles and the replacement was not confirmed
  for that UID: nothing is written; a warning banner names the account and a "Replace" button
  confirms (the confirmation is cleared when the field changes).
- Direct (System/Developer) path: the template is bound to the resolved name. Polkit path:
  `import_helper_args(uid)` is unchanged (`--uid <resolved> --file - --yes`); the privileged
  `soos-enroll import` binds the name itself.
- `resolve_gui_store` with `--dev-store DIR`: the canonical path of `DIR` (longest existing
  prefix canonicalized, remaining components appended) is compared with the canonical system
  key directory and template directory; equal, containing, or contained → refused with
  `DevStoreOverlapsSystemStore` before any directory is created or key opened. Existing
  directories are also compared by device and inode (bind mounts).

### `scripts/setup.sh`

- New option `--enroll-other-user`. Session user: `id -un` in the user half; the invoking user
  (`SUDO_USER`, `DOAS_USER`, `PKEXEC_UID`) in a root start and in `--system-phase`.
- When the target differs from the session user and the option is absent: enrollment is
  skipped with `[SKIP] enrollment: <target> is not the user of this session - ...` and the
  command; the plan line says the same. With the option, enrollment runs and the info line
  names who must be in front of the camera. The option is forwarded to `--system-phase`.

## Constants & Config

| Name | Location | Value | Sentinels |
|---|---|---|---|
| `MAX_ACCOUNT_NAME_LEN` | `crates/biometric-store/src/template.rs` | 256 bytes | empty refused |
| `ACCOUNT_LOOKUP_TIMEOUT_MS` | `crates/daemon/src/account_binding.rs` | 250 ms | timeout = `NoAccount` |
| `MOCK_EMBEDDING_MODEL_ID` | `crates/enrollment-cli/src/service.rs` | `soos_mock_embedding` | never loaded by the daemon |
| `TEMPLATE_AUDIT_MESSAGE_ID` | `crates/enrollment-cli/src/audit.rs` | fixed 128-bit hex id | — |
| `JOURNAL_SOCKET_PATH` | `crates/enrollment-cli/src/audit.rs` | `/run/systemd/journal/socket` | absent = record dropped |

## Error Taxonomy

| Condition | Result |
|---|---|
| Bound template, UID now owned by another name | daemon `Unavailable`/`InternalError` → `PAM_IGNORE` (password fallback); presence skip `AccountRefused` |
| Bound template, UID without account / lookup error / timeout | same as above (fail closed) |
| Unbound (legacy) template | unchanged behaviour; `list` prints `[INFO]` |
| enroll/import of a UID without account (production) | `AccountNotFound`, nothing written |
| `--mock enroll` over a real template | `MockWouldReplaceTemplate`, nothing written |
| `--dev-store` overlapping the system store | `DevStoreOverlapsSystemStore`, exit before any store is opened |
| audit socket missing or send error | ignored (the write already succeeded) |

## Latency Budget

The daemon adds at most one `getpwuid_r` per `Auth` request with a **bound** template, on the
blocking pool, capped at `ACCOUNT_LOOKUP_TIMEOUT_MS` (250 ms), before the camera wake. The PAM
deadline is unchanged (clamped `timeout_ms`, default 1000 ms); the daemon request deadline
(`RequestDeadline`) still bounds the whole request, and a lookup timeout fails closed. Local
`files` NSS lookups take well under 1 ms.

## Invariants Touched

- Fail closed: every new refusal is `Unavailable` (never `Allow`); PAM maps it to `PAM_IGNORE`.
- No sensitive data in logs: the daemon warning carries the UID only; the audit record carries
  UID, account name, operation and flags, never an embedding, a score, a frame or a key.
- `#![forbid(unsafe_code)]` in every touched business crate (journal send is safe std
  `UnixDatagram`).
- Root is never an implicit enrollment target (GitHub #184 rule extended to the GUI).
- `--mock` templates never reach PAM as an authenticator (GitHub #314 invariant extended to
  the CLI).

## Test Hooks for Tester

- `classify_account_binding`, `validate_account_name`, `BiometricTemplate::with_account`,
  CBOR round trip and legacy bytes, `get_template_account`.
- `ConnectionDispatcher::with_account_name_fn` (fn pointer), dispatcher `Auth` round trip.
- Presence: `PresenceWorker` fixtures already inject logind snapshots with a `user_name`.
- `EnrollmentService::{with_account_lookup, with_required_account, with_mock_backends,
  with_audit_sink}`; `AuditSink::Socket(<tempdir socket>)` read back with a bound
  `UnixDatagram`.
- GUI pure helpers in `enrollment_target.rs`; `resolve_gui_store` with temp directories.
- Setup harness: `id -un` and `getent` stubs extended with a second account (`bob`).

## Documentation Drift / ADR

- New ADR "Templates Bound to the Account Name; Explicit Enrollment Targets" in
  `AI/DECISIONS.md` (account name in the payload, legacy templates accepted and flagged, no
  home-inode or shadow marker per caveat `G202-04`, same-name re-creation residual, mock model
  id, audit record, setup opt-in).
- `Docs/BIOMETRIC_STORE_CRATE.md`, `Docs/DAEMON.md`, `Docs/ENROLLMENT_CLI.md`,
  `Docs/GUI_APPLICATION.md`, `Docs/PACKAGING_AND_PROVISIONING.md`.

## Findings Disposition

| Finding | Disposition |
|---|---|
| #499 BSTO-01 | fixed (binding, daemon and presence check, enrollment refusal, list flags); residual: same name + same UID re-creation, legacy templates until re-enrolled (ADR) |
| #547 GUI-01 | fixed |
| #524 ENRL-01 | fixed by the mock model id and the no-replacement rule; the clap `requires` variant is not used because the CI distro jobs run `--mock` against a disposable system store (ADR) |
| #500 BSTO-02 | hardening done (journal audit record); the root attacker stays out of scope (accepted residual, `AI/ARCHITECTURE.md` threat actors) |
| #551 GUI-06 | fixed |
| #620 SETA-02 | fixed (`--enroll-other-user`) |

# Plan Evaluation Report
- **Date**: 2026-12-02
- **Issue**: GitHub #486 "fix(daemon): scope face authentication by PAM service and add an intent
  signal" (batch 9 of the 2026-11-10 security review; sub-issues #512, #516, #518, #559, #560,
  #570, #579; tracking issue #477)
- **Branch**: `fix/face-service-scope-v2`
- **Base commit**: `5db968c` (origin/main)
- **Spec evaluated**: `AI/architect_spec_face_service_scope.md` (salvaged from a prior run at
  `37e1ddf`, re-verified below against `5db968c`)

## 1. Coverage Matrix

| Finding | Acceptance | Spec element | Status |
|---|---|---|---|
| #559 PAM-02 | dangling symlink / `ENOTDIR` / `EACCES` all disable face | §2.3 `flag_present`, propagated into `PamConfig::is_disabled` and `admin-cli::module_disabled` | Mapped |
| #560 PAM-03 | `sudo.disable` present ⇒ `sudo-i` disabled (and `su-l`/`su`) | §2.1 alias table + §2.3 `service_flag_names` / `module_flag_names` | Mapped |
| #579 PSTKB-01 | locked shadow password makes an otherwise-Allow `Auth` non-Allow | §2.4 `password_lock` + dispatcher new step | Mapped |
| #570 PPHY-02 | armed `LostMode` request stops `Auth` and presence; only root clears | §2.5 `LostMode` + dispatcher step + `soos-admin lost-mode`; **explicitly partial** (companion arming route out of scope, §9) | Mapped, partial, correctly left open |
| #512 DIPC-04 | `[auth] elevation = deny` refuses `sudo`/`sudo-i`/etc.; default unchanged | §2.1 + §2.6 + dispatcher step | Mapped, mechanism-only per owner-decision boundary |
| #516 DPRS-02 | — | §0/§9, deferred with reason | Correctly deferred, not silently dropped |
| #518 DPRSC-01 | documentation only | §8.2, §8.7 | Mapped, behaviour correctly deferred |

No acceptance line is unmapped. The scope boundary in §0 is consistent with the issue brief's
"Owner decision needed first" caveat and with the task instruction that the owner has not ruled.

## 2. Facts Verified Against Code (base `5db968c`)

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| `RequestKind` has 4 variants, 0..=3, `LostMode` free at 4 | `crates/protocol/src/types.rs:59-69` | `Auth=0, Status=1, PreviewFrame=2, LockState=3` | Match |
| `ReasonClass` has 13 variants, 0..=12, `PolicyRefused` free at 13 | `crates/protocol/src/types.rs:187-214` | confirmed up to `InternalError=12` | Match |
| `PamConfig::is_disabled` uses `.exists()` (fail-open bug) | `crates/pam/src/config.rs:114-146` | confirmed: `disabled`, `disable_file`, `gdm.disable`, `<service>.disable` all via `.exists()` | Match — PAM-02 confirmed live |
| `admin-cli::module_disabled` uses `.exists()` | `crates/admin-cli/src/gdm.rs:118-123` | confirmed | Match — same bug, second site |
| `PresenceSwitch::is_engaged` is already the fail-closed reference (`symlink_metadata` + `ErrorKind::NotFound`) | `crates/daemon/src/presence/switch.rs:29-38` | confirmed verbatim | Match |
| `SystemAccountGuard` has `find_shadow_entry`/`ShadowEntry{password_locked}` and `with_shadow` already | `crates/daemon/src/presence/account.rs:198,537-573,696` | confirmed; `password_lock` can reuse `read_source`+`find_shadow_entry` without new parsing code | Match, cheaper than the spec implies (no new shadow parser needed) |
| 31 occurrences / 21 files of `service: "sudo"` under `crates/daemon/tests/` | `grep -rn 'service: *"sudo"' crates/daemon/tests/` | **30** occurrences across **21** files | **Minor mismatch** — file count matches, occurrence count is 30 not 31. Immaterial to the design (blast radius is still "every one of 21 files"); correct the number in the PR body, not a design defect. |
| Dispatcher step numbering 6/6b/6c/6d/7/8/8a/8b/8b'/8c/8d exists as described | `crates/daemon/src/dispatcher.rs:966-1283` | confirmed, **plus an existing, spec-unlisted step "8b'': camera-trust suspension"** at `dispatcher.rs:1223-1249` | **Mismatch** — the spec's label "8b''" for the new password-lock check collides with an already-existing step also called "8b''" (GitHub #491 camera-change suspension). Must rename the new step (e.g. "8b'''") to avoid two differently-meaning steps sharing one label in comments/docs. |
| `[presence]` config section shape (`PresenceConfigFile`, `DaemonConfigFile`, `validate()` called once at the end of `from_toml_str` chain) | `crates/daemon/src/config.rs:279-345,506-531,578-end` | confirmed; strict-error precedent exists (`[pipeline] camera_device` NUL byte, `[dispatcher] enforce_active_session` combination) alongside a soft-warning precedent (`sensor_preference`) | Match — `[auth] elevation` should follow the **strict-error** precedent, not the soft-warning one, per spec §3's "any other value is a hard config error" |
| `PresenceSwitch::new` wired once in `main.rs` from `DEFAULT_KILL_SWITCH_DIR` | `crates/daemon/src/main.rs:248`, `presence/mod.rs:155` | confirmed | Match |
| `network_lock.rs` CLI shape (report/arm/clear, `may_modify_root` usability guard) exists as a precedent for `lost_mode.rs` | `crates/admin-cli/src/network_lock.rs` | confirmed structurally | Match |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Failure scenario: an unprivileged peer connects directly to the socket (not through real
  `sudo`) and sets `req.service = "sudo"` to probe the elevation policy.
- Result: PASS. §7 of the spec states the policy is additive-only (can only refuse, never grant),
  and `SO_PEERCRED` still governs `uid_hint`/session binding independently of `service`. The
  elevation check cannot be used to escalate; at worst a peer refuses itself.

### Pillar 2 — PAM deadline & concurrency
- Failure scenario: `flag_present` is called once per flag name (now up to 4 names with the
  alias clause, §2.3) inside the PAM `.so`, which must stay bounded and non-async.
- Result: PASS. `symlink_metadata` is a single bounded syscall per flag name, no network, no
  loop depending on attacker input; the existing budget arithmetic (§5 of the spec) is
  unaffected because this cost was already paid per flag before (just via `.exists()`, which is
  also a syscall).

### Pillar 3 — Panic safety & fail-closed
- Failure scenario: `/etc/soos` is a dangling symlink to a directory that itself 403s, or the
  flag directory's parent is `0000`.
- Result: PASS, provided the implementation is exactly `symlink_metadata` + "anything other than
  `NotFound` counts as present" with **no** `.unwrap()`/`.expect()` on the `Result`. This is the
  crux of PAM-02 and must be asserted by a real-filesystem test for each of: dangling symlink,
  symlink loop (`ELOOP`), `ENOTDIR` parent, `EACCES` parent (skipped under root), and a TOCTOU
  swap between two calls (no caching). The spec's own "Test hooks" section (§10) lists exactly
  these; good.

### Pillar 4 — Dependencies
- Failure scenario: `crates/protocol/src/service.rs` pulls in any I/O-capable dependency,
  violating protocol's zero-I/O contract, or `crates/admin-cli` gains a real dependency on
  `soos-pam` (not just `[dev-dependencies]`).
- Result: PASS as designed — §2.1 is pure `&str` logic, no new crate dependency; §2.5bis
  explicitly rejects promoting `soos-pam` to a real dependency and instead repeats the three-line
  rule, guarded by the invariant test. This is a reasonable, explicit trade-off (duplication over
  a dependency-graph violation).

### Pillar 5 — Data confidentiality
- Failure scenario: the new `syslog::log_info` diagnostic for an undeterminable flag probe (§2.3)
  logs a path under `/home` or an attacker-controlled value.
- Result: PASS. The diagnostic names only the flag file (a fixed, administrator-chosen path under
  `/etc/soos`) and the `io::ErrorKind`; no secret, no biometric data, no payload-controlled
  string. `password_lock` never copies the password hash, only classifies it (reuses
  `find_shadow_entry`, which already only returns a `bool`-shaped field).

### Pillar 6 — Test integrity
- Failure scenario: could a wrong implementation (e.g. `Path::exists()` instead of
  `symlink_metadata`, or a `>=` instead of `!=` on `ErrorKind`) still pass the proposed tests?
- Result: PASS, provided the tester (or the developer writing tests first) uses **real fixtures**
  per the task's testing note (dangling symlink, symlink loop, `ENOTDIR`, `EACCES`,
  symlink-to-directory, TOCTOU) rather than mocking `flag_present`'s return value — a test that
  only calls `flag_present` with an existing/absent path would NOT fail against the old
  `.exists()`-based bug, since both agree on those two cases. This is the one pillar requiring
  active vigilance during Phase 2; flagged as a MINOR process note, not a spec defect, because
  the spec's own §10 already names the exact fixtures required.
- No existing test is weakened or deleted. `crates/admin-cli/tests/gdm_flag_path_tests.rs`'s
  parity test is *extended*, not altered, per spec §2.5bis.

## 4. Findings

- **[MINOR]** The "31 occurrences" blast-radius figure in spec §0 is actually 30 (21 files
  confirmed). Correct the number in the PR body; no design change needed.
- **[MINOR]** The new password-lock dispatcher step cannot be labeled "8b''" as written in spec
  §1/§4/§5 — that label is already used by the existing camera-trust suspension step
  (`dispatcher.rs:1223`, GitHub #491). The implementation must use a fresh label (adopted here as
  "8b'''") placed after the existing 8b'' block and before 8c (attempt reservation), preserving
  the spec's ordering intent ("before the reservation, the camera wake and any capture").
- **[MINOR]** Spec §2.4 describes `password_lock` as needing a dedicated shadow parser; the
  existing `find_shadow_entry`/`ShadowEntry::password_locked` already does exactly this
  classification and can be reused directly, which is cheaper and lower-risk than restating the
  parsing logic. No test-contract change, just an implementation simplification, noted so the
  developer does not duplicate `SHADOW_FIELDS`/`MAX_SHADOW_LINES` parsing.

No CRITICAL or MAJOR finding. The three MINOR findings are corrections of detail, not of
direction; they do not change scope, trust boundaries, or the owner-decision boundary in §0.

## 5. Verdict

VALIDATION_VERDICT: APPROVED

Amendments required before Phase 2 (tracked as adopted, not re-litigated): rename the
password-lock dispatcher step to "8b'''", correct the occurrence count to 30 in PR prose, and
reuse `find_shadow_entry` rather than writing a parallel shadow parser.

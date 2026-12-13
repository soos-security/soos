# Plan Evaluation Report
- **Date**: 2026-12-13 (re-evaluation of revision 1)
- **Issue**: GitHub #743 follow-up — Part 6 "Bounded runtime-record retry" of `AI/architect_spec_intruder_alarm.md` (R6-1, R6-2), revision 1 (§6.10)
- **Branch**: `fix/lights-restore-retry-bound`
- **Base commit**: `ec461395` (spec commits `976c919c`, revision `1fd12516`)
- **Baseline**: `cargo test --locked -p soos-lights` passes on the base (exit 0).

## 1. Coverage Matrix
| Requirement / test | Spec element | Status |
|---|---|---|
| Walkthrough 411 auditor finding 3 (repeated saving writes from the pending retry) | R6-1 §6.1, §6.2 | Covered |
| C11 holds on the idle replays; C13 kept inside one attempt | §6.1, §6.2, §6.9 | Covered |
| Read-only back-off 5 s → 300 s; `RESTORE_MAX_AGE_S` unchanged | §6.2 `Pending.delay_ms`, §6.3, R6-T12 | Covered |
| Base copy shares the memory and keeps a spent entry whatever the device shows (F1) | §6.1, §6.2 `recover_base_copy`, R6-T15, R6-T16 | Covered |
| An attempt starts at a first `UPDATEMODE` send that returned `Ok` (F3) | §6.1, §6.2, R6-T17 | Covered (see N1) |
| 64-id bound, fail-safe saturation | §6.1, §6.2, R6-T10 | Covered |
| WARN texts, spam rules, what the user and the device show (F5, F6) | §6.2, §6.4, Docs R-9 | Covered |
| K8 (R6-2) evaluated at the replay check (F4) | §6.5, R6-T13, R6-T14 | Covered |
| No migration of existing tests | §6.7, §6.10 | Verified |
| Docs, ITA62/ITA63, ADR amendment, walkthrough 419 | §6.8 | Covered; ids free |

## 2. Facts Verified Against Code
| Fact cited by the revision | Code location | Actual value | Match |
|---|---|---|---|
| `restore_device` 358-432 | `lifecycle.rs` | 358-432 | Yes |
| `recover_base_copy` 766-846, drop branch 805-808 | `lifecycle.rs` | yes | Yes |
| K8 check at 1621; `auto_saves` at `driver.rs:93` | `lifecycle.rs:1621`, `driver.rs:93` | yes | Yes |
| `Connection::send` = one `write_bytes` of the packet | `sdk/transport.rs:356` | yes | Yes |
| Runtime record on `$XDG_RUNTIME_DIR` | `cli.rs:169` | yes | Yes |
| The fake server records a packet before it applies `close_on_update_mode` | `tests/common/fake_server.rs:307-314`, `:386-390` | `packets.push` first, then `take_close` closes | Yes (R6-T16 counts are observable) |
| `ignore_update_mode` ignores only `UPDATEMODE`; `UPDATELEDS` still applies | `fake_server.rs:370-385`, `:392` | yes | Yes (R6-T15 relies on the mode staying `Direct`) |
| Verification = identity + `active_mode` only | `lifecycle.rs:423` | yes | Yes (F6 limit is accurate) |

## 3. Pillar Analysis
### Pillar 1 — Architecture & threat model
- Scenario re-run (F1): the restore is ignored, the Legion stays in `Direct`, and the entry is spent. The copy pass now keeps the entry with no write. After a reboot the firmware shows the flashed black `Static`, which is the base-off state, so the next process replays the copy once. After a logout without a reboot, the entry is dropped by the unchanged §3b.3a rule. That case is documented as an R-7-style residual and the owner sees it described in R-9. Accepted: keeping the entry across any state would need a new rule for "the user changed it", which is out of scope. PASS.
- Scenario: a spent entry that the user later sets by hand to some other saving state. Keeping the copy entry is harmless: the next process finds the device not in its base-off state and drops the entry with no write. PASS.
### Pillar 2 — PAM deadline & concurrency
- Not on the PAM path. The guard is owned by `run_loop`; the restore threads only return results. PASS.
### Pillar 3 — Panic safety & fail-closed
- Unchanged from the first evaluation: the panic path uses a fresh memory, and saturation only removes writes. PASS.
### Pillar 4 — Dependencies
- None. PASS.
### Pillar 5 — Data confidentiality
- Fixed texts plus an index. PASS.
### Pillar 6 — Test integrity: can each test fail before and pass after?
- R6-T1 to R6-T12, R6-T17: new public items (`recover_once_with`, `SavingGuard`, `deactivate_with`, `pending_delays_ms`, constants), so they do not compile before. On behaviour, a no-memory implementation fails R6-T1, R6-T5, R6-T6, R6-T8, R6-T9 (6 writes instead of 2). A no-back-off one fails R6-T12. A "send-error spends" one fails R6-T17 (subject to N1).
- R6-T15: Legion alarmed in `Direct` + `ignore_update_mode`: the mode stays `Direct`, so the runtime restore stays unverified and is spent (2 `UPDATEMODE`). An implementation of the memory without the F1 reorder drops the copy entry (`:805-808`), so "the copy still holds the entry" fails. After F1 it passes. Good red.
- R6-T16: `legion_black()` + `close_on_update_mode {0: MAX}`: the runtime send is recorded, then the server closes, the re-read fails, and the entry is spent after an `Ok` first send. 1 `UPDATEMODE`. Without the shared memory, the startup copy pass sees the base-off state and sends its own (recorded, then closed): 2. The count separates the two. PASS.
- R6-T13 / R6-T14: the current loop replays at 5 s during the live laptop activation, so R6-T13 fails before. R6-T14 guards against an over-broad fix. PASS.
- Existing tests: `recover_once` and `deactivate` keep a fresh memory; the only fixture change is an added knob. No assertion changes. PASS.

## 4. Findings
1. **[MINOR] N1 — R6-T17's setup is not deterministic.** If the server closes after it answers the controller read, the client's next `send` normally **succeeds**: the kernel accepts the bytes, and the reset only shows on a later call. The test would then see a spent entry, and a correct implementation would fail it. Even with an `SO_LINGER 0` close (an immediate reset), whether the reset arrives before the client's send is a race. The spec already lets the tester restate the setup. Make the fallback explicit: if no deterministic black-box setup exists, pin F3 through a `#[doc(hidden)]` pure classifier (as R6-T12 does), for example `restore_verdict(saving, first_send_ok, verified) -> outcome`, and keep a black-box test only for the deterministic parts. Never use a test that retries until the race goes its way.
2. **[INFO]** The logout-without-reboot residual is stated in §6.1 and Docs R-9, so the owner knows when to set the lighting once.
3. **[INFO]** §6.10 maps every earlier finding (F1–F10) to a change. Line citations now match the code.

## 5. Verdict
VALIDATION_VERDICT: APPROVED

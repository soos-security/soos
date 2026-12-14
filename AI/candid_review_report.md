# Candid Review Report

- **Date**: 2026-12-14
- **Target Branch**: `feat/intruder-threshold-phone`
- **Base (merge-base)**: `3376ac05`
- **Reviewed-Diff-Fingerprint**: `cf6fbe5b5e0f07a69e99e3c3e0c4da4ef8c9126bd3aaddd138e9a0f25154e4b8`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_intruder_threshold_phone.md`,
  `AI/auditor_constraints_intruder_threshold_phone.md`,
  `AI/walkthroughs/422_intruder_threshold_phone.md`, `Docs/GUI_APPLICATION.md`,
  `Docs/INTRUDER_CRATE.md`, `Docs/REMOTE_COMPANION.md`, `crates/gui/src/app.rs`,
  `crates/gui/src/app/capture.rs`, `crates/gui/src/intruder_switch.rs`,
  `crates/gui/tests/intruder_switch_tests.rs`, `crates/intruder/src/{lib,machine,state_file,threshold_file}.rs`,
  `crates/intruder/tests/{machine_tests,threshold_file_tests,threshold_precedence_tests}.rs`,
  `crates/remote/assets/{app.js,index.html,style.css}`,
  `crates/remote/src/{audit,challenge,intruder,lib,routes,server}.rs`,
  `crates/remote/src/server/intruder_handlers.rs`, `crates/remote/tests/common/intruder.rs`,
  `crates/remote/tests/it/{intruder_challenge_tests,intruder_threshold_engine_tests,intruder_threshold_tests,main}.rs`,
  `tests/invariants/src/{intruder_alarm_contract,remote_direct_biometric_contract}.rs`

## 1. Executive Summary

GitHub #839 adds a phone-set intruder alarm threshold: a strict, owner-checked, bounded 0600
threshold file in `soos-intruder` with the pure precedence rule D-1 and the machine rule D-4
(`set_threshold` never fires and never yields an action), two passkey routes in `soos-remote` that
share the disarm gate sequence through a new generic `passkey_step` with their own challenge
purpose `IntruderThreshold`, the web card, and a read-only GUI line. The disarm refactor is
faithful to `origin/main` (same gate order, same counted/uncounted split, same audit gating).
Per-crate tests pass (`soos-intruder` all suites; `soos-remote --test it threshold` 23/23 and
`--test it intruder` 140/140). No CRITICAL or MAJOR finding. `crates/remote/src` grows by
exactly +260 net lines (346 added, 86 removed), the C21 ceiling.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Removed/changed checks (`^-` with assert): only `remote_direct_biometric_contract.rs`
  `getAssertion(options.body, true)` 6 → 7 and `getAssertion(` 8 → 9, plus
  `saveIntruderThreshold(` added to the naming list. Owner-authorized migration 3 (ruling Q1 of
  2026-12-14): expected counts follow one new call site, the `false` count (1) is unchanged, one
  list entry added. Not a weakening.
- `intruder_alarm_contract.rs` ia1c: "eleven" → "thirteen body routes" (doc pin to the truth,
  #679 had already made twelve) plus two new assertions (threshold path listed, options path
  not); challenge-store formula 7/5/4 → 8/8/6 plus an explicit-arm assertion. Migrations 1 and 2,
  owner-authorized; they add checks and remove none.
- No new `#[ignore]`, `should_panic`, tolerance or `mod tests` change.
- After the red contract `ec0039ee`, `git diff ec0039ee --stat` shows exactly one test-side file:
  `crates/remote/tests/common/intruder.rs` (`df2aea0c`). The `no_rp_id` branch was itself
  introduced by `ec0039ee`; as written it could never build (the harness always appends
  `ring = true`, and `parse_config` refuses `ring` without `rp_id`, so `expect("intruder harness
  config")` panicked). The fix keeps `rp_id` in the text and sets `config.auth.rp_id = None` after
  parsing, before `ServerState::new`, so the server runs without a relying party. No assertion
  changes; the rig still asserts `!try_sign_in_tailnet()` (no session without `rp_id`), and
  `test_ita67_threshold_gates` keeps every expectation. See finding 2 for the C20 wording.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Fire rule: `IntruderMachine::set_threshold` stores `t`, lowers a Watching count `>= t` to
  `t.saturating_sub(1)`, touches nothing else and returns no action; `failure` still fires on
  `count + 1 >= threshold`. Tried: lowering to 1 with count 2 → count 0, no ring until the next
  counted failure. PASS.
- Precedence: one pure total `effective_threshold`, used by the engine (`sync_threshold`) and the
  GUI (`effective_of`); no "last good" cache. Corrupt/out-of-range file → `remote.toml` value,
  flagged; never clamped (`threshold: u8` + `Threshold::new`). PASS.
- Phone API: `Ok(false)` only for a readable `Phone` file already holding the value; a
  `RemoteToml` or unreadable state always writes (repair). Write failure or join error →
  `state_not_saved`, machine untouched. The following tick re-reads the file, finds the machine
  equal, so no duplicate `changed source=file` line. PASS.
- Paths: engine derives the file from `state_path.parent()`, and `main.rs` uses
  `state_path_next_to(remote.toml)`, so engine and GUI (`threshold_path_next_to`) agree. PASS.
- Disarm refactor (`passkey_step`): diffed against `origin/main`; order CSRF → enabled → runtime →
  `rp_id` → body present → host → lockout → body → strict decode → (threshold: range, uncounted)
  → assertion decode → `check_assertion` (+`record_failure` on Rejected under the same guard) →
  `persist_counter`. Identical for disarm. PASS.
- Purpose separation: separate `pool_of` arms and a separate cap arm; no wildcard maps
  `IntruderThreshold` onto an existing pool; `check_assertion` is given the route's own purpose.
  PASS.
- Deviations: `set_threshold_from_phone -> Result<bool, &'static str>` instead of an outcome enum,
  and `passkey_options(.., threshold: bool)`. Both behave per spec and keep the budget; they are
  slightly less self-documenting (finding 3).

### PAM Concurrency & Deadlines
- No PAM change. In `soos-remote`, the transition lock is taken only through
  `timeout(INTRUDER_ROUTE_LOCK_WAIT_MS, ..)`; the `machine()` guard in `sync_threshold` is an
  `if`-condition temporary (dropped before the audit call) and no std guard crosses an `.await`;
  `write_threshold` runs in `spawn_blocking`; reads are bounded (`take(129)`, `O_NONBLOCK`). PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/`panic!`/indexing added in production code (grep of `+` lines outside
  tests). `emit_with` gains a 3-field arm; the slice match stays exhaustive. Every file error falls
  back to `remote.toml`; nothing disarms or rings from the threshold path. PASS.

### Test Integrity & Anti-Weakening
- Migrations: values and added assertions only (section 2). PASS.
- `df2aea0c`: harness-only, no assertion touched. Sensitivity check of the `no_rp_id` case: with
  the gate at `intruder_handlers.rs:357-359` removed, the held request (Content-Length 300,
  body not sent) would still reach `rp_host_gate` (line 363), which maps `rp_id = None` to the same
  `403 passkeys_not_configured`; removing all `rp_id` gating makes the test fail (the handler would
  wait for the body and `held_threshold` expects an answer without it). The observable contract
  (403, nothing consumed or counted) is enforced; the explicit early gate alone is not
  distinguished (finding 1).
- Purpose separation is tested both ways (ITA69 test 40), including single use. PASS.

### Memory, Bounds & Secrets
- Body capped by `read_request_body`; raw body and decoded struct dropped as in disarm. Answers
  echo only the validated `u8`. Audit lines carry the path class, the 8-hex credential
  fingerprint and a `u8`; no account, file path, content, assertion or serde text. File written
  atomically 0600 via `write_atomic_owned(.., Synced)`; reader refuses wrong owner, group/other
  bits, non-regular files and final symlinks. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy
- Code, comments, docs, UI strings and commit messages in the diff are English. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `crates/remote/tests/it/intruder_threshold_tests.rs:251-260` with
   `crates/remote/src/server/intruder_handlers.rs:357-359` — the `no_rp_id` case cannot tell the
   explicit step-4 gate from the later `rp_host_gate` (line 363), which answers the same. Fail-closed
   behavior is still enforced; a future contract could pin step 4 before step 6 (for example a
   held request without a body and without `rp_id`, which must answer `passkeys_not_configured`
   rather than `passkey_required`). No change required now.
2. **[MINOR]** `crates/remote/tests/common/intruder.rs:505,523-528` — auditor C20 says
   `git diff ec0039ee -- '*tests*'` shows no change; `df2aea0c` changes this harness. Accepted: it
   repairs an unbuildable rig introduced by the same red contract and changes no assertion; it
   should be named in the PR body as a post-contract harness fix.
3. **[SUGGESTION]** `crates/remote/src/intruder.rs:678` — `Result<bool, &'static str>` carries the
   HTTP word inside the runtime; a small enum (as `PhoneArmOutcome`) would keep HTTP wording in the
   handler. Similarly the `threshold: bool` parameter of `passkey_options`
   (`intruder_handlers.rs:305`). Acceptable within the +260 budget.
4. **[SUGGESTION]** `crates/remote/src` is at exactly +260 net lines; any review fix in this PR
   must stay net-neutral there.

## 5. Final Verdict

**VERDICT: APPROVED**

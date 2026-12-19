# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `chore/adr-dedup-flaky-ring`
- **Base (merge-base)**: `c0b535b9`
- **Reviewed-Diff-Fingerprint**: `d00ca0a8c46eeb1a49e55947727130adf53d0f16ec1e33626cbf132ca6349b0a`
- **Audited Files**: `AI/DECISIONS.md`, `crates/remote/tests/ring_server_tests.rs`

## 1. Executive Summary

Two independent changes. (a) `AI/DECISIONS.md` drops one of two copies of two ADR entries that
appeared twice. (b) The Funnel activity push test of the ring server stops searching the random
receipt tag `notification.data.r` for the substring `50`, which made the test fail at random
(about 21 positions x 1/4096, roughly 0.5% per run, for a 22-character base64url tag). Both
changes were verified against the code and the base revision; no finding blocks the merge.

## 2. Test Changes

Mechanical listing of the frozen patch: one test file touched,
`crates/remote/tests/ring_server_tests.rs`, one hunk in `test_rng_funnel_start_pushes_activity_once`
(RNG13). No `#[ignore]`, `should_panic`, tolerance or inline test module change. The step-3
regexes do not catch the change because the changed lines are continuation lines of an
`assert!`, so it is listed by hand:

- **Old**: for each `leak` in `["50", "volume", "speaker", "output"]`,
  `!text.contains("\"<leak>")` (whole payload) **and**
  `!notices[0]["notification"].to_string().contains(leak)` (whole notification object,
  `data` included).
- **New**: the whole-payload check `!text.contains("\"<leak>")` is unchanged; the
  notification check becomes `!shown.to_string().contains(leak)`, where `shown` is the
  notification object with its `data` member removed.

Justification (verified, not taken from the commit message): `notification.data` is built
only by `NotificationData::of` (`crates/push-core/src/push.rs`, struct `NotificationData`),
a typed struct with exactly three optional fields: `t` (event time, `u64`), `s` (message
sequence number, `u64`) and `r` (the receipt tag, `PUSH_RECEIPT_TAG_CHARS` base64url
characters from `receipt_tag`, an HMAC under the random per-store receipt key). The activity
payload passes `NotificationData::of(None, stamp)`, so only `s` and `r` can be present. None of
these fields can carry a volume level or an output/speaker name by type; a future field that
did would need a new key, and a key named `volume`, `speaker` or `output` (or a quoted value
starting with `50`) is still caught by the whole-payload `"\"<leak>"` check, which includes
`data`. The only check given up is a bare unquoted substring inside `data` (for example a
numeric `50` under an existing key `t`/`s`), which is not a leak surface: `t` is absent for
activity and `s` is a counter. Every human-visible field (`title`, `body`, `navigate`, `lang`,
`tag`) is still checked with the strict substring rule. The old assertion was nondeterministic
on correct code, so it was not a valid contract. Verdict on this change: justified, not a
weakening of the acceptance criterion (no volume/output in the activity notice).

## 3. Deep Reasoning Audit

### Logic & Architecture
- ADR dedup, face back-off: the removed copy (base line 194) and the kept copy (base line 192)
  were split sentence by sentence and diffed. The only differences: the removed copy ends with
  "Walkthrough 276." while the kept one ends with "Walkthrough 278." plus the supersession note
  pointing at ADR 2026-12-03 "Face Back-off Enabled by Default, Ending in Password Required".
  `AI/walkthroughs/278_face_backoff.md` exists; walkthrough 276 is
  `276_pam_stack_done_migration_and_peer_invoker_cap.md`, an unrelated topic, so the removed
  copy's reference was wrong. The header also says walkthrough 278 in both. Kept copy is a strict
  superset. PASS.
- ADR dedup, absence lock: removed copy (base line 291) vs kept copy (base line 292). Four
  sentences differ, each a strengthening in the kept copy: the typo guard (any `abs*`/`*absen*`
  key, case-insensitive, at any path, is a startup error; candid MINOR 2), the presence opt-in
  marker of #516 required for the target UID (candid MAJOR 1), and the partial-lock count log
  (candid MINOR 3). Nothing in the removed copy is absent from the kept one. PASS.
- Exactly one copy of each heading remains in the file (checked with grep). PASS.
- Test: `notices[0]["notification"]` is proven to be an object by the preceding `body`
  assertion, so `as_object_mut()` cannot silently produce a `null` that matches nothing. PASS.

### PAM Concurrency & Deadlines
No PAM code touched. PASS (not applicable).

### Panic Safety & Fail-Closed
No production code touched. PASS (not applicable).

### Test Integrity & Anti-Weakening
See section 2. Scenario tried: a regression that puts the volume into the notification text
(`body`/`title`) is still caught; one that adds a `volume` key anywhere (including in `data`)
is still caught by the whole-payload check. PASS.

### Memory, Bounds & Secrets
No change. PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy
The new comment and the commit text are English. PASS.

## 4. Detailed Findings & Action Items

None.

## 5. Final Verdict

**VERDICT: APPROVED**

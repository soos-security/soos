# Candid Review Report

- **Date**: 2026-12-13
- **Target Branch**: `chore/intruder-evidence-rulings`
- **Base (merge-base)**: `e5c158d8`
- **Reviewed-Diff-Fingerprint**: `59f1613d2502e1739da0502f5360a464315ec8855ba609d3137e23931775574c`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/421_intruder_alarm_owner_rulings.md`

## 1. Executive Summary

Documentation-only diff (no code, no test, no automation). It moves ITA38 and ITA39 to
"✅ Verified", moves ITA46, ITA47, ITA58, ITA59 and ITA63 to "⚪ Not testable on the owner's
hardware", and adds walkthrough 421. The ⚪ rulings are backed by the owner's statement
("hardware I don't have is not testable") and follow the RMC21 precedent (⚪ for an
owner-waived check, with the reason and the evidence that does exist). Every E12 host fact in
walkthrough 421 matches the read-only commands reported by the orchestrator and the existing
docs (`Docs/LIGHTS_CRATE.md` transport section, residual R-5; `crates/lights/src/cli.rs` has
`--port` and `--ipv6`, no host option). Two claims say more than the evidence shows: the ITA38
row and walkthrough 421 §1 attribute a detailed list (siren, every device in step, restore at
unlock or disarm) to an owner statement that does not contain it, and ITA39 / walkthrough 421 §2
declare E12 complete although two items of the P1 definition (walkthrough 405 §5) were not
observed. In a change whose only purpose is to record evidence, recording evidence that was not
given is the defect class that matters, so both are MAJOR. The fixes are wording only.

## 2. Test Changes

Mechanical listing on `target/candid_diff.patch`: no test file touched, no assertion removed or
changed, no new escape hatch, no inline test module. Nothing to justify.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Walkthrough number: 421 is the only `421_*` file and follows 420. PASS.
- ⚪ marker vs RMC21 (line 2081): RMC21 uses ⚪ for a check waived by the owner, states the
  decision and date, and keeps the evidence that exists. ITA46/47/58/59/63 do the same (ruling
  date, walkthrough, missing hardware, automated evidence, the E-* items "not run"). PASS.
- ITA46/47 "no swaylock-plugin host": consistent with walkthrough 420 E18 (the vignette checked
  there is the hyprlock/lock-screen path of ITA49, not `soos-lock-widget`). PASS.
- ITA39 E12 facts: 6.4 MEDIUM, `127.0.0.1:6742` only, exit 78 for `--server-host` and `--host`,
  IP filter set but logged as not enforced by the user manager (R-5), `lights.toml` comments
  only. Each matches the orchestrator's commands and `Docs/LIGHTS_CRATE.md`. PASS.
- Tried to break: does "E12 done" cover the whole P1 definition of walkthrough 405 §5? P1 lists
  "the visual strobe **and pulse** check per device" and "the observed OpenRGB listener **before
  and after** `--server-host 127.0.0.1`". Only the after state of the listener was observed (the
  unit already carries `--server-host 127.0.0.1`), and walkthrough 420 records strobe checks
  (E13 partial, E17) but no reduced-motion pulse check per device. FINDING F2.
- Tried to break: does the owner's statement back the ITA38 wording? The owner wrote "alarm is
  already ok, we already tested it". The row and walkthrough 421 §1 present "the siren, every
  device in step, the restore at unlock or disarm" as what the owner states; that enumeration is
  the author's, not the owner's, and walkthrough 420 says the G502 (part of the full E13 owed
  there) was unplugged; whether it was in the earlier test is unknown. FINDING F1.
- "the client has `--port` and `--ipv6` only": `--server-uid` also exists, but the sentence is
  about the connect target and mirrors `Docs/LIGHTS_CRATE.md`. PASS.

### PAM Concurrency & Deadlines
No PAM code touched. PASS (not applicable).

### Panic Safety & Fail-Closed
No code touched. PASS (not applicable).

### Test Integrity & Anti-Weakening
No test touched; the rows keep every automated evidence reference. Marking host checks ⚪
instead of 🟡 does not remove any test. PASS.

### Memory, Bounds & Secrets
No secret, frame, embedding or credential in the diff; host data is limited to the listener
address, the exposure score and unit properties. PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. PASS.

### English-Only Policy
Both files English only; no non-ASCII letters beyond the status markers. PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR] F1** `AI/VERIFICATION_MATRIX.md` ITA38 status cell and
  `AI/walkthroughs/421_intruder_alarm_owner_rulings.md` §1 (E13 bullet) — the owner's statement
  is reworded into a detailed claim (siren, every device in step, restore at unlock or disarm)
  that the owner did not make. Required: quote the owner verbatim ("alarm is already ok, we
  already tested it"), state that ITA38 is verified on that ruling, and keep the details as what
  E13 covers rather than as the owner's words; say the G502 coverage of that earlier test is not
  recorded.
- **[MAJOR] F2** `AI/VERIFICATION_MATRIX.md` ITA39 ("Host evidence E12 done") and walkthrough 421
  §2 ("The rest of the E12 P1 report") — two P1 items of walkthrough 405 §5 were not observed:
  the listener before `--server-host 127.0.0.1` (only the after state) and the per-device pulse
  (reduced-motion) check. Required: state both as not observed (for example a table row "Listener
  before `--server-host`: not observed, the unit already passes it" and "Pulse check per device:
  not run"), and either keep ITA39 ✅ with that explicit caveat on the owner's ruling or say why
  they are not needed (the loopback address in code is the network control; the pulse uses the
  same driver path as the strobe, covered by `test_ita38_cli_reduce_motion_precedence` and the
  reduced table tests).
- **[SUGGESTION]** walkthrough 421 §2 — "the client has `--port` and `--ipv6` only" could read
  "no host option (only `--port` and `--ipv6` select the target)" to avoid omitting
  `--server-uid`.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**

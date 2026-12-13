# Candid Review Report

- **Date**: 2026-12-13 (re-review after `b10648e1`)
- **Target Branch**: `chore/intruder-evidence-rulings`
- **Base (merge-base)**: `e5c158d8`
- **Reviewed-Diff-Fingerprint**: `4e0d0cedd8e72b7ea2dff4760fc39fefe13e320d3d2ca366b946ff5bf5a7aa98`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/421_intruder_alarm_owner_rulings.md`

## 1. Executive Summary

This is a fresh review of the whole diff against `origin/main`. It is documentation only: no
code, tests or automation. ITA38 and ITA39 become "✅ Verified". ITA46, ITA47, ITA58, ITA59
and ITA63 become "⚪ Not testable on the owner's hardware". Walkthrough 421 records the owner
rulings and the remaining E12 items. Both MAJOR findings of the previous review are resolved:

- **F1:** the ITA38 row and 421 §1 quote the owner verbatim and say ITA38 is verified on that
  ruling. They also say the earlier test is not recorded in detail, including whether the G502
  was plugged in.
- **F2:** the ITA39 row and 421 §2 name the two unobserved P1 items, with the reason each one
  is covered.

The suggestion on the CLI wording is applied. No new defect found.

## 2. Test Changes

The mechanical listing on `target/candid_diff.patch` finds no test file touched, no assertion
removed or changed, no new escape hatch and no inline test module.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Owner quotes:** both rulings now quote the owner word for word ("alarm is already ok, we
  already tested it" and "hardware I don't have is not testable"). The words given as the
  owner's are now exactly what the owner wrote. PASS.
- **ITA38:** "✅ Verified on owner ruling" says what the evidence is, and the hand-written
  signal re-run of walkthrough 420 stays separately described. PASS.
- **ITA39 / E12 scope against walkthrough 405 §5 P1:**
  - Present: device list, `AUTOMATIC_SAVE`, `systemd-analyze` 6.4 MEDIUM, a deliberate
    non-loopback connect (exit 78), the listener after the change, and `lights.toml`
    (comments only).
  - Stated as not observed: the listener before `--server-host`, and the per-device pulse check.
  - The reasons hold. `loopback_addr` and the CLI have no host option (`crates/lights/src/cli.rs`,
    `Docs/LIGHTS_CRATE.md` transport section), and the reduced pulse is pinned by
    `test_ita38_steps_reduced_table` and `test_ita38_cli_reduce_motion_precedence`.
  - "no device uses a `pulse` override" follows from a `lights.toml` that holds only comments.
  - PASS.
- **Mode-colour devices:** a mode-colour device pulses even in strobe mode (`Docs/LIGHTS_CRATE.md`
  "`strobe` on a mode-colour device is a `pulse`"). The walkthrough says only that "the strobe
  was watched", which claims nothing about such a device. PASS.
- **⚪ marker:** it matches the RMC21 precedent: the owner's decision, its date, and the evidence
  kept. PASS.
- **Walkthrough number:** 421 is unique and follows 420. PASS.
- **IP filter claim:** it agrees with R-5 and the journal line. PASS.

### PAM Concurrency & Deadlines
No PAM code touched. PASS (not applicable).

### Panic Safety & Fail-Closed
No code touched. PASS (not applicable).

### Test Integrity & Anti-Weakening
No test touched, and every automated evidence reference is kept in the changed rows. PASS.

### Memory, Bounds & Secrets
No secrets, frames, embeddings or credentials appear. The only host data is the loopback
listener, the exposure score and the unit properties. PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. PASS.

### English-Only Policy
Both files are in English only. PASS.

## 4. Detailed Findings & Action Items

None.

## 5. Final Verdict

**VERDICT: APPROVED**

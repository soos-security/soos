# Candid Review Report

- **Date**: 2026-12-13
- **Target Branch**: `chore/intruder-host-evidence`
- **Base (merge-base)**: `8aab95d4`
- **Reviewed-Diff-Fingerprint**: `cfd9b5db6fb472033c5854f0b169bf89115f854e920d99c642c011c81a473a35`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/420_intruder_alarm_host_evidence.md`

## 1. Executive Summary

Documentation-only change that flips ITA38, ITA39, ITA40, ITA49, ITA50, ITA53, ITA57 and ITA60
to ✅ Verified on the strength of host checks run on the owner's machine on 2026-12-13, and adds
walkthrough 420. Each claim was compared with the session facts supplied by the orchestrator and
with the E-check definitions in `AI/architect_spec_intruder_alarm.md` §3.11 (E12 to E15), §3b
(E16 to E18), Part 5 (E-K1), and walkthroughs 405 §5, 411 §6 and 417 §8.

Most rows are backed: ITA40 (E14, E15), ITA53 (E16), ITA50 (E17 restore), ITA57 and ITA60
(E-K1, both parts). Two rows claim more than the evidence shows. ITA38 depends on E13, which the
spec defines as a real alarm: devices in step with the screen vignette, still flashing after the
siren, and the exact lighting restored at unlock or disarm. The run used a hand-written signal
with no siren and no unlock or disarm, and walkthrough 420 itself lists "E13 with the G502
plugged in" as still pending. ITA39 depends on E12, the full P1 report: the device list and
`AUTOMATIC_SAVE` were observed, but `systemd-analyze --user security`, the IP-filter or
non-loopback connect result and the observed listener were not. Both are MAJOR traceability
over-claims, so the verdict is CHANGES_REQUESTED.

## 2. Test Changes

Mechanical listing of `target/candid_diff.patch`: no test file, inline test module, assertion,
`#[ignore]`, `should_panic` or tolerance is touched. The diff has two Markdown files only.

## 3. Deep Reasoning Audit

### Logic & Architecture

Each row was checked against its E-check definition and the session facts.

- ITA38 / E13 → **FINDING** (MAJOR, see §4.1).
- ITA39 / E12 → **FINDING** (MAJOR, see §4.2).
- ITA40 / E14, E15 → PASS. Facts: after `kill -9` mid-flash, systemd restarted the service 2 s
  later and the modes came back; after `stop` mid-flash, the modes came back. Both match the spec.
- ITA53 / E16 → PASS. Facts: the receiver reported Off, the Legion Static with flags `0x2b0` and
  the saving-base line, and the Wooting Direct with the white after-state line. `0x2b0` contains
  bit 9, `MODE_FLAG_AUTOMATIC_SAVE = 1 << 9` in `crates/lights/src/sdk/codec.rs:60`, so "saving
  base on the Legion only" is consistent. The absence of the G502 is disclosed.
- ITA49 / E17, E18 → PASS with a MINOR note. E17 asks for "a clean 150/750 rhythm on the Legion".
  The owner found the Legion flash "a bit odd" and accepted it. The walkthrough records this, but
  the ITA49 matrix cell does not (§4.3).
- ITA50 / E17 → PASS. Facts: `restored 1 failed 0` on devices 0, 1 and 2, and the colours came
  back on every device. The Wooting deviation (its own profile reapplies over the white) is
  disclosed.
- ITA57, ITA60 / E-K1 → PASS. The probe part (`upower keyboard backlights: 0`, exit 0) and the
  live-signal part (one INFO `no keyboard backlight`, all modes back) both match the Part 5
  definition.
- Rows left pending (ITA46, ITA47, ITA58, ITA59, ITA63) are unchanged and still 🟡 → PASS.
- Walkthrough number 420 is free (the highest before was 419) → PASS.

### PAM Concurrency & Deadlines

The diff contains no code. Not applicable → PASS.

### Panic Safety & Fail-Closed

The diff contains no code. Not applicable → PASS.

### Test Integrity & Anti-Weakening

No test was changed (§2) → PASS.

### Memory, Bounds & Secrets

The walkthrough names device models but no serial, location, `id_stable` hash, path containing
the user name, or credential → PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/` or `scripts/` change → PASS.

### English-Only Policy

Both files are in English → PASS.

## 4. Detailed Findings & Action Items

1. **[MAJOR]** `AI/VERIFICATION_MATRIX.md` row ITA38: ✅ Verified on E13 over-claims.
   - The spec (§3.11) defines E13 as a real alarm: every device in step with the screen vignette,
     still flashing after the siren (Part 2b), and the exact lighting restored at unlock or
     disarm.
   - The run used a hand-written signal that expired. No siren was involved, and nothing was
     unlocked or disarmed.
   - The G502 was unplugged. Walkthrough 420 §4 lists "E13 with the G502 plugged in" as still
     pending, which contradicts the ✅ status.
   - "Every device got its exact lighting back" is also not literal for the Wooting, which got
     the white after-state and then its own profile.
   - Correction: keep ITA38 at 🟡. Record the partial E13 (red in step on the Legion and the
     Wooting, restore at expiry) and state that the real-alarm part and the G502 are still owed.
2. **[MAJOR]** `AI/VERIFICATION_MATRIX.md` row ITA39: ✅ Verified on E12 over-claims.
   - E12 is the full P1 report (spec §3.11, walkthrough 405 §5): the device list, the visual
     decision per device and its overrides, `systemd-analyze --user security soos-lights`, a
     deliberate non-loopback connect or IP-filter result, the observed OpenRGB listener, and
     `AUTOMATIC_SAVE` per device.
   - Only the device list and `AUTOMATIC_SAVE` are in the session facts.
   - Correction: keep ITA39 at 🟡 with "E12 partial: device list and `AUTOMATIC_SAVE` observed;
     `systemd-analyze`, IP filter and listener owed". Alternatively, record those checks if they
     were actually run, and update walkthrough 420's E12 line to match.
3. **[MINOR]** `AI/VERIFICATION_MATRIX.md` row ITA49: E17 specifies a clean 150/750 rhythm on
   the Legion, and the owner observed an uneven flash and accepted it.
   - Correction: add "Legion rhythm uneven, accepted by the owner 2026-12-13" to the status cell,
     so the deviation is traceable from the matrix.
4. **[MINOR]** `AI/VERIFICATION_MATRIX.md` rows ITA38/39/40/49/50/53/57/60: the requirement and
   evidence cells still say "Host evidence E13 pending (P1)", "E14 and E15 pending", "host
   evidence E17 owed", "E16 owed" and "live-signal part owed", while the status cell says ✅.
   - Correction: update or remove the stale "pending/owed" text on the rows that really become ✅.
5. **[MINOR]** `AI/walkthroughs/420_intruder_alarm_host_evidence.md`: some statements conflict
   with each other or with the session facts.
   - §1 says "Every flash came from a hand-written alarm signal", but E17 used `probe flash`.
   - E14 to E18 add details not in the session facts: "4 s into a 15 s flash", "the flash
     resumed", "the restart resumed cleanly", and "stopped at the expiry".
   - Correction: reword §1, and keep only details that are in the session log.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**

# Candid Review Report

- **Date**: 2026-12-13 (re-review after `848f6ad9`)
- **Target Branch**: `chore/intruder-host-evidence`
- **Base (merge-base)**: `8aab95d4`
- **Reviewed-Diff-Fingerprint**: `e351c9c42cc2b6d5dd6845dd0362237580822ffd11e77461fc008788e3017c27`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/420_intruder_alarm_host_evidence.md`

## 1. Executive Summary

This is a re-review of the documentation-only host-evidence change after `848f6ad9`. The
`848f6ad9` correction narrowed the evidence to what was observed:

- ITA38 and ITA39 are now 🟡 Partial. Each row names what was run and what is still owed: the
  full E13 (siren, restore at unlock or disarm, G502) and the rest of the E12 P1 report
  (`systemd-analyze`, IP filter, listener, per-device decisions).
- ITA49 records that the owner accepted the uneven Legion rhythm.
- The stale "owed/pending" evidence notes are replaced.
- Walkthrough §1 says that E17 used `probe flash`.
- Details that were not observed are removed.
- The Wooting's readability across the two generations is stated in ITA50, ITA53 and §3.

Both MAJOR findings of the previous review are resolved. One MINOR leftover remains.

## 2. Test Changes

Mechanical listing of `target/candid_diff.patch`: no test file, inline test module, assertion,
`#[ignore]`, `should_panic` or tolerance is touched. The diff has two Markdown files only.

## 3. Deep Reasoning Audit

### Logic & Architecture

Each ✅ row was checked again against the spec E-check definitions (§3.11 E12 to E15, §3b E16
to E18, Part 5 E-K1), walkthroughs 405, 411 and 417, and the session facts.

- ITA38 / E13 → PASS. Now 🟡 Partial: it names the hand-written signal, the absence of a siren,
  unlock and disarm, and the absent G502 as still owed. This matches walkthrough 420 §4.
- ITA39 / E12 → PASS. Now 🟡 Partial: only the device list and `AUTOMATIC_SAVE` are claimed.
  Flags `0x2b0` contain bit 9, `MODE_FLAG_AUTOMATIC_SAVE = 1 << 9` in
  `crates/lights/src/sdk/codec.rs:60`.
- ITA40 / E14, E15 → PASS.
  - The 2 s restart matches `packaging/soos-lights.service` (`Restart=on-failure`,
    `RestartSec=2`).
  - The modes were back after both the kill and the stop.
  - One wording leftover in the status cell is reported in §4.1.
- ITA49 / E17, E18 → PASS. The Legion rhythm deviation and the owner's acceptance are now in the
  matrix cell. E18 is limited to the observed strobing.
- ITA50 / E17 → PASS. `restored 1 failed 0` on each device, colours back. The Wooting is described
  in both states: unreadable on the earlier generation (white after-state, then its own profile),
  and readable after the rebuild.
- ITA53 / E16 → PASS.
  - After the rebuild, the classification is the current line for the Legion, the receiver and the
    readable Wooting, and the saving-base line for the Legion only.
  - The earlier white line is attributed to the earlier generation.
  - The G502 absence is disclosed.
- ITA57, ITA60 / E-K1 → PASS. Both the probe part and the live-signal part match Part 5.
- Rows still pending (ITA38, ITA39, ITA46, ITA47, ITA58, ITA59, ITA63) are 🟡, and walkthrough 420
  §4 lists the owed checks → PASS.
- Walkthrough number 420 is free → PASS.

### PAM Concurrency & Deadlines

The diff contains no code. Not applicable → PASS.

### Panic Safety & Fail-Closed

The diff contains no code. Not applicable → PASS.

### Test Integrity & Anti-Weakening

No test was changed (§2) → PASS.

### Memory, Bounds & Secrets

The diff contains device models only. It has no serial, location, `id_stable` hash, user path or
credential → PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/` or `scripts/` change → PASS.

### English-Only Policy

Both files are in English → PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `AI/VERIFICATION_MATRIX.md` row ITA40, status cell: the cell still reads "restart
   2 s later, flash resumed then restored".
   - Walkthrough 420 E14 was narrowed to "every mode was back after the expiry", and the resumed
     flash was not observed.
   - Suggested correction: align the cell with the walkthrough in a later edit. This does not
     block the change, because the ✅ claim (restore after the restart) is backed.

## 5. Final Verdict

**VERDICT: APPROVED**

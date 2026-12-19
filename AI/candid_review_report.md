# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `chore/adr-354-drop-parts`
- **Base (merge-base)**: `2dc496f0`
- **Reviewed-Diff-Fingerprint**: `588052fc5e0fb38c95f59ddf15438f4d0f4755cf8791b9bac27a1da86ca178c9`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`

## 1. Executive Summary

Third pass on `chore/adr-354-drop-parts` after the rebase onto `2dc496f0` (#884): `git range-diff`
shows fbefef8b = ff6c599a (identical patch), so the second-pass APPROVED review carries over
unchanged. Second-pass summary (single commit, docs only): The first pass
(fingerprint `1b505911…`, CHANGES_REQUESTED) found one MAJOR and two MINOR findings; all three are
fixed. No code, test or configuration change. English only.

## 2. Resolution of the First-Pass Findings

- **MAJOR-1 (fixed)**: the amendment no longer claims that Funnel never unlocks. It now reads that
  `allow_funnel_unlock` is not adopted and that an unlock over Tailscale Funnel stays governed by
  `allow_funnel`, `allow_unlock` and the passkey rules (and `device_bound_actions` when set), as
  item (7) states. This matches the ADR body, `Docs/REMOTE_COMPANION.md` (Funnel unlock with
  `allow_unlock = true`, "PC unlocked over the Internet" notice) and the code. The erroneous
  #354 comment is corrected by a follow-up comment on the issue.
- **MINOR-1 (fixed)**: DBA-H3 and DBA-H4 now use the existing `⛔ Retired *(...)*` convention
  (40 rows already use it). Not a claimed status in `tests/invariants/src/matrix_citations.rs`.
- **MINOR-2 (fixed)**: the citation now reads "amendment of 2026-12-19 to ADR 2026-12-18
  \"Device-Bound Phone Authentication\"".

## 3. Checks Passed

- Amendment matches GitHub #354 and the owner decision of 2026-12-19: Parts 2 and 3 dropped (TWA
  shell, #735; Part 1 plus a FIDO2 key gives the device-bound guarantee), #354 closed, DBA-H1 and
  DBA-H2 tracked in #296, DBA-H3 and DBA-H4 retired.
- No duplicate ADR title; the amendment is appended to the existing entry.
- `remote_device_bound_contract.rs` lists DBA row ids only, not statuses.
- No secrets, host-specific or personal data.

## 4. Findings

None.

## 5. Verdict

**VERDICT: APPROVED**

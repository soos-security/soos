# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `fix/tap-unlock-pc-findings`
- **Base (merge-base)**: `bd01204a`
- **Reviewed-Diff-Fingerprint**: `c44a2e651e963fc7d8c911bee75ed62fe06083487c755bce36fb11cdb0bf938e`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_tap_unlock_hardware_findings.md`, `AI/walkthroughs/476_tap_unlock_pc_findings.md`, `Docs/BLUEZ_PAIRING_CRATE.md`, `Docs/PROXIMITY_PAIRING.md`, `Docs/PROXIMITY_TAP_UNLOCK.md`, `crates/admin-cli/src/main.rs`, `crates/admin-cli/src/proximity.rs`, `crates/admin-cli/src/proximity_pair.rs`, `crates/admin-cli/tests/it/main.rs`, `crates/admin-cli/tests/it/proximity_findings_913_tests.rs`, `crates/bluez-pairing/src/lib.rs`, `crates/bluez-pairing/src/zbus_client.rs`, `crates/bluez-pairing/tests/bond_error_tests.rs`, `crates/daemon/src/config.rs`, `crates/daemon/tests/it/config_known_keys_913_tests.rs`, `crates/daemon/tests/it/main.rs`, `tests/invariants/src/daemon_known_keys_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

The PC side of GitHub #913 (findings 3, 4 and 5) plus docs. Three small, well-scoped production
changes: (a) a pure `bond_error` mapping of exact BlueZ `Pair` error names to four new
payload-free `PairingError` variants and a fixed `advice` sentence printed as a `[HINT]` line;
(b) three missing keys added to the daemon's unknown-key warning table, plus a static invariant
that compares every `*ConfigFile` struct with the table both ways; (c) a pure
`store_dir_verdict` that reports the root-only proximity store as "unknown, run as root" to a
non-root caller instead of `INVALID`. No PAM, IPC, unlock, or authorization path is touched. The
spec's Android sections (3.x) were judged as documentation only. No CRITICAL or MAJOR finding.

## 2. Test Changes

Mechanical listing from the frozen patch:
- Test files touched: four new files (`bond_error_tests.rs`, `proximity_findings_913_tests.rs`,
  `config_known_keys_913_tests.rs`, `daemon_known_keys_contract.rs`) and two module
  registrations (`crates/admin-cli/tests/it/main.rs`, `crates/daemon/tests/it/main.rs`,
  `tests/invariants/src/lib.rs`), additions only.
- Removed/changed checks (`^-` with assert/test): one hit only, the replaced ADR line in
  `AI/DECISIONS.md` (prose containing "assert"); no test assertion is removed or changed.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline `mod tests` changes: none.
Existing contracts checked against the change: PXY39 still finds `REJECTED` and `from_bluez`
in `zbus_client.rs` (the removed const was `REJECTED_ERRORS`; the agent reply const `REJECTED`
remains) and the lib.rs/print/log bans hold; PXY39 admin-store needles (`symlink_metadata`,
`0o700`, ...) remain in `proximity.rs`.

## 3. Deep Reasoning Audit

### Logic & Architecture
- `bond_error`: the `state.refused` arm still comes first in `bond_async`, so an owner refusal
  is never reclassified; the three pre-existing mappings are moved verbatim (Rejected set,
  `AlreadyExists`, `AuthenticationTimeout`); exact string match only; `None` name still
  `BusUnavailable`. Tried: case variants, trailing space, empty, bare suffix -> `BondFailed`
  (covered by tests). PASS.
- `store_dir_verdict`: compared with the old `trusted()` (owner == euid and mode == 0700). For
  every (owner, mode, euid) where the old code trusted, the new one trusts; the only change is
  root-owned 0700 seen by a non-root euid -> `Denied` instead of `Untrusted`. Root caller on a
  user-owned or loose store stays `Untrusted`. `Denied` in the write path maps to
  `Io(PermissionDenied)` instead of `Untrusted`, still a refusal. A non-directory stays
  `Untrusted` (type check first). Never maps a refused store to "paired". PASS.
- Known keys: simulated the invariant's parser against the working-tree `config.rs` (structs,
  table entries, forbidden `rename/alias/flatten` in bodies and attributes, table coverage):
  all 14 tables match both ways; the table set equals the mapping plus `pipeline.thresholds`.
  `[proximity]` keeps `deny_unknown_fields`. PASS.
- Daemon crate `src/` is 19,440 lines (verified), under the BL7 threshold. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` untouched; no new blocking call; the bond path keeps its existing bounded
  timeouts. PASS (not applicable).

### Panic Safety & Fail-Closed
- New production code is `const fn` matches and one `?` on a pure verdict; no unwrap, expect,
  indexing or panic. No path reaches `Allow`/`PAM_SUCCESS`. PASS.

### Test Integrity & Anti-Weakening
- New tests can fail against plausible wrong implementations: a prefix/case-insensitive
  mapping, an advice for non-bond errors, a verdict returning `Denied` for root's loose store or
  for another non-root owner, a label containing `INVALID`, a known-key table drifting either
  way. No existing test is modified. PASS.

### Memory, Bounds & Secrets
- Every new text and advice is a `&'static str` on payload-free variants: no address, object
  path or bus message can enter; the test also scans for address shapes. No new allocation on
  untrusted input. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change; the new
  `crates/bluez-pairing/tests/bond_error_tests.rs` needs no dev-dependency. PASS.

### English-Only Policy
- All code, comments, docs and walkthrough are English. PASS.

## 4. Detailed Findings & Action Items

Re-review after the author applied findings 1-4 of the previous review (fingerprint
`247c923d...`). The full diff was re-read; the delta against the previous patch touches only
docs: ADR item (17) now says the phone side "follows in its own pull request as item (18)"
(previous finding 1 resolved); `Docs/PROXIMITY_TAP_UNLOCK.md` section 6 now lists walking away
and `unpair` (finding 2 resolved); the pairing table header says "shortened" (finding 3
resolved); spec 2.4 uses the matrix status "Done (owner, 2026-12-23)" (finding 4 resolved). No
code or test changed since the previous review.

1. **[SUGGESTION]** `AI/architect_spec_tap_unlock_hardware_findings.md` section 2.4: the status
   now reads `"Done (owner, 2026-12-23), GitHub #913)"` with an unbalanced closing parenthesis;
   drop the trailing `)` or write `(owner, 2026-12-23; GitHub #913)`.
2. **[SUGGESTION]** (carried over, for the Android PR) spec section 3 raises the Kotlin line cap
   1,200 -> 1,300 and migrates PTA8 needles under the owner's approval of 2026-12-23; that PR's
   review must confirm ADR item (18) records the approval and each PTA8 needle is replaced, not
   dropped.

## 5. Final Verdict

**VERDICT: APPROVED**

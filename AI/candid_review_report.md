# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `fix/pin-relay-verified-key`
- **Base (merge-base)**: `9b06446c`
- **Reviewed-Diff-Fingerprint**: `e8ebd30eb7b11e91943aef474b0e0afeb76b77b2471892904452bd2c383f6d4a`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_hwkey_pin_relay.md`, `AI/walkthroughs/502_pin_relay_verified_key.md`, `Docs/DAEMON.md`, `Docs/HWKEY_ADAPTER_CRATE.md`, `Docs/IPC_PROTOCOL.md`, `crates/daemon/src/hwkey_unlock.rs`, `crates/daemon/tests/it/hwkey_unlock_tests.rs`, `crates/daemon/tests/it/remote_unlock_permit_tests.rs`, `crates/hwkey-adapter/src/authenticator.rs`, `crates/hwkey-adapter/src/lib.rs`, `crates/hwkey-adapter/src/relay.rs`, `crates/hwkey-adapter/tests/it/relay_tests.rs`, `crates/hwkey/src/assertion.rs`, `crates/hwkey/src/challenge.rs`, `tests/invariants/src/hwkey_relay_contract.rs`
- **Read for how the change lands**: `crates/hwkey/src/record.rs`, `crates/hwkey-adapter/src/{removal_monitor,ctap2,transport,hid_authenticator,hidraw,random,mock}.rs`, `crates/hwkey-adapter/tests/it/fake_key.rs`, the relay call of `crates/daemon/src/dispatcher.rs`, GitHub #928

## 1. Executive Summary

Third pass, at the merge commit `c79927aa`. The change closes the reported hole: the device that receives the PIN hash is chosen by a silent assertion over a fresh random challenge, verified against the enrolled public key, and the same open descriptor is used afterwards.

The first pass left four MINOR findings and one SUGGESTION, the second pass two SUGGESTIONS. All seven are corrected and nothing is open. No production code of this change differs from the second pass.

**Merge of `origin/main` (`9b06446c`, #1031).** The merge commit was compared with an automatic merge of its two parents. Apart from this report it differs in three files only: the conflict of `AI/DECISIONS.md`, and the two corrections of the second pass. In `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md` and `Docs/IPC_PROTOCOL.md`, the files changed on both sides, a line count against the merge-base and both parents finds exactly the changes of each side: nothing lost and nothing extra. No conflict marker is left. The diff against `main` holds the 17 files of this change and nothing of #1031.

**This review was made by reading only.** The reviewer did not compile the workspace, did not run any test, clippy or `cargo deny`, and used no hardware. The gate script `scripts/candid_subagent.sh` was run on this report; its deterministic checks (Layer 1) passed on the committed change.

Acceptance criteria of #928:

| Criterion | Result |
|---|---|
| Echoed id with an invalid signature is not selected | Met (HWK46, HWK47). "Fails before the fix" is the author's statement, not checked |
| No PIN material exchanged with an unverified device | Met in code; HWK47 records the raw commands of the lying device |
| Lying device first: the genuine key is selected and unlocks | Met (HWK47, HWK48) |
| The probe costs no PIN retry | Met: HWK25 reads the count right after the probe, and HWK47 shows that the probe is one `getAssertion` |
| ADR and crate page describe the check and the inline limit | Met |

Corrections of the earlier passes:

| Finding | Correction | Checked |
|---|---|---|
| Retry assertions that proved nothing | HWK47 now asserts the exact commands of the genuine key (`02 04 06 06`); the HWK48 assertion and both matrix claims are gone | Right. These assertions were new in this branch, so nothing contractual was removed |
| ADR verdict wrong for some device orders | `first_holding` keeps `Unproven` once met, with a test; ADR, matrix, crate page and walkthrough follow | Right. A device that verifies later is still selected, because success returns first |
| Limit described only as inline | Four places now name any device that can forward the probe | Right |
| YubiKey not named in the ADR | Items (3) and (6) name it, and say that a key which does not count silent assertions is refused | Right |
| Stale comments, no ADR status | Both comments and the status line corrected | Right |
| `Docs/DAEMON.md` gave the verdict only for a lying device alone | It now says: when no key qualifies | Right |
| HWK49 looked only for the title of the ADR | It now finds the ADR entry and looks for the limit in it; the text it needs is in that entry | Right, stricter |

## 2. Test Changes (mechanical listing)

The search for removed or changed assertions matches only prose and doc comments. No new `ignore`, `should_panic` or tolerance, no inline test module.

- `test_hwk25_silent_probe_selects_the_key_holding_a_credential`: passes a store and a user instead of an id list. Same three assertions; the accepted case is stricter (signature checked).
- `TestOpener`, `NoKey`: new signature only.
- `MultiOpener` (used by `test_hwk34_*`): runs the production loop `first_holding`; the assertions of HWK34 are unchanged.
- `test_hwk30_adr_docs_and_matrix`: four matrix rows added, stricter.
- New: three `test_hwk46_*`, two `test_hwk47_*`, two `test_hwk48_*`, one `test_hwk49_*`.

No assertion that exists on `main` was weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Other ways to the key: `HidrawRelayOpener::open_holding` is the only production selection; info, retries, key agreement and the token request run on the key it returned. `soos-admin key enroll` still gives the PIN to a device it cannot verify, which is inherent to enrolment and out of scope. PASS
- Challenge: 32 CSPRNG bytes per probe, a private book, consumed once, bound to the user and to `Presence`, so the answer cannot be used for an unlock. PASS
- Answer without a credential id (one-entry list): accepted by the decoder, then refused by the signature check. PASS
- Device swapped during the PIN entry: the verified descriptor is kept; nothing is opened again. PASS
- Genuine key refused by the counter: the store is read before the key signs, so a concurrent commit of the removal monitor stays below the new counter. PASS for keys that count silent assertions or always report zero; the other case is documented.
- `Unproven` kept over later errors: a lying device followed by a genuine key that times out now reads as `Deny` / `PolicyRefused` instead of `Unavailable` / `Timeout`. Both are `PAM_IGNORE`, and the hostile device is the more useful thing to log. The ADR says so. PASS
- Several keys or users: only active credentials of the requesting user are named; another honest key answers `NoCredentials` and is passed over. PASS

### PAM Concurrency & Deadlines
- `crates/pam` is untouched. The selection keeps the 3 s bound; the 5 s challenge lifetime cannot expire first. A silent hostile device can use the whole bound and the login falls back to the password (documented). PASS

### Panic Safety & Fail-Closed
- No `unwrap`, `expect` or indexing in the new production code. `Unproven` maps to `Deny` / `PolicyRefused`; every other error stays a refusal. No path to `Allow` was added: `verify_unlock` and `commit_unlock` are unchanged. PASS

### Test Integrity & Anti-Weakening
- By reading: dropping the verification fails HWK46 and HWK47; a fixed challenge fails the recorded-answer test; skipping the counter rule fails `test_hwk46_the_stored_record_decides`; returning the last error fails the new case of `test_hwk47_lying_devices_alone_select_nothing`; an extra PIN command to the genuine key fails the request list of HWK47. PASS
- HWK49 now fails when the limit is deleted from the ADR entry. PASS

### Memory, Bounds & Secrets
- At most four devices, taken lazily; a refused one is dropped before the next is opened. Nothing sensitive is logged. PASS

### Supply Chain & Automation
- No manifest, workflow or script changed. PASS

### English-Only Policy
- PASS

## 4. Detailed Findings & Action Items

None open.

Firmware statement of the walkthrough, read in the first pass in the public sources of pico-fido v8.0, OpenSK, Solo 1 and the Nitrokey fido-authenticator: each signs a silent assertion for an allowed credential and advances its counter. The last three were read on their current main branch, not on a release.

## 5. Final Verdict

**VERDICT: APPROVED**

No finding is open. Not checked: compilation of the workspace, test results, the red-first claim, real keys (YubiKey included), and the scan order of two devices.

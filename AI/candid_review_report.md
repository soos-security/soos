# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/proximity-pairing`
- **Base (merge-base)**: `21f79fa0`. This re-review follows the first review at fingerprint `fee2dfca…`, which requested changes. The branch has since been rebased onto `origin/main` with #822 (hwkey) and carries the fix commits `1d5d793b`, `c0eca47d` and `84a4afdc`.
- **Reviewed-Diff-Fingerprint**: `cfd997cc609f306d530561f0dcb551f19bc24b803e3f1b9a5fe1ca537952dcf3`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`,
  `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_proximity_pairing.md`, `AI/walkthroughs/409_proximity_pairing_and_calibration.md`,
  `Cargo.lock`, `Cargo.toml`, `Docs/BLUEZ_PAIRING_CRATE.md`, `Docs/DAEMON.md`,
  `Docs/PROXIMITY_CRATE.md`, `Docs/PROXIMITY_PAIRING.md`, `Docs/README.md`,
  `crates/admin-cli/{Cargo.toml,src/args.rs,src/lib.rs,src/main.rs,src/proximity.rs,src/proximity_pair.rs,tests/proximity_pair_tests.rs}`,
  `crates/bluez-pairing/{Cargo.toml,src/lib.rs,src/zbus_client.rs}`,
  `crates/daemon/{src/main.rs,src/proximity/bluez.rs,src/proximity/gate.rs,src/proximity/store.rs,tests/it/proximity_gate_tests.rs}`,
  `crates/proximity/{src/calibration.rs,src/gatt.rs,src/lib.rs,src/record.rs,tests/it/calibration_tests.rs,tests/it/main.rs,tests/it/record_tests.rs}`,
  `tests/invariants/src/{lib.rs,presence_unlock_contract.rs,proximity_pairing_contract.rs}`

## 1. Executive Summary

All four findings of the first review are fixed in the production code, and the contract tests
are extended rather than relaxed.

- **MAJOR.** `unpair` and the daemon monitor now look the device up through one bounded `GetManagedObjects`, matching on `Address` and a stable `AddressType`. `DeviceHandle::from_address` is removed.
  - In `unpair`, a device that BlueZ does not know is reported as `DeviceNotFound` and the command exits with 1.
  - In the daemon, the resolved object path is cached and the cache is cleared on `UnknownObject` or on a connection reset.
- **MINOR-1.** A failed bond, whether the code was refused, the bond errored or it timed out, now leads to a best-effort `remove_bond`. The one exception is BlueZ `AlreadyExists`, where the bond is kept because `pair` did not create it.
- **MINOR-2.** The key goes through `p256::PublicKey::from_sec1_bytes` before `DevicePublicKey::from_sec1_uncompressed`. An off-curve point is therefore refused.
- **MINOR-3.** A stdin that is not a terminal is refused. The answer is read by a loop of `poll` and `read` that waits only for the time left, with a 64-byte cap and no `read_line`.

The rest of the diff is unchanged from the first review, apart from rebase context.

The narrow tests pass:

| Target | Passed |
|---|---|
| `soos-proximity` and `soos-bluez-pairing` | 65 |
| `soos-admin-cli --test proximity_pair_tests` | 16 |
| `soos-daemon --lib proximity::bluez` | 3 |
| `soos-daemon --test it pxy3` | 2 |
| `soos-invariants pxy` | 18 |
| `soos-invariants pau` | 19 |
| `soos-invariants forbid_unsafe` | 7 |

## 2. Test Changes

- **Against main:** no `^-` assertion lines and no `#[ignore]` or `should_panic` additions. Every test file of this slice is new, so nothing that exists on main is weakened.
- **Assertion changes between the reviewed series and the fixed series**, each tied to a finding:
  - **PXY35:** the refused-code, phone-refusal and timeout cases move into `test_pxy35_failed_bond_is_removed_and_stores_nothing`.
    - Their assertion changes from `removed.is_empty()` to `removed == [handle]`. This is required by MINOR-1 and is stricter, because it asserts that the removal happens.
    - A `bond call fails` case is added.
    - The pre-bond cases keep `removed.is_empty()`.
    - A new test, `test_pxy35_existing_bond_reported_by_bond_is_kept`, guards the `AlreadyExists` exception.
  - **Key fixture:** the key is now the P-256 generator point, which is required once the curve check exists (MINOR-2).
    - The secret-redaction lists swap the old key digits (`5a5a`) for the new ones (`6b17d1` / `6B17D1`). In the failure list `5a5a` is kept, so coverage is preserved.
    - An `off-curve key` case is added (`off_curve_key()`, the old 0x5A pattern).
  - **PXY36:** the expected removed path is now `STORED_OBJECT` (`dev_6E_…`), a private-address path that differs from the stored identity address. This is required by the MAJOR finding.
    - The test now also asserts the call order `["device_for_address", "remove_bond"]`, which is stricter.
    - A new test, `test_pxy36_unpair_reports_a_bond_bluez_does_not_know`, covers an unknown device and a failed lookup. It expects `Err`, exit code 1, no bond removal and no address in the summary.
  - **Unit test in `bluez-pairing/src/lib.rs`:** the `from_address` cases are replaced by `from_object_path` cases, because the function was removed (MAJOR). A test of `is_identity_match` is added.
  - **Daemon `device_path_uses_the_bluez_object_form`:** the test keeps its name and now checks `find_device_object` on the plain public-address case. A new test, `device_object_is_found_by_address_not_by_path`, covers four cases:
    - a path naming the private address;
    - a path naming the identity address whose properties say otherwise;
    - a bonded object preferred over an unbonded one;
    - another adapter's objects ignored.
  - **PXY39:** the invariant gains static guards: `device_for_address(` and `DeviceNotFound` are present, the curve check is present, `fn from_address` is gone, the daemon calls `GetManagedObjects` and builds no `/dev_{` path, and `read_answer_within` uses `isatty` and `poll(` with no `read_line`.
- **Allow-list merges after the rebase:**
  - `test_business_crates_forbid_unsafe_code` holds 35 unique entries, with `bluez-pairing` after `hwkey` and `hwkey-adapter` (34 -> 35). `project-facts.md` says 35 and lists the crate.
  - The PAU zbus `ALLOWED` list has 5 entries.
  - The commit message of `84a4afdc` says "(33)", but the files are correct. That text disappears when the branch is squash-merged.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **MAJOR fix, `unpair`.**
  - *Phone bonded under an RPA, `bluetoothd` not restarted.* The object `dev_<RPA>` has `Address` = identity, so it is found and removed. **PASS.**
  - *After a `bluetoothd` restart.* The object becomes `dev_<identity>` and is still found by its properties. **PASS.**
  - *Two objects carry the identity address.* With exactly one bonded, that one is chosen; otherwise the result is `Malformed`, which is reported and exits 1. **PASS.**
  - *A resolvable private address with the same text.* It does not match, because the `AddressType` must be public or static random. **PASS.**
- **MAJOR fix, daemon `device_rssi`.**
  - *Device not known yet.* The monitor returns `Ok(None)` (no reading) and resolves the device again on the next reading. **PASS.**
  - *A stale cached path.* `UnknownObject` or `InvalidArgs` clears the cache. **PASS.**
  - *A connection reset.* It clears the cache. **PASS.**
  - *A malformed reply.* It triggers a reset and returns `Malformed`. **PASS.**
  - *Bounds.* Only the first 256 objects are inspected.
- **MINOR-1 fix.** A bond `Timeout` from either the inner deadline or the outer `run` is followed by `remove_bond(device)` on the handle from the scan, so the half-made bond is removed. BlueZ `AlreadyExists` keeps the old bond, which matches the documented rule "`pair` never removes a bond it did not create". **PASS.**
- **MINOR-2 fix.** The key is refused unless `from_sec1_bytes` succeeds and it has 65 bytes starting with 0x04. That accepts only uncompressed points on the curve and rejects the identity point. **PASS.**
- **Re-check of the first-review items.** Numeric comparison is still the only path to `BondMethod::NumericComparison`. The agent still checks the sender and the device and keeps its method allow-list. The "exactly one phone" rule and the identity-address rule are unchanged. The calibration clamps are unchanged: `near` within −90..=−45, `away` = `near` − 12, desk median at least −82. The record decode is strict for v1 and v2. **PASS.**

### PAM Concurrency & Deadlines

`crates/pam` is untouched. The only daemon change is inside the proximity BlueZ adapter, and each of its calls is still bounded by `BLUEZ_CALL_TIMEOUT_MS`. **PASS.**

### Panic Safety & Fail-Closed

- No `unwrap` or `expect` in production code. The new code uses `get`, `checked_add`, `saturating_*` and `?`.
- An unknown device gives the daemon no reading, and the existing gate rules then apply.
- `unpair` never reports success for a bond it could not find.

**PASS.**

### Test Integrity & Anti-Weakening

Section 2 explains every changed assertion by a finding. Each change is at least as strict as before, and new negative cases were added. **PASS.**

### Memory, Bounds & Secrets

- **Bounded calls.**
  - `device_for_address` is bounded by 2× `CALL_TIMEOUT_MS`.
  - The answer loop never blocks past its deadline: each `poll` waits only for the time left, and each `read` follows a readiness report.
- **No secrets exposed.**
  - `DeviceNotFound` carries no payload.
  - The cached daemon path is never logged.
  - No address, key or code appears in errors (the tests assert this).

**PASS.**

### Supply Chain & Automation

`p256` is a workspace dependency already in the lock file; admin-cli only adds an edge to it. There is no CI or script change. **PASS.**

### English-Only Policy

The added lines contain no non-English text. **PASS.**

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/daemon/src/proximity/bluez.rs` `device_object`: while BlueZ does not know the phone, every reading issues a full `GetManagedObjects`. Each call is bounded, but nothing throttles them. Caching a short-lived "not found" result would cut bus traffic on a PC with many cached devices.
- **[SUGGESTION]** `crates/daemon/src/proximity/bluez.rs` `find_device_object`: when several bonded objects match, the first in `HashMap` order wins. The pairing-side `pick_device` reports that case as ambiguous instead. The case is very unlikely, but aligning the two would be cleaner.

No CRITICAL, MAJOR or MINOR findings.

## 5. Final Verdict

**VERDICT: APPROVED**

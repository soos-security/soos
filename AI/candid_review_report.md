# Candid Review Report

- **Date**: 2026-12-20
- **Target Branch**: `fix/tap-unlock-cached-path-check`
- **Base (merge-base)**: `56cd85fd`
- **Reviewed-Diff-Fingerprint**: `5650b95273fb4eed0c5daa220ebaee9ee2e496eeafae7d0a1482be4cc9da91bf`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/462_tap_unlock_cached_path_check.md`,
  `Docs/PROXIMITY_TAP_UNLOCK.md`, `crates/daemon/src/proximity/bluez.rs`

## 1. Executive Summary

Review follow-up of the tap unlock PC side (GitHub #684, merged in #887). The tap characteristic
path cache of `ZbusBluez` moves from a `HashMap<UUID, path>` to a private `TapPathCache` keyed by
(device object path, UUID) that keeps only the current device's entries. A cache hit is now used
only after one bounded `Properties.Get(GattCharacteristic1, "UUID")` through the existing `call`
helper and the pure check `cached_tap_path_verified` (strict child of the device object, UUID equal
ignoring ASCII case). A refused hit forgets the UUID and falls back to the unchanged
`GetManagedObjects` resolution. The production logic is correct and fails closed, and no existing
test is touched. The first review pass found one MAJOR problem: the new test module used `.expect(`
but allowed only `clippy::unwrap_used`, so the workspace `clippy::expect_used = "deny"` would have
failed the CI clippy gate. The author added `clippy::expect_used` to the module's `#[allow(...)]`,
changed no assertion, and regenerated the patch, so this report covers the new fingerprint. No open
findings remain.

## 2. Test Changes

Mechanical listing over `target/candid_diff.patch`:

- Test files touched: none by path. The patch adds a new inline module `tap_path_cache_tests` at the
  end of `crates/daemon/src/proximity/bluez.rs`. The `AI/VERIFICATION_MATRIX.md` and walkthrough
  matches are documentation.
- Removed or changed assertions (`^-` lines with `assert`, `#[test]`, `proptest!`, `should_panic`):
  none. The only removed lines are production code: the old `HashMap<&'static str, String>` field,
  the early `cached` lookup, the unverified `return Ok(path)`, `insert(uuid, ..)` and
  `remove(uuid)`.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests`: the existing `mod tests` of `bluez.rs` is unchanged. One new module,
  `mod tap_path_cache_tests`, is added.

No test weakening. PTU29 to PTU31 are new criteria, and each has a matrix row.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scenario: after a re-pair, the cache still holds the old device's path. The lookup now runs after
  `device_object` and is keyed by the current device, so the old entry misses. `insert` also runs
  `retain` on the current device first, so stale entries are evicted (PTU29). PASS.
- Scenario: BlueZ re-enumerated the GATT database, and the cached path now names another
  characteristic. The `UUID` read returns the other UUID, so `cached_tap_path_verified` is false and
  the code forgets the entry and resolves it again (PTU30, PTU31). If the object vanished, `Get`
  fails with a method error, which is mapped to `false` and handled the same way. PASS.
- Scenario: a prefix look-alike (`dev_..._55` against `dev_..._551/...`) or the device object
  itself. The check strips `device`, then requires `/` and a non-empty rest. This is stricter than
  `find_characteristic`, which uses the `"{device}/"` prefix. PASS.
- Scenario: a transport failure or timeout on the `Get`. `call` already ran `reset()`, which clears
  the slot, the device and the whole cache, and `Err(error)` is returned. Nothing stale survives.
  PASS.
- Scenario: a non-string or malformed reply. `deserialize::<OwnedVariant>()` fails, or the value
  does not match `Variant::Str`, so the hit is refused. PASS.
- Scenario: a race between two tap steps. The mutex is released between `get`, the call and
  `forget`/`insert`. The worst case is a redundant resolution. A path that goes stale after the
  check makes the next GATT call fail, and `forget_tap_path` handles that. A wrong characteristic
  cannot unlock anyway, because the grant depends on the signed challenge answer checked in
  `tap_unlock.rs`. PASS.
- `forget_tap_path` keeps its meaning: it drops every entry of the UUID. `reset` uses `clear`. No
  other consumer of `tap_paths` exists outside `bluez.rs`, and the invariant
  `proximity_pairing_contract` (`"GetManagedObjects"` present, no `/dev_{` path built) still holds.
  PASS.

### PAM Concurrency & Deadlines
- No file under `crates/pam` changes. In the daemon, the new call goes through `self.call`, which
  is bounded by `tokio::time::timeout(BLUEZ_CALL_TIMEOUT_MS)` and the zbus `method_timeout`, inside
  the driver's 2 s `TAP_CALL_TIMEOUT_MS`. A slow chain becomes a failed read, never an unlock. The
  `test_pxy21_bluez_backend_uses_pinned_bus_and_deadlines` contract is unaffected. PASS.

### Panic Safety & Fail-Closed
- Production code has no `unwrap`, `expect`, indexing or `panic!`. `is_ok_and` and `is_some_and`
  are used. Every error and refusal falls to `false`, then forget and re-resolve, or to `Err`. Only
  one `return Ok(path)` exists on the hit path, and it is guarded by `verified`. No error becomes a
  grant. PASS.

### Test Integrity & Anti-Weakening
- PTU29 fails against a UUID-only key: the "another device misses" and `len() == 1` eviction
  assertions catch it. PTU30 fails against a plain `starts_with(device)` check (look-alike, device
  itself) and against a check that ignores `reported` (other UUID, number). PTU31 is a source-order
  check, the usual pattern of the repository. The split on `"\n    }\n"` isolates the function
  body correctly, because inner blocks close at deeper indentation. PASS.
- Lint scenario: the clippy gate (`--all-targets -D warnings`, `expect_used = "deny"` in the
  workspace lints, no `clippy.toml`). In the first pass, `.expect(` at `bluez.rs:824` was not
  allowed: MAJOR. Resolved: the module attribute is now `#[allow(clippy::unwrap_used,
  clippy::expect_used, reason = "unit test")]`, matching the precedent of `dead_man.rs`. No
  assertion changed, and the production hunks are byte-identical to the first pass. PASS.

### Memory, Bounds & Secrets
- The cache holds at most one device's entries, one per tap UUID (two UUIDs), and stays bounded.
  The `Get` reply is a single variant. No log call is added, and no address, path, key or nonce is
  logged. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook changes. PASS.

### English-Only Policy
- Code comments, the doc section, the matrix rows and the walkthrough are all in English. PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR, RESOLVED]** `crates/daemon/src/proximity/bluez.rs` (`tap_path_cache_tests` attribute):
  the `.expect(` in PTU31 is no longer denied, because `clippy::expect_used` now appears in the
  module's `#[allow(...)]`. Verified in the regenerated patch.
- **[SUGGESTION]** `TapPathCache::get` allocates a `String` for each lookup to build the tuple key.
  This is negligible for two entries and needs no action.

## 5. Final Verdict

**VERDICT: APPROVED**

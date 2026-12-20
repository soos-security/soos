# Walkthrough 462 — Tap unlock: re-check the cached characteristic path

- **Date**: 2026-12-20
- **Issue**: GitHub #684 (review follow-up of the PC side merged in #887) — **Branch**: `fix/tap-unlock-cached-path-check`
- **Doc**: `Docs/PROXIMITY_TAP_UNLOCK.md` §2 "Characteristic path cache"
- **Matrix criteria**: PTU29–PTU31 (new)

## 1. Problem

`ZbusBluez::tap_characteristic` cached the GATT characteristic object path keyed only by the characteristic UUID
and returned it on a hit without any check. After a re-pair (new device object), another paired device, or BlueZ
re-enumerating the GATT database on reconnect, the cached path could be stale or, worse, name the characteristic of
another device or another characteristic. `forget_tap_path` only dropped the entry after a failed call, which is too
late when the stale object still answers.

## 2. Spec

- `TapPathCache` (private to `bluez.rs`): `HashMap<(device object path, &'static str UUID), path>`. `insert` drops
  every entry of another device first, so the cache holds at most one entry per tap UUID. `forget(uuid)` drops the
  entries of one UUID, `clear` everything (connection reset).
- `cached_tap_path_verified(device, path, uuid, reported) -> bool` (pure): `path` is a strict child of `device`
  (`<device>/` followed by a non-empty rest, so `dev_..._55` never matches `dev_..._551/...`), `uuid` is not empty,
  and `reported` is a string equal to `uuid` ignoring ASCII case (the rule of `find_characteristic`).
- `tap_characteristic`: connect, resolve the device object, `Device1.Connect` (unchanged), then on a cache hit for
  (current device, UUID) one `Properties.Get(org.bluez.GattCharacteristic1, "UUID")` through the bounded `call`
  helper (`BLUEZ_CALL_TIMEOUT_MS`, zbus `method_timeout`). The path is returned only when the reply deserializes and
  `cached_tap_path_verified` accepts it. A BlueZ method error, a malformed reply or a refused check forgets the UUID
  and falls back to the full `GetManagedObjects` resolution; a transport failure or timeout returns the error (the
  helper already reset the connection and the whole cache). A fresh resolution is stored under the current device.
- Fail closed: no path leaves `tap_characteristic` unverified. `tap_unlock` stays off by default; nothing else of the
  driver changes.

## 3. Cost

One extra bounded round trip per tap step on a cache hit. The driver's `TAP_CALL_TIMEOUT_MS` (2 s) still bounds
each step; a hit that fails the check and falls back can take up to five BlueZ calls of 500 ms each, in which case
the step times out as a failed read (no unlock) and the next step resolves the path afresh.

## 4. Tests (new module `tap_path_cache_tests` in `crates/daemon/src/proximity/bluez.rs`)

- PTU29 `test_ptu29_cache_is_keyed_by_device_and_uuid`: another device misses; a new device evicts the old one's
  entries; one entry per (device, UUID); `forget` and `clear`.
- PTU30 `test_ptu30_cached_path_verification`: accepts the right UUID in either case; refuses another device, a
  prefix look-alike, the device object itself, an empty child, another UUID, an empty UUID, a non-string value.
- PTU31 `test_ptu31_cache_hit_is_verified_before_use`: source order in `tap_characteristic`: cache lookup, then the
  `UUID` `Get` through `self.call(`, then `cached_tap_path_verified`, then the `GetManagedObjects` fallback; a refused
  entry is forgotten; the insert is keyed by the device; one early return.

Red phase: the three tests did not compile before `TapPathCache` and `cached_tap_path_verified` existed. No existing
test was changed.

## 5. Open

Hardware validation of the BlueZ GATT calls against a real phone (unchanged, #684).

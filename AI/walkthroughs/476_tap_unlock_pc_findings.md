# Walkthrough 476 — Tap unlock hardware run: the PC findings

- **Date**: 2026-12-23
- **Issue**: GitHub #913 (findings 3, 4 and 5; the phone findings 1 and 2 are a separate pull
  request) — **Branch**: `fix/tap-unlock-pc-findings`
- **ADR**: 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone", item (17)
- **Spec**: `AI/architect_spec_tap_unlock_hardware_findings.md` (sections 1, 2 and 4)
- **Matrix criteria**: PTH1–PTH4 (hardware evidence), THF1–THF4

## 1. The hardware run

On 2026-12-23 the owner ran the proximity pairing and the tap unlock on real hardware for the
first time: a NixOS PC (kernel 6.18, BlueZ 5.86, Intel adapter, soos `28bb6740` with
`[proximity] tap_unlock = true`) and a OnePlus Open CPH2551 on Android API 37 with the
release-signed APK of `bd01204a`. It worked end to end: the bond with the six-digit comparison,
the key read and the calibration (second attempt), `uncertain` then `near` after the daemon
restart, and a locked session unlocked by a tap on "Unlock <PC>?" and a fingerprint, with no
network involved. The matrix records exactly that as PTH1–PTH4 (status "Done (owner)", the agent
never uses the connected phone); everything the run did not cover stays open (Android 12, 13
and 14, the StrongBox and TEE paths, the activity notice on a second device, the shared limit,
walking away, `unpair`).

## 2. Finding 3: "bonding failed" said nothing

The first `pair` failed with `Bluetooth: bonding failed`: the phone showed no request, the link
went up and down, and the next attempt worked unchanged. Every BlueZ error of `Pair` other than
the rejected, already-bonded and timeout ones fell into that one text.

- `soos-bluez-pairing` gains the pure `bond_error(name)`, the whole mapping of an exact BlueZ error
  name: the three existing classes unchanged, plus `AuthenticationFailed`,
  `ConnectionAttemptFailed`, `NotReady` and `InProgress` with their own payload-free variants
  (`bonding failed: authentication failed`, `… the connection attempt failed`, `… the Bluetooth
  adapter is not ready`, `… another pairing is already in progress`). Any other name keeps
  `BondFailed` and its text `bonding failed`, so the existing tests hold. The owner's own refusal
  of the code is still decided first in `zbus_client::bond_async`.
- `PairingError::advice` gives one fixed sentence per bond class saying what to try, each naming
  `sudo soos-admin proximity pair`; `PairError::advice` forwards it and `soos-admin` prints it as
  a `[HINT]` line under the error. Texts and advice are `&'static str` on payload-free variants:
  no address, object path or bus message can enter them (THF1 checks for address shapes, paths
  and BlueZ error names).

## 3. Finding 4: a false warning for the tap keys

The daemon logged "daemon.toml key 'proximity.tap_unlock' is not recognized and is ignored" (and
the same for `tap_unlock_user`), then applied both. The warning's table `KNOWN_DAEMON_KEYS`
(GitHub #522) had not been updated when #684 added the keys to `ProximityConfigFile`.

- The new invariant `daemon_known_keys_contract` reads `crates/daemon/src/config.rs`, takes the
  fields of each `*ConfigFile` struct and compares them with its table entry both ways (a key
  read but unknown, a key known but not read). It refuses `rename`, `alias` and `flatten` in those
  structs so that the field name is the key, and checks that every table of the warning is
  covered except the two stated out of scope (`pipeline.thresholds`, transparent over the policy
  crate's struct, and `camera`, which has its own parser).
- Run against `main`, it failed for the two tap keys and for one more:
  `[pipeline.face_backoff] password_required_vetoes` (GitHub #507) was read and applied but warned
  about too. The fix adds the three keys to the table; nothing else in the daemon changes
  (eight more lines in `config.rs`; the crate is at 19,440 lines, 560 under the BL7 threshold).
- `config_known_keys_913_tests` loads a `daemon.toml` with every `[proximity]` key and checks no
  "not recognized" warning appears and both tap keys are applied; a misspelt `[proximity]` key is
  still a hard error (`deny_unknown_fields` unchanged).

## 4. Finding 5: `INVALID` without root

`soos-admin proximity status` run by a user printed `Pairing: INVALID (the daemon refuses this
store)` once a phone was paired. The store directory check required the directory to be owned by
the **effective** uid: for a user, root's `0700` `/var/lib/soos/proximity` failed that check and
was read as untrusted.

- The pure `store_dir_verdict(owner, mode, euid)` now decides: the caller's own `0700` directory
  is trusted; root's `0700` directory is `Denied` for any other user, which the report shows as
  `unknown (permission denied; run as root)`, the wording of the `Monitor:` line; anything else
  (a loose mode, another owner) stays `Untrusted`, so a store the daemon would refuse is still
  `INVALID` for every caller, root included.
- A test cannot create a root-owned directory without root, so THF3 pins the verdict function
  over the owner, mode and caller combinations, and the label.

## 5. Tests and checks

- New: `crates/bluez-pairing/tests/bond_error_tests.rs`,
  `crates/admin-cli/tests/it/proximity_findings_913_tests.rs`,
  `crates/daemon/tests/it/config_known_keys_913_tests.rs`,
  `tests/invariants/src/daemon_known_keys_contract.rs`. No existing test was edited.
- Red first: the invariant failed for `tap_unlock` and `tap_unlock_user`; the other new tests did
  not compile without the new API.
- Locally, `proximity_status_tests::test_pxy20_cli_status_is_read_only` fails on this host only
  because a real daemon publishes a root-only `/run/soos/proximity-status` (the runtime view is
  then "unknown"); it does not depend on this change and passes in CI.

## 6. Docs

`Docs/PROXIMITY_PAIRING.md` (the bond error table with the advice, "Checking the pairing"),
`Docs/BLUEZ_PAIRING_CRATE.md` (`bond_error`, `advice`, the full variant list),
`Docs/PROXIMITY_TAP_UNLOCK.md` (section 6 narrowed to what the run did not cover, section 7 the
run and these fixes), ADR item (17), matrix rows PTH1–PTH4 and THF1–THF4.

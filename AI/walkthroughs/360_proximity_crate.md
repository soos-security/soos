# Walkthrough 360 — BLE proximity token foundation: ADR and the `soos-proximity` crate

- **Date**: 2026-12-12
- **Issue**: GitHub #682 (part A of the proximity epic #681) — **Branch**: `feat/proximity-crate`
- **Decisions**: no owner decision section exists for #682 or #681; open choices decided under the owner's delegation of 2026-12-10 (follow the issue's recommendation, safest option); ADR 2026-12-12 "BLE Proximity Token Foundation"
- **Matrix criteria**: PXY1–PXY15

## 1. Context

The proximity epic uses the owner's phone as a Bluetooth Low Energy token: a gate on face and presence unlock and a
walk-away lock (#683), then an explicit, signed unlock from the phone or a watch (#684). #682 is the base: an ADR, a
pure crate, a BlueZ adapter, pairing with the Android app and the proximity state in `soos-admin` and the GUI. It is
too large for one coherent change, so this walkthrough delivers its first slice: the ADR that fixes the rules and the
pure, hardware-free crate every later slice builds on.

## 2. Change

- **ADR** (`AI/DECISIONS.md`): proximity alone never unlocks; threat model (relay, spoofed address, lost phone,
  Bluetooth off); gates fail closed on `Uncertain`; the adapter runs in `soos-daemon` (no new process or socket);
  storage `0600` root-owned under `/var/lib/soos/proximity/`, at most one device first, purged on uninstall; nothing
  but state-transition enums is ever logged; the challenge wire format of #684; the epic's four open questions
  decided as the safest option.
- **`crates/proximity`** (`soos-proximity`, `std` only, `#![forbid(unsafe_code)]`):
  `device` (fixed-size `PairedDevice`, address and key redacted in `Debug`), `config` (validated thresholds,
  hysteresis, dwell, timeout), `filter` (`RssiFilter`, moving median on a fixed 15-entry array), `machine`
  (`ProximityMachine` `Near` / `Uncertain` / `Away`), `challenge` (71-byte `ProximityChallenge`, 64-byte
  `ChallengeSignature`). One test binary, `tests/it`.
- **Invariants**: `proximity_crate_contract` (PXY12–PXY15); the crate joins
  `test_business_crates_forbid_unsafe_code` (18 → 19); the PAM resolved-graph invariant now also refuses
  `soos-proximity` and every D-Bus or Bluetooth client crate.
- **Docs**: `Docs/PROXIMITY_CRATE.md` (indexed in `Docs/README.md`), `AI/MOCK_STRATEGY.md` section, workspace trees
  of `AGENTS.md` and `AI/ARCHITECTURE.md`, project facts.

## 3. TDD record

1. Tests first: `crates/proximity/tests/it/*` against an empty `lib.rs` — compile failure on every missing item (red).
2. The invariant contract and the PAM graph extension, then the implementation; all 26 crate tests passed on the
   first green run, then clippy `-D warnings` (`as_chunks`, a `const` assertion in a new test).

## 4. Design notes

- The dwell is measured from the first sample of an unbroken run on the right side of a threshold; a band sample
  breaks the run. Every transition into `Near` or `Away` is therefore at least the matching dwell after the previous
  transition, and the absence timeout is never shorter than the away dwell, so the property "never flaps faster than
  the dwell" holds for samples and silence alike.
- An adapter failure is not evidence of absence: it reads `Uncertain`, and silence cannot turn it into `Away` until
  the adapter answers again. A gate treats `Uncertain` like `Away`, so this is still fail closed.
- The filter takes the lower middle of an even count, the weaker reading, so a short window never errs towards
  `Near`.

## 5. Still open on #682

The BlueZ adapter in `soos-daemon` and its mock with the deadline test, `soos-admin proximity pair|unpair|status`,
the Android foreground service and GATT characteristic, the state in `soos-admin` and the GUI, the purge of the
pairing directory, and the `cargo build --timings` critical path (no crate depends on `soos-proximity` yet, so the
critical path is unchanged by this slice).

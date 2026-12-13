# Plan Evaluation Report
- **Date**: 2026-12-13 (final re-evaluation, revision 3)
- **Issue**: GitHub #743 follow-up — Part 5 "UPower keyboard backlight fallback" (§5.0–5.15 of `AI/architect_spec_intruder_alarm.md`)
- **Branch**: `feat/lights-upower-keyboard` (revision 3 commit `a03351df`; revision 2 `0b25f7aa`; revision 1 `2d65b7fc`)
- **Base commit**: `336bd88a` (`origin/main`)

## 1. Coverage Matrix

| Requirement | Spec element | Status |
|---|---|---|
| Owner decision 2026-12-12: blink a white UPower backlight that OpenRGB does not drive, restore it afterwards | §5.3–5.5, L3, L6, ITA57–59 | Covered |
| QK1 owner ruling 2026-12-13: only a driven type-19 (laptop) OpenRGB device suppresses the UPower blink; type 5 never does | §5.0, §5.3, §5.6–5.8, L1, L7, L11, ITA57, ADR, §5.12 | Covered and consistent |
| Tokio-free lights, crate granularity, forbid-unsafe, exact dependency sets (`thiserror` + `nix`) | §5.1, invariants, ITA61 | Covered |
| Bounded client against hostile bus data from any local uid | §5.2 (step 1 and 2, Matching), K2, K4, K11, ITA55/56 | Covered |
| Exact restore, crash and reboot replay, carry consistent with Part 3b | §5.5, L9, ITA59 | Covered |
| Owner rule: nothing audible | E-K1/E-K2 use a hand-written signal file | Covered |

## 2. Resolution of Findings

| Finding | Status |
|---|---|
| F1 QK1 ruling | Resolved (revision 2) |
| F2 cross-uid signals | Resolved (revision 2, completed by F12 in revision 3) |
| F3 carry | Resolved (revision 2) |
| F4 connect deadline via safe `nix` `SO_SNDTIMEO` | Resolved (revision 2) |
| F5–F11 | Resolved (revision 2) |
| F12 unsolicited headers validated | **Resolved.** Classification uses only the 16-byte fixed header (endianness byte for the lengths, type). Every type other than 2 or 3 is discarded whole by streaming, unparsed and unvalidated, and counted in `MAX_SKIPPED_BYTES`. Strict checks apply to replies only. K2 is narrowed to replies. K4 adds a 4 KiB path, an `a{sv}` unknown field, an 8 KiB field array, type 9, a method call to us and version 2, each followed by the reply → `Ok` with the connection still usable. |
| F13 carry false positive | Resolved (documented in §5.5 and `Docs/LIGHTS_CRATE.md`) |

The endianness byte check (`l`/`B`, else `Protocol`) on unsolicited messages is acceptable. Both `dbus-daemon` and `dbus-broker` validate the endianness before forwarding, so a peer cannot get another value through the bus, and the lengths cannot be read without it.

## 3. The Kept Edge: One Unsolicited Message Declared Over 1 MiB

What happens, from the spec text:
1. The call returns `Protocol`, and the connection becomes unusable (§5.2 "Deadlines").
2. The driver checks the stop flag, reconnects once and retries the current level (§5.4 "Errors"). A second failure drops the backlight for this activation (INFO).
3. A dropped backlight is still restored at the end, on a fresh connection (§5.5).
4. If the restore also fails, the entry stays in the 0600 record, and the replay retries at start and on the idle tick with back-off up to 300 s, within 7 days (§5.5).

Can another local user suppress the blink or prevent the restore? Yes. They can watch the broadcast `NameOwnerChanged` to learn each new unique name and send one large signal per connection. However:
- **No new capability.** The same user can already reach `Timeout` by flooding until the deadline (K11), even with an unlimited skip cap. A cap at 32 MiB (the bus maximum) would only change `Protocol` into `Timeout` at more cost to us.
- **Nothing gained over K1.** Per K1 (verified on this host: no polkit action, default-context send allowed), any local process can call `SetBrightness` directly and set the keyboard to any level at any time. Blocking soos's blink or restore gives an attacker nothing it does not already have.
- **Fail-safe stays intact.** No unbounded allocation or wait, and the OpenRGB drivers are unaffected. The record is never lost by the attack. The worst case is the keyboard at 0 or max until the attacker stops (bounded by 7 days), which equals K1.

**Verdict on the edge: acceptable, no change required.** One editorial note (non-blocking, may be folded in by the developer or traceability phase): K11 should name the single over-cap message next to the flood and cite K1 as the reason the residual is accepted.

## 4. Pillar Analysis (revision 3)

- **Pillar 1, architecture and threat model: PASS.** Scenario: a hostile header on a signal → discarded unparsed, and the reply is still matched. Scenario: a stray reply → only a callee can send one (`send_requested_reply`); strict parse, discarded on serial mismatch. Scenario: a type-19 device appears mid-alarm → hand-over bounded at ≤ 4 s.
- **Pillar 2, deadlines: PASS.** Connect ≤ 500 ms via `SO_SNDTIMEO`; call ≤ 500 ms on reads and writes; start ≤ 2 s; restore ≤ 3 s; stop ≤ 10 s; driver stop ≤ 600 ms < `DRIVER_JOIN_MS`.
- **Pillar 3, panic safety and fail-safe: PASS.** No record means no write. `Denied` keeps the entry. The panic path restores both activations. The size arithmetic is checked `u64` (i686).
- **Pillar 4, dependencies: PASS.** `thiserror` and workspace `nix` 0.29 (`socket`, already locked); no Tokio, zbus or new package; forbid-unsafe kept.
- **Pillar 5, files: PASS.** The record is 0600, atomic, `O_NOFOLLOW`, bounded at 16 KiB, 8 entries and 7 days. Carry and replay share one rule, with documented false positives.
- **Pillar 6, test integrity: PASS.** The migrations are additive and listed. The new tests fail against the plausible wrong implementations: a count limit, header validation on signals, unconditional carry, type-5 suppression, a connect without a timeout.

## 5. Findings

- **[MINOR] K11 wording (§5.8).** Name the single over-cap unsolicited message (`Protocol`, then reconnect, retry, drop and record replay) beside the flood, and cite K1 as the reason the residual is accepted. Non-blocking.

No CRITICAL or MAJOR finding remains.

## 6. Verdict
VALIDATION_VERDICT: APPROVED

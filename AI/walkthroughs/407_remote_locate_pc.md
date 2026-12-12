# Walkthrough 407: Locate the PC on Request From the Phone

GitHub #679. Owner decisions of 2026-12-12 on the issue: the #359 "no location" rule is relaxed for this
opt-in, on-request feature only; allowed at any time (lost mode compatible, not required); GeoClue with the
distribution's default provider; coordinates plus an "Open in maps" link, no embedded map, no third-party
tiles. Branch `feat/remote-locate-pc`. ADR 2026-12-12 "Locate the PC on Request From the Phone: a Narrow
Exception to the No-Location Rule". Spec `AI/architect_spec_remote_locate.md`. Matrix rows LOC1–LOC8,
RLOC1–RLOC12, LOC-S1–LOC-S9, LOC-H1.

## Context

A stolen PC that is still on and online can tell where it is. Until now the companion never read a location
(#359, `Docs/REMOTE_COMPANION.md` section 2j). The owner wanted one position on demand, behind a passkey,
never kept anywhere.

## Change

- **New crate `crates/locate` (`soos-locate`)**, so `soos-remote` only gains thin handlers (about 400 lines:
  its `src/` goes from 19,785 to 20,192 lines, `wc -l`, just past the 20,000-line split threshold;
  `AGENTS.md` "Crate Granularity" now says so, and the next #671 extraction is due, see the ADR):
  - `Fix`: bounded degrees and accuracy, private fields, redacted `Debug`, no `Display`, `Clone` or serde,
    wiped on drop, rendered only by `response_body`;
  - `LocateError` (`Unavailable`, `Denied`, `Timeout`, `NoFix`), `LocateOutcome` (audit word), `LocateMode`;
  - `LocateGate`: one fix in flight, one start per 10 s, an RAII guard;
  - `PositionSource` and `locate_within` (15 s deadline);
  - `GeoClueSource`: a new connection per fix to the pinned system bus address, every call bounded by 3 s,
    `CreateClient`, `DesktopId`, `RequestedAccuracyLevel`, `Start`, bounded poll of `Location`, `GetAll`,
    `Stop`; no object server, name or signal match;
  - feature `mock`: `ScriptedSource`.
- **`soos-remote`**:
  - `remote.toml` `locate = "off" | "on_request"` (default off; other values and `on_request` without
    `rp_id` exit 78), kept in `LoadedConfig`;
  - routes `POST /api/auth/locate/options` and `POST /api/locate` in `server/locate_handlers.rs`, mapped to
    `404` for every method while off (`visible`); a web session on both paths; CSRF of the passkey routes; a
    fresh user-verified assertion of the new purpose `ChallengePurpose::Locate`; the shared lockout; the gate
    pre-checked before any challenge is issued or used;
  - `main.rs` builds `GeoClueSource` only for `on_request`;
  - one `remote location request outcome=<word>` audit line per request (refusals rate gated); no push.
- **Web app**: a class-based `section.card.locate` (no new ids, so the brand contract arrays are unchanged)
  and a delimited block of `app.js`: passkey step-up, position text, and an "Open in maps" button whose
  click handler alone builds a `geo:` URI from the in-memory position. The position is dropped on the next
  request and at sign-out. No asset, URL or CSP change.
- **Setup**: not offered. The Advanced flow of `soos-setup` and `scripts/setup.sh` is being reworked in
  parallel (#707.8); `locate` is a documented manual key, left for a follow-up.
- **Docs**: `Docs/LOCATE_CRATE.md` (indexed), `Docs/REMOTE_COMPANION.md` section 2p (GeoClue configuration,
  what is sent to whom, the offline limit, turning it off, the police advice), the config and HTTP tables,
  the out-of-scope list, the privacy note of section 2j; workspace trees of `AGENTS.md` and
  `AI/ARCHITECTURE.md`.

## Candid review fixes

The review approved the change with four minor findings, all fixed on the branch (rebased on
`81d82056`, #813 and #814):

1. **Funnel opt-in.** New `remote.toml` key `locate_funnel` (default `false`, needs `locate =
   "on_request"` and `allow_funnel = true`). While it is `false`, a Funnel caller gets
   `403 locate_tailnet_only`, the way `camera_view_funnel` gates the camera view. The ADR wording
   is corrected. Tests RLOC11 and RLOC12. The shared `harness_with` helper and the `bare` harness
   of RLOC2 now set `locate_funnel: true`. That is a setup change only; no assertion changed.
2. **GeoClue entry.** Section 2p documents `users=<owner UID>` with `system=true`, and explains
   that GeoClue cannot verify the announced `DesktopId`.
3. **Wiping.** The dispatcher wipes every answered body. Both writers of a fully computed response
   wipe the encoded bytes after the write. `soos-companion-http` `Response` prints `body_len` in
   `Debug`, never the body. Invariant LOC-S9.
4. **Crate size.** The `remote` figures in `AGENTS.md` "Crate Granularity" are refreshed, and the
   note says the next #671 extraction is due.

## Contract changes (old → new)

- ROA-S3 (`remote_offline_contract::test_roa_s3_no_network_identifiers_and_notice_fields`): `latitude` and
  `longitude` banned in the whole of `app.js` → banned in `app.js` outside the locate block; inside the block
  every other needle (SSID, BSSID, IP, MAC…) stays banned. The block must exist exactly once.
- `remote_battery_contract`: the expected `[dependencies]` keys of `crates/remote` gain `soos-locate`.
- `remote_companion_contract` (RMC-S4): the allowed `soos-*` dependency keys of `crates/remote` gain
  `soos-locate`.
- `test_business_crates_forbid_unsafe_code`: the list gains `locate`.

## Build timings (`cargo build --locked -p soos-remote --timings`)

- Before (main, 199 units, external dependencies rebuilt too: 14.5 s): critical path `zbus` → … →
  `soos-push-core` (3.2 s) → `soos-remote` lib (3.4 s) → bin (1.5 s).
- After (200 units, workspace crates only rebuilt: 5.8 s): `soos-locate` takes 0.9 s and builds in parallel
  with `soos-push-core`, ending before it, so it is not on the critical path, which stays `soos-push-core` →
  `soos-remote` lib (2.4 s) → bin (1.5 s). The two runs rebuilt different dependency sets, so only the
  per-crate figures compare.

## Verification

- `cargo test -p soos-locate --all-features`: LOC1–LOC8.
- `cargo test -p soos-remote --all-features --test it locate_server_tests`: RLOC1–RLOC12.
- `cargo test -p soos-invariants`: `remote_locate_contract` (LOC-S1–LOC-S9) and the amended contracts.
- Only the owner's hardware can verify a real GeoClue position and the `geo:` hand-off on the phone (LOC-H1).

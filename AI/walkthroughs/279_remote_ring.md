# Walkthrough 279 — Find My PC: ring the PC from the phone (GitHub #678, PR 1)

## What changed

- New leaf crate `soos-ring` (`crates/ring`, `Docs/RING_CRATE.md`): bounded request, generated alarm tone,
  output routing, bounded spawn of the PipeWire and PulseAudio tools from fixed absolute root-owned paths, the
  restore file and the supervisor thread that owns the restore guarantee.
- `soos-remote`: config key `ring` (needs `rp_id`), routes `GET /api/ring`, `POST /api/auth/ring/options`,
  `POST /api/ring/start`, `POST /api/ring/stop`, `ChallengePurpose::Ring` with its own pools, the rate gate
  (cooldown, hourly cap, re-checked under a lock after the passkey), the unlock-edge watcher, `finish_ring` inside
  `serve`, startup recovery in `main`, audit lines, the Funnel activity push (`funnel_rings`).
- Web app: the Find my PC card and tour step (markup without ids, `textContent` only). Installers: `setup.sh`
  writes `ring = true` beside `rp_id`; `install_remote.sh` ships a commented template.
- Documentation: ADR 2026-12-03, matrix rows RNG1–RNG15, `Docs/REMOTE_COMPANION.md` section 2m, README.

## How to try it

1. `ring = true` and `rp_id` in `~/.config/soos/remote.toml`, restart `soos-remote.service`.
2. Open the phone page, use **Ring the PC**, confirm with the passkey, then **Stop the ring**.
3. Check the volume and mute of the output are back (`wpctl get-volume @DEFAULT_AUDIO_SINK@`).

## Owed before merge

Physical evidence of risks R1 (a distribution `wpctl` under `MemoryDenyWriteExecute`) and R9 (a ring on a live
Bluetooth or HDMI default), see the ADR. PR 1 says `Refs #678`; only PR 2 closes the issue.

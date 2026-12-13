# 421 — Intruder Alarm: Owner Rulings and the Rest of E12

GitHub #743 (closed). Follows walkthrough 420. Documentation only: no code change.

## 1. Owner rulings (2026-12-13)

- **E13, the real alarm:** the owner states that the full alarm (the siren, every device in step,
  the restore at unlock or disarm) was already tested on this host. ITA38 is marked verified on
  that statement; walkthrough 420 re-ran the lights part with a hand-written signal.
- **Hardware the owner does not have is not testable:** the swaylock-plugin checks (E-W1 to E-W4,
  ITA46, ITA47), the white UPower keyboard backlight checks (E-K2 to E-K4, ITA58, ITA59) and the
  laptop with both a UPower backlight and an OpenRGB laptop controller (ITA63) are marked
  "⚪ Not testable on the owner's hardware", with their automated evidence, instead of pending.
  The same marker was already used for an owner-waived check (RMC21).

## 2. The rest of the E12 P1 report

Run on 2026-12-13 on the owner's host (read-only, nothing audible, no lighting change):

| Item | Result |
|---|---|
| `systemd-analyze --user security soos-lights` | Overall exposure 6.4 MEDIUM |
| OpenRGB listener | `127.0.0.1:6742` only (`openrgb --server --server-host 127.0.0.1 --server-port 6742`) |
| Non-loopback connect | Refused by the CLI: `probe list --server-host 192.0.2.1` and `--host 192.0.2.1` exit 78; the client has `--port` and `--ipv6` only and connects to `127.0.0.1` or `::1` |
| Unit IP filter | `IPAddressDeny=::/0 0.0.0.0/0`, `IPAddressAllow=127.0.0.0/8 ::1/128` are set, but the user manager logs "unit configures an IP firewall, but not running as root": not enforced, as residual R-5 already states. The loopback address in code is the network control |
| `lights.toml` | Present, comments only (no per-device override) |

The device list, the per-device visual check and `AUTOMATIC_SAVE` are in walkthrough 420. ITA39
is verified.

# 421 — Intruder Alarm: Owner Rulings and the Rest of E12

GitHub #743 (closed). Follows walkthrough 420. Documentation only: no code change.

## 1. Owner rulings (2026-12-13)

- **E13, the real alarm:** the owner wrote, verbatim, "alarm is already ok, we already tested
  it". ITA38 is marked verified on that ruling. The earlier test is not recorded in detail; in
  particular it is unknown whether the G502 was plugged in (it was unplugged in walkthrough 420).
  Walkthrough 420 re-ran the lights part with a hand-written signal.
- **Hardware the owner does not have is not testable** (verbatim: "hardware I don't have is
  not testable"): the swaylock-plugin checks (E-W1 to E-W4,
  ITA46, ITA47), the white UPower keyboard backlight checks (E-K2 to E-K4, ITA58, ITA59) and the
  laptop with both a UPower backlight and an OpenRGB laptop controller (ITA63) are marked
  "⚪ Not testable on the owner's hardware", with their automated evidence, instead of pending.
  The same marker was already used for an owner-waived check (RMC21).

## 2. The remaining E12 P1 items

Run on 2026-12-13 on the owner's host (read-only, nothing audible, no lighting change):

| Item | Result |
|---|---|
| `systemd-analyze --user security soos-lights` | Overall exposure 6.4 MEDIUM |
| OpenRGB listener | `127.0.0.1:6742` only (`openrgb --server --server-host 127.0.0.1 --server-port 6742`) |
| Non-loopback connect | Refused by the CLI: `probe list --server-host 192.0.2.1` and `--host 192.0.2.1` exit 78; there is no host option, only `--port` and `--ipv6` select the target, and the client connects to `127.0.0.1` or `::1` |
| Unit IP filter | `IPAddressDeny=::/0 0.0.0.0/0`, `IPAddressAllow=127.0.0.0/8 ::1/128` are set, but the user manager logs "unit configures an IP firewall, but not running as root": not enforced, as residual R-5 already states. The loopback address in code is the network control |
| `lights.toml` | Present, comments only (no per-device override) |

The device list, the per-device strobe check and `AUTOMATIC_SAVE` are in walkthrough 420.

Not observed:

- **The listener before `--server-host 127.0.0.1`**: the host already runs OpenRGB with that flag,
  so only the after state was seen. Not needed for safety: `soos-lights` connects to loopback in
  code whatever the server listens on.
- **The per-device pulse check**: only the strobe was watched. The 1 Hz pulse is pinned by the
  automated reduced-motion and `lights.toml` tests, and no device uses a `pulse` override.

ITA39 is verified with these two items stated.

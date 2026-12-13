# 420 — Intruder Alarm Host Evidence on the Owner's Machine

GitHub #743. Records the host checks run on 2026-12-13 on the owner's NixOS machine (Lenovo
Legion 7 Gen 10, Wooting 60HEv2, the "Candy companion chip" receiver; the Logitech G502 was
unplugged) after the rebuild to `main` at `8aab95d4` (#835). Documentation only: no code change.

## 1. How the checks were run

- Every flash came from a hand-written alarm signal v2 in `$XDG_RUNTIME_DIR/soos-intruder-alarm.json`
  (written atomically, mode 0600, `until_unix_ms` 10 to 40 s ahead). Only `soos-lights`, the lock
  screen and the GUI read this file; none plays a sound, and the siren was never involved. The
  file was reset to the idle signal after each check.
- The lighting state was read before and after with `soos-lights probe list` (the active mode
  per device); the owner confirmed the colours and the rhythm by eye.

## 2. Results

| Check | Matrix | Result |
|---|---|---|
| E12 | ITA39 | Every OpenRGB device listed; the saving flag (`AUTOMATIC_SAVE`) and the saving-base line on the Legion only |
| E13 | ITA38 | The Legion and the Wooting flashed red in step; every device got its exact lighting back (owner) |
| E14 | ITA40 | `kill -9` of the service 4 s into a 15 s flash: systemd restarted it 2 s later, the flash resumed, then every mode was back |
| E15 | ITA40 | `systemctl --user stop` 4 s into a flash: every mode back at once; the restart resumed cleanly |
| E16 | ITA53 | `probe list`: current line for the Legion and the receiver, saving-base line for the Legion only, white line for the Wooting |
| E17 | ITA49, ITA50 | `probe flash --device N --seconds 5` (service paused for the lock): `restored 1 failed 0` on each of the three devices; colours back (owner) |
| E18 | ITA49 | With a live signal and the screen locked, the lock-screen vignette strobed and stopped at the expiry (owner) |
| E-K1 | ITA57, ITA60 | One INFO `no keyboard backlight` per service start; `probe kbd-list` prints `upower keyboard backlights: 0`, exit 0; the OpenRGB flash is unchanged |

## 3. Observations

- **The Wooting**: OpenRGB cannot read its lighting, so `soos-lights` writes the white
  after-state (Part 3b). On this host the Wooting's own profile then reapplies over the white, so
  the owner sees the keyboard's own colours back. This is better than the documented fallback and
  needs no change.
- **The Legion's flash looks slightly uneven** to the owner. It is the slow lights rhythm with the
  saving base turned off (Part 3b); the owner accepted it as is. A per-device `pulse` override in
  `lights.toml` remains available.
- **Deployment trap**: a first flash ran on the generation built before #833. `flake.lock` was
  pinned to the new `main`, but nothing changes on the host before `nixos-rebuild switch`. Check
  that the running binary is the new one (`systemctl --user show soos-lights -p ExecStart`)
  before recording host evidence.

## 4. Still pending (no hardware on this host)

- E-W1 to E-W4 (ITA46, ITA47): the `soos-lock-widget` vignette on a swaylock-plugin host.
- E-K2 to E-K4 (ITA58, ITA59): a laptop with a white UPower keyboard backlight.
- ITA63: a laptop with both a UPower backlight and an OpenRGB laptop controller.
- E13 with the G502 plugged in.

# Walkthrough 492 — The three lock-screen designs on every supported locker (GitHub #1008)

Branch `feat/lock-designs-everywhere`, on top of `feat/gnome-lock-designs`. ADR 2026-12-26 "The Three
Lock-Screen Designs on Every Supported Locker". Spec `AI/architect_spec_lock_designs_everywhere.md`.
Matrix LDE1–LDE13. User page: `Docs/LOCKSCREEN_WIDGET.md` section 17.

## 1. Problem

The owner accepted the curtain, the banner and the eyes on GNOME. KDE Plasma and swaylock-plugin still
drew the star in its ring, hyprlock a bare text, and quickshell had only the opt-in eyes companion.

## 2. What changed

- **Setting**: `soos-lockstatus --design` prints the word of `lock-screen.toml`, or `banner` in every
  doubtful case. It opens no socket and exits 0.
- **QML module** `packaging/quickshell/SoosLockDesigns/`: one host, three designs, one feed for
  quickshell. The KDE wallpaper loads the same files and keeps its five files, its poll and its crash
  guard.
- **`soos-lock-widget`**: the scene is a function of time that gives levels, words and a line; painting
  fills rows. The island and the wordmark are filled shapes with exact coverage along a row. The ring,
  the star and their code are gone.
- **hyprlock**: a still picture of the island above the state line.
- **Installers**: `install.sh`, `uninstall.sh`, `setup.sh`, Arch, RPM and Nix ship the new files; Debian
  installs through `install.sh`.

## 3. Findings on the way

- A binding inside a QML animation still holds the value from before the change that starts it, so the
  light and the words were one state late. The targets are now set before the restart.
- A `Loader` that goes from one failing file to the next keeps the status `Error` and signals nothing.
  The host checks after every change of the source too, and two one-way flags stop an endless exchange.
- hyprlock keeps the last text of a label when its command prints nothing: the snippet stays on the
  format that always prints.
- The curtain covers the whole output, so the lost-mode sign is painted again over every frame.

## 4. Contracts that moved

The rows about the ring, the star and the shake (LKA8–LKA10, LKK4–LKK6, LKK8, RVI6, DBI22, ITA46, LMS8)
describe the designs now, with the same limits: four beats, nothing outside the damaged box, unavailable
looks like Idle, still pictures with reduced motion. Two things differ. The words of the banner are not
on the screen in the first frame, as those of the ring were: the old ones leave first, for 180 ms, as on
GNOME. **LKK9 is narrower**: a KDE change set may now touch `args.rs`, `main.rs`, `motion.rs`
(only its comments changed) and the test of `--design` in `crates/lockstatus`; every other file of it stays guarded.

LKG7 (a GNOME change set leaves `soos-lockstatus` alone) fails in a full clone while this branch is
stacked on the GNOME branch, because the two change sets are then compared as one. It is untouched and
passes once the GNOME branch is in `main`. CI tests a shallow clone, where it skips.

The independent review found that the banner of the QML module could stay on the wrong picture after two
changes within 180 ms, that the words and the stillness of the QML designs were pinned nowhere in CI,
that the alarm vignette wiped the light of the curtain, and that the light of the QML curtain jumped at
each change because its level was a binding. All are fixed. The behaviour of the QML is checked by the
probe, which needs a Qt 6 `qml` runtime and so skips in CI; the contracts pin the lines that matter.

## 5. Checks

- Unit and contract tests of every row but LDE13.
- `scripts/lock_designs_qml_check.sh` and `scripts/kde_lockscreen_qml_check.sh` with Qt 6.4: all designs,
  all states, missing module, broken design, broken banner, kill switch. The twenty pictures were looked at.
- `soos-lock-widget` in a private headless sway 1.9 at 2560x1600 against a stand-in daemon: 24 pictures
  looked at, and the alarm vignette over both designs. No measurable CPU at rest; during a scan 9 to
  11 % of one core for the curtain and 4 % for the banner; during the alarm 7 to 9 % and 2 %; 36 MB resident.

## 6. Not done

- The alarm over the curtain costs 7 to 9 % of one core where ITA47 accepted less than 2 %: the owner has
  not agreed yet.
- No real Plasma 6, quickshell, swaylock-plugin or hyprlock session was available (LDE13).
- KDE and swaylock-plugin play no exit: neither learns that the session was unlocked.
- The choice in the desktop app is on another branch and speaks of GNOME only.

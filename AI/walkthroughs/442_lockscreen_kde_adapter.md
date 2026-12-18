# Walkthrough 442 — KDE Plasma 6 lock-screen adapter (wallpaper plugin)

- **Date**: 2026-12-18
- **Issue**: GitHub #352 item 5 ("KDE Plasma 6 lock screen QML adapter") — **Branch**:
  `feat/lockscreen-kde-adapter`
- **ADR**: 2026-12-18 "KDE Plasma 6 Lock-Screen Adapter as a Wallpaper Plugin"
- **Matrix criteria**: LKK1–LKK12 verified; LKK13 (owner hardware, Plasma 6) and LKK14 (CI)
  pending
- **User documentation**: `Docs/LOCKSCREEN_WIDGET.md` §15 (and the §1, §2.1, §3, §9, §10 rows)

## 1. Context

The lock-screen epic shipped the read-only `LockState` request, the `soos-lockstatus` bridge,
the swaylock-plugin widget, the hyprlock snippet, the GNOME Shell extension and the installer
opt-in. The owner put KDE Plasma 6 in scope (decision of 2026-10-12) and ordered it last (Q1 of
2026-10-13). This change adds it without patching any Plasma file and without Rust changes.

## 2. Research: what the Plasma 6 greeter offers

Read in the KDE sources (kscreenlocker `master` and v6.0.0, libplasma, plasma-workspace,
plasma-desktop, plasma5support, kcoreaddons):

- `kscreenlocker_greet` has no plugin API. Its UI is `lockscreen/LockScreen.qml` of the Plasma
  shell package (`plasmashellrc [Shell] ShellPackage`) since 6.1 (commit `ddbe4153`), of the
  Look-and-Feel package in 6.0.
- It loads one user-selectable component: the lock screen wallpaper
  (`kscreenlockerrc [Greeter] WallpaperPlugin`), a `Plasma/Wallpaper` package created in the
  greeter's engine below the lock screen UI.
- The greeter has had no seccomp filter since Plasma 5.20 (commit `f53b9b32` "Drop seccomp
  sandboxing"); QML network requests to non-local schemes fail (`NoAccessNetworkAccessManager`);
  Qt 6 refuses `XMLHttpRequest` on local files by default.
- The Plasma5Support `executable` engine runs a command through `KProcess::setShellCommand`,
  which executes a command without shell metacharacters directly.
- The greeter does not check the wallpaper component before using it: a wallpaper root file that
  fails to compile crashes it.

## 3. Change

- **`packaging/kde/org.soos.lockscreen/`**: `metadata.json`; `main.qml` (crash guard: only
  `QtQuick` and `org.kde.plasma.plasmoid`, the brand background, one `Loader`); `SoosCard.qml` (the
  swaylock-plugin widget's scene, disabled subtree, no input handler); `SoosFeed.qml` (one
  `executable` source running `/usr/bin/soos-lockstatus --once --format text` every 500 ms, at most
  one run, 3 s watchdog and stale reset, the `/etc/soos/lockwidget.disable` kill switch through a
  folder listing); `once.js` (the closed output vocabulary, three shown states, "Blink twice to
  unlock" drawn as Scanning).
- **Installer**: `install.sh` installs the five files under
  `<prefix>/share/plasma/wallpapers/org.soos.lockscreen/` (journaled, refused through a link),
  `uninstall.sh` removes exactly them, the PKGBUILD and the RPM spec ship them, `setup.sh` detects
  `plasmashell` and prints the System Settings choice and the `kwriteconfig6` line (never runs
  it).
- **`scripts/kde_lockscreen_qml_check.sh`**: Qt 6 `qmllint` syntax pass and an offscreen probe
  with stub Plasma modules (skips without Qt 6 tools).
- **Contracts**: `tests/invariants/src/lockscreen_kde_contract.rs` (LKK1–LKK9) and three tests in
  `lockscreen_installer_contract.rs` (LKK10–LKK12).

## 4. Rejected options

A derived shell package (changes the user's desktop shell and layout), shadowing or patching the
stock shell package (replaces it whole, diverges at every update), a Look-and-Feel package
(ignored since 6.1), a state file read with `XMLHttpRequest` (refused by Qt 6, needs a writer
service), a compiled QML plugin (native code in the password process), and recording KDE as
unsupported (a sound approach exists). Details in the ADR, item (8).

## 5. Limits and owner follow-ups

- The stock lock screen blurs the wallpaper while its prompt shows, so during a PAM face attempt
  the words are not readable (ring colour and motion are).
- The wallpaper replaces the lock screen picture with the brand background.
- The intent prompt words are not shown on KDE (owner to confirm).
- LKK13: check on a real Plasma 6 session, including the crash guard (a syntax error in a copy of
  `SoosCard.qml` must leave the stock lock screen working).

## 6. Checks run

- `scripts/kde_lockscreen_qml_check.sh` (qmllint 6.12.1 and the offscreen probe with the Qt 6
  `qml` runtime): passes.
- `cargo test --locked -p soos-invariants --lib lockscreen_` (KDE, GNOME, adapters and installer
  contracts), `bash -n` on the changed scripts, `cargo fmt --all -- --check`, workspace clippy.

# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/lockscreen-kde-adapter`
- **Base (merge-base)**: `d431751c`
- **Reviewed-Diff-Fingerprint**: `8e2a0689ff48af63a1c44f34e48f5757654f89133d1e81f74f0ad711b48a4a03`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/442_lockscreen_kde_adapter.md`, `Docs/LOCKSCREEN_WIDGET.md`,
  `Docs/PACKAGING_AND_PROVISIONING.md`, `packaging/arch/PKGBUILD`,
  `packaging/kde/org.soos.lockscreen/metadata.json`,
  `packaging/kde/org.soos.lockscreen/contents/ui/{main.qml,SoosCard.qml,SoosFeed.qml,once.js}`,
  `packaging/rpm/soos.spec`, `scripts/install.sh`, `scripts/kde_lockscreen_qml_check.sh`,
  `scripts/setup.sh`, `scripts/uninstall.sh`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/lockscreen_installer_contract.rs`,
  `tests/invariants/src/lockscreen_kde_contract.rs`

## 1. Executive Summary

The change adds a Plasma 6 `Plasma/Wallpaper` package that kscreenlocker_greet loads behind its
stock lock screen. It polls `soos-lockstatus --once --format text` through the Plasma5Support
`executable` engine and draws one of three states plus the remote view line approved earlier.
No Rust production code, PAM module, daemon, protocol or bridge code changes. The root file is
a minimal crash guard (QtQuick + plasmoid only, card behind a `Loader`). The command is a fixed
absolute path with no shell metacharacters, and output is a closed whitelist. There are no input
handlers, no logging and no writes. Installer, uninstaller and packages ship exactly five files,
with symlink refusal and journaled rollback. Setup only prints the `kwriteconfig6` line.

Checks run: `cargo test -p soos-invariants --lib lockscreen_` (59 passed, 0 failed), `bash -n` on
the four changed scripts, and `scripts/kde_lockscreen_qml_check.sh` with real Qt 6
`qmllint`/`qml` (syntax ok, offscreen probe ready, kill switch honoured). The real Plasma 6
greeter behaviour cannot be tested here because the host has no plasma5support or plasmoid
modules. Owner row LKK13 remains the only proof of the engine semantics. No CRITICAL or MAJOR
finding.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `tests/invariants/src/lib.rs` (+9: registers `mod lockscreen_kde_contract`),
  `tests/invariants/src/lockscreen_installer_contract.rs` (+203, **zero removed lines**: new
  LKK10–LKK12 tests appended), `tests/invariants/src/lockscreen_kde_contract.rs` (new, LKK1–LKK9).
- Removed/changed assertions (`^-` with assert/#[test]/proptest/should_panic): **none**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance/epsilon): **none**.
  Runtime skips exist only for a missing `node`, missing Qt 6 tools, and shallow clones or a
  missing `origin/main` (the LKK5 node run, LKK8 through the script, LKK9). Each skip is
  announced on stderr. The static checks of the same rows always run.
- Inline test modules changed: none.
- The "none of … found" text: the production string in `scripts/setup.sh:5038` changed from
  `none of swaylock-plugin, hyprlock, gnome-shell found` to the same text followed by
  `, nor plasmashell (KDE Plasma)`. The existing assertion at
  `lockscreen_installer_contract.rs:885` (a `contains` on the old phrase) is untouched. It still
  holds because the old phrase is a prefix of the new one. The new test at line 1758 pins the
  full string. Not a test weakening. The wording is a little awkward because it keeps the old
  substring (see SUGGESTION S1).

## 3. Deep Reasoning Audit

### Logic & Architecture
- `once.js` parser vs the real producer `crates/lockstatus/src/format.rs::once_output`:
  - The producer writes no trailing newline (confirmed), uses a two-space separator, and prints
    "Remote camera view" alone when the scan text is empty.
  - All five legitimate outputs map correctly. "Blink twice to unlock" (AwaitingIntent) maps to
    scanning, and the ADR marks this as *owner to confirm*.
  - Anything else reads Idle: more than 64 chars, a non-zero exit code or exit status, or missing
    keys (NaN).

  PASS.
- Inputs with the remote suffix and an empty scan part are rejected by the
  `remote && state === "idle"` check. The exact `"Remote camera view"` alone is accepted. PASS.
- Card state machine: `turnTimer` stops after the 4 quarter turns or on a half turn. No binding
  loop found: `active` depends only on card geometry, and `shown` only on feed state. PASS.
- Remote camera view line: approved by ADR 2026-12-12 "On-Screen Remote View Indicator" (owner
  decisions #591 Q2 "on by default", shown by every adapter). It is not a new vocabulary entry
  under #352 Q2. PASS.
- Poll interval: 500 ms, the same as the hyprlock adapter (`cmd[update:500]`,
  Docs/LOCKSCREEN_WIDGET.md), and above the bridge exchange budget (250 ms). At most one run is
  in flight. While the wallpaper is visible, this costs one short process per screen every
  500 ms. The ADR lists this under known limits. Acceptable; see MINOR M3.
- ADR factual claims: the kscreenlocker commits `ddbe4153` and `f53b9b32`, the file names and the
  Plasma versions are attributed to named upstream sources and dated. They cannot be checked
  offline here. None of them decides whether the adapter fails safe, only whether it works: if
  process creation were blocked, the feed would read Idle. PASS (labelled), unverified.

### PAM Concurrency & Deadlines
- No change to `crates/pam` or any PAM path; LKK9 checks the change set. The wallpaper runs in
  the greeter, not in `pam_soos.so`. PASS.

### Panic Safety & Fail-Closed
- The only greeter crash surface is `main.qml`. It imports `QtQuick` and
  `org.kde.plasma.plasmoid` and holds a `Rectangle` and a `Loader`, with no JS and no bindings
  beyond `Qt.resolvedUrl`. Everything that can fail to load sits behind the `Loader`:
  Plasma5Support, Kirigami, QtQuick.Shapes, Qt.labs.folderlistmodel and once.js. Runtime JS
  exceptions in handlers only emit QML warnings and do not abort the process. PASS.
- No path to unlocking: no input handlers, `enabled: false`, no authenticator, D-Bus or network.
  Removing the package or creating the kill switch file leaves the stock lock screen. PASS.
- Hung `soos-lockstatus`: the watchdog drops the run after 6 polls (3 s) and draws Idle. A stale
  view is cleared after 6 polls. The process count is bounded because there is one source. See
  MINOR M1 for how the engine tears down a dropped run, which cannot be checked here.
- Kill switch: `switchedOff` stays true until the FolderListModel is Ready. A missing
  `/etc/soos` or a slow listing therefore means nothing runs. PASS.

### Test Integrity & Anti-Weakening
- See section 2. The new tests can fail against plausible wrong implementations:
  - LKK2 checks the root file's import set.
  - LKK4 checks the exact command string and absolute path.
  - LKK5 runs the reader under `node`, with negative cases.
  - LKK8 runs a real Qt 6 offscreen probe that asserts the exact command and the kill switch.

  The probe uses stub Plasma modules, so it does not prove the real engine semantics (owner row
  LKK13 pending). PASS.

### Memory, Bounds & Secrets
- Output is bounded at 64 chars before matching. stderr is never read, there are no `console`
  calls, and nothing is written. Only the coarse state and the remote flag reach the screen.
  PASS.
- Command injection / PATH hijack:
  - The command is a constant absolute path with no metacharacters.
  - `commandFor` picks `/usr/local/bin` only when the package itself was loaded from
    `file:///usr/local/share/`, a root-owned location. A copy installed by the user in `~/.local`
    falls back to `/usr/bin`.
  - The selector input is the package URL that Plasma resolved, not data from the bridge or the
    environment.
  - The greeter runs as the user, so a package installed by the user could run anything anyway.
    No privilege boundary is crossed.

  PASS.

### Supply Chain & Automation
- No Cargo, deny or workflow changes.
- `install.sh` refuses symlinks on `share/plasma`, `share/plasma/wallpapers`, the package
  directory, `contents` and `contents/ui`. `ensure_dir` journals every directory it creates, and
  `tracked_install` is atomic and backs up a previous file.
- `uninstall.sh` removes exactly the five files with `rm -f`, then runs `rmdir` on the emptied
  directories. It refuses symlinked parents and never removes recursively.
- `setup.sh`: `kwriteconfig6` appears only inside a `printf` (`scripts/setup.sh:1908`), and
  detection is `command -v plasmashell`. Nothing is executed.
- PKGBUILD and RPM ship the same five files.

PASS (MINOR M2).

### English-Only Policy
- All added code, comments, docs, ADR and walkthrough text are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR] M1** `packaging/kde/org.soos.lockscreen/contents/ui/SoosFeed.qml:65-73`: the
  watchdog calls `disconnectSource(command)` and `connectSource(command)` in the same tick. Two
  things cannot be checked without the engine source or a Plasma session:
  - whether the Plasma5Support engine tears the old container down and kills the child at once,
    or re-attaches the new connection to the still-running container;
  - whether that teardown can block the greeter thread while `QProcess` is destroyed.

  Both outcomes stay bounded (one source, no fan-out), so this is a robustness check for LKK13:
  on real hardware, confirm that a stalled bridge (e.g. `SIGSTOP`) does not freeze the password
  prompt and that stale data does not reappear.
- **[MINOR] M2** `scripts/install.sh:1121-1131` / `scripts/uninstall.sh:852-867`: install creates
  `share/plasma/wallpapers` (and `share/plasma`) on every host, including hosts without KDE.
  Uninstall leaves them on purpose, so such a host keeps two empty directories created by soos.
  The RPM `%files` list does not own them either. Cosmetic.
- **[MINOR] M3** `packaging/kde/org.soos.lockscreen/contents/ui/SoosFeed.qml:28`: polling runs
  whenever the item is visible. That includes the time the screen is powered off during a lock
  and, if the package is picked as a desktop wallpaper, the whole session (one process per
  screen every 500 ms). This is documented as a known limit and matches the hyprlock adapter.
  A slower interval while Idle could come in a later change.
- **[SUGGESTION] S1** `scripts/setup.sh:5038`: the detection message ("…found, nor plasmashell
  (KDE Plasma)") is worded so that an older `contains` assertion stays valid. Clearer wording
  would need a contract migration of line 885 approved by the tester. No action required.
- **[SUGGESTION] S2** `AI/DECISIONS.md` ADR 2026-12-18 item (4): showing "Blink twice to unlock"
  as Scanning is correctly marked *owner to confirm*. Keep it in the PR description so the owner
  sees it.

## 5. Final Verdict

**VERDICT: APPROVED**

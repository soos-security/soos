# Walkthrough 446 — Wording sweep of the entry points (GitHub #832 PR 4)

- **Date**: 2026-12-18
- **Issue**: GitHub #832 (PR 4 of 4) — **Branch**: `chore/soos-cli-wording`
- **ADR**: 2026-12-18 "Wording Sweep of the Entry Points" (PR 4 of, and amending, "Two
  User-Facing Entry Points: `soos` and `soos-cli`")
- **Matrix criteria**: EPW1–EPW3
- **Behaviour**: unchanged; only user-facing text, its documentation and its contracts move. One-time effect: the comment of the generated `remote.toml` changed, so the first `scripts/setup.sh` run after this change plans a rewrite (with backup) of an existing setup-managed `remote.toml` and reruns the companion unit step instead of reporting "already done"; keys and values are unchanged

## 1. Context

PR 1 (#867) made the desktop app the program `soos`, with `soos-gui` as a deprecated alias
link. PR 2 (#868) and PR 3 (#869) added `soos-cli`, the terminal entry point that forwards to
`soos-admin`, `soos-enroll`, `soos-setup`, `soos-lights` and `soos-lockstatus`. Several
messages and pages still told the user to use `soos-gui`. This PR renames the app in that prose
and adds the `soos-cli` form where it helps a new user.

## 2. Decisions

1. **"the soos desktop app" in prose, `soos` as the command.** The companion web app and
   `scripts/setup.sh` already call the Android app "the soos app" ("Open in the soos app"), so
   on the phone and in the companion texts the bare phrase would be ambiguous. Texts that tell
   the user what to run say `soos`; the GUI's own messages say "this app" or "Run soos as your
   own user ...".
2. **Swept**: `scripts/setup.sh` (help, closing companion summary, Funnel warnings, the
   default-profile note), the comment of the generated `remote.toml` and its six fixtures, the
   "where" lines of the companion web app tour, the GUI camera, refusal and close-prompt messages,
   the `soos-enroll` camera-busy and key-in-use hints, the `soos-biometric-store` key-in-use
   error, the PKGBUILD `optdepends` descriptions, and the user pages
   (`Docs/REMOTE_COMPANION.md`, `Docs/LOCKSCREEN_WIDGET.md`, `Docs/DAEMON.md`,
   `Docs/NETWORK_LOCK.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/ENROLLMENT_CLI.md`, the
   quoted messages of `Docs/GUI_APPLICATION.md`).
3. **Kept**: the package and crate name `soos-gui` (`-p soos-gui`, `crates/gui`, crate pages
   for developers), the IPC preview `service` string, `SYSLOG_IDENTIFIER=soos-gui`, thread
   names, the alias link and its documentation, installer and packaging comments, ADR titles and
   every history record (ADRs, walkthroughs, CHANGELOG).
4. **`soos-cli` only where it helps.** The README Quick Start now says that the
   `soos-admin`/`soos-enroll` commands are also `soos-cli admin ...`/`soos-cli enroll ...` and
   that `soos-cli` alone opens a menu; the setup summary gains one `Use:` line. Other pages keep
   the real program names, which stay valid and are not deprecated; polkit, systemd and locker
   configurations are untouched.

## 3. Contract migrations (old → new)

| Contract | Old | New |
|---|---|---|
| CWD1 (`companion_wording_contract`) | needle `soos-gui (Features)`; detector matches `soos-gui` | needle `the soos desktop app (Features`; detector matches `soos-gui` or `soos desktop app` (two new synthetic cases) |
| CWD3 | refuses `each switchable off later in soos-gui` | also refuses the `` `soos` `` and "the soos desktop app" forms |
| PTR-S5 (`remote_tour_contract`) | "where" needle `soos-gui`; section 2k needle `soos-gui` | `Features in the soos desktop app` (stricter), plus no "where" line names `soos-gui`; section 2k needle `soos desktop app` |
| `lock_state_contract` | `` `soos-gui` shows an amber "Remote camera view" notice `` | `the soos desktop app shows an amber "Remote camera view" notice` |
| `setup_deps_contract`, `setup_user_phase_contract` | `remote.toml` comment `... in the soos-gui feature tour ...` | `... in the soos desktop app feature tour ...` (byte-equal renders, fixtures updated) |
| ITA (`intruder_switch_tests`) | `Run soos-gui as your own user to arm the intruder alarm.` | `Run soos as your own user to arm the intruder alarm.` |
| LEY5 (`lock_eyes_switch_tests`) | `Run soos-gui as your own user to change the lock-screen eyes.` | `Run soos as your own user to change the lock-screen eyes.` |
| ECB1 (`enroll_camera_busy_tests`, both tests) | needle `soos-gui` | needle `the soos desktop app (soos)` |
| `rekey_tests` | hint contains `soos-gui` | hint contains `the soos desktop app` |
| `camera_source_tests` | unreachable message lacks `restart soos-gui` | lacks both `restart soos-gui` and `restart this app` |

No assertion was dropped; each needle follows the text it pins.

## 4. New contract

`tests/invariants/src/entry_point_wording_contract.rs`, deliberately narrow so it stays robust:

- **EPW1**: no line of `scripts/setup.sh` other than a full-line comment names `soos-gui`, except
  the alias link check (`${PREFIX}/bin/soos-gui`), and `print_summary` has one `Use:` line naming
  `soos` and the `soos-cli` forms.
- **EPW2**: the README Quick Start says run `soos`, gives the `soos-cli admin ...` and
  `soos-cli enroll ...` forms, and mentions `soos-gui` only in a sentence that calls it the
  deprecated alias.
- **EPW3**: the ADR amendment.

## 5. Verification

- `cargo test -p soos-gui --test it` (camera, intruder, lock-eyes suites), `-p soos-enrollment-cli`
  (camera-busy and rekey tests), `-p soos-biometric-store`, `-p soos-remote` (asset tests).
- `cargo test -p soos-invariants --lib` filtered to the touched contracts, then the whole
  invariants library once.
- `cargo fmt --all -- --check`, workspace clippy `-D warnings`, i686 check of the touched
  non-test crates, `bash -n scripts/setup.sh`.

## 6. Status of #832

With this PR the code of #832 is complete. Three owner checks stay pending: AEP10 (the app in
the applications menu and the alias warning after a package install), SCL15 (the `soos-cli`
menu on a real terminal) and SCF9 (`soos-cli lockstatus --once` and the installed
`soos-cli setup` hint). The removal of the aliases is a later decision with its own ADR.

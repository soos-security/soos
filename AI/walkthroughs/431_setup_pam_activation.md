# Walkthrough 431 — Setup Activates the Distribution PAM Profile by Default

- **Date**: 2026-12-18
- **Issue**: GitHub #707 (one-command install; owner decision of 2026-12-13 posted on the issue) — **Branch**:
  `feat/setup-pam-activation`
- **ADR**: 2026-12-18 "Setup Activates the Distribution PAM Profile by Default" (amends ADR 2026-10-13 "One-Command
  Setup" item (9) and ADR 2026-12-10 "Setup Reports an Already Activated PAM Stack Through a Separate Read-Only
  Probe")
- **Matrix criteria**: SPA1–SPA12 (new); SET2, SET3, SET47, SPS4, SPS5, SPS8 and SPS10 migrated (wording only)

## 1. Context

Until now `scripts/setup.sh` installed and enrolled but left PAM to the owner (README step 4). The owner decided on
2026-12-13 that setup activates the distribution's PAM profile by default, without a question, with a safety net:
checks first, a snapshot of the PAM stack, a rollback on any failure, the password prompt kept, and `--pam off` to
skip the step.

## 2. Design

- **`pam` phase** (root half, after the enrollment; also `--only-phase pam`). Every unmet precondition is a
  `[SKIP] pam: <reason>`: `--pam off`, the probe already `active` (`[DONE] pam: already done`), an unreadable stack,
  an unhealthy daemon, no face template, `pam_soos.so` or the family template missing.
- **`scripts/pam_activate.sh`** is the only script that edits the shared stack, so `setup.sh` keeps invariant SET3
  (it names no PAM tool and no stack path). Order: read-only checks, `scripts/pam_snapshot.sh snapshot`, a private
  `0700` copy, the family edit, the post-check, the restore on failure or signal.
  - Arch: the documented four-line edit, only on the stock pambase auth shape (or that shape with only the
    notification rule). `system-auth.soos-backup` is written first, so `scripts/uninstall.sh` restores it like a
    manual edit; the new file goes through a temporary file in `pam.d` with the original mode and owner, then a
    rename. On the stock stack the result equals `packaging/pam/arch/system-auth` byte for byte.
  - Debian/Ubuntu: `pam-auth-update --package --enable soos soos-notify`.
  - Fedora/RHEL: `authselect select custom/soos <current features> --force`, from `local` only, after recording the
    selection in `/etc/soos/authselect.previous`.
  - Post-check: probe `active`, non-empty stack, the same `pam_unix.so` auth rule arguments as before.
- **Failure**: the helper restores and verifies; setup prints `[FAIL] pam`, a fixed error, writes the state file
  and exits `6`. Nothing else is rolled back; lock screen and companion still run.
- **Opt-in record**: `"pam": "off"` in `setup.json`, only when off; a later run keeps it until `--pam on`.

## 3. Tests (`tests/invariants/src/setup_contract.rs`)

- SPA1–SPA4 run the helper directly on a scratch `--sysconfdir`: the documented result, the backup and snapshot,
  idempotence, every skip changing nothing, and both rollback paths (a stub probe that never reports `active`, a
  read-only `pam.d`).
- SPA5–SPA8 run `setup.sh` in the existing stub harness (which now also copies the helper and
  `scripts/pam_snapshot.sh` and links `sha256sum`, `sync` and `chown`): default activation after the enrollment,
  `--pam off` recorded and sticky, no template, `--only-phase pam`, and exit 6 with the stack restored.
- SPA9 checks the documentation.
- SPA10–SPA12 (after the candid review): Debian with a stub `pam-auth-update` (success, rollback through
  `--remove` before the byte restore and removal of a created `common-*` file, incomplete restore when
  `--remove` fails, a refusal on a locally modified stack ending as a skip), Fedora with a stub `authselect`
  (select with the current features, rollback that reselects and puts `authselect.previous` back, non-`local`
  skip), the Arch backup flag set before the write, and exit 3 of a failed enrollment winning over exit 6.

Migrated assertions (wording the decision makes false; nothing else changed):

- SET2: the package-name scan skips the word `pam`, now the phase and option name.
- SET47: the allow-list and its error message gain `pam`.
- SPS4, SPS5, SPS10: `PAM is not activated by this version` becomes `PAM is not activated: …`, and
  `[PLAN] later: not in this version` becomes `[PLAN] pam: will run`.
- SPS8: its negative check now refuses any `PAM is not activated` line in the summary.

## 4. Limits

The Debian and Fedora tool paths are exercised with stub tools only (the test copy of the helper repoints its
pinned `PAM_TOOL_SYSCONFDIR`), never with the real `pam-auth-update` or `authselect`. The setup wizard has no dedicated `pam` step yet; it reaches exit 6 through the `[FAIL]`
marker.

# Walkthrough 493: `install.sh` rollback restores directory modes; tests pass under `umask 002`

Branch `fix/install-rollback-dir-modes`. Matrix LKI3 (extended).

## 1. Problem

Seven `soos-invariants` tests failed in a shell with `umask 002`, a common default for user
accounts, and passed with `umask 022`. CI uses `022` and never saw them.

## 2. Causes

| Test | Cause |
|---|---|
| `test_lki3_late_failure_rolls_back_the_adapters` | **Defect of `scripts/install.sh`** |
| `test_rh8_cargo_config_above_or_in_the_checkout_is_refused_before_build` | Fixture: `~/.cargo` created `0775`, rightly refused by `setup.sh` |
| `test_cpp4_manager_environment_mismatch_skips_the_companion`, `test_set_u12_template_replaced_user_file_untouched`, `test_set_u22_rollback_stops_a_unit_started_by_the_run`, `test_set_u23_backup_path_must_be_a_regular_file` | Fixture: `~/.config/soos` created `0775`, rightly refused by `setup.sh` |
| `test_set52_companion_only_refusals_without_cargo_or_with_unreadable_daemon_toml` | Fixture: `daemon.toml` created `0664`, then put back to `0644` before the second snapshot |

The defect does not depend on the umask. `ensure_dir ... owned` sets the mode of an existing
soos-owned directory (GNOME extension, KDE wallpaper, `/var/lib/soos` and its subdirectories,
`libexec`), and the lock-screen eyes step ran a plain `chmod`. Neither recorded the previous mode,
so a failed installation reported "all changes were rolled back" while those modes stayed changed.

## 3. Change

- `ensure_dir` journals the previous mode of an existing directory before it changes it, and
  `rollback` restores it last, after the removals. A mode that cannot be restored is reported as an
  incomplete rollback. The lock-screen eyes step uses `ensure_dir ... owned` too.
- `stat` joins the tools that the preflight requires.
- Fixtures set the modes they need. No assertion changed. LKI3 creates four existing directories
  with explicit modes, so its unchanged whole-tree comparison fails without the fix under any umask.

`setup.sh` is unchanged: its refusals of group-writable configuration directories are correct.

## 4. Residual

A live installation as root also runs `chown` on `/var/lib/soos`, three of its subdirectories and
the runtime directory. The rollback does not restore a previous owner, as before.

## 5. Verification

- LKI3 fails under `umask 022` before the fix and passes after it.
- `cargo test --locked -p soos-invariants --all-features` passes under `umask 002` and `umask 022`.

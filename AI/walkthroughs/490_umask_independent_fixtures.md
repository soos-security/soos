# Walkthrough 490: store, enrolment and companion tests pass under `umask 002`

Branch `test/umask-independent-fixtures`. Test fixtures only; no production code changes.

## 1. Problem

In a shell with `umask 002`, a common default for user accounts, 90 tests of three crates failed.
They passed with `umask 022`, which CI uses. Branch `fix/install-rollback-dir-modes`
covers the same problem in `soos-invariants`.

| Crate | Failing tests |
|---|---|
| `soos-biometric-store` | 5: `crud_tests` (3), `encryption_tests` (1), `metadata_tests` (1) |
| `soos-enrollment-cli` | 6: `debug_vision_tests` (3), `import_tests` (3) |
| `soos-remote` | 79: `it` (74), `ring_server_tests` (5) |

## 2. Causes

`tempfile::tempdir()` creates its directory with `0777` minus the umask, so `0775` here.

| Group | Fixture | Refused by |
|---|---|---|
| Template store | The temp directory itself, or a directory made with `create_dir_all`, used as an existing store | `validate_store_dir` |
| `debug-vision` report | Report written in the temp directory | `open_pinned_report_dir` |
| Passkey, push and offline stores | Stores kept in the temp directory of the harness: 503 `store_unavailable` or `unavailable` | `check_parent_dir` |
| `load_config` | `remote.toml` written `0664` in a `0775` directory | `load_config_with_android_for_uid`, `check_config_dir` |

These refusals are correct. No production code of the three crates creates a file or a directory
with a mode that depends on the umask and then refuses it: the stores, their lock and temporary
files, the reports and the keys are created with `0600` or `0700`, and
`scripts/install_remote.sh` creates `~/.config/soos` under `umask 077`.

## 3. Change

- `soos-remote`: `tempdir_0755()` in `tests/common/passkey.rs`, next to `write_file_mode`, creates a
  temp directory with mode `0755`, the mode CI always tested. The harnesses and suites that keep
  the passkey, push or offline store in a temp directory use it, except those that already set
  `0700` themselves. The two tests of `load_config` write their files with an explicit `0644`.
- `soos-biometric-store`: `crud_tests` uses the same kind of helper. The two other suites let the
  store create its own directory, as the rest of the crate does.
- `soos-enrollment-cli`: `debug_vision_tests` uses the helper; `import_tests` lets the store create
  its own directory.

The mode is `0755` and not `0700` so that these tests still show that a directory which others can
read is accepted. Some refusal tests that passed under `umask 002` changed too: the directory mode
alone satisfied them there (a symbolic link as the lock file in `credentials_tests`, for example).

No assertion was changed, removed or weakened.

## 4. Verification

- `cargo test --locked -p <crate> --all-features` for the three crates, under `umask 002` and
  `umask 022`: everything passes except `test_camera_device_path_uses_stable_by_id`
  (`crates/enrollment-cli/tests/model_id_tests.rs`). It reads the real cameras of the machine and
  fails under any umask on the development machine. It is left as it is.

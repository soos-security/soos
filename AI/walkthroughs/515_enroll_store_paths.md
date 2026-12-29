# Walkthrough 515: `soos-enroll` works on the stores of `daemon.toml`

- **Date**: 2026-12-29
- **Issue**: #949 (audit finding F-016). **Branch**: `fix/enroll-store-paths`
- **ADR**: 2026-12-29 "`soos-enroll` Works on the Stores of `daemon.toml`, and `rekey` Never Replaces the Key of an
  Empty Store by Default"
- **Matrix criteria**: ESP1 to ESP17 (new)

## 1. Problem

`soos-daemon` takes the paths of its stores and keys from `daemon.toml`; `soos-enroll` ignored them. On a host with a
relocated store and a key at its default path, `rekey` found an empty directory, replaced the key and reported success.
Every template or snapshot of the relocated store was lost.

## 2. What changed

- `soos_camera_v4l::daemon_config::parse_daemon_store_paths` reads the four paths for the CLI. The daemon keeps its
  own typed fields, because the contract THF2 compares them with the list of known keys. A test of the daemon compares
  both readers on 38 texts, valid and invalid.
- `crates/enrollment-cli/src/store_paths.rs` applies the order: option, `daemon.toml`, default. Every subcommand goes
  through it, `migrate` and `keys` included. An unusable `daemon.toml` is an error unless options give every path the
  command uses.
- `soos-biometric-store` and `soos-evidence-store` refuse to rotate the key of a missing or empty store, before a new key
  is staged and again before the commit. The confirmed variants are separate functions.
- `rekey` checks both stores before it changes either, names the key file and the directory, and takes
  `--allow-empty templates` and `--allow-empty evidence`. Its summary names the paths.
- After the first review: `rekey` refuses one key file for both stores. It compares the plain, sealed and staged files of
  both keys by name and by inode, and refuses when it cannot. `keys seal` and `keys unseal` had the same loss with hard
  links only, because they overwrite the file they retire; they refuse that case.
- Also after the review: an evidence partition or snapshot that is a symbolic link stops the rotation (it was skipped
  without a word), and a refused path of `daemon.toml` names its key and its file.

## 3. Tests

New tests ESP1 to ESP13 and ESP15 to ESP17; those of the review failed before its fixes, except the run of the `migrate`
builders and the copy of a shared key, which cover what already worked. With the guard switched off, ESP1, ESP3, ESP4 and ESP5 fail, which shows the reported loss.

`test_ksl14_seal_unseal_store_build_and_rekey_on_a_sealed_store` (KSL14) rotated a sealed evidence key whose directory
did not exist, without a confirmation, which the new rule refuses. The owner agreed on 2026-12-29 to change its setup
only: it now stores one evidence snapshot first. Every assertion is unchanged.

## 4. Limits

- Not tested on an installed system with a relocated store (ESP14).
- A daemon started with `--config` on another file is not followed.
- The CLI still refuses paths outside its list of prefixes (for example `/srv`), which the daemon accepts.
- The bind mount for a store under `/srv` and the copy with `install` are documented but were not run on a system; the
  copy is covered by a test with a plain file copy.
- The second check, before the commit, covers a directory that changes during the run; no test reproduces that race.

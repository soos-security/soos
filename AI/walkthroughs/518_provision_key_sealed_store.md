# Walkthrough 518 — An upgrade never creates a key beside the real one

- **Date**: 2026-12-29
- **Issue**: #933 (audit of 2026-12-24, finding F-023) — **Branch**: `fix/provision-key-sealed-store`
- **ADR**: 2026-12-29 "Installing or Upgrading Never Creates a Key Beside the Real One"
- **Matrix criteria**: KSL20 to KSL27 (new)

## 1. Problem

- `provision-master-key` runs at every package upgrade, `install.sh` run and NixOS daemon start, and knew only
  `master.key`. On a store sealed with `soos-enroll keys seal --tpm2` it created a new plain key beside
  `master.key.cred`. The daemon then refused to start, and no soos command could repair the store.
- With templates and a lost key it created a useless key, which hid `MissingKeyWithData`.
- `setup.sh` ran the system phase again on every full run of a sealed host.

## 2. Design

- **Helper**: no key when `master.key.cred`, `master.key.cred.next` or `master.key.next` exists (a dangling link
  counts), nor when `biometrics` holds a regular `*.cbor.enc` file or cannot be examined. Exit status 0 in both
  cases; the second one prints a warning. An empty host gets its `0600` key as before.
- **One decision**: `install.sh` has no key test of its own any more. It reads the report of the helper and
  journals the key only when the helper generated it. A key that existed, or that another process published
  meanwhile, is never removed by the rollback.
- **`setup.sh`**: `master.key.cred` counts as the key.
- **RPM `%posttrans`**: found while reading the callers. A copy `.master.key.upgrade` left by an earlier upgrade
  was restored as `master.key` when that file was absent, so also on a store sealed since. It now stays where it is.
- **Messages**: `KeySealIncomplete` and `SealedKeyMismatch` name both files and tell to delete neither. The guide
  (section 7.3.1) gives the repair: move the plain file away, check, and move it back if face unlock fails.
- `evidence.key` has no such defect: no script creates it.

## 3. Tests

KSL20, KSL21 and KSL23 to KSL27 were written first and failed. KSL22 passed before the change: it pins that the
first key is still created. The helper runs for real on temporary directories; the key step of `install.sh` and
`%posttrans` run alone, cut out of their files; `setup.sh` runs in its harness with stubs. No existing test was
edited.

## 4. Limits

- Not tested: a real dpkg, rpm or pacman upgrade of a sealed store, a real `systemd-creds` or TPM2, and NixOS.
- A store that an older version already broke is not repaired by itself: the owner follows section 7.3.1.
- The helper counts any regular `*.cbor.enc` file as a template, the daemon only `<uid>.cbor.enc`. With another
  name the helper warns, and the daemon creates the key itself at its next start.
- If `install.sh` is killed between the creation of the key and its journal entry, the key stays. It is a valid
  first key of an empty host, and the next run keeps it.
- ShellCheck, cargo-deny and Docker are not installed on the development PC; CI runs them.

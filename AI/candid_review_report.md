# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/debug-report-path`
- **Base (merge-base)**: `bfb1473`
- **Reviewed-Diff-Fingerprint**: `3ddcc3253eca2b4e298e524d1cf6c35dd752978171062720e18c8bf964e50ce0`
- **Audited Files**: `crates/enrollment-cli/src/service.rs`, `crates/enrollment-cli/tests/debug_report_path_tests.rs`, `Docs/ENROLLMENT_CLI.md`, `AI/walkthroughs/285_debug_report_pinned_directory.md`

Static review only.

## 1. Executive Summary

The change fixes GitHub #526 (ENRL-03). `write_debug_report` now pins the output directory with `open_pinned_report_dir`. That function opens each component with `O_PATH | O_DIRECTORY | O_NOFOLLOW` relative to the previous descriptor, and requires the final directory to be owned by the effective user and not group- or world-writable. The report is then created relative to the pinned descriptor with `O_CREAT | O_EXCL | O_NOFOLLOW` and mode 0600. The merge base equals `origin/main` (`bfb1473`), so the rebase is clean. The diff touches `service.rs` only in the imports and the new code, so `validate_model_version` and `format_enrolled_table_row` (#527) are intact. The new imports `File` and `AsRawFd` do not conflict. The production code has no `unwrap`, `expect` or `unsafe`, and the crate keeps `#![forbid(unsafe_code)]`. `libc`, `nix` and `tempfile` are already dependencies. Only new tests are added and no existing test is modified. All content is in English.

## 2. Findings

1. SUGGESTION: `test_enrl03_create_is_relative_to_the_pinned_directory` is a source-text grep, so it is brittle. The behavioural tests cover the real contract.
2. SUGGESTION: Intermediate components are protected against symlinks and swaps but their ownership is not checked. Only the final directory is. This is acceptable given the descriptor chain, and the walkthrough documents it.
3. MINOR: The pinning depends on `/proc` being mounted. It fails closed with an Io error, which is acceptable.
4. MINOR: Compatibility: output paths through symlinks (for example `/var/run`) are now refused. This is documented in walkthrough 285.
5. SUGGESTION: The earlier `symlink_metadata` pre-checks are now redundant with the pinned open. They are harmless, give clearer error messages, and the final `O_EXCL | O_NOFOLLOW` open remains the authoritative check.

No CRITICAL or MAJOR findings.

**VERDICT: APPROVED**

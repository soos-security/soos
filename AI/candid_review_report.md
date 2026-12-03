# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/debug-report-path`
- **Base (merge-base)**: `8d47b43`
- **Reviewed-Diff-Fingerprint**: `f5e11844dddf0c094f74d2b626268ff9000975f8a1de9d2d943ba7d3867e8e81`
- **Audited Files**: `AI/walkthroughs/285_debug_report_pinned_directory.md`, `Docs/ENROLLMENT_CLI.md`, `crates/enrollment-cli/src/service.rs`, `crates/enrollment-cli/tests/debug_report_path_tests.rs`

Static review only.

## 1. Executive Summary

The change fixes GitHub #526 (ENRL-03). `open_pinned_report_dir` walks the parent path from `/` with `O_PATH | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`, each component opened as `/proc/self/fd/<prev>/<name>`, then checks owner (euid) and `0o022` on the final descriptor, and the report is created as `/proc/self/fd/<dirfd>/<name>` with `O_CREAT | O_EXCL | O_NOFOLLOW`, mode 0600. The technique is sound: the procfs magic link is an intermediate component and is followed, while `O_NOFOLLOW` applies to the last component only; `OpenOptions::read(true)` plus `O_PATH` yields `O_RDONLY | O_PATH`, which the kernel accepts; `fstat` on an `O_PATH` fd works; `.` and `..` cannot reach the loop (absolute path, `Path::components` drops `.`, `..` is refused, `file_name()` is `None` for a trailing `..` and never contains `/`); without `/proc` the open fails with ENOENT and maps to `Io` (fails closed); `dir` stays alive until the file is opened and every replaced descriptor is dropped (no leak); no `unwrap`/`expect`; no unsafe; English only. The existing contract tests (symlinked output, symlinked parent, existing file, non-directory parent, traversal and relative paths) are still caught by the unchanged pre-checks or by the new refusals, with the same error variants. Temp directories created by `tempfile` are 0700 and owned by the caller, and the default `/var/lib/soos/debug` is root 0700, so both pass the new owner and mode check. Only tests were added. No CRITICAL or MAJOR issue.

## 2. Findings

1. **MINOR** - Behaviour change: legitimate system symlinks in the path (for example `/home` -> `/var/home` on Fedora Silverblue, a symlinked `TMPDIR`) and any group/world-writable or non-euid-owned output directory (such as `/tmp` itself or a user's home when run as root) are now refused, with no canonicalization. This is fail-closed and consistent with the issue; the walkthrough and `Docs/ENROLLMENT_CLI.md` should keep stating it, and the refusal message could name the offending component.
2. **MINOR** - `test_enrl03_create_is_relative_to_the_pinned_directory` slices `service.rs` text with `find("\n}\n")` and `contains(".open(path)")`; it depends on rustfmt layout and would not catch `.open(&path)` or an alias. It is a tripwire, not proof; the behavioural tests above it carry the real contract.
3. **MINOR** - Only the final directory is owner/mode-checked; intermediate components are only pinned (no symlink, no swap after open). This is sufficient because the final descriptor is what the file is created in, but the doc comment could say so explicitly. There is no test for the ownership branch (needs root or a foreign-owned directory) nor for the swap race itself.
4. **SUGGESTION** - The earlier `symlink_metadata` pre-checks in `write_debug_report` are now redundant for security (they remain useful for the exact refusal messages and the existing tests); a comment saying they are advisory only would avoid future confusion. `EACCES`/`ENOENT` on a component surface as `Io`, which is fine.
5. **SUGGESTION** - `ENOTDIR` and `ELOOP` are folded into one message ("symbolic link or not a directory"); acceptable, though a non-directory component could be reported more precisely.

**VERDICT: APPROVED**

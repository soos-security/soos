# Walkthrough 285 — `debug-vision --output` Pinned, Symlink-Free Directory

- **Date**: 2026-12-03
- **Issue**: GitHub #526 `ENRL-03` (security review 2026-11-10, tracking issue #477) — no
  backlog id (GitHub-only review finding) — **Branch**: `fix/debug-report-path`

## 1. Context & Objectives

`write_debug_report` refused a symbolic link only as the final component and as the last
component of the parent (`lstat`), then opened the report by its full path name. An earlier
component could be a symbolic link, and the parent could be swapped between the check and the
`open(2)`. `/home` and `/tmp` are allowed prefixes, so root could create a file of the
administrator-chosen name in a directory chosen by an unprivileged user.

## 2. Changes

- `crates/enrollment-cli/src/service.rs`: `open_pinned_report_dir` opens the output directory
  component by component with `O_PATH | O_DIRECTORY | O_NOFOLLOW`, each step relative to the
  previous descriptor through `/proc/self/fd/<fd>/<name>` (no `unsafe`, the crate keeps
  `forbid(unsafe_code)`). The pinned directory must be owned by the effective user and not
  writable by its group or others. The report is created with
  `O_CREAT | O_EXCL | O_NOFOLLOW`, mode `0600`, relative to that descriptor.
- `Docs/ENROLLMENT_CLI.md`: the refusal rules.

## 3. Tests

`crates/enrollment-cli/tests/debug_report_path_tests.rs`: a private directory is written with
mode `0600`; a symbolic link in an intermediate component, a world-writable and a
group-writable directory are refused and leave no file; the report is never opened by its
full path name. The existing `debug_vision_tests.rs` contracts (symlinked output, symlinked
parent, existing file never truncated) still hold.

## 4. Compatibility

An output path through a symbolic link (for example `/var/run` instead of `/run`, or a
`/home` that is itself a link) is now refused; the default `/var/lib/soos/debug` (root,
`0700`) is unaffected.

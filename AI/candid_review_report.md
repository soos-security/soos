# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/packaging-release-slice`
- **Base (merge-base)**: `cb73832e` (after the rebase onto #768, #770, #771)
- **Reviewed-Diff-Fingerprint**: `571d685bdadda962e3b8b5350ac547955216f00c64c6c7d6169220f057404209`
- **Audited Files**: `.github/workflows/ci.yml`, `AI/BACKLOG.md`, `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/363_gui_desktop_appstream_metadata.md`,
  `Docs/CI_CD_AND_SECURITY.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/RELEASING.md`,
  `crates/gui/src/brand.rs`, `crates/gui/src/main.rs`, `crates/gui/tests/brand_layout_tests.rs`,
  `nix/package.nix`, `packaging/arch/PKGBUILD`,
  `packaging/desktop/io.github.soos_security.soos.desktop`,
  `packaging/desktop/io.github.soos_security.soos.metainfo.xml`,
  `packaging/desktop/io.github.soos_security.soos.svg`, `packaging/rpm/soos.spec`,
  `scripts/install.sh`, `scripts/uninstall.sh`, `scripts/validate_desktop_metadata.sh`,
  `tests/invariants/src/desktop_metadata_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

The diff ships a desktop entry, AppStream metainfo and scalable icon for `soos-gui` under the app
id `io.github.soos_security.soos`, sets that id on the GUI window, installs the three files from
the Arch, RPM and Nix recipes and `scripts/install.sh`, removes them in `scripts/uninstall.sh`, and
adds a strict validation script plus a `desktop-metadata` CI job aggregated by `CI Success`. No PAM,
daemon, IPC or biometric code is touched. The shell changes reuse the journaled, rollback-aware
`ensure_dir` / `tracked_install` helpers and refuse symbolic links on every path component below
`<prefix>/share`. No CRITICAL or MAJOR defect was found; three MINOR notes and one suggestion are
listed.

Rebase check: the code, script, packaging, CI and test hunks of the rebased commit are
byte-identical to the pre-rebase commit `1c5a66f1`; the only difference is one blank line in
`AI/VERIFICATION_MATRIX.md` (see the MINOR finding). No conflict marker in the AI records.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched: `crates/gui/tests/brand_layout_tests.rs` (additions only, DSK6),
  `tests/invariants/src/desktop_metadata_contract.rs` (new), `tests/invariants/src/lib.rs`
  (one `mod desktop_metadata_contract;` line).
- Removed/changed assertions (`^-` with assert/#[test]/proptest/should_panic): **0**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance/epsilon): **0**.
- Inline `mod tests` changes: **0**.

No existing test is weakened. The new tests that spawn processes (`run_install` /
`run_uninstall`) run `bash scripts/install.sh --destdir <scratch> --skip-systemd --skip-models`
and `bash scripts/uninstall.sh --destdir <scratch> --keep-data --skip-systemd` into a per-PID
directory under `std::env::temp_dir()`; with a non-empty `DESTDIR` the installer is not a live
install (no group creation, no systemd, no PAM stack edits). No `sudo`, `pkexec` or host-level
command is run by any test.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: app id mismatch between window, `.desktop`, `Icon=`, `StartupWMClass=`, metainfo `<id>`,
  `<launchable>` and file names. All derive from `io.github.soos_security.soos`; `APP_ID` is the
  single Rust constant and DSK6 pins it. PASS.
- Tried: `Exec=` launching something privileged. `Exec=soos-gui` (no `pkexec`, `sudo`, `run0`,
  `su`), `Terminal=false`, no `[Desktop Action]` group; the invariant suite asserts the absence of
  elevation words. PASS.
- Tried: metainfo screenshots pointing at missing files. The three PNGs exist under
  `Docs/assets/screenshots/`. PASS.
- Tried: RPM `%files` vs `%install` drift. All three paths are installed with `install -Dpm 0644`
  and listed in `%files`; Arch and Nix use `install -Dm644` with the same destinations. Icon cache
  refresh is left to distribution triggers (pacman hook, RPM file trigger). PASS.

### PAM Concurrency & Deadlines
- Not affected: no change under `crates/pam` or the daemon. PASS.

### Panic Safety & Fail-Closed
- `crates/gui/src/main.rs` only adds `.with_app_id(...)` to the viewport builder; no new
  `unwrap`/`expect` in production code. No path toward `PAM_SUCCESS`. PASS.

### Test Integrity & Anti-Weakening
- DSK8 would fail on a plausible wrong implementation: wrong mode (asserts `0o644`), wrong bytes
  (byte comparison with the source), removal of foreign files (asserts a foreign `.desktop`
  survives), or writing/removing through a symlinked `share/applications` (asserts nothing is
  created in or removed from the link target). DSK9 checks the job, its runner, its apt line and
  its membership in `CI Success`. PASS.

### Memory, Bounds & Secrets
- Install: each relative path component under `${DESTDIR}${PREFIX}/share` is checked with `-L`
  before `ensure_dir` creates missing ones (journaled in `JOURNAL_DIRS`, re-moded only when
  created); `tracked_install` writes a temp file in the same directory and `mv -f` renames it over
  the destination, so a symlink at the final name is replaced, not followed; any previous file is
  backed up for rollback. All expansions are quoted; the source list is a constant array. PASS.
- Uninstall: removes exactly the three fixed names; skips (warns) when any component below
  `share` is a symlink; `rm -f` on a final-name symlink removes the link only; `rmdir` of emptied
  directories (deepest first, stopping at the first non-empty one) only when `DESTDIR` is set, so
  shared live directories are never removed. `"${desktop_dirs[@]}"` on an empty array is safe
  under `set -u` on bash >= 4.4. PASS.
- SVG icon: plain paths and fills, no script, `<image>` or external reference. PASS.

### Supply Chain & Automation
- `desktop-metadata` job: `actions/checkout` pinned to the same SHA as every other job
  (`3d3c42e5...`, v7.0.1) with `persist-credentials: false`; inherits workflow-level
  `permissions: contents: read` and adds none; `runs-on: ubuntu-24.04`, matching the repository
  policy of pinning apt-based jobs (GitHub #725, as `clippy`); `timeout-minutes: 10`; no
  `${{ github.event.* }}` interpolation in `run:`. PASS.
- Vacuous pass: `ci-success` fails on any result other than `success`, so a skipped
  `desktop-metadata` (e.g. `lint` failing) makes it fail; both jobs share the same
  `github.event_name != 'schedule'` condition, so on every event where `CI Success` runs the new
  job runs too. PASS.
- `validate_desktop_metadata.sh`: `set -euo pipefail`, exits 2 when a validator is missing (never
  a silent pass), `--strict --no-net` (warnings fail, no network fetch). PASS.

### English-Only Policy
- Code, comments, docs, desktop entry and metainfo strings are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `AI/BACKLOG.md:2074`, `AI/DECISIONS.md:244`,
  `AI/walkthroughs/363_gui_desktop_appstream_metadata.md:5`, `AI/VERIFICATION_MATRIX.md:4208` —
  the records name the branch `feat/packaging-release-artifacts`, but the work is on
  `feat/packaging-release-slice`. Align the branch name in the four records (no tooling reads it,
  so nothing fails today).
- **[MINOR]** `scripts/install.sh:1105-1112` / `scripts/uninstall.sh:847-866` — the symlink
  refusal covers the components below `${DESTDIR}${PREFIX}/share` but not `share` itself or the
  prefix (e.g. a `/usr/local/share` symlink). This matches the existing GNOME extension and
  lockscreen handling and the prefix is operator-supplied, so it is not a regression; consider
  extending the `-L` walk to `${PREFIX}/share` in a follow-up for consistency.
- **[MINOR]** `AI/VERIFICATION_MATRIX.md:4207-4208` — rebase artifact: the blank line before
  `## Component: \`desktop-metadata\`` was lost, so the heading directly follows the "Still open
  on #707" paragraph of the previous section. CommonMark still renders it as a heading; restore
  the blank line for consistency.
- **[SUGGESTION]** `AI/DECISIONS.md:244` — the new ADR entry lacks the "— Status: Accepted"
  marker the neighbouring entries carry.

## 5. Final Verdict

**VERDICT: APPROVED**

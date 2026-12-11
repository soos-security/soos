# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `fix/gui-daemon-p3-batch`
- **Base (merge-base)**: `7679b54c` (rebased onto #761)
- **Reviewed-Diff-Fingerprint**: `cfd75d2dc7894009aa2b125d9cddf2dcd5bc8d8b865d0c486514ea47dd8dccff`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/341_gui_non_dumpable.md`, `AI/walkthroughs/343_locked_hint_single_writer.md`,
  `AI/walkthroughs/344_gui_polkit_actions.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`,
  `Docs/GUI_APPLICATION.md`, `Docs/MEMORY_PROTECTION_AND_SWAP.md`,
  `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/admin-cli/src/{args,error,feature_switch,lib,main}.rs`,
  `crates/admin-cli/tests/feature_switch_tests.rs`, `crates/gui/Cargo.toml`,
  `crates/gui/src/{feature_control,lib,main,privileged,process_guard}.rs`,
  `crates/gui/tests/{feature_control_tests,process_guard_tests}.rs`, `packaging/arch/PKGBUILD`,
  `packaging/polkit/org.soos.policy`, `packaging/rpm/soos.spec`, `scripts/install.sh`,
  `scripts/uninstall.sh`, `tests/invariants/src/{lib,locked_hint_owner_contract,polkit_actions_contract,setup_contract}.rs`

## 1. Executive Summary

Three changes: (#552) `soos-gui` sets `RLIMIT_CORE` 0/0 and `PR_SET_DUMPABLE 0` as the first
statement of `main`; (#706) documentation, ADR and a static invariant that no soos program writes
logind `LockedHint`; (#758) a dedicated `org.soos.policy` (`org.soos.admin`, `org.soos.enroll`,
bound by `exec.path`, `auth_admin` everywhere) plus root-only `soos-admin face|presence
enable|disable`, which the GUI now runs through `pkexec` instead of `/usr/bin/touch` and
`/usr/bin/rm`. No CRITICAL or MAJOR finding. The polkit defaults are identical in strength to the
generic `org.freedesktop.policykit.exec` action they replace (`auth_admin` for any, inactive and
active; no `_keep`, no `yes`). The two changed GUI assertions remain exact, fixed, absolute-path
`pkexec` vectors.

Rebase re-check (onto `7679b54c`, #761 legacy push sender retirement): same 33 files and
+1881/-50 as the previous review; the only conflict, `tests/invariants/src/lib.rs`, keeps both
`legacy_push_sender_retirement_contract` and `polkit_actions_contract` (no duplicate module).
#761 does not touch `scripts/install.sh` or `scripts/uninstall.sh`; its `scripts/setup.sh`
change adds no `SetLockedHint` call (LKH1 still sees only the excluded `info` line) and no new
`presence.disable` reader (PFP1 known list still complete); its `Docs/REMOTE_COMPANION.md` and
`AI/DECISIONS.md` / `AI/VERIFICATION_MATRIX.md` rows are intact next to this branch's
additions. Removed assertions are the same six lines analysed in section 2.

## 2. Test Changes

Mechanical listing (`target/candid_diff.patch`):

- Removed/changed assertions: only `crates/gui/tests/feature_control_tests.rs` (patch lines
  1219-1249):
  - `test_obt_programs_are_absolute`: `assert_eq!(TOUCH_PROGRAM, "/usr/bin/touch")` and
    `assert_eq!(RM_PROGRAM, "/usr/bin/rm")` replaced by assertions that `privileged.rs` no longer
    names `/usr/bin/touch` / `/usr/bin/rm`. The constants were deleted by #758 (its acceptance:
    the flags never run coreutils under `pkexec`, GPA6). The rest of the test, the exact
    absolute `SOOS_ADMIN_PROGRAM` / `PKEXEC_PROGRAM` / `SYSTEMCTL_PROGRAM` checks, is unchanged.
    Justified, not weakened.
  - `test_obt_system_flag_commands_are_fixed_pkexec_vectors`: the four expected vectors changed
    from `[TOUCH, <flag path>]` / `[RM, "-f", "--", <flag path>]` to exact
    `[SOOS_ADMIN_PROGRAM, "presence"|"face", "disable"|"enable"]`, still `assert_eq!` on the
    whole vector and on `PKEXEC_PROGRAM`. Equally strict: a fixed vector, absolute program, no
    caller-controlled element; the flag path moved into `soos-admin`, where GPA2 pins it to the
    daemon constants. Justified by #758 (owner decision Q3).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline test modules changed: none.
- New tests: GPA1-GPA5 (`admin-cli`), GPA6 (GUI source scan), GPA7-GPA12 (invariants), GND1-GND3,
  LKH1-LKH4, one extra assertion in `setup_contract::test_pfp1_*` (additive).
- `test_gpa5_binary_refuses_without_root` returns early as root: this only avoids mutating the
  host `/etc/soos`; it is a new test, not a weakening of an existing contract.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: GUI "presence on" removing the face flag or vice versa: `admin_subcommand` maps
  Global to `face`, Presence to `presence`; `present=true` to `disable`. Same flag and effect as
  the old touch/rm. PASS.
- Tried: `soos-admin face disable /tmp/x`, `--root`, `--etc-dir`: clap refuses (GPA1); the
  binary always uses the constant `/etc/soos`. PASS.
- Tried: drift of flag names from the daemon: GPA2 and the PFP1 extension pin them. PASS.
- Polkit: `exec.path` binds every `pkexec /usr/bin/soos-admin` (including `network-lock`) to
  `org.soos.admin`; same `auth_admin` as before, so no privilege change, only the dialog text.
  Under a non-`/usr` prefix the file is not installed and the generic action stays. PASS.
- LockedHint: no shipped program calls `SetLockedHint` (grep: only an `info` line in
  `scripts/setup.sh`, excluded explicitly by LKH1). PASS.

### PAM Concurrency & Deadlines
- `crates/pam` untouched. N/A, PASS.

### Panic Safety & Fail-Closed
- `feature_switch.rs`: no `unwrap`/`expect`/indexing; every I/O error maps to
  `AdminCliError::FeatureSwitch`. The root check precedes any change. PASS.
- `disable` with an existing entry of any type (file, directory, symlink): reported success
  without touching it; the daemon and PAM treat any entry as "off", so this is fail closed. PASS.
- `enable` on a directory in place of the flag: error, face stays off. PASS.
- `process_guard`: failures are reported and logged at `warn`, never abort start-up
  (best-effort hardening, as the issue specifies). PASS.

### Test Integrity & Anti-Weakening
- See section 2. Tests can fail against plausible wrong implementations: GPA3 checks mode 0644
  and zero length; GPA4 would catch a `File::create` (follows the link and creates the target);
  GND3 would catch the guard moved after `logging::init()`. No test runs real `pkexec`,
  `systemctl` or `sudo`: the only spawns are the built `soos-admin` as non-root (GPA5),
  an optional `xmllint --noout`, and `bash scripts/install.sh|uninstall.sh` with `--destdir`
  into a temporary stage plus `--skip-systemd --skip-models`. PASS.

### Memory, Bounds & Secrets
- Symlink races in `/etc/soos` (root-owned 0755): `O_CREAT|O_EXCL` never follows a final
  symlink; `unlink` removes the link itself; the mode is set by `fchmod` on the new descriptor,
  independent of the umask. PASS.
- Core dumps: hard `RLIMIT_CORE` 0 is inherited by helpers; `PR_SET_DUMPABLE 0` also blocks
  same-user ptrace. The GUI reads no `/proc/self/*` file that non-dumpable would make
  root-owned (grep). `pkexec` is setuid and passes its subject UID from `getuid()`, so polkit
  subject resolution is unaffected. PASS.
- No new logging of frames, embeddings or credentials. PASS.

### Supply Chain & Automation
- `nix` features `process` and `resource` added to `soos-gui` (crate already in the graph); no
  new crate. `install.sh` refuses a symlinked `polkit-1` / `actions` directory before
  `ensure_dir` and the atomic `tracked_install` 0644; `uninstall.sh` removes only
  `org.soos.policy` and refuses through links; all expansions quoted. RPM `%files` and PKGBUILD
  updated. PASS.

### English-Only Policy
- All code, comments, docs and commit messages reviewed are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `scripts/install.sh:1070` — the symlink refusal checks only
  `${DESTDIR}/usr/share/polkit-1` and `.../actions`, not `${DESTDIR}/usr/share` or
  `${DESTDIR}/usr`. On a live system those are root-owned and a staging tree belongs to the
  caller, so this is not exploitable; noted for consistency only.
- **[SUGGESTION]** `crates/admin-cli/src/feature_switch.rs:81` — `disable` reports
  `FileAction::Written` for a pre-existing directory or symlink; a distinct "already present"
  message in `main.rs` would be clearer to an administrator. Behavior stays fail closed.
- **[SUGGESTION]** `AI/walkthroughs/` — numbering jumps 337, 341, 343, 344; confirm 338-340 and
  342 are reserved by parallel branches.

## 5. Final Verdict

**VERDICT: APPROVED**

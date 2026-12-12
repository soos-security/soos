# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/intruder-lights` (GitHub #743 part 3, `soos-lights`)
- **Base (merge-base)**: `81d8205` (re-bound after the origin/main merge a4780b0 and fix 26e81d2: every changed line per file identical to the approved diff except `crates/lights/src/record.rs` `from_hex`, which now zips even and odd bytes after the unchanged odd-length check (equivalent, no indexing; record_tests 20/20); conflict resolutions in AGENTS.md, AI/ARCHITECTURE.md and project-facts.md keep main's `proximity` rows and add only this branch's lines; nothing from main leaks into or is dropped from the branch diff)
- **Reviewed-Diff-Fingerprint**: `5e06256ea6668074087e7eda039fa100b1d77d7377c2312b079070acd92ec0dc`
- **Audited Files**:
  - Agent and project docs: `.agents/skills/dev-workflow/references/project-facts.md`,
    `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
    `AI/architect_spec_intruder_alarm.md`, `AI/auditor_constraints_intruder_alarm_3.md`,
    `AI/walkthroughs/405_intruder_lights_openrgb.md`.
  - Workspace manifests: `Cargo.lock`, `Cargo.toml`.
  - Docs: `Docs/INTRUDER_CRATE.md`, `Docs/LIGHTS_CRATE.md`, `Docs/NIXOS.md`, `Docs/README.md`,
    `Docs/REMOTE_COMPANION.md`.
  - `crates/intruder`: `src/{alarm_signal,strobe}.rs` and `tests/lights_seam_tests.rs`.
  - `crates/lights/**`: `Cargo.toml`, `src/*`, `src/sdk/*` and `tests/*`.
  - Nix: `nix/module.nix`, `nix/package.nix`.
  - Packaging: `packaging/arch/PKGBUILD`, `packaging/debian/rules`, `packaging/rpm/soos.spec`,
    `packaging/soos-lights.service`.
  - Scripts: `scripts/install.sh`, `scripts/uninstall.sh`.
  - Invariants: `tests/invariants/src/{intruder_alarm_contract,lib,lights_contract}.rs`.

## 1. Executive Summary

This is the second pass. The first pass, at fingerprint `805f6623…`, ended in
CHANGES_REQUESTED with 2 MAJOR, 2 MINOR and 2 SUGGESTION findings. Fix commits `9df96cd` and
`9402a36` address all six.

I reviewed the delta `3b5b137..HEAD` and the code it affects:
- the transport error path;
- the driver session open;
- the `match_record` callers in the activation carry-over, the replay and `locate`;
- the RPM sections.

**First-pass findings:**

| # | First-pass finding | Status after the fixes |
|---|---|---|
| 1 | RPM `%files` lines placed inside `%install` | **Fixed.** Both lines are now in `%files`, next to `soos-lock-widget`. A new additive invariant parses the two sections. |
| 2 | C5: a header refusal does not break the connection | **Fixed.** Any `read_packet` error (header refusal, short read, deadline) now sets `broken`. The listing therefore takes the C6 reconnect. A new test covers the oversized-header and bad-magic recovery. |
| 3 | `match_record` takes a full identity without a uniqueness check | **Fixed.** A full identity must now be unique on both sides. The `id_stable` fallback already required that, so no current device is matched twice. In the deactivation path, two identical devices are still restored through their verified index hints. After a crash, the replay skips them as ambiguous, which is the spec's skip rule. |
| 4 | Stale index before a driver's first change | **Fixed** (detailed below). |
| 5 | `ClientInfoChanged()` side effect of each confirm | **Recorded** in `Docs/LIGHTS_CRATE.md` and the walkthrough. |
| 6 | C26b carry-over instead of a replay at activation | **Recorded** as a deviation in the walkthrough and the ADR. |

**Finding 4 in detail.** Every driver connection now re-reads its device before its first
change: `Session::open` calls `controller(index)` after negotiating. The device must pass all of
these checks:
- its full identity matches the hash that the activation passes through `run_driver_checked`;
- the plan's mode index is below the mode count;
- the mode at that index has the same name;
- for a per-LED plan, the LED count is unchanged.

A `DEVICE_LIST_UPDATED` seen during the re-read triggers one more re-read, then a drop. A device
that fails the checks is dropped, and the restore still re-identifies it (C14). A stale index
therefore never reaches the server's mode table.

The public `run_driver` passes no identity, so the pinned driver tests keep their behaviour.

## 2. Test Changes

| Range | Removed or changed test lines | Additions |
|---|---|---|
| `3b5b137..HEAD` | **None** (`git diff 3b5b137 HEAD -- 'crates/*/tests' tests/`, `^-` lines: empty) | `crates/lights/tests/developer_tests.rs` gains 3 tests: `test_ita37_bad_header_breaks_the_connection_and_the_listing_reconnects`, `test_ita40_identical_devices_never_match_one_entry_twice` and `test_ita38_driver_never_writes_to_a_stale_index`. `tests/invariants/src/lights_contract.rs` gains `test_lights_rpm_files_section_lists_binary_and_unit`. |
| Whole patch | **None.** There is no new `#[ignore]`, `should_panic` or tolerance. | — |

**Earlier contract changes.** The tester's red contract `695fd0e` made two migrations:
- the `ia1b` allow-list gains `crates/lights`;
- the forbid-unsafe list gains `lights`.

Both follow from spec §3.1/§3.11 and are owner-authorized. The developer commits before the fixes
added `developer_tests.rs` (8 tests) and `test_lights_setup_never_enables_the_unit`. Every one of
those changes is additive.

## 3. Deep Reasoning Audit

### Logic & Architecture

**Wire layout, re-verified against the OpenRGB 1.0rc3 sources** (`RGBController.cpp:131`,
`:1386`, `:1571`; `NetworkServer.cpp:585-860`, `:1019`, `:1074-1123`):
- header, packet ids and the v3/v4 blob;
- the mode record;
- the size fields;
- the matrix framing.

The re-read added before the first change reuses the existing, bounded `controller()` request.

**Scenario: a garbled re-read.** The codec error makes the session fail with
`SessionError::Server`. The driver gets one reconnect, then the device is dropped, and it is
still restored. **PASS.**

**Deviation C15 (accepted).** After each frame, the driver does a `REQUEST_PROTOCOL_VERSION`
round trip:
- the server stores min(4,5)=4 again, so the negotiated version never changes;
- the wait is bounded by the absolute 2 s reply deadline;
- the server's `ClientInfoChanged()` side effect is now documented.

**Deviation C16 (accepted).** A mode with `colors_max == 0` is still driven:
- the pinned test `test_ita38_plan_custom_mode_only_without_qualifying_mode` requires it;
- upstream `SetModeDescription` copies any colour count;
- only the colours change.

### PAM Concurrency & Deadlines

There is no PAM change. In the lights crate, every new read runs under the existing absolute
reply deadline. Joins and the restore keep their bounds (`DRIVER_JOIN_MS`, `RESTORE_DEADLINE_MS`).
**PASS.**

### Panic Safety & Fail-Closed

- `clippy -D warnings` is clean for `soos-lights`.
- The panic grep of `crates/lights/src` finds nothing.
- `drive_once` carries a scoped `#[allow(clippy::too_many_arguments, reason = …)]`. That is a
  lint exemption, not a panic path.

**PASS.**

### Test Integrity & Anti-Weakening

| Check | Result |
|---|---|
| `nix develop --command cargo test --locked -p soos-lights -p soos-intruder --all-features` | Every binary is green: developer 11, driver 19, lifecycle 30, transport 14, and the rest unchanged. |
| `cargo test -p soos-invariants -- lights ia1b forbid_unsafe intruder` | 47 passed. |
| `cargo fmt --all -- --check` | OK. |

**Can the new tests fail?** Yes. The stale-index test and the bad-header test both fail against
the code as it was before the fixes.

### Memory, Bounds & Secrets

No new allocation is unbounded. The logs still carry only fixed texts and device indexes. The
identity hash is passed in memory to the driver thread and is never logged. **PASS.**

### Supply Chain & Automation

**RPM `%files` fixed; no dependency or lock change in the delta. PASS.**

### English-Only Policy

**PASS.**

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/lights/src/driver.rs:388-399` and the walkthrough's "Candid review
  follow-ups" bullet: the comment and the docs overstate one behaviour.
  - **What they say:** a `DEVICE_LIST_UPDATED` seen during the negotiation triggers one more
    re-read.
  - **What the code does:** it clears the flag (`take_list_updated()`) before the first re-read,
    so only an update seen during the re-read triggers the second read.
  - **Why it is safe:** the first re-read already happens after the negotiation and checks the
    identity, so the behaviour is still correct. Only the text is inaccurate.
  - **Suggested correction:** fix the wording in a later change.
- **[SUGGESTION]** A residual window remains between the re-read and the first `UPDATEMODE` of a
  connection, below one millisecond on loopback.
  - **The window:** if the device list changes inside it, the first frame can reach a shifted
    index before the confirmation sees `DEVICE_LIST_UPDATED` and drops the driver.
  - **Why it is acceptable:** it is far narrower than before. It is bounded by C13 (the index
    comes from the device as last read) and covered by R-2 and L1.
  - **Suggested correction:** document it next to R-2.

- **[MINOR]** `.agents/skills/dev-workflow/references/project-facts.md:56`: the forbid-unsafe summary still says "30 crates" and does not name `lights`, while `test_business_crates_forbid_unsafe_code` now lists 31 (the `(29 -> 30)` comment in `tests/invariants/src/lib.rs` is stale after main's additions). Documentation drift only; refresh in a follow-up.

## 5. Final Verdict

**VERDICT: APPROVED**

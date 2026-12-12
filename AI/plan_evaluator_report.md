# Plan Evaluation Report
- **Date**: 2026-12-12
- **Issue**: Intruder alarm Part 3b revision 6: lights-only strobe table, base-off for saving modes, durable base copy, devices OpenRGB cannot read (GitHub #743)
- **Branch**: `fix/lights-onboard-restore`
- **Base commit**: `3e826dbd` (origin/main, includes PR #821)
- **Scope**: re-check of the six revision-5 findings in `AI/architect_spec_intruder_alarm.md` Part 3b revision 6 (§3b.3a, §3b.7, §3b.8, §3b.9, §3b.12). Everything validated in the revision-5 report still holds:
  - the vignette is untouched;
  - the `soos-lights` migrations are complete, with correct arithmetic and nothing weakened;
  - the settle test is a lower bound and the transitions-only proof is deterministic;
  - the unit sandbox allows the state path.

## 1. Coverage Matrix (revision-5 findings)
| Finding | Revision-6 element | Status |
|---|---|---|
| 1 MAJOR: base copy matched by full identity only | §3b.3a "Matching": every lookup through `match_record` (full `id`, else unique `id_stable`, the runtime-replay matcher); test 5d (vii) `hidraw3 → hidraw7` replayed and deleted | Resolved |
| 2 MAJOR: state directory not plumbed or isolated | `Options.state_dir: Option<PathBuf>` from a pure `state_dir(xdg_state_home, home)` (`overrides.rs`, next to `overrides_path`), filled in `cli.rs:203-206` and `probe.rs:221-228`. `None` means no copy and no base-off. Directory creation happens only before a copy write: parents 0700 one by one, `AlreadyExists` re-checked with `symlink_metadata`, links refused; `soos/` 0700, or an existing owned directory without group/other write. Any failure gives one WARN and no base-off. The helpers `options()`/`raw_options()` use `<per-test runtime dir>/soos`; tests 8/10 add a temporary `XDG_STATE_HOME` under `env_clear()`; there is a unit test of `state_dir()`; 5d (ix) covers creation and refusals | Resolved |
| 3: stale copy plus a new alarm | Matched entries whose device reads the exact base-off state replace the fresh snapshot in the runtime record (C26b path). `base_off` is `None` (already black), so there is no extra flash write. The kept runtime record still wins (newer). The entry is deleted after a verified restore. Test 5d (viii) | Resolved |
| 4: docs called the intruder table universal | `Docs/INTRUDER_CRATE.md:29` and `:114` reworded (both phrases verified in the file); `Docs/LIGHTS_CRATE.md` checked; `test_ita38_pattern_steps_from_intruder` annotated only (name kept, no assertion change) | Resolved |
| 5: 5(iii) grid origin not observable | Grid anchored at `t_first`, the first red driver frame after `UPDATEMODE(Direct)`; +5/+45 ms membership; ≥ 100 ms gaps per device | Resolved |
| 6: uninstall leftover | Documented in `Docs/LIGHTS_CRATE.md` §8 and §10 with the removal command; uninstall, packages and the NixOS option leave the file | Resolved |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| `Options` literals to update | `crates/lights/src/cli.rs:219`, `probe.rs:221`, `tests/common/mod.rs:56`, `tests/developer_tests.rs:394` | exactly these four | Yes |
| `match_record` semantics | `crates/lights/src/record.rs` `match_record` | full id unique on both sides, else `id_stable` unique on both sides | Yes |
| Per-test runtime dir is 0700 and unique | `tests/common` `runtime_dir()` (tempdir), the record's `check_private_dir` | yes | Yes |
| Uninstall section exists | `Docs/LIGHTS_CRATE.md` §8 (line 204, uninstall at :225) and §10 (:252) | yes | Yes |
| Unit sandbox | `packaging/soos-lights.service`, `nix/module.nix:263-292` | no `ProtectHome`/`ReadOnlyPaths`; `UMask=0077` | Yes |

## 3. Pillar Analysis
- Pillar 1: replay after a re-enumeration is now matched. The stale-copy case writes nothing and reuses C26b. Directory creation is link-safe and fails closed to "no base-off". PASS.
- Pillars 2–4: unchanged. PASS.
- Pillar 5: the copy is 0600, owner-checked, bounded, and contains no secrets. PASS.
- Pillar 6: no real-home access in any test; the new cases 5d (vii)–(ix) can fail against the plausible wrong implementations (full-id-only match, `create_dir_all` following links, replay instead of carry). PASS.

## 4. Findings
- **[MINOR, informational]** The directory rule 1 says "up to the existing `$HOME`", while `Options` carries only `state_dir`. The implementation should walk up from `state_dir` to its first existing ancestor, as test 5d (ix) does. No plan change required.

## 5. Verdict
VALIDATION_VERDICT: APPROVED

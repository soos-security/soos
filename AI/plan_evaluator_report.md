# Plan Evaluation Report (revision 4 of the spec)
- **Date**: 2026-12-03
- **Issue**: GitHub #678 — feat(remote): ring the PC from the phone at a forced volume ("find my PC")
- **Spec evaluated**: `AI/architect_spec_remote_ring.md` at commit 93f7c6e (revision 4, sections 19c, 20.1 to 20.3)
- **Previous evaluations**: 68675a5 (12 findings), e15281f (A to F), fd8ee3e (findings 1 to 3)
- **Branch**: `feat/remote-ring`

## 1. Resolution of the three remaining findings (checked against the code)

| # | Finding | Verification | Status |
|---|---|---|---|
| 1 | Migration values per site; `RDM12`; README clause | See sections 2 and 3: every site checked against the test bodies and against `scripts/setup.sh`. All stated `ring` values are right. `RDM12` is migrated correctly. The README clause replacement is not literally true for every key (new finding 1, minor) | Resolved, one wording note |
| 2 | Stop lost at the `Ringing` boundary | T2 now does the final abort/`closing` check under the same phase mutex that sets `Ringing`, and `stop` takes that mutex: before it, the phase is `Starting` and `abort` is set; after it, the phase is `Ringing` and the queued `Stop` is handled by T4. No gap remains. The boundary test (a mock-sink hook calling `stop` from inside `start_playback`) is deterministic because `start_playback` runs on the supervisor thread without holding the mutex | Resolved |
| 3 | Stale text | `ring_aborted` row, struct comment and §19 finding-7 row are corrected. The RDM10 needle is now the key as a code span | Resolved |

## 2. `setup_user_phase_contract.rs`: all ten `managed_remote(..)` sites checked

Sites (grep): 1027, 1154, 1173, 1198, 1207, 1220, 1301, 1354, 1369, 1728. For each I read the test body and traced `resolve_features` (`setup.sh:597-640`) and the file reader (`:1920-1970`).

| Site | Scenario in the code | `ring` the setup would produce | Spec |
|---|---|---|---|
| 1027 | default `run_companion`, no file | `true` (absent non-asked key) | true, match |
| 1154, 1173 | first run writes the managed file (with `ring = true` after the change); `gui_turn_off` touches only `allow_funnel`, `camera_view_funnel`, `push_notifications`, `offline_alerts`; re-run `--yes`, then `--funnel on --push on` | `true` (explicit file value kept) | true, match |
| 1198, 1207, 1220 | `--push off`; `--password-alerts off --funnel off`; `--camera-view off`, each on a fresh harness | `true`; `ring` has no prerequisite among these keys | true, match |
| 1301 | template (`allowed_logins = []`, commented `# allow_funnel = false`) replaced | `true` | true, match |
| 1354, 1369 | `mine` has `allow_funnel = false`, no `ring`, readable | `true` | true, match |
| 1728 | the managed render equals `tests/fixtures/setup/remote.toml` | `true`, fixture gains `ring = true` | true, match |

All ten resolve to `true`. Correct.

## 3. `setup_deps_contract.rs`: sites and tables checked

I opened `managed(`, `SRD_DEFAULT`, `managed_carried(` (about 40 uses) and the SDP14, SDP27, SRD1 to SRD6 tables.
- **SDP14** (six rows, `:1636-1670`): bodies name only `allow_funnel`, `camera_view` or `push_notifications`; all readable; `ring` `true`. Match.
- **SDP27** (`:2135-2190`): `dquote`, `squote`, `quotedbad`, `mlstring`, `mlarray`, `twice`, `escapedquotes` readable, `true`. `escapedkey` (`[false; 7]`) is the reader's fail-safe: `setup.sh:1944-1950` loops over `COMPANION_KEYS` and sets every key false, so `ring` is `false` once it is a member. Match. The needle `kept off (value not recognized): allow_funnel, ..., camera_view_funnel` is a prefix of the new list ending `, ring`, so it still matches, and the dedup check (`matches(key).count() == 1`) holds.
- **SRD5** (`:2735-2760`, five unreadable constructs, `[false; 7]`): same loop, `ring` `false`. Match.
- **SRD1, SRD2, SRD3, SRD4, SRD6**, SDP10, SDP12, SDP15 to SDP18: inputs name no `ring`, none unreadable, none pass `--ring`; the `[true; 7]` literals used as file content become explicit `ring = true`. All `true`. Match.
- `:1470` substring `turned on by setup's default profile: password_alerts, push_notifications, offline_alerts, camera_view` still matches because `user_config_notes` (`setup.sh:2270-2283`) appends `, ring`. No test pins the parenthetical `(switch them off in soos-gui)` (grep: only `setup.sh:2283`), so the proposed change breaks nothing.
- Exactly two scenario groups resolve to `false` (`escapedkey` and SRD5), as the spec says. Each migration keeps an exact-array assertion, so no strength is lost.
- Cosmetic: §20.2 writes "~1772 (two sites), ~1798" but there are two sites in total (1772 and 1798); the SRD2 rows `~2591` appear twice for two tuples.

## 4. README tests and wording

- `COMPANION_EXPOSURE_KEYS` order is `[allow_funnel, allow_unlock, camera_view, camera_view_funnel, ring]`, and `keys_set_true` preserves it, so `RDM12`'s new exact vector `["allow_funnel", "camera_view", "ring"]` is right. `RDM11` (synthetic input) is unaffected.
- The RDM10 code-span needle is true today for the existing keys (README lines 322 to 324 write `` `allow_funnel` `` and `` `camera_view` ``), and it removes the vacuous pass of the bare word "ring" in "during". The new sentence does not trip `calls_exposure_opt_in` (it needs "opt-in"/"off by default" together with "unlock"/"camera view").
- The README clause "a re-run never turns on a key your file leaves out" (`README.md:327`, `Docs/REMOTE_COMPANION.md:1741`) is, in its sentence, scoped to remote unlock and the camera view over Funnel (it follows "stay off unless ..."), so "already inaccurate today" overstates it. It does become misleading once `ring` is written on, so rewording it is correct.

## 5. Findings

1. **[MINOR] The replacement wording is not literally true for every key.**
   Evidence: §20.3 proposes "any other key your file leaves out is written on ..., and an explicit `false` is always kept". Existing tests contradict both halves: `test_set_u8_explicit_false_is_kept_unless_its_flag_says_on` shows `--funnel on --push on` turns an explicit `false` back on; the spec's own new rows say `--ring on` over `ring = false` writes `true`; and a key that is absent can also be written off by `--<feature> off` or by a prerequisite that is off (`resolve_features`, lines 597-640).
   Required change: say "an explicit `false` is kept unless you pass that key's `--<feature> on`" and "any other key your file leaves out is written on unless its option or a prerequisite turns it off". Documentation only; no test pins the clause.

2. **[MINOR] The upgrade note must not fire for a fresh install.**
   Evidence: §8.8 sets `FEATURE_NOTE[ring]` "whenever the file lacked the key". A first install has no file, and a backed-up hand-written file already gets the existing "turned on by setup's default profile" note (`setup.sh:2270-2283`). The text would otherwise say "new in this version" on every new machine, and could collide with plan-line needles in SRD1.
   Required change: define the trigger as "the existing file is setup-managed (`CONFIG_STATE == managed`) and has no `ring` key", and add one negative assertion to `test_rng_installer_upgrade_adds_ring_and_says_so` (no such note on a first install).

3. **[MINOR] Cosmetic table slips in §20.2.** The "~1772 (two sites), ~1798" count and the duplicated `~2591` row should be corrected so the tester's checklist matches the file.

## 6. Pillar summary
- Architecture and threat model: unchanged and consistent; the ring state machine now has no lost-stop window.
- Panic safety and fail-closed: the restore guarantee, abort lifecycle and single anchor rule are consistent across §3.3, §3.5, §5, §7 and RNG-F11.
- Test integrity: the migration list is now exact and per site; every `ring` value matches what `setup.sh` produces, and the two `false` cases keep their fail-safe meaning.
- Dependencies, PAM, daemon: untouched.
- R1/R9 physical evidence remains a PR 1 merge condition (§13 and R1/R9).

## 7. Verdict

A tester can write the full PR 1 contract from the spec without guessing. The remaining findings are wording and one trigger definition, not blocking; fix them in the same edit pass.

VALIDATION_VERDICT: APPROVED

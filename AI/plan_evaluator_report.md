# Plan Evaluation Report
- **Date**: 2026-12-13 (final re-evaluation, revision 2)
- **Issue**: GitHub #743 follow-up, auditor finding P-1 of walkthrough 409 — `soos-lockstatus` refuses mode flags outside their mode
- **Branch**: `fix/lockstatus-mode-flags`
- **Base commit**: `ec461395` (spec revision 2 `b149e1a8`; revision 1 `8f570b26`; revision 0 `07317565`)
- **Plan**: `AI/architect_spec_lockstatus_mode_flags.md`

## 1. Coverage Matrix

| Acceptance line / TDD test | Spec element | Status |
|---|---|---|
| P-1: `--format` refused outside `--once` | §3 matrix, §4.1 `try_parse_checked` (value source), LMF1, LMF3, LMF4 | covered |
| P-1: `--interval-ms` refused outside `--watch` | §3, §4.1 (value source), LMF1, LMF3, LMF4 | covered |
| P-1: `--remote-view` refused outside `--watch` | §3, §4.1 `validate` check 3, LMF1, LMF3, LMF4 | covered |
| RVI9 "`--remote-view` requires `--watch` (silent with `--once`)" becomes enforced | §7 matrix update, LMF1/LMF4 evidence | covered |
| LKA6 / ITA44: `--once` and `--alarm-frame` never fail, never write stderr | §4.3 quiet rule unchanged, LMF4 | covered |
| Explicit default refused (presence, not value) | §3 last paragraph, LMF1 explicit-default cases | covered |
| Defaults unchanged when absent | LMF2 | covered |
| Shipped argv stay valid (no lock screen blanked by the change) | §2.1, LMF5 | covered (see F4) |
| Diagnosability of a quiet refusal | §7 `Docs/LOCKSCREEN_WIDGET.md` §9 row | **wrong advice (F1)**, incomplete (F2) |

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| `format` `requires = "once"`, `interval_ms`/`remote_view` `requires = "watch"`, never firing | `crates/lockstatus/src/args.rs:44-58` | as cited; reproduced: `soos-lockstatus --once --interval-ms 300 --format glyph --socket /nonexistent` → `✦`, exit 0 | yes |
| `frame_size` `requires = "alarm_svg"` (Option target) works | `args.rs:68` | as cited | yes |
| `validate` texts | `args.rs:86-97` | identical to the proposed `ALARM_OUTSIDE_WATCH` / `FRAME_PATHS_OUTSIDE_ALARM_FRAME` | yes |
| main parse path and quiet rule | `crates/lockstatus/src/main.rs:39-47`, `usage_error` | as cited; quiet = raw argv contains `--once` / `--alarm-frame` | yes |
| clap version and features | `Cargo.lock` clap 4.6.6; `Cargo.toml:148` `features = ["derive"]` | no `env` feature and no `env =` attribute in lockstatus → `ValueSource::EnvVariable` impossible; `default_value_t` → `DefaultValue` when absent; no `default_missing_value`; `--format x` and `--format=x` both `CommandLine` | yes |
| `--help` / `--version` keep priority | `try_get_matches_from` returns `DisplayHelp` before any check; verified `--watch --format=label --help` prints help | yes |
| `value_source` precedent | `crates/admin-cli/src/args.rs:484-492` | as cited | yes |
| Only consumer of `soos_lockstatus::args` is `main.rs`; GNOME argv `[path, '--watch', '--remote-view']` | `packaging/gnome-shell/soos-lockscreen@soos/extension.js:497` | as cited | yes |
| hyprlock snippet `--once --format label` | `packaging/lockscreen/hyprlock-soos.conf:20`, `Docs/LOCKSCREEN_WIDGET.md:186` | as cited | yes |
| Other doc callers (§6 watch, §13.3 alarm-frame/svg, waybar/GUI `--once --format text`) | `Docs/LOCKSCREEN_WIDGET.md:204-238, 734-753`, `Docs/GUI_APPLICATION.md:457` | all mode-correct; `Docs/LOCKSCREEN_WIDGET.md:158` `--interval-ms` belongs to `soos-lock-widget` (own `Args`), not affected | yes |
| nix/, scripts/, setup-tui, remote never run it with these flags | grep of the worktree | install/uninstall/package paths only | yes |
| Existing tests pass no misplaced flag | `lockstatus_cli_tests.rs:84,101,119,155,191,243,273,314,340,343`, `lockstatus_alarm_cli_tests.rs:399,439` | all mode-correct; `:340` `--once --remote-view` asserts exit 0 + empty streams, still true via the quiet path; `:343` no mode → exit 2 still | yes |
| Baseline | `cargo test --locked -p soos-lockstatus` (nix develop, shared target) | every suite green | — |
| Walkthrough numbering | `origin/main` last is 417; `soos-retry` (`fix/lights-restore-retry-bound`) has no walkthrough yet; `soos-pause`/`soos-release` carry old numbers (311/318) | 418 free, clash only with `soos-retry`; the "second to merge renumbers" rule is adequate | yes |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Failure scenario considered: the refusal changes what a locker shows, e.g. a false "Scanning" or a success rendering. The helper is display-only, the refusal path does no I/O and no daemon contact; empty output is never a success rendering.
- Result: PASS.

### Pillar 2 — PAM deadline & concurrency
- Not touched (no PAM, no Tokio). The `--once` 300 ms budget is unaffected: the refusal returns before any I/O.
- Result: PASS.

### Pillar 3 — Panic safety & fail-closed
- Failure scenario considered: `value_source("formt")` typo → `None` → the check silently never fires (fail-open of the check, no panic). LMF1 explicit-default cases catch a wrong id; a `contains_id`-based implementation (true for defaults) is caught by LMF2 (`--watch` alone must be `Ok`); a value-compared-to-default implementation is caught by LMF1 `--watch --format text` / `--once --interval-ms 500`.
- Failure scenario considered: a user-edited hyprlock `--alarm-frame` line with a now-refused flag (worked before because the flag was ignored) silently keeps the transparent initial `path`, so the intruder vignette never shows. Display-only and the ring/lights are independent, but the loss is silent and not covered by the planned troubleshooting text (F2).
- Result: FINDING (F1 MAJOR, F2 MINOR).

### Pillar 4 — Dependencies
- No new dependency or feature; `clap::FromArgMatches` / `clap::parser::ValueSource` are in the existing `derive` build.
- Result: PASS.

### Pillar 5 — Data confidentiality
- Error texts are fixed constants; nothing sensitive.
- Result: PASS.

### Pillar 6 — Test integrity
- LMF1/LMF2/LMF5 fail at compile time before (`try_parse_checked` and the constants are missing); LMF3 fails before (exit 0 + SVG, and `--watch --format label` runs until killed); LMF4 fails before (verified: `--once --interval-ms 300 --format glyph` prints `✦`; `--alarm-frame` prints the off path). No existing test changes. Hermeticity gaps in the LMF3/LMF4 wording (F3).
- Result: FINDING (F3 MINOR).

## 4. Findings

1. **[MAJOR] The only diagnostic the spec gives for a quiet refusal is wrong.** §7 adds to `Docs/LOCKSCREEN_WIDGET.md` §9 the fix "run the same command without `--once` to see the error". Without a mode, clap fails first on the required `mode` group: verified, `soos-lockstatus --format label --interval-ms 300` exits 2 with "the following required arguments were not provided: <--once|--watch|--alarm-frame|--alarm-svg <FRAME>>", never the misplaced-flag text. A user whose label went blank would be sent to a misleading error. Required plan change: replace the advice with one that works, for example "compare the command with the Options by mode table (§6): with `--once` only `--format`, `--reduce-motion` and `--socket`; with `--alarm-frame` only `--on-path` and `--off-path` (plus the ignored `--socket` and `--reduce-motion`)". If the architect prefers a runnable check, it needs an explicit, tested mechanism (for example the quiet rule applies only when stdout is not a terminal, `std::io::IsTerminal`; hyprlock pipes stdout, so LKA6/ITA44 stay green); that changes the quiet mechanism and must then be specified and tested, not implied. The quiet exit 0 itself is right: LKA6/ITA44 forbid stderr and failures for hyprlock, and an empty label or a kept frame is fail-safe.
2. **[MINOR] The `--alarm-frame` side of the quiet refusal is undocumented.** With `--alarm-frame`, `--format`/`--interval-ms`/`--remote-view` never changed the output; after this change a config carrying one of them silently loses the vignette (hyprlock keeps the transparent initial image). Add the cause to the hyprlock troubleshooting of §13 (or the §9 table) next to the label row, and state in §13.3 that any flag other than `--on-path`/`--off-path` on the `reload_cmd` line blanks the blink. No shipped argv is affected (LMF5), so no compatibility exception is needed.
3. **[MINOR] LMF3/LMF4 wording and hermeticity.** LMF4 says "`XDG_RUNTIME_DIR` unset and a live alarm signal where relevant": the signal lives under `XDG_RUNTIME_DIR`, so the two contradict; with it unset `--alarm-frame` prints the off path, which already makes the red phase non-empty. Drop "live alarm signal" (or use a private 0700 temp runtime dir). LMF3's `--watch --format label` must pass `--socket <absent path in a temp dir>` (and no or a temp `XDG_RUNTIME_DIR`) so the red phase never polls the host's real `/run/soos/daemon.sock`; use a `try_wait` loop with the 5 s deadline and always `kill` and `wait` the child.
4. **[MINOR] LMF5 guards only the two packaged files.** The Docs snippets users copy (`Docs/LOCKSCREEN_WIDGET.md` §2.1, §5, §6, §13.3; `Docs/GUI_APPLICATION.md` waybar line) would be hard-coded in the test and can drift. Prefer extracting every invocation line from those files (fenced lines starting with `soos-lockstatus `, `cmd[update:N] soos-lockstatus`, `reload_cmd = soos-lockstatus`; skip `install`/`cargo build` lines and cut at `>` redirections) and parsing each with `try_parse_checked`, with a minimum count so an empty extraction fails.
5. **[MINOR] State the user-visible behaviour change.** A user-written `--once` or `--alarm-frame` line with a misplaced flag goes from "works, flag ignored" to "blank label / no vignette". Acceptable (no shipped or documented argv does it, and the result is fail-safe), but the walkthrough and the PR body must say it explicitly, together with the working diagnostic of F1.
6. **[INFO] `value_source` semantics are sound for this build.** clap 4.6.6 with only `derive`, no `env =` attribute, no `default_missing_value`: absent → `DefaultValue`, `--flag v` / `--flag=v` → `CommandLine`. If `env = "…"` is ever added to `format` or `interval_ms`, `EnvVariable` would bypass the check; one sentence in the `try_parse_checked` doc comment saying that only `CommandLine` is refused, deliberately, makes that explicit.
7. **[INFO] Owner question Q1 default agreed.** `--reduce-motion` (preference, with the `SOOS_REDUCE_MOTION` equivalent) and `--socket` (connection setting) never change the output contract a caller parses; refusing them in alarm modes would only add ways to blank a hyprlock image. Keep them accepted. Nothing in this change is audible (lockstatus emits no sound; the tests start no ring).

## 4b. Re-evaluation of revision 1 (`8f570b26`)

| Finding | Resolution in the spec | Status |
|---|---|---|
| F1 (MAJOR) wrong diagnostic | §7 §9 row and §5 paragraph: documentation-only diagnostic (Options by mode table), explicit statement that running without `--once` cannot show the error; quiet rule unchanged, no `IsTerminal` | resolved |
| F2 (MINOR) `--alarm-frame` side | §5 row, §13.3 sentence, §13.4 Limits cause | resolved |
| F3 (MINOR) LMF3/LMF4 hermeticity | LMF3 absent temp `--socket`, `XDG_RUNTIME_DIR` unset, `try_wait` to 5 s, always `kill` + `wait`; LMF4 drops the live signal | resolved |
| F4 (MINOR) LMF5 hard-coded | extraction from files with minimum counts | resolved, but introduces R1 below |
| F5 (MINOR) behaviour change unstated | §5 paragraph; §7 requires it in walkthrough and PR body | resolved |
| F6 (INFO) value source | §4.1 doc-comment sentence | resolved |
| F7 (INFO) Q1 | unchanged | agreed |

New finding introduced by revision 1:

- **R1 [MAJOR] LMF5 as specified fails on the current documentation, so the contract test can never go green without editing prose.** The rule "every line or inline-code span that starts with `soos-lockstatus `" in the whole of `Docs/LOCKSCREEN_WIDGET.md` matches the prose span `` `soos-lockstatus --alarm-frame` `` at `Docs/LOCKSCREEN_WIDGET.md:780` (a reference to the mode, not an invocation). `--alarm-frame` alone is a clap error (`requires_all = ["on_path", "off_path"]`; verified: the binary exits 0 quietly, i.e. parse failure), so `try_parse_checked` returns `Err` and LMF5 fails. Every other span found today parses (`:26-28, :73, :76, :195, :201, :295, :298, :320, :386`, `GUI_APPLICATION.md:457`), but any future prose reference of that shape would break CI too. Required change, either: (a) restrict the extraction to complete invocations: fenced code blocks of the Docs (`:186, :204, :215, :227, :734, :735, :753`), the waybar `"exec": "…"` value (`:76`), `hyprlock-soos.conf:20` and the `extension.js` list: 10 invocations, which still meets the "at least 8" and per-mode minimums (`--once`, `--watch --remote-view`, `--alarm-frame`, `--alarm-svg`); or (b) keep inline spans and add an explicit, minimal allow-list of prose fragments that the test skips by exact text (weaker; (a) is preferred). Do not solve it by rewording `:780` alone: that leaves the trap for the next doc edit.

No other new issue: the added doc sentences match the code (quiet rule, hyprlock keeps the image on empty output), the §4.1 value-source sentence is accurate for clap 4.6.6 with `derive` only, LMF3's `--socket` is accepted with `--watch`, and nothing audible is involved.

## 4c. Re-evaluation of revision 2 (`b149e1a8`)

| Finding | Resolution in the spec (§6 item 5, §11) | Status |
|---|---|---|
| R1 (MAJOR) LMF5 matched prose spans | LMF5 extracts only complete invocations: fenced `Docs/LOCKSCREEN_WIDGET.md` lines starting with `soos-lockstatus `, `text = cmd[update:N] soos-lockstatus ` or `reload_cmd = soos-lockstatus `; the waybar `"exec"` value; `hyprlock-soos.conf:20`; the `extension.js` argv list. `Docs/GUI_APPLICATION.md` dropped (only a prose span at :457) | resolved |

Verified against the docs: an awk scan of fenced blocks with the spec's three prefixes yields exactly lines 186, 204, 215, 227, 734, 735, 753, each a complete, mode-correct invocation (`--once --format label`, `--watch`, `--watch --remote-view`, `--watch --alarm`, two `--alarm-svg … --frame-size 1920x1080` cut at `>`, `--alarm-frame --on-path … --off-path …`). With the `"exec"` value, the conf line and the extension list this is 10, matching the stated minimum and covering each required mode. The prose span at :780 and the new §13.3 sentence and Options-by-mode table (not fenced) are outside the extraction.

- **[INFO]** The minimum equals today's count (10), so deleting a documented snippet also fails LMF5; the failure message should name the counts so the next editor lowers the minimum deliberately. No other new issue.

## 5. Verdict
VALIDATION_VERDICT: APPROVED

Every finding of revision 0 (F1 to F7) and revision 1 (R1) is resolved in revision 2 (`b149e1a8`); no CRITICAL or MAJOR finding remains. The design (presence-based `value_source` checks in `try_parse_checked`, `--remote-view` in `validate`, dead `requires` removed, fixed constants, unchanged quiet rule) and the LMF1 to LMF5 contract may proceed to Phase 2.

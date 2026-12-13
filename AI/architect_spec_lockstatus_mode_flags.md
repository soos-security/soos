# Architect Spec — `soos-lockstatus` refuses mode flags outside their mode (GitHub #743, finding P-1)

Follow-up of GitHub #743 part 4, auditor finding P-1 recorded in
`AI/walkthroughs/409_intruder_lockstatus_alarm.md` §6: `--remote-view`, `--interval-ms` and
`--format` are still accepted silently with the wrong mode. Branch `fix/lockstatus-mode-flags`
(from `origin/main` `ec461395`). Phase 1 only: no test and no production code in this commit.

## 1. Problem (reproduced)

`crates/lockstatus/src/args.rs` declares `format` with `requires = "once"` and `interval_ms` /
`remote_view` with `requires = "watch"`. `once` and `watch` are `SetTrue` flags whose implicit
default `false` counts as present, so clap never fires these `requires`. Reproduced on
2026-12-13 with the debug binary of `ec461395` (pure stdout paths, no daemon, no sound):

| argv | today |
|---|---|
| `--alarm-svg off --frame-size 1x1 --format glyph` / `--interval-ms 300` / `--remote-view` | exit 0, SVG printed, flag ignored |
| `--alarm-frame --on-path /a --off-path /b --interval-ms 300 --remote-view --format glyph` | exit 0, prints `/b`, flags ignored |
| `--once --interval-ms 300 --remote-view --format glyph` | exit 0, prints `✦`, `--interval-ms` and `--remote-view` ignored |
| `--watch --format label` (by reading `run_watch`) | runs, `--format` ignored |

The risk is a silent wrong contract: a caller that passes `--once --remote-view` expecting the
four-key JSON line, or `--watch --format label` expecting a label, gets another output with no
diagnostic. `AI/VERIFICATION_MATRIX.md` RVI9 and `Docs/LOCKSCREEN_WIDGET.md` §6 already state
"`--remote-view` requires `--watch`", which the binary does not enforce (documentation drift that
this change makes true).

## 2. Scope and blast radius

- **Changed**: `crates/lockstatus/src/args.rs` (`Args`, new `Args::try_parse_checked`),
  `crates/lockstatus/src/main.rs` (calls it; module doc comment), tests in
  `crates/lockstatus/tests/lockstatus_cli_tests.rs`, `Docs/LOCKSCREEN_WIDGET.md` §5, §6, §9,
  `AI/VERIFICATION_MATRIX.md`, walkthrough.
- **Consumers of `soos_lockstatus::args`**: only `crates/lockstatus/src/main.rs`
  (`grep -rn "lockstatus::args" crates tests`). `soos-lock-widget` has its own `args::Args`;
  `soos-gui` (`crates/gui/src/remote_view.rs`) and `soos-lock-widget` use the library `Poller`,
  never the binary. Public field names and types stay unchanged (`format: OutputFormat`,
  `interval_ms: u64`, `remote_view: bool`), so `tests/invariants/src/lock_state_contract.rs`
  (`args.contains("pub remote_view: bool")`) stays green.
- No new crate, no new dependency, no unsafe, no Tokio; `soos-lockstatus` stays far below the
  20,000-line split threshold (`src/` ~1,900 lines).

### 2.1 Shipped configurations and callers (checked before specifying)

Searched the whole worktree (`Docs/`, `AI/`, `packaging/`, `scripts/`, `nix/`, `crates/`,
`tests/`), plus the owner's host `/etc/nixos` and `~/.config` (read only): no reference to
`soos-lockstatus` outside the repository.

| Caller | argv | Mode-correct? |
|---|---|---|
| `packaging/lockscreen/hyprlock-soos.conf` (installed `/usr/share/soos/lockscreen/`), `Docs/LOCKSCREEN_WIDGET.md` §5 | `--once --format label` | yes |
| `Docs/LOCKSCREEN_WIDGET.md` §2.1 waybar example, `Docs/GUI_APPLICATION.md` | `--once --format text` | yes |
| `packaging/gnome-shell/soos-lockscreen@soos/extension.js:497` (fixed argv) | `--watch --remote-view` | yes |
| `Docs/LOCKSCREEN_WIDGET.md` §13.3 hyprlock vignette | `--alarm-frame --on-path … --off-path …` and set-up `--alarm-svg on|off --frame-size WxH` | yes (none of the three flags) |
| `Docs/LOCKSCREEN_WIDGET.md` §6 examples | `--watch`, `--watch --remote-view`, `--watch --alarm` | yes |
| quickshell snippet §12 (owner's `mono-lock` scene) | none: QML reads `$XDG_RUNTIME_DIR/soos-intruder-alarm.json` directly | not a caller |
| `soos-lock-widget`, `soos-gui` remote-view monitor | library `Poller`, no process | not a caller |
| `nix/module.nix`, `nix/package.nix`, `scripts/setup.sh`, `scripts/install.sh`, `crates/setup-tui`, `crates/remote` | install or print paths only, never run it with these flags | not a caller |

**Finding: no shipped configuration or caller passes `--format`, `--interval-ms` or
`--remote-view` in a mode that ignores it.** No configuration fix and no compatibility exception
is needed. The hyprlock snippet comment "Add --reduce-motion" concerns `--once`, where the flag
applies.

## 3. Mode and flag matrix (normative)

Modes are the existing required group `once | watch | alarm_frame | alarm_svg` (exactly one).
"Used" = read by that mode's code path in `main.rs`; "refused" = usage error of §4.

| Flag | `--once` | `--watch` | `--alarm-frame` | `--alarm-svg` | Change |
|---|---|---|---|---|---|
| `--format <text\|glyph\|label>` | used | **refused** | **refused** | **refused** | new |
| `--interval-ms <N>` | **refused** | used (clamped 250..=2000, unchanged) | **refused** | **refused** | new |
| `--remote-view` | **refused** | used | **refused** | **refused** | new |
| `--alarm` | refused | used | refused | refused | unchanged |
| `--on-path`, `--off-path` | refused | refused | used (both required) | refused | unchanged |
| `--frame-size` | refused (clap `requires`) | refused | refused | used (required) | unchanged |
| `--socket` | used | used | ignored | ignored | unchanged, out of scope (§8 Q1) |
| `--reduce-motion` | used | ignored | ignored | ignored | unchanged, out of scope (§8 Q1) |

Presence, not value, decides: an explicit default (`--watch --format text`,
`--once --interval-ms 500`) is refused exactly like any other value. `--frame-size` keeps its clap
`requires = "alarm_svg"`, which works because its target is an `Option`.

## 4. Types, signatures and error texts

### 4.1 `args.rs`

- Remove the ineffective `requires = "once"` from `format` and `requires = "watch"` from
  `interval_ms` and `remote_view` (they never fire; keeping them suggests a check that does not
  exist). Keep `default_value_t` on `format` (`OutputFormat::Text`) and `interval_ms`
  (`crate::DEFAULT_POLL_INTERVAL_MS`): the defaults stay single-sourced and `--help` keeps
  `[default: …]`. Keep every field name, type and visibility.
- Update the doc comments: `format` "Output format of `--once` (refused with any other mode).",
  `interval_ms` "… (clamped to 250..=2000; refused without `--watch`).", `remote_view`
  "… Refused without `--watch`."
- New public constants (single source of the texts; tests import them):

```rust
/// Usage error of `--alarm` outside `--watch` (text unchanged).
pub const ALARM_OUTSIDE_WATCH: &str = "--alarm is accepted only with --watch";
/// Usage error of `--on-path` / `--off-path` outside `--alarm-frame` (text unchanged).
pub const FRAME_PATHS_OUTSIDE_ALARM_FRAME: &str =
    "--on-path and --off-path are accepted only with --alarm-frame";
/// Usage error of an explicit `--format` outside `--once`.
pub const FORMAT_OUTSIDE_ONCE: &str = "--format is accepted only with --once";
/// Usage error of an explicit `--interval-ms` outside `--watch`.
pub const INTERVAL_OUTSIDE_WATCH: &str = "--interval-ms is accepted only with --watch";
/// Usage error of `--remote-view` outside `--watch`.
pub const REMOTE_VIEW_OUTSIDE_WATCH: &str = "--remote-view is accepted only with --watch";
```

- `Args::validate(&self) -> Result<(), clap::Error>` (public, kept): checks in this order and
  returns the first violation, each as `Self::command().error(ErrorKind::ArgumentConflict, TEXT)`:
  1. `alarm && !watch` → `ALARM_OUTSIDE_WATCH`;
  2. `(on_path.is_some() || off_path.is_some()) && !alarm_frame` → `FRAME_PATHS_OUTSIDE_ALARM_FRAME`;
  3. `remote_view && !watch` → `REMOTE_VIEW_OUTSIDE_WATCH`.
  Its doc comment lists the three checks and says that `--format` and `--interval-ms` need the
  value source and are checked by `try_parse_checked`.
- New:

```rust
impl Args {
    /// Parses `argv` (program name first) and applies every mode check: clap parsing, then
    /// `validate`, then the explicit-value checks of `--format` (only with `--once`) and
    /// `--interval-ms` (only with `--watch`), decided by `ArgMatches::value_source(..) ==
    /// Some(ValueSource::CommandLine)` because both carry a default value.
    ///
    /// # Errors
    ///
    /// The clap error of parsing, or an `ArgumentConflict` error with one of the texts above.
    pub fn try_parse_checked<I, T>(argv: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone;
}
```

  Order inside: `Self::command().try_get_matches_from(argv)?`, `Self::from_arg_matches(&matches)?`
  (`clap::FromArgMatches`), `args.validate()?`, then `format` explicit and `!once` →
  `FORMAT_OUTSIDE_ONCE`, then `interval_ms` explicit and `!watch` → `INTERVAL_OUTSIDE_WATCH`.
  Hence the global order for several violations: `--alarm`, frame paths, `--remote-view`,
  `--format`, `--interval-ms`. The doc comment states that only `ValueSource::CommandLine` is
  refused, deliberately: this build has no `env =` attribute and no `default_missing_value`, so
  an absent flag is `DefaultValue` and `--flag v` / `--flag=v` are `CommandLine`; if `env = …`
  is ever added to `format` or `interval_ms`, an `EnvVariable` value would bypass the check. Precedent of `value_source`: `crates/admin-cli/src/args.rs`.
  No `unwrap`/`expect`; argument ids are the field names (`"format"`, `"interval_ms"`); an
  unknown id must not panic (`value_source` returns `None` for it, and a test pins the ids, §6).

### 4.2 `main.rs`

- Replace `Args::try_parse_from(&raw).and_then(|args| args.validate().map(|()| args))` by
  `Args::try_parse_checked(&raw)`. `usage_error` and the `quiet` rule are unchanged.
- Module doc comment: add "Each mode flag is refused outside its mode (`--format` outside
  `--once`; `--interval-ms`, `--remote-view` and `--alarm` outside `--watch`; the frame paths
  outside `--alarm-frame`)."

### 4.3 Exit codes and streams (unchanged mechanism, `usage_error`)

| argv contains | Result of a refused flag |
|---|---|
| `--once` or `--alarm-frame` (quiet rule, raw argv) | exit 0, stdout and stderr empty |
| neither | exit 2, clap error on stderr naming the text, stdout empty |

`--help` / `--version` keep priority (clap returns them before any check).

## 5. Fail-safe analysis (what each locker shows on a refused flag)

The helper is display-only: no path changes authentication, the PAM stack or the lock itself.

| Locker / caller | On a refused flag | Assessment |
|---|---|---|
| hyprlock `label` `cmd[update:N] soos-lockstatus --once …` | quiet: empty stdout → empty label (same as `--format text` while idle) | never a false "Scanning" or success; shipped snippet unaffected |
| hyprlock `image` `reload_cmd … --alarm-frame …` | quiet: empty stdout → hyprlock keeps the current image (`Image.cpp:35-45`, §13.4): the transparent initial `path =` or the last frame, so a line carrying a misplaced flag **never shows the vignette** | cosmetic; the alarm itself (ring, lights) is independent; shipped snippet unaffected; documented in §13.3 and §13.4 (§7) |
| GNOME extension `--watch --remote-view` | would exit 2 → card stays Idle (§11 row "Card always idle") | shipped argv is valid; unchanged |
| waybar or other status bar `--once --format text` | quiet: empty module | shipped example valid |
| `soos-lock-widget`, `soos-gui`, quickshell snippet | not affected (no process) | — |

**User-visible behaviour change.** A user-written `--once` or `--alarm-frame` line that carries
a misplaced `--format`, `--interval-ms` or `--remote-view` goes from "works, flag ignored" to
"blank label" or "no vignette" (exit 0, nothing on stderr, as LKA6 and ITA44 require). Accepted:
no shipped or documented argv does it (LMF5) and the result is fail-safe. The quiet rule stays
exactly as today (raw argv contains `--once` or `--alarm-frame`); no terminal detection
(`IsTerminal`) is added. The diagnostic is documentation-only (§7): compare the line with the
"Options by mode" table. Running the command without `--once` does **not** show the error,
because clap first reports the missing required mode.

Version skew: every shipped argv is valid for both the old and the new binary, so no ordering
constraint between updating the binary and the extension or snippets.

## 6. Tests (TDD red list; all in `crates/lockstatus/tests/lockstatus_cli_tests.rs`, existing binary, no new test target)

New criterion family **LMF** (Lockstatus Mode Flags).

1. `test_lmf1_try_parse_checked_refuses_mode_flags_outside_their_mode` (library, table): for each
   argv, `Args::try_parse_checked` returns `Err` with `kind() == ErrorKind::ArgumentConflict`
   and `to_string()` containing the exact constant:
   - `FORMAT_OUTSIDE_ONCE`: `--watch --format text` (explicit default), `--watch --format label`,
     `--alarm-svg on --frame-size 1x1 --format glyph`,
     `--alarm-frame --on-path /a --off-path /b --format label`;
   - `INTERVAL_OUTSIDE_WATCH`: `--once --interval-ms 500` (explicit default),
     `--once --interval-ms 300`, `--alarm-svg on --frame-size 1x1 --interval-ms 250`,
     `--alarm-frame --on-path /a --off-path /b --interval-ms 250`;
   - `REMOTE_VIEW_OUTSIDE_WATCH`: `--once --remote-view`,
     `--alarm-svg on --frame-size 1x1 --remote-view`,
     `--alarm-frame --on-path /a --off-path /b --remote-view`;
   - order: `--alarm-svg on --frame-size 1x1 --interval-ms 300 --format glyph --remote-view` →
     `REMOTE_VIEW_OUTSIDE_WATCH`; `--alarm-svg on --frame-size 1x1 --interval-ms 300 --format glyph`
     → `FORMAT_OUTSIDE_ONCE`; `--once --alarm --remote-view` → `ALARM_OUTSIDE_WATCH`.
   Red: `try_parse_checked` and the constants do not exist (compile failure).
2. `test_lmf2_try_parse_checked_accepts_flags_in_their_mode` (library): `Ok` for
   `--once`, `--once --format text|glyph|label`, `--once --format label --reduce-motion --socket /s`,
   `--watch`, `--watch --interval-ms 250`, `--watch --interval-ms 0` (accepted, clamped later as
   today), `--watch --remote-view --alarm --interval-ms 2000`, the §13.3 `--alarm-frame` and
   `--alarm-svg` argv; defaults when absent: `format == OutputFormat::Text`,
   `interval_ms == DEFAULT_POLL_INTERVAL_MS`; the existing refusals of `ALARM_OUTSIDE_WATCH` and
   `FRAME_PATHS_OUTSIDE_ALARM_FRAME` still come back with those texts. Pins the clap ids: if
   `"format"`/`"interval_ms"` were renamed, case 1 would fail.
3. `test_lmf3_misplaced_mode_flags_are_reported_usage_errors` (binary, `run(None, …)`): exit 2,
   stdout empty, stderr contains the constant, for `--alarm-svg on --frame-size 1x1 --format glyph`,
   `… --interval-ms 300`, `… --remote-view`, and `--watch --format label --socket <absent path
   in a temp dir>` with `XDG_RUNTIME_DIR` unset, so the red phase never polls the host's real
   daemon socket. The `--watch` child is polled with `try_wait` until a 5 s deadline and is
   always `kill`ed and `wait`ed afterwards (red: still running at the deadline → test fails, never
   hangs).
4. `test_lmf4_misplaced_mode_flags_stay_quiet_with_once_and_alarm_frame` (binary): exit 0, stdout
   and stderr empty, with `XDG_RUNTIME_DIR` unset (no alarm signal is needed: without it
   `--alarm-frame` prints the off path today, which already makes the red phase non-empty), for
   `--once --format glyph --remote-view`, `--once --format glyph --interval-ms 300` (today both
   print `✦`: red), `--alarm-frame --on-path /a --off-path /b` plus `--format label`,
   `--interval-ms 250` or `--remote-view` (today print `/b` or `/a`: red).
5. Shipped-argv guard `test_lmf5_shipped_lockscreen_argv_are_accepted` (library): only
   **complete invocations** are extracted from the files (never prose inline-code spans such as
   `` `soos-lockstatus --alarm-frame` `` at `Docs/LOCKSCREEN_WIDGET.md:780`, which are not full
   argv) and each is parsed with `try_parse_checked`, which must return `Ok`:
   - `Docs/LOCKSCREEN_WIDGET.md` fenced code blocks: every fenced line that starts (after
     indentation) with `soos-lockstatus `, `text = cmd[update:N] soos-lockstatus ` or
     `reload_cmd = soos-lockstatus ` (today lines ~186, 204, 215, 227, 734, 735, 753); the argv is
     the whitespace-split text after `soos-lockstatus`, cut at the first `>` redirection;
   - `Docs/LOCKSCREEN_WIDGET.md` waybar `"exec": "soos-lockstatus …"` value (line ~76), cut at the
     closing quote;
   - `packaging/lockscreen/hyprlock-soos.conf`: the `text = cmd[update:N] soos-lockstatus …`
     line (line 20);
   - `packaging/gnome-shell/soos-lockscreen@soos/extension.js`: the `Gio.Subprocess.new([path, …]`
     argument list (`--watch --remote-view`).
   That is 10 invocations today. Minimum counts: at least 10 in total, at least one each of
   `--once`, `--watch --remote-view`, `--alarm-frame` and `--alarm-svg`, so an empty or broken
   extraction fails instead of passing vacuously. `Docs/GUI_APPLICATION.md` holds only a prose
   span (line 457) and is not a source. A future snippet that passes a misplaced flag fails CI
   instead of blanking a lock screen. (Reads repository files through
   `env!("CARGO_MANIFEST_DIR")/../..`; no I/O outside the checkout.)

**Existing tests**: no migration. `test_rvi_watch_remote_view_flag_prints_the_key` asserts
`--once --remote-view` → success with empty stdout and stderr (text format, idle): still true via
the quiet path. `test_lka6_*`, `test_ita43_alarm_flag_usage_errors`,
`test_ita44_alarm_frame_usage_errors_are_quiet` pass no misplaced `--format`, `--interval-ms` or
`--remote-view` (checked with `grep -n '"--interval-ms"\|"--remote-view"\|"--format"'
crates/lockstatus/tests`), and the alarm/frame-path texts are unchanged.

Commands while iterating: `cargo nextest run --locked -p soos-lockstatus --all-features
--test lockstatus_cli_tests`; `soos-invariants` filter `lock_state_contract`.

## 7. Documentation, matrix, walkthrough, ADR

- `Docs/LOCKSCREEN_WIDGET.md`:
  - §5: after the formats sentence, "`--format` is accepted only with `--once`; with `--once`,
    any usage error (a flag of another mode included) prints nothing and exits 0, so the label
    goes empty."
  - §6: replace "`--remote-view` requires `--watch`." by "`--remote-view` and `--interval-ms`
    require `--watch` (any other use is a usage error)." and add a subsection "Options by mode"
    with the §3 matrix (rows `--format`, `--interval-ms`, `--remote-view`, `--alarm`,
    `--on-path`/`--off-path`, `--frame-size`, `--socket`, `--reduce-motion`) and the §4.3 exit table.
  - §9 troubleshooting, row "hyprlock label empty": add the cause "a flag of another mode next to
    `--once` (for example `--interval-ms` or `--remote-view`): a usage error with `--once` prints
    nothing" and the fix "compare the command with the Options by mode table (§6): with `--once`
    only `--format`, `--reduce-motion` and `--socket`". Documentation-only: running the command
    without `--once` cannot show the error (clap first reports the missing mode).
  - §13.3: after the `reload_cmd` snippet, "Put only `--on-path` and `--off-path` after
    `--alarm-frame`: any other flag of another mode (`--format`, `--interval-ms`,
    `--remote-view`, `--alarm`) is a quiet usage error, the command prints nothing and hyprlock
    keeps the transparent frame, so the vignette never shows."
  - §13.4 Limits, row "If the soos command fails": add "a flag of another mode on the
    `reload_cmd` line prints nothing on every reload, so the vignette never shows (compare the
    line with the Options by mode table of §6)".
- `AI/VERIFICATION_MATRIX.md`: new rows LMF1–LMF5 after ITA44 (GitHub #743 follow-up, P-1),
  each naming its test; RVI9 evidence gains `test_lmf1_*` / `test_lmf4_*` (its text "`--remote-view`
  requires `--watch` (silent with `--once`)" becomes enforced).
- `crates/lockstatus/src/main.rs` doc comment as in §4.2. No `Docs/LOCKSTATUS_CRATE.md` exists;
  `Docs/LOCKSCREEN_WIDGET.md` is the crate's page.
- Walkthrough: next free number on `origin/main` is **418** (417 is the last merged). The parallel
  branch `fix/lights-restore-retry-bound` (worktree `soos-retry`) has no walkthrough yet but will
  likely take 418; whichever PR merges second renumbers to 419 (check
  `git ls-tree --name-only origin/main AI/walkthroughs/` right before the PR). Title
  `418_lockstatus_mode_flags.md`; its open-items list drops P-1 of walkthrough 409 (409 itself is
  not edited).
- The walkthrough **and the PR body** state the user-visible behaviour change of §5 explicitly: a
  user-written `--once` or `--alarm-frame` line with a misplaced `--format`, `--interval-ms` or
  `--remote-view` changes from "flag ignored" to "blank label" or "no vignette" (exit 0, quiet),
  with the documentation-only diagnostic (the Options by mode table of `Docs/LOCKSCREEN_WIDGET.md`
  §6).
- ADR: none. The change enforces what §6 and RVI9 already document and adds no decision; the
  lock-screen adapter ADR (2026-10-15) is unchanged.

## 8. Owner questions (non-blocking; defaults in bold)

- Q1: also refuse `--reduce-motion` outside `--once` and `--socket` with `--alarm-frame` /
  `--alarm-svg`? **No**: they are a presentation preference (with the `SOOS_REDUCE_MOTION`
  equivalent) and a connection setting; ignoring them changes no output contract, whereas a
  misplaced `--format`/`--interval-ms`/`--remote-view` silently changes what the caller parses.
  Revisit if `--watch` ever renders motion.

## 9. Invariants touched

- Lock-screen helper contracts: `--once` and `--alarm-frame` always exit 0 with nothing on
  stderr (LKA6, ITA44) — preserved through the unchanged quiet rule.
- GNOME extension exact four-key line (RVI8/RVI9, LKG) — argv unchanged, output unchanged.
- No new I/O, no daemon contact on the error path, no panic path (no `unwrap`/`expect`).

## 10. Revision 1 (plan evaluator, `AI/plan_evaluator_report.md`, REVISION_REQUIRED)

| Finding | Resolution |
|---|---|
| F1 (MAJOR) "run without `--once`" cannot work (clap reports the missing mode first) | §7 §9 row now gives the documentation-only diagnostic (compare with the Options by mode table); quiet exit 0 for `--once` / `--alarm-frame` kept (LKA6, ITA44); no `IsTerminal` mechanism (§5) |
| F2 (MINOR) `--alarm-frame` side undocumented | §5 row states the vignette never shows; §7 adds the §13.3 sentence and the §13.4 Limits cause |
| F3 (MINOR) LMF3/LMF4 hermeticity | LMF4 drops the live signal (`XDG_RUNTIME_DIR` unset); LMF3 `--watch` case uses an absent temp `--socket`, `XDG_RUNTIME_DIR` unset, `try_wait` to a 5 s deadline, always `kill` + `wait` |
| F4 (MINOR) LMF5 hard-coded | LMF5 extracts the invocations from the packaged files and the Docs snippets with a minimum count (narrowed in revision 2) |
| F5 (MINOR) behaviour change unstated | §5 "User-visible behaviour change" paragraph; §7 requires it in the walkthrough and the PR body |
| F6 (INFO) `value_source` semantics | §4.1 doc-comment sentence: only `CommandLine` is refused, deliberately; `env =` would bypass |
| F7 (INFO) Q1 default agreed | unchanged |

## 11. Revision 2 (plan evaluator re-evaluation, finding R1)

| Finding | Resolution |
|---|---|
| R1 (MAJOR) LMF5 took every inline-code span starting with `soos-lockstatus `, which matches the prose span `` `soos-lockstatus --alarm-frame` `` (`Docs/LOCKSCREEN_WIDGET.md:780`), so LMF5 could never pass | LMF5 extracts only complete invocations: the fenced `Docs/LOCKSCREEN_WIDGET.md` lines, the waybar `"exec"` value, `hyprlock-soos.conf:20` and the `extension.js` argv list (10 today); minimum 10 in total, one per mode kept; `Docs/GUI_APPLICATION.md` dropped as a source (prose span only) |

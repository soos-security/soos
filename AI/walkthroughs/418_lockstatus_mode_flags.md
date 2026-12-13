# Walkthrough 418 — `soos-lockstatus` refuses mode flags outside their mode

- **Date**: 2026-12-13
- **Issue**: GitHub #743 follow-up, auditor finding P-1 of walkthrough 409
  (`409_intruder_lockstatus_alarm.md` §6) — **Branch**: `fix/lockstatus-mode-flags`
- **Spec**: `AI/architect_spec_lockstatus_mode_flags.md` (revision 2, plan evaluation APPROVED);
  audit `AI/auditor_constraints_lockstatus_mode_flags.md` (C1 to C12, CLEARED); red contract
  `38ee7ffa`
- **ADR**: none (the change enforces what `Docs/LOCKSCREEN_WIDGET.md` §6 and RVI9 already
  documented)
- **Matrix criteria**: LMF1 to LMF5 (verified); RVI9 evidence extended
- **Number**: 417 is the last walkthrough on `origin/main`; the parallel branch
  `fix/lights-restore-retry-bound` plans 419.

## 1. Context

`--format` declared `requires = "once"`, `--interval-ms` and `--remote-view` `requires = "watch"`.
`once` and `watch` are `SetTrue` flags whose implicit `false` default counts as present, so clap
never fired these `requires`: `--once --remote-view`, `--watch --format label` or
`--alarm-frame … --interval-ms 300` ran with the flag silently ignored. A caller that passed
`--once --remote-view` expecting the four-key JSON line got a glyph with no diagnostic.

## 2. Change

- `crates/lockstatus/src/args.rs`:
  - The three dead `requires` are removed; `default_value_t` stays on `format` and `interval_ms`
    (single-sourced defaults, `[default: …]` in `--help`). Field names, types and visibility are
    unchanged (`lock_state_contract` reads `pub remote_view: bool`).
  - `Args::validate` gains the third check, `--remote-view` outside `--watch`
    (`REMOTE_VIEW_OUTSIDE_WATCH`), after `--alarm` and the frame paths.
  - `Args::try_parse_checked(argv)`: `Self::command().try_get_matches_from(argv)?`, then
    `Self::from_arg_matches(&matches)` with its error formatted against `Self::command()` (as the
    derived `try_parse_from` does), then `validate()?`, then an explicit `--format` without
    `--once` (`FORMAT_OUTSIDE_ONCE`) and an explicit `--interval-ms` without `--watch`
    (`INTERVAL_OUTSIDE_WATCH`). "Explicit" is `value_source(id) == Some(ValueSource::CommandLine)`,
    so an explicit default (`--watch --format text`, `--once --interval-ms 500`) is refused like
    any other value. Every refusal is an `ArgumentConflict` clap error with its `pub const` text;
    global order: `--alarm`, frame paths, `--remote-view`, `--format`, `--interval-ms`.
  - The clap ids are private constants `FORMAT_ID = "format"` and `INTERVAL_MS_ID =
    "interval_ms"`. Correction to spec §4.1 (auditor C2): in clap 4.6.6
    `ArgMatches::value_source` **panics in debug builds** on an unknown id and returns `None` in
    release builds, where a wrong id would silently bypass the check. LMF1 runs under the debug
    test profile and pins both ids; do not rename the fields or add `#[arg(id = …)]`.
  - Only `CommandLine` is refused, deliberately: no `env =` and no `default_missing_value` exist
    on these arguments; an `EnvVariable` source added later would bypass the check (doc comment).
- `crates/lockstatus/src/main.rs`: calls `Args::try_parse_checked(&raw)`; the `quiet` rule
  (raw argv contains `--once` or `--alarm-frame`) and `usage_error` are unchanged byte for byte;
  `--help` / `--version` keep priority because clap reports them while parsing. Module doc
  comment names the per-mode refusals.
- `Docs/LOCKSCREEN_WIDGET.md`: §5 (`--format` only with `--once`; a usage error with `--once`
  empties the label), §6 (`--remote-view` and `--interval-ms` require `--watch`; new "Options by
  mode" table and exit table), §9 ("hyprlock label empty" row: cause and fix through the table),
  §13.3 (only `--on-path` / `--off-path` after `--alarm-frame`), §13.4 ("If the soos command
  fails" row). Every shipped invocation stays a complete one-line command (LMF5 still extracts 10).

## 3. User-visible behaviour change

A **user-written** `--once` or `--alarm-frame` line that carries a misplaced `--format`,
`--interval-ms` or `--remote-view` changes from "works, flag ignored" to:

- hyprlock `label` with `--once`: a **blank label** (exit 0, stdout and stderr empty);
- hyprlock `image` `reload_cmd` with `--alarm-frame`: **no vignette** (hyprlock keeps the
  transparent initial frame or the last frame).

This is the quiet rule of LKA6 / ITA44: a lock screen never receives stderr. The diagnostic is
documentation-only: compare the line with the "Options by mode" table of
`Docs/LOCKSCREEN_WIDGET.md` §6 (running the command without `--once` cannot show the error,
because clap first reports the missing mode). Without `--once` or `--alarm-frame` (for example
`--watch --format label` or `--alarm-svg … --remote-view`) the refusal exits 2 with the text on
stderr. No shipped or documented invocation is affected (LMF5: the hyprlock snippet, the waybar
example, the GNOME extension `--watch --remote-view`, the §13.3 lines), and every shipped argv is
valid for both the old and the new binary, so there is no update-order constraint.

## 4. Verification

- Per crate: `cargo test --locked -p soos-lockstatus --all-features` (all targets green, LMF1 to
  LMF5 included); `cargo test --locked -p soos-invariants -- lock_state_contract` (11 passed).
- Manual (C7): `soos-lockstatus --once --format glyph --interval-ms 1 --help` prints the help,
  exit 0; `--alarm-svg on --frame-size 1x1 --format glyph` prints
  `error: --format is accepted only with --once` and the usage, exit 2.
- Full gate: see §5.

## 5. Full gate

Run once on the owner's host (nix dev shell, shared target directory):

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`: only the
  pre-existing local lint `crates/daemon/tests/status_memory_locked_tests.rs:69`
  (`arithmetic_side_effects`, present on `origin/main`); nothing in `soos-lockstatus`.
- Workspace tests, split as on this host (the workspace minus `soos-inference-ort`,
  `soos-vision`, `soos-daemon`, `soos-enrollment-cli`, `soos-gui` with `--all-features`; those
  five with `--no-default-features` and the `system-onnxruntime` features): 114 failing test
  names, every one also failing on the `origin/main` baseline (host-caused: sandbox, network,
  packaging tools). No new failure; three baseline names passed in this run.

## 6. Open items

- P-1 of walkthrough 409 is closed by this change (409 itself is not edited).
- Q1 (spec §8, owner default kept): `--reduce-motion` outside `--once` and `--socket` with
  `--alarm-frame` / `--alarm-svg` stay ignored, not refused.
- Q4-1 of walkthrough 409 (a steady hyprlock variant) is unchanged.

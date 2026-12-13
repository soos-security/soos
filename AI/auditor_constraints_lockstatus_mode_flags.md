# Auditor Constraints — `soos-lockstatus` mode flags (GitHub #743 follow-up, finding P-1)

Phase 3 audit of `AI/architect_spec_lockstatus_mode_flags.md` (revision 2, APPROVED) and the red
contract `38ee7ffa` (`crates/lockstatus/tests/lockstatus_cli_tests.rs` `test_lmf1..5`, matrix
LMF1–LMF5, stubs in `crates/lockstatus/src/args.rs`). Branch `fix/lockstatus-mode-flags`.

Red state confirmed on 2026-12-13 (`cargo test --locked -p soos-lockstatus --all-features --test
lockstatus_cli_tests`, debug): LMF1, LMF3, LMF4 fail; LMF2, LMF5 and the 14 existing tests pass
on the stub. clap is `4.6.6` (`Cargo.lock`); no dependency change is needed.

## Audit Constraints

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| C1 | **No panic path in parsing.** No `unwrap`, `expect`, `panic!`, indexing or `unreachable!` in `try_parse_checked` / `validate`. Every fallible step uses `?`. | `crates/lockstatus/src/args.rs::Args::try_parse_checked`, `::validate` | `grep -nE '\.unwrap\(|\.expect\(|panic!|unreachable!' crates/lockstatus/src/args.rs` empty; workspace clippy `-D warnings` |
| C2 | **`value_source` ids must be exact clap ids.** Correction to spec §4.1: in clap 4.6.6 `ArgMatches::value_source` calls `get_arg`, which **panics in debug builds** on an unknown id (`clap_builder-4.6.6/src/parser/matches/arg_matches.rs:1319-1330`) and returns `None` (silent bypass) in release. Use the field-name ids `"format"` and `"interval_ms"`, written once each as private `const` ids (for example `FORMAT_ID`, `INTERVAL_MS_ID`) next to the struct. The guard is LMF1 (the debug test build panics, release would silently accept), so do not rename the fields or add `#[arg(id = ...)]`. | `args.rs::try_parse_checked` | LMF1 (`--watch --format text`, `--once --interval-ms 500` refused) under the debug test profile |
| C3 | **Presence = `Some(ValueSource::CommandLine)` exactly**, compared with `==` / `matches!`, never `is_some()` (an absent flag with a default is `Some(DefaultValue)`). Add no `env =` or `default_missing_value` to `format` / `interval_ms`; the doc comment states that an `EnvVariable` source would bypass the check (spec §4.1, F6). `--remote-view` stays a `bool` check in `validate` (`SetTrue`, no default value ambiguity). | `args.rs::try_parse_checked`, `::validate` | LMF1 explicit-default cases; LMF2 defaults-when-absent; review |
| C4 | **One error path.** Parse with `Self::command().try_get_matches_from(argv)?`, then `Self::from_arg_matches(&matches)` with its error mapped through `err.format(&mut Self::command())` (what the derived `try_parse_from` does, so the message carries the usage), then `validate()?`, then `FORMAT_OUTSIDE_ONCE`, then `INTERVAL_OUTSIDE_WATCH`. Every refusal is `Self::command().error(ErrorKind::ArgumentConflict, CONST)` with the `pub const` text; no second error type, no `String` errors, no `process::exit` in `args.rs`. | `args.rs::try_parse_checked` | LMF1 (kind + text, order cases), LMF2 (existing refusals keep their texts) |
| C5 | **Remove the dead clap `requires`** on `format` (`"once"`), `interval_ms` and `remote_view` (`"watch"`); keep `default_value_t` on both, keep `requires = "frame_size"` / `requires = "alarm_svg"` and `requires_all` on `alarm_frame` (they work: `Option` targets). Keep every field name, type and visibility (`tests/invariants/src/lock_state_contract.rs` reads `pub remote_view: bool`). Update the three doc comments and `validate`'s doc (three checks; `--format` / `--interval-ms` checked in `try_parse_checked`). Replace the "Phase 2 stub" paragraph of `try_parse_checked`. | `args.rs::Args` | `grep -n 'requires = "once"\|requires = "watch"' crates/lockstatus/src/args.rs` empty; invariant filter `lock_state_contract` |
| C6 | **`main.rs` switches to `Args::try_parse_checked(&raw)`**; no other call of `try_parse_from` / `validate` remains in `main.rs`. `usage_error` and the `quiet` computation stay byte-for-byte unchanged (raw argv, `--once` / `--alarm-frame`, computed before parsing; no `IsTerminal`, no new stream). Add the module doc sentence of spec §4.2. | `crates/lockstatus/src/main.rs::main` | LMF3 (exit 2, stderr names text, stdout empty), LMF4 (exit 0, both streams empty), LKA6 / ITA43 / ITA44 unchanged |
| C7 | **`--help` / `--version` keep priority.** They must be reported by `try_get_matches_from` before any mode check (do not pre-validate raw argv); `usage_error` keeps printing them to stdout with exit 0 even when `quiet`. | `args.rs::try_parse_checked`, `main.rs::usage_error` | manual: `soos-lockstatus --once --format glyph --interval-ms 1 --help` exits 0 with help; existing tests |
| C8 | **Quiet path leaks nothing.** With `--once` or `--alarm-frame` in raw argv a refused flag yields exit 0 and empty stdout **and** stderr: no `eprintln!`, no `err.print()` on that path, no panic message (the silent panic hook stays the first statement of `main`). Nothing on the error path contacts the daemon, opens the lock file or reads the alarm file (parsing happens before any I/O). | `main.rs::main`, `::usage_error` | LMF4; `grep -nE 'eprintln!|eprint!|println!|dbg!' crates/lockstatus/src/args.rs` empty |
| C9 | **No behaviour change for shipped argv.** All 10 invocations extracted by LMF5 (`Docs/LOCKSCREEN_WIDGET.md` fenced lines 186, 204, 215, 227, 734, 735, 753 and the waybar `"exec"` value at line 76; `packaging/lockscreen/hyprlock-soos.conf:20`; `extension.js:497` `--watch --remote-view`) stay accepted. If the developer edits any of these snippets while updating `Docs/LOCKSCREEN_WIDGET.md` §5, §6, §9, §13.3, §13.4, keep them complete one-line invocations so LMF5 still extracts them (count stays ≥ 10). Do not add a waybar example in single quotes or JSON with escaped quotes: LMF5 reads only the `"exec": "soos-lockstatus …"` form (judged acceptable: it is the only status-bar form documented; a new form needs a test extension in a later contract, not a weakening). | `Docs/LOCKSCREEN_WIDGET.md`, packaging snippets | LMF5 |
| C10 | **Tests are immutable.** `test_lmf1..5`, `run_bounded`, `invocation_of_line`, `shipped_invocations` and every existing test stay unmodified; green comes only from `args.rs` / `main.rs`. | `crates/lockstatus/tests/lockstatus_cli_tests.rs` | `git diff 38ee7ffa -- crates/lockstatus/tests` empty at PR time |
| C11 | **No new dependency, feature, unsafe, Tokio, logging or I/O.** `ValueSource` comes from `clap::parser::ValueSource` and `FromArgMatches` from `clap` (both in the existing `clap` workspace dependency); `#![forbid(unsafe_code)]` in `main.rs` and the library stays. No `tracing`/log output is added (the binary never logs; streams are the lockers' contract). Nothing audible: the crate has no audio path and this change adds none. | `crates/lockstatus/Cargo.toml`, `src/` | `git diff --stat` touches no `Cargo.toml`/`Cargo.lock`; `grep -rn unsafe crates/lockstatus/src` unchanged |
| C12 | **Gate.** Per crate while iterating: `cargo test --locked -p soos-lockstatus --all-features --test lockstatus_cli_tests` (cargo-nextest is absent from the dev shell) and `cargo test --locked -p soos-invariants -- lock_state_contract`; full workspace gate once before the commit (fmt, clippy `--all-targets --all-features -D warnings`, test, deny). | — | CI quality jobs |

## Test-contract review (hermeticity and cleanup)

- **LMF3**: library-only paths for the three `--alarm-svg` cases (no I/O); the `--watch` case uses
  an absent socket in a temp dir with `XDG_RUNTIME_DIR` unset, so even the red binary never
  reaches the host daemon socket or the alarm file. `run_bounded` polls `try_wait` to a 5 s
  deadline, then `kill` + `wait_with_output` (reaped): no orphan, no hang. The `unwrap`s are in test
  code only. Accepted.
- **LMF4**: `run(None, …)` removes `XDG_RUNTIME_DIR`; `shared_fetch` then returns at
  `open_lock_file` (`Source::NoRuntimeDir`, `crates/lockstatus/src/shared.rs:94-96`), so the red
  `--once` cases render Idle without contacting the default socket (also pinned by
  `test_lka6_once_without_runtime_dir_is_idle_without_daemon_contact`). `--alarm-frame` without a
  runtime dir reads no alarm file and prints the off path. Accepted.
- **LMF5**: reads only checkout files through `CARGO_MANIFEST_DIR/../..`; minimum counts prevent
  a vacuous pass. Reading only the double-quoted waybar `"exec"` form is a sound, exact match of
  the single documented status-bar form (C9). Accepted.
- **LMF1/LMF2**: pure library; LMF2 also pins the existing refusal texts. Accepted.

## Pre-existing violations found (not introduced by this change)

- Spec §4.1 says "an unknown id must not panic (`value_source` returns `None`)": wrong for debug
  builds of clap 4.6.6 (panic, C2). The production binary is a release build (returns `None`),
  so the consequence of a wrong id is a silent bypass, caught only by LMF1 under the debug test
  profile. Recorded here; the walkthrough should carry the corrected statement.
- `main.rs::run_alarm_svg` writes `soos-lockstatus: invalid --frame-size` to stderr on an
  unreachable branch; `--alarm-svg` is not a quiet mode, so this is consistent. No action.

## Clearance: CLEARED

The developer may start, bound by C1–C12.

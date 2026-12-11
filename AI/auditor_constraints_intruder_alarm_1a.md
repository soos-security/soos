## Audit Constraints — Issue #743, Part 1a (`journalctl` on NixOS and a stable lock-screen path)

Phase 3 audit of `AI/architect_spec_intruder_alarm.md` Part 1a (§1a.1 to §1a.7), the red
contract of commit `416daaf` (`crates/remote/tests/journal_resolver_tests.rs`,
`lock_screen_reresolve_tests.rs`, `lock_screen_typo_fixture_tests.rs`,
`journal_process_tests.rs` M2, `tests/invariants/src/intruder_alarm_contract.rs` `ia1a`, migrated
`test_rmc_s24_journal_reader_is_spawned_safely`), its stubs (`journal.rs`, `alerts.rs`, `lib.rs`)
and the code about to change (`journal.rs::spawn_journalctl`, `alerts.rs::{canonical_program,
resolve_lock_screen_programs, lock_screen_coverage, run_lines, run_follower}`,
`server.rs:1141`, `nix/module.nix`). Parts 1b and 1c are out of scope.

### Facts checked during the audit

- Production runtime is `new_current_thread` (`main.rs:540`): any blocking call in the follower
  stalls the whole service (lock, unlock, page).
- `alerts.rs` already uses `tokio::time::Instant`; `run_lines` resets `idle_at` after every
  line, so an idle tick fires only after 2 s without a line (the timing assumption of test 3
  holds). A trusted owner-side `Failure` is emitted at once by `Correlator::push`, so test 3 can
  observe it without waiting for `PAIR_WINDOW_US`.
- `scoped_follow_args` filters by `_UID` and `FOREIGN_UID_AUTH_PROGRAMS`, never by lock-screen
  paths: re-resolving the trusted list does not require restarting `journalctl`.
- Host: `/run/current-system/sw/bin/journalctl` → `/nix/store/…-systemd-260.2/bin/journalctl`,
  `root`, mode `0555`. `/nix/store` is `root:nixbld 1775` (group-writable, sticky).
  `/etc/static` → `/nix/store/…-etc/etc`.
- Today `lock_screen_coverage` is `Monitored` when any list element is a regular file equal to
  its canonical path. Applied to a list that includes history targets, it would violate R3.
- `nix/module.nix` already defines `environment.etc."soos/daemon.toml"` in the same `config`
  attribute set. A second binding `environment.etc = lib.mapAttrs' …` there (the literal §1a.4
  snippet) is a Nix "attribute already defined" evaluation error. The static `ia1a` invariant
  cannot see this.

## Constraints

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| C1 | **One spawn site, resolved program.** `spawn_journalctl` calls `resolve_journalctl(&JOURNALCTL_CANDIDATES, 0)` on every call (literal text, required uid literal `0`). `None` → `Err(JournalError::NotFound)` before any `Command` is built. Pass the returned `PathBuf` binding `program` to the only `Command::new(program)`, with no re-check or re-resolution in between. Keep `env_clear`, `current_dir("/")`, the three stdio settings, `kill_on_drop(true)` and argv byte for byte. There is no fallback to `JOURNALCTL_PATH`, to a bare `"journalctl"`, to `PATH`/`which`, or to any configured or user path. | `journal.rs::spawn_journalctl` | invariant `test_rmc_s24_journal_reader_is_spawned_safely` (M1); M2 |
| C2 | **Candidate acceptance rule (exact).** Use `std::fs::metadata` (symlinks followed) on each candidate in order. Accept only when: `is_file()`, `uid() == required_uid`, `mode & 0o022 == 0`, and `mode & 0o111 != 0`. Any error (missing, dangling, EACCES, ELOOP) refuses that candidate and moves on to the next. Never panic, never allocate more than the returned path, no I/O besides `metadata` (and an optional `canonicalize` of the accepted candidate). Return the accepted candidate as given or its canonical form, nothing else. | `journal.rs::resolve_journalctl` | `journal_resolver_tests.rs` (7 tests); clippy `-D warnings` |
| C3 | **No naive per-component ownership walk.** The candidates are compile-time constants under root-only directories, and only root can re-point any symlink hop, so the final-file check (C2) is the trust rule (spec §1a.2, same as `soos_ring::tools::accept_candidate`). If the developer adds a defence-in-depth walk of ancestor directories, it MUST accept a sticky (`0o1000`) directory owned by root even when it is group- or other-writable. Otherwise `/nix/store` (`root:nixbld 1775`) is refused and the follower stays `journal_reader_failed` on NixOS, which reverts the fix (E3). | `journal.rs::resolve_journalctl` | review; host evidence E3 (follower `active` on the owner's NixOS host) |
| C4 | **Resolution is inline, bounded and local.** Each re-resolution runs synchronously in the follower task (not `spawn_blocking`): with paused time, the `yield_now` pumps of the server tests do not wait for the blocking pool, so `spawn_blocking` would make test 3 flaky. Per pass, at most `MAX_LOCK_SCREEN_PROGRAMS` `canonicalize` calls and at most `MAX_TRUSTED_LOCK_SCREEN_EXES` `metadata`/`canonicalize` calls on history targets. Never read file contents, never list a directory, never follow a configured path through anything but `canonicalize`/`metadata`. Residual to document (Docs residual limitations): on the current-thread runtime, a lock-screen entry on a hung network file system can stall the service for the duration of one `stat`. The path is the owner's own configuration. | `alerts.rs::reresolve_lock_screen_programs`, `run_lines`/`run_follower` | `lock_screen_reresolve_tests.rs` (paused time, deterministic); review |
| C5 | **History bounds and keying.** `LockScreenHistory` keeps fields private, has one `VecDeque<String>` per configured index for at most `MAX_LOCK_SCREEN_PROGRAMS` indices (`configured.iter().take(MAX_LOCK_SCREEN_PROGRAMS)`), and holds at most `MAX_CANONICAL_HISTORY` targets per entry, the current one included: newest first, deduplicated, `truncate` after insertion. The returned list is at most `MAX_TRUSTED_LOCK_SCREEN_EXES`. Enforce this with `take`/`truncate`, not by assumption, even if `previous` were larger. Reading `previous` uses `get(i)`, never indexing. No `unwrap`/`expect`/`[]`/unchecked arithmetic. | `alerts.rs::{LockScreenHistory, reresolve_lock_screen_programs}` | `test_ita2_trusted_list_is_bounded`, `test_ita2_fourth_target_evicts_oldest_and_targets_are_deduplicated`; clippy |
| C6 | **Only canonical, usable targets enter or stay in the history.** A target is recorded only when it is the current `canonical_program(raw)` of its entry. A remembered target is kept only while `canonical_program(target) == Some(target)`: a regular file, still its own canonical path, valid UTF-8, no control byte, no ` (deleted)` suffix. Reuse `canonical_program`; do not weaken it. A history target that later became a symlink or a directory is dropped, because it can never equal a kernel `_EXE` and must not linger. Raw entries are always pushed first, unchanged, exactly as `resolve_lock_screen_programs` does today, which stays unchanged for its existing tests. | `alerts.rs::reresolve_lock_screen_programs` | `test_ita2_repointed_symlink_keeps_old_target_until_removed`, `test_ita2_raw_entry_is_always_kept`, `test_ita2_remembered_target_stays_trusted_without_its_symlink` |
| C7 | **Coverage from current targets only (R3).** Compute coverage from the configured entries' current resolution, for example `lock_screen_coverage(&resolve_lock_screen_programs(configured))` or an equivalent value returned beside the list. Never compute it from the trusted list that includes history. `lock_screen_coverage` bounds its iteration with `MAX_TRUSTED_LOCK_SCREEN_EXES`. Coverage is recomputed at every re-resolution (start, line, idle tick) through `set_coverage`, which only bumps on a change. | `alerts.rs::{lock_screen_coverage, run_follower, run_lines}` | `test_ita2_coverage_follows_current_target_not_history` |
| C8 | **Re-resolution timing (R2).** `LockScreenHistory` and the "last re-resolution" `tokio::time::Instant` are locals of `run_follower` declared **outside** the restart loop. Re-resolve at each follower start, before `source.follow`, and reset the instant. In `run_lines`, re-resolve when `Instant::now()` is at least `LOCK_SCREEN_RERESOLVE_MS` past the last one, checked: (a) on every `LineRead` (Line or Overlong) **before** `process_line` classifies it; (b) on every idle tick. Use `later()` or `checked_add`/`saturating_duration_since` (no `Instant + Duration` panic). Use `tokio::time::Instant`, never `std::time::Instant`, because the tests run on paused time. Do not re-resolve on every line or every tick below the interval. | `alerts.rs::{run_follower, run_lines}` | `test_ita2_follower_reresolves_without_restart`, `test_ita2_history_survives_follower_restart` |
| C9 | **No shared mutable trust state.** The `TrustContext` stays owned by the follower task: `run_lines` takes `&mut TrustContext` (or returns the new list), and its `lock_screen_programs` is replaced between lines. Do not put it behind a `Mutex`/`RwLock` or hold any lock across an `.await`. The `TrustContext` struct is unchanged. The `run_follower` signature change stays `pub(crate)`. Its single caller (`server.rs:1141`) passes the validated `AlertSettings.lock_screen_programs` (≤ 4 entries, each validated by `config.rs::valid_lock_screen_program`). Never pass anything request- or page-derived. | `alerts.rs::run_follower`, `server.rs::serve` | compile; review; `grep -n run_follower crates/remote/src` |
| C10 | **`journalctl` argv unchanged.** Lock-screen paths, history targets and resolved candidates are never added to the `journalctl` arguments. `scoped_follow_args` stays byte for byte, and a re-resolution never restarts the child. | `journal.rs::scoped_follow_args`, `alerts.rs::run_lines` | existing `journal_tests.rs` argv tests; `test_ita2_follower_reresolves_without_restart` (`follows() == 1`) |
| C11 | **Privacy: no path, user name or target in any output.** No configured path, canonical target, history entry or count, or `journalctl` candidate appears in an audit line, `tracing` field, `eprintln!`, the `/api/alerts` view, SSE, push or error text. Home paths name the account. The view carries only `lock_screen ∈ {monitored, not_configured}`. `LockScreenHistory` gets no derived `Debug`; if one is needed, it is a manual impl that prints counts only (like `JournalCursor`/`OwnerLogin`). If a re-resolution change is audited at all, it uses a fixed sentence with no variable part. | `alerts.rs`, `journal.rs`, `audit.rs` | `grep -nE 'format!\|tracing::\|eprintln!' crates/remote/src/alerts.rs crates/remote/src/journal.rs` review; existing RMC log-keyword invariants |
| C12 | **Lock-screen trust model is unchanged; document it.** Trust remains a string comparison of journald's kernel-resolved `_EXE` with the list. soos never executes a lock-screen program, so the resolve-to-compare gap (≤ 12 s) can only mis-trust for one interval, never execute anything. No ownership rule is added for lock-screen targets: the contract uses user-owned temp files, and the entries are the owner's own configuration. Docs (`REMOTE_COMPANION.md` residual limitations) must state that: a same-uid process able to re-point a user-writable configured symlink can place up to `MAX_CANONICAL_HISTORY` arbitrary binaries in the trusted list (same trust class as T2: nuisance alert or alarm, never an unlock); the `/etc/soos/lock-screen/<name>` path closes that for NixOS users; and an old target stays trusted until it is garbage-collected or evicted. | Docs | traceability review |
| C13 | **Nix module: one `environment.etc` binding.** Merge the new entries with the existing `"soos/daemon.toml"` entry in a single definition. Use `environment.etc = lib.mkMerge [ { "soos/daemon.toml" = lib.mkIf … ; } (lib.mapAttrs' (name: path: lib.nameValuePair "soos/lock-screen/${name}" { source = path; }) cfg.remote.lockScreenPrograms) ];`, or an equivalent that keeps the literal needle `"soos/lock-screen/${name}"`. A second `environment.etc =` beside `environment.etc."soos/daemon.toml" =` fails evaluation. | `nix/module.nix` | `ia1a`; host E4 `nix eval` (mandatory before push, since CI has no `nix`) |
| C14 | **Nix module: the `/etc` entry stays a root-owned symlink.** Set only `source`; never `mode`, `user`, `group`, `text` or `target`. A copy mode would turn `/etc/soos/lock-screen/<name>` into a regular file whose canonical path is no longer the store path journald reports, which silently breaks trust. The option is `lib.types.attrsOf lib.types.path` (literal needle), default `{ }`, and the name prefix is fixed to `soos/lock-screen/`, so no name can reach `/etc/soos/disabled` or `daemon.toml`. The kill switch is never managed (`ia1a` second test). | `nix/module.nix` | `ia1a` (2 tests); E4 output `/run/current-system/sw/bin/sh` |
| C15 | **Nix module: name assertion.** `assertions` (inside the existing `lib.mkIf cfg.enable`) has one entry per name, with `assertion = builtins.match "[a-z0-9][a-z0-9-]{0,31}" name != null;` (literal needle; `builtins.match` is anchored, so `.`, `..`, `/`, upper case and over-long names are refused). The message names the option and the rule; it may echo the offending name (build-time, owner's own config). The description states that the target should be a store path (for example `"${pkg}/bin/…"`). A plain string outside the store is linked as is, not copied, and its ownership is not checked by the module. | `nix/module.nix` | `ia1a`; E4 second run (`"Bad_Name"` refused through `toplevel.drvPath`) |
| C16 | **Contract integrity.** No test of commit `416daaf` is edited, weakened, skipped or `#[ignore]`d. `journal_tests.rs:103` (`JOURNALCTL_PATH == "/usr/bin/journalctl"`) and the existing `resolve_lock_screen_programs`/`lock_screen_coverage` tests keep passing unchanged. Workspace lints stay at `-D warnings` (no new `allow` in `src/`). | all | `cargo test --locked -p soos-remote --all-features`; `cargo test --locked -p soos-invariants intruder_alarm rmc_s24`; full gate before commit |

### Test-contract review (feedback to the tester; none is blocking)

- **T-a (weak, non-blocking):** no test puts a lower bound on the idle-tick path. An
  implementation that re-resolves at **every** idle tick passes tests 2 and 3, because test 3
  only bounds the line path. C8 covers this by review. An optional strengthening would assert
  that a target re-pointed at t+2 s is still untrusted at t+8 s after 3 idle ticks.
- **T-b (gap, non-blocking):** no test that a remembered target which later becomes a symlink
  or a directory is dropped (C6). It is harmless for trust (it can never equal a kernel
  `_EXE`), so review is enough.
- **T-c (gap, accepted):** `spawn_journalctl` → `NotFound` when nothing resolves is checked
  only statically (M1). A behavioural test needs a fake root-owned candidate, so the static
  check is acceptable.
- **T-d (determinism):** tests 1 to 4 are deterministic: temp dirs, explicit modes
  independent of the umask, paused Tokio time, scripted journal, `canon()` comparisons (safe
  when `TMPDIR` crosses a symlink), and the other-uid test valid as root. M2 now spawns the
  real `journalctl` on the NixOS dev host. It skips inside a Nix build sandbox (no
  `/run/current-system`) and runs as before on CI (Ubuntu `/usr/bin/journalctl`). No flakiness
  found.
- **T-e:** `ia1a` is a text gate. It cannot catch evaluation errors (see C13), so E4 is a
  mandatory pre-push step for the developer, recorded in the walkthrough.
- Test 4 is correctly labelled a characterization test (R4). It may pass on red, as declared.

### Pre-existing violations found (not introduced by this change)

- None in `crates/remote/src/journal.rs` or `alerts.rs`: the grep for
  `unwrap|expect|panic!|todo!|unimplemented!|unreachable!` returns nothing, `#![forbid(unsafe_code)]` is at
  `lib.rs:42`, and no `unsafe` was found.
- Note (behaviour, already documented by F-d): before this change the lock-screen list was
  resolved once per service start, on the current-thread runtime, with the same inline
  `canonicalize`. C4 keeps that precedent with a 10 s period.

### Clearance: CLEARED

The developer may start Part 1a under constraints C1 to C16. E4 (`nix eval`, both runs) and E3
(follower `active` on the owner's NixOS host) are mandatory before push, because CI cannot
evaluate the module.

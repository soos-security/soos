# Walkthrough 315 — Intruder alarm part 1a: `journalctl` on NixOS and a stable lock-screen path

- **Date**: 2026-12-11
- **Issue**: GitHub #743 (no backlog id) — **Branch**: `feat/intruder-alarm`
- **Spec**: `AI/architect_spec_intruder_alarm.md` Part 1a (§1a.1 to §1a.7); audit
  `AI/auditor_constraints_intruder_alarm_1a.md` (C1 to C16)
- **Matrix criteria**: ITA1 to ITA4 (new component `intruder-alarm`); amendments of ADR 2026-10-06
  "Failed-Password Alerts in `soos-remote` From the System Journal" and ADR 2026-12-02 "Journal
  Follower Scope, Lag Status, Bounded Clock Comparisons and Canonical Lock-Screen Paths in `soos-remote`"

## 1. Context

The intruder alarm counts failed passwords on the lock screen, so it needs failed-password alerts
that work on the owner's NixOS host. They did not: the follower spawned `/usr/bin/journalctl`, which
does not exist on NixOS (`/run/current-system/sw/bin/journalctl`), so the view stayed
`unavailable / journal_reader_failed`. The owner's locker is a quickshell scene running from the Nix
store, whose `_EXE` changes at every upgrade, and `lock_screen_programs` was resolved only once per
service start.

## 2. Change

- `crates/remote/src/journal.rs`: `JOURNALCTL_CANDIDATES` = `/usr/bin/journalctl`,
  `/run/current-system/sw/bin/journalctl`; `resolve_journalctl(candidates, required_uid)` accepts the
  first candidate that `metadata` (symlinks followed) shows as an absolute regular file owned by
  `required_uid`, without group or other write bits, with an execute bit (the rule of
  `soos_ring::tools::accept_candidate`). No per-component ownership walk: the candidates are
  constants under root-only directories, and `/nix/store` is `root:nixbld 1775` (C3).
  `spawn_journalctl` calls `resolve_journalctl(&JOURNALCTL_CANDIDATES, 0)` on every spawn (`None` ⇒
  `NotFound`) and passes the result to the only `Command::new(program)`; environment, working
  directory, stdio, `kill_on_drop` and argv are unchanged (C1, C10).
- `crates/remote/src/alerts.rs`: `LockScreenHistory` (private per-entry `VecDeque`s, no `Debug`) and
  `reresolve_lock_screen_programs`: raw entry first, then the current canonical target, then the
  remembered targets still equal to their own canonical path, newest first, deduplicated, at most 3
  per entry and 16 in all (C5, C6). Coverage is computed beside the list from the current targets
  only (R3, C7). A private `LockScreenRefresh` (configured list, history, last `tokio::time::Instant`)
  is a local of `run_follower` outside its restart loop: it re-resolves inline at each follower start
  and, in `run_lines`, on a line (before `process_line`) or an idle tick once 10 s have passed
  (C4, C8). `TrustContext` is unchanged and owned by the follower task (C9).
- `crates/remote/src/server.rs`: the follower receives the validated
  `AlertSettings.lock_screen_programs`.
- `nix/module.nix`: `services.soos.remote.lockScreenPrograms` (`attrsOf path`, default `{ }`), one
  `environment.etc = lib.mkMerge [ … ]` holding `soos/daemon.toml` and the
  `soos/lock-screen/${name}` links (source only, C13, C14), and one assertion per name (C15).
- Docs: `Docs/REMOTE_COMPANION.md` §2c (journalctl candidates, 10 s re-resolution, NixOS recipe) and
  §8 residuals (resolve-to-compare gap, same-uid re-pointing of a user-owned symlink, old targets,
  one `stat` on the single-thread runtime, `sudo`/`su` on NixOS); `Docs/NIXOS.md` §5.8; the two ADR
  amendments; matrix ITA1 to ITA4.

## 3. Tests

The red contract of commit `416daaf` is unchanged: `journal_resolver_tests.rs` (7),
`lock_screen_reresolve_tests.rs` (9, paused time), `lock_screen_typo_fixture_tests.rs` (4,
characterization), the `ia1a` invariants and the migrations M1 and M2. On this NixOS host M2 now
spawns the real `journalctl` instead of skipping.

## 4. Host evidence E4 (`nix eval`)

The spec command, run from the repository root, fails before evaluating the module: `getFlake` on
the working tree copies it as a `path:` input, including the 101 GB `target/`, and the store disk
filled ("No space left on device"). It was therefore run from a copy of the tree without `target/`
and `.git/`. The nixpkgs of the flake also requires `fileSystems."/".fsType`, so
`fileSystems."/".fsType = "tmpfs";` was added beside `fileSystems."/".device = "none";`. Otherwise
the command is the spec's.

- Name `quickshell`, attribute `sys.config.environment.etc."soos/lock-screen/quickshell".source`:

  ```text
  /run/current-system/sw/bin/sh
  ```

- Name `Bad_Name`, attribute `sys.config.system.build.toplevel.drvPath`:

  ```text
  error:
  Failed assertions:
  - services.soos.remote.lockScreenPrograms: the name `Bad_Name` must match [a-z0-9][a-z0-9-]{0,31}.
  ```

## 5. Still owed

E1 (one real typo gives one attempt in `GET /api/alerts`) and E3 (follower `active` on the owner's
NixOS host) need a deployment of this build with the option set; they are recorded on ITA4.

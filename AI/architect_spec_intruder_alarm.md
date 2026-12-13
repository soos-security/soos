## Architect Spec — Intruder Alarm (GitHub #743), revision 2

Status: Phase 1, revision 2 (2026-12-10). It answers the plan evaluation
(`AI/plan_evaluator_report.md`, findings F1 to F16) and includes the binding owner answers of
2026-12-10. English only. Consumers: plan-evaluator, tester-agent, auditor-agent, developer-agent.

The owner-facing scope is unchanged. Delivery is split into **three PRs**, accepted from finding F8:

| Part | Branch (proposal) | Content | Depends on |
|---|---|---|---|
| **1a** | `fix/remote-journalctl-nixos` | `journalctl` candidate list; lock-screen programs re-resolved during a run; NixOS module option for a stable lock-screen path; automated single-typo fixture test; host evidence E1/E3. Fixes the failed-password alerts on NixOS today. | — |
| **1b** | `feat/intruder-alarm` (this branch) | crate `soos-intruder`, engine, config keys, status route, `soos-gui` switch, stop through ring stop, push notice, ADR | 1a |
| **1c** | `feat/intruder-alarm-phone` | phone arm route, `IntruderDisarm` passkey purpose and disarm routes, phone card | 1b |
| PR 2 / PR 3 | later | screen vignette (PR 2), Lenovo Legion ITE RGB (PR 3) | 1b; §S is the seam |

Each part has its own test contract, matrix rows and doc list. Part 0 is shared.

---

## Part 0 — Shared

### 0.1 Owner decisions (binding)

| # | Decision (2026-12-10) |
|---|---|
| D1 | A switch on the PC arms the alarm. While it is armed, the **threshold**-th failed password on the **lock screen only** (source class `lock_screen`; never `sudo`, `login` or `other`) makes the PC ring at **100 %** for **30 s**, or until the session is unlocked, whichever comes first. The count starts when the session is locked. |
| D2 | A successful unlock resets the count. Attempts refused while `pam_faillock` locked the account also count. |
| D3 | It re-arms: after the 30 s, `threshold` more failures while still locked ring again. |
| D4 | Threshold: default 3, range **1..=10** (Q6). Alarm volume 100 %, independent of the find-my-PC default of 60 % (#741). |
| D5 | Arm and disarm from the PC (`soos-gui`) and from the phone card. A phone arm needs only a signed-in caller. A phone disarm needs a fresh user-verified passkey assertion with its own purpose. Stopping a ringing alarm needs only an authenticated caller. |
| D6 | The phone gets a push notification when the alarm fires. |
| Q1 | A **partial count** (below the threshold) **expires after 10 minutes without a new lock-screen failure**. This guards against the stuck lock flag of #706. Failures that arrive less than 10 minutes apart still reach the threshold. |
| Q2 | Lid close and suspend stay out of scope (documented limit). |
| Q3 | The NixOS module provides a stable root-owned path for the owner's quickshell locker, so that `lock_screen_programs` can name it. |
| Q4 | `JOURNALCTL_PATH` is fixed with a fixed list of root-owned candidates. The migration of `test_rmc_s24_journal_reader_is_spawned_safely` is authorized. |
| Q5 | An intruder alarm takes over a find-my-PC ring that is already playing. |
| Q7 | Arming is allowed while the kill switch `/etc/soos/disabled` is present. The alarm stays inert, and the card and the GUI say so. |
| Q8 | With `push_previews = "generic"` the notice uses the generic text and does not name the alarm. |
| Q9 | The ×3 strobe is kept on the edges of the screen vignette (about 8.3 Hz inside a burst). The photosensitivity limit is recorded. The centre of the screen stays clear. |
| Q10 | The vignette targets the owner's quickshell locker (exact strobe, documented QML snippet). hyprlock gets an approximation. Other lockers get no vignette. |
| D7 | Lights (PR 2/3) follow the "strobe ×3" pattern. The screen part is a red **vignette** (red edges fading toward a transparent centre), drawn by the locker itself. |

### 0.2 Facts established by reading the code and the host

- **F-a.** `journal.rs:38` sets `JOURNALCTL_PATH = "/usr/bin/journalctl"`, and the only spawn is at
  `:911`. The owner's NixOS host has `/run/current-system/sw/bin/journalctl` (systemd 260) and no
  `/usr/bin/journalctl`, so the alerts follower is `unavailable / journal_reader_failed` there.
- **F-b.** The owner's locker is not hyprlock. hypridle `lock_cmd` and `before_sleep_cmd` run a script
  that calls `quickshell ipc … mono-lock-scene … lock lock` (user unit `mono-lock.service`). The scene
  authenticates through PAM service `hyprlock` (in `LOCK_SCREEN_SERVICES`) and sets `LockedHint`
  asynchronously through `busctl` (`mono-lock-scene/shell.qml:277`).
- **F-c.** The journal lines of one wrong password on that lock screen are:
  1. `pam_unix(hyprlock:auth): authentication failure; …`, with `_UID=1000`,
     `_EXE=/nix/store/<hash>-quickshell-wrapped-0.3.1/bin/.quickshell-wrapped`;
  2. `password check failed for user (belzebuth)` from `unix_chkpwd`, with `_UID=0`, no `_EXE`, no
     `_COMM`;
  3. the same message with `_UID=1000`, `_COMM=unix_chkpwd`, no `_EXE`.

  The first line is trusted only when its `_EXE` is in the resolved lock-screen list
  (`line_trust`, `journal.rs:681`). The store path changes with every quickshell upgrade.
- **F-d.** `resolve_lock_screen_programs` runs **once per service start**
  (`AlertsRuntime::setup`, `alerts.rs:945`). Only the coverage is re-evaluated at each follower start
  (`:1444`). After a quickshell upgrade the old store path still exists, so coverage stays
  `Monitored` while the new locker's `_EXE` is untrusted. That case is silent and stale today.
- **F-e.** `Correlator::resolve` (`alerts.rs:123`) maps a root-side check with no root-side anchor to
  `SourceClass::Other`, and an owner-side check with no owner-side anchor to nothing.
- **F-f.** The alerts live sink exists only when push is active, and `record` gates on
  `live_sink.is_some()` (`alerts.rs:1148`). `is_pushable` excludes the replay. Each kept attempt is
  delivered individually.
- **F-g.** `ring_wiring` (`main.rs:692`) returns `None` when `XDG_RUNTIME_DIR` is unusable, so
  `ring = true` does **not** guarantee a `RingRuntime`.
- **F-h.** Read routes accept `Sec-Fetch-Site` absent, `same-origin` or `none`
  (`routes.rs:479`).
- **F-i.** The forbid-unsafe list holds **17** crates today (`tests/invariants/src/lib.rs:659`). The
  project-facts file says 16; that is drift. `test_rmc_s4_remote_is_a_leaf_crate` allows only
  `soos-protocol`, `soos-push-protocol` and `soos-ring` as soos dependencies of `soos-remote`.
- **F-j.** `soos-remote` is about 69,500 lines with tests, far past the 20,000-line split line
  (AGENTS.md, #671). New domain logic goes into a new crate (§1b.1).
- **F-k.** `soos-gui` keeps `remote.toml` keys off-only (`feature_control.rs` module doc), and
  `REMOTE_KEY_NAMES` is in `feature_control.rs:388`. The GUI may run as root
  (`FeaturePaths::running_as_root`). The GUI tests build `RemoteKeys` and `FeatureSnapshot` with
  exhaustive struct literals, so this spec keeps both structs unchanged (§1b.9).
- **F-l.** The activity push tests build `ActivityNotice` with exhaustive literals
  (`activity_push_tests.rs:34`, `:192`), so this spec keeps `ActivityNotice` unchanged and carries the
  alarm counts in a separate struct (§1b.8).

---

## Part 1a — `journalctl` on NixOS and a stable lock-screen path

### 1a.1 Scope

Files: `crates/remote/src/journal.rs`, `crates/remote/src/alerts.rs`, `crates/remote/src/lib.rs`,
`nix/module.nix`, tests, docs. No new crate and no new route. Owner-visible effect: on NixOS,
`password_alerts = true` works, and the owner can name a lock-screen program that survives upgrades.

### 1a.2 `journalctl` candidates (F-a, Q4)

```rust
/// The FHS candidate; kept as the first entry (its value is pinned by existing tests).
pub const JOURNALCTL_PATH: &str = "/usr/bin/journalctl";
/// Fixed, ordered candidates. No PATH lookup, never a user-supplied path.
pub const JOURNALCTL_CANDIDATES: [&str; 2] = [JOURNALCTL_PATH, "/run/current-system/sw/bin/journalctl"];

/// Pure over the filesystem: the first candidate that `std::fs::metadata` (symlinks followed)
/// shows as a regular file, owned by `required_uid`, without group or other write bits, with an
/// execute bit. The rule is the one of `soos_ring::tools::accept_candidate`, reimplemented here
/// (about 15 lines; no dependency on `soos-ring` internals).
pub fn resolve_journalctl(candidates: &[&str], required_uid: u32) -> Option<PathBuf>;
```

- `spawn_journalctl` resolves on every call with `required_uid = 0`. When nothing resolves the
  result is `JournalError::NotFound`.
- There is still exactly one `Command::new(` in `journal.rs`. Its argument is the local `program`
  binding returned by `resolve_journalctl(&JOURNALCTL_CANDIDATES, 0)`. Everything else is unchanged:
  `env_clear`, `current_dir("/")`, stdio, `kill_on_drop(true)`, argv.
- Out of scope: the follow match `_EXE=/usr/bin/su` and `UNIX_CHKPWD_PATHS` / `SETUID_AUTH_PROGRAMS`
  stay FHS paths. On NixOS the `sudo` and `su` classes stay partly unseen. This is recorded in the
  REMOTE_COMPANION section "Residual limitations". It does not affect the lock-screen class (F-c).

### 1a.3 Lock-screen programs re-resolved during a run (F-d, F3)

New constants in `lib.rs`:

```rust
/// Interval between re-resolutions of `lock_screen_programs` inside a follower run.
pub const LOCK_SCREEN_RERESOLVE_MS: u64 = 10_000;
/// Canonical targets remembered per configured entry (the current one included).
pub const MAX_CANONICAL_HISTORY: usize = 3;
/// Upper bound of the trusted list: raw entries plus their remembered targets.
pub const MAX_TRUSTED_LOCK_SCREEN_EXES: usize = MAX_LOCK_SCREEN_PROGRAMS * (1 + MAX_CANONICAL_HISTORY); // 16
```

New pure function in `alerts.rs`. `resolve_lock_screen_programs` is kept unchanged for its
existing tests.

```rust
/// Each configured entry (at most MAX_LOCK_SCREEN_PROGRAMS) is pushed raw. Then come its current
/// canonical target (when it is a usable regular file) and the targets remembered for it in
/// `previous`, newest first, deduplicated, at most MAX_CANONICAL_HISTORY per entry. A remembered
/// target that is no longer a usable regular file is dropped. The result length is at most
/// MAX_TRUSTED_LOCK_SCREEN_EXES.
pub fn reresolve_lock_screen_programs(configured: &[String], previous: &LockScreenHistory) -> (Vec<String>, LockScreenHistory);
pub struct LockScreenHistory { /* per configured index: VecDeque<String>, bounded */ }
```

Behaviour:
- Data flow (R2): `run_follower(runtime, source, context, configured: Vec<String>)` is a
  `pub(crate)` signature change. Its single caller (`server.rs:1141`) passes
  `AlertSettings.lock_screen_programs`, the raw configured list. `TrustContext` itself holds only the
  resolved list and is unchanged.
- The `LockScreenHistory` is a local of `run_follower`, declared **outside** its restart loop, so
  remembered targets survive follower restarts. A service restart starts it empty.
- At each follower start (before `follow`), it re-resolves the list. During a run, it re-resolves at
  the first idle tick or line once `LOCK_SCREEN_RERESOLVE_MS` has passed since the last
  re-resolution. For a line, the re-resolution runs **before** that line is classified, so the line
  that crosses the boundary is already judged against the new list. It replaces
  `TrustContext.lock_screen_programs` (struct unchanged) and recomputes the coverage.
- The effective interval is **10 to 12 s**. The check runs only when a line arrives or at an idle
  tick, and the idle tick is `JOURNAL_IDLE_TICK_MS` = 2 s.
- Coverage (R3) is `Monitored` only while the **current** target of at least one configured entry
  exists. That means a configured raw entry that is itself a usable regular file, or whose
  canonical target is one. Remembered history targets keep their trust for classification but never
  make the coverage `Monitored`. A removed NixOS option whose old store path is not yet collected
  therefore shows `lock_screen_not_monitored`.
- `lock_screen_coverage` bounds its iteration with `MAX_TRUSTED_LOCK_SCREEN_EXES` (today
  `MAX_LOCK_SCREEN_PROGRAMS * 2`).
- Result after a `nixos-rebuild` that changes quickshell:
  - within 10 s, the new store path is trusted through the stable symlink (§1a.4);
  - the locker still running the **old** binary stays trusted until its store path is
    garbage-collected or 3 newer targets have been seen;
  - **no restart** of `soos-remote` or `mono-lock.service` is needed.
- The silent case (a locker whose binary is in no configured entry) stays undetectable by design. It
  is documented, and covered on the owner's host by E3.

### 1a.4 NixOS option for a stable path (Q3)

`nix/module.nix`, under `services.soos.remote`:

```nix
lockScreenPrograms = lib.mkOption {
  type = lib.types.attrsOf lib.types.path;
  default = { };
  example = lib.literalExpression ''{ quickshell = "''${myQuickshell}/bin/.quickshell-wrapped"; }'';
  description = ''
    Lock-screen executables exposed at the stable root-owned path
    /etc/soos/lock-screen/<name> (a symbolic link into the store, updated by every rebuild).
    List that path in lock_screen_programs of remote.toml; soos-remote re-resolves it every
    10 s, so an upgrade needs no restart. Names: [a-z0-9][a-z0-9-]{0,31}.
  '';
};
```

Config:
- `environment.etc = lib.mapAttrs' (name: path: lib.nameValuePair "soos/lock-screen/${name}" { source = path; }) cfg.remote.lockScreenPrograms;`
- `assertions` checks each name with `builtins.match "[a-z0-9][a-z0-9-]{0,31}"`. It is gated on
  `cfg.enable` like every option (not on `cfg.remote.enable`; the path is harmless without the
  companion).

The option takes a path from the owner's configuration, because the owner's quickshell is not
necessarily `pkgs.quickshell`. `/etc/soos/disabled` (the kill switch) is never managed by this option.

Owner recipe (Docs):
- `services.soos.remote.lockScreenPrograms.quickshell = "${<the quickshell package used by mono-lock>}/bin/.quickshell-wrapped";`
- in `remote.toml`: `password_alerts = true` and
  `lock_screen_programs = ["/etc/soos/lock-screen/quickshell"]`.
- canonical resolution follows `/etc/soos/lock-screen/quickshell → /etc/static/… → /nix/store/…`.

### 1a.5 Test contract (1a)

Unit and server tests (`crates/remote/tests/`):
1. `journal_resolver_tests.rs`:
   - the candidate checks, run in temp dirs with `required_uid = getuid()`;
   - a regular file with the execute bit is accepted;
   - refused: group-writable, other-writable, no execute bit, a directory, a dangling symlink, another
     uid (skip when the test runs as root);
   - a symlink to an accepted file is accepted;
   - the first accepted candidate wins;
   - none → `None`;
   - `JOURNALCTL_CANDIDATES == ["/usr/bin/journalctl", "/run/current-system/sw/bin/journalctl"]`.
2. `lock_screen_reresolve_tests.rs` (temp dirs, symlinks):
   - re-pointing a symlink adds the new target and keeps the old one while it exists;
   - a removed old target is dropped;
   - a 4th target evicts the oldest;
   - the length stays ≤ 16;
   - the raw entry is always kept;
   - coverage is `Monitored` while the current target exists;
   - (R3) symlink removed or dangling while a remembered target still exists → that target stays in
     the trusted list but coverage is `NotConfigured`; re-creating the symlink → `Monitored` again.
3. Follower re-resolution, with a scripted `JournalSource` and paused Tokio time:
   - a trusted line whose `_EXE` is the **new** target, arriving before `LOCK_SCREEN_RERESOLVE_MS`
     has passed, is untrusted;
   - a line arriving after it is trusted, without a follower restart. That line itself triggers the
     re-resolution, which runs before it is classified (R2).
   - After a follower restart (the scripted source ends and restarts), the old target is still
     trusted: the history survived.
4. **Single typo fixture (F6)**, `lock_screen_typo_fixture_tests.rs`. Labelled in its doc comment as
   a **characterization and regression test** (R4). It may pass against today's `Correlator`, which
   is declared and allowed. It pins the owner host's three-line pattern so that a later correlator
   change cannot double-count or reclassify it.
   - Feed the three F-c lines in journal order (store hash of the fixture `_EXE` listed in
     `lock_screen_programs`), then idle ticks past `PAIR_WINDOW_US`.
   - Assert exactly **one** `Attempt { class: LockScreen, kind: WrongPassword }`.
   - Assert that the root-side `unix_chkpwd` check yields no `LockScreen` attempt: it resolves to
     `Other` or is absorbed by pairing, and it is never counted as lock screen.
   - Repeat with the three lines in each of the 6 orders: still exactly one `LockScreen` attempt.
   - Variant with the `_EXE` not listed: zero `LockScreen` attempts.

Existing tests migrated (F5). Every other assertion of each test is kept.
- M1. `tests/invariants/src/remote_alerts_contract.rs::test_rmc_s24_journal_reader_is_spawned_safely`
  (authorized, Q4).
  - Replace `journal.contains("Command::new(JOURNALCTL_PATH)")` with:
    - `journal.contains("resolve_journalctl(&JOURNALCTL_CANDIDATES, 0)")`;
    - `journal.contains("Command::new(program)")`.
  - Keep `pub const JOURNALCTL_PATH: &str = "/usr/bin/journalctl";`.
  - Add `pub const JOURNALCTL_CANDIDATES: [&str; 2] = [JOURNALCTL_PATH, "/run/current-system/sw/bin/journalctl"];`.
  - Add (R6), on the comment-stripped code: `journal.rs` contains none of the needles
    `var_os("PATH")`, `var("PATH")` and `"which"` (the quoted literal). A bare `PATH` is not a needle,
    because `JOURNALCTL_PATH` contains it.
  - Still exactly one `Command::new(` in the crate's spawn files (the `soos-ring` spawns live in
    another crate).
- M2. `crates/remote/tests/journal_process_tests.rs:180`
  (`test_rmc_alerts_journalctl_source_kills_child_on_drop`).
  - Skip condition `!Path::new(JOURNALCTL_PATH).exists()` → `resolve_journalctl(&JOURNALCTL_CANDIDATES, 0).is_none()`.
  - The test now runs on NixOS instead of skipping. This is a strengthening of an existing test; the
    owner confirmed on 2026-12-10 that the Q4 authorization covers it.
- `crates/remote/tests/journal_tests.rs:103` (`JOURNALCTL_PATH == "/usr/bin/journalctl"`) stays valid:
  **no change**.

New invariants (`tests/invariants/src/intruder_alarm_contract.rs`, module part `ia1a`):
- `nix/module.nix` contains `lockScreenPrograms`, `"soos/lock-screen/${name}"` and the name
  assertion regex.
- This static invariant `ia1a` is **the CI gate** for the option (CI has no `nix`).

Module evaluation (R1), host evidence only, **not** a `cargo test`:
- The value is a **string**, `"/run/current-system/sw/bin/sh"`. `lib.types.path` accepts an absolute
  string, and a path literal would be refused by pure evaluation or copied into the store.
- Exact command, run on the owner's host from a copy of the tree **without `target/` and `.git/`**
  (from the repository root `getFlake` copies the whole working tree, including the build cache,
  into the store; seen on 2026-12-11 with a 101 GB `target/`):

  ```sh
  nix eval --impure --raw --expr '
    let
      flake = builtins.getFlake (toString ./.);
      nixpkgs = flake.inputs.nixpkgs;
      sys = nixpkgs.lib.nixosSystem {
        system = "x86_64-linux";
        modules = [ flake.nixosModules.default {
          services.soos.enable = true;
          services.soos.remote.lockScreenPrograms.quickshell = "/run/current-system/sw/bin/sh";
          boot.loader.grub.enable = false; fileSystems."/".device = "none";
          fileSystems."/".fsType = "tmpfs";
          system.stateVersion = "26.05";
        } ];
      };
    in sys.config.environment.etc."soos/lock-screen/quickshell".source'
  ```

- Expected output: `/run/current-system/sw/bin/sh`.
- A second run with the name `"Bad_Name"` must fail with the module's assertion message. The
  assertion is evaluated through `sys.config.system.build.toplevel.drvPath`, which forces the
  assertions.
- Optional follow-up (not in 1a): a flake `checks.x86_64-linux.lock-screen-option` output, run by
  `nix flake check`.

Evidence on the owner's host (recorded in the walkthrough):
- E1: one real typo gives one attempt in `GET /api/alerts`.
- E3: the follower is `active` on NixOS.
- E4: the two `nix eval` runs above (output and refusal), copied into the walkthrough.

### 1a.6 Matrix rows (prefix `ITA`)

| Row | Requirement | Tests |
|---|---|---|
| ITA1 | `journalctl` from fixed root-owned candidates, one spawn site | 1, M1, M2 |
| ITA2 | Lock-screen programs re-resolved every 10 s, bounded history, no restart after an upgrade | 2, 3 |
| ITA3 | NixOS stable path `/etc/soos/lock-screen/<name>` | invariant `ia1a` (CI gate); E4 (host `nix eval`) |
| ITA4 | One physical lock-screen typo gives exactly one lock-screen attempt; the root-side check never counts as lock screen | 4, E1 |

### 1a.7 Docs (1a)

- `Docs/REMOTE_COMPANION.md`:
  - section "Failed-password alerts": the "How it works" paragraph at line 449 says "a fixed
    `journalctl` (`/usr/bin/journalctl` or `/run/current-system/sw/bin/journalctl`, root-owned)";
    add the NixOS recipe and the 10 s re-resolution;
  - section "Residual limitations": `sudo`/`su` classes on NixOS.
- `AI/DECISIONS.md`:
  - amend ADR 2026-10-06 "Failed-Password Alerts …", which pins `/usr/bin/journalctl`;
  - amend ADR 2026-12-02 "Journal Follower Scope … Canonical Lock-Screen Paths": once per start
    becomes every 10 s, with history.
- `nix/module.nix` option description; `Docs/LOCKSCREEN_WIDGET.md` (no change).
- Walkthrough.

---

## Part 1b — The alarm on the PC

### 1b.1 Scope and crate decision

| Area | Change |
|---|---|
| `crates/intruder` (**new**, `soos-intruder`) | pure state machine, `Threshold`, constants, state-file codec plus bounded read and atomic write, strobe timing. Dependencies: `serde`, `serde_json`, `thiserror`, `libc` (only for `O_NOFOLLOW` and `O_CLOEXEC`). No Tokio, no soos crate. `#![forbid(unsafe_code)]`. |
| `crates/remote` | config keys; `src/intruder.rs` (runtime and engine); `src/server/intruder_handlers.rs` (status route; the routes of 1c are added later); intruder live sink (`alerts.rs`); ring owner (`ring.rs`); audit lines; push alarm counts (`push.rs`); `main.rs` / `server.rs` wiring (dispatch lines only). |
| `crates/gui` | new module `src/intruder_switch.rs` plus one row in the UI; `soos-intruder` dependency. |
| `crates/ring` | unchanged |

Crate granularity: this is the domain logic of a new feature, so it gets its own crate (AGENTS.md,
#671). `soos-remote` only receives glue in new files. Dependencies go one way:
`soos-remote → soos-intruder` and `soos-gui → soos-intruder`. The PR states the
`cargo build --timings` critical path for `-p soos-remote -p soos-gui`, before and after.

### 1b.2 Constants (single source of truth)

`soos-intruder` (`lib.rs`):

| Constant | Value |
|---|---|
| `MIN_THRESHOLD` / `DEFAULT_THRESHOLD` / `MAX_THRESHOLD` | 1 / 3 / 10 (`u8`) |
| `ALARM_VOLUME_PERCENT` | 100 (`u8`) |
| `ALARM_DURATION_S` | 30 (`u16`) |
| `PARTIAL_COUNT_EXPIRY_MS` | `600_000` (Q1) |
| `STATE_FILE_NAME` | `"remote-intruder-alarm.json"` |
| `STATE_FILE_VERSION` | 1 |
| `MAX_STATE_FILE_BYTES` | 256 |
| `STROBE_FLASH_ON_MS` / `STROBE_FLASH_OFF_MS` / `STROBE_FLASHES_PER_BURST` / `STROBE_BURST_PAUSE_MS` | 60 / 60 / 3 / 400 |
| `STROBE_PERIOD_MS` | `3 * (60 + 60) + 400` = 760 (compile-time assert) |

`soos-remote` (`lib.rs`):
- `INTRUDER_TICK_MS = 1000`: engine tick, also the state-file and logind poll.
- `INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS = 5000`.
- `INTRUDER_ATTEMPT_CHANNEL = 32`.
- `INTRUDER_ENGINE_RESTART_MS = 1000`.
- `ENGINE_PANIC_LIMIT = 5`, `ENGINE_PANIC_WINDOW_MS = 60_000` (R7).
- `INTRUDER_PATH = "/api/intruder-alarm"`.
- Compile-time asserts: `ALARM_VOLUME_PERCENT` lies in `soos_ring::MIN_VOLUME_PERCENT..=MAX_VOLUME_PERCENT`,
  and `ALARM_DURATION_S` lies in `MIN_DURATION_S..=MAX_DURATION_S`.
- The request `RingRequest::new(ALARM_VOLUME_PERCENT.into(), ALARM_DURATION_S.into())` is built in
  `intruder.rs` only. An `Err` there is mapped to `RingStartFailed` and cannot occur thanks to the
  asserts; there is no `expect`.

### 1b.3 Config (`config.rs`)

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntruderConfig { pub enabled: bool, pub threshold: soos_intruder::Threshold }
// RemoteConfig.intruder: IntruderConfig (Default: off, threshold 3)
// RawFile: intruder_alarm: Option<bool>, intruder_alarm_threshold: Option<i64>
```

| Input | Result |
|---|---|
| keys absent | off, threshold 3 |
| `intruder_alarm = true`, `password_alerts` not true | `ConfigError::IntruderAlarmRequiresPasswordAlerts` ("intruder_alarm requires password_alerts") |
| `intruder_alarm = true`, `ring` not true | `ConfigError::IntruderAlarmRequiresRing` ("intruder_alarm requires ring") |
| `intruder_alarm_threshold` integer outside 1..=10 (0, -1, 11) | `ConfigError::IntruderThreshold` ("intruder_alarm_threshold out of range (1..=10)") |
| `intruder_alarm_threshold` float or string, `intruder_alarm` not a bool | `ConfigError::Syntax` (serde type error on `Option<i64>` / `Option<bool>`, F12) |
| threshold valid, feature off | accepted, unused |

Every error exits 78. Checks run after the `ring` check: password alerts first, then ring. Lock-screen
coverage and `RingRuntime` availability are runtime states (§1b.6), not config errors.

### 1b.4 `soos-intruder` API

```rust
#![forbid(unsafe_code)]
pub struct Threshold(u8);                       // new(u64) -> Result<Self, ThresholdError>; default_threshold(); get()
pub enum ThresholdError { OutOfRange }

// ---- machine.rs (pure) ----
pub enum LockObservation { Unknown, Locked, Unlocked }
pub enum Phase { Watching, Triggered, Ringing }
pub enum StopCause { Unlocked, Disarmed, KillSwitch, SessionGone }
pub enum IgnoreReason { Disarmed, NotLocked, BeforeFloor, KillSwitch, Busy }
pub enum FailureOutcome { Ignored(IgnoreReason), Counted { count: u8 }, Fired }
pub enum Action { StartRing, StopRing(StopCause) }
pub struct Step { pub action: Option<Action>, pub failure: Option<FailureOutcome>, pub expired: bool }

/// Two clocks enter every input that needs time:
/// - `now_us`: wall time (unix µs), only to compare with journal times (`floor_us`);
/// - `mono_ms`: a monotonic reading (the engine passes `tokio::time::Instant` elapsed since the
///   engine epoch; CLOCK_MONOTONIC, so suspend time is excluded), only for the Q1 expiry.
pub enum Input {
    Arm { now_us: u64, mono_ms: u64 },
    Disarm,
    Lock { locked: bool, now_us: u64 },
    LockReadFailed,
    SessionGone { now_us: u64 },
    KillSwitch { engaged: bool, now_us: u64 },
    LockScreenFailure { at_us: u64, now_us: u64, mono_ms: u64 },
    Tick { mono_ms: u64 },
    RingStarted,
    RingStartFailed { now_us: u64 },
    RingEnded { now_us: u64 },
}

pub struct IntruderMachine { /* armed, threshold, floor_us, count, last_counted_mono_ms, lock, phase, kill_switch, not_locked_seen */ }
impl IntruderMachine {
    pub fn new(threshold: Threshold, armed: bool, now_us: u64) -> Self;
    pub fn step(&mut self, input: Input) -> Step;
    pub fn armed(&self) -> bool; pub fn phase(&self) -> Phase; pub fn count(&self) -> u8;
    pub fn lock(&self) -> LockObservation; pub fn kill_switch(&self) -> bool;
    /// A lock-screen failure was ignored as NotLocked while the last observation was Unlocked,
    /// and no Locked observation has come since (F7).
    pub fn lock_state_not_reported(&self) -> bool;
    /// armed && !kill_switch && (count > 0 || phase != Watching)
    pub fn needs_lock_polling(&self) -> bool;
}

// ---- state_file.rs ---- (unchanged from revision 1)
pub enum ArmSource { Pc, Phone }
pub struct ArmedState { pub v: u32, pub armed: bool, pub changed_unix_ms: u64, pub by: ArmSource } // deny_unknown_fields
pub struct FileStamp { pub dev: u64, pub ino: u64, pub len: u64, pub mtime_ns: i128 }
pub enum StateFileError { NotRegular, WrongOwner, InsecureMode, TooLarge, Malformed, UnsafeDir, Io }
pub fn read_state(path: &Path, uid: u32) -> Result<Option<(ArmedState, FileStamp)>, StateFileError>;
pub fn stamp(path: &Path) -> Result<Option<FileStamp>, StateFileError>;
pub fn write_state(path: &Path, uid: u32, armed: bool, by: ArmSource, now_unix_ms: u64) -> Result<(), StateFileError>;
pub fn state_path_next_to(remote_toml: &Path) -> Option<PathBuf>;

// ---- strobe.rs ----
pub fn strobe_on(elapsed: Duration) -> bool;
// p = elapsed_ms % 760; on iff p < 360 && p % 120 < 60  (on: [0,60), [120,180), [240,300))
```

State file rules:
- `read_state` uses `O_NOFOLLOW | O_CLOEXEC`, then fstat checks: a regular file, owned by `uid`,
  `mode & 0o077 == 0`, at most 256 bytes. It reads through `take(257)` and rejects `v != 1`.
- `write_state` checks the parent directory (owned by `uid`, not group- or other-writable). It
  creates a temp file with `O_EXCL | O_NOFOLLOW` and mode 0600, writes, fsyncs, renames, then fsyncs
  the directory. On error it removes the temp file.
- Missing file → disarmed. Unreadable → disarmed, `state_file: "unreadable"`, plus an audit line on
  each transition.
- Writers: `soos-remote` (1c, `by: phone`) and `soos-gui` (`by: pc`). Last rename wins.

### 1b.5 Transition table (complete; unlisted pairs change nothing and return no action)

Before the table, every input applies two shared rules:
- **Clock rule (wall).** For an input with `now_us`: if `now_us < floor_us`, then `floor_us = now_us`.
- **Expiry rule (Q1, monotonic).** For an input with `mono_ms`: if `count > 0` and
  `mono_ms - last_counted_mono_ms >= PARTIAL_COUNT_EXPIRY_MS`, then `count = 0` and `expired = true`.
  - The comparison uses `saturating_sub`.
  - **Exactly 600,000 ms expires.**
  - A failure is checked for expiry *before* it is counted. A failure arriving exactly at 600 s after
    the previous one therefore starts at count 0 and counts as 1.

| State | Input | Effect | Action / outcome |
|---|---|---|---|
| disarmed | `Arm` | armed; count 0; floor = now; lock Unknown; Watching; `last_counted_mono_ms = mono` | — |
| armed | `Arm` | nothing (idempotent) | — |
| disarmed | `LockScreenFailure` | — | `Ignored(Disarmed)` |
| any | `KillSwitch{engaged}` | `kill_switch = engaged`, **tracked in every state, disarmed included** (F2); on engage: count 0; on release: floor = now | engage while Triggered/Ringing → `StopRing(KillSwitch)`, Watching |
| armed Watching | `Disarm` | disarmed; count 0 | — |
| armed Triggered/Ringing | `Disarm` | disarmed; count 0; Watching | `StopRing(Disarmed)` |
| armed | `Lock{true}` | lock Locked; `not_locked_seen = false` | — |
| armed | `Lock{false}` | lock Unlocked; count 0; floor = now | Triggered/Ringing → `StopRing(Unlocked)`, Watching |
| armed | `LockReadFailed` | the previous observation is kept | — |
| armed | `SessionGone` | lock Unknown; count 0; floor = now | Triggered/Ringing → `StopRing(SessionGone)`, Watching |
| armed | `Tick` | expiry rule only | `expired` reported |
| armed Watching | `LockScreenFailure` (after the expiry rule), kill switch on | — | `Ignored(KillSwitch)` |
| … | `at_us <= floor_us` | — | `Ignored(BeforeFloor)` |
| … | `lock != Locked` | if lock is Unlocked: `not_locked_seen = true` | `Ignored(NotLocked)` |
| … | `count + 1 < threshold` | count += 1; `last_counted_mono_ms = mono` | `Counted{count}` |
| … | `count + 1 >= threshold` | count 0; Triggered | `Fired`, `StartRing` |
| armed Triggered/Ringing | `LockScreenFailure` | — (D3) | `Ignored(Busy)` |
| Triggered | `RingStarted` | Ringing | — |
| Triggered | `RingStartFailed` | Watching; count 0; floor = now | — |
| Ringing | `RingEnded` | Watching; count 0; floor = now (re-arm) | — |

Notes:
- With threshold 1, the first failure fires.
- `count` is a `u8` and stays below the threshold while Watching.
- `needs_lock_polling` turns false once the count expires, so polling stops.
- Failures 9 minutes apart keep the count alive and fire on the third.

**F7 resolution (a locker that does not set `LockedHint`).** The `NotLocked` gate is kept, because
D1 says "while locked". It is no longer silent:
- `lock_state_not_reported()` becomes true after a lock-screen failure is ignored while logind says
  "unlocked";
- the status shows `watching: false, reason: "lock_state_not_reported"`;
- one rate-gated audit line `intruder alarm lock state not reported`;
- a card and GUI sentence;
- it clears at the next `Lock{true}`.

Owner host: the QML locker sets the hint asynchronously, so a typo within about 1 s of locking can be
ignored. This race is recorded and accepted.

### 1b.6 Engine (`src/intruder.rs`)

`IntruderRuntime`:
- `machine: std::sync::Mutex<IntruderMachine>`, whose poison is recovered with `into_inner`;
- `state_path`;
- `ring: Option<Arc<RingRuntime>>`;
- `last_end: Mutex<Option<Duration>>`;
- `notice_sink`;
- audit gates;
- `version: watch::Sender<u64>`.

It is built in `serve` iff `config.intruder.enabled` and an `AlertsRuntime` exists.

**Task lifetime (F16).**
- The engine is **not** in the `supervised` JoinSet. A wrapper task loops: it runs the engine future
  under `tokio::spawn`.
- On `JoinError` (a panic) it writes the audit line `intruder alarm engine restarted` (rate-gated),
  sleeps `INTRUDER_ENGINE_RESTART_MS` and runs it again. The machine state lives in the runtime and
  survives.
- Bound (R7): the wrapper keeps the timestamps of the last `ENGINE_PANIC_LIMIT` = 5 panics (a
  `VecDeque`, monotonic). At the 5th panic within `ENGINE_PANIC_WINDOW_MS` = 60 000, it stops
  restarting and sets `engine_failed` in the runtime. The status then gives `watching: false`,
  `reason: "engine_failed"`, with one WARN audit line `intruder alarm engine failed`. An
  intruder-owned ring is stopped (`EndReason::Shutdown`). A service restart clears it.
- Why a visible state and not ending `serve`: ending `serve` would turn a bug in an optional feature
  into a restart loop of the whole companion (`Restart=on-failure` every 5 s), taking down lock,
  unlock, alerts and push with it. The status, the card and the GUI already exist to show an inert
  alarm honestly.
- The engine returns only when `closing` is raised. Before returning, it stops an intruder-owned
  ring with `EndReason::Shutdown`.
- The wrapper never ends `serve`.

**Inputs.**
- Attempt channel (bounded `INTRUDER_ATTEMPT_CHANNEL`, `try_send`; a full channel drops the attempt
  with a rate-gated audit line). Per attempt:
  1. skip when disarmed;
  2. feed `KillSwitch` from `kill_switch_engaged()`;
  3. when `lock != Locked`, do one fresh logind read and feed `Lock`, `LockReadFailed` or
     `SessionGone`;
  4. feed `LockScreenFailure`.
- Tick (`INTRUDER_TICK_MS`):
  1. stat the state file; when the stamp changed, read it and feed `Arm`/`Disarm`, with the audit line
     `source=pc` when `by == Pc`;
  2. feed `KillSwitch`;
  3. feed `Tick{mono}`;
  4. when `needs_lock_polling()`, do a fresh read;
  5. ring-end detection (below);
  6. apply actions; bump `version`.

**Ring-end detection (F10).** While the machine is Triggered or Ringing, it receives `RingEnded` when
any of these holds:
- `ring.owner() != Some(Intruder)`;
- `control.phase() == Idle`;

Missing an `Idle` between a stop and a new find start is therefore impossible: the owner changed.
The `since_last_end()` comparison of revision 2 is **dropped** (R5). It was wrong, because a recent
previous end hides a new one, and it was redundant: the owner check and the `Idle` check suffice
(test 23).

**Trigger** (the only ring start without a passkey; it exists only in `intruder.rs`):
1. Audit `intruder alarm triggered` (WARN).
2. With no `RingRuntime` (F-g, F9): feed `RingStartFailed` and note the push `silent`. Status reason
   `ring_unavailable`.
3. Otherwise take `ring.start_lock()`. **All owner changes happen under it** (F10):
   - if the phase is not `Idle` and the owner is `Find`: `ring.abort_watcher()`, `stop_and_wait` in
     `spawn_blocking` (≤ `STOP_DEADLINE_MS`), audit `intruder alarm preempted find ring` (Q5);
   - `ring.set_owner(Some(Intruder))`;
   - `spawn_blocking(control.start(request))`;
   - `Ok` → `RingStarted`, audit `intruder alarm ring started`, note push `alarms: 1`;
   - `Err` → `set_owner(None)`, `RingStartFailed`, audit `intruder alarm ring failed`, note push
     `silent: 1`.
4. Stops from machine actions take `start_lock` too:
   - `StopRing(cause)` → `control.stop(EndReason::{Unlocked|Stopped|KillSwitch|SessionGone})`, only
     when `owner == Intruder`;
   - `owner` is cleared (compare-then-clear) by whoever observes `Idle` under the lock.

`RingRuntime` changes (`ring.rs`):
- `owner: Mutex<Option<RingOwner>>`, with `pub enum RingOwner { Find, Intruder }`;
- `set_owner` and `owner()`;
- `ring_handlers::run_start` sets `Find` under its existing `start_lock`;
- the find watcher clears `Find` (compare-then-clear) on exit.

A find start during an intruder ring gets `409 already_ringing` through the existing precheck.
`GET /api/ring` and `/api/ring/stop` are **unchanged**. A stop of the intruder ring through
`/api/ring/stop` leads to `RingEnded`: the alarm re-arms and stays armed (D5).

**Live sink (F-f).**
- `AlertsRuntime::setup` gains `intruder_sink: Option<LiveAttemptSink>` next to the existing push
  sink (signature `pub(crate)`; no external test calls it).
- `record` collects live attempts iff at least one sink is present, under the unchanged
  `is_pushable` rule. `deliver_live` calls both sinks outside the mutex.
- The intruder sink forwards `class == LockScreen` attempts (both kinds) with `try_send`.
- Push behaviour is unchanged.

**Kill switch (Q7).**
- While it is engaged, failures never count and an intruder ring stops within one tick.
- Arming is allowed: the GUI in 1b, and the phone `200 armed` in 1c.
- Status: `watching: false, reason: "kill_switch"`.
- Disarming always works.

### 1b.7 Status route `GET|HEAD /api/intruder-alarm`

Read-route rules: authenticated before routing; `Sec-Fetch-Site` absent, `same-origin` or `none`
(F13); `Route::IntruderAlarm` is added to `check_read_fetch_metadata`.

```json
{ "enabled": true, "armed": true, "watching": true, "reason": null,
  "state": "disarmed|watching|triggered|ringing", "count": 0, "threshold": 3,
  "remaining_s": null, "state_file": "ok|unreadable" }
```

Reasons when `watching` is false while armed, first match wins (exactly one, `null` iff `watching`):
1. `engine_failed` (R7)
2. `kill_switch`
3. `ring_unavailable` (no `RingRuntime`)
4. `alerts_unavailable` (alerts `unavailable`)
5. `alerts_starting`
6. `lock_screen_not_monitored` (coverage `NotConfigured`)
7. `lock_state_not_reported` (§1b.5)

Other fields:
- `enabled == false` → `{"enabled": false, "armed": false, "watching": false, "reason": null, "state": "disarmed", "count": 0, "threshold": <t>, "remaining_s": null, "state_file": "ok"}`.
- `remaining_s` is non-null only while `ringing` (`RingPhase::Ringing{remaining}`, rounded up).
- The JSON carries no account, no time and no source.

### 1b.8 Push (D6, Q8)

`ActivityNotice` is **unchanged** (F-l). New `pub struct AlarmNotice { pub alarms: u32, pub silent: u32 }`
with a saturating `merge` and `is_empty`.

- `PushRuntime::note_alarm(AlarmNotice)` merges into a pending alarm notice.
- The dispatcher sends one **activity** message (same topic, same 60 s spacing, same subscriptions)
  built from the pending `ActivityNotice` and `AlarmNotice` together.
- New `activity_payload_with(notice, alarm, previews, rp_id)`. The existing
  `activity_payload(notice, previews, rp_id)` stays and equals
  `activity_payload_with(notice, &AlarmNotice::default(), ..)` (test).
- Payload fields `intruder_alarms` and `intruder_alarms_silent` are added (additive,
  `PAYLOAD_VERSION` 1). No JS or Android consumer reads them.
- Detailed sentences come **before** the existing ones:
  - `1` → `Intruder alarm: the PC rang after wrong passwords on its lock screen`;
  - `n` → `{n} intruder alarms on the PC after wrong passwords on its lock screen`;
  - silent `1` → `Intruder alarm triggered, but the PC could not ring`;
  - silent `n` → `{n} intruder alarms triggered, but the PC could not ring`.
- Generic previews: `Update from your PC` / `Open soos for details`, no mention of the alarm (Q8).
- Bound: plaintext ≤ `MAX_PUSH_PLAINTEXT_BYTES` with every counter at `u32::MAX`.
- Sent only when push is active. The regular failed-password alert pushes continue unchanged.

### 1b.9 `soos-gui` switch (F11)

- New module `crates/gui/src/intruder_switch.rs`. `RemoteKeys`, `FeatureSnapshot`,
  `REMOTE_KEY_NAMES` and `RemoteSwitch` are **unchanged**.
- `pub struct IntruderSnapshot { pub feature_on: bool, pub threshold: u8, pub armed: Option<bool> /* None = unreadable */ }`.
- `pub fn probe_intruder(remote_toml: &Path, uid: u32) -> Option<IntruderSnapshot>`:
  - reads `remote.toml` through the existing bounded `read_user_file_bounded`;
  - `intruder_alarm` true gives `feature_on`;
  - threshold invalid or absent → 3;
  - `soos_intruder::read_state(state_path_next_to(..), uid)`;
  - `None` when `remote.toml` is missing or invalid.
- A new variant `FeatureAction::SetIntruderAlarm(bool)` (not privileged) runs off the UI thread
  through the existing `FeatureRunner`: `write_state(.., by: Pc, now)`. It never touches
  `remote.toml`; no GUI path turns `intruder_alarm` on (or off).
- **Root (F11).** When `running_as_root`, the row is shown disabled with the text
  `Run soos-gui as your own user to arm the intruder alarm.` No write happens; root's own state file
  is never created.
- Row `Intruder alarm`, shown when `feature_on`. Subtitles:
  - off: `Rings at full volume after {n} wrong passwords on the lock screen.`;
  - on: `Armed. Disarm it here or from your phone.`;
  - unreadable: `The saved setting could not be read; it is treated as off.`;
  - on with the kill switch: `Armed, but soos is turned off on this PC (/etc/soos/disabled).`;
  - `engine_failed` (R7) is not visible to the GUI, which reads only files and never calls the service; the phone card shows it, and the audit line records it;
  - write failure: `Could not save the setting.`
- Turning the switch off while the alarm rings stops it within one tick. This is the local stop when
  #706 hides the unlock.

### 1b.10 Audit lines (`audit.rs`; fixed text; never an account, a typed text, a volume or a device)

| Function | Level | Text |
|---|---|---|
| `intruder_alarm_armed(source, path)` | INFO | `intruder alarm armed source=pc` or `source=phone path=tailnet\|funnel` (1c) |
| `intruder_alarm_disarmed(source, path, credential)` | INFO | `… source=pc` or `… source=phone path=… credential=…` (1c) |
| `intruder_alarm_triggered()` | WARN | `intruder alarm triggered` |
| `intruder_alarm_ring_started()` / `_ring_failed()` / `_ring_ended()` | INFO / WARN / INFO | fixed |
| `intruder_alarm_preempted_find_ring()` | INFO | fixed |
| `intruder_alarm_state_unreadable()` | WARN | once per transition |
| `intruder_alarm_lock_state_not_reported()` | WARN | rate-gated |
| `intruder_alarm_attempt_dropped()` / `_engine_restarted()` | WARN | rate-gated |
| `intruder_alarm_engine_failed()` | WARN | once (R7) |
| `intruder_alarm_refused(path)` | INFO | rate-gated (1c) |

### 1b.11 Test contract (1b)

Timing rule (F14): every engine and server test uses a **scripted `RingControl` double** (phases
driven by the test) and **paused Tokio time** (`tokio::time::pause`/`advance`). The real `soos-ring`
supervisor with `mock-audio` appears only in test 27 (restore check, bounded real time). No 30 s
sleep anywhere.

`crates/intruder/tests/`:
1. Threshold: 0 and 11 are refused; 1, 3 and 10 are accepted; the default is 3.
2. Fires on the 3rd failure while locked (`Counted 1`, `Counted 2`, `Fired`, `StartRing`).
   Threshold 1 fires on the first.
3. Unlock resets the count; a late attempt with `at_us <= floor` is `BeforeFloor`.
4. `NotLocked`:
   - lock Unknown → ignored without the flag;
   - lock Unlocked → ignored and `lock_state_not_reported()` becomes true;
   - `Lock{true}` clears the flag;
   - `LockReadFailed` keeps Locked.
5. Re-arm: during the ring → `Busy`; after `RingEnded`, a new threshold fires. `RingStartFailed`
   re-arms.
6. Stop causes: disarm, unlock, kill switch and session gone each give the exact `StopCause`.
7. Kill switch in every state (F2):
   - engage while disarmed, `Arm`, 3 failures → all `Ignored(KillSwitch)`, no `StartRing`;
   - release → floor moves; the next 3 failures fire;
   - disarm under the kill switch works.
8. Expiry (Q1, F1), with the monotonic clock only:
   - 2 failures, a `Tick` at +599,999 ms → count 2;
   - a `Tick` at +600,000 → count 0 and `expired`;
   - a failure at exactly +600,000 after the previous one → `Counted 1`;
   - 3 failures spaced 540,000 ms apart → `Fired`;
   - a backward wall clock step does not expire a count; a forward wall clock step of 1 h does not
     either (only `mono_ms` matters);
   - `needs_lock_polling` becomes false after expiry.
9. Clock rule: a backward `now_us` lowers the floor; a forward one changes nothing.
10. `needs_lock_polling` truth table: kill switch false, armed, count or phase.
11. Proptest over any input sequence:
    - `count < threshold` while Watching;
    - at most one `StartRing` between two `RingEnded`/`RingStartFailed`;
    - no `StopRing` while Watching;
    - nothing counts while the kill switch is on;
    - no `StartRing` while disarmed.
12. State file:
    - round-trip;
    - missing → `None`;
    - refused: symlink, FIFO, wrong uid (skip as root), mode 0640, 257 bytes, an unknown field,
      `v: 2`, bad JSON;
    - a write creates mode 0600;
    - a group-writable directory → `UnsafeDir`;
    - no temp file is left after a failed write.
13. Strobe (F4):
    - `STROBE_PERIOD_MS == 760`;
    - **on** at 0, 59, 120, 179, 240, 299, 760, 1000 (= 240 in the second period);
    - **off** at 60, 119, 180, 239, 300, 359, 360, 759.

`crates/remote/tests/intruder_*.rs` (scripted `SessionSource`, scripted `JournalSource`, scripted
`RingControl`, paused time):

14. Config:
    - default off;
    - the two prerequisite errors;
    - threshold integers 0, -1, 11 → `IntruderThreshold`;
    - threshold `2.5`, `"3"`, and `intruder_alarm = "yes"` → `Syntax`;
    - a valid threshold with the feature off is accepted;
    - exit code 78 through the existing harness.
15. End to end:
    - the 3 F-c line triples (the 1a fixture) while the session is locked → exactly one `start` on
      the double with volume 100 and duration 30;
    - no assertion is involved;
    - the audit line `intruder alarm triggered` appears.
16. Class filter:
    - 3 `sudo`, `login` or `other` failures → no start;
    - an untrusted `_EXE` → no start;
    - faillock: 2 wrong passwords plus one `pam_faillock(hyprlock:auth)` lock-out → start.
17. Unlock during the ring → `stop(Unlocked)` within 2 ticks; the owner is cleared.
18. Re-arm: the double reports the end after a 30 s advance; 3 more failures → a second start; 2 → none.
19. Kill switch:
    - present at failure time → no start;
    - appearing mid-ring → `stop(KillSwitch)`;
    - arming through the state file under the kill switch → status `armed: true, watching: false, reason: "kill_switch"`.
20. A GUI-style write of `armed: false` mid-ring → `stop(Stopped)` within 1 tick; status disarmed.
21. Preemption (Q5): a find ring running (owner Find) → abort the watcher, `stop_and_wait`, then a
    start with volume 100 and owner Intruder; audit `preempted`. A find start during the intruder
    ring → `409 already_ringing`.
22. `/api/ring/stop` during the intruder ring → `RingEnded`, still armed; 3 more failures → start.
23. Ring-end race (F10): the double goes `Idle` and back to `Ringing` (owner Find) between two ticks →
    the machine gets `RingEnded` (the owner changed) and never stops the find ring.
24. No `RingRuntime` (F9): the status reason is `ring_unavailable`; a trigger → no panic, the push is
    `silent: 1`, re-arm.
25. Status document:
    - exact key set;
    - every reason in priority order;
    - an unreadable state file → `state_file: "unreadable"` and disarmed;
    - `Sec-Fetch-Site: none` accepted, `cross-site` refused;
    - a lock-screen failure while logind says unlocked → `lock_state_not_reported`.
26. Live sink:
    - with push off, the intruder sink receives live lock-screen attempts;
    - replayed attempts never reach it;
    - with push on, the existing push tests pass **unmodified**.
27. Real supervisor (`soos-ring` `mock-audio`, manual clock): an intruder start and an unlock stop
    restore the previous volume (bounded real time).
28. Push:
    - the detailed sentence order with both notices;
    - generic previews unchanged and never naming the alarm;
    - merge saturates;
    - the `u32::MAX` size bound;
    - `activity_payload(..) == activity_payload_with(.., default, ..)`.
29. Channel overflow: 40 attempts in one burst → no panic, at most one `attempt dropped` line per gate.
30. Engine panic: an injected panic in the engine future → one audit line, restart after 1 s, the
    armed state is kept, `serve` keeps running.
    - (R7) 5 injected panics within 60 s of paused time → no 6th restart, status reason
      `engine_failed`, one `engine failed` line, `serve` still running.
    - 4 panics within 60 s, then a 5th after 61 s → still restarting.

`crates/gui/tests/intruder_switch_tests.rs`:

31. `probe_intruder`:
    - feature key on and off;
    - threshold default and invalid → 3;
    - a malformed state file → `armed: None`.
32. `SetIntruderAlarm(true/false)` writes `by: pc` with mode 0600; `remote.toml` bytes are unchanged
    after either.
33. Root: with `running_as_root`, no write occurs and the action reports the fixed refusal.

Invariants (`tests/invariants/src/intruder_alarm_contract.rs`, module part `ia1b`):
- `soos-intruder`:
  - `lib.rs` starts with `#![forbid(unsafe_code)]`;
  - `[dependencies]` are exactly `serde`, `serde_json`, `thiserror`, `libc`;
  - only `crates/remote` and `crates/gui` depend on it;
  - `Docs/INTRUDER_CRATE.md` exists.
- In `crates/remote/src`:
  - `RingRequest::new(` appears only in `server/ring_handlers.rs` and `intruder.rs`;
  - `intruder.rs` names `ALARM_VOLUME_PERCENT` and `ALARM_DURATION_S`;
  - `intruder.rs` holds no literal `100` or `30` next to `RingRequest`.
- The literal `"remote-intruder-alarm.json"` appears only in `crates/intruder/src`.
- No file under `crates/gui/src` contains `intruder_alarm = true`, and `intruder_switch.rs` never
  opens `remote.toml` for writing.
- The workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md` list `intruder/`.
- The ADR line exists.

Existing contracts migrated in 1b (F5):
- M3. `tests/invariants/src/lib.rs::test_business_crates_forbid_unsafe_code`: add `crates/intruder`,
  so the list goes from **17 to 18**. This is required by AGENTS.md for every business crate. It
  strengthens the test and is additive.
- M4. `tests/invariants/src/remote_companion_contract.rs:638`
  (`test_rmc_s4_remote_is_a_leaf_crate`): the allowed `soos-*` keys of `crates/remote/Cargo.toml`
  become `soos-protocol`, `soos-push-protocol`, `soos-ring`, `soos-intruder`. Justification: the
  ADR of §A, and the same precedent as `soos-ring` (#678). Every forbidden entry and the "no crate
  depends on `soos-remote`" loop are kept.
- No migration is needed for `ActivityNotice`, `RemoteKeys`, `FeatureSnapshot` or `/api/ring`
  (designed around them; F-k, F-l).
- Drift fix: `.agents/skills/dev-workflow/references/project-facts.md` forbid count, 16 → 18.

### 1b.12 Matrix rows (1b)

| Row | Requirement | Tests |
|---|---|---|
| ITA5 | Threshold 1..=10, default 3; config prerequisites exit 78; type errors are `Syntax` | 1, 14 |
| ITA6 | Fires on the threshold-th lock-screen failure while locked; only the lock-screen class; faillock counts | 2, 15, 16 |
| ITA7 | Reset on observed unlock; late attempts ignored; partial count expires at exactly 600 s monotonic | 3, 8, 9 |
| ITA8 | 100 % / 30 s without a passkey, only from `intruder.rs` | 15, invariant |
| ITA9 | Stops on unlock, disarm, kill switch, session gone; volume restored | 6, 17, 19, 20, 27 |
| ITA10 | Re-arm after the end or a failed start; failures during a ring ignored | 5, 18, 22 |
| ITA11 | One ring at a time: preempts find (Q5), find refused during the alarm, owner changes under `start_lock` | 21, 23 |
| ITA12 | Kill switch: arm allowed and inert, visible reason, release moves the floor | 7, 19 |
| ITA13 | State file: 0600, owner, no symlink, bounded; unreadable → disarmed and visible | 12, 25 |
| ITA14 | Status vocabulary and reason priority (including `ring_unavailable`, `lock_state_not_reported`) | 4, 24, 25 |
| ITA15 | Live sink independent of push; replay excluded | 26 |
| ITA16 | Push alarm sentences; generic previews stay generic; size bound | 28 |
| ITA17 | GUI switch writes only the state file; refused as root | 31–33 |
| ITA18 | Crate isolation: forbid unsafe (18), dependency set, consumers | invariant, M3, M4 |
| ITA19 | Strobe seam: on windows [0,60), [120,180), [240,300) of a 760 ms period | 13 |
| ITA20 | Engine robustness: channel bound, panic restart, never ends `serve` | 29, 30 |

### 1b.13 Docs (1b)

- `AI/DECISIONS.md`: the ADR of §A, plus a cross-reference line on ADR 2026-12-03 "Find-My-PC Ring …"
  and on its #739 amendment.
- `Docs/REMOTE_COMPANION.md` (sections named by title, because two sections are numbered `2m`):
  - new section "Intruder alarm (`intruder_alarm`)": what counts, arming, stop, limits, the 10-minute
    expiry, #706, the kill switch, `lock_state_not_reported`;
  - "Failed-password alerts": the lock-screen class now also feeds the alarm;
  - "Push notifications" → "Activity notices": the new sentences;
  - "Find my PC": one ring at a time, preemption, "not a theft deterrent" narrowed;
  - "Configuration (`remote.toml`)": the keys and exit 78;
  - "HTTP surface": the status route;
  - "Residual limitations": T2, T3, #706, the hint race;
  - "Revocation and incident response" → "Lost or stolen PC": arm before you leave.
- `Docs/INTRUDER_CRATE.md` (new).
- The GUI docs page that documents the remote rows.
- The workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md`; project-facts.
- `AI/VERIFICATION_MATRIX.md` (ITA5–ITA20); `AI/BACKLOG.md`; walkthrough.
- Commented template lines in the `install_remote.sh` `remote.toml` template and in
  `scripts/setup.sh`. Setup never writes `intruder_alarm = true`.

---

## Part 1c — Phone arm and disarm, the card, and the 1b review follow-ups (revision 4)

Base: `main` with 1a (#744) and 1b (#745) merged (walkthroughs 315 and 316). Branch
`feat/intruder-alarm-phone`. Everything below is checked against the code that 1b shipped.

### 1c.1 Scope

| File | Change |
|---|---|
| `crates/remote/src/intruder.rs` | the serialized phone API (§1c.2), the transition lock, the trigger fix F-2 (§1c.6), the deletion audit F-3 |
| `crates/remote/src/server/intruder_handlers.rs` | the arm, disarm-options and disarm handlers (the status handler is already there) |
| `crates/remote/src/server.rs` | dispatch lines only, plus one `AuditGate` for `intruder_alarm_refused` |
| `crates/remote/src/routes.rs` | `Route::{IntruderArm, IntruderDisarmOptions, IntruderDisarm}`, the three path constants (they live here next to `RING_*_PATH` and `LOST_MODE_*`; `INTRUDER_PATH` stays in `lib.rs` where 1b put it), `post_route`, `accepts_body` (§1c.4), `check_intruder_arm_csrf` |
| `crates/remote/src/lib.rs` | `ACTION_INTRUDER_ARM = "intruder-arm"`, `ACTION_INTRUDER_DISARM_OPTIONS = "intruder-disarm-options"`, `ACTION_INTRUDER_DISARM = "intruder-disarm"` (next to the ring actions), `MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES = MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS`, `INTRUDER_ROUTE_LOCK_WAIT_MS = 11_000` (R4b-2) |
| `crates/remote/src/challenge.rs` | `ChallengePurpose::IntruderDisarm`, three explicit `pool_of` arms, an explicit cap arm, the store-size doc formula (§1c.3) |
| `crates/remote/src/audit.rs` | the attributed phone lines, the refusal line, the `source=file` line (§1c.5) |
| `crates/remote/assets/{index.html, app.js, style.css}` | the card (§1c.7) |
| `scripts/setup.sh` | F-1 (§1c.6) |
| `tests/invariants/src/setup_deps_contract.rs`, `tests/fixtures/setup/` | F-1 tests and fixtures (additive) |
| `crates/remote/tests/common/intruder.rs` | the opt-in `refuse_while_busy` flag of the ring double (F-2; the default keeps every 1b test unchanged) |

Path constants (`routes.rs`):
- `INTRUDER_ARM_PATH = "/api/intruder-alarm/arm"`
- `INTRUDER_DISARM_OPTIONS_PATH = "/api/auth/intruder-alarm/disarm/options"`
- `INTRUDER_DISARM_PATH = "/api/intruder-alarm/disarm"`

### 1c.2 The serialized phone API of `IntruderRuntime` (route/engine race)

Problem: 1b made the state file authoritative. Each tick reads it and steps `Arm`/`Disarm`, and it
audits when `armed()` flips. If a route wrote the file and then stepped the machine, a tick in
between would see the change first. It would audit a line without a credential, stop the ring, and
the route would answer `already_disarmed` without `stopped`.

Rule: one async **transition lock** serializes every state change.
- New field `transition: tokio::sync::Mutex<()>` in `IntruderRuntime`.
- `on_tick` and `on_attempt` hold it for their whole body (read, step, apply, trigger,
  `detect_ring_end`).
- The phone API holds it across read, decide, write, step and apply.
- Lock order is always `transition` → `ring.start_lock()`, never the reverse.
- Since the route's write and step happen under the lock, the next tick finds file and machine in
  agreement. **The engine therefore never audits a transition made by a route.**

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PhoneArmOutcome {
    Armed,
    AlreadyArmed,
    Disarmed { stopped: bool, restored: bool },
    AlreadyDisarmed,
    /// write_state failed; machine and file unchanged.
    NotSaved,
    /// No state path, or the transition lock was not obtained within INTRUDER_ROUTE_LOCK_WAIT_MS.
    Unavailable,
}

impl IntruderRuntime {
    /// Serialized with the engine; `now_us` from the server clock.
    pub(crate) async fn set_armed_from_phone(&self, armed: bool, now_us: u64) -> PhoneArmOutcome;
}
```

Steps:
1. `timeout(INTRUDER_ROUTE_LOCK_WAIT_MS, transition.lock())`, with `INTRUDER_ROUTE_LOCK_WAIT_MS` =
   11 000 ms. On timeout → `Unavailable`.
   - The engine holds the lock for at most: one logind read (about 1.5 s), plus a `stop_and_wait`
     (≤ `STOP_DEADLINE_MS` = 2.5 s), plus one real ring start (bounded at
     `START_DEADLINE_MS + STOP_DEADLINE_MS + 500`, up to about 6 s, `supervisor.rs:981`). That is
     about 10 s, so 11 s covers the worst case.
   - A phone **disarm** that still times out has already consumed its passkey assertion. It answers
     `503 unavailable`, and nothing changes: the alarm stays armed (fail-safe). The owner retries
     with a new assertion. This is documented in the card feedback for `unavailable` and in the
     REMOTE_COMPANION section "Intruder alarm".
2. No `state_path` → `Unavailable`.
3. Re-read the state file **under the lock** (R4b-4), the same `read_armed` as the tick, before
   deciding. A change made by the GUI or by hand since the last tick is stepped first: `Arm` or
   `Disarm` with its usual engine audit line `source=pc|phone|file`. Then decide from the machine
   **before** the write.
   - Asking to arm while `machine.armed()` → `AlreadyArmed`, nothing written.
   - Asking to disarm while not armed → `AlreadyDisarmed`, nothing written. An unreadable file stays
     unreadable; the card already shows it, and an arm repairs it.
4. `write_state(path, uid, armed, ArmSource::Phone, now_ms)` in `tokio::task::spawn_blocking`.
   It is blocking (fsync, directory checks). `Err`, or a join error → `NotSaved`, and the machine is
   not stepped.
5. Step `Arm { now_us, mono_ms }` or `Disarm`. The kill switch is already tracked in the machine, so
   an arm under the kill switch is inert (Q7).
6. Apply the actions. For `StopRing(Disarmed)` the phone path **waits**:
   - under `start_lock`, if `owner == Intruder` and the phase is not `Idle`, run
     `stop_and_wait(control)` on the blocking pool (bounded by `STOP_DEADLINE_MS`; its `bool` is
     `restored`), then `clear_owner_if(Intruder)`;
   - feed `RingEnded` as `detect_ring_end` would;
   - `stopped = true` iff a stop was asked;
   - `restored = true` when nothing was stopped.
7. The audit line comes from the route (§1c.5), not from the engine.

The engine's own `apply` keeps the non-waiting `stop_owned` (1b behaviour unchanged).

### 1c.3 Challenge purpose and pools

`ChallengePurpose::IntruderDisarm`: "Disarming of the intruder alarm (GitHub #743); its own pools,
never an unlock." `pool_of` gets explicit arms, mirroring `Ring`:
- `(Tailnet, IntruderDisarm, Tailnet(caller))` → `Pool::Caller`: added to the existing
  `Unlock | CameraView | Ring | LostMode` arm;
- `(Tailnet, IntruderDisarm, None)` → `Pool::Authenticated`;
- `(Funnel, IntruderDisarm, WebSession(hash))` → `Pool::PerSession`: added to the
  `Unlock | Ring` arm.

In `issue()`, the per-session total is matched explicitly:

```rust
let total = match purpose {
    ChallengePurpose::Ring => MAX_PENDING_FUNNEL_RING_CHALLENGES,
    ChallengePurpose::IntruderDisarm => MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES,
    _ => MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES,
};
```

The store-size doc comment (`challenge.rs:140`) becomes:
`8 × MAX_PENDING_CHALLENGES + 5 × MAX_PENDING_TAILNET_CHALLENGES + 3 × MAX_PENDING_CHALLENGES ×
MAX_WEB_SESSIONS + MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES`, with "intruder disarm" added to each
pool list.

### 1c.4 Routes

HTTP-layer facts (1b code):
- A body on a route outside `accepts_body` is refused **before routing**: `413`, or `400` when
  `Transfer-Encoding` is present (`http.rs:200`, `body_refusal_status`).
- `post_route` gives `405` with `Allow: POST` for other methods.
- Funnel callers without a session get `403 login_required` before routing, except on public routes.
  None of the new routes is public.

`accepts_body` gains `INTRUDER_DISARM_PATH` (POST only): nine routes become **ten**, and its doc
comment is updated. The arm and options routes stay out of it. `post_route` gains the three paths.

**`POST /api/intruder-alarm/arm`** (no passkey; D5, Q7):
1. `check_intruder_arm_csrf(head, normalized_host, ACTION_INTRUDER_ARM)`: a pure public helper that
   mirrors `check_ring_csrf` (action header required; Origin optional, same host when present). The
   caller is already authenticated.
2. `config.intruder.enabled`, else `403 intruder_alarm_disabled`.
3. Runtime present, else `503 unavailable`.
4. `set_armed_from_phone(true, now)`:
   - `Armed` → `200 armed`;
   - `AlreadyArmed` → `200 already_armed`;
   - `NotSaved` → `503 state_not_saved`;
   - `Unavailable` → `503 unavailable`.

The kill switch is not a refusal. A body is impossible here (it gets `413` from the HTTP layer).

**`POST /api/auth/intruder-alarm/disarm/options`**:
1. `check_auth_csrf` (Origin required, `ACTION_INTRUDER_DISARM_OPTIONS`)
2. enabled (`403 intruder_alarm_disabled`)
3. runtime present (`503 unavailable`)
4. `rp_host_gate`
5. `issue_options(unlock_key, class, IntruderDisarm, unlock_binding, Registered)`

There is no kill-switch refusal.

**`POST /api/intruder-alarm/disarm`**. Gate order, mirroring `ring_start` (`ring_handlers.rs`):
1. CSRF (Origin required, `ACTION_INTRUDER_DISARM`)
2. enabled
3. runtime present (`503 unavailable`, nothing consumed)
4. `rp_id` set (`403 passkeys_not_configured`)
5. body present (`403 passkey_required`)
6. `rp_host_gate`
7. `locked_out(unlock_key)` → `429 rate_limited` (+ refused audit)
8. `read_request_body`: a refusal counted by the HTTP helper records a failure, as on the ring path
9. strict decode `{ "assertion": AssertionBody }` (`deny_unknown_fields`); malformed JSON or an
   undecodable assertion → `shared.fail(key)` and `400 bad_request` (**counted**, like the ring:
   `ring_handlers.rs:203-229`)
10. `check_assertion(.., IntruderDisarm, ..)` with user verification; `Rejected` → `record_failure`
    and `403 passkey_rejected`; a store error → `store_error_response`
11. `persist_counter`
12. `set_armed_from_phone(false, now)`

Answers:
- `200 disarmed`;
- `200 {"result":"disarmed","stopped":true}` when a ring was stopped, with `"restored": false` added
  when `stop_and_wait` did not see the previous volume back;
- `200 already_disarmed` (the assertion is consumed);
- `503 state_not_saved` and `503 unavailable` (the assertion is consumed, nothing changed; a retry
  needs a new assertion).

Steps 1–7 consume nothing and count nothing. Steps 8–10 count a failure where stated. The kill switch
never refuses a disarm.

### 1c.5 Audit lines (attributed through `emit_attributed` / `emit_path`)

| Function | Fields | Text | Emitted by |
|---|---|---|---|
| `intruder_alarm_armed_by_phone(path)` | `PATH_ONLY` | `intruder alarm armed source=phone path=tailnet\|funnel` | arm route on `Armed` |
| `intruder_alarm_disarmed_by_phone(path, credential_hash)` | `ATTRIBUTED` | `intruder alarm disarmed source=phone path=… credential=<8 hex>` | disarm route on `Disarmed` |
| `intruder_alarm_disarm_refused(path)` | `PATH_ONLY`, WARN | `intruder alarm disarm refused path=…` | disarm route on 429, a counted malformed body or assertion, and `passkey_rejected`. Rate-gated by a new `AuditGate` (`INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS`). This is the `intruder_alarm_refused` of §1b.10, renamed; nothing else emits it. |
| `intruder_alarm_disarmed_by_file()` | none, INFO | `intruder alarm disarmed source=file` | engine, F-3 (§1c.6) |

- No line for `already_*`, `NotSaved`, CSRF, disabled or `unavailable`.
- The existing field-less `intruder alarm armed|disarmed source=pc|phone` lines stay. The engine
  emits them when it sees a file change it did not make (the GUI, or a file written by hand with
  `"by":"phone"`).
- The `credential` field is the 8-hex fingerprint, like the ring and lost-mode lines. There is never
  an account or a path.

### 1c.6 Follow-ups from the 1b candid review (revised)

**F-1. `scripts/setup.sh` carries the alarm keys without breaking the start.**
- `CARRIED_KEYS` gains `intruder_alarm` and `intruder_alarm_threshold`, after the existing ones.
- Strict grammar: `intruder_alarm` is `true` or `false`; `intruder_alarm_threshold` is `[1-9]` or
  `10`. A value outside the grammar is dropped with the existing "not carried over" note.
- Prerequisite rule (new, F2 of the evaluation): at render time, `intruder_alarm = true` is written
  only when `FEATURE_VALUE[ring]` and `FEATURE_VALUE[password_alerts]` both resolve to `true`.
  Otherwise setup writes `intruder_alarm = false`. Only when the carried value was `true` (R4b-5)
  does the plan gain the line `intruder_alarm: off (needs ring and password_alerts)`, in the
  existing "needs …" style of `FEATURE_PREREQS` notes. A carried `false` is written silently.
- The threshold is carried as is: it is valid with the feature off.
- Setup never adds either key and never turns the alarm on. Setup's own template gets the two
  commented keys.
- Tests (additive; SRD6 and the fixture list at `setup_deps_contract.rs:3210` gain entries only):
  - SRD-IA1: a user file with `ring = true`, `password_alerts = true`, `intruder_alarm = true`,
    `intruder_alarm_threshold = 4` renders byte-equal to the new fixture
    `tests/fixtures/setup/remote_carried_intruder.toml`.
  - SRD-IA2: the same file run with `--ring off` → `intruder_alarm = false`, the plan note present,
    byte-equal to `remote_carried_intruder_off.toml`.
  - SRD-IA3: `--password-alerts off` → the same off render and note.
  - SRD-IA2 and SRD-IA3 also run with a carried `intruder_alarm = false`: the same render, and the
    note is **absent** (R4b-5).
  - SRD-IA4: `intruder_alarm = "yes"` and `intruder_alarm_threshold = 11` → dropped with the
    "not carried over" note; absent stays absent.
  - `crates/remote/tests/setup_render_tests.rs` gains `test_srd_ia_carried_renders_parse`: both
    fixtures pass `parse_config`. The first gives `intruder.enabled` and threshold 4; the second
    gives `intruder.enabled == false`, so no exit 78.
  - The setup invariants need `/bin/bash` and run in CI (absent on the owner's NixOS host).

**F-2. Our own alarm ring still stopping never yields a false "could not ring".** Machine facts:
after a fire, `count = 0` and the phase is `Triggered`. `RingEnded` re-arms only from `Ringing`. So
a trigger must always end in `RingStarted` or `RingStartFailed`, **never skipped** (a skip would
leave the machine `Triggered`, ignoring every failure). New trigger logic under `start_lock`,
replacing `ours_still_playing`:
- `busy = control.phase() != Idle`.
- When busy, whatever the owner:
  - if `owner == Find`: `abort_watcher()` and audit `preempted find ring` after the wait;
  - `stop_and_wait(control)` on the blocking pool (≤ `STOP_DEADLINE_MS`; the same call as the find
    pre-emption; for our own `Stopping` ring it only waits);
  - then, when `owner` is `Some(o)`, `clear_owner_if(o)` (`clear_owner_if` takes a `RingOwner`,
    `ring.rs:105`; R4b-3).
- Then the kill switch check, then `set_owner(Intruder)` and `start`.
- `Ok` → `RingStarted`.
- `Err` → `clear_owner_if(Intruder)` and `start_failed` (audit and silent push). This is now only
  reached when the ring is genuinely unavailable, or when our old ring did not stop within 2.5 s
  (truthful: the new alarm could not start).

Test double: `AlarmControl` gains `refuse_while_busy: AtomicBool` (default `false`, so every 1b test
is unchanged). When set, `start` returns `Err(RingError::Busy)` while the phase is not `Idle`, like
the real supervisor (`supervisor.rs:969`).

Engine test (paused Tokio time does not move the blocking-pool wait, so a helper thread flips the
phase in real time, bounded):
- threshold 1, armed, locked, `refuse_while_busy`, and **`idle_on_stop = false`** (R4b-3).
  Otherwise the double's `stop` sets `Idle` at once and the wait is never exercised;
- the double holds `Stopping` with owner `Intruder`;
- a helper thread sets `Idle` after 50 ms real time;
- one lock-screen failure.

Assert:
- a second `start` with volume 100;
- the machine reaches `Ringing`;
- no `intruder alarm ring failed` line;
- no silent push count.

Variant: the phase never goes `Idle`. After `STOP_DEADLINE_MS` (2.5 s real time, the one bounded
real-time test), assert the start fails, one `ring failed` line, a silent push, and the machine back
to `Watching` (it is never stuck `Triggered`).

**F-3. Disarm by deletion or corruption of the state file is audited.**
- In `on_tick`, when the machine flips from armed to disarmed and the file gave no state (missing
  **or** unreadable), the engine emits `intruder alarm disarmed source=file` exactly once for that
  transition.
- An unreadable file also emits the existing `intruder alarm state unreadable` WARN, once per
  transition. A readable file keeps its `source=pc|phone` line.
- Tests:
  - delete the file while armed and count exactly one `disarmed source=file` line over five ticks;
  - corrupt it while armed and count one `state unreadable` line plus one `disarmed source=file`
    line;
  - re-creating the file `armed: true` gives one `armed source=…` line.

**F-4. Status route refusals.** These hold by code today (`server.rs:1697` `403 login_required`,
`routes.rs:247` `405`). Its two tests are **regression tests** and may pass at once.

The suggestion to move the GUI state read into the background snapshot stays out of 1c (bounded,
non-blocking read; recorded as a possible later change).

### 1c.7 Phone card (fixed English strings; class-only, no `innerHTML`)

- `<section class="card intruder" hidden aria-live="polite">`, after the "Find my PC" section.
- **No new element `id`**: `test_rmc_s50` pins the 29 ids of the page. Like the ring card
  (`app.js:269`), every node is found with `intruderSection.querySelector(".intruder-…")`: classes
  `intruder-state`, `intruder-reason`, `intruder-banner`, `intruder-arm`, `intruder-disarm`,
  `intruder-stop`, `intruder-feedback`, `hint`.
- Shown iff the status has `enabled: true`.
- `PASSKEY_PROMPTS` gains the key `intruderDisarm: "Disarm the intruder alarm. " + PASSKEY_PROMPT_TEXT`.

| Element | Text |
|---|---|
| Title | `Intruder alarm` |
| disarmed | `Off. Arm it before you leave the PC.` |
| armed, watching | `Armed: after {threshold} wrong passwords on the lock screen, the PC rings at full volume for 30 seconds.`; with threshold 1: `Armed: after 1 wrong password on the lock screen, the PC rings at full volume for 30 seconds.` |
| count > 0 | appended ` Wrong passwords so far: {count}.` |
| armed, not watching | `Armed, but the PC cannot count lock-screen passwords right now.` plus the reason line below |
| `kill_switch` | `soos is turned off on the PC (/etc/soos/disabled); the alarm stays silent until it is turned back on.` |
| `ring_unavailable` | `The PC cannot play sound right now.` |
| `alerts_unavailable` | `Failed-password alerts are not working on the PC.` |
| `alerts_starting` | `The PC is still reading its journal.` |
| `lock_screen_not_monitored` | `The lock screen is not monitored (lock_screen_programs in remote.toml).` |
| `lock_state_not_reported` | `The lock screen does not tell the system it is locked, so its passwords are not counted.` |
| `engine_failed` | `The alarm stopped working on the PC; restart soos-remote.` |
| triggered / ringing | `The intruder alarm is starting…` / `The intruder alarm is ringing ({remaining_s} s left).` |
| `state_file: unreadable` | `The saved alarm setting on the PC could not be read; it is treated as off. Arm it again.` |
| Buttons | `Arm the alarm`; `Disarm the alarm`; `Stop the alarm` (only while triggered or ringing) |
| Arm/disarm feedback | `armed` → `Armed.`; `already_armed` → `Already armed.`; `disarmed` → `Disarmed.`; `disarmed` + `stopped` → `Disarmed, and the alarm stopped.`; + `restored: false` → `Disarmed. The alarm stopped, but the previous volume could not be restored yet.`; `already_disarmed` → `Already off.`; `state_not_saved` → `The PC could not save the setting; nothing changed.`; `unavailable` → `The alarm is not available on the PC right now; nothing changed, try again.`; `intruder_alarm_disabled` → `The intruder alarm is off on the PC (intruder_alarm in remote.toml).`; passkey, lockout and `forbidden` results reuse `PASSKEY_ERROR_TEXTS` and the existing rate-limit text; anything else → `The request was refused` |
| Stop feedback (`POST /api/ring/stop`, action `ring-stop`) | `stopped` → `The alarm stopped. It stays armed.`; `restored: false` → the existing `RING_RESTORE_FAILED_TEXT`; `not_ringing` → `The alarm is not ringing.`; a non-200 → `ringReason(result)` |
| Hint | `Only the lock screen counts, not sudo or the login screen. A closed lid, a suspended or switched-off PC cannot ring.` |

Polling: on load and on visibility change; every `RING_POLL_MS` while triggered or ringing.

### 1c.8 Test contract (1c)

Timing rule as in 1b: paused Tokio time and the scripted ring double, except the bounded real-time
F-2 variant.

34. Arm:
    - CSRF: missing or other action → 403; `Sec-Fetch-Site: cross-site` → 403; foreign Origin →
      403; no Origin → ok;
    - disabled → `403 intruder_alarm_disabled`;
    - no runtime → `503 unavailable`;
    - **a body → `413`, and `400` with `Transfer-Encoding`** (HTTP layer, before routing);
    - `GET` → `405` with `Allow: POST`;
    - under the kill switch → `200 armed`, then the status reason `kill_switch` (Q7);
    - write failure → `503 state_not_saved` and still disarmed. Two variants: (a) a **group-writable
      directory** (`UnsafeDir`; works as root), (b) a read-only directory (skipped when running as
      root);
    - `already_armed`;
    - a Funnel session works;
    - exactly one `armed source=phone path=…` line and **no** field-less engine line after the next
      tick.
35. Disarm:
    - Origin required;
    - no body → `passkey_required`;
    - no runtime → `503 unavailable` with nothing counted;
    - malformed JSON or an unknown field → `400 bad_request`, counted;
    - a `Login`, `Unlock`, `CameraView`, `Ring` or `LostMode` challenge → `passkey_rejected`,
      counted;
    - user verification missing → rejected;
    - success → `disarmed`, with exactly one attributed `disarmed source=phone path=… credential=…`
      line and no engine line after the next tick;
    - while ringing → `stopped: true`, the double's stop is observed **before** the answer, and the
      machine is `Watching` and disarmed;
    - a double that never goes `Idle` → `restored: false`;
    - `already_disarmed`;
    - under the kill switch it works;
    - the 6th failure → `429` (shared with unlock) and one rate-gated `disarm refused` line;
    - an `IntruderDisarm` challenge cannot unlock, ring, view the camera or arm lost mode;
    - write failure (both variants of test 34) → `503 state_not_saved`, still armed.
36. Challenge pools:
    - bounds and bindings identical to `Ring` (table-driven over the three `pool_of` arms);
    - **independence**: a full `Ring`, `Unlock` or `LostMode` pool (tailnet caller and Funnel
      session) leaves `IntruderDisarm` issuable, and a full `IntruderDisarm` pool leaves each of them
      issuable;
    - invariant: `challenge.rs` contains
      `ChallengePurpose::IntruderDisarm => MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES`.
37. Race. The seam holds a tick inside a **blocking-pool wait** (R4b-1); it never blocks the
    synchronous probe hook or an async gate under paused time.
    - The test makes the tick trigger while the double holds an intruder `Ringing` phase with
      `idle_on_stop = false` and `refuse_while_busy`. The tick sits in `stop_and_wait` on the
      blocking pool, holding the transition lock.
    - A disarm route started meanwhile waits on the lock.
    - A helper thread sets `Idle` after 100 ms real time.
    - Assert: the route completes after the tick, exactly one transition per actor, the route's
      attributed line and no extra engine line, and the route answer reflects the state it found
      under the lock.
    - Disarm variant: a GUI-style write of `armed: false` placed before the route's lock → the
      route's re-read (R4b-4) steps `Disarm` with the engine line `source=pc`, then answers
      `already_disarmed`.
    - an arm route during a trigger waits for the transition lock and answers `already_armed`.
38. Card (static invariant on `app.js` and `index.html`):
    - every intruder string is in the fixed tables;
    - no `innerHTML`;
    - no new `id` (the `test_rmc_s50` set unchanged);
    - `PASSKEY_PROMPTS.intruderDisarm` exists;
    - the stop calls `/api/ring/stop` with `ring-stop`;
    - the singular text for threshold 1 exists.
39. F-2 tests and F-3 tests (§1c.6); F-4 regression tests (two status tests).
40. F-1: SRD-IA1 to SRD-IA4 and `test_srd_ia_carried_renders_parse`.

Invariants (`ia1c`):
- `IntruderDisarm` is checked in `intruder_handlers.rs`;
- the arm handler contains no `check_assertion` and no kill-switch refusal;
- `write_state(` appears in `intruder.rs` only inside `spawn_blocking`;
- `accepts_body` lists `INTRUDER_DISARM_PATH` and not `INTRUDER_ARM_PATH`.

Existing contracts touched (all additive, no weakening):
- `ring_routes_tests.rs:118` keeps "existing body routes unchanged";
- the `accepts_body` doc comment goes from nine to ten routes;
- the 1b ring double gains an opt-in flag (default off);
- `setup_deps_contract.rs:3210` gains the two fixture names.

### 1c.9 Matrix rows

| Row | Requirement | Tests |
|---|---|---|
| ITA21 | Phone arm: signed-in caller, CSRF, no passkey, allowed under the kill switch, `413` on a body, attributed audit | 34, 37 |
| ITA22 | Phone disarm: fresh UV passkey, own purpose and independent pools, shared lockout, counted malformed bodies, waits for the stop | 35, 36, 37 |
| ITA23 | Card: fixed strings, class-only, prompt key, stop through ring stop | 38 |
| ITA24 | Setup carries the alarm keys; `intruder_alarm = true` only with ring and password alerts; the render parses | 40 |
| ITA25 | No skipped trigger: our own stopping ring is waited for; disarm by deletion or corruption audited | 39 |
| ITA14 (addition) | Status refusals over Funnel (`403`) and on `POST` (`405`) | 39 (F-4) |

### 1c.10 Docs (1c)

- `Docs/REMOTE_COMPANION.md`:
  - "Intruder alarm": the phone part, the `source=file` line, the setup prerequisite rule;
  - "HTTP surface": the three routes, `413` on the arm route;
  - "Page design (soos brand)": the card;
  - "Configuration (`remote.toml`)": setup carrying the keys.
- `AI/DECISIONS.md`, ADR 2026-12-10 "Intruder Alarm …":
  - "matrix ITA1–ITA23" → "ITA1–ITA25";
  - "part 1b on `feat/intruder-alarm-engine`, part 1c pending" → "part 1b merged in #745, part 1c
    on `feat/intruder-alarm-phone`";
  - the residual "same-uid deletion of the state file (silent disarm …)" becomes "same-uid deletion
    or corruption of the state file disarms; it is audited as `intruder alarm disarmed source=file`
    (same trust class as `remote.toml`)";
  - add: the phone audit lines are attributed (`path`, `credential`).
- `AI/VERIFICATION_MATRIX.md` (ITA21–ITA25, ITA14); walkthrough 317.

### Revision 4 (1c): resolution of the plan evaluation of 2026-12-11

| Finding | Resolution |
|---|---|
| F1 (F-2 not implementable) | §1c.6 F-2: never skipped; wait for our stopping ring with `stop_and_wait` under `start_lock`, then start; the double gets the opt-in `refuse_while_busy`; tests assert the second start, and the never-idle variant asserts a truthful failure and `Watching` |
| F2 (F-1 carried past prerequisites) | §1c.6 F-1: `true` only when ring and password alerts resolve true, otherwise `false` with the plan note; SRD-IA1–4; `test_srd_ia_carried_renders_parse` |
| F3 (route/engine race, audit) | §1c.2 transition lock and `set_armed_from_phone`; `write_state` on the blocking pool; §1c.5 attributed lines via `emit_path`/`emit_attributed`; `intruder_alarm_refused` placed as `intruder_alarm_disarm_refused` (disarm only); test 37 |
| F4 (body handling) | §1c.4: arm stays out of `accepts_body` (`413`, `400` with `Transfer-Encoding`); disarm added (ten routes); `post_route` and `Allow` expectations; test 34 |
| F5 (F-3 audit text) | §1c.6 F-3: `intruder alarm disarmed source=file` for missing or unreadable, once per transition; ADR residual updated (§1c.10) |
| F6 (pool tests) | §1c.3 explicit `pool_of` and cap arms, store-size formula; test 36 independence and invariant; `Login` added to the wrong purposes (test 35) |
| F7 (disarm gaps) | §1c.4: `503 unavailable` before consuming anything; malformed body or assertion counted; the disarm waits (`stop_and_wait`, `restored`) |
| F8 (card conventions) | §1c.7: no new id, class-only; stop texts; `PASSKEY_PROMPTS.intruderDisarm`; singular for threshold 1 |
| F9 (scope and docs) | §1c.1 path constants in `routes.rs`; `intruder.rs`, `setup.sh`, `setup_deps_contract.rs` in scope; §1c.10 ADR updates (ITA range, branch, residual) |
| F10 (root-sensitive test) | Test 34 and 35 write failures also via a group-writable directory (`UnsafeDir`) |
| F11 (F-4) | Already holds by code; regression tests only (§1c.6 F-4) |

### Revision 4b (1c): minor findings of the approval of revision 4

| Finding | Resolution |
|---|---|
| R4b-1 test 37 seam | The tick is held inside a blocking-pool `stop_and_wait` (double with `idle_on_stop = false`, released by a helper thread), never by blocking the synchronous probe or an async gate under paused time (§1c.8 test 37) |
| R4b-2 route lock wait | `INTRUDER_ROUTE_LOCK_WAIT_MS` = 11 000 (logind about 1.5 s + `stop_and_wait` 2.5 s + real start up to about 6 s); a phone disarm that still times out answers `503 unavailable` after its passkey was consumed, alarm still armed (fail-safe, documented) (§1c.2 step 1) |
| R4b-3 F-2 tests and owner type | The F-2 tests set `idle_on_stop = false`; `clear_owner_if` takes a `RingOwner` (`clear_owner_if(o)` for `Some(o)`) (§1c.6 F-2) |
| R4b-4 stale decision | `set_armed_from_phone` re-reads the state file under the lock and steps any outside change before deciding (§1c.2 step 3; test 37 variant) |
| R4b-5 setup note | The note prints only when a carried `true` is turned off; asserted present and absent in SRD-IA2 and SRD-IA3 (§1c.6 F-1) |


---

## Part 2 — Screen vignette (PR 2 of #743)

Base: `main` at `42cb8d8` (parts 1a, 1b and 1c merged). Branch `feat/intruder-vignette`.

Scope decided by the coordinator (2026-12-11), kept small so that the owner gets the vignette on his
own locker first:
1. `soos-remote` writes a runtime **alarm signal file** while the intruder alarm rings.
2. The `AlarmLight` seam, only as far as this one file light needs it.
3. A documented QML snippet for a quickshell locker, with an invariant that ties its timing to
   `soos_intruder::strobe`.

Out of scope, recorded as follow-ups (§2.9): the `soos-lockstatus` `alarm` field, `soos-lock-widget`,
the hyprlock approximation, and the PR 3 RGB adapter.

### 2.1 Facts established by reading the code and the owner's host

- **F2-a. Engine start and end points** (`crates/remote/src/intruder.rs`):
  - the ring starts in `trigger` (`Ok` leads to `Input::RingStarted`, under `start_lock`);
  - it ends through one of:
    - `detect_ring_end` (timeout or `/api/ring/stop`, on the next tick, at most 1 s later);
    - `stop_owned` (unlock, disarm by file, kill switch, session gone);
    - `stop_and_wait_owned` (phone disarm, §1c.2);
    - `run_engine`'s final `stop_owned(Shutdown)`;
    - `supervise`'s `engine_failed` path;
    - `start_failed` (never rang).
  - Every state change already runs under the transition lock (§1c.2): `on_tick`, `on_attempt`,
    `set_armed_from_phone`. That lock is the natural single place to keep the signal file in step.
- **F2-b. Strobe constants** (`crates/intruder/src/lib.rs:43-51`): `STROBE_FLASH_ON_MS` 60,
  `STROBE_FLASH_OFF_MS` 60, `STROBE_FLASHES_PER_BURST` 3, `STROBE_BURST_PAUSE_MS` 400,
  `STROBE_PERIOD_MS` 760. The pure function is `strobe::strobe_on`.
- **F2-c. Runtime directory.** `main.rs::ring_runtime_dir(uid)` already validates
  `$XDG_RUNTIME_DIR`: absolute, a directory, owned by the uid, mode `& 0o077 == 0`. The ring restore
  file `soos-ring-restore.json` lives there.
- **F2-d. QML has no monotonic clock.** QML and JavaScript only see `Date.now()`, which is wall time.
  A `started_monotonic_ms` written by Rust (CLOCK_MONOTONIC) could not be compared by the locker.
  The file therefore carries **wall-clock** times (§2.2).
- **F2-e. The owner's locker** (`/etc/nixos/home.nix`):
  - `monoLockQml` (line 383) is the `shell.qml` of the `mono-lock-scene` derivation (line 1687, `cp
    ${monoLockQml} $out/shell.qml`), run by `monoLockDaemon` (line 1700) as the user unit
    `mono-lock.service` with the user's environment (so `XDG_RUNTIME_DIR` is set).
  - In it, `ShellRoot { id: root … }` holds `property bool active` (true while locked, line ~617),
    `readonly property bool preview`, Timers and Processes.
  - `WlSessionLock { id: lock; WlSessionLockSurface { id: surf; color: "black"; Face { anchors.fill:
    parent … } } }` is at line ~683.
  - The `Face` component takes keyboard focus (`focus: true`, `Keys.onPressed: event =>
    root.key(event)`, `forceActiveFocus()`), so the password is typed through `Face`. No pointer
    input is needed.
  - The preview window (`LazyLoader { active: root.preview; FloatingWindow { … Face { … } } }`) uses
    the same `Face`.
  - The QML lives inside a Nix indented string (`'' … ''`). In there, `${` and `''` are special, so
    the snippet must contain neither (invariant, §2.7).
- **F2-f. Atomic writes.** `soos-intruder::state_file::write_state` already implements the temp file
  with `O_EXCL | O_NOFOLLOW | 0600`, the rename and the directory check. The signal file reuses that
  helper code inside the same crate. A runtime file on tmpfs needs no fsync.

### 2.2 The alarm signal file

Path: `$XDG_RUNTIME_DIR/soos-intruder-alarm.json`. New constant `ALARM_SIGNAL_FILE_NAME`.

Shape (justified change from the Part S draft: wall clock instead of a monotonic start, F2-d; an
explicit expiry so that every reader applies one simple rule):

```json
{"v":1,"ringing":true,"started_unix_ms":1765450000000,"until_unix_ms":1765450035000}
```

- `ringing: false` is written as `{"v":1,"ringing":false,"started_unix_ms":0,"until_unix_ms":0}`.
- Only `soos-remote` writes it, and only the intruder alarm sets `ringing: true`. A find-my-PC ring
  never does.
- `until_unix_ms = started_unix_ms + ALARM_SIGNAL_TTL_MS`, with
  `ALARM_SIGNAL_TTL_MS = ALARM_DURATION_S * 1000 + 5000` = **35 000** (const-asserted). A writer
  that crashed, was SIGKILLed, or whose machine lost power never leaves a vignette for longer than
  35 s of wall time.

**Reader rule** (one rule for every reader: the QML snippet, and later `soos-lockstatus` and
`soos-lock-widget`). The signal is **live** iff all of these hold:
- `v == 1` and `ringing == true`;
- both times are numbers;
- `started_unix_ms - ALARM_SIGNAL_SKEW_MS <= now < until_unix_ms`, with `ALARM_SIGNAL_SKEW_MS = 1000`.

Anything else is not live: an absent file, unreadable data, more than `MAX_ALARM_SIGNAL_BYTES` = 256,
bad JSON, or another version. A backward wall clock step of more than 1 s, or a forward step, ends
the vignette early. That is the fail-off direction.

`soos-intruder` adds a new module `alarm_signal.rs` (std fs only; the crate's dependency set is
unchanged):

```rust
// Defined in crates/intruder/src/alarm_signal.rs, with exactly these line shapes (test 13 reads them).
pub const ALARM_SIGNAL_FILE_NAME: &str = "soos-intruder-alarm.json";
pub const ALARM_SIGNAL_VERSION: u32 = 1;
pub const ALARM_SIGNAL_TTL_MS: u64 = ALARM_DURATION_S as u64 * 1000 + 5000; // 35_000
pub const ALARM_SIGNAL_SKEW_MS: u64 = 1000;
pub const MAX_ALARM_SIGNAL_BYTES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlarmSignal { pub v: u32, pub ringing: bool, pub started_unix_ms: u64, pub until_unix_ms: u64 }

impl AlarmSignal {
    pub fn ringing(started_unix_ms: u64) -> Self;   // until = started.saturating_add(TTL)
    pub fn idle() -> Self;                          // ringing false, times 0
    /// The reader rule above (pure).
    pub fn is_live(&self, now_unix_ms: u64) -> bool;
}
/// Pure: parses at most MAX_ALARM_SIGNAL_BYTES; None on any error.
pub fn parse_alarm_signal(bytes: &[u8]) -> Option<AlarmSignal>;
/// Same safety as write_state (dir owned by uid, not group/other-writable; temp file
/// O_EXCL|O_NOFOLLOW|0600; rename over the path, which replaces a symlink planted there and never
/// follows it; the temp file is removed on error). No fsync (runtime tmpfs).
pub fn write_alarm_signal(dir: &Path, uid: u32, signal: &AlarmSignal) -> Result<(), StateFileError>;
```

The temp-file and directory code of `write_state` is factored into one private helper of the
crate, shared by both writers:

```rust
enum Durability { Synced, Volatile }
fn write_atomic_owned(dir: &Path, name: &str, uid: u32, bytes: &[u8], durability: Durability) -> Result<(), StateFileError>;
```

- `Durability::Synced`: fsync of the temp file and of the directory after the rename.
  `write_state` always passes `Synced`, so its behaviour is unchanged.
- `Durability::Volatile`: no fsync of either. `write_alarm_signal` passes `Volatile`, because the
  signal is a runtime file on tmpfs that is meant to vanish at reboot.
- Fsync proof without any feature or self dev-dependency (Revision 6). Under `#[cfg(test)]` only,
  the helper increments a `thread_local!` `Cell<u64>` fsync counter: thread-local, so the parallel
  unit tests do not interfere. A `#[cfg(test)] mod tests` inside `state_file.rs` reads it (test 5b).
  The crate manifest is unchanged, so `test_ia1b_intruder_dependencies_are_exact` and
  `test_ia1b_only_remote_and_gui_depend_on_intruder` hold with no migration.

### 2.3 The `AlarmLight` seam (minimal)

`crates/remote/src/intruder.rs`:

```rust
/// Something that shows the alarm while it rings (PR 2: the signal file; PR 3 may add more).
pub(crate) trait AlarmLight: Send + Sync + 'static {
    /// The alarm started ringing at `started_unix_ms` (wall clock). Must not block beyond a
    /// bounded local write; never panics.
    fn show(&self, started_unix_ms: u64);
    /// The alarm is not ringing (any end path, start-up, shutdown).
    fn clear(&self);
}

/// The production light: `write_alarm_signal` in the validated runtime directory.
pub(crate) struct FileLight { dir: PathBuf, uid: u32, failed_gate: AuditGate }
```

- `IntruderWiring` and `IntruderRuntime` gain `light: Option<Arc<dyn AlarmLight>>`. It is a single
  `Option`, not a list: PR 3 changes it if it needs more than one.
- `main.rs` wires `FileLight` when `ring_runtime_dir(uid)` is `Some`, and `None` otherwise.
- A write error emits one rate-gated WARN `intruder alarm light failed` (new fixed audit line, no
  path). It never changes the alarm: the sound and the push are unaffected.
- The calls are synchronous: a write of under 128 bytes to tmpfs, with no fsync. The engine already
  does a bounded synchronous `read_state` per tick.

**One sync point.** A new private `sync_light(&self, now_us)` compares the desired state with
`light_shown: Mutex<Option<u64>>` (the shown start, in ms) and calls `show` or `clear` only on a
change. The desired state is:

```
desired = machine.phase() == Phase::Ringing && ring.owner() == Some(RingOwner::Intruder)
```

`sync_light` is called:
1. at the end of `on_tick`, `on_attempt` and `set_armed_from_phone`, still under the transition lock;
   this covers the trigger (`RingStarted`), `detect_ring_end`, every `stop_owned` and
   `stop_and_wait_owned`;
2. after the final `stop_owned(Shutdown)` in `run_engine` (shutdown);
3. after `stop_owned(Shutdown)` on the `engine_failed` path of `supervise`.

`show` receives `started_unix_ms = now_us / 1000` of the sync that first sees `Ringing`. That is at
most one tick after the actual start when the start came through a tick, and immediate when it came
through `on_attempt`.

**Server exit.** `serve` calls `IntruderRuntime::clear_light_final()` right after `finish_ring`, on
both `Ok` and `Err`. The engine may have been aborted after the 4 s wait of `serve` before its own
final `sync_light` ran.
- `clear_light_final()` takes the `light_shown` mutex, sets `light_closed` (a plain `bool` inside that
  mutex's state), then calls `light.clear()` unconditionally (idempotent), all under that one mutex.
- `sync_light` takes the same mutex and returns at once while `light_closed` is set; the check and
  the `show`/`clear` write happen under that mutex, so a `sync_light` can never pass the check and
  then write `show` after the final clear (Revision 7). A phone request still in flight (the
  connections are aborted only later in `serve`) can therefore never show the vignette again after
  the final clear. Revision 6 picks the closed flag over reordering the abort of the connections:
  it stays correct whatever `serve` does after it.

**Startup (crash recovery).** `IntruderRuntime::new` calls `light.clear()` unconditionally, before
the first tick. A file left `ringing: true` by a SIGKILLed or crashed previous run is overwritten at
once. In any case it expires by `until_unix_ms`.

A find-my-PC ring has owner `Find` and never makes `desired` true. A pre-empted find ring
(Q5) followed by the alarm gives exactly one `show`.

### 2.4 The QML snippet (`Docs/LOCKSCREEN_WIDGET.md`, new section "12. Intruder alarm vignette (quickshell)")

Design:
- **One reader and one strobe per locker process**, at `ShellRoot` level, so that every screen
  flashes in step.
- **The strobe is a table-driven single Timer** with intervals `[60, 60, 60, 60, 60, 460]` ms (on,
  off, on, off, on, off + pause). Even steps are on. A fixed 60 ms tick cannot express the 400 ms
  pause, which is not a multiple of 60, and it would drift. The table runs exactly
  `STROBE_FLASHES_PER_BURST × (ON + OFF) + PAUSE` = 760 ms per burst, with 5 of its 6 steps at
  60 ms.
- **The burst origin is the moment the reader sees the signal go live.** It is not
  `started_unix_ms`, so a late read never starts mid-burst.
- **The vignette** is four gradient bands (top, bottom, left, right). Each band is red
  (`Qt.rgba(1, 0, 0, 0.85)`) at the screen edge and fades to `Qt.rgba(1, 0, 0, 0)`. Each band is 18 %
  of the smaller screen dimension deep, so **the central 64 % × 64 % is fully transparent** and the
  clock and password field stay visible.
- **It never takes input.** The item has `enabled: false`, no `MouseArea`, `focus: false` and
  `activeFocusOnTab: false`. It is not visible except during an "on" step. `Face` keeps the keyboard
  focus, so the password is still typed and checked.
- **It is shown only while live**: the reader rule of §2.2, re-checked at every step; drawn only
  while the session lock is active, or in the preview.
- **No `${` and no `''`** in the snippet (F2-e). It uses string concatenation.

Snippet part A, inside `ShellRoot { id: root … }`:

```qml
// soos intruder alarm vignette (Docs/LOCKSCREEN_WIDGET.md section 12).
readonly property string soosAlarmPath: (Quickshell.env("XDG_RUNTIME_DIR") || "") + "/soos-intruder-alarm.json"
readonly property bool soosAlarmReduced: Quickshell.env("SOOS_REDUCE_MOTION") === "1"
readonly property var soosAlarmStrobeSteps: [60, 60, 60, 60, 60, 460]
readonly property var soosAlarmReducedSteps: [500, 500]
readonly property var soosAlarmSteps: soosAlarmReduced ? soosAlarmReducedSteps : soosAlarmStrobeSteps
property real soosAlarmStarted: 0
property real soosAlarmUntil: 0
property int soosAlarmStep: 0
property bool soosAlarmFlash: false

function soosAlarmRead(text) {
    let started = 0;
    let until = 0;
    if (text.length > 0 && text.length <= 256) {
        try {
            const s = JSON.parse(text);
            if (s.v === 1 && s.ringing === true && typeof s.started_unix_ms === "number" && typeof s.until_unix_ms === "number") {
                started = s.started_unix_ms;
                until = s.until_unix_ms;
            }
        } catch (e) {
        }
    }
    soosAlarmStarted = started;
    soosAlarmUntil = until;
}
function soosAlarmLive() {
    const now = Date.now();
    return soosAlarmUntil > 0 && now >= soosAlarmStarted - 1000 && now < soosAlarmUntil;
}

FileView {
    id: soosAlarmFile
    path: root.soosAlarmPath
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.soosAlarmRead(text())
    onLoadFailed: root.soosAlarmRead("")
}
// An atomic rename can drop the file watch: re-read every second while locked.
Timer {
    interval: 1000
    repeat: true
    running: root.active || root.preview
    onTriggered: soosAlarmFile.reload()
}
Timer {
    id: soosAlarmStrobe
    repeat: true
    running: (root.active || root.preview) && root.soosAlarmLive()
    interval: root.soosAlarmSteps[root.soosAlarmStep]
    onRunningChanged: {
        root.soosAlarmStep = 0;
        root.soosAlarmFlash = running;
    }
    onTriggered: {
        if (!root.soosAlarmLive()) {
            root.soosAlarmUntil = 0;
            root.soosAlarmFlash = false;
            return;
        }
        root.soosAlarmStep = (root.soosAlarmStep + 1) % root.soosAlarmSteps.length;
        root.soosAlarmFlash = root.soosAlarmStep % 2 === 0;
    }
}
```

- `running` is a binding over `soosAlarmLive()`. It is re-evaluated when `soosAlarmUntil` changes,
  which happens on each read. Expiry is caught by the `onTriggered` check, which zeroes
  `soosAlarmUntil` and so stops the timer.
- In Qt, changing `interval` on a running Timer restarts it with the new interval. Each step
  therefore lasts exactly its table value from the edge.

Snippet part B, a component next to `component Glass`:

```qml
component AlarmVignette: Item {
    id: vignette

    readonly property real band: Math.round(Math.min(width, height) * 0.18)
    readonly property color edge: Qt.rgba(1, 0, 0, 0.85)
    readonly property color clear: Qt.rgba(1, 0, 0, 0)

    visible: root.soosAlarmFlash
    enabled: false
    focus: false
    activeFocusOnTab: false
    z: 1000

    Rectangle {
        anchors { left: parent.left; right: parent.right; top: parent.top }
        height: vignette.band
        gradient: Gradient { GradientStop { position: 0; color: vignette.edge } GradientStop { position: 1; color: vignette.clear } }
    }
    Rectangle {
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        height: vignette.band
        gradient: Gradient { GradientStop { position: 0; color: vignette.clear } GradientStop { position: 1; color: vignette.edge } }
    }
    Rectangle {
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
        width: vignette.band
        gradient: Gradient { orientation: Gradient.Horizontal; GradientStop { position: 0; color: vignette.edge } GradientStop { position: 1; color: vignette.clear } }
    }
    Rectangle {
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        width: vignette.band
        gradient: Gradient { orientation: Gradient.Horizontal; GradientStop { position: 0; color: vignette.clear } GradientStop { position: 1; color: vignette.edge } }
    }
}
```

Snippet part C, the use. In `WlSessionLockSurface { id: surf … }`, **after** `Face { … }`:

```qml
AlarmVignette {
    anchors.fill: parent
}
```

Optionally, the same three lines go in the preview `FloatingWindow` after its `Face`. This allows a
dry test with `MONO_LOCK_PREVIEW=1` and a hand-written signal file.

**How it plugs into `/etc/nixos/home.nix`** (the coordinator applies it after the merge; the doc
section says the same for any quickshell locker):
1. Part A goes inside `ShellRoot { id: root` of `monoLockQml`, for example right after the `IpcHandler
   { target: "lock" … }` block. It uses `root.active` (line ~617) and `root.preview`.
2. Part B goes next to `component Glass: Rectangle { … }`, at the end of `ShellRoot`.
3. Part C goes inside `WlSessionLockSurface { id: surf`, after the `Face { … }` element. It is a
   sibling declared after `Face` with `z: 1000`, so it draws above the blurred capture, the clock and
   the field. With `enabled: false` it receives no pointer or key events, and `Face` keeps the focus.
4. Rebuild (`nixos-rebuild switch --flake /etc/nixos#nixos`), then
   `systemctl --user restart mono-lock.service` (the scene runs as a daemon).
5. Dry check:
   ```sh
   now=$(date +%s%3N)
   printf '{"v":1,"ringing":true,"started_unix_ms":%s,"until_unix_ms":%s}' "$now" "$((now+35000))" > "$XDG_RUNTIME_DIR/soos-intruder-alarm.json"
   ```
   Then run `MONO_LOCK_PREVIEW=1` quickshell on the scene. The vignette flashes for 35 s, then stops
   by itself.

**Other quickshell lockers:** place part A at the root, part B anywhere, and part C as the last child
of each `WlSessionLockSurface`. **Other lockers:** no vignette (follow-ups §2.9).

**Photosensitivity (Q9, kept and recorded).** The edges flash at about 8.3 Hz inside a burst (3
flashes of 60 ms on and 60 ms off, then 400 ms dark), in saturated red. That is above the WCAG 2.3.1
general flash threshold of 3 flashes per second, and the red-flash rule applies. The transparent
centre (64 % × 64 %) reduces the flashing area, but it does not remove the risk. The doc section
opens with a warning. The mitigation is the reduced-motion switch of section 8 of the same doc:
with `SOOS_REDUCE_MOTION=1` in the locker's environment (on the owner's host,
`export SOOS_REDUCE_MOTION=1` in `monoLockDaemon`), the snippet uses `soosAlarmReducedSteps`
`[500, 500]`. That is a 1 Hz pulse: 500 ms on, 500 ms off, even steps on. It is below the 3 Hz
threshold. The owner's default stays the strobe (Q9). `--reduce-motion` is a flag of the soos
binaries and does not apply to a QML locker; only the variable does.

### 2.5 Threat model additions

| # | Threat | Handling |
|---|---|---|
| V1 | A stale vignette after a crash or SIGKILL | `until_unix_ms` (35 s), the startup `clear()`, the 1 s re-read |
| V2 | A same-uid process fakes the signal (nuisance flashing on the lock screen) | Same trust class as T2: `$XDG_RUNTIME_DIR` is 0700, so only the owner's uid (or root) can write; at most 35 s per write, and repeated writes are a nuisance only; no input is ever blocked |
| V3 | The vignette hides or blocks the password field | Transparent centre; `enabled: false`; `Face` keeps the focus; invariant on the snippet |
| V4 | A symlink planted at the path | The rename replaces it and never follows it; the temp file is created `O_EXCL | O_NOFOLLOW`; the directory is validated |
| V5 | A find-my-PC ring flashes the screen | `desired` requires owner `Intruder`; test |
| V6 | Photosensitivity | Recorded limit (Q9), warning in the doc; `SOOS_REDUCE_MOTION=1` gives a 1 Hz pulse |
| V7 | Tail after the sound ends | The signal is cleared at the next `sync_light`. That is at most one tick (1 s) after an end the engine learns through `detect_ring_end` (timeout, `/api/ring/stop`); stops made by the engine clear at once. The QML fallback re-read adds up to 1 s more when the file watch was lost. During that tail, a find-my ring started in the same second can coincide with a still-flashing vignette. "A find ring never shows the vignette" holds for *starting* it (`desired` needs owner `Intruder`), not for that tail. Documented limit. |
| V8 | Suspend during a ring | The ring supervisor's deadline excludes suspend (monotonic), so the sound resumes for its remaining time after resume. The signal's `until_unix_ms` is wall time, so the vignette may already be expired, and it stops while the sound continues. Documented limit: the alarm stays audible, and the next alarm writes a fresh signal. |

### 2.6 Test contract (PR 2)

`crates/intruder/tests/alarm_signal_tests.rs`:
1. `ALARM_SIGNAL_TTL_MS == 35_000`, equal to `ALARM_DURATION_S * 1000 + 5000`.
2. `AlarmSignal::ringing(s)` serializes to exactly
   `{"v":1,"ringing":true,"started_unix_ms":s,"until_unix_ms":s+35000}` (key order and names);
   `idle()` gives `false` and zeros; `ringing(u64::MAX - 1)` saturates.
3. `is_live` is true at `s - 1000`, `s`, `s + 34_999`, and false at `s - 1001`, `s + 35_000`.
   `idle()` is never live. `v: 2` is never live.
4. `parse_alarm_signal`: round-trip; an unknown field, bad JSON, 257 bytes, and a string time each
   give `None`.
5. `write_alarm_signal`:
   - mode 0600;
   - a planted symlink at the path is replaced by a regular file, and the symlink's target is
     unchanged;
   - a group-writable directory gives `UnsafeDir`;
   - no temp file is left after an error (read-only directory, skipped as root);
   - the `write_state` tests are untouched and still pass;
   - 5b, a `#[cfg(test)]` unit test inside `crates/intruder/src/state_file.rs` (not an integration
     test): with the thread-local counter, one `write_state` raises it by 2 (file and directory) and
     one `write_alarm_signal` by 0.

`crates/remote/tests/intruder_light_tests.rs` (recording `AlarmLight` double, scripted ring double,
paused time, as in 1b/1c):

6. Startup: a `clear` is recorded before the first tick.
7. A trigger gives exactly one `show(started)` with `started` the server clock in ms. Later ticks
   while ringing record nothing.
8. Each end path gives exactly one `clear` after the `show`:
   - (a) timeout: the double goes `Idle`;
   - (b) `/api/ring/stop`;
   - (c) unlock;
   - (d) a GUI disarm through the file;
   - (e) a phone disarm (`stop_and_wait_owned`);
   - (f) the kill switch;
   - (g) session gone;
   - (h) shutdown (`closing`);
   - (h') engine really aborted (real time, bounded at about 6 s; Revision 7):
     - this one test runs on a `#[tokio::test(flavor = "multi_thread", worker_threads = 2)]`
       runtime in **real** time (no paused clock), so `serve`'s 4 s wait elapses on another worker;
     - the alarm rings and the `show` is recorded;
     - the existing engine probe (`with_intruder_engine_probe`) then sleeps 6 s in real time at the
       start of the next tick (opt-in, test only), holding the engine past
       `RING_RESTORE_DEADLINE_MS` = 4 s;
     - `shutdown` fires, `serve` waits 4 s, then aborts the engine;
     - the probe sleeps through `tokio::task::block_in_place` (a worker blocked in plain code keeps
       its task in the LIFO slot, which Tokio does not steal);
     - assert (Revision 7b): when `serve` returns, while the probe is still asleep, exactly one
       `clear` is already recorded (this is the proof of the abort path: the engine never got to
       its own final `sync_light`); the probe's call count is still 1; and nothing more is recorded
       after the probe's sleep ends. "No engine `Shutdown` stop" is not used as proof, because
       `finish_ring` has already idled the ring double.

     Why not other seams: a blocked ring start never reaches `show` (the final `clear` would prove
     nothing); the logind read cannot be held, because the engine host is the real server
     (`impl IntruderHost for Shared`) and `fresh_read` gives up after `SNAPSHOT_DEADLINE_MS` 1.5 s;
     a `std::thread::sleep` on the paused single-thread runtime freezes `serve` too, and a
     `spawn_blocking` sleep stops paused time from advancing.
   - (h''') closed-flag race (Revision 7b): `shown` and `closed` live in one struct inside the
     `light_shown` mutex, so the race is excluded by construction; a `#[cfg(test)]` unit test inside
     `intruder.rs` releases `sync_light` and `clear_light_final` together through a two-thread
     `std::sync::Barrier` and asserts the light ends cleared; an integration smoke test repeats the
     race through `serve` 200 times (not the proof, only a smoke test).
   - (h'') closed flag: after `clear_light_final()`, with the machine still `Ringing` and owned by
     the intruder alarm, a phone `already_armed` request (it ends with `sync_light`) records no
     `show`;
   - (i) `engine_failed` (5 injected panics).
9. A start failure (`start_error`) and `ring_unavailable` never record a `show`.
10. A find-my ring (owner `Find`, `Ringing`) through ticks and attempts never records a `show`.
    Pre-emption from find to intruder records exactly one `show`.
11. Re-arm: alarm, end, alarm again gives `show`, `clear`, `show`, `clear`.
12. `FileLight` in a temp runtime directory: the file content after `show` and `clear` equals the
    serialized signals; a write error (unsafe directory) gives one rate-gated
    `intruder alarm light failed` line and the alarm still rings (the double's start was recorded).

`tests/invariants/src/intruder_alarm_contract.rs`, module part `ia2`:

13. Docs strobe contract, **text only**. `tests/invariants` takes **no** dependency on
    `soos-intruder`: one would break `test_ia1b_only_remote_and_gui_depend_on_intruder` and the
    zero-dependency rule of the invariant crate.
    - The test reads `crates/intruder/src/lib.rs` and extracts the values of `STROBE_FLASH_ON_MS`,
      `STROBE_FLASH_OFF_MS`, `STROBE_FLASHES_PER_BURST`, `STROBE_BURST_PAUSE_MS` and
      `STROBE_PERIOD_MS` from their `pub const …: u64 = N;` lines. A missing or unparsable line fails
      the test.
    - It builds `[ON, OFF] × FLASHES` with the last OFF replaced by `OFF + PAUSE`.
    - It asserts that `soosAlarmStrobeSteps: [ … ]` in the fenced `qml` block of section 12 equals
      that table, that its length is `2 × FLASHES`, and that its sum is `STROBE_PERIOD_MS`.
    - It asserts `soosAlarmReducedSteps: [500, 500]` and the `SOOS_REDUCE_MOTION` switch line.
    - For test 14, the same text extraction reads `crates/intruder/src/alarm_signal.rs`. It accepts
      exactly these line shapes: `pub const ALARM_SIGNAL_SKEW_MS: u64 = N;`,
      `pub const MAX_ALARM_SIGNAL_BYTES: usize = N;` and
      `pub const ALARM_SIGNAL_FILE_NAME: &str = "…";`. The `STROBE_*` values come from
      `crates/intruder/src/lib.rs` (`pub const STROBE_…: u64 = N;`). A missing or reshaped line
      fails the test.
14. The snippet names `soos-intruder-alarm.json` (= `ALARM_SIGNAL_FILE_NAME`). It uses the keys `v`,
    `ringing`, `started_unix_ms`, `until_unix_ms` and the literal `1000` (= `ALARM_SIGNAL_SKEW_MS`).
    It has `text.length <= 256` (= `MAX_ALARM_SIGNAL_BYTES`).
15. The snippet has `enabled: false`, `focus: false`, `z: 1000` and `Qt.rgba(1, 0, 0, 0)`, and the
    factor `0.18` appears. The reader and strobe logic is pinned exactly: `soosAlarmStep % 2 === 0`,
    `now >= soosAlarmStarted - 1000` and `now < soosAlarmUntil`.
16. The snippet contains no `MouseArea`, no `${` and no `''`.
17. Section 12 contains the photosensitivity warning: it names "WCAG 2.3.1", `SOOS_REDUCE_MOTION=1`
    and the 1 Hz pulse.
18. `write_alarm_signal(` appears in `crates/remote/src` only in `intruder.rs` (`FileLight`). `show(`
    is reached only through `sync_light`: a static check that `sync_light` is the only caller of
    `.show(`.

The existing contracts are untouched. `lockscreen_adapters_contract.rs` pins sections of the same doc.
The new section 12 is appended after section 11, without renumbering, so its anchors stay valid.

Host evidence (walkthrough):
- E5: the dry check of §2.4 step 5 on the owner's scene (a video or photos of on and off frames;
  the password field still works while it flashes);
- E6: a real alarm (3 typos), with the vignette visible within about 1 s and gone at unlock.
- E7: `qmllint` against the installed quickshell 0.3.1, on the scene with parts A, B and C applied.
  The expected result is **one** "Unqualified access" warning: `root.…` from inside the inline
  `component AlarmVignette`. It is the same pattern as the owner's working `Face` component, and it
  works at runtime because `root` is the `ShellRoot` id in the same file. There are no other
  warnings and no errors. The command and its full output are recorded in the walkthrough.
- E8: with `SOOS_REDUCE_MOTION=1` in `monoLockDaemon`, the dry check shows the 1 Hz pulse.

### 2.7 Matrix rows

| Row | Requirement | Tests |
|---|---|---|
| ITA26 | Alarm signal file: shape, 0600, atomic, never follows a symlink, 35 s expiry, reader rule | 1–5 |
| ITA27 | Written only for the intruder alarm, at its start and on every end path (engine abort included), cleared at startup; state file still synced, signal not | 5b, 6–11 |
| ITA28 | A light failure never changes the alarm; audit line | 12 |
| ITA29 | Documented QML strobe equals the `soos-intruder` constants (text-pinned); reduced-motion 1 Hz switch; vignette never takes input; transparent centre; pastes into a Nix string | 13–17, E5, E7, E8 |
| ITA30 | Photosensitivity limit and mitigation documented (Q9) | 17 |

### 2.8 Docs and ADR

- `Docs/LOCKSCREEN_WIDGET.md`: new section "12. Intruder alarm vignette (quickshell)". It holds:
  - the warning first;
  - the file and its reader rule;
  - snippet parts A, B and C, and where they go;
  - the dry check;
  - the limits: other lockers, a stale-file bound of 35 s, and a vignette that may start up to about
    1 s after the sound.
- `Docs/REMOTE_COMPANION.md` "Intruder alarm": one paragraph on the vignette and its file.
- `Docs/INTRUDER_CRATE.md`: the `alarm_signal` module.
- `AI/DECISIONS.md`: one amendment line to ADR 2026-12-10 "Intruder Alarm …":
  > *Amendment (PR 2, screen vignette)*: while the intruder alarm rings, `soos-remote` writes
  > `$XDG_RUNTIME_DIR/soos-intruder-alarm.json` (`{"v":1,"ringing","started_unix_ms","until_unix_ms"}`,
  > wall clock because QML has no monotonic clock, live only within `[started − 1 s, started + 35 s)`,
  > 0600, atomic, never following a symlink, cleared on every end path and at startup). The locker
  > draws a red edge vignette with a transparent centre, strobing ×3 (60/60 ms ×3 + 400 ms) from a
  > documented quickshell snippet whose timing is pinned by an invariant against `soos_intruder`.
  > Only the intruder alarm writes the signal; a find-my-PC ring never does. Out of scope:
  > `soos-lockstatus`, `soos-lock-widget`, hyprlock. Photosensitivity (WCAG 2.3.1) stays a
  > recorded limit (Q9), with a documented 1 Hz mitigation. Matrix ITA26–ITA30.
- `AI/VERIFICATION_MATRIX.md` (ITA26–ITA30); walkthrough (next number).

### Revision 5 (Part 2): resolution of the plan evaluation of 2026-12-11

| Finding | Resolution |
|---|---|
| 1 (MAJOR) test 13 dependency | Text-only extraction from `crates/intruder/src/lib.rs`; `tests/invariants` gains no dependency (keeps `test_ia1b_only_remote_and_gui_depend_on_intruder` and the zero-dependency rule) (§2.6 test 13) |
| 2 engine aborted | `serve` calls `clear_light_final()` after `finish_ring` on `Ok` and `Err` (§2.3); test 8(h') |
| 3 limits | V7: the vignette may outlast the sound by up to about 1 s (+1 s on a lost watch) and overlap a find ring started then; the "find never shows" claim is restricted to starting it. V8: after a suspend the wall-clock expiry can end the vignette while the sound resumes (§2.5) |
| 4 reduced motion | `SOOS_REDUCE_MOTION=1` switches the snippet to `[500, 500]` (1 Hz); the owner's default stays the strobe; E8 (§2.4) |
| 5 doc invariants and qmllint | Test 15 pins `soosAlarmStep % 2 === 0`, `>= soosAlarmStarted - 1000`, `< soosAlarmUntil`; qmllint recorded as host evidence E7 |
| 6 fsync | Shared helper with `Durability::{Synced, Volatile}`; the signal skips the file and directory fsync; test 5b proves `write_state` still syncs (§2.2) |

### Revision 6 (Part 2): resolution of the second plan evaluation of 2026-12-11

| Finding | Resolution |
|---|---|
| 1 (MAJOR) `test-hooks` feature and self dev-dependency | Dropped. Test 5b is a `#[cfg(test)]` unit test in `state_file.rs` with a `cfg(test)` thread-local fsync counter. The manifest is unchanged; no migration of existing tests (`test_ia1b_intruder_dependencies_are_exact`, `test_ia1b_only_remote_and_gui_depend_on_intruder`) |
| 2 test 13 sources | `ALARM_SIGNAL_SKEW_MS` (`u64`), `MAX_ALARM_SIGNAL_BYTES` (`usize`), `ALARM_SIGNAL_FILE_NAME` (`&str`) read from `alarm_signal.rs` with exact line shapes; `STROBE_*` from `lib.rs` |
| 3 final clear race | `clear_light_final()` sets `light_closed`; `sync_light` is a no-op once closed; test 8(h'') |
| 4 qmllint evidence | E7 records the one expected "Unqualified access" warning (same pattern as `Face`), not "passed" |
| 5 abort test | 8(h'): the engine is held inside a real-time 6 s `read_lock` while the alarm is shown, past the 4 s wait, so the abort path really runs; no engine `Shutdown` stop recorded; one final `clear` |

**Revision 7 (Part 2)** (evaluator round 3)

| Finding | Resolution |
|---|---|
| MAJOR test 8(h') cannot hold the logind read (real server host, `fresh_read` 1.5 s) and paused time defeats sleeps | 8(h') runs on a real-time multi-thread runtime and holds the engine through the existing probe sleeping 6 s at the start of a tick; asserts no engine `Shutdown` stop, one final `clear`, nothing after the probe returns |
| Revision 7b (evaluator round 4, APPROVED) | 8(h') proof = the single `clear` present when `serve` returns while the probe sleeps (via `block_in_place`), probe count 1; closed flag and shown state in one struct; barrier unit test in `intruder.rs`, 200x run as smoke only |
| MINOR closed flag checked outside the write lock | `light_closed` lives under the `light_shown` mutex; check and write in `sync_light` and set + clear in `clear_light_final` are under that mutex; new race test 8(h''') |

### 2.9 Follow-ups (not in PR 2)

- `soos-lockstatus`: an `alarm` field in `--watch`, using `parse_alarm_signal` and `is_live`.
- `soos-lock-widget`: draw the vignette on its swaylock-plugin background; prototype the CPU cost.
- hyprlock: an approximation through an `image` widget with `reload_time` (about 1 s), or a static
  vignette; prototype first.
- PR 3: the Legion ITE RGB adapter (`048d:c193` / `048d:c197`) as a second `AlarmLight`. It turns the
  `Option` into a list then, and owns its own restore guarantee.
- Optional: a `nix/module.nix` helper that ships the QML parts as files for quickshell lockers.

---

## Part 2b — Flash until disarm or unlock

Base: `main` at `31883fb` (Part 2 merged in #750; `soos-remote` has since been split into
`companion-state`, `password-alerts`, `web-crypto` and others, but the intruder engine, the light
and the status handler are still in `crates/remote/src/intruder.rs` and
`crates/remote/src/server/intruder_handlers.rs`). Branch `feat/intruder-flash-until-disarm`.

### 2b.0 Owner decision (binding, 2026-12-12) and host evidence

- The **siren** is unchanged. It stops after 30 s, or at unlock, disarm, `/api/ring/stop`, the kill
  switch or session loss.
- The lock-screen **flash** continues after the siren ends, until the alarm is **disarmed** or a
  **successful unlock** of the session is observed. Disarm means the `soos-gui` switch, the phone
  disarm with a passkey, or deleting or corrupting the state file. The only other things that end it
  are the kill switch, session loss, and a stop or crash of the service. All of those are fail-off.
- **Disarming never unlocks the PC.** This stays true and is said in every doc that describes
  disarm.
- Host evidence: the dry vignette test E5 passed on the owner's host (frame, ×3 rhythm, self-stop).

### 2b.1 Design choices

1. **The flash is an orthogonal machine flag, not a new `Phase`.**
   - `Phase` (`Watching | Triggered | Ringing`) stays the ring lifecycle. A new `flashing: bool`
     records "the lights should flash".
   - Why: re-arm while flashing is then exactly today's `Watching` behaviour (counting, re-fire,
     `Busy` during a ring). No exhaustive `match` on `Phase` changes (machine, engine, status,
     proptests). Most existing machine tests stay valid unchanged.
2. **The flash starts when the alarm fires** (owner answer QF1, 2026-12-12). It is set at `Fired`,
   whether or not the siren can play:
   - a start failure flashes;
   - `ring_unavailable` flashes;
   - the "could not ring" silent push and the `intruder alarm ring failed` audit line are unchanged.
3. **The signal file becomes reader-agnostic and heartbeat-bounded.**
   - Its meaning is "the lights should flash now". It is not "the siren rings".
   - `soos-remote` refreshes it every 10 s while flashing.
   - Readers bound its liveness by the **last refresh**, not by the alarm start. A crashed or frozen
     writer therefore stops every reader within 35 s.
   - The version goes to `v: 2` (§2b.3).

### 2b.2 `soos-intruder` machine changes (`crates/intruder/src/machine.rs`)

New state and accessor:

```rust
/// The lights should flash: set when the alarm fires (siren or not), kept after the siren ends, cleared only by
/// a disarm, an observed unlock, session loss or the kill switch (owner decision 2026-12-12).
flashing: bool,

#[must_use]
pub fn flashing(&self) -> bool;
```

Transitions. Everything else is unchanged from §1b.5. Only the effects on `flashing` are added.

| Input | Effect on `flashing` |
|---|---|
| `LockScreenFailure` that gives `Fired` (the threshold is reached) | `true` (QF1) |
| `RingStarted` | unchanged (already `true` since the fire) |
| `RingEnded` | unchanged (the flash outlives the siren) |
| `RingStartFailed` | unchanged: the flash set at the fire continues without a siren (QF1) |
| `Disarm` | `false` |
| `Lock { locked: false }` (observed unlock) | `false` |
| `SessionGone` | `false` |
| `KillSwitch { engaged: true }` | `false`; release does not restore it |
| `Lock { locked: true }`, `LockReadFailed`, `Tick`, `Arm`, a `LockScreenFailure` that does not fire | unchanged |
| `new(..)` (service start) | `false` |

- `needs_lock_polling` becomes `armed && !kill_switch && (count > 0 || phase != Watching || flashing)`.
  Without the `flashing` term, no logind read happens while flashing with count 0, and an unlock
  would never be observed.
- **Re-arm while flashing:** after `RingEnded` the phase is `Watching` with count 0 and the floor at
  the end time. `threshold` more failures fire again, `StartRing`. The new fire keeps `flashing`
  true, and the push and audit lines are the usual ones. The flash never stops between
  the two alarms.
- **Q1 expiry:** unchanged and unrelated. It resets a partial count, never the flash.
- **#706 stuck `LockedHint`:** a real unlock that logind does not report leaves `flashing` true until
  a disarm. The lock-screen vignette is not visible once the locker surface is gone, but a future
  `soos-lights` keyboard light would keep flashing. Documented limit: the owner disarms with the GUI
  switch or the phone. It is recorded in the threat table (§2b.8).

### 2b.3 Signal file v2 (`crates/intruder/src/alarm_signal.rs`)

```json
{"v":2,"flash":true,"since_unix_ms":1765450000000,"refreshed_unix_ms":1765450020000,"until_unix_ms":1765450055000}
```

Idle: `{"v":2,"flash":false,"since_unix_ms":0,"refreshed_unix_ms":0,"until_unix_ms":0}`.

The meaning is reader-agnostic: **`flash: true` means "the lights should flash now"**.
- `since_unix_ms`: when the flash began (the first fire). It is informational, for
  synchronizing several lights; readers may ignore it.
- `refreshed_unix_ms`: the writer's last heartbeat.
- `until_unix_ms = refreshed_unix_ms + ALARM_SIGNAL_TTL_MS`.

Only the intruder alarm writes `flash: true`.

Constants (the exact line shapes are kept; `tests/invariants` reads them as text):

```rust
pub const ALARM_SIGNAL_FILE_NAME: &str = "soos-intruder-alarm.json";
pub const ALARM_SIGNAL_VERSION: u32 = 2;
pub const ALARM_SIGNAL_TTL_MS: u64 = ALARM_DURATION_S as u64 * 1000 + 5000; // 35_000
pub const ALARM_SIGNAL_REFRESH_MS: u64 = 10_000;
pub const ALARM_SIGNAL_SKEW_MS: u64 = 1000;
pub const MAX_ALARM_SIGNAL_BYTES: usize = 256;
const _: () = assert!(ALARM_SIGNAL_REFRESH_MS * 3 < ALARM_SIGNAL_TTL_MS); // 3 missed heartbeats tolerated
```

`ALARM_SIGNAL_TTL_MS` keeps its value and its expression. It now bounds the time **since the last
refresh**, not since the alarm start.

```rust
#[serde(deny_unknown_fields)]
pub struct AlarmSignal { pub v: u32, pub flash: bool, pub since_unix_ms: u64, pub refreshed_unix_ms: u64, pub until_unix_ms: u64 }
impl AlarmSignal {
    /// until = refreshed.saturating_add(TTL)
    pub fn flashing(since_unix_ms: u64, refreshed_unix_ms: u64) -> Self;
    pub fn idle() -> Self;
    /// v == 2 && flash && refreshed - SKEW <= now < min(until, refreshed + TTL)
    pub fn is_live(&self, now_unix_ms: u64) -> bool;
}
```

`parse_alarm_signal` and `write_alarm_signal` keep their signatures and their safety (0600, atomic,
never following a symlink, `Durability::Volatile`, 256 bytes). The v2 idle line is **79 bytes**.
The worst case, every time at `u64::MAX`, is **135 bytes**. Both stay under
`MAX_ALARM_SIGNAL_BYTES` (256); test 7 asserts both lengths.

**Old readers.**
- The owner's installed v1 QML snippet requires `s.v === 1 && s.ringing === true`, so it treats a
  v2 file as not live. The vignette stays off until the snippet is updated (§2b.6). That is
  fail-off; nothing flashes forever.
- No other reader exists: `soos-lights` (PR 3) is written against v2.
- A v1 file left by an older `soos-remote` is refused by the v2 `parse_alarm_signal`
  (`deny_unknown_fields` and `v`). The startup clear overwrites it anyway.

### 2b.4 Engine changes (`crates/remote/src/intruder.rs`)

- `trait AlarmLight` keeps `show` and `clear`. Its semantics become:
  - `show(since)`: the flash began;
  - `refresh(since, now)`: a heartbeat, added with a **default no-op body**, so the recording
    doubles of the existing tests keep counting only `show` and `clear`;
  - `clear()`: the flash ended.

  `FileLight::show` and `FileLight::refresh` both write `AlarmSignal::flashing(since, now_ms)`.
- **Test hook, additive (Revision 8).**
  - `server.rs` gains
    `pub type IntruderLightRefreshHook = Arc<dyn Fn(u64 /* since */, u64 /* now_ms */) + Send + Sync>;`
    and `#[doc(hidden)] ServerState::with_intruder_light_refresh_hook(hook)`.
  - `HookLight` becomes `HookLight { show_clear: IntruderLightHook, refresh: Option<IntruderLightRefreshHook> }`;
    `HookLight::refresh` forwards to `refresh` when set.
  - The existing `IntruderLightHook` (`Some` = show, `None` = clear) is unchanged.
- `LightState` becomes `{ shown: Option<u64> /* since */, refreshed_ms: u64, closed: bool }`.
- `sync_light(now_us)`:

  ```
  desired = machine.flashing()
  ```

  The previous `phase == Ringing && owner == Intruder` is gone. The flash belongs to the alarm
  state, not to the current ring. Under the existing `light_shown` mutex, with the closed flag and
  the lock order unchanged:
  - `desired` and not shown → `show(now_ms)`, `shown = Some(now_ms)`, `refreshed_ms = now_ms`;
  - `desired`, shown, and (`now_ms >= refreshed_ms + ALARM_SIGNAL_REFRESH_MS` **or**
    `now_ms < refreshed_ms`, a backward clock step) → `refresh(since, now_ms)`,
    `refreshed_ms = now_ms`;
  - not `desired` and shown → `clear()`, `shown = None`.

  `sync_light` already runs at the end of every `on_tick` (1 s), `on_attempt` and
  `set_armed_from_phone`. The heartbeat therefore lands 10 to 11 s after the previous one. An engine
  stalled for more than 35 s lets every reader expire.
- **Find-my-PC ring.**
  - A find ring never sets `flashing` (only an intruder fire does), so a find ring **never starts**
    the flash.
  - A find ring started while an earlier alarm still flashes (allowed: the find precheck only
    refuses while a ring plays) does not end the flash, and the vignette keeps flashing during it.
    This is intended: the flash shows the alarm state.
  - The "find never shows" wording of Part 2 V5 and V7 is narrowed to "never starts".
- **Unchanged fail-off paths:**
  - startup `clear()` in `IntruderRuntime::new`;
  - `close_light()` on shutdown and on `engine_failed`;
  - `clear_light_final()` with the closed flag at server exit;
  - heartbeat expiry for SIGKILL, a crash or a power loss.

  A service restart therefore ends the flash, as the owner decided.
- **Audit:** one new fixed INFO line, `intruder alarm flash ended`, emitted by `sync_light` when it
  calls `clear()` after a `show`, never on the startup or final clears. The lines
  `intruder alarm ring started` and `ring ended` are unchanged.
- **Status route** (`intruder_handlers.rs`). The key set is unchanged. `state` gains the value
  `"flashing"`, given when `armed && phase == Watching && flashing && !engine_failed`.
  - **`engine_failed` takes precedence** (Revision 8). The light is closed for good on that path, so
    the status must never claim a flash.
  - With `engine_failed`, the state follows the 1b mapping without the flash (`"watching"`), and the
    reason is `engine_failed` (priority 1).
  - The phone card shows the `engine_failed` text, never the flashing text.
  - The GUI's flashing subtitle comes from the file, which is cleared by `close_light`, so it is
    consistent. Otherwise the 1b mapping
  applies: `triggered` and `ringing` take precedence while a new alarm is in flight. `remaining_s`
  stays `null` while only flashing. No new reason.
- **Push:** unchanged. The alarm notice is sent when the siren starts, and the silent notice ("could
  not ring") when it cannot start. Nothing is sent when the flash ends.
- **Status while a fire has no siren:** after `RingStartFailed` the phase is `Watching` with
  `flashing` true, so `state: "flashing"`. With no `RingRuntime`, the existing reason
  `ring_unavailable` also shows.

### 2b.5 Phone card and GUI

Phone card (`assets/app.js`; fixed strings; class-only; added to the fixed tables):

| State | Text / buttons |
|---|---|
| `flashing` | `The alarm went off. The lock screen keeps flashing until you disarm the alarm or the PC is unlocked.` Buttons: **Disarm the alarm** shown; Arm and Stop hidden (there is no siren to stop) |
| hint (all states, added sentence) | `Disarming stops the alarm; it never unlocks the PC.` |

- Polling continues every `RING_POLL_MS` while `flashing`, as it does while ringing, so the end is
  seen.
- The disarm feedback is unchanged (`Disarmed.`). `stopped: true` only when a siren was stopped.

GUI (`crates/gui/src/intruder_switch.rs`):
- `IntruderSnapshot` gains `flashing: bool`.
- New `pub fn probe_intruder_in(remote_toml: &Path, uid: u32, runtime_dir: Option<&Path>, now_unix_ms: u64) -> Option<IntruderSnapshot>`
  (Revision 8):
  - It reads `runtime_dir/soos-intruder-alarm.json` with a bounded read (at most
    `MAX_ALARM_SIGNAL_BYTES + 1`, no symlink following), then `parse_alarm_signal` plus
    `is_live(now_unix_ms)`.
  - `runtime_dir: None` gives `flashing: false`.
- The existing `probe_intruder(remote_toml, uid)` stays. It equals
  `probe_intruder_in(remote_toml, uid, None, 0)`, so it never reads a real `XDG_RUNTIME_DIR`.
- The app passes the validated runtime directory and the wall clock. Tests pass a temp directory and
  a fixed clock.
- The GUI reads files only and never calls the service.
- Subtitle while armed and flashing:
  `The alarm went off: the lock screen flashes until you disarm it here or from your phone, or unlock the PC. Disarming never unlocks the PC.`
- The switch stays the way to disarm. Turning it off ends the flash within one engine tick.

### 2b.6 QML snippet (`Docs/LOCKSCREEN_WIDGET.md` §12) and the owner's `home.nix`

Section 12.1 is rewritten for v2: the meaning "lights should flash now", the heartbeat, and the
reader rule `v == 2`, `flash == true`, `refreshed_unix_ms - 1000 <= now < until_unix_ms`,
`now < refreshed_unix_ms + 35000`. The warning gains "until the alarm is disarmed or the PC is
unlocked". Parts B and C are **unchanged**.

Part A, exact changes. These are the same edits the coordinator applies to `monoLockQml` in
`/etc/nixos/home.nix` after the merge; nothing else in the scene changes:

```diff
-// soos intruder alarm vignette (Docs/LOCKSCREEN_WIDGET.md section 12).
+// soos intruder alarm vignette, signal v2 (Docs/LOCKSCREEN_WIDGET.md section 12).
-property real soosAlarmStarted: 0
+property real soosAlarmRefreshed: 0
 …
 function soosAlarmRead(text) {
-    let started = 0;
+    let refreshed = 0;
     let until = 0;
     …
-            if (s.v === 1 && s.ringing === true && typeof s.started_unix_ms === "number" && typeof s.until_unix_ms === "number") {
-                started = s.started_unix_ms;
+            if (s.v === 2 && s.flash === true && typeof s.refreshed_unix_ms === "number" && typeof s.until_unix_ms === "number") {
+                refreshed = s.refreshed_unix_ms;
                 until = s.until_unix_ms;
     …
-    soosAlarmStarted = started;
+    soosAlarmRefreshed = refreshed;
     soosAlarmUntil = until;
 }
 function soosAlarmLive() {
     const now = Date.now();
-    return soosAlarmUntil > 0 && now >= soosAlarmStarted - 1000 && now < soosAlarmUntil && now < soosAlarmStarted + 35000;
+    return soosAlarmUntil > 0 && now >= soosAlarmRefreshed - 1000 && now < soosAlarmUntil && now < soosAlarmRefreshed + 35000;
 }
```

- **Burst continuity across heartbeats.** A refresh rewrites the file, and the reader updates
  `soosAlarmRefreshed` and `soosAlarmUntil`. The strobe's `running` binding stays `true` (still
  live), so `onRunningChanged` does not fire and the burst is never restarted mid-rhythm. Both
  timers, the 1 s fallback re-read and the `FileView` are unchanged.
- **Rollout order on the owner's host.** If `soos-remote` v2 runs before the snippet is updated, the
  vignette stays off: v1 snippet against a v2 file is fail-off. The reverse order (new snippet, old
  service writing v1) is also off. The coordinator updates both in the same rebuild.
- The snippet still contains no `${` and no `''`.

### 2b.7 Test contract (Part 2b)

`crates/intruder/tests/machine_tests.rs` (new tests):
1. A fire sets `flashing` (the step that gives `Fired`); `RingStarted`, `RingEnded` and
   `RingStartFailed` keep it; a non-firing failure does not set it.
2. Each of `Disarm`, `Lock{false}`, `SessionGone` and `KillSwitch{true}` clears it; releasing the
   kill switch does not restore it. `Lock{true}`, `LockReadFailed`, `Tick` (including a Q1 expiry)
   and `LockScreenFailure` keep it.
3. Re-arm while flashing: after `RingEnded`, `threshold` failures give `Fired`/`StartRing`; a new
   `RingStarted` keeps `flashing` true throughout.
4. `needs_lock_polling` is true while flashing with count 0 in `Watching`, false once disarmed, and
   false with the kill switch.
5. Proptest additions:
   - `flashing` implies `armed && !kill_switch`;
   - `flashing` becomes true only on a step that gives `Fired`;
   - it becomes false only on one of the four clearing inputs (`Disarm`, `Lock { locked: false }`,
     `SessionGone`, `KillSwitch { engaged: true }`); no other input ever clears it.

`crates/intruder/tests/alarm_signal_tests.rs` (migrated and new; see §2b.9):
6. Constants: version 2, TTL 35 000, refresh 10 000, `3 × refresh < TTL`.
7. Wire forms: `flashing(s, r)` serializes exactly with `until = r + 35000` (key order and names);
   `idle()` gives the zero form (exactly 79 bytes); `flashing(s, u64::MAX - 1)` saturates; the
   form with every time at `u64::MAX` is exactly 135 bytes (≤ 256).
8. `is_live` windows relative to `refreshed`:
   - live at `r - 1000`, `r`, `r + 34_999`; not live at `r - 1001` or `r + 35_000`;
   - `since` does not matter (an old `since` with a fresh `r` is live);
   - a forged `until` is capped at `r + 35_000`;
   - `v: 1` is never live.
9. `parse_alarm_signal` refuses a v1 document (unknown field `ringing`), unknown fields, bad JSON,
   257 bytes and string times. Write, symlink, unsafe-directory and temp-file tests are kept (migrated
   only for the new constructor).

`crates/remote/tests/it/intruder_light_tests.rs` (recording double; its `refresh` is counted
separately):
10. Flash outlives the siren:
    - trigger → one `show`;
    - the ring times out (double `Idle` after the 30 s advance) → **no** `clear`, status
      `state: "flashing"`;
    - an observed unlock → one `clear` and one `flash ended` line.
11. The same flash after `/api/ring/stop` ends the siren: no `clear` until a disarm through the file
    (one `clear`) or through the phone (one `clear`); `stopped` is `false` in the phone answer when
    no siren played.
12. Heartbeat (through `LightRecorder::refreshes()`, separate from `calls()`):
    - while flashing, the recorded refresh times are 10–11 s apart over 60 s of paused time (5 or 6
      refreshes), each with the same `since`;
    - a backward wall clock step triggers an immediate `refresh`;
    - **no refresh** while not flashing: disarmed, armed and idle, or after a `clear`;
    - **no refresh** during a find ring alone (owner `Find`, no fire) over 30 s;
    - `shows()` and `clears()` are unaffected by refreshes.
13. Re-arm while flashing: alarm, siren end, 3 failures, a second siren → exactly one `show` in
    total, no `clear` in between, and one push notice per siren.
14. Find ring:
    - a find ring alone never shows;
    - a find ring started while flashing leaves the flash on (no `clear`);
    - pre-emption from find to intruder shows once (kept).
15. Fail-off paths unchanged (kept tests): the kill switch, session gone, shutdown, an aborted
    engine, `engine_failed` and the startup clear each end the flash.
15b. **A fire without a siren still flashes (QF1).**
    - With the double's `start_error`, and separately with no `RingRuntime`, a fire gives exactly one
      `show`.
    - The silent push count and the `ring failed` line are unchanged; status is `state: "flashing"`.
    - The flash then lasts, with heartbeats, until a disarm (one `clear`); a variant uses an observed
      unlock (one `clear`).
16. `FileLight` writes the v2 content for `show`, `refresh` and `clear` (migrated content test).
    After a refresh, the test **reads the file**: `refreshed_unix_ms` is the refresh time, `since` is
    unchanged, and `until = refreshed + 35000`.
16b. `engine_failed` while flashing (5 injected panics): status `state` is `"watching"` with reason
     `engine_failed` (never `"flashing"`); the light records one `clear`; the card shows the
     `engine_failed` text.

`crates/remote/tests/it/intruder_status_tests.rs`:
17. `state: "flashing"` after a siren timeout while armed and locked; `triggered` and `ringing` take
    precedence during a new alarm; the key set is unchanged; `remaining_s` is `null` while flashing.

GUI (`crates/gui/tests/intruder_switch_tests.rs`):
18. `probe_intruder_in` with a temp runtime directory and a fixed clock:
    - a live v2 file gives `flashing: true` and the flashing subtitle;
    - a v1, expired or oversized file gives `false`;
    - `runtime_dir: None` gives `false`;
    - `probe_intruder` never reads a runtime directory.

Invariants (`tests/invariants/src/intruder_alarm_contract.rs`):
19. `ia2` (migrated, §2b.9):
    - the snippet contains `s.v === 2`, `s.flash === true`,
      `typeof s.refreshed_unix_ms === "number"`, `now >= soosAlarmRefreshed - {SKEW}`,
      `now < soosAlarmUntil` and `now < soosAlarmRefreshed + 35000`;
    - the `35000` and the skew are read as text from `alarm_signal.rs`;
    - no `soosAlarmStarted`, no `ringing` key;
    - the version line shape `pub const ALARM_SIGNAL_VERSION: u32 = 2;`.
20. New `ia2b`:
    - the docs (`LOCKSCREEN_WIDGET.md` §12, `REMOTE_COMPANION.md` section "Intruder alarm") contain
      the sentence that disarming never unlocks the PC;
    - `alarm_signal.rs` has the `ALARM_SIGNAL_REFRESH_MS` line and the `3 × refresh < TTL` assert;
    - `sync_light` computes `desired` from `flashing()` and no longer from the ring owner.
21. Card strings (`flashing` text, hint sentence) are in the fixed tables (the existing card
    invariant, extended additively).

Host evidence:
- E9: a real alarm on the owner's host. The siren stops after 30 s, the vignette keeps flashing
  (still ×3 bursts, uninterrupted across heartbeats for at least 60 s), and it stops within about
  1 s of a successful unlock.
- E10: the same, ended from the phone disarm (the PC stays locked) and from the GUI switch.
- E11: `kill -9` of `soos-remote` while flashing: the vignette stops within 35 s.

### 2b.8 Threat model changes

| # | Threat | Handling |
|---|---|---|
| V1 (updated) | Stale flash after a crash, SIGKILL or a frozen engine | Heartbeat every 10 s; readers stop at `refreshed + 35 s`; startup clear; E11 |
| V2 (updated) | Same-uid forged signal | Each forged write shows at most 35 s after its `refreshed`; repeated forging is a nuisance, never blocking input (unchanged class) |
| V5 (narrowed) | Find ring and flash | A find ring never **starts** the flash; it can play while an earlier alarm still flashes |
| V7 (obsolete) | Tail after the sound | Replaced by the decision: the flash intentionally continues after the sound |
| V8 (updated) | Suspend while flashing | Nothing is written while suspended; after resume the reader is past `refreshed + 35 s` until the next heartbeat (at most 1 tick after resume), so the vignette pauses briefly, then resumes while still flashing |
| V9 (new) | #706 stuck hint | The flash continues until a disarm when logind does not report the unlock; the lock-screen vignette is invisible once unlocked, a keyboard light (PR 3) would keep flashing; disarm from the GUI or phone. Documented |
| V10 (new) | A disarm mistaken for an unlock | Disarm never unlocks the PC (stated in docs and card; no code path calls logind `Unlock` from a disarm; invariant `ia2b`) |

### 2b.9 Migrations of existing tests (authorized by the owner's decision of 2026-12-12)

Each migration follows from the decision (the flash outlives the siren) or from the v2 file it
requires. None weakens a property: each asserts the new contract at least as strictly.

| Test | Why it changes | New assertion |
|---|---|---|
| `crates/intruder/tests/alarm_signal_tests.rs`: `test_ita26_alarm_signal_constants` | version 1 → 2; new refresh constant | v2, TTL 35 000, refresh 10 000 |
| … `test_ita26_ringing_signal_wire_form`, `test_ita26_idle_signal_wire_form`, `test_ita26_ringing_signal_saturates` | the v2 wire form (keys `flash`, `since_unix_ms`, `refreshed_unix_ms`) | exact v2 forms (tests 7) |
| … `test_ita26_is_live_window`, `test_ita26_is_live_needs_version_and_ringing`, `test_ita26_is_live_caps_a_forged_expiry_at_the_ttl` | liveness is bounded by the last refresh, not the start | test 8 (same bounds, relative to `refreshed`) |
| … `test_ita26_parse_round_trip`, `test_ita26_parse_refuses_bad_input`, `test_ita26_write_mode_0600_and_content` | v2 content; a v1 document is now refused | test 9 |
| … `test_ita26_write_replaces_a_planted_symlink`, `_unsafe_dir_refused`, `_foreign_dir_refused`, `_failed_write_leaves_no_temp_file` | compile-only: the constructor `ringing(..)` → `flashing(..)` | unchanged assertions |
| `crates/remote/tests/it/intruder_light_tests.rs`: `test_ita27_timeout_clears_once` | "clear at ring end" contradicts the decision | test 10: no clear at the timeout, one clear at unlock |
| … `test_ita27_ring_stop_route_clears_once` | same | test 11 |
| … `test_ita27_rearm_shows_and_clears_each_time` | the flash is continuous across re-arm | test 13: one show, no clear in between |
| … `test_ita27_file_light_writes_the_signal` | v2 content | test 16 |
| … `test_ita27_start_failure_never_shows`, `test_ita27_ring_unavailable_never_shows` | owner answer QF1: a fire flashes even when the siren cannot play | test 15b: exactly one `show`, the silent push and `ring failed` line kept, a flash until disarm or unlock |
| `crates/gui/tests/intruder_switch_tests.rs`: `test_ita17_probe_feature_key_and_state` | `IntruderSnapshot` gains `flashing`; its exhaustive literal needs the field (compile-only) | adds `flashing: false`; all other fields unchanged |
| `crates/intruder/src/state_file.rs:355`, the `#[cfg(test)]` fsync unit test | it builds the signal with `AlarmSignal::ringing(..)` (compile-only) | uses `AlarmSignal::flashing(..)`; the same fsync counts (2 and 0) |
| `tests/invariants/src/intruder_alarm_contract.rs`: `test_ia1c_card_strings_prompt_and_routes` | the card gains the `flashing` text and the "never unlocks" hint (additive) | the new strings are added to its expected set; existing strings kept |
| `crates/remote/tests/it/intruder_engine_tests.rs`: `test_ita10_rearm_after_ring_end`, `test_ita10_ring_stop_route_keeps_alarm_armed`, `test_ita11_owner_change_ends_alarm_without_stopping_find` | they assert status `state: "watching"` after a siren ended while armed and locked | `state: "flashing"` (the other assertions are kept) |
| `crates/remote/tests/it/intruder_phone_tests.rs`: `test_ita22_stop_through_ring_stop_keeps_armed` | same | `state: "flashing"` |
| `tests/invariants/src/intruder_alarm_contract.rs`: `test_ia2_snippet_reads_the_signal_contract`, `test_ia2_snippet_never_takes_input_and_pins_its_logic` | the snippet reads v2 | test 19 |

- The tester confirms the list by running the suite against the new contract. Any **other** failing
  existing test is reported back to the architect, not migrated silently.
- `test_ita9_unlock_stops_ring_within_two_ticks`, `test_ita12_*`, `test_ita20_*` and the
  `test_ita27_*` fail-off tests are expected to stay valid, because an unlock, the kill switch or a
  stop ends the flash.
- A test that fires without a siren and then asserts `state: "watching"` now sees `"flashing"`:
  `test_ita14_no_ring_runtime_is_visible_and_pushes_silent` and
  `test_ita25_trigger_reports_failure_when_our_ring_never_stops` are expected to need that one
  assertion migrated, for the same QF1 reason. The tester confirms and records them in this table.

**Harness edit (not a test, listed for review; Revision 8).** In `crates/remote/tests/common/intruder.rs`:
- `LightRecorder` gains `refreshes: Mutex<Vec<(u64 /* since */, u64 /* now_ms */)>>`, a
  `refresh_hook()` and `refreshes()`;
- the rig wires `with_intruder_light_refresh_hook(recorder.refresh_hook())` next to the existing
  `with_intruder_light_hook` (line 529).

`records()`, `calls()`, `shows()` and `clears()` are unchanged, so no existing light test changes
for the heartbeat.

### 2b.10 Matrix rows, docs and ADR

| Row | Requirement | Tests |
|---|---|---|
| ITA31 | The flash starts when the alarm fires (siren or not, QF1) and outlives the siren; it ends only on disarm (GUI, phone, file), observed unlock, kill switch, session loss, or a service stop or crash | 1, 2, 10, 11, 15, 15b, E9, E10 |
| ITA32 | Re-arm while flashing rings again without interrupting the flash; unlock polling while flashing | 3, 4, 13 |
| ITA33 | Signal v2: reader-agnostic "lights should flash", 10 s heartbeat (none while not flashing or during a find ring alone), liveness bounded by the last refresh (35 s), v1 refused | 6–9, 12, 16, E11 |
| ITA34 | Status `flashing` (never with `engine_failed`), phone card and GUI texts; disarm never unlocks | 16b, 17, 18, 20, 21 |
| ITA35 | A find ring never starts the flash | 14 |

Docs:
- `Docs/LOCKSCREEN_WIDGET.md` §12: v2 file and rule, snippet part A, the updated warning, and the
  rollout note.
- `Docs/REMOTE_COMPANION.md` "Intruder alarm": the flash outlives the siren, how it ends, "disarming
  never unlocks the PC", #706 (V9), the status value `flashing`.
- `Docs/INTRUDER_CRATE.md`: `flashing()` and signal v2.
- The GUI docs page (the subtitle).
- `AI/VERIFICATION_MATRIX.md` (ITA31–ITA35, plus the migrated ITA26/ITA27 evidence); walkthrough.

ADR amendment line (to ADR 2026-12-10 "Intruder Alarm …"):
> *Amendment (Part 2b, owner decision 2026-12-12)*: the siren still ends after 30 s (or unlock,
> disarm, stop, kill switch, session loss), but the alarm light keeps flashing until the alarm is
> disarmed (GUI switch, phone passkey, or state-file deletion) or a successful unlock is observed.
> The flash starts when the alarm fires, even when the siren cannot play (QF1).
> The kill switch, session loss and a service stop or crash end it too, fail-off. Disarming never
> unlocks the PC. The machine gains an orthogonal `flashing` flag (set at the fire). The signal
> file moves to `v: 2` (`flash`, `since_unix_ms`, `refreshed_unix_ms`, `until_unix_ms`) with the
> reader-agnostic meaning "lights should flash now". `soos-remote` refreshes it every 10 s while
> flashing, and readers bound liveness to 35 s after the last refresh, so a crashed writer stops
> every light within 35 s. v1 readers see v2 as not live. A find-my-PC ring never starts the flash.
> Under #706 a stuck hint keeps the flash until a disarm. Matrix ITA31–ITA35.

### Revision 8 (Part 2b): resolution of the plan evaluation of 2026-12-12

| Finding | Resolution |
|---|---|
| 1 (MAJOR) refresh seam | An additive `IntruderLightRefreshHook` (`with_intruder_light_refresh_hook`); `HookLight::refresh` forwards to it; `LightRecorder::refreshes()` is kept separate from `calls()`, so existing show and clear counts are untouched; harness edit listed; test 12 asserts the cadence, no refresh while not flashing and none during a find ring alone; test 16 reads the file after a refresh |
| 2 missing migrations | GUI `test_ita17_probe_feature_key_and_state` (`flashing: false`), `state_file.rs:355` fsync unit test (constructor, compile-only), `test_ia1c_card_strings_prompt_and_routes` (additive strings) added to §2b.9 |
| 3 GUI runtime dir | `probe_intruder_in(.., runtime_dir, now)`; `probe_intruder` never reads a runtime directory (test 18) |
| 4 `engine_failed` vs flashing | `engine_failed` takes precedence: never `"flashing"` with it; test 16b |
| 5 sizes and proptest wording | Idle line 79 bytes, worst case 135 (test 7); proptest bullet 3 rewritten |
| Evaluator round 2 MINOR (APPROVED): status precedence | The status `state` follows one ordered rule, first match wins: `engine_failed` reason -> `triggered` / `ringing` -> `flashing` -> `watching` / `disarmed`; §2b.4 is read with this order. The GUI flashing subtitle may lag the end of a flash until its next feature refresh (cosmetic; disarm acts at once). |

### 2b.11 Owner decision QF1 (recorded)

- **QF1 (answered 2026-12-12): flash anyway.** The flash starts when the alarm fires, whether or not
  the siren can play (start failure, `ring_unavailable`). The "could not ring" push and audit line
  stay as they are.
- Consequences: `flashing` is set at `Fired` (§2b.2); test 15b; two Part 2 light tests migrate
  (§2b.9).

---

## Part 3 — Lights (`soos-lights`, OpenRGB)

Base: `main` with parts 1a–2b merged (signal file v2: `flash`, `since_unix_ms`,
`refreshed_unix_ms`, `until_unix_ms`; 10 s heartbeat; live until `refreshed + 35 s`). Branch
`feat/intruder-lights`. This part replaces the PR 3 half of Part S (the ITE hidraw adapter): the
lights are driven through the OpenRGB SDK server, never through hidraw.

### 3.0 Owner decisions (binding, 2026-12-12) and host facts

- **Strobe every device the OpenRGB server sees.** While the alarm signal is live, every device
  flashes red with the strobe ×3 (60/60 ms ×3, then a 400 ms pause). With `SOOS_REDUCE_MOTION=1` it
  pulses at 1 Hz instead.
- **Restore everything afterwards:** each device's previous active mode and LED colours, on every end
  path, SIGTERM included. After a crash or SIGKILL, the next start restores from a 0600 snapshot in
  `$XDG_RUNTIME_DIR`.
- **Slow or failing devices** never stop the others. A failing device is dropped and still restored.
  A slow one is strobed anyway (OpenRGB merges its updates) unless the owner sets an override
  (Revision 9).
- **A separate small user binary `soos-lights`**, with its own user unit and NixOS option, so that
  `soos-remote` stays `AF_UNIX`-only.
- **Owner's host:**
  - devices: the Lenovo Legion 7 Gen 10 controller `048d:c197` (zones Keyboard, Neon, Logo and
    Vents, modes including Direct), a Logitech G502 X PLUS, a Wooting 60HE v2 and a Logitech
    Lightspeed receiver;
  - the OpenRGB server runs as root on `localhost:6742` (`services.hardware.openrgb.enable = true`).

### 3.1 Scope and crate decision

| Area | Change |
|---|---|
| `crates/lights` (**new**, package `soos-lights`, lib + bin `soos-lights`) | OpenRGB SDK client (codec + blocking transport), device driver threads, strobe scheduler, snapshot and restore record, signal-file watcher, main loop. `#![forbid(unsafe_code)]`. Dependencies, all existing workspace dependencies already in `Cargo.lock` (Revision 9):
`soos-intruder` (signal reader, strobe constants), `serde`, `serde_json`, `thiserror`,
`signal-hook` (through `setup-tui`), `sha2` (identity hash), `nix` (`getuid`, the workspace
pattern), `libc` (`O_NOFOLLOW` and `O_CLOEXEC` constants, as in `soos-intruder`) and `toml` (the
optional `lights.toml`, the workspace dependency at `Cargo.toml:76`; Revision 10). No Tokio, no
async, no HTTP or TLS crate, no `base64`. |
| `crates/intruder` | additive: `alarm_signal::read_alarm_signal(dir, uid)` (bounded, owner-checked read) and `strobe::steps(reduced) -> &'static [(bool, u64)]` (the step table, one source for every reader) |
| `packaging/soos-lights.service` | user unit (§3.8) |
| `nix/module.nix` | `services.soos.lights.enable` next to `services.soos.remote` (§3.8) |
| `nix/package.nix` | the new binary is installed with the others |
| `scripts/install.sh` / `uninstall.sh` / packaging invariants | the new binary and unit (AGENTS.md rule for new binaries) |
| `tests/invariants` | `test_business_crates_forbid_unsafe_code` gains the crate; `test_ia1b_only_remote_and_gui_depend_on_intruder` is migrated (§3.10) |

**Crate granularity.** This is a new domain: a network client for another daemon, and a hardware
restore guarantee. It goes in its own crate, which keeps a TCP client out of `soos-remote` (whose unit
stays `RestrictAddressFamilies=AF_UNIX`). Dependencies point one way: `soos-lights → soos-intruder`.
Nothing depends on `soos-lights`. The PR states the `cargo build --timings` critical path before and
after: a new leaf binary built in parallel, expected unchanged.

**Why not an existing crate.**
- `openrgb` (crates.io) and its forks are async-only (Tokio), would add a runtime to a tiny daemon,
  and parse server data with less strict bounds than this spec requires (§3.3).
- The SDK subset needed is small: 7 packet ids and one parser, about 600 lines plus tests.
- It adds no new crate to `Cargo.lock` (`cargo deny`: no new licence, no duplicate version).
- An own codec can be property-tested against a hostile server.

### 3.2 Behaviour (main loop)

`soos-lights` runs as the owner (user unit). Its loop is single-threaded except for one driver
thread per device during a flash.

1. **Startup recovery.** If `$XDG_RUNTIME_DIR/soos-lights-restore.json` exists and is valid (§3.5),
   connect, match the devices by identity, and restore them. Then delete the record. A failed
   restore keeps the record and retries every `RESTORE_RETRY_MS` = 5000 for up to `RESTORE_MAX_AGE_S`
   = 3600 s after the record time. After that, the record is dropped with a WARN.
2. **Idle.** Every `SIGNAL_POLL_MS` = 250, `read_alarm_signal` and `is_live(now)`. No OpenRGB
   connection is held while idle.
3. **Activation** on not-live → live (the burst origin is a monotonic `Instant` at this point):
   1. Connect a control connection, negotiate the protocol, set the client name, read the controller
      count, and read every controller (bounded, §3.3).
   2. For each usable device, record its snapshot: the active mode index and its full mode record,
      plus the current LED colours.
   3. **Write the restore record (0600, atomic) before the first change** (as `soos-ring`). A failed
      write aborts the activation: no device is touched, and a WARN line is written (fail-off; never
      change a device without a way back).
   4. Spawn one driver thread per device (§3.4), each with its own connection.
4. **Flash.** The drivers run the strobe until told to stop. The main loop keeps polling the signal.
5. **Deactivation** on live → not-live (expiry included), `SIGTERM` or `SIGINT`:
   1. Signal the stop to every driver and join each, bounded by `DRIVER_JOIN_MS` = 1000.
   2. Restore every device from the snapshot (§3.5), in parallel threads, with an overall bound of
      `RESTORE_DEADLINE_MS` = 5000.
   3. Delete the record only when every device restored. Otherwise keep it for the startup and retry
      path.
   4. On a signal, exit 0 after the restore.
6. **Panic.** `panic = "unwind"` (workspace default). `main` wraps the loop in `catch_unwind`, and
   the panic path runs the same restore from the in-memory snapshot. The record also covers an
   abort.

A forged or stale signal flashes at most until `refreshed + 35 s` (the v2 rule). A frozen
`soos-remote` therefore stops the lights within 35 s.

### 3.3 The minimal OpenRGB SDK client (`src/sdk/`)

Wire facts, verified against the OpenRGB 1.0rc3 sources in `/nix/store/n09krqvngbwpkar40marx95djx265dmz-source` (OpenRGB 1.0rc3, the owner's build) (Revision 9; the P1 fixtures confirm
them on the live server):
- **Header:** 16 bytes: the magic `b"ORGB"`, then `u32` LE `device_index`, `u32` LE `packet_id` and
  `u32` LE `data_size` (`NetworkServer.cpp:596`, the magic check).
- **Packet ids:** `NetworkProtocol.h:57-89`. The server's version is 5 (`NetworkProtocol.h:25`).
  The default host is `0.0.0.0`, all interfaces (`NetworkProtocol.h:30`, `cli.cpp:401`, `:1291`),
  and the default port is 6742 (`NetworkProtocol.h:36`).
- **Packet ids used:**

  | Id | Name | Data |
  |---|---|---|
  | 40 | `REQUEST_PROTOCOL_VERSION` | `u32` client maximum version; the reply is a `u32` |
  | 50 | `SET_CLIENT_NAME` | NUL-terminated `"soos-lights"`; no reply |
  | 0 | `REQUEST_CONTROLLER_COUNT` | no data; the reply is a `u32` |
  | 1 | `REQUEST_CONTROLLER_DATA` | `u32` protocol version; the reply is the controller blob |
  | 1101 | `RGBCONTROLLER_UPDATEMODE` | `u32` size, `i32` mode index, mode record; no reply |
  | 1100 | `RGBCONTROLLER_SETCUSTOMMODE` | no data; no reply |
  | 1050 | `RGBCONTROLLER_UPDATELEDS` | `u32` size, `u16` count, `count × u32` colours (`r, g, b, 0`); no reply |

  - Packet 100 `DEVICE_LIST_UPDATED` (sent by the server) is read and ignored. A device added during
    a flash joins only at the next activation.
  - **`SAVEMODE` (1102) is never sent**: nothing is written to device flash memory.
  - Server handlers: count, data (the client's version is taken from the 4 data bytes), protocol
    version and client name at `NetworkServer.cpp:656-685`; `UPDATELEDS` at `:710-743`;
    `SETCUSTOMMODE` at `:809`; `UPDATEMODE` at `:816-850`.
  - **Size field.** In `UPDATELEDS` and `UPDATEMODE`, the leading `u32` size must equal the header's
    `data_size` (`NetworkServer.cpp:727-743`, `:833-850`). Otherwise the server **closes the
    connection** (`goto listen_done`). The client always encodes it byte-exactly (test 1), and the
    driver treats a closed connection as a device error (§3.4).
  - **Asynchronous writes.** `UPDATELEDS` and `UPDATEMODE` only set a flag (`RGBController.cpp:2051-2061`).
    A per-controller `DeviceCallThread` performs the hardware writes later and **merges** pending
    updates (`RGBController.cpp:2111-2142`). Nothing on the wire tells when, or whether, a given
    frame reached the device.
- **Version.** The client sends maximum `CLIENT_PROTOCOL_MAX` = 4 and uses
  `min(server, 4)`. A negotiated version below 3 (no brightness fields) is refused: the daemon logs
  one WARN and stays idle until the next activation.
- **Controller blob (v3/v4)** (`RGBController.cpp:131` `GetDeviceDescription`, reader `:762`; mode
  record `:1224`/`:1386`; colour description `:1525`/`:1571`), parsed by a cursor that never indexes
  past its slice:
  - `u32` size and `i32` type;
  - the strings name, vendor, description, version, serial and location, each as a `u16` length
    including the NUL, then the bytes;
  - `u16` modes count, `i32` active mode, then the modes;
  - `u16` zones count, then the zones. A zone carries the matrix, framed by a `u16` `matrix_len`
    (`RGBController.cpp:221`, `:579-585`): **`matrix_len` is either 0 or exactly `8 + 4·h·w`** (`u32`
    height, `u32` width, then `h·w` `u32` cells), and any other value is refused. In v4 the zone also
    carries its segments;
  - `u16` LEDs count, then the LEDs (name and value);
  - `u16` colours count, then `u32` colours.

  A mode is: the name, `i32` value, `u32` flags, speed min and max, brightness min and max (v3+),
  colours min and max, speed, brightness (v3+), direction and colour mode, then a `u16` count and
  that many `u32` colours.
- **Bounds.** Each one is checked before any allocation. Exceeding a bound means the device is
  refused, and the others continue.

  | Bound | Value |
  |---|---|
  | `MAX_PACKET_BYTES` | 1 MiB |
  | `MAX_CONTROLLERS` | 32 |
  | `MAX_STRING_BYTES` | 1024 |
  | `MAX_MODES` | 128 |
  | `MAX_ZONES` | 64 |
  | `MAX_SEGMENTS` | 64 per zone |
  | `MAX_MATRIX_CELLS` | 16 381, the most a `u16` `matrix_len` can frame: (65 535 − 8) / 4 |
  | `MAX_LEDS` | 4096 |
  | `MAX_COLORS` | 4096 |

  Refusals:
  - a declared `data_size` larger than the bound;
  - a blob whose internal `u32` size disagrees with the header;
  - trailing bytes, a string without its NUL, invalid UTF-8 (replaced lossily for display only;
    identity uses the raw bytes);
  - a negative active mode, an active mode out of range, a colour count different from the LED
    count.
- **Transport.** `std::net::TcpStream` only.
  - **The address is fixed to loopback.** The CLI accepts `--port <1..=65535>` (default 6742) and
    `--ipv6` (`::1` instead of `127.0.0.1`). No host name and no other address exists in code. The
    connect uses `SocketAddr::new(Ipv4Addr::LOCALHOST | Ipv6Addr::LOCALHOST, port)`.
  - `connect_timeout` `CONNECT_TIMEOUT_MS` = 500, `set_read_timeout` / `set_write_timeout`
    `IO_TIMEOUT_MS` = 1000, `TCP_NODELAY`.
  - A request with a reply has an **absolute deadline** of `REPLY_TIMEOUT_MS` = 2000 from the send.
    It covers every read of that reply (header, body and skipped packets); each read's timeout is
    the remaining time. Unsolicited packets (id 100) are skipped; at most 16 are skipped per wait.
- **Server owner check** (hostile local server; Revision 9). Before the first request the client
  reads **both** `/proc/net/tcp` and `/proc/net/tcp6`. It collects every entry whose state is `0A`
  (LISTEN) and whose local port equals the configured port. The port is upper-case 4-digit hex after
  the `:`; 6742 is `1A56`.
  - **Accepted local addresses**, exactly as the kernel prints them:
    - in `tcp`: `0100007F` (127.0.0.1) and `00000000` (0.0.0.0);
    - in `tcp6`, as four host-order 32-bit words:
      - `00000000000000000000000001000000` (`::1`);
      - `00000000000000000000000000000000` (`::`);
      - `0000000000000000FFFF00000100007F` (`::ffff:127.0.0.1`);
      - `0000000000000000FFFF000000000000` (`::ffff:0.0.0.0`).
  - Any other LISTEN address on the port is ignored for the address match but still counts in the
    ownership rule below.
  - **Every** LISTEN entry on the port, in both files, must have its `uid` column (the 8th field)
    equal to `expected_server_uid` (default 0, CLI `--server-uid`). At least one accepted entry must
    exist.
  - A listener owned by another uid gives a refusal and one WARN `openrgb server not owned by the
    expected user`.
  - The file is parsed with bounds (at most 4096 lines, each at most 512 bytes).
  - This closes the case of another local user binding 6742 while the real server is down. It cannot
    authenticate a root-owned impostor; root is out of the threat model.

### 3.4 Device drivers and the strobe

- **Per-device mode choice.** Only the per-LED path strobes; the fallbacks pulse or stay steady.

  | Device offers | Action | Pattern |
  |---|---|---|
  | **Per-LED:** a mode with `MODE_FLAG_HAS_PER_LED_COLOR` and `color_mode == MODE_COLORS_PER_LED`, preferring the one named `Direct` (ASCII case-insensitive) | `UPDATEMODE` to it (brightness set to `brightness_max` when `MODE_FLAG_HAS_BRIGHTNESS`); `UPDATELEDS` all red on "on" steps, all black (`0, 0, 0`) on "off" steps | strobe |
  | **Mode colour:** no per-LED mode, but a mode with `MODE_FLAG_HAS_MODE_SPECIFIC_COLOR` (prefer `Static`) | `UPDATEMODE` with its colours red, then black | 1 Hz pulse, because each step is a mode update |
  | Neither, or 0 LEDs (likely the Lightspeed receiver) | skipped | — |

  - `SETCUSTOMMODE` is used only when no mode qualifies by flags but the device lists LEDs. The
    controller is then re-read once to learn the active mode; if that mode still does not qualify,
    the device is skipped.
  - A skipped device is logged once per activation with the fixed text `light device skipped` and
    its index (never its name or serial).
- **Timing.** The step table comes from `soos_intruder::strobe::steps(reduced)`:
  `[(on, 60), (off, 60), (on, 60), (off, 60), (on, 60), (off, 460)]`, or `[(on, 500), (off, 500)]`
  with `SOOS_REDUCE_MOTION=1`. Each driver sleeps until **absolute** deadlines from the shared origin,
  so all devices stay in step. A driver that wakes after its step has ended skips to the current
  step: there is no catch-up burst.
- **No device-rate measurement** (Revision 9). OpenRGB writes the hardware asynchronously and merges
  updates (§3.3), so no round-trip measures a device. Every per-LED device is strobed. A device whose
  hardware is slower than 60 ms per frame shows OpenRGB's merged result, a degraded pattern. That is
  accepted and documented.
- **Server guard** (the only runtime rule): a write or read timeout, an error, or a closed connection
  (for example after a size refusal) gives one reconnect and retry. After that the device is
  **dropped** for this activation and is still restored at the end. One device's connection and
  thread never block another.
- **Per-device override** (optional, chosen by the owner after the visual P1 check, §3.9):
  - a config file `$XDG_CONFIG_HOME/soos/lights.toml` (mode 0600, bounded 16 KiB, optional; missing
    means the defaults):

    ```toml
    [devices]
    # id_stable hash (64 lowercase hex, location-free, as printed by `soos-lights probe list`) = "strobe" | "pulse" | "steady"
    "3f1c…" = "pulse"
    ```

  - **Keys** (Revision 10) are the location-free `id_stable` hash (§3.5), so an override survives a
    re-plug or a reboot that changes `HID: /dev/hidrawN`.
    - An entry applies only when its hash is **unique** among the connected devices.
    - If two connected devices share it (same name, vendor and serial), the entry is ignored for
      both, with one WARN `light override ambiguous`, and they use the defaults.
  - **Read rule** (Revision 10): `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, then fstat:
    - a regular file, owned by the user;
    - **not group- or other-writable** (`mode & 0o022 == 0`); exact 0600 is not required, so a
      0644 file is accepted;
    - at most 16 KiB (read through `take(16 KiB + 1)`).
    A missing file means no overrides.
  - **Exit 78** on:
    - a symlink, a non-regular file, a wrong owner, a group- or other-writable mode, or a larger
      file;
    - malformed TOML, an unknown top-level key, or a `[devices]` key that is not exactly 64
      lowercase hex characters;
    - a value other than `strobe`, `pulse` or `steady`;
    - more than `MAX_CONTROLLERS` entries.
  - **Ignored, with no message:** a valid hash that matches no connected device (a device that is
    unplugged now).
  - The file is read once at startup; a change needs a service restart.
  - `strobe` is the default for per-LED devices. `pulse` is the 1 Hz table. `steady` is red until the
    end.
  - A mode-colour-only device is limited to `pulse` or `steady`; a `strobe` entry on such a device
    is treated as `pulse`.
- **Bounds:** at most `MAX_CONTROLLERS` threads, each with one connection.

### 3.5 Snapshot and restore record

- **Snapshot per device:** identity, mode index, the full mode record (re-encoded exactly as parsed),
  and the LED colours.
  - Identity is a SHA-256 of `name ‖ 0 ‖ vendor ‖ 0 ‖ location ‖ 0 ‖ serial`, stored as hex. No raw
    name or serial is kept in the file.
  - **Fallback identity** (Revision 9): the record also stores `id_stable`, a SHA-256 of
    `name ‖ 0 ‖ vendor ‖ 0 ‖ serial`, without the location. A HID location (`HID: /dev/hidrawN`)
    changes on re-plug. When the full identity does not match, a device is matched by `id_stable`
    **only if** that hash is unique among both the current devices and the record. Otherwise it is
    skipped.
  - An index is never used as identity: indices can change after a server restart.
- **Restore per device:**
  1. `UPDATEMODE(previous index, previous mode record)`.
  2. If the previous mode was per-LED, `UPDATELEDS(previous colours)`.
  3. Re-read the controller and compare the active mode. On a mismatch, retry once; then log a WARN
     and keep the record.
- **Record** `$XDG_RUNTIME_DIR/soos-lights-restore.json`:
  `{"v":1,"written_unix_ms":…,"port":6742,"protocol":4,"devices":[{"id":"<64 hex>","id_stable":"<64 hex>","mode_index":n,"mode":"<lowercase hex of the mode record>","colors":[u32,…]}…]}`.
  - Revision 9: there is no base64. The mode record is lowercase hex, written and parsed in-house
    (about 15 lines). The colours are a JSON array of `u32` (at most `MAX_LEDS`).
  - `protocol` is the negotiated version. Replay happens only when the new negotiation gives the
    same version, because mode records differ between versions.
  - Bounds: at most `MAX_RECORD_BYTES` = 2 MiB and `MAX_CONTROLLERS` devices.
  - It is written atomically (temp file `O_EXCL | O_NOFOLLOW`, mode 0600, rename), and the runtime
    directory is validated (owned by the uid, `mode & 0o077 == 0`). The safe-write code is reused
    in the same way as `soos-intruder`'s helper; `soos-lights` keeps its own copy of about 40 lines
    rather than widening the `soos-intruder` API.
  - The read uses `O_NOFOLLOW`, checks the owner and mode, and is bounded.
- **Replay at startup:**
  - only if the record is at most `RESTORE_MAX_AGE_S` old, its port matches, and its `protocol` equals
    the newly negotiated version;
  - each record device is matched by identity, and an unmatched device is skipped (it vanished);
  - a device whose current state already equals the snapshot is skipped.
- **Known limit:** the record lives in `$XDG_RUNTIME_DIR`, so a reboot or logout during a flash loses
  it. Devices whose firmware persists a mode (`MODE_FLAG_AUTOMATIC_SAVE`) may then come back in Direct
  mode, red or black, until OpenRGB or the user sets them again. The Direct modes of the OpenRGB
  drivers usually do not auto-save; recorded, and verified in P1 for the owner's devices.

### 3.6 `soos-intruder` additions (additive)

```rust
// alarm_signal.rs
/// Bounded read of dir/ALARM_SIGNAL_FILE_NAME: O_NOFOLLOW|O_NONBLOCK|O_CLOEXEC, regular file
/// owned by `uid`, at most MAX_ALARM_SIGNAL_BYTES, then parse_alarm_signal. None on any error.
pub fn read_alarm_signal(dir: &Path, uid: u32) -> Option<AlarmSignal>;
// strobe.rs
/// The step table of every reader: (on, ms) pairs; the strobe or the 1 Hz reduced pulse.
pub fn steps(reduced: bool) -> &'static [(bool, u64)];
```

`steps(false)` is built from the strobe constants (const-asserted: its sum is `STROBE_PERIOD_MS`).
The QML snippet keeps its literal table, which is already pinned by invariant `ia2`.

### 3.7 CLI and configuration

`soos-lights [--port N] [--ipv6] [--server-uid U] [--reduce-motion]`, plus the
`SOOS_REDUCE_MOTION=1|0` environment variable, with the precedence of `Docs/LOCKSCREEN_WIDGET.md`
§8. The only configuration file is the optional per-device override file
`$XDG_CONFIG_HOME/soos/lights.toml` (§3.4; Revision 9). Exit codes:
- 0 on a signal;
- 78 on a bad argument, or when the runtime directory is unusable;
- 1 on an unrecoverable internal error, after the restore.

`soos-lights probe …` is the P1 subcommand (§3.9). It is in the binary, but the unit never runs it.

### 3.8 Units and NixOS

`packaging/soos-lights.service` (user unit), and the same content in `nix/module.nix`:

```ini
[Unit]
Description=soos intruder alarm lights (OpenRGB)
After=graphical-session.target
[Service]
Type=exec
ExecStart=<bindir>/soos-lights
Restart=on-failure
RestartSec=2
RestartPreventExitStatus=78
NoNewPrivileges=yes
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6
IPAddressDeny=any
IPAddressAllow=localhost
LockPersonality=yes
MemoryDenyWriteExecute=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
SystemCallArchitectures=native
SystemCallFilter=@system-service
SystemCallErrorNumber=EPERM
UMask=0077
[Install]
WantedBy=default.target
```

- **No device access is needed:** the OpenRGB server owns hidraw. The unit adds no
  `DeviceAllow`/`PrivateDevices`. User units cannot enforce them without user namespaces, and the
  project deliberately avoids `Private*`/`Protect*` in user units (#593/#596). The process opens no
  device node by design (invariant: no `/dev/` literal in the crate).
- **`IPAddressAllow`/`IPAddressDeny` in a user unit** need cgroup BPF, which a user manager may not
  be allowed to attach. P1 checks it on the owner's host with `systemd-analyze --user security
  soos-lights` and a deliberate non-loopback connect attempt from a test build. Whatever the
  outcome, **the loopback-only address in code is the primary control** (§3.3); the unit settings
  are defence in depth, and the docs say which ones the host actually enforces.
- `nix/module.nix` adds `services.soos.lights.enable` (bool, default false, gated on
  `services.soos.enable` like the others), plus `services.soos.lights.port` (port, default 6742) and
  `services.soos.lights.reduceMotion` (bool, default false → no environment variable).
  - Its description says it needs `services.hardware.openrgb.enable = true` (or another OpenRGB SDK
    server on the port).
  - It adds entries to the NixOS `warnings` list (not assertions):
    - when `services.hardware.openrgb.enable` is false, because a user may run OpenRGB some other way;
    - when lights are enabled alongside `services.hardware.openrgb.enable` **and** the effective
      `config.systemd.services.openrgb.serviceConfig.ExecStart` does not contain the substring
      `--server-host` (Revision 10): a reminder that the server then listens on all interfaces.
      `ExecStart` may be a string or a list; the module flattens it with `lib.toList` and
      `lib.concatStringsSep " "`, and reads it with `lib.attrByPath`, defaulting to `""` so that
      evaluation never fails.

      The owner's override silences the warning. The P1 / E4-style `nix eval` check covers both
      cases (a warning present without the flag, absent with it).
- **OpenRGB host binding** (Revision 9). The soos module does **not** override the upstream
  `openrgb` unit. The upstream module has no host option, and an override from soos would fight
  every later change of that module. Instead, `Docs/NIXOS.md` and the option description give the
  owner's one-line override, as used on the owner's host:

  ```nix
  systemd.services.openrgb.serviceConfig.ExecStart = lib.mkForce
    "${config.services.hardware.openrgb.package}/bin/openrgb --server --server-port ${toString config.services.hardware.openrgb.server.port} --server-host 127.0.0.1";
  ```

  Either way the client works, because §3.3 accepts the `0.0.0.0` and `::` listeners. Loopback
  binding is recommended, and the firewall is the fallback.
- **Host note (docs, not code):** OpenRGB's default host is `0.0.0.0`, all interfaces
  (`NetworkProtocol.h:30`). Recommend `--server-host 127.0.0.1`; otherwise make sure the firewall
  does not open 6742. The NixOS firewall is on by default, and neither module opens the port. Anyone
  who can reach the port can drive the lights; that is a property of OpenRGB, not of soos.

### 3.9 Prototype first (P1, run by the coordinator on the owner's host after the rebuild)

`soos-lights probe` (read-mostly; it flashes only the device it is asked to):
- `soos-lights probe list`: protocol version and every device (index, type, mode names and flags,
  LED count, zone names, identity and `id_stable` hashes; never serials or locations).
  - `--capture DIR --redact` saves each raw `REQUEST_CONTROLLER_DATA` reply as a test fixture.
    `--redact` blanks the **serial and location** strings and fixes every size field. Product, zone,
    mode and LED names are kept.
  - Committing the owner's fixtures needs the owner's recorded approval (walkthrough). They still
    disclose his hardware models and layouts.
- `soos-lights probe flash --device N --pattern strobe|pulse|steady --seconds 10`:
  - snapshot the device, run the pattern, and restore it;
  - print only server-side errors. Revision 9: no round-trip statistics, which would measure
    nothing (§3.3).
- **Visual decision** (Revision 9). The coordinator and the owner watch each device at `strobe`,
  then at `pulse`. There is no camera automation. When a device's strobe looks merged or erratic,
  the owner adds a `pulse` or `steady` override for its identity hash in `lights.toml` (§3.4). The
  choice per device is recorded in the walkthrough.
- P1 also records:
  - the IP-filter check of §3.8;
  - **`systemd-analyze --user security soos-lights`**: the lines for `MemoryDenyWriteExecute`,
    `SystemCallFilter` and `RestrictAddressFamilies` (seccomp, expected to apply in a user manager)
    and `IPAddressDeny`/`IPAddressAllow` (cgroup BPF, which may not), plus a deliberate
    non-loopback connect from a test build;
  - the OpenRGB listener actually seen in `/proc/net/tcp`, before and after the owner's
    `--server-host 127.0.0.1` override;
  - whether each device's Direct mode survives a power cycle (`AUTOMATIC_SAVE`);
  - an end-to-end run: a dry signal file written by hand (as in E5), all devices flash and then
    restore.

### 3.10 Threat model

| # | Threat | Handling |
|---|---|---|
| L1 | Any local process can already drive the lights through the OpenRGB server | Accepted: a property of OpenRGB; soos adds nothing a local process could not do |
| L2 | Forged signal file (same uid) | At most 35 s of flashing per write (the v2 rule); a nuisance only; same trust class as T2 and V2 |
| L3 | Hostile local server (another user bound 6742) | The listener-owner check over `tcp` and `tcp6` (every LISTEN on the port owned by `expected_server_uid` 0) refuses it; the bounded, defensive codec (§3.3, property tests) means garbled data can only cause a device to be skipped, never a panic, an unbounded allocation or a hang (every read has a deadline) |
| L4 | Lights left red or in Direct after a crash | Restore record replay at startup, within 1 h; the reboot limit is recorded (§3.5) |
| L5 | Device flash wear or persistence | `SAVEMODE` is never sent; the `AUTOMATIC_SAVE` limit is recorded (P1) |
| L6 | Network exposure | OpenRGB itself listens on `0.0.0.0` by default (`NetworkProtocol.h:30`): the docs recommend `--server-host 127.0.0.1`, otherwise the firewall; soos connects loopback-only in code; `IPAddressAllow=localhost` where enforced; `soos-remote` stays `AF_UNIX`-only; no secret on the wire (the client name only) |
| L7 | Privacy | Logs carry device indexes and fixed texts; never names, serials or locations; the record stores identity hashes |
| L8 | Photosensitivity | Same as Q9: room lighting may strobe at about 8.3 Hz inside a burst; `SOOS_REDUCE_MOTION=1` or `services.soos.lights.reduceMotion` gives 1 Hz; warning in the docs |

### 3.11 Test contract (Part 3)

`crates/lights/tests/`, with a **fake OpenRGB server**: a test helper on `127.0.0.1:0` that serves
scripted controller blobs, records every packet, and can delay, drop, garble or close.

1. Codec:
   - header round-trip;
   - each request encodes byte-exact (fixtures); in particular the leading `u32` size field of
     `UPDATELEDS` and `UPDATEMODE` equals the header's `data_size` (otherwise OpenRGB closes the
     connection, `NetworkServer.cpp:727-743`, `:833-850`);
   - `REQUEST_CONTROLLER_DATA` v3 and v4 parse the P1 fixtures, plus a synthetic Legion-like device
     with 4 zones, a matrix, Direct and Static;
   - a mode record re-encodes byte-identically.
2. **Property tests (proptest):**
   - any byte string as a reply → `Ok` or a typed `Err`, never a panic, and allocation never above
     the bound (a counting allocator is not needed; the bounds are checked before every
     `Vec::with_capacity`);
   - a mutated valid blob (truncation, length inflation, wrong counts) → `Err`;
   - encode then parse round-trips for generated devices within the bounds.
3. Bounds:
   - each limit of §3.3 at N accepted and N+1 refused, using values a real frame can carry: the
     matrix pair is 16 381 accepted (`matrix_len` 65 532) and 16 382 not framable, so it is refused
     through the `u16` length;
   - `matrix_len` values other than 0 or `8 + 4·h·w` are refused (`7`, `8 + 4·h·w ± 4`, 9);
   - `data_size` above 1 MiB is refused before reading.
4. Transport:
   - connect to a closed port → error within 500 ms;
   - a silent server → a reply timeout within 2 s;
   - a server that trickles one byte every 900 ms still fails at the **absolute** 2 s deadline;
   - 16 unsolicited packets are skipped and the 17th fails;
   - the address is always loopback (a static invariant plus a unit test of the address builder for
     both families).
5. Server owner check, with synthetic `/proc/net/tcp` and `tcp6` texts. Accepted with uid 0:
   - `0100007F:1A56`;
   - `00000000:1A56` (the upstream NixOS default);
   - `tcp6` `::1` (`00000000000000000000000001000000:1A56`);
   - `tcp6` `::`;
   - the two v4-mapped forms.

   Refused:
   - any LISTEN on 1A56 owned by another uid, even when a root one also exists (in either file);
   - no listener;
   - a non-LISTEN state only;
   - malformed lines;
   - over-long input.
6. Mode choice:
   - Direct preferred over another per-LED mode;
   - the Static fallback pulses at 1 Hz;
   - 0 LEDs → skipped;
   - `SETCUSTOMMODE` is used only when no mode qualifies and LEDs exist;
   - brightness is set to the maximum.
7. Strobe:
   - with an injected clock, the frames sent to the fake server follow `steps(false)`: red on even
     steps, black on odd, intervals 60/60/60/60/60/460;
   - `steps(true)` gives 500/500;
   - two devices stay in step (equal step boundaries);
   - a late wake skips to the current step and sends no catch-up burst.
8. Server guard and overrides (Revision 9):
   - an I/O error or a server-closed connection (simulating the size refusal) → one reconnect and
     retry, then dropped; the device is still restored;
   - one stalled device connection does not delay another device's frames (timestamps);
   - a `lights.toml` `pulse` override makes that device follow `steps(true)` while the others
     strobe, and a `steady` override sends one red frame and nothing until the end;
   - a valid hash that matches no connected device is ignored; exit 78 on malformed TOML, a non-hex
     or wrong-length key, a bad value, an unknown top-level key, more than 32 entries, a symlink, a
     group-writable file, or 16 KiB + 1; a 0644 file is accepted;
   - **an override survives a location change** (Revision 10): the fake server serves the same
     device first with location `HID: /dev/hidraw3`, then, after a simulated re-plug,
     `HID: /dev/hidraw7`. The `pulse` override keyed by `id_stable` applies both times. With two
     connected devices sharing the hash, it applies to neither and one WARN is written;
   - `strobe` on a mode-colour device is treated as `pulse`;
   - there is no round-trip-based downgrade anywhere (static check: no `REQUEST_CONTROLLER_COUNT`
     inside the driver loop).
9. Lifecycle:
   - live → activation (snapshot, record written **before** the first `UPDATEMODE`, packet order
     asserted);
   - expiry → restore (`UPDATEMODE` previous, `UPDATELEDS` previous colours, re-read) and the record
     deleted;
   - an **injected stop flag** raised during the flash → restore, then a clean return;
   - the real `signal-hook` wiring is tested in its **own test binary**
     (`tests/signal_wiring.rs`, one test), which raises SIGTERM at itself, so no process-wide
     handler affects the parallel tests;
   - a panic in a driver → restore of all devices.
10. Restore record:
    - 0600, atomic, never following a symlink, bounded read;
    - replay at startup matches by identity across an index shuffle and skips vanished devices;
    - a re-plugged device (location changed) is matched by `id_stable` when unique, and skipped when
      two devices share it;
    - a record with another `protocol` is not replayed (it is kept until its age limit);
    - the hex mode field and the colour arrays round-trip and are bounded;
    - older than 1 h → dropped with a WARN;
    - a failed restore keeps the record and retries;
    - a record write failure → no device touched.
11. Signal:
    - not live, v1, expired or forged-long (`until` far in the future) files never activate, or
      deactivate within 35 s of `refreshed`;
    - the heartbeat keeps the activation without restarting the burst.
12. `soos-intruder` additions: `read_alarm_signal` (owner, mode, symlink, FIFO, size) and `steps`
    (sum 760; reduced 1000).

Invariants (`tests/invariants/src/lights_contract.rs`, new module):
- the crate `#![forbid(unsafe_code)]`, in the forbid list;
- the dependency set is exact (`soos-intruder`, `serde`, `serde_json`, `thiserror`, `signal-hook`,
  `sha2`, `nix`, `libc`, `toml`), each `{ workspace = true }`; `Cargo.lock` gains no new package (the
  invariant compares the lock's package names before and after only through `cargo deny`, so this
  item is a review check in the PR body); nothing depends on `soos-lights`;
- the only `TcpStream::connect_timeout` / `connect` call sites take an address from the loopback
  builder; no `ToSocketAddrs` on a string; no `0.0.0.0`; no `/dev/` literal; the literal
  `SAVEMODE` id `1102` is never encoded;
- `soos-remote`'s unit and code stay `AF_UNIX`-only (the existing remote contracts are unchanged);
- `packaging/soos-lights.service` carries the §3.8 lines; `nix/module.nix` has `lights.enable`,
  `port` and `reduceMotion` and the OpenRGB warning;
- `Docs/LIGHTS_CRATE.md` exists; the AGENTS.md and ARCHITECTURE.md workspace trees list `lights/`;
- install and uninstall scripts and packaging list the binary (existing packaging invariants,
  extended additively).

Migrations:
- `tests/invariants/src/intruder_alarm_contract.rs::test_ia1b_only_remote_and_gui_depend_on_intruder`
  gains `crates/lights` as an allowed dependent. Why: the ADR line of §3.13; the same precedent as
  the GUI. Assertion otherwise unchanged.
- `test_business_crates_forbid_unsafe_code`: +1 crate (additive).
- Packaging and install invariants that enumerate the binaries: +1 entry each (additive).

Host evidence:
- E12: the P1 report: the device list, the visual decision per device and its overrides, the
  `systemd-analyze --user security` lines, the IP-filter result, the observed listener, and
  `AUTOMATIC_SAVE` per device;
- E13: a real alarm. Every device flashes in step with the screen vignette and keeps flashing after
  the siren (Part 2b), then restores its exact previous lighting at unlock or disarm;
- E14: `kill -9 soos-lights` during a flash → restart restores within `RestartSec + RESTORE_DEADLINE`;
- E15: `systemctl --user stop soos-lights` during a flash → restored before exit.

### 3.12 Matrix rows

| Row | Requirement | Tests |
|---|---|---|
| ITA36 | OpenRGB SDK codec: exact encoding, bounded defensive parsing, property tests | 1–3 |
| ITA37 | Loopback-only transport with absolute deadlines; listener-owner check over `tcp` and `tcp6`, every listener on the port owned by the expected uid | 4, 5, invariant |
| ITA38 | Every usable device strobes red in step (Direct, Static pulse, skip), with reduced motion | 6, 7, E13 |
| ITA39 | Server guard (retry once, drop, still restore); optional per-device override by identity; a failing device never blocks another; no device-rate measurement | 8, E12 |
| ITA40 | Snapshot before the first change; restore on expiry, SIGTERM and panic; replay after a crash | 9, 10, E14, E15 |
| ITA41 | Activation only by a live v2 signal; fail-off within 35 s of the last refresh | 11 |
| ITA42 | Crate isolation, unit sandbox, NixOS option, `soos-remote` stays `AF_UNIX` | invariants |

### 3.13 Docs and ADR

- `Docs/LIGHTS_CRATE.md` (new): purpose, the SDK subset, bounds, the threat model, restore, the CLI,
  the unit, P1, and the photosensitivity warning.
- `Docs/REMOTE_COMPANION.md` §2n "Intruder alarm": the lights (an optional separate service; the
  same flash lifetime as the vignette; restore).
- `Docs/NIXOS.md`: a new section "soos-lights": the options, the dependency on
  `services.hardware.openrgb.enable`, the port and firewall note, and the IP-filter result from P1.
- `AGENTS.md` and `AI/ARCHITECTURE.md` workspace trees (`lights/`); the project-facts crate map.
- `AI/VERIFICATION_MATRIX.md` (ITA36–ITA42); walkthrough; the PR body states the `cargo build
  --timings` critical path before and after.
- **ADR**: a new entry, `[2026-12-12] Intruder Alarm Lights Through OpenRGB in the New soos-lights
  Crate (GitHub #743 part 3; matrix ITA36–ITA42)`:
  > *Decision*: a separate user service `soos-lights` (new crate, `#![forbid(unsafe_code)]`, no
  > Tokio; workspace dependencies only: `soos-intruder`, `serde`, `serde_json`, `thiserror`,
  > `signal-hook`, `sha2`, `nix`, `libc`, `toml`; no new `Cargo.lock` entry) reads the
  > v2 alarm signal and, while it is live, strobes every device of the local OpenRGB SDK server red
  > with `soos_intruder::strobe::steps`. It uses Direct (per-LED) modes, falls back to a 1 Hz pulse
  > through a mode colour, and skips the rest.
  >
  > *Transport and client*: an in-house minimal SDK client (protocol 3–4; packet ids 0, 1, 40, 50,
  > 1050, 1100, 1101; never `SAVEMODE`), bounded and defensive. TCP to loopback only, port
  > configurable, deadlines on every operation. The listening socket must belong to
  > `expected_server_uid` (default root): every LISTEN entry on the port in `/proc/net/tcp` and
  > `tcp6`, whether on loopback or on the OpenRGB default `0.0.0.0` / `::`. Loopback binding of the
  > server (`--server-host 127.0.0.1`) is recommended and documented; the soos NixOS module does not
  > override the upstream unit. `soos-remote` stays `AF_UNIX`-only. The unit adds
  > `AF_INET`/`AF_INET6` and `IPAddressAllow=localhost` where the user manager enforces it.
  >
  > *Restore*: a snapshot of each device's mode and colours in a 0600 runtime record written before
  > the first change; restore on expiry, SIGTERM and panic; replay at startup within one hour,
  > matched by identity hash (location-free fallback when unique) and protocol version. *Health*:
  > OpenRGB writes the hardware asynchronously and merges updates, so no device rate is measured.
  > Every per-LED device is strobed; a server error or a closed connection gives one retry, then the
  > device is dropped (and still restored). An optional per-device override (`strobe`, `pulse` or
  > `steady`, by identity hash, in `lights.toml`) is chosen by the owner after a visual check (P1).
  >
  > *Limits*: any local process can drive the lights through OpenRGB; a forged signal flashes for at
  > most 35 s; a reboot during a flash loses the record (auto-saving firmware may keep the alarm
  > colours); photosensitivity as Q9. Replaces the ITE hidraw adapter draft of Part S.
- Part S: its PR 3 bullet now points to Part 3.

### Revision 9 (Part 3): resolution of the plan evaluation of 2026-12-12

| Finding | Resolution |
|---|---|
| 1 (MAJOR) health premise | OpenRGB 1.0rc3 writes asynchronously and merges (`RGBController.cpp:2051-2061`, `:2111-2142`). The round-trip downgrade and P1's p95 rule are dropped. Only the server guard remains (retry once, drop, still restore). Every per-LED device strobes. An optional per-device `strobe`/`pulse`/`steady` override by identity hash in `lights.toml`, chosen after a visual P1 check (no camera automation). Test 8, ITA39 and the ADR are rewritten |
| 2 (MAJOR) listener check | Accepts `127.0.0.1`/`0.0.0.0` in `tcp` and `::1`/`::`/v4-mapped in `tcp6` (hex spelled out); every LISTEN entry on the port, in both files, must belong to the expected uid; test 5. Docs: OpenRGB's default host is `0.0.0.0` (`NetworkProtocol.h:30`). `--server-host 127.0.0.1` is recommended. The soos module documents the owner's override and warns, and never overrides the upstream unit |
| 3 (MAJOR) dependencies | Exact set `soos-intruder, serde, serde_json, thiserror, signal-hook, sha2, nix, libc`, all existing workspace dependencies; no base64 (hex mode, `u32` arrays); no new `Cargo.lock` entry; invariant and ADR updated |
| 4 size field | Byte-exact size fields (test 1); a closed connection is a device error (§3.3, §3.4) |
| 5 matrix | `matrix_len` is 0 or `8 + 4·h·w`; `MAX_MATRIX_CELLS` = 16 381; realizable test values (test 3) |
| 6 record robustness | The record stores `protocol`, and replay requires equality; `id_stable` fallback when unique (test 10) |
| 7 deadlines and tests | An absolute 2 s reply deadline (test 4); test 9 uses an injected stop flag; the `signal-hook` wiring is tested in its own binary |
| 8 fixtures | `--redact` blanks serial **and** location; product names kept; the owner's approval is recorded before committing |
| 9 wording | The install script installs the unit disabled (QL2); NixOS `warnings` list; P1 records `systemd-analyze --user security` (seccomp and MDWE versus cgroup BPF) |
| — | Every "from memory" caveat is replaced by citations to the OpenRGB 1.0rc3 sources (`NetworkProtocol.h`, `NetworkServer.cpp`, `RGBController.cpp`, `cli.cpp`) |

### Revision 10 (Part 3): resolution of the second plan evaluation of 2026-12-12

| Finding | Resolution |
|---|---|
| 1 (MAJOR) `toml` dependency | Added to the §3.1 set (existing workspace dependency, `Cargo.toml:76`), the exact-set invariant and the ADR; still no new `Cargo.lock` entry |
| 2 override key | `lights.toml` keys are the location-free `id_stable`, applied only when unique among connected devices; test 8 adds a location change (re-plug) and an ambiguous pair |
| 3 read rule | No symlink, owned by the user, `mode & 0o022 == 0` (exact 0600 not required), ≤ 16 KiB; exit 78 for malformed TOML, a non-hex or wrong-length key, a bad value, an unknown key, too many entries or a file-safety failure; a valid hash with no device is ignored (§3.4, test 8) |
| 4 NixOS warning | Fires only when the effective openrgb `ExecStart` lacks `--server-host` (§3.8) |
| Evaluator round 3 MINOR (APPROVED) | Reading note: in §3.4 the `lights.toml` rule is the Revision 10 rule (no symlink, user-owned, not group/other-writable, 0644 accepted, ≤ 16 KiB), not "mode 0600"; in §3.9 and the ADR, the per-device override key is the location-free `id_stable` hash (the full identity hash stays the key of the restore record only). The developer writes the docs with these terms. |

### 3.14 Open questions for the owner

- **QL1.** A device with only a mode colour (the Static fallback) pulses at 1 Hz instead of strobing.
  Acceptable? (Default: yes.) **Owner, 2026-12-12: yes, Static-only devices pulse red at 1 Hz.**
- **QL2** (wording fixed in Revision 9). `scripts/install.sh` installs the user unit **disabled**,
  and no setup path enables it; the owner enables it by hand or with the NixOS option. Should a
  future setup step offer it? (Default:
  no; opt-in, documented.) **Owner, 2026-12-12: no, `scripts/setup.sh` never enables it by default.**

---

## Part S — Seam for PR 2 (screen vignette) and PR 3 (Legion ITE RGB): specified, not implemented

- Timing comes only from `soos_intruder::strobe`: 3 flashes of 60 ms on and 60 ms off, then a 400 ms
  pause, a 760 ms period (about 8.3 Hz inside a burst). Q9: kept on the vignette edges, with the
  photosensitivity limit (WCAG 2.3.1) recorded. The clear centre reduces the risk but does not remove
  it.
- PR 2/3 add `trait AlarmLight { fn start(&self) -> Result<(), LightError>; fn stop(&self); }`, driven
  by the engine at `RingStarted` and at every end. Each adapter owns its restore guarantee (snapshot
  before the first change, restore on every end path and after a crash). **PR 3 is specified in
  Part 3:** a separate `soos-lights` service that drives every device through the OpenRGB SDK
  server. It replaces the ITE `048d:c193` / `048d:c197` hidraw adapter drafted here.
- **The screen part is specified and delivered in Part 2** (it supersedes the draft below where they differ: wall-clock `started_unix_ms`/`until_unix_ms` instead of `started_monotonic_ms`).
- **The screen is a red edge vignette with a transparent centre.** The password field stays usable.
  - `ext-session-lock-v1` lets no other client draw over a locked session, so the **locker draws it**.
  - `soos-remote` will expose a runtime file `$XDG_RUNTIME_DIR/soos-intruder-alarm.json`
    (`{"v":1,"ringing":bool,"started_monotonic_ms":u64}`, 0600; written at start and end; stale
    after 35 s).
  - Readers: `soos-lockstatus` (`--watch` field `alarm`, `--alarm-frame`), `soos-lock-widget`, and a
    documented QML snippet.
  - The daemon's `LockState` channel is not extended.
- Locker coverage (Q10):

| Locker | Fidelity |
|---|---|
| Owner's quickshell scene (`mono-lock-scene`) | exact: `FileView` + 60 ms `Timer` + gradient frame; QML snippet in `Docs/LOCKSCREEN_WIDGET.md` |
| swaylock-plugin + `soos-lock-widget` | exact, to be prototyped for CPU cost |
| hyprlock | approximation: the `image` `reload_time` is in whole seconds, so about a 1 s pulse or a static vignette; prototype first |
| others | none (sound, push and card unaffected) |

---

## Part 4 — Vignette for other lockers and small follow-ups

Base: `main` at `df9d673` (parts 1a–3 merged, #815 included; signal v2 with a 10 s heartbeat, live
until `refreshed + 35 s`). Branch `feat/intruder-lockers`. This part delivers the follow-ups of §2.9 and
Part S that are not lights: the `alarm` field of `soos-lockstatus`, the vignette of
`soos-lock-widget` and the hyprlock approximation, plus the review fixes recorded by PR #815.

Placement note: Part 3 (`soos-lights`, PR #815) is inserted before Part S. This part sits after
Part S so that the two edits of this file never touch the same lines.

### 4.0 Base: Part 3 (#815) is merged

- #815 merged as `df9d673`. `main` has both items Part 4 builds on, defined in Part 3 §3.6:
  - `pub fn read_alarm_signal(dir: &Path, uid: u32) -> Option<AlarmSignal>`: `O_NOFOLLOW |
    O_NONBLOCK | O_CLOEXEC`, a regular file owned by `uid`, not group- or other-writable, at most
    `MAX_ALARM_SIGNAL_BYTES`, `None` on any error (`crates/intruder/src/alarm_signal.rs:122-139`);
  - `pub fn steps(reduced: bool) -> &'static [(bool, u64)]`: `[(on,60),(off,60),(on,60),(off,60),
    (on,60),(off,460)]`, or `[(on,500),(off,500)]` when reduced (`crates/intruder/src/strobe.rs`).
- #815 merged **without** the review fixes: `crates/lights/src/sdk/owner.rs` still has
  `MAX_PROC_LINES = 4096` and a whole-table `read_table`; `business_crates` has 31 entries with the
  comment `(29 -> 30)`; project-facts still says "(30 crates" without `lights`. PR 4a carries all of
  them **unconditionally** (§4.5): R-1, M3, test 32 and §4.5.2.

### 4.1 Facts established by reading the code and the hyprlock sources

- **F4-a. `soos-lockstatus` today** (`crates/lockstatus`, about 1,300 lines of `src`):
  - `args.rs`: an `ArgGroup` `mode` that requires exactly one of `--once` and `--watch`;
    `--remote-view` requires `--watch`.
  - `main.rs`: a silent panic hook; `--once` always exits 0, never writes to stderr, and a usage
    error with `--once` prints nothing.
  - `poll.rs`: `watch_with_keys(poller, out, keep_running, WatchKeys)` writes one JSON line per
    change and sleeps the poller delay, which backs off to 1, 2 and 4 s while the daemon fails.
  - `format.rs`: `json` writes exactly `state`, `available`, `sequence`. The GNOME Shell extension
    accepts **exactly** these three keys (ADR 2026-10-17 item 4), and with `--remote-view` exactly
    four (`Docs/LOCKSCREEN_WIDGET.md` §6). A new key must therefore be opt-in.
  - `shared.rs`: `runtime_dir_is_private(dir, uid)` (absolute, owned by `uid`, `mode & 0o077 == 0`).
  - Dependencies are pinned by `test_lka12_dependency_allow_lists`: exactly `soos-protocol`, `nix`,
    `getrandom`, `thiserror`, `clap`.
- **F4-b. `soos-lock-widget` today** (`crates/lock-widget`, about 1,650 lines of `src`):
  - one opaque ARGB8888 buffer per output (a second only while the compositor holds the first),
    brand blue background, no seat, `Layer::Background`, `KeyboardInteractivity::None`;
  - a buffer is painted fully once, then only the widget box (`Layout::widget`) is repainted and
    damaged; a 33 ms calloop timer runs only while the scene animates;
  - the widget box sits around 78 % of the height and reaches about 91 % at 1080p (ring centre at
    0.78 H, label and remote-view line below it). **It overlaps the bottom vignette band**, which
    starts at `H - 0.18 * min(W, H)` (82 % of H at 1080p). `paint_widget` fills the box with the
    background first, so a naive vignette would be erased inside the box at every widget repaint;
  - `FrameSpec` and `WatchKeys` are built as struct literals or matched in existing tests, so new
    fields or variants there would break immutable tests. Part 4 adds new types instead.
  - Dependencies are pinned by the same test: exactly `soos-lockstatus`, `smithay-client-toolkit`,
    `clap`.
- **F4-c. hyprlock 0.9.5** (the owner's installed version; sources read from
  `nix build --no-link --print-out-paths nixpkgs#hyprlock.src` =
  `/nix/store/vasmyd4jgqidz9czmzx81iin906d04ks-source`, `VERSION` = `0.9.5`):
  - `image` and `background` reload in **whole seconds**:
    `src/renderer/widgets/Image.cpp:70-76` (`plantTimer`: `reload_time == 0` means every **hour**,
    `> 0` means `std::chrono::seconds(reloadTime)`), and the same in
    `src/renderer/widgets/Background.cpp:299-304`. The defaults are in
    `src/config/ConfigManager.cpp:290-300` (`image`: `size` 150, `border_size` 4, `reload_time`
    -1, `zindex` 0).
  - The image timer is planted **after** each callback (`Image.cpp:20-25`; `Timer.cpp:3-10`:
    `expires = now + 1 s`), so the reload period is 1 s + the command's run time + loop latency,
    not exactly 1 s. Sampled against a 2000 ms wall-clock parity, the blink periodically shows a
    2 s on or 2 s off phase, and two outputs can be up to about 1 s apart.
  - `reload_cmd` runs through `spawnSync` (`src/helpers/MiscFunctions.cpp:145-156`, `/bin/sh -c`)
    from `CImage::onTimerUpdate` (`Image.cpp:27-57`). Timers are processed on the **main loop**
    (`src/core/hyprlock.cpp:458-482`, `processTimers()`), so the command blocks hyprlock's
    rendering for as long as it runs.
  - `Image.cpp:35-45`: an **empty** command output returns early and **keeps the previous image**.
    A new path triggers a reload; the same path reloads only when its mtime changes
    (`Image.cpp:48-57`). An invalid new texture keeps the old asset (`onAssetUpdate`). Both are
    "keep the last frame" behaviours: a failing command can freeze whatever was shown last.
  - The image is drawn at `size` pixels on its **shorter side**, the texture scaled by
    `max(size / tex_w, size / tex_h)` (`Image.cpp:150-160`): a texture with the output's aspect
    ratio and `size` = the output height covers the output.
  - Images are decoded by hyprgraphics 0.5.1, which links librsvg (`SVG::createSurfaceFromSVG` in
    `libhyprgraphics.so.0.5.1`): **SVG is supported**. There is no animation path in `Image.cpp`
    (no APNG or GIF frames).
  - `label` `cmd[update:N]` has **millisecond** granularity (`src/renderer/widgets/IWidget.cpp:253-276`,
    `Label.cpp:56-59`), but it renders **text** only, through an asynchronous text resource that
    skips an update while the previous one is pending (`Label.cpp:30-35`), and it spawns
    `/bin/sh` at every tick. The existing invariant `test_lka12_hyprlock_snippet_polls_once_at_two_hertz_or_slower`
    keeps soos labels at 500 ms or slower.
  - Widgets are sorted by `zindex` with an **unstable** sort (`src/renderer/Renderer.cpp:396`):
    the order of widgets of equal `zindex` is not specified.
  - `absolutePath` expands a leading `~` and resolves symbolic links
    (`MiscFunctions.cpp:16-31`).
- **F4-d. CPU prototype of the vignette** (offline, `rustc -C opt-level=3`, Intel Core Ultra 9
  275HX, one core; program kept in the session scratchpad, numbers recorded here). One repaint
  of the four bands, alternating on and off; 6 edges per 760 ms burst = 7.9 repaints per second:

  | Output | Band (px) | Precomputed strips, per repaint | CPU at 7.9/s | Per-pixel blend, per repaint | CPU at 7.9/s | Cache bytes |
  |---|---|---|---|---|---|---|
  | 1920×1080 | 194 | 0.10 ms | 0.08 % | 7.6 ms | 6.0 % | 151 KB |
  | 2560×1600 | 288 | 0.24 ms | 0.19 % | 15.1 ms | 11.9 % | 333 KB |
  | 3840×2160 | 389 | 0.50 ms | 0.39 % | 29.7 ms | 23.5 % | 607 KB |

  The precomputed design (§4.3.3) is therefore mandatory; a per-pixel float blend at every edge is
  refused. The compositor's upload of the damaged bands is not in these numbers; host evidence
  E-W2 measures it.

### 4.2 `soos-lockstatus` (PR 4a)

#### 4.2.1 Dependency

`soos-lockstatus` gains `soos-intruder = { workspace = true }`. It is the **only** new consumer of
`soos-intruder`: `soos-lock-widget` reads the alarm through `soos_lockstatus::alarm` and keeps its
exact dependency set. Rationale: one source of truth for the reader rule (`AlarmSignal::is_live`)
and the strobe table (`strobe::steps`), as §2.2 already promised ("later `soos-lockstatus` and
`soos-lock-widget`"); a copy of the rule in `soos-lockstatus` is refused. `soos-intruder` brings
`serde`, `serde_json`, `thiserror` and `libc`, all already in `Cargo.lock`. Migrations M1 and M2
(§4.6).

#### 4.2.2 New module `crates/lockstatus/src/alarm.rs` (pure except `alarm_live` and `unix_now_ms`)

```rust
//! Intruder alarm signal for the lock-screen adapters (GitHub #743 part 4): the reader rule of
//! `soos_intruder::alarm_signal`, the vignette geometry shared by soos-lock-widget and the
//! hyprlock SVG frames, and the hyprlock blink phase. Reads one file; never writes.

pub use soos_intruder::alarm_signal::ALARM_SIGNAL_FILE_NAME;
pub use soos_intruder::strobe::steps as strobe_steps;

// The constant lines below keep exactly these shapes: `tests/invariants` reads them as text.
pub const VIGNETTE_BAND_FRACTION: f32 = 0.18;
pub const VIGNETTE_EDGE_ALPHA: f32 = 0.85;
pub const VIGNETTE_RGB: (u8, u8, u8) = (255, 0, 0);
/// Re-read period of the signal file in `--watch --alarm` and in soos-lock-widget.
pub const ALARM_WATCH_POLL_MS: u64 = 500;
/// hyprlock blink: on during the first half of every period (0.5 Hz).
pub const HYPRLOCK_BLINK_PERIOD_MS: u64 = 2000;
/// Documented upper bound of one `--alarm-frame` run (it blocks hyprlock's main loop).
pub const ALARM_FRAME_EXIT_BUDGET_MS: u64 = 50;
/// Largest side of a generated SVG frame (the widget's MAX_SURFACE_DIM).
pub const MAX_FRAME_DIM: u32 = 8192;
/// Longest `--on-path` / `--off-path`.
pub const MAX_FRAME_PATH_BYTES: usize = 1024;
/// Upper bound of one generated SVG document, newline included.
pub const MAX_ALARM_SVG_BYTES: usize = 2048;

const _: () = assert!(HYPRLOCK_BLINK_PERIOD_MS >= 1000); // never faster than 1 Hz (WCAG 2.3.1)

/// Wall clock in unix ms; `None` before the epoch or on overflow.
pub fn unix_now_ms() -> Option<u64>;

/// Whether the intruder alarm wants the lights to flash now:
/// `runtime_dir_is_private(runtime_dir, uid)`, then `read_alarm_signal(dir, uid)`, then
/// `is_live(now)`. `false` when `now_unix_ms` is `None`, the directory is absent or not private,
/// or on any read or parse error (fail-off).
pub fn alarm_live(runtime_dir: Option<&Path>, uid: u32, now_unix_ms: Option<u64>) -> bool;

/// Band depth in pixels: `round(min(width, height) * VIGNETTE_BAND_FRACTION)`; 0 when either side
/// is 0. Clamped to `min(width, height) / 2` as a defensive bound (it never binds: 0.18 < 0.5).
pub fn vignette_band_px(width: u32, height: u32) -> u32;

/// Edge alpha at `depth_px` pixels from the edge, sampled at the pixel centre:
/// `VIGNETTE_EDGE_ALPHA * (1 - (depth_px + 0.5) / band_px)` for `depth_px < band_px`, else 0.
/// Always finite, in `[0, VIGNETTE_EDGE_ALPHA]`, non-increasing in `depth_px`.
pub fn vignette_alpha(depth_px: u32, band_px: u32) -> f32;

/// The hyprlock frame: `live && now_unix_ms % HYPRLOCK_BLINK_PERIOD_MS < HYPRLOCK_BLINK_PERIOD_MS / 2`.
pub fn hyprlock_frame_on(live: bool, now_unix_ms: u64) -> bool;

/// Parses `WxH`: ASCII digits only, no sign, no leading zero, a lowercase `x`, each side in
/// `1..=MAX_FRAME_DIM`, at most 9 bytes. `None` otherwise.
pub fn parse_frame_size(text: &str) -> Option<(u32, u32)>;

/// The SVG frame of `width` × `height` (§4.4.2): the four gradient bands when `on`, an empty
/// transparent document when off. `None` outside `1..=MAX_FRAME_DIM`. Deterministic bytes, at
/// most `MAX_ALARM_SVG_BYTES` with the trailing newline the CLI adds.
pub fn alarm_svg(on: bool, width: u32, height: u32) -> Option<String>;

/// Position in the step table (`strobe_steps(reduced)`) of a strobe that started at `origin_ms`
/// (monotonic ms of the caller's clock).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrobeCursor { origin_ms: u64, reduced: bool }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrobeStep {
    /// The light is on.
    pub on: bool,
    /// Absolute monotonic ms of the next edge: `> now_ms`, except at saturation, where it is
    /// `u64::MAX` (`>= now_ms`); the widget never reaches it (ms since its start).
    pub next_edge_ms: u64,
}

impl StrobeCursor {
    pub fn new(origin_ms: u64, reduced: bool) -> Self;
    /// `elapsed = now_ms.saturating_sub(origin_ms) % period`, then the step that contains it.
    /// A `now_ms` before `origin_ms` reads as the origin (on). For the full table, `on` equals
    /// `soos_intruder::strobe_on(Duration::from_millis(elapsed))` for every elapsed value.
    pub fn at(&self, now_ms: u64) -> StrobeStep;
}
```

Notes:
- `alarm_live` does not depend on the daemon: an unavailable daemon never hides a live alarm, and
  a live alarm never changes the scan state. The read is a bounded `O_NONBLOCK` open of a file of
  at most 256 bytes on tmpfs.
- The three `VIGNETTE_*` values are the values of the QML snippet of §12 (`0.18`,
  `Qt.rgba(1, 0, 0, 0.85)`). Invariant `ia4` ties them together as text (§4.6 test 25).
- `vignette_band_px` uses `f32` arithmetic on values of at most 8192. The clamp to `min / 2` is
  defensive only: `0.18 < 0.5`, so `round(0.18 · m) <= m / 2` for every `m` (1×1 gives 0 by
  rounding, 3×3 gives 1); it never changes a result.

#### 4.2.3 `--watch --alarm`

- New flag `--alarm` (requires `--watch`). Without it, nothing changes: plain `--watch` and
  `--watch --remote-view` write the same lines, byte for byte, even while the alarm is live.
- With it, every line ends with `,"alarm":true` or `,"alarm":false`, after `remote_view` when
  both flags are given. Key order: `state`, `available`, `sequence`, [`remote_view`], `alarm`.
  Example: `{"state":"idle","available":false,"sequence":0,"alarm":true}`.
- `alarm` is `alarm_live(...)` at the moment of the line. It is independent of `available`
  (unlike `remote_view`, which is `false` whenever the daemon did not answer).
- A change of `alarm` alone writes a line.
- New constant in `lib.rs`: `MAX_ALARM_JSON_LINE_BYTES: usize = 144`. The longest line
  (`awaiting_intent`, `available:false`, `sequence` `u64::MAX`, both optional keys) is 112 bytes with
  its newline.
- **Cadence.** The signal is re-read every `ALARM_WATCH_POLL_MS` (500 ms), whatever the daemon
  back-off. The daemon is still polled only when its own delay has elapsed (no extra daemon
  traffic). The loop sleeps `min(time to the next daemon poll, time to the next alarm read)`.
  Start and end latency of `alarm` in `--watch`: at most 500 ms plus the write.

New API (additive; `watch`, `watch_with_keys` and `WatchKeys` are unchanged and keep their tests):

```rust
/// Key set and alarm option of `--watch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WatchOptions { pub remote_view: bool, pub alarm: bool }

/// Poll seam of the watch loop: one daemon poll, its view and the delay before the next one.
/// `Poller` implements it with its existing `poll`; tests script views and delays exactly.
pub trait ViewSource {
    fn poll(&mut self) -> (LockView, Duration);
}
impl ViewSource for Poller { /* delegates to Poller::poll */ }

/// Clock seam of the watch loop (real: `Instant` and `std::thread::sleep`).
pub trait WatchClock {
    fn now_ms(&self) -> u64;
    fn sleep(&mut self, duration: Duration);
}
pub struct RealClock { /* Instant origin */ }

/// One `--watch` line (no newline) for `options`; `alarm` is ignored unless `options.alarm`.
pub fn json_with_options(view: &LockView, options: WatchOptions, alarm: bool) -> String;

/// `--watch` with options: daemon polls at the poller's delay, alarm reads (through `alarm`)
/// every ALARM_WATCH_POLL_MS when `options.alarm`, one line per change of the key tuple.
/// # Errors
/// The first write error; `Ok(())` once `keep_running` returns false.
pub fn watch_with_options<W: Write>(
    source: &mut dyn ViewSource,
    out: &mut W,
    keep_running: &dyn Fn() -> bool,
    options: WatchOptions,
    alarm: &dyn Fn() -> bool,
    clock: &mut dyn WatchClock,
) -> std::io::Result<()>;
```

`main.rs` calls `watch_with_options` for every `--watch` (with `alarm` off it behaves exactly like
`watch_with_keys`; test 9 proves it byte for byte).

#### 4.2.4 `--alarm-frame` (for hyprlock `reload_cmd`)

```
soos-lockstatus --alarm-frame --on-path <PATH> --off-path <PATH>
```

- Prints `<on PATH>` iff `hyprlock_frame_on(alarm_live(XDG_RUNTIME_DIR, current_uid, unix_now_ms()), now)`,
  else `<off PATH>`, written with `write_all` on a locked stdout (`print!`/`println!` stay
  forbidden in production code by `test_lka12_no_panic_or_print_macro_in_production_code`). No
  newline (hyprlock strips one anyway). Exit 0 always. Never writes to
  stderr. Never contacts the daemon. Never writes a file. Finishes within
  `ALARM_FRAME_EXIT_BUDGET_MS` (one `stat` of the runtime directory and one bounded read).
- Both paths are required. Each is non-empty, at most `MAX_FRAME_PATH_BYTES`, valid UTF-8, and
  contains no ASCII control character (so the output is one line). They are printed verbatim;
  hyprlock resolves `~` and symbolic links itself.
- **Fail-off, with one bounded exception.** Every error (no runtime directory, not private, no
  file, bad file, clock before the epoch) prints the off path. A panic is caught and prints the
  off path (cloned before the work starts).
- **A usage error** (missing or invalid path, unknown flag) prints **nothing** and exits 0, like
  `--once`: a configuration mistake never reaches hyprlock's log. Consequence, from F4-c: hyprlock
  then never loads any frame, so no vignette is ever shown (fail-off).
- `main.rs`: the "quiet usage error" rule of `--once` extends to `--alarm-frame`
  (`once_requested` becomes "`--once` or `--alarm-frame` present").
- `--reduce-motion` and `SOOS_REDUCE_MOTION` do not change `--alarm-frame`: the 0.5 Hz blink is
  already slower than the 1 Hz reduced pulse. Recorded in the limits table (§4.4.4).

#### 4.2.5 `--alarm-svg` (set-up helper, never run by a locker)

```
soos-lockstatus --alarm-svg on|off --frame-size <W>x<H>  > ~/.config/hypr/soos-alarm-on-1920x1080.svg
```

- Prints `alarm_svg(on, W, H)` followed by one newline (`write_all`, no print macro) and exits 0.
- `--frame-size` is required with `--alarm-svg` and only accepted with it.
- A usage error (bad size, missing value) prints clap's message on stderr and exits 2. This is a
  set-up command run by a person, not by hyprlock.
- It writes no file itself: the user redirects stdout to a file of their choice. The runtime path
  of `soos-lockstatus` therefore never writes outside its existing coordination file.

#### 4.2.6 Command-line summary

`ArgGroup` `mode` (required, exactly one): `--once`, `--watch`, `--alarm-frame`, `--alarm-svg`.

| Flag | Requires | Notes |
|---|---|---|
| `--alarm` | `--watch` | adds the `alarm` key |
| `--on-path`, `--off-path` | `--alarm-frame` | both required |
| `--frame-size` | `--alarm-svg` | required |
| `--format` | `--once` | unchanged |
| `--interval-ms`, `--remote-view` | `--watch` | unchanged |

### 4.3 `soos-lock-widget` vignette (PR 4b)

#### 4.3.1 Behaviour

- While `alarm_live` is true, every widget surface shows the red edge vignette of §12: four
  gradient bands `vignette_band_px(w, h)` deep, alpha `vignette_alpha(depth, band)` toward
  `VIGNETTE_RGB`, corners composed as two overlapping bands
  (`a = 1 - (1 - a_x)(1 - a_y)`), and the centre `[band, w - band) × [band, h - band)` untouched.
- The vignette flashes with `StrobeCursor` over `strobe_steps(prefs.reduced)`: the strobe ×3
  (60/60 ms ×3, then 460 ms off; 760 ms period) by default, the 1 Hz pulse (500/500 ms) with
  `--reduce-motion` or `SOOS_REDUCE_MOTION=1` (the widget's existing `resolve_motion_prefs`).
- **Burst origin** = the widget's monotonic ms when it first sees the signal live (as the QML
  snippet: a late read never starts mid-burst). A heartbeat that keeps the signal live never
  restarts the burst. A gap (not live, then live again) starts a new origin.
- **One strobe for all outputs**: one timer, one `draw_all` per edge, so every screen flashes in
  step.
- **Input: unchanged.** No seat is bound, the layer stays `Background` with
  `KeyboardInteractivity::None`; swaylock-plugin draws its indicator above the background, and the
  clear centre leaves it untouched. The existing invariant
  `test_lka12_widget_binds_no_seat_and_draws_a_background_layer` keeps guarding it.
- **Draw order inside a frame**: background, vignette (when on), then ring, star, label and the
  remote-view line. In the widget box (which overlaps the bottom band, F4-b), the vignette is
  repainted under the widget at every widget repaint, so the box never shows a blue rectangle
  inside a red band.
- The scan-state behaviour, the motion of the star and ring, and the idle rule "no timer when
  nothing moves" are unchanged **while the alarm is not live**. While it is live, the strobe timer
  runs (about 7.9 wake-ups per second; 2 per second reduced).

#### 4.3.2 Timers (`wayland.rs`)

- **Alarm read timer**: a calloop `Timer` every `ALARM_WATCH_POLL_MS` (500 ms), always armed. It
  calls `alarm_live(runtime_dir, uid, unix_now_ms())` on the main thread (bounded read, F4-a) and
  feeds `VignetteState::set_live`. On a change it requests a draw. It never draws when nothing
  changed. Latency: start ≤ 500 ms after the file is written; end ≤ 500 ms after the signal stops
  being live (expiry, idle write, deletion). The daemon poller thread and its back-off are
  untouched (the alarm never waits for the daemon).
- **Strobe timer**: armed only while live. Each firing draws the current step, then returns
  `TimeoutAction::ToInstant(started + next_edge_ms)`, an absolute deadline computed from the burst
  origin, so the steps never drift. When the state goes not live, the next firing paints off and
  returns `TimeoutAction::Drop`.
- The existing 33 ms animation timer is unchanged. When both timers fire close together each draws
  the full current state (idempotent).
- A frame where every buffer is still held by the compositor keeps today's retry rule (33 ms). The
  retried frame draws the state of its own time, so a flash can be **skipped**, never shifted.
  Documented limit.

#### 4.3.3 Precomputed vignette (`crates/lock-widget/src/vignette.rs`, new, pure)

```rust
/// Pure strobe state of the widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VignetteState { live: bool, cursor: Option<StrobeCursor>, reduced: bool }

impl VignetteState {
    pub fn new(reduced: bool) -> Self;                       // not live
    /// Returns whether the visible state may have changed. A live -> live update keeps the
    /// origin; not live -> live sets the origin to `now_ms`; live -> not live clears it.
    pub fn set_live(&mut self, live: bool, now_ms: u64) -> bool;
    /// On iff live and the cursor's step at `now_ms` is on.
    pub fn on(&self, now_ms: u64) -> bool;
    /// The next edge while live, `None` otherwise.
    pub fn next_edge_ms(&self, now_ms: u64) -> Option<u64>;
}

/// Colours of the vignette over BACKGROUND for one surface size, built once per size.
#[derive(Debug, Clone, PartialEq)]
pub struct VignetteCache {
    width: u32, height: u32, band: u32,
    /// `band` ARGB pixels: column colour at depth d of the side bands (also the row colour of
    /// the top and bottom bands outside the corners).
    edge: Vec<[u8; 4]>,
    /// `band × band` ARGB pixels: the corner tile, row = depth from the horizontal edge,
    /// column = depth from the vertical edge; the other three corners are its mirror images.
    corner: Vec<[u8; 4]>,
}

impl VignetteCache {
    /// `None` when either side is 0, the band is 0, or the size is over the layout budgets.
    pub fn for_size(width: u32, height: u32) -> Option<Self>;
    /// Exactly `4 * (band + band * band)` bytes.
    pub fn bytes(&self) -> usize;
    /// The four band rectangles (top, bottom, left, right; the side bands exclude the corners),
    /// the damage of a vignette edge.
    pub fn band_rects(&self) -> [Rect; 4];
}

/// Writes the vignette (`on`) or the plain background (`!on`) into the band pixels inside
/// `clip`. Row copies and fills only (`copy_from_slice`), no float maths per pixel; nothing
/// outside `clip` or the bands is written. A cache of another size writes nothing.
pub fn paint_vignette(canvas: &mut Canvas<'_>, cache: &VignetteCache, on: bool, clip: Rect);
```

`render.rs` gains (additive; `paint_full` and `paint_widget` keep their behaviour and tests, and
become `…_over(…, None)`):

```rust
/// `paint_full` with the vignette under the widget when `vignette` is `Some((cache, true))`.
pub fn paint_full_over(canvas: &mut Canvas<'_>, layout: &Layout, frame: &FrameSpec,
                       vignette: Option<(&VignetteCache, bool)>);
/// `paint_widget` with the vignette repainted under the widget inside `layout.widget`.
pub fn paint_widget_over(canvas: &mut Canvas<'_>, layout: &Layout, frame: &FrameSpec,
                         vignette: Option<(&VignetteCache, bool)>);
```

Colour rule (one rule, checked by the reference test): for a band pixel at depths `(dx, dy)` from
the nearest vertical and horizontal edges, `a_x = vignette_alpha(dx, band)`,
`a_y = vignette_alpha(dy, band)`, `a = 1 - (1 - a_x)(1 - a_y)`, colour
`palette::mix(BACKGROUND, Rgb(255, 0, 0), a)`. The cache stores exactly these colours, so the
cached path equals the per-pixel reference byte for byte.

**Per-buffer state.** `ShmBuffer` gains `vignette_painted: Option<bool>`: the vignette state last
written into **this** buffer (`None` = never painted). A frame repaints and damages the four band
rects only when the wanted state differs from the buffer's (a buffer reused two frames later may
hold either state), then repaints the widget box over it. The first full paint of a buffer
always writes the current state.

#### 4.3.4 Memory and CPU bounds

- The cache is built lazily at the first live frame of a surface and dropped when that surface is
  reconfigured to another size or destroyed. Per surface it is `4 (B + B²)` bytes with
  `B ≤ 0.18 · min(w, h) + 0.5`, so `B² ≤ 0.0324 · w · h` (+ rounding): at most about
  **0.13 bytes per surface pixel**. Over the existing `MAX_TOTAL_PIXELS` (67,108,864) that is at
  most about **8.8 MB** for all outputs together, against up to 512 MiB of shared memory already
  allowed. New constant `MAX_VIGNETTE_CACHE_BYTES: usize = 9_000_000` (all surfaces); a surface
  whose cache would pass it gets no vignette (fail-off; with the current budgets it is
  unreachable, and test 31 proves that).
- CPU: one band repaint per edge, 7.9 edges per second (2 reduced). Prototype F4-d: 0.08 % of one
  core at 1080p, 0.39 % at 4K. Target recorded for host evidence E-W2: **under 2 % of one core**
  for `soos-lock-widget` at the host's resolution, compositor cost noted separately.
- No allocation per frame: the cache is built once; painting only copies.

### 4.4 hyprlock (PR 4a, documentation and `soos-lockstatus` only)

#### 4.4.1 Choice

| Option | Result | Decision |
|---|---|---|
| `image` with `reload_time = 1` and `reload_cmd = soos-lockstatus --alarm-frame …` switching between an "on" SVG and a transparent "off" SVG | a gradient vignette with a clear centre that **blinks at 0.5 Hz** (1 s on, 1 s off) | **adopted** |
| `background` with `reload_cmd` | whole seconds too (`Background.cpp:299-304`), and it replaces the user's background (blurred screenshot) | refused |
| `label` `cmd[update:120]` drawing red bars with Pango `background` spans | text only, no gradient, `/bin/sh` spawned 8 times a second per label, asynchronous updates that skip while one is pending; breaks the 500 ms rule of `test_lka12_…two_hertz_or_slower` | refused |
| animated image (APNG/GIF) | not supported by `Image.cpp` | not possible |
| static vignette (always on while live) | possible with the same block (`--alarm-frame` could print "on" whenever live) | not adopted: the owner wants a visible flash and 0.5 Hz is the closest achievable; a later `--steady` flag is open question Q4-1 |

The strobe ×3 is **not achievable** on hyprlock 0.9.5: the only image reload clock counts whole
seconds. The approximation keeps the same geometry and colour as §12 and stays below the WCAG
2.3.1 threshold.

#### 4.4.2 The SVG frames

`alarm_svg(true, W, H)` is exactly (one line per element, `B = vignette_band_px(W, H)`):

```xml
<svg xmlns="http://www.w3.org/2000/svg" width="W" height="H" viewBox="0 0 W H">
<defs>
<linearGradient id="t" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ff0000" stop-opacity="0.85"/><stop offset="1" stop-color="#ff0000" stop-opacity="0"/></linearGradient>
<linearGradient id="b" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stop-color="#ff0000" stop-opacity="0.85"/><stop offset="1" stop-color="#ff0000" stop-opacity="0"/></linearGradient>
<linearGradient id="l" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#ff0000" stop-opacity="0.85"/><stop offset="1" stop-color="#ff0000" stop-opacity="0"/></linearGradient>
<linearGradient id="r" x1="1" y1="0" x2="0" y2="0"><stop offset="0" stop-color="#ff0000" stop-opacity="0.85"/><stop offset="1" stop-color="#ff0000" stop-opacity="0"/></linearGradient>
</defs>
<rect x="0" y="0" width="W" height="B" fill="url(#t)"/>
<rect x="0" y="H-B" width="W" height="B" fill="url(#b)"/>
<rect x="0" y="0" width="B" height="H" fill="url(#l)"/>
<rect x="W-B" y="0" width="B" height="H" fill="url(#r)"/>
</svg>
```

(`W`, `H`, `B`, `H-B` and `W-B` stand for the decimal integers.) `alarm_svg(false, W, H)` is
`<svg xmlns="http://www.w3.org/2000/svg" width="W" height="H" viewBox="0 0 W H"/>`: fully
transparent, the same size, so hyprlock's `size` scaling is identical for both frames. The SVG has
no script, no external reference (`href` only as `url(#…)` fills) and no text. The colour and alpha
come from `VIGNETTE_RGB` and `VIGNETTE_EDGE_ALPHA`; the worst case (`8192x8192`) stays under
`MAX_ALARM_SVG_BYTES`.

#### 4.4.3 The hyprlock block (`Docs/LOCKSCREEN_WIDGET.md` §13.3; documentation only)

The block is per monitor (it needs the output's pixel size), so it is documented, not shipped in
`packaging/lockscreen/hyprlock-soos.conf` (which stays unchanged and keeps its invariant). Set-up,
once per output size:

```sh
soos-lockstatus --alarm-svg on  --frame-size 1920x1080 > ~/.config/hypr/soos-alarm-on-1920x1080.svg
soos-lockstatus --alarm-svg off --frame-size 1920x1080 > ~/.config/hypr/soos-alarm-off-1920x1080.svg
```

Block, appended to `~/.config/hypr/hyprlock.conf`:

```ini
# soos intruder alarm vignette for hyprlock (Docs/LOCKSCREEN_WIDGET.md section 13.3).
image {
    monitor = DP-1
    path =
    size = 1080
    rounding = 0
    border_size = 0
    reload_time = 1
    reload_cmd = soos-lockstatus --alarm-frame --on-path ~/.config/hypr/soos-alarm-on-1920x1080.svg --off-path ~/.config/hypr/soos-alarm-off-1920x1080.svg
    position = 0, 0
    halign = center
    valign = center
    zindex = 0
}
```

- `size` = the output height in pixels (the texture has the output's aspect, F4-c). One block per
  output with its own `monitor =`, `size` and frame files.
- `path =` is empty: hyprlock draws nothing until the first reload (at most 1 s) and logs one
  "file not found" line. Prototype item P-H3 confirms this on 0.9.5; if 0.9.5 refuses an empty
  path, the doc uses `path = ~/.config/hypr/soos-alarm-off-1920x1080.svg` instead.
- `zindex = 0`: the vignette's centre is transparent, so the input field and labels in the centre
  stay visible whatever the unstable order between widgets of equal `zindex` (F4-c). A user who
  places a widget inside the edge bands raises that widget to `zindex = 1`.
- **No static variant in Part 4.** A steady vignette (always on while live) would need one more
  flag (`--steady`); it is not added (scope) and the doc does not offer it (open question Q4-1).

#### 4.4.4 Honest limits table (doc §13.4, one table for all lockers)

| | quickshell snippet (§12) | `soos-lock-widget` (swaylock-plugin) | hyprlock 0.9.5 |
|---|---|---|---|
| Flash pattern | strobe ×3, exact | strobe ×3, exact (absolute timer deadlines; one compositor frame of jitter) | **about 0.5 Hz blink** (1 s on, 1 s off, with a periodic 2 s on or 2 s off phase because the reload period drifts past 1 s, `Image.cpp:20-25`); the strobe is impossible: `reload_time` counts whole seconds (`Image.cpp:70-76`). It can only get slower, never faster |
| Reduced motion (`SOOS_REDUCE_MOTION=1`) | 1 Hz pulse | 1 Hz pulse (or `--reduce-motion`) | unchanged 0.5 Hz (already slower than 1 Hz) |
| WCAG 2.3.1 | above the threshold by default (≈ 8.3 Hz in a burst); warning | same as quickshell | below the threshold: at most one change per second per output (several outputs blink on separate timers; auditor A-8) |
| Start after the signal is written | ≤ 1 s (watch, else 1 s re-read) | ≤ 0.5 s (500 ms re-read) | about 2 s, at worst about 3 s (a reload in the last ε ms of an off half moves the next ones into the following off half: ≤ 1 s + 2 × (1 s + ε); auditor A-7) |
| End after the signal stops being live | ≤ 1 s | ≤ 0.5 s | about 1 s + ε (next reload prints the off frame) |
| Multi-monitor | in step (one strobe per locker process) | in step (one strobe timer) | one block per output; each block reloads on its own timer, so outputs can be up to about 1 s out of phase |
| Centre | transparent 64 % × 64 % | untouched 64 % × 64 % | transparent 64 % × 64 % |
| Input | never (`enabled: false`) | never (no seat) | never (an `image` without `onclick`) |
| If the soos command fails | n/a | n/a | **the last frame stays** (`Image.cpp:44-45`: an empty output keeps the image) until the next successful reload or the unlock; a frozen "on" frame is possible if `soos-lockstatus` disappears mid-lock. Cosmetic, lock-screen only |
| Cost | Qt timers | < 2 % of one core while live (E-W2), nothing when not live except a 500 ms file read | one `/bin/sh` + `soos-lockstatus` per second per block, on hyprlock's main loop (≤ 50 ms budget, typically a few ms) |
| HiDPI | Qt | logical size, as today | `size` in hyprlock's viewport units (P-H2 confirms on a scaled output) |
| Not covered | — | — | per-output set-up by hand; no packaged file |

### 4.5 Small fixes recorded by the reviews

#### 4.5.1 R-1: `soos-lights` `/proc/net/tcp` line cap (PR 4a)

Facts (on `main` at `df9d673`):
`crates/lights/src/sdk/owner.rs` has `MAX_PROC_LINES = 4096`, `MAX_PROC_LINE_BYTES = 512`, and
`read_table` reads a **whole** table into memory, bounded at `4096 × 513` = 2.1 MB per table,
4.2 MB with both. The review saw about 650 lines under load on the owner's host (today's idle host
shows 34 `tcp` lines of 149 bytes and 6 `tcp6` lines of 176 bytes). A busy host (browsers,
containers, a dev server) can pass 4096 sockets, and the result is `TooLong`: the lights never
flash (fail-off, with the WARN `openrgb listener table too long`).

Proposal:
1. `MAX_PROC_LINES: usize = 65_536` (16× the old cap, 100× the load observed). Above it the helper
   still refuses with `TooLong` (documented limit for hosts with more than 65,536 TCP sockets of one
   family).
2. **Stream the tables instead of reading them whole.** A whole-file read at the new cap would be
   `65,536 × 513` = 33.6 MB per table, which is refused. Instead:
   - `File::open` → `BufReader` (8 KiB) → for each line, `(&mut reader).take(MAX_PROC_LINE_BYTES + 1)
     .read_until(b'\n', &mut line)` into one reused buffer;
   - **lines counted as today**: the header line counts toward `MAX_PROC_LINES` (today's
     `listeners` counts every line of `table.lines()`, header included); a table of exactly
     `MAX_PROC_LINES` lines (header + 65,535 entries) is accepted, one more is `TooLong`;
   - **error precedence (`TooLong` wins over `Malformed`, as today)**: today every line's count and
     length are checked before any line is parsed. The streamed reader keeps that order of
     precedence: a parse error (bad entry, non-UTF-8) is **remembered, not returned**; the reader
     keeps reading and counting to EOF (still bounded by `MAX_PROC_LINES` lines of at most
     `MAX_PROC_LINE_BYTES + 1` bytes, so the extra reading is bounded), returns `TooLong` as soon
     as a bound is passed, and returns the remembered `Malformed` only when EOF is reached within
     every bound. The existing `test_ita37_owner_check_refuses_over_long_input` (65,536 v4-format
     lines in `tcp6` after the header = 65,537 lines) therefore still gets `TooLong`, unchanged;
   - the matches (LISTEN on the port) are kept in a `Vec<(bool, u32)>` bounded by the new
     `MAX_PORT_LISTENERS: usize = 64`, **across both tables** (one vector for the whole check;
     the 65th match gives `TooLong`; `SO_REUSEPORT` groups are far smaller).
   - **Peak memory**: 8 KiB + 513 B + 64 × 8 B ≈ 9 KB per check, independent of the line cap
     (was 4.2 MB).
   - **Time**: at most about 11 MB of procfs text per table at the cap (65,536 × ~176 B), parsed
     once per connection (before the first request and at a reconnect), never per strobe step.
     The developer records the parse time of a synthetic 65,536-line table (non-gating `#[ignore]`
     bench) in the walkthrough.
3. API: `check_listeners(tcp: &str, tcp6: &str, port, uid)` keeps its signature (the tests call
   it) and delegates to a new `check_listeners_from<A: BufRead, B: BufRead>(tcp: A, tcp6: Option<B>,
   port, uid)`; `check_server_owner` streams the files through it; `read_table` and
   `max_table_bytes` are removed. `check_tables` **stays** (its in-file unit test
   `test_ita37_missing_tcp6_is_an_empty_table` calls it): it keeps its signature over
   `Option<&str>` and delegates to `check_listeners_from` (a missing `tcp6` is an empty table, a
   missing `tcp` is `Io`, as today).
4. Migration M3 (§4.7). The 4096 text to update is `Docs/LIGHTS_CRATE.md:266` (residual R-1),
   which now says "above 65,536 lines"; the ITA37 matrix row has no line count and is unchanged.


#### 4.5.2 The forbid-unsafe count and the arrow comments

- On `main` (`df9d673`), `test_business_crates_forbid_unsafe_code` lists **31** crates (`lights`
  added by #815 with the comment `(29 -> 30)`), while
  `.agents/skills/dev-workflow/references/project-facts.md` still says "(30 crates, …)" and does not
  name `lights`: **both stale**.
- The running-count comments were already stale on `main` before #815, because concurrent PRs each
  wrote their own arrow: `web-crypto (18 -> 19)` is the 20th entry, `setup-tui (18 -> 19)` the
  22nd, and every arrow after it is off by one, ending with `push-core (28 -> 29)` as the 30th.
- **Fix (PR 4a):**
  1. Remove the `(N -> M)` arrows from every comment of that list in `tests/invariants/src/lib.rs`
     (comment-only change: the list, the test and its assertions are untouched). The arrows race
     with every concurrent crate PR, so a correct one would be wrong again at the next merge.
  2. project-facts: "(31 crates, …" and append "`lights` since GitHub #743" to the list.
  3. New invariant (additive, test 26): the integer in project-facts' "(N crates" equals the length
     of the `business_crates` array, so the prose count can never go stale silently again.

### 4.6 Test contract (Part 4)

PR 4a, `crates/lockstatus/tests/lockstatus_alarm_tests.rs` (pure and file tests; the signal is
written with `soos_intruder::alarm_signal::write_alarm_signal` into a 0700 temp directory):

1. Constants: `VIGNETTE_BAND_FRACTION` 0.18, `VIGNETTE_EDGE_ALPHA` 0.85, `VIGNETTE_RGB`
   (255, 0, 0), `ALARM_WATCH_POLL_MS` 500, `HYPRLOCK_BLINK_PERIOD_MS` 2000,
   `ALARM_FRAME_EXIT_BUDGET_MS` 50, `MAX_FRAME_DIM` 8192, `MAX_FRAME_PATH_BYTES` 1024,
   `MAX_ALARM_SVG_BYTES` 2048, `MAX_ALARM_JSON_LINE_BYTES` 144; `ALARM_SIGNAL_FILE_NAME` re-exported
   unchanged.
2. `alarm_live`:
   - true for `AlarmSignal::flashing(s, r)` at `now = r`, `r - 1000` and `r + 34_999`;
   - false at `r - 1001` and `r + 35_000`, for `idle()`, for a v1 file, for 257 bytes, for bad
     JSON, for a symbolic link at the path (target live), for a file of another mode
     (`0o622`), and when `now` is `None`;
   - false for `runtime_dir` `None`, a relative path, and a directory of mode `0o750`;
   - (a FIFO at the path is covered by `soos-intruder`'s own seam tests; not repeated).
3. `vignette_band_px`: (1920, 1080) → 194, (1080, 1920) → 194, (3840, 2160) → 389, (0, 100) → 0,
   (3, 3) → 1, (1, 1) → 0 (by rounding), (8192, 8192) → 1475; for every side pair up to 2000 the
   result is `<= min / 2`.
4. `vignette_alpha`: `(0, 194)` = `0.85 * (1 - 0.5 / 194)`; `(193, 194)` > 0; `(194, 194)` = 0;
   `(u32::MAX, 194)` = 0; band 0 → 0; non-increasing over `0..=194`; every value finite and in
   `[0, 0.85]`, checked by an **exhaustive loop** over `depth, band in 0..=2000` (about 4 million
   cheap evaluations; no `proptest`, so the lockstatus dev-dependencies stay exactly `{tempfile}`
   as `test_lka12_dependency_allow_lists` pins them).
5. `hyprlock_frame_on`: `live = false` → false for every `now` tested; `live = true`: 0 and 999 on,
   1000 and 1999 off, 2000 on, `u64::MAX` (= `…615`, `% 2000` = 1615) off.
6. `parse_frame_size`: accepts `1920x1080`, `1x1`, `8192x8192`; refuses `0x1`, `1x0`, `8193x1`,
   `1920X1080`, `1920x`, `x1080`, `+1x1`, `01x1`, ` 1x1`, `1x1 `, `1x1x1`, `１x1` (non-ASCII
   digit), and a 10-byte input.
7. `alarm_svg`: `(true, 1920, 1080)` equals the golden text of §4.4.2 with `B` = 194, byte for
   byte; `(false, 1920, 1080)` equals the empty document; `None` for a 0 or 8193 side; at
   `(8192, 8192)` both documents plus a newline are `<= MAX_ALARM_SVG_BYTES`; no document contains
   `<script`, `href`, `http:` other than the `xmlns` value, or `<text`.
8. `StrobeCursor`:
   - full table, origin 1000: at 1000 on (next 1060), 1060 off (next 1120), 1120 on (next 1180),
     1240 on (next 1300), 1300 off (next 1760), 1759 off (next 1760), 1760 on (next 1820); `now` 0
     (before the origin) is on with next 1060;
   - for every elapsed ms in `0..1520`, `at(origin + e).on == soos_intruder::strobe_on(e ms)`;
   - reduced, origin 0: 0 on (next 500), 500 off (next 1000), 1000 on;
   - `next_edge_ms > now` whenever `now < u64::MAX - 760`; for origin and `now` near `u64::MAX`
     the result saturates to `u64::MAX` (`>= now`) without panic.
9. `json_with_options`: exact strings for the four option combinations on one view; `alarm: true`
   with `available: false`; with `alarm` off the output equals `json` / `json_with_remote_view`
   byte for byte; the worst-case line (§4.2.3) is 112 bytes with its newline and
   `<= MAX_ALARM_JSON_LINE_BYTES`.
10. `watch_with_options` with a fake `WatchClock` that advances on `sleep`, a scripted
    `ViewSource` (fixed views and delays 1000, 2000, 4000, 4000… ms, recording each poll's fake
    time), and a scripted `alarm` closure. No real `Poller` is used: its shared cache runs on the
    real `CLOCK_BOOTTIME`, which a fake clock cannot drive (the integration path is test 16):
    - with `alarm` on, every recorded sleep is `<= ALARM_WATCH_POLL_MS`, the alarm closure is
      called at least once per 500 ms of fake time, and the number of daemon polls over 10 s of
      fake time is the same as with `alarm` off (no extra daemon traffic);
    - a change of the alarm alone writes exactly one line; a stable alarm writes nothing;
    - with `alarm` off the closure is never called and every sleep equals the scripted delay;
    - the polls happen exactly at the scripted fake times (0, 1000, 3000, 7000, 11000 ms) with and
      without `alarm`;
    - with `alarm` off and `remote_view` off/on, the lines equal those of `watch_with_keys` with
      `Base` / `WithRemoteView` on the same script.

PR 4a, `crates/lockstatus/tests/lockstatus_alarm_cli_tests.rs` (the real binary,
`env!("CARGO_BIN_EXE_soos-lockstatus")`, `XDG_RUNTIME_DIR` set to a 0700 temp directory):

11. `--alarm-frame --on-path /on --off-path /off` without a signal: stdout exactly `/off`, exit 0,
    stderr empty; under 1 s wall time (the 50 ms budget is documented, CI only bounds it loosely,
    like the `--once` tests).
12. With a live signal (`flashing(now, now)`, live for 35 s), repeated runs over at most 4.5 s
    print both `/on` and `/off`, and nothing else; with the idle signal over 2.5 s, only `/off`.
13. `XDG_RUNTIME_DIR` unset, or set to a `0o755` directory holding a live signal: `/off`.
14. Quiet usage errors: missing `--off-path`, an empty path, a path with `\n` or `\x1b`, a
    1025-byte path, an unknown flag next to `--alarm-frame`: stdout empty, stderr empty, exit 0.
15. `--alarm-svg on --frame-size 1920x1080`: stdout = `alarm_svg(true, 1920, 1080)` + `\n`, exit 0;
    `--frame-size 0x1`: exit 2 and a non-empty stderr; `--frame-size` without `--alarm-svg`: exit 2.
16. `--watch --alarm` with a missing daemon socket and a live signal: the first line is
    `{"state":"idle","available":false,"sequence":0,"alarm":true}`; deleting the file yields a line
    with `"alarm":false` within 2 s; the process exits 0 when stdout closes.
17. Regressions: with a live signal, `--once --format text|glyph|label` prints exactly what it
    prints without one, and plain `--watch` / `--watch --remote-view` lines carry no `alarm` key.
    Exact argv `soos-lockstatus --alarm` (no mode) and `soos-lockstatus --alarm --alarm-svg on
    --frame-size 1x1` exit 2 with a non-empty stderr; `soos-lockstatus --once --alarm` and
    `soos-lockstatus --alarm-frame --on-path /a --off-path /b --alarm` print nothing and exit 0
    (the quiet usage-error rule of `--once` and `--alarm-frame` wins).

PR 4b, `crates/lock-widget/tests/lock_widget_vignette_tests.rs` (pure, on in-memory canvases):

18. `VignetteState`: new is off with no edge; `set_live(true, 100)` → on at 100, next edge 160;
    reduced → next 600; `set_live(true, 5000)` while live keeps the origin (state at 5000 follows
    origin 100); `set_live(false, t)` → off, no edge; live again at `t2` → new origin `t2`; the
    return value is true exactly on the live/not-live transitions.
19. `VignetteCache::for_size`: `None` for a 0 side and for a size over `buffer_len`'s budget;
    `bytes() == 4 * (B + B * B)`; `band_rects()` for 1920×1080 are top `(0,0,1920,194)`, bottom
    `(0,886,1920,194)`, left `(0,194,194,692)`, right `(1726,194,194,692)`.
20. Reference equality: for sizes 640×360, 641×359, 360×640, 3×3, 2×5 and 1×1, painting `on` over a
    background-filled canvas gives, for **every** pixel, the colour of the per-pixel reference rule
    of §4.3.3 (the test computes the reference independently with `vignette_alpha` and
    `palette::mix`); every pixel of the centre `[B, w-B) × [B, h-B)` stays `BACKGROUND`.
21. `paint_vignette(.., false, ..)` after an `on` paint restores `BACKGROUND` on every band pixel.
22. Clip: with `clip = layout.widget`, no pixel outside the clip changes (whole-buffer
    comparison).
23. `paint_widget_over` with `(cache, true)`: inside the widget box, every pixel that the widget
    leaves untouched (checked against a render of the same frame on a background-only canvas) has
    the vignette colour, never plain `BACKGROUND` where the box overlaps a band (F4-b guard); with
    `None` **and** with `Some((cache, false))`, the buffer equals `paint_widget`'s byte for byte;
    `paint_full_over(.., None)` equals `paint_full`. Draw order: every pixel the widget draws at
    full coverage (the exact `LABEL`, `STAR` and ring-colour pixels of the background-only render)
    is identical with and without the vignette, so a vignette painted over the widget fails.
24. Corner symmetry: for 641×359 `on`, pixel `(x, y)` equals `(w-1-x, y)`, `(x, h-1-y)` and
    `(w-1-x, h-1-y)` for every band pixel.

`tests/invariants/src/intruder_alarm_contract.rs`, new module part `ia4` (text only, like `ia2`;
`tests/invariants` gains no dependency):

25. `crates/lockstatus/src/alarm.rs` holds exactly the lines
    `pub const VIGNETTE_BAND_FRACTION: f32 = 0.18;` and `pub const VIGNETTE_EDGE_ALPHA: f32 = 0.85;`,
    and the §12 qml snippet contains `0.18` and `Qt.rgba(1, 0, 0, 0.85)`.
26. The integer of "(N crates" in `.agents/skills/dev-workflow/references/project-facts.md` equals
    the number of string entries of `business_crates` in `tests/invariants/src/lib.rs` (§4.5.2).
27. `read_alarm_signal(` appears in `crates/lockstatus/src` only in `alarm.rs`, and never in
    `crates/lock-widget/src`; `write_alarm_signal(` appears in neither crate; `alarm.rs` contains no
    `.write(true)`, `.create(`, `File::create` or `fs::write` (the adapters never write the signal
    or any frame file).
28. `crates/lock-widget/src/wayland.rs` contains `alarm_live(`, `ALARM_WATCH_POLL_MS`,
    `TimeoutAction::ToInstant` and `strobe_steps` or `VignetteState` (the strobe is scheduled on
    absolute deadlines from the shared table); `crates/lock-widget/src/vignette.rs` contains no
    `f32` arithmetic inside `paint_vignette` other than through the cache (static check: the
    function body contains no `vignette_alpha(` and no `mix(`).
29. `Docs/LOCKSCREEN_WIDGET.md` section 13 exists after section 12 (section 12's own anchors and
    the `ia2` extraction are unchanged); 13.3 contains `reload_time = 1`,
    `soos-lockstatus --alarm-frame`, `--on-path`, `--off-path`, `soos-lockstatus --alarm-svg`,
    `size =`, `border_size = 0`, the hyprlock version `0.9.5` and the sentence that the strobe is
    not achievable on hyprlock; 13.4 holds the limits table with the rows "Flash pattern", "Reduced
    motion", "If the soos command fails"; section 13 names `WCAG 2.3.1` and `SOOS_REDUCE_MOTION=1`.
    `packaging/lockscreen/hyprlock-soos.conf` is unchanged (it contains no `alarm`).

PR 4b also: 30 (no new test file) — the existing `lock_widget_render_tests`,
`lock_widget_scene_tests`, `lock_widget_buffer_tests` and `lockscreen_adapters_contract` pass
unchanged. 31. `MAX_VIGNETTE_CACHE_BYTES` (9,000,000) is at least the cache bytes of the worst
layout the budgets allow, computed in the test from `layout` constants: two surfaces of
`MAX_SURFACE_PIXELS` as 5792×5793 (8,711,136 B); `MAX_OUTPUTS` (8) equal surfaces of 2896×2896
sharing `MAX_TOTAL_PIXELS` (8,702,784 B); two 8192×4096 surfaces.

PR 4a (R-1), `crates/lights/tests/owner_tests.rs` gains (additive; `soos-lights` already has
`proptest` as a dev-dependency):
32. `MAX_PORT_LISTENERS == 64`. A valid listener in `tcp` plus a `tcp6` table of the header and
    65,535 valid non-matching v6 entries (exactly `MAX_PROC_LINES` lines) is accepted; the header
    and 65,536 entries give `TooLong`. A `tcp6` table whose **first** entry is malformed followed
    by entries up to 65,537 lines gives `TooLong` (precedence); the same malformed entry in a short
    table gives `Malformed`. 64 LISTEN entries on the port across both tables (32 + 32, all owned
    by the expected uid) are accepted, 65 give `TooLong`. A 513-byte line gives `TooLong`. A table
    without a final newline is parsed. `check_listeners_from` over a reader that yields one byte
    per `read` gives the same result as `check_listeners` on the same text (proptest over
    generated tables). The existing `test_ita37_*` tests pass unchanged except M3.

**Host evidence** (walkthrough; run by the coordinator on the owner's host):
- E-L1 (4a): `soos-lockstatus --watch --alarm` during a dry signal (the §12.3 `printf`, v2) shows
  `"alarm":true` within 0.5 s and `false` within 0.5 s of deleting the file.
- E-H1 (4a): hyprlock 0.9.5 with the §13.3 block on the owner's monitor, a dry signal: the vignette
  blinks about 1 s on, 1 s off, with an occasional 2 s on or 2 s off phase (drift, F4-c; record
  how often over 60 s); the password field works; it stops within about 1 s of deleting the
  file. Photos or a short video of an on and an off frame.
- E-H2 (4a): the same on a scaled output (if the owner has one): the `size` value that covers the
  output is recorded (viewport units, F4-c).
- E-H3 (4a): `path =` empty: hyprlock starts, logs at most one image error, shows the vignette
  after the first reload. If 0.9.5 refuses the empty path, the doc variant of §4.4.3 is used.
- E-H4 (4a): `time soos-lockstatus --alarm-frame …` over 100 runs: the maximum is recorded (budget
  50 ms).
- E-W1 (4b): `swaylock-plugin --command soos-lock-widget` (installed or `nix shell
  nixpkgs#swaylock-plugin`), dry signal: strobe ×3 on every output, in step; the password still
  typed and checked; the widget's ring and words stay readable over the bottom band.
- E-W2 (4b): `pidstat -p <widget pid> 1 30` while strobing: mean CPU under 2 % of one core at the
  host resolution; the compositor's CPU over the same window is recorded.
- E-W3 (4b): `SOOS_REDUCE_MOTION=1` and `--reduce-motion`: 1 Hz pulse.
- E-W4 (4b): deleting the file stops the vignette within 0.5 s; the next live signal starts a new
  burst at its start (no mid-burst start).
- If swaylock-plugin cannot be run on the host (the owner uses quickshell), E-W1–E-W4 are recorded
  as pending owner device checks; F4-d stands as the CPU estimate.

### 4.7 Migrations of existing tests (justified)

| # | Test | Change | Justification |
|---|---|---|---|
| M1 | `tests/invariants/src/lockscreen_adapters_contract.rs::test_lka12_dependency_allow_lists` | the `soos-lockstatus` set gains `"soos-intruder"`; the widget set is unchanged | §2.2 and §2.9 designated `soos-lockstatus` as a reader of the signal; one source of truth for `is_live` and `steps` instead of a copy (§4.2.1) |
| M2 | `tests/invariants/src/intruder_alarm_contract.rs::test_ia1b_only_remote_and_gui_depend_on_intruder` | the consumer list gains `"crates/lockstatus/Cargo.toml"` (sorted: gui, [lights,] lockstatus, remote); name of the test unchanged | same as M1; the same precedent as #815's own migration of this test |
| M3 | `crates/lights/tests/owner_tests.rs::test_ita37_owner_check_constants` | `MAX_PROC_LINES` 4096 → 65,536; the doc comment of `test_ita37_owner_check_refuses_over_long_input` says 65,536; its assertions (built from the constant) are unchanged | review finding R-1: ~650 lines under load, a 4096 cap turns a busy host into silent fail-off of the lights; memory stays bounded by streaming (§4.5.1) |
| — | `tests/invariants/src/lib.rs` `business_crates` comments | arrows removed (comment-only) | §4.5.2; the array and the assertions are untouched |

No other existing test changes. In particular `watch`, `watch_with_keys`, `WatchKeys`,
`FrameSpec`, `paint_full`, `paint_widget`, `hyprlock-soos.conf` and every `ia2`/`ia2b` contract
keep their exact behaviour.

### 4.8 Threat model additions

| # | Threat | Handling / residual |
|---|---|---|
| V10 | A same-uid process forges the signal to make `soos-lock-widget` strobe (CPU nuisance) | Same trust class as V2; bounded by the 35 s rule per forged heartbeat; CPU < 2 % of one core (F4-d) |
| V11 | Symlink or FIFO planted at the signal path, read by the adapters | `read_alarm_signal`: `O_NOFOLLOW | O_NONBLOCK`, regular file owned by the uid, not group/other-writable, ≤ 256 B; the directory must be private (`runtime_dir_is_private`) |
| V12 | hyprlock keeps the last frame when the command fails (F4-c) | A frozen "on" frame until the unlock if `soos-lockstatus` disappears mid-lock; never an input block; documented in the limits table |
| V13 | A slow `--alarm-frame` stalls hyprlock (main-loop `spawnSync`) | No daemon contact, one bounded read; 50 ms budget (E-H4); a missing runtime directory returns at once |
| V14 | A path argument injects markup or a second line into hyprlock | Paths without control characters, ≤ 1024 bytes, printed verbatim as a path (hyprlock does not render it) |
| V15 | Photosensitivity on the new surfaces | Widget: same as V6 (strobe default, 1 Hz with reduced motion, warning in §13); hyprlock: 0.5 Hz, below WCAG 2.3.1 |
| V16 | The vignette hides swaylock's indicator or the password field | Centre untouched (64 % × 64 %), background layer under swaylock-plugin's own indicator, no seat |

The daemon, PAM, the protocol, `soos-remote` and the signal writer are unchanged. The GNOME
extension contract (no change set touching `packaging/gnome-shell/` together with
`crates/lockstatus`) is respected: Part 4 does not touch the extension; a GNOME vignette through
`--watch --alarm` is a later follow-up.

### 4.9 Delivery split

| PR | Branch | Content | Depends on |
|---|---|---|---|
| **4a** | `feat/intruder-lockstatus-alarm` | §4.2 (`alarm.rs`, `--watch --alarm`, `--alarm-frame`, `--alarm-svg`), §4.4 docs (§13 of `LOCKSCREEN_WIDGET.md` with the hyprlock block and the limits table), §4.5.1 (R-1) and §4.5.2 fixes; tests 1–17, 25–27, 29, 32; M1, M2, M3 | `main` at `df9d673` |
| **4b** | `feat/intruder-lock-widget-vignette` | §4.3 (`vignette.rs`, `render.rs` additions, `wayland.rs` timers), doc §13.2 and §4 budgets line; tests 18–24, 28, 30, 31 | 4a |

4a is about 700 lines of production code and tests in one small crate plus docs; 4b about 600 in
another. One PR for both would be reviewable, but the split lets the hyprlock and `--watch` parts
ship without waiting for the swaylock-plugin host check. No crate is created or split, so no
`cargo build --timings` comparison is needed; `soos-lockstatus` grows from about 3,700 to about
4,700 lines (tests included), far below 20,000.

Per-crate loop: `cargo test --locked -p soos-lockstatus --all-features`,
`cargo test --locked -p soos-lock-widget --all-features`,
`cargo test --locked -p soos-invariants --all-features` with one name filter per run (`ia4`, then
`lka12`, then `ia1b`), plus `cargo test --locked -p soos-lights --all-features`, all through
`nix develop --command`.

### 4.10 Matrix rows (ITA36–ITA42 are reserved by Part 3)

| Row | Requirement | Tests |
|---|---|---|
| ITA43 | `soos-lockstatus --watch --alarm`: opt-in `alarm` key, independent of the daemon, re-read every 500 ms without extra daemon polls; plain `--watch` and `--remote-view` lines unchanged | 2, 9, 10, 16, 17, E-L1 |
| ITA44 | `--alarm-frame` for hyprlock: on/off path from the v2 reader rule and a 0.5 Hz blink, fail-off, quiet usage errors, no stderr, no daemon, no file write, 50 ms budget | 5, 11–14, 27, E-H1, E-H4 |
| ITA45 | SVG frames (`--alarm-svg`) with the §12 geometry, colour and alpha, deterministic and bounded; hyprlock block and honest limits documented with source citations | 3, 4, 6, 7, 15, 25, 29, E-H2, E-H3 |
| ITA46 | `soos-lock-widget` vignette: strobe ×3 from `soos_intruder::strobe::steps` on absolute deadlines (1 Hz reduced), in step on every output, clear centre, under the widget, never input, start and end within 0.5 s. Recorded 🟡 (automated tests green; E-W1, E-W3, E-W4 pending owner device checks, Q4-2) | 8, 18, 20–24, 28, 30, E-W1, E-W3, E-W4 |
| ITA47 | Vignette cost bounded: precomputed cache ≤ 0.13 B per pixel (≤ 9 MB in total), no per-pixel float work per edge, < 2 % of one core while live. Recorded 🟡: the CPU figure is the offline estimate F4-d (not reproducible from the repository), E-W2 pending | 19, 31, F4-d, E-W2 |
| ITA48 | Review fixes: forbid-unsafe count pinned to the list (31, `lights` named); `soos-lights` line cap 65,536 with streamed, about 9 KB-bounded parsing, `TooLong` winning over `Malformed` | 26, 32 |

### 4.11 Documentation

- `Docs/LOCKSCREEN_WIDGET.md`:
  - §6: the `--alarm` flag, its key, its independence from `available`, the 144-byte bound.
  - New "## 13. Intruder alarm vignette on other lockers" **after** §12 (§12 is not renumbered and
    keeps its anchors): 13.1 the reader (`soos-lockstatus` and the v2 rule; the photosensitivity
    warning first, the same text as §12 adapted: strobe on the widget, 0.5 Hz on hyprlock),
    13.2 `soos-lock-widget` (nothing to configure; reduced motion; costs), 13.3 hyprlock (set-up
    commands, the block, `size` and multi-monitor rules, the source citations of F4-c), 13.4 the
    limits table of §4.4.4.
  - §12.3 (the "Other lockers" line at `LOCKSCREEN_WIDGET.md:611`, before `### 12.4 Limits`):
    "no vignette" becomes a pointer to §13.
  - §4 (swaylock-plugin): one sentence on the vignette and its cost while live.
- `Docs/INTRUDER_CRATE.md` and the crate doc comment of `crates/intruder/src/lib.rs` (its
  "Consumers: `soos-remote` …" line, already stale since #815): consumers are `soos-remote`,
  `soos-gui`, `soos-lights` and `soos-lockstatus`.
- `Docs/LIGHTS_CRATE.md:266` (residual R-1): "Above 4096 lines" becomes "Above 65,536 lines", with
  the streamed, about 9 KB-bounded read (§4.5.1).
- `Docs/REMOTE_COMPANION.md` "Intruder alarm": the list of lights gains `soos-lock-widget` and
  hyprlock (0.5 Hz).
- `AGENTS.md` and `AI/ARCHITECTURE.md` crate lines: unchanged trees; the `lockstatus` description in
  `project-facts.md` gains "reads the intruder alarm signal (`--watch --alarm`, `--alarm-frame`)".
- `AI/VERIFICATION_MATRIX.md`: ITA43–ITA48; walkthrough (next number) per PR.

### 4.12 ADR notes (`AI/DECISIONS.md`)

Amendment line to ADR 2026-12-10 "Intruder Alarm …":
> *Amendment (Part 4, other lockers)*: the alarm signal v2 is also read by `soos-lockstatus`
> (`--watch --alarm`, an opt-in `alarm` key; `--alarm-frame`, a 0.5 Hz on/off SVG path for
> hyprlock's `image` `reload_cmd`, because hyprlock 0.9.5 reloads images in whole seconds) and by
> `soos-lock-widget` (the §12 red edge vignette with a clear centre, strobe ×3 from
> `soos_intruder::strobe::steps`, 1 Hz under reduced motion, precomputed so a flash costs well
> under 1 % of a core). Readers apply `AlarmSignal::is_live` through `read_alarm_signal`; nothing
> but `soos-remote` writes the signal. hyprlock cannot show the strobe and keeps its last frame if
> the command fails (documented limits). `soos-lockstatus` becomes a consumer of `soos-intruder`.
> Matrix ITA43–ITA48.

Note line to ADR 2026-10-15 "Lock-Screen Adapters for swaylock-plugin and hyprlock" (applies, does
not amend its items): `soos-lockstatus` gains a dependency on `soos-intruder` and three alarm modes
that read one runtime file of the user and never contact the daemon for it; the widget's
"idle = zero frames" rule holds while no alarm is live.

No drift with existing ADRs was found. Part S's hyprlock line ("about a 1 s pulse or a static
vignette") is made precise: a 0.5 Hz blink (1 s on, 1 s off), the static variant not offered.

### 4.13 Open questions for the owner (defaults apply if unanswered)

- **Q4-1** hyprlock: 0.5 Hz blink (default) or a steady vignette while live? A steady variant needs
  one more flag (`--steady`), not in this part.
- **Q4-2** Do you want E-W1–E-W4 run on this host (needs swaylock-plugin, not your locker), or
  recorded as pending device checks? Default: pending. **Owner default taken 2026-12-12: hyprlock blinks at 0.5 Hz (no `--steady` in Part 4).** **Owner default taken 2026-12-12: the swaylock-plugin host checks are recorded as pending.**

### Revision 11 (Part 4): resolution of the plan evaluation of 2026-12-12

| Finding | Resolution |
|---|---|
| F1 (MAJOR) R-1 and the forbid-unsafe fix conditional; §4.0 stale | §4.0 rewritten to the merged base `df9d673`; the A2 fallback and every "#815 open / pending" text removed; R-1 (§4.5.1), M3, test 32 and §4.5.2 ("(31 crates", `lights` since GitHub #743) are unconditional parts of PR 4a (§4.9, §4.10) |
| F2 (MAJOR) streaming breaks `test_ita37_owner_check_refuses_over_long_input` | §4.5.1: the header counts toward `MAX_PROC_LINES`; a parse error is remembered and reading continues (bounded) to EOF, so `TooLong` wins over `Malformed`; `MAX_PORT_LISTENERS` is across both tables; `check_tables` kept; test 32 vectors corrected; the existing test passes unchanged |
| F3 (MAJOR) proptest in lockstatus | test 4 is an exhaustive loop over `0..=2000`; no new dev-dependency, no migration |
| F4 (MAJOR) test 10 against a real `Poller` | new `ViewSource` trait (implemented by `Poller`) taken by `watch_with_options`; test 10 scripts views and delays; test 16 stays the real-binary integration |
| F5 hyprlock drift | F4-c, limits table rows "Flash pattern" and "Multi-monitor", and E-H1 state the 1 s + command-time period and the periodic 2 s phases |
| F6 test 23 draw order | adds the full-coverage widget pixels check and `Some((cache, false))` == `paint_widget` |
| F7 saturation | `next_edge_ms` is `> now` except at saturation (`u64::MAX`, `>= now`); test 8 aligned |
| F8 clamp | the `min / 2` clamp is stated as defensive and never binding; test 3 and the exit check reworded |
| F9 doc targets | §12.3 line 611; `Docs/LIGHTS_CRATE.md:266`; the stale "Consumers" doc comment of `crates/intruder/src/lib.rs` (§4.11) |
| F10 test 17 argv and output macros | exact argv for exit 2 and for quiet exit 0; both new outputs use `write_all` (§4.2.4, §4.2.5) |
| F11 test 31 | adds 8 surfaces of 2896×2896 (8,702,784 B) |
| F12 4b evidence | ITA46 and ITA47 recorded 🟡; the 4b walkthrough states that the < 2 % CPU figure is the offline estimate F4-d and that E-W1–E-W4 are pending owner device checks (Q4-2) |
| Evaluator round 2 N1 (APPROVED) | `watch_with_keys` keeps its signature and becomes a thin wrapper over `watch_with_options` with the alarm off, so the existing lka5/rvi watch tests keep exercising the production loop; test 10 compares against the expected `json` strings, not against `watch_with_keys`. |
| Evaluator round 2 N2 (APPROVED) | `TooLong` beats `Malformed` **per table**, `tcp` first, as today: a `Malformed` in `tcp` returns before `tcp6` is read; either outcome is fail-off. |

### 4.14 Exit check (Part 4)

- Every follow-up of the brief maps to a section: (a) §4.2, (b) §4.3, (c) §4.4, (d) §4.5.
- Every new numeric value has a bound and an edge rule: poll 500 ms; blink period 2000 ms
  (≥ 1000, const-asserted); budget 50 ms; frame side 1..=8192; path ≤ 1024 B, no control
  character; SVG ≤ 2048 B; JSON line ≤ 144 B; cache ≤ 9 MB; band `<= min / 2` (defensive clamp); alpha in
  `[0, 0.85]`; R-1: 65,536 lines, 512 B per line, 64 listeners.
- Every error path is fail-off (no vignette, off frame, `alarm: false`), except the documented
  hyprlock "last frame stays" behaviour, which is hyprlock's and cosmetic.
- No change to PAM, the daemon, the protocol, `soos-remote`, the signal format or the
  authentication latency path.

---


## Threat model (all parts)

| # | Threat | Handling / residual |
|---|---|---|
| T1 | False triggers by the owner | Threshold 1..=10; lock screen only; unlock resets; the Q1 expiry bounds a carry-over when #706 hides the unlock; an unlock, the GUI switch or the phone Stop ends a ring. Residual: with a stuck hint a ring may play its full 30 s unless stopped from the GUI or the phone. |
| T2 | Forged journal lines by a same-uid process | Only `_EXE`-trusted or uid-0 lines count. Same-uid code can run the trusted quickshell binary. Worst case: a nuisance alarm, never an unlock. Accepted (same trust class as the passkey store). |
| T3 | Lid close or suspend (Q2) | No alarm while suspended. The count survives, and the Q1 expiry uses a monotonic clock that excludes suspend time. A ring resumes for its remaining time. Out of scope. |
| T4 | Power-off, a killed user service, headphones, hardware mute | Not covered (the ring limits). |
| T5 | Logged-out greeter, other accounts, TTY, SSH | Not covered. |
| T6 | Stolen phone or web session | Can arm and stop; cannot disarm without a UV passkey. Shared lockout. |
| T7 | Thief at the locked PC | Only types passwords, which is the trigger. Cannot reach the GUI, the files or the kill switch. |
| T8 | State-file tampering by another uid | Refused by owner, mode, `O_NOFOLLOW` and size checks. Unreadable means disarmed and is shown. |
| T9 | Journal flood | Bounded by the alerts pipeline, the channel (32) and the machine (at most one ring per ring period). |
| T10 | Privacy | Counts and fixed sentences only (O-2). |
| T11 | Stale trust after a locker upgrade (F3) | 10 s re-resolution through the stable path, with a bounded history; no restart. |
| T12 | Locker that never sets `LockedHint` (F7) | Visible `lock_state_not_reported`, never silent. |

---

## A. ADR draft (`AI/DECISIONS.md`)

> * **[2026-12-10] Intruder Alarm: Local Lock-Screen Trigger of the Ring Through the New
> `soos-intruder` Crate (GitHub #743; matrix ITA1–ITA25; amends ADR 2026-12-03 "Find-My-PC Ring …",
> its #739 amendment, ADR 2026-10-06 "Failed-Password Alerts …" and ADR 2026-12-02 "Journal Follower
> Scope …") — Status: Proposed (owner decisions and answers of 2026-12-10):**
>
> *Decision.* When `intruder_alarm = true` (it requires `password_alerts = true` and `ring = true`,
> exit 78 otherwise) and the owner has armed the alarm, the PC plays the `soos-ring` alarm at 100 %
> for 30 s. It does so at the `intruder_alarm_threshold`-th failed password (1..=10, default 3) at
> the lock screen: journal class `lock_screen`, a wrong password or a `pam_faillock` lock-out, never
> sudo, login or other services, and only while logind reports the session locked. Failures count
> since the last reset: an observed unlock, arming, the end of an alarm, the kill switch released,
> session loss or a service start. A partial count also expires after 10 minutes without a new
> lock-screen failure (monotonic time, exactly 600 s expires). The ring stops at an observed unlock,
> a disarm, the kill switch or session loss, with every `soos-ring` restore guarantee. After it ends,
> failures count again.
>
> *Arming.* A state file `remote-intruder-alarm.json` next to `remote.toml` (0600, owner only;
> missing or unreadable means disarmed and is shown), written by `soos-gui` (never as root) and by
> `soos-remote`, polled every second. A phone arm needs a signed-in caller and is allowed under the
> kill switch, where the alarm stays inert and says so. A phone disarm needs a fresh user-verified
> passkey assertion of the new purpose `IntruderDisarm` (its own pools, shared lockout). Stopping
> uses `POST /api/ring/stop` and keeps the alarm armed.
>
> *Amendments.* "Every start needs a fresh passkey" (ADR 2026-12-03) and the #739 rationale for
> removing the cooldown and the hourly cap ("every start already needs a passkey") now apply to
> phone-initiated rings only. The intruder trigger has no assertion and no cooldown. It is bounded
> by its own machine: at most one ring per ring period, failures during a ring ignored, the threshold
> needed again. It can only be caused by failed passwords that journald attributes to a configured
> lock-screen program. Its worst abuse is a nuisance alarm, never an unlock. "Ringing is not a theft
> deterrent" is narrowed: the find-my ring stays a locator; the intruder alarm is a best-effort
> deterrent with the same limits. One ring at a time: an alarm takes over a playing find-my ring, and
> a find-my start during an alarm is refused.
>
> *Push.* Alarm counts travel in the activity notice (`intruder_alarms`, `intruder_alarms_silent`,
> additive, `PAYLOAD_VERSION` 1). Generic previews do not name the alarm.
>
> *Journal.* `journalctl` is resolved from fixed root-owned candidates (`/usr/bin`,
> `/run/current-system/sw/bin`). Lock-screen programs are re-resolved every 10 s with a bounded
> history of canonical targets. The NixOS module exposes stable root-owned paths
> `/etc/soos/lock-screen/<name>` (`services.soos.remote.lockScreenPrograms`).
>
> *Crate.* `soos-intruder` (pure machine, state-file codec, strobe timing; no Tokio, no soos
> dependency, `#![forbid(unsafe_code)]`; consumers `soos-remote` and `soos-gui`). The forbid-unsafe
> list goes from 17 to 18, and the RMC-S4 allow-list gains `soos-intruder`.
>
> *Delivery.* Three PRs (1a journal and NixOS, 1b alarm on the PC, 1c phone).
>
> *Lights (PR 2/3).* Strobe ×3 (3 × (60 ms on, 60 ms off) + 400 ms). The screen part is a red edge
> vignette with a clear centre, drawn by the locker because `ext-session-lock-v1` forbids other
> clients. Exact on the quickshell scene and `soos-lock-widget`, approximated on hyprlock, none
> elsewhere. The about 8.3 Hz in-burst rate on the edges is kept by the owner; the photosensitivity
> limit (WCAG 2.3.1) is recorded.
>
> *Residuals.* #706 (stuck hint), the asynchronous hint race at lock (under 1 s), same-uid forgery,
> same-uid deletion or corruption of the state file (it disarms, audited as `intruder alarm disarmed
> source=file`; part 1c), no lid-close trigger, `sudo`/`su` classes on NixOS. Phone arm and disarm
> audit lines carry `path` and the credential fingerprint (part 1c).

---

## Resolution of the plan evaluation (revision 2)

| Finding | Resolution |
|---|---|
| F1 | §1b.5 expiry rule (monotonic, `>=` 600 000 ms, checked before counting), test 8, ITA7, ADR |
| F2 | Kill switch tracked in every state (§1b.5); phone arm `200 armed` (§1c.2); GUI arm allowed; tests 7, 19, 34; ITA12, ITA21 |
| F3 | Fact corrected (F-d); 10 s re-resolution with bounded history (§1a.3); `lockScreenPrograms` option (§1a.4); tests 2, 3, `ia1a`; ITA2, ITA3 |
| F4 | Test 13 vectors corrected (300 ms is off; 240 and 299 are on) |
| F5 | M1–M4 listed with exact assertions; ADR 2026-10-06 / 2026-12-02 and Docs line 449 amended; project-facts drift |
| F6 | Test 4 (three-line fixture, all orders, root-side check never lock screen), ITA4 |
| F7 | `lock_state_not_reported` reason, audit and card sentence (§1b.5) |
| F8 | Split into 1a, 1b and 1c |
| F9 | `ring_unavailable` reason; trigger → silent push and re-arm (§1b.6, test 24) |
| F10 | Owner set and cleared under `start_lock`, compare-then-clear; end detected through the owner change (§1b.6, test 23) |
| F11 | Separate GUI module; disabled as root; `REMOTE_KEY_NAMES` untouched (§1b.9, test 33) |
| F12 | `Option<i64>` / `Option<bool>`: type errors are `Syntax`, range errors are `IntruderThreshold` (§1b.3, test 14) |
| F13 | `Sec-Fetch-Site` absent, `same-origin` or `none` (§1b.7, test 25) |
| F14 | Scripted `RingControl` and paused time; one bounded real-supervisor test (§1b.11) |
| F15 | Owner answers folded in (Part 0); ADR narrows #739; Docs named by title |
| F16 | Engine outside `supervised`, panic restart, ends only on `closing` (§1b.6, test 30) |

## Revision 3 (2026-12-10): plan evaluation of revision 2 approved; minor findings folded in

| Finding | Where |
|---|---|
| R1 | §1a.5: the `nix eval` check uses a string path, with the exact command; host evidence E4; the static invariant `ia1a` stays the CI gate; ITA3 |
| R2 | §1a.3: the raw configured list reaches `run_follower`; the history survives follower restarts; re-resolution runs before the triggering line; the effective interval is 10–12 s; test 3 |
| R3 | §1a.3: coverage is `Monitored` only while a configured entry's current target exists; test 2 |
| R4 | §1a.5 test 4 is labelled a characterization and regression test |
| R5 | §1b.6: the `since_last_end` end check is dropped (owner + `Idle` checks suffice) |
| R6 | §1a.5 M1: exact needles `var_os("PATH")`, `var("PATH")` and `"which"` |
| R7 | §1b.6: after 5 engine panics in 60 s, the status reason is `engine_failed` (priority 1, card sentence) instead of ending `serve`; test 30 |

## Spec exit check

- Every decision D1–D7 and Q1–Q10 maps to a rule, route, constant, test and matrix row in its part.
- Every numeric value has a bound:
  - threshold 1..=10;
  - count `u8` below the threshold;
  - expiry 600 000 ms;
  - file ≤ 256 B;
  - channel 32;
  - trusted lock-screen list ≤ 16;
  - history 3 per entry;
  - pools as for the ring;
  - saturating push counters.
- Sentinels are defined: a missing or unreadable file means disarmed; an absent threshold is 3; 0 is
  refused; a read error keeps the observation; a backward wall clock lowers the floor; a wall clock
  step never touches the expiry.
- Errors never ring and never disarm silently. Every inert state is visible. Every stop restores the
  volume.
- No change to PAM, the daemon or the authentication latency path.

## Part 3b — Clean strobe on every device, and devices OpenRGB cannot read (revision 6, owner decisions of 2026-12-12)

Base: `origin/main` `3e826dbd` (includes PR #821, PR 4a: ITA43–ITA48, walkthrough 409). Branch
`fix/lights-onboard-restore`. This part uses **ITA49–ITA54** and **walkthrough 410**. Crates
touched: `soos-lights` only (behaviour, its tests and docs). `soos-intruder` (its strobe API and
constants), the lock-screen vignette and all its consumers are **unchanged**. No change to
`soos-remote` code, the signal, PAM or the daemon. Inserted after Part 3, before Part S. Revision 3 superseded revision 2 (white after-state
kept; host tuning added: new rhythm, base-off, transitions only). Revision 4 folds in the plan
evaluation of revision 3; revision 5 applies the owner's correction that only the lights slow
down (§3b.12).

### 3b.0 Owner decisions (binding, GitHub #743, 2026-12-12) and host evidence

1. **Every device strobes**, external ones included. No skip value, no automatic skip. The
   `lights.toml` grammar is unchanged: `[devices] "<id_stable>" = "strobe" | "pulse" | "steady"`.
   Existing files stay valid (the owner's Legion `pulse` entry still parses and applies; it is no
   longer needed and the docs no longer suggest it).
2. **New rhythm for the RGB lights only** (owner correction, binding): `soos-lights` strobes
   150 ms on / 150 ms off ×3, then 750 ms off; table `[150,150,150,150,150,750]`, period 1500 ms.
   The lock-screen **vignette keeps** `soos_intruder::strobe` (60 ms on/off ×3 + 400 ms pause,
   760 ms period), unchanged. `SOOS_REDUCE_MOTION=1` keeps the 1 Hz `[500,500]` pulse for both.
3. **Base-off, then transitions only**, for every device whose active mode is a saving hardware
   mode (§3b.3): at the alarm start set its saved base to black once, drive it in its non-saving
   flash mode sending only the on/off transitions, and restore the real base at the end.
4. **Devices OpenRGB cannot read** (G502, Wooting) go back to **white** after the alarm, as in
   revision 2 (§3b.4). Readable devices are restored exactly as captured.
5. `probe list` states the after-alarm behaviour per device; `probe flash` honours `lights.toml`
   with the service's uniqueness rule (§3b.6).
6. Follow-up, **not this PR**: blink white-only keyboard backlights through UPower
   `KbdBacklight` when OpenRGB has no keyboard (own issue).

Host evidence (OpenRGB 1.0rc3 on 127.0.0.1:6742; redacted captures `controller-0..3-v4.bin`,
serial and location verified empty; prototypes `orgb_keepalive.py`, `orgb_base_off_edges.py`,
`orgb_base_off_slow.py` in the session scratchpad):

| Capture | Device | Active mode | Colours | Class |
|---|---|---|---|---|
| 0 | Legion 7 Gen 10 | `Static`, per-LED, flags `0x2b0` (`AUTOMATIC_SAVE`); a non-saving `Direct` exists | all `0xffffff` | readable, **saving base** → base-off |
| 1 | Logitech Lightspeed receiver | `Off`, `color_mode` NONE, 1 LED | `0` | readable, non-saving → unchanged |
| 2 | G502 X PLUS | `Direct` `0x20`, per-LED, 8 LEDs | all `0` | **unreadable** → white after |
| 3 | Wooting 60HE v2 | `Direct` (only mode), per-LED, 67 LEDs | all `0` | **unreadable** → white after |

Owner observations: (a) the Legion in `Direct` falls back to its saved base (`Static` white)
between updates and on all-black frames, so every blink glitched (base/black/red); (b) solid red
with a 50 ms continuous resend was clean, but a continuous resend during a strobe backlogs (first
burst clean, then degraded); (c) clean result: base set to black once (`UPDATELEDS` all black +
`UPDATEMODE` of the active saving mode), then `Direct` with only the on/off transitions, then the
saved colours and the active mode written back; (d) 60 ms was too fast for the Legion; 150/750
approved.

### 3b.1 Why a snapshot can be wrong (OpenRGB 1.0rc3, `/nix/store/n09krqvngbwpkar40marx95djx265dmz-source`)

- `RGBController/RGBController.h:330` `int active_mode = 0;`; `RGBController.cpp:1913`
  (`SetupColors`) `colors.resize(total_led_count)` (zero-filled): until a client writes, a
  controller reports **mode 0 with all-black colours**.
- Logitech HID++ 2.0: `RGBController_LogitechHIDPP20.cpp:379-399` pushes `Direct` (per-LED) first
  when the device has per-key lighting, then `Off`; `LogitechHIDPP20Controller.cpp:2549-2557`
  (`Initialize`) changes no device state (the onboard effect keeps running); `:2560-2592`
  (`Shutdown`) restores the onboard mode only when the server shuts the controller down (server
  restart, replug). The SDK protocol 3–4 has no request for it.
- Wooting: `RGBController_WootingKeyboard.cpp:626-631` `Direct` is the only mode. The V1/V2/V3
  constructors call `SendInitialize()` (`WootingV2KeyboardController.cpp:49`,
  `WootingV3KeyboardController.cpp:48`), which sends `WOOTING_COLOR_INIT_COMMAND`
  (`WootingKeyboardController.cpp:64-66`, `.h:25`); the visible onboard profile is unchanged until
  colours are sent. `WOOTING_RESET_ALL_COMMAND` (`.h:24`) is unused by the driver and not reachable
  through the SDK.
- Consequence: "active per-LED mode, every colour black" is OpenRGB's unwritten state, not the
  device's lighting; writing it back turns the device dark.

### 3b.2 Lights rhythm (`soos-lights` only; the vignette rhythm is unchanged)

Placement: the table lives in `crates/lights/src/driver.rs`, not in `soos-intruder`. Reason
(smaller blast radius): `soos_intruder::strobe` is the vignette's contract (the QML snippet test
`test_ia2_snippet_strobe_matches_the_intruder_constants`, lockstatus `StrobeCursor` for
`--alarm-frame`/`--watch`, ITA19, ITA46); keeping it byte-for-byte unchanged means no change to
`soos-intruder`, `soos-lockstatus`, the invariants or the vignette docs, and the slower rhythm is
a property of the lighting hardware (the Legion could not follow 60 ms), owned by its only
consumer. The reduced-motion pulse stays shared (`soos_intruder::strobe::steps(true)`).

```rust
// crates/lights/src/driver.rs
/// Lights strobe: one flash is on this long (owner host tuning, 2026-12-12).
pub const LIGHTS_FLASH_ON_MS: u64 = 150;
/// Lights strobe: then off this long.
pub const LIGHTS_FLASH_OFF_MS: u64 = 150;
/// Lights strobe: the last off step of a burst (the off time plus a 600 ms pause).
pub const LIGHTS_LAST_OFF_MS: u64 = 750;
/// Lights strobe period: `3 * (150 + 150) + 600` ms.
pub const LIGHTS_STROBE_PERIOD_MS: u64 = 1500;
/// The lights strobe table: three flashes, then the pause (even steps on).
pub const LIGHTS_STROBE_STEPS: [(bool, u64); 6] = [
    (true, LIGHTS_FLASH_ON_MS), (false, LIGHTS_FLASH_OFF_MS),
    (true, LIGHTS_FLASH_ON_MS), (false, LIGHTS_FLASH_OFF_MS),
    (true, LIGHTS_FLASH_ON_MS), (false, LIGHTS_LAST_OFF_MS),
];
const _: () = assert!(
    LIGHTS_FLASH_ON_MS * 3 + LIGHTS_FLASH_OFF_MS * 2 + LIGHTS_LAST_OFF_MS == LIGHTS_STROBE_PERIOD_MS
);
```

- `pattern_steps` (`driver.rs:182`): `Strobe` → `steps(true)` when reduced, else
  `&LIGHTS_STROBE_STEPS`; `Pulse` → `steps(true)`; `Steady` → empty (the only behavioural
  change). The module doc (`driver.rs:1-3`) and the `Pattern::Strobe` doc (`:23`) now name
  `LIGHTS_STROBE_STEPS`. Nothing else in the driver changes (absolute deadlines from one origin,
  no catch-up, one frame per boundary).
- Unchanged and not migrated: `crates/intruder/src/{lib.rs,strobe.rs}`,
  `crates/intruder/tests/strobe_tests.rs` (ITA19), `crates/intruder/tests/lights_seam_tests.rs`
  (it pins `soos_intruder::strobe::steps`, which stays the vignette table), lockstatus
  `StrobeCursor` and `lockstatus_alarm_tests.rs` (ITA46), the QML snippet
  (`Docs/LOCKSCREEN_WIDGET.md:467`), the ia2/ia2b/ia4 invariants, and the vignette docs
  (`Docs/LOCKSCREEN_WIDGET.md`, `Docs/INTRUDER_CRATE.md`, `Docs/REMOTE_COMPANION.md:1990`).
- **Photosensitivity wording.** Vignette text stays as it is (about 8.3 Hz inside a burst, above
  the WCAG 2.3.1 three-flashes-per-second threshold, warning plus `SOOS_REDUCE_MOTION=1`). Lights
  text becomes: "a 300 ms cycle inside a burst (3 flashes in 900 ms, then 750 ms dark, a 1.5 s
  period), at most three flashes in any one second", i.e. at the WCAG 2.3.1 general limit for the
  commanded signal; a device whose saving base cannot be blackened (`color_mode` NONE or RANDOM,
  §3b.3) can still show extra visible transitions; it remains a large saturated-red flash for
  everyone in the room, so the warning and `SOOS_REDUCE_MOTION=1` (1 Hz) stay. Lights-only places
  to change: `Docs/LIGHTS_CRATE.md:4-9` (banner), `Docs/LIGHTS_CRATE.md:148` ("slower than 60 ms
  per frame" → 150 ms), `Docs/NIXOS.md:375`, `Docs/REMOTE_COMPANION.md:2005-2008` (the "Room
  lights" paragraph only), `nix/module.nix:179, 204`.

### 3b.3 Base-off for saving modes, transitions only (`soos-lights`)

New pure module `crates/lights/src/base.rs`:

```rust
/// The one base-off write of a device at the alarm start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseOff {
    /// The active (saving) mode index, written back with `UPDATEMODE`.
    pub mode_index: usize,
    /// The active mode as read; for a mode-specific colour mode its `colors` are all 0.
    pub mode: Mode,
    /// `Some(n)`: send `UPDATELEDS` with `n` black colours first (per-LED active mode).
    pub black_leds: Option<usize>,
}

/// `Some` iff: the plan is `PerLed` or `ModeColor` (not `CustomMode`, not `Skip`); the active
/// mode exists and has `MODE_FLAG_AUTOMATIC_SAVE`; the plan's mode index differs from the active
/// mode index (a plan on the saving mode itself is C11 steady and needs no base-off); the active
/// mode's `color_mode` is PER_LED (`black_leds = Some(leds.len())`, `<= MAX_LEDS`) or
/// MODE_SPECIFIC (`colors` set to 0, `black_leds = None`); and its colours are not already all
/// black (nothing to change, no write). Any other `color_mode` (NONE, RANDOM): `None`, a
/// documented limit (an effect base may still show between frames).
#[must_use]
pub fn base_off(c: &Controller, plan: &Plan) -> Option<BaseOff>;
```

Activation (`activate_scoped`, `lifecycle.rs`):
- Order per activation: list → snapshot (`snapshot_for_restore`, §3b.4) → **runtime record
  written** (C17, unchanged) → **durable base copy written** (§3b.3a; when it cannot be written:
  one WARN `light base copy not written: base-off skipped`, and no base-off is sent in this
  activation) → **base-off** for each `Found` with `Some(BaseOff)`, on the activation connection,
  in this order: `UPDATELEDS` black (when `black_leds`), then `UPDATEMODE(mode_index, mode)`; one
  attempt, no retry; on a send error one INFO `light base-off failed` with the index, and the
  device still strobes and is restored → **settle** (only when at least one base-off was sent):
  one `conn.confirm()` round trip (`REQUEST_PROTOCOL_VERSION`, `transport.rs:371`) on the
  activation connection, then `clock.sleep_until_ms(now + BASE_OFF_SETTLE_MS)` on the injected
  `Clock` → custom-mode path → drivers (their `origin_ms` is taken after the settle, as today after
  the custom-mode path).
- `pub const BASE_OFF_SETTLE_MS: u64 = 300;` (`base.rs`). Why: OpenRGB 1.0rc3 applies
  `UPDATEMODE`/`UPDATELEDS` asynchronously and merges them in a per-controller thread
  (`RGBController/RGBController.cpp:2052-2060` set flags only; `:2110-2150` device thread, 1 ms
  poll, reads `active_mode` when it runs). Without a pause the driver's `UPDATEMODE(Direct)` can be
  merged with the base-off `UPDATEMODE(Static)` and the black base is never saved (observation a
  returns at random). The owner's clean prototype paused 300 ms (`orgb_base_off_edges.py:29-31`).
  A confirm failure ends the settle early (INFO), the strobe still starts. Cost: the lights start
  at most 300 ms later, only on activations that sent a base-off. Encoders are the existing
  `encode_update_leds` / `encode_update_mode` (C13: `mode_index < modes.len()` already holds).
- Applies to every device, not only the Legion. Today it hits: Legion capture (`Static` saving →
  `Direct`), and the synthetic `fixtures::legion(4)` (same shape). Not hit: G502, Wooting,
  receiver captures; `fixtures::g502()` (non-saving `Static`); the auto-saving `static_only`
  (plan on the active mode).
- **Transitions only**: the driver already sends exactly one frame per step boundary of the table
  and no periodic resend (Part 3, ITA38 "no frame other than the strobe frames"); every step of
  both tables changes state, so each frame is a transition. This part makes it a stated invariant:
  no keep-alive, no resend timer, ever (owner observation b). Reconnects re-send the plan's mode
  (Part 3) but **never** the base-off.
- **Restore**: unchanged code. The record holds the **real base** (snapshot taken before the
  base-off; for the Legion `Static` + white), so `restore_device` writes `UPDATEMODE(Static as
  read)` + `UPDATELEDS(saved colours)` and re-reads, with one retry when the re-read does not show
  the mode (C13). The Part 3 order is kept rather than the prototype's (LEDs, mode, 300 ms, LEDs):
  in the #815 host run the Legion restored correctly with it, and at the restore no later write
  follows on that device (the drivers are joined first, C19), so nothing can merge it away. The
  developer re-checks it on the host (E17); a failure there is a production fix of
  `restore_device`, not a test change. A kept record (C26b) keeps its entries, which were written
  before an earlier base-off, so they are real bases too.
- **Crash during the alarm**: the device reads `Direct` (non-saving) afterwards, so `base_off`
  returns `None` for it and the next activation sends no new base-off. The startup replay of the
  runtime record (or, if it is still pending when the alarm is seen again, the kept record, C26b)
  restores the real base. Only when the startup replay already restored the base before a still
  live alarm is seen again does that new activation send one new base-off (it is a new
  activation).
- **C11 re-check** (never write a saving mode **repeatedly**): per **activation** and per
  base-off device, exactly **two saving steps**: one base-off at the start and one restore at the
  end. Each step is at most 2 packets (`UPDATELEDS` + `UPDATEMODE`); a per-LED `UPDATELEDS` in a
  saving mode may itself save, so the firmware may see up to 4 flash writes per activation, plus at
  most one restore retry (C13). The count does not depend on the alarm length or the heartbeat.
  An activation is one live period of the signal: a signal that flaps (stops, then is live again
  within the 35 s liveness of Part 2b) adds two saving steps per cycle. Strobe frames go only to
  the non-saving flash mode. Owner: two saving steps per activation is negligible wear (accepted
  2026-12-12). The C11 amendment and the ADR say "two saving steps per activation (at most 2
  packets each, plus one restore retry)".
#### 3b.3a Durable base copy (closes the reboot residual)

Without it, a reboot or power loss after the base-off (the runtime record lives in tmpfs), or a
runtime record dropped after its one-hour limit, would leave the saving base black for good.

- File: `<state_dir>/lights-base.json`, `pub const BASE_COPY_FILE_NAME: &str = "lights-base.json";`.
- **State directory plumbing.** `Options` gains `pub state_dir: Option<PathBuf>`: the `soos`
  directory of the base copy, or `None` (no copy is read or written, so no base-off is ever
  sent). It is resolved once at start by a new pure helper in `overrides.rs` next to
  `overrides_path`:
  `pub fn state_dir(xdg_state_home: Option<&str>, home: Option<&str>) -> Option<PathBuf>` =
  `<XDG_STATE_HOME>/soos` when `XDG_STATE_HOME` is absolute, else `<HOME>/.local/state/soos` when
  `HOME` is absolute, else `None`. Both `cli.rs` (the service, next to `overrides_path` at
  `cli.rs:203-206`) and `probe.rs` (`probe flash`, `probe.rs:221-228`) call it with
  `std::env::var("XDG_STATE_HOME")`/`("HOME")` and fill the field. No other code reads these
  variables.
- **Directory creation (exact rule).** Only when a copy is about to be written (at an activation
  with at least one base-off candidate), never at startup:
  1. the base (`$XDG_STATE_HOME`, or `$HOME/.local/state`) and its missing parents up to the
     existing `$HOME` (or up to the first existing ancestor of `$XDG_STATE_HOME`) are created one
     component at a time with mode 0700 (`DirBuilder::mode(0o700)`, no `create_dir_all` race: an
     `AlreadyExists` is accepted only if `symlink_metadata` then shows a real directory); an
     existing component is accepted when it is a real directory (not a symbolic link); its
     owner and mode are not checked (it may be the distribution's);
  2. `soos/` is created 0700 when missing; when it exists it must be a real directory owned by
     the user with no group or other write bit (`mode & 0o022 == 0`);
  3. any failure → one WARN `light base copy not written: base-off skipped`, no copy, no base-off
     in this activation (the strobe and the exact restore still run).
  At startup and on the idle tick a missing directory or file simply means nothing to replay.
- Content: a `RestoreRecord` (same v1 codec, `deny_unknown_fields`, same bounds: at most
  `MAX_CONTROLLERS` entries, `MAX_LEDS` colours, the record's size cap) holding only the
  base-off devices' entries, i.e. their **real base** as read before any write. An entry for the
  same `id` replaces an older one (no growth across activations).
- Storage rules (reuse of `record.rs`): the record I/O functions take the file name as a
  parameter (`write_record_file(dir, name, uid, rec)`, `read_record_file`, `delete_record_file`;
  the existing `write_record`/`read_record`/`delete_record` call them with `RECORD_FILE_NAME`, no
  behaviour change). Atomic write (temp `O_EXCL | O_NOFOLLOW`, 0600, `rename`); read refuses a
  symbolic link, a file not owned by the user, group- or other-accessible modes, and oversize. The
  `soos` directory is created 0700 when missing; an existing one must be owned by the user and not
  group- or other-writable, else no copy (WARN, base-off skipped). The unit has no `ProtectHome`
  and `UMask=0077` (`packaging/soos-lights.service`); if hardening later adds `ProtectHome`, the
  unit needs `ReadWritePaths=%S/soos`.
- Deletion: after the restore, each base-off device whose restore is `Restored` loses its entry;
  the file is deleted when empty. `Failed`/`Vanished` entries stay.
- **Matching.** Every lookup of a copy entry uses `match_record` (`lifecycle.rs`, the runtime
  replay's matcher): the full identity `id`, else the location-free `id_stable` when it is unique
  on both sides. A device moved from `HID: /dev/hidraw3` to `/dev/hidraw7` across a reboot is
  therefore still found. An unmatched entry is kept.
- **Stale copy and a new alarm (chosen: carry, like a kept record).** At activation, after the
  fresh snapshots and **before** the kept runtime record is applied (C26b), the copy is read; each
  entry matched to a listed device that reads exactly the base-off state (rule below) replaces that
  device's fresh entry in the new runtime record, and stays in the copy. Such a device reads its
  saving mode all black, so `base_off` returns `None` (already black): no extra saving write, and
  its §3b.4 "unreadable → white" result is overridden by the real base. The kept runtime record,
  applied after, wins when both exist (it is newer). This was chosen over replaying the copy
  before activating because a replay would add one saving write followed at once by a new
  base-off (two more flash writes) and delay the lights; carrying writes nothing and reuses the
  C26b path. The new copy written by this activation = the carried entries + the entries of the
  devices that get a base-off now.
- Replay (`recover_base_copy`, called at startup and on the existing idle retry tick while the
  file exists, after the runtime-record recovery, never while an activation runs): list the
  server; for each entry, find the device with `match_record` (above). Replay it through `restore_device` **only** while the device still reads exactly the
  base-off state: active mode index equal to the entry's, that mode flagged
  `MODE_FLAG_AUTOMATIC_SAVE` with the entry's mode name, and its colours all black (per-LED
  `colors`, or the mode's `colors` for a mode-specific mode). A device present in any other state
  has been restored or re-set since: drop its entry with no write. An absent device or an
  unreachable server keeps the entry (bounded, idempotent, so no age limit). One INFO
  `light saving base replayed` with the index per replay.
- Result: after a reboot during the alarm the Legion reads `Static` black, so its white base is
  written back at the next start (or as soon as OpenRGB is up, or carried into the next alarm's
  record); it never needs a replug, power cycle or manual colour.
- **Uninstall.** The file is user-owned state under the user's home; `scripts/uninstall.sh`, the
  packages and `services.soos.lights.enable = false` leave it (harmless: it is only read by
  `soos-lights`). `Docs/LIGHTS_CRATE.md` §10 and §8 (uninstall notes) say so and give the removal:
  `rm -f "${XDG_STATE_HOME:-$HOME/.local/state}/soos/lights-base.json"` (and `rmdir` the `soos`
  directory when empty), after the device shows its normal lighting. Remaining residual (documented, §10): the state file deleted or refused
  by the user, or an unreachable state directory, before the replay; then the owner sets the
  colour again in the OpenRGB GUI or the vendor tool (replugging does not help a saved base).

### 3b.4 Devices OpenRGB cannot read: white after the alarm (revision 2, unchanged in substance)

New pure module `crates/lights/src/after.rs`:

```rust
/// The colour written to an unreadable device after the alarm (`0x00BBGGRR`, white).
pub const AFTER_WHITE: u32 = 0x00FF_FFFF;

/// The active mode exists and is per-LED (`driver::is_per_led`, made `pub`: flag
/// `MODE_FLAG_HAS_PER_LED_COLOR` and `color_mode == MODE_COLORS_PER_LED`), the device has at least
/// one LED, and every colour is black (`c & 0x00FF_FFFF == 0`; an empty list counts as black).
#[must_use]
pub fn is_unreadable(c: &Controller) -> bool;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterState {
    /// Readable: the snapshot as read (Part 3).
    Current,
    /// Unreadable: this non-saving per-LED mode, every LED white.
    White { mode_index: usize },
    /// Unreadable, no non-saving per-LED mode: ends on its strobe-off frame (WARN).
    LeftDark,
}

#[must_use]
pub fn after_state(c: &Controller) -> AfterState;

/// `snapshot(c, protocol)` for `Current` and `LeftDark`; for `White`: same `id`/`id_stable`,
/// `mode_index` = the white mode, `mode` = its record as reported with `brightness =
/// brightness_max` when `MODE_FLAG_HAS_BRIGHTNESS`, `colors = vec![AFTER_WHITE; leds.len()]`
/// (`<= MAX_LEDS`, else `CodecError::Bound`).
pub fn snapshot_for_restore(c: &Controller, protocol: u32)
    -> Result<(RecordDevice, AfterState), CodecError>;
```

- White mode: `driver::pick` is split into `pick_among(modes, qualifies, preferred, saves: &[bool])`;
  `pick` = `[false, true]` (unchanged behaviour); white = `pick_among(modes, is_per_led, b"Direct",
  &[false])`. A `MODE_FLAG_AUTOMATIC_SAVE` mode is never chosen for white.
- `LeftDark` (every per-LED mode saves; the plan is C11 steady red): the entry is the snapshot as
  read (active per-LED mode, all black = the strobe-off frame), written once at the restore as C11
  allows; one WARN `light lighting unreadable, no non-saving per-LED mode: left dark` with the
  index. Writing nothing would leave the steady red frame.
- Call site: `lifecycle.rs:619` uses `snapshot_for_restore` instead of `snapshot`; one INFO
  `light lighting unreadable: white after the alarm` with the index for `White`.
- Record format unchanged (`RecordDevice`, `RECORD_VERSION`, `restore_device`, `shows_snapshot`,
  `match_record`, `replay_decision`, startup replay): crash replay and the next alarm give white
  (the device then reads `Direct` + white, readable). A record written by a pre-3b build within the
  last hour can replay black once (documented).
- Limits (documented): a device genuinely set to per-LED black comes back white (false positive);
  a driver that lists a non-per-LED mode first (the receiver: `Off` active, restored as `Off`) or
  reports non-zero defaults is not detected (false negatives, Part 3 behaviour).

### 3b.5 Interplay

Base-off (§3b.3) depends on the active mode's flags; white (§3b.4) on its colours. A device may
match both (saving per-LED active mode, all black): the base-off is skipped (already black) and
the after-state applies (`White` if a non-saving per-LED mode exists, else `LeftDark`). The record
is always the after-state of §3b.4 computed from the device as read before any write.

### 3b.6 `probe list` and `probe flash`

`probe list`: after each `id_stable` line, one line from `pub const` strings in `after.rs`:
- `Current`: `  after the alarm: restored to its current state`
- `White`: `  after the alarm: lighting not readable by OpenRGB: set to white after the alarm (replug or power-cycle the device for its onboard profile)`
- `LeftDark`: `  after the alarm: lighting not readable by OpenRGB and no non-saving per-LED mode: left dark after the alarm (replug or power-cycle the device for its onboard profile)`

and, when `base_off(c, &choose_plan(c))` is `Some`, a second line
`  saving base: set to black at the alarm start and restored at the end`. A device without LEDs
prints the `Current` line. Never a serial or a location.

`probe flash`:
- `--pattern` becomes optional: given, it forces the pattern (still subject to C11); absent, the
  device gets its `lights.toml` pattern under the service's uniqueness rule, else its plan default.
- It reads `lights.toml` as the service does (`cli.rs:205-206`: `overrides_path`,
  `read_overrides`); a refused file exits 78 before any connection (today `probe.rs:227` passes
  `Overrides::default()`).
- `Scope::One(u32, Pattern)` → `Scope::One(u32, Option<Pattern>)` (`pub(crate)`). `stable_ids` and
  `resolve_overrides` run on the **full** listing; the `Scope::One` filter (today
  `lifecycle.rs:603-605`, before the uniqueness check at `:607-612`) moves after it and keeps each
  device's resolved pattern.
- Base-off, transitions only and the white after-state apply unchanged (same `activate_scoped`).

### 3b.7 New tests (TDD contract)

Fixtures: the four captures go to `crates/lights/tests/fixtures/openrgb-1.0rc3/`, decoded with
`parse_controller(.., 4)`; the developer re-checks them with `strings` (no serial, location or
user data); bytes never edited; one test pins each capture's facts (table §3b.0).

Unit (`crates/lights/tests/driver_tests.rs`, `crates/lights/tests/after_tests.rs`,
`crates/lights/tests/base_tests.rs`):
1. Lights rhythm: `LIGHTS_STROBE_STEPS` = `[150,150,150,150,150,750]` summing to
   `LIGHTS_STROBE_PERIOD_MS` = 1500; `pattern_steps(Strobe, false)` is that table,
   `pattern_steps(Strobe, true)` and `pattern_steps(Pulse, _)` are `soos_intruder::strobe::steps(true)`;
   at most 3 rising edges in every 1000 ms window (exhaustive over two periods, via
   `step_position`); and `soos_intruder::strobe::steps(false)` is still `[60,60,60,60,60,460]`
   (the vignette is untouched).
2. `is_unreadable`: true for G502 and Wooting; false for Legion, receiver and every Part 3
   synthetic fixture; false with one colour `0x0000_0001`; true with only `0xFF00_0000`.
3. `after_state` / `snapshot_for_restore`: G502, Wooting → `White` at `Direct`, all `AFTER_WHITE`,
   no `AUTOMATIC_SAVE`; Legion, receiver → `Current` = `snapshot`; first per-LED mode saves, second
   does not → `White` at the second; only a saving per-LED mode → `LeftDark` = `snapshot`.
4. `base_off`: Legion capture and `fixtures::legion(4)` → `Some` (active `Static` index, mode as
   read, `black_leds = Some(leds)`); G502, Wooting, receiver captures, `fixtures::g502()`,
   `static_only` with `AUTOMATIC_SAVE` → `None`; a synthetic saving mode-specific active mode →
   `Some` with colours 0 and `black_leds = None`; a saving per-LED active mode already all black →
   `None`; a saving `color_mode` NONE active mode → `None`.

Fake server (`lifecycle_tests.rs`, `developer_tests.rs`, `common/fake_server.rs`):
5. Service activation on the four captures, ~4 s: (i) the record file exists before the first
   change packet and holds the Legion's real base (`Static`, white), never black; (ii) the Legion
   gets exactly **one** `UPDATELEDS` all black followed by **one** `UPDATEMODE(Static)` before its
   `UPDATEMODE(Direct)`, and after the restore exactly one `UPDATEMODE(Static as captured)` +
   saved colours: `UPDATEMODE` on a saving mode = 2 for the whole activation (no retry case); (iii)
   real clock, grid membership only: the grid is `boundaries(pattern_steps(Pattern::Strobe, false), ..)`
   anchored at `t_first`, the time of the first driver frame (red `UPDATELEDS` after its
   `UPDATEMODE(Direct)`) of the first driven device (the drivers' `origin_ms` is not observable);
   every driver frame of every device maps to a distinct boundary `b` with
   `t + 5 >= t_first + b && t <= t_first + b + 45` (as `driver_tests.rs:736-745`), and consecutive
   driver frames of one device are ≥ 100 ms apart; (iv) G502 and Wooting end on
   `Direct` with the last `UPDATELEDS` all `0x00FF_FFFF`, no black `UPDATELEDS` after the restore
   starts, and no `UPDATEMODE` ever names a saving mode for them; (v) Legion and receiver end with
   `visible_state` equal to the captures.
6. Crash replay: the record left during the alarm replays the Legion's real base (`Static` white)
   and white for G502/Wooting.
7. Second alarm after a full restore: one base-off again (2 saving writes per alarm), G502/Wooting
   snapshot white and restored white.
5b. Transitions only, injected clock (`driver_tests.rs`): the driver on the Legion plan with a
   `FakeClock` that also returns spurious early wakes every 10 ms (new `FakeClock` option)
   sends exactly one `UPDATELEDS` per boundary of `boundaries(pattern_steps(Pattern::Strobe, false), 3000)` and no other
   change packet after its `UPDATEMODE(Direct)`; the same for the pulse table.
5c. Settle: with the Legion fixture, the activation sends a `REQUEST_PROTOCOL_VERSION` on its own
   connection after the base-off `UPDATEMODE(Static)`, and no driver change packet for any
   device is earlier than `BASE_OFF_SETTLE_MS - 10` ms after that `UPDATEMODE`; with a recording
   clock, the settle deadline is requested iff a base-off was sent (a Wooting-only server: none).
5d. Durable base copy: (i) during the alarm `lights-base.json` holds the Legion's real base
   (`Static` white), mode 0600, and only base-off devices; after a verified restore it is gone;
   (ii) reboot simulation (no runtime record, the copy present, the server serving the Legion as
   `Static` all black) → startup replays `Static` white and deletes the copy; (iii) the Legion
   served as `Static` white → no write, entry dropped; (iv) device absent → entry kept, no write;
   (v) a symbolic link, a 0644 file, or another owner's file → refused, never followed, WARN;
   (vi) an unwritable state directory, or `state_dir = None` → WARN (for the unwritable case) and
   no base-off packet in that activation, the strobe still runs and the restore is exact;
   (vii) location change: the copy written for the Legion at `HID: /dev/hidraw3`, the device then
   served at `HID: /dev/hidraw7` reading `Static` all black → matched by `id_stable`, replayed,
   copy deleted; (viii) stale copy plus a new alarm: the copy holds the Legion's real base, the
   server serves it as `Static` all black, the signal is live → the runtime record holds `Static`
   white (not the white `Direct` after-state), no base-off packet is sent, and after the alarm the
   Legion shows `Static` white and the copy is gone; (ix) directory creation: with
   `state_dir = <tmp>/a/b/soos` and `<tmp>/a` missing, the activation creates `a`, `b`, `soos` with
   mode 0700; an existing `soos` that is a symbolic link, mode 0777, or owned by another user (when
   the test can arrange it) → WARN and no base-off.
8. `probe flash` honours `lights.toml` (run with `env_clear()` plus temporary `XDG_RUNTIME_DIR`,
   `XDG_CONFIG_HOME` and `XDG_STATE_HOME`, so the base-off happens): `[devices] "<Legion id_stable>"
   = "pulse"` without `--pattern` → one base-off, then 1 Hz frames (`driver_frames` gaps ≥ 400 ms); `--pattern strobe` wins; two
   identical devices sharing `id_stable`, one flashed → no override, one `light override ambiguous`
   WARN; a refused `lights.toml` exits 78 with no packet sent.
9. `probe list` against the fake server: `White` lines for G502/Wooting, `Current` for Legion and
   receiver, the base-off line for the Legion only, no serial or location.
10. Isolation: every binary-level test uses `env_clear()`, temporary `XDG_RUNTIME_DIR`,
    `XDG_CONFIG_HOME` **and `XDG_STATE_HOME`** (pattern of `developer_tests.rs:297-307`, plus the
    new variable) and `--server-uid` of the test user; no test ever reads or writes the real home.
    Library-level tests get `state_dir` from the helpers (§3b.8), a per-test temporary directory,
    so parallel tests never share a copy. A unit test pins `state_dir()`: absolute
    `XDG_STATE_HOME` → `<it>/soos`; relative or missing → `<HOME>/.local/state/soos`; neither
    absolute → `None`.

Host evidence (owner): E16 `probe list` lines; E17 `probe flash` on each device: clean
150/750 rhythm on the Legion without `pulse`, G502/Wooting end white, Legion ends on its own white
base; E18 the lock-screen vignette still strobes at its original 760 ms rhythm.

### 3b.8 Test migrations (owner-authorized 2026-12-12, following from decisions 2 and 3)

Lights rhythm (decision 2: the `soos-lights` drivers now follow `LIGHTS_STROBE_STEPS`). Only
`soos-lights` tests that pin the old light timing migrate; each expectation is recomputed from the
lights table; no assertion is removed or loosened beyond the new rhythm. In every migrated test,
`steps(false)` used as the drivers' expected table becomes `pattern_steps(Pattern::Strobe, false)`
(`steps(true)` uses stay):

| Test | Old pin | New expectation |
|---|---|---|
| `crates/lights/tests/driver_tests.rs:333-338` (pattern table test) | `pattern_steps(Strobe, false) == steps(false)` | `== &LIGHTS_STROBE_STEPS[..]`; the other four lines unchanged |
| `crates/lights/tests/driver_tests.rs` step-position test (~345-410, `let t = steps(false)` → the lights table) | edges 1060/1120/1300/1760/1820, `at(1250)` index 4 | edges 1150/1300/1450/1600/1750/2500/2650: `at(1650)` index 4 on (ends 1750), `at(1750)` index 5 off (ends 2500), `at(2500)` index 6 (ends 2650), `at(999)` index 0 (ends 1150); reduced table unchanged |
| `driver_tests.rs:415-455` `test_ita38_strobe_frames_follow_steps_with_injected_clock` | clock 1520 → 12 boundaries, intervals `[60,…,460]` | clock 3000 → 12 boundaries, `deadlines.contains(&3000)`, intervals `[150,…,750]` |
| `driver_tests.rs:~499, ~545` | `deadlines.contains(&60)` negated | `&150` |
| `driver_tests.rs:570-603` `test_ita38_late_wake_skips_to_current_step` | deadline 120 woken at 250, end-of-step 300, clock 800, "6 (on at 760)", `!contains(&180) && !contains(&240)` | deadline 300 woken at 650 (step 4, `[600,750)`), `contains(&750)`, clock 1600, frames `[on, off, on, off, on]` (steps 0, 1, 4, 5, 6 at 1500), `!contains(&450) && !contains(&600)` (skipped steps 2 and 3) |
| `driver_tests.rs:613-640` `test_ita39_closed_connection_reconnects_once_then_continues` | `FakeClock(1520)` (6 reds) | `FakeClock(3020)`: 13 frames, 7 reds; `wait_packets(.., 6)` and `reds >= 6` kept |
| `driver_tests.rs:691-746` `test_ita39_stalled_device_does_not_delay_another` | stall 1500, sleep 2600, `fast < 1400 >= 8`, `slow >= 1400`, grid 2600 | stall 1600, sleep 3300, `fast < 1500 >= 5` (6 frames 0…750), `slow >= 1500`, grid `boundaries(.., 3300)`; the grid-membership loop unchanged |
| `driver_tests.rs:751-785` `test_ita38_two_devices_stay_in_step` (passes, but encodes the old table) | sleep 1700, `boundaries(.., 1520)`, `>= 120` | sleep 3200, `boundaries(.., 3000)`, `>= 150` (two bursts checked) |
| `crates/lights/tests/lifecycle_tests.rs:~390` | Wooting ≥ 10 frames in 1500 ms | ≥ 5 (6 boundaries per 1.5 s) |
| `lifecycle_tests.rs:499` (Legion, three-device override test) | `strobe_frames`, `min_gap_ms < 100` | `driver_frames`, `< 400` (strobe 150 ms vs pulse 500 ms; the base-off frame can no longer satisfy it) |
| `lifecycle_tests.rs:595-597` (two Wootings, no base-off) | `min_gap_ms < 100` | `< 400`, `strobe_frames` kept |
| `lifecycle_tests.rs:800` (heartbeat, Legion) | `strobe_frames`, `max_gap < 600` | `driver_frames`, `< 900` (longest step 750 ms) |
| `lifecycle_tests.rs:110-116` helper `flashing(server, d)` | any `UPDATELEDS` | waits for a red frame: an all-`RED` `UPDATELEDS`, or an `UPDATEMODE` whose mode colours are all `RED` (mode-colour devices); the base-off black frame no longer counts |

Test helpers (follow from the new `Options.state_dir` field and decision 3; no assertion
changes): `tests/common/mod.rs:56` `options()` and `developer_tests.rs:394` `raw_options()` set
`state_dir: Some(dir.path().join("soos"))` (the per-test temporary runtime directory, already
0700 and unique per test), so Legion tests get a real base-off and never touch the real home.
Any other `Options` literal the developer finds gets the same field.

Annotation, not a migration: `driver_tests.rs:330-332` `test_ita38_pattern_steps_from_intruder`
keeps its name; its doc comment becomes "the reduced and pulse tables come from
`soos_intruder::strobe::steps(true)`; `Strobe` uses the lights table `LIGHTS_STROBE_STEPS`
(Part 3b)". Its `Strobe, false` assertion is migrated as listed above.

Base-off (decision 3: the synthetic Legion's active `Static` saves, so activation now writes one
black `UPDATELEDS` and one `UPDATEMODE(Static)` to it before `Direct`): tests that read the
synthetic Legion's frames with `strobe_frames` count the base-off black frame as an off frame. A new helper
`driver_frames(packets, device)` (the `strobe_frames` after the device's first `UPDATEMODE` to a
non-saving mode) replaces `strobe_frames` for the synthetic Legion at `lifecycle_tests.rs:499`,
`:563-568` (`test_ita39_override_survives_location_change`, pulse gaps ≥ 400, values unchanged)
and `:800`; the `flashing` helper waits for a red frame (table above). No guarantee is weakened:
each assertion still distinguishes strobe from pulse on the driver's own frames.

Matrix text: ITA19 and ITA46 are unchanged (vignette). ITA38 gains one sentence: "the lights
follow their own table `LIGHTS_STROBE_STEPS` (150/150 ×3 + 750 ms, 1.5 s; Part 3b), the
reduced pulse stays `soos_intruder::strobe::steps(true)`; `test_ita38_steps_strobe_table` keeps
pinning the vignette table"; its "boundaries 60/120/…/760" wording becomes "150/300/…/1500". `test_ita38_auto_saving_mode_color_device_held_steady` is not
affected (plan on the active mode, no base-off).

No `soos-intruder`, `soos-lockstatus`, invariant or vignette test migrates. Line numbers marked
`~` are approximate (verified by the evaluator); the developer runs the `soos-lights` suite and the
`soos-intruder`, `soos-lockstatus` and `soos-invariants` suites unchanged (they must pass as they
are), and lists every
migrated test in the walkthrough with the decision it follows from. Any other failing test is a
production bug, not a migration.

### 3b.9 Docs, matrix, ADR, walkthrough

- `Docs/LIGHTS_CRATE.md`: lights rhythm and WCAG note (§1 banner, `LIGHTS_STROBE_STEPS`); §4/§5 a "Saving base modes" subsection
  (base-off, transitions only, two saving writes per alarm, `color_mode` NONE limit) and a "Devices
  OpenRGB cannot read" subsection (rule, §3b.1 evidence, white, `LeftDark`, false
  positive/negatives, "replug or power-cycle the device for its onboard profile"); §6 the
  `lights.toml` example no longer uses `pulse` for a keyboard (an example `"…" = "steady"` with the
  comment that the default strobe suits every tested device); §7 the record holds the real base and
  the white after-state; §9 `probe flash` optional `--pattern` and `lights.toml`, the `probe list`
  lines and the base copy (location `state_dir`, creation rule, uninstall leftover and its removal
  command); §10 residuals (base copy unavailable: the owner sets the colour again,
  a replug does not help a saved base; pre-3b record; `color_mode` NONE/RANDOM saving bases). The white mode is chosen by flags,
  never by an owner-supplied mode name (no owner mode-name input exists; the 64-byte bound of the
  first draft is dropped).
- Lights rhythm docs: the lights-only list of §3b.2. The vignette docs and snippet are unchanged,
  except two phrases of `Docs/INTRUDER_CRATE.md` that call the intruder table universal: `:29`
  "the step table of every reader" → "the step table of the lock-screen vignette and the shared
  reduced pulse (`soos-lights` strobes with its own `LIGHTS_STROBE_STEPS`)", and `:114` "strobes
  the room lights from `strobe::steps`" → "strobes the room lights with its own
  `LIGHTS_STROBE_STEPS` (reduced: `strobe::steps(true)`)". `Docs/LIGHTS_CRATE.md` was checked: it
  never names `soos_intruder::strobe::steps` as the lights table; §4 item 4 gains "with
  `LIGHTS_STROBE_STEPS`".
- `AI/VERIFICATION_MATRIX.md`:

| Row | Requirement | Tests |
|---|---|---|
| ITA49 | The RGB lights strobe with their own table `LIGHTS_STROBE_STEPS` (150/150 ×3 then 750 ms, 1.5 s; a 300 ms cycle inside a burst, at most 3 flashes per second); reduced motion stays the shared 1 Hz pulse; the vignette keeps `soos_intruder::strobe` (760 ms) unchanged | 1, migrated ITA38 lights tests, E17, E18 |
| ITA50 | A device whose active mode saves gets one base-off (black) after the record, then a confirm and a `BASE_OFF_SETTLE_MS` (300 ms) settle before the drivers, is driven in its non-saving mode with transitions only (no resend), and its real base is restored and crash-replayed: two saving steps per activation | 4, 5 (i–iii, v), 5b, 5c, 6, 7, E17 |
| ITA51 | Unreadable devices (per-LED active, LEDs, all black) still strobe and end white in a non-saving per-LED mode (never black, never a saving mode), `LeftDark` + WARN otherwise; readable devices restored exactly; no record format change | 2, 3, 5 (iv, v), 6, 7 |
| ITA52 | `probe flash` honours `lights.toml` with the service's uniqueness rule on the full listing; exit 78 on a refused file | 8, 10 |
| ITA53 | `probe list` states the after-alarm behaviour and the base-off per device, without serial or location | 9, 10, E16 |
| ITA54 | The base-off devices' real bases are kept in a 0600, owner-checked, atomic, bounded `<state_dir>/lights-base.json` (`Options.state_dir`: `$XDG_STATE_HOME/soos`, else `$HOME/.local/state/soos`, created 0700), matched with `match_record` (location changes survive), carried into the next alarm's record while the device reads its saving mode all black, replayed at start or on the idle tick under the same condition, deleted after a verified restore; no copy → no base-off | 5d (i–ix), 10 |

- `AI/DECISIONS.md`, amendment line appended to ADR 2026-12-12 "Intruder Alarm Lights Through
  OpenRGB" (the Part 2 vignette ADR is not amended: its rhythm is unchanged):

> *Amendment of 2026-12-12 (Part 3b, owner decisions after host tuning, GitHub #743; matrix
> ITA49–ITA54, walkthrough 410)*: (1) The RGB lights strobe with their own table in
> `soos-lights` (`LIGHTS_STROBE_STEPS`): 150 ms on / 150 ms off three times, then 750 ms off (1.5 s
> period, a 300 ms cycle inside a burst, at most three flashes in any second); the lock-screen
> vignette keeps `soos_intruder::strobe` (60 ms ×3 + 400 ms, 760 ms period); reduced motion stays
> 1 Hz for both. (2) A device whose active mode
> auto-saves (e.g. the Legion's `Static`) falls back to that saved base between updates, so
> soos-lights sets the base to black once after writing the restore record and a durable 0600
> copy of the real base (`$XDG_STATE_HOME/soos/lights-base.json`, replayed after a reboot only
> while the device still reads that black base), waits for a confirm and 300 ms
> (`BASE_OFF_SETTLE_MS`; OpenRGB merges updates asynchronously), drives the device in its
> non-saving flash mode sending only on/off transitions (never a continuous resend, which
> backlogs), and restores the real base at the end and on crash replay: two saving steps per
> activation (at most 2 packets each, plus one restore retry), accepted as negligible wear (C11
> now reads "never repeatedly"). (3) OpenRGB 1.0rc3
> reports an unwritten device as mode 0 with black colours (HID++ 2.0 and Wooting list `Direct`
> first while the onboard profile runs); such a device (active per-LED, all black) still strobes
> and is put back to white in a non-saving per-LED mode instead of the black snapshot; the onboard
> profile needs a replug or power cycle. (4) `probe flash` honours `lights.toml`. Record format
> unchanged; every device still strobes.

- Walkthrough `AI/walkthroughs/410_lights_clean_strobe_and_unreadable_devices.md` (after #821's
  409), listing the §3b.8 migrations with their justification.

### 3b.10 Invariants and bounds

- No new dependency, config key or unsafe code; `#![forbid(unsafe_code)]` stays;
  `base.rs` and `after.rs` are pure.
- C11 amended as above; C13 (mode index), C17 (record before the first change, now: runtime
  record, then base copy, then base-off) hold; logs are fixed text plus the device index.
- New I/O is limited to the base copy file (§3b.3a), same codec, bounds and file rules as the
  runtime record.
- Bounds: black and white colour vectors are `leds.len() <= MAX_LEDS` (4096); one base-off per
  device per activation; settle 300 ms once per activation; `DRIVER_JOIN_MS` (1000) still exceeds
  the longest step (750 ms) plus `STOP_POLL_MS` (stop latency grows to at most 750 ms).

### 3b.11 Exit check and evaluation history

Owner items → sections: 1 → §3b.0/§3b.6; 2 (lights only, vignette unchanged) → §3b.2, §3b.8; 3 → §3b.3; 4 → §3b.4; 5 → §3b.6; 6 →
§3b.0; docs/matrix/ADR/walkthrough → §3b.9. Findings F1–F12 of the evaluation of the first draft
stay resolved as in revision 2 (`[after]` table removed; `probe flash` fixed; corrected receiver,
Legion and Wooting facts; `is_per_led`; numbering after #821; hermetic tests).

### 3b.12 Resolution of the plan evaluation of revision 3

- F1: §3b.8 completes the migrations (closed-connection reconnect `3020`, stalled device
  `1600/3300/1500/>= 5`, two devices in step `3000/150/3200`) and migrates the ITA19/ITA38 matrix
  text.
- F2: `driver_frames` at `lifecycle_tests.rs:499`, `:563-568` and `:800`; `flashing` waits for a
  red frame; late-wake negations `450`/`600`.
- F3: confirm plus `BASE_OFF_SETTLE_MS` = 300 after the base-off, with test 5c; the restore order
  is kept and the reason is given.
- F4: "transitions only" is proven with the injected clock (5b); real-time tests check grid
  membership (+45 ms) and gaps ≥ 100 ms only.
- F5: C11 and the ADR say "two saving steps per activation (at most 2 packets each, plus one
  retry)" and name the flapping-signal case.
- F6: the durable base copy (§3b.3a, ITA54, test 5d) replaces the residual; the Legion wording no
  longer says "replug or power-cycle".
- F7: the crash sentence is corrected (no new base-off after a crash; the dropped-record case is
  covered by the base copy).
- F8: `Docs/LIGHTS_CRATE.md:148` is added; the WCAG wording is "a 300 ms cycle inside a burst, at
  most three flashes in any second" for the commanded signal, with the NONE/RANDOM caveat.
- F9: the lock-widget claim is removed and the real readers are named.
- F10: no change needed.

Revision 5 (owner correction, binding, 2026-12-12):

| Change | Where |
|---|---|
| The slower rhythm applies to the RGB lights only, through `LIGHTS_STROBE_STEPS` in `crates/lights/src/driver.rs` (smaller blast radius than a `soos-intruder` addition: no change to the vignette's contract crate). The vignette, `soos_intruder::strobe`, lockstatus `StrobeCursor`, the QML snippet, the ia2/ia2b/ia4 invariants, ITA19 and ITA46 stay unchanged, and their migrations are dropped. | §3b.0 item 2, §3b.2 |
| Migrations are restricted to `soos-lights` tests (`driver_tests.rs`, `lifecycle_tests.rs`). `lights_seam_tests.rs` is no longer migrated because it pins the vignette table. | §3b.8 |
| WCAG wording: the vignette text is unchanged (about 8.3 Hz, above 3/s). The lights text is "a 300 ms cycle inside a burst, at most three flashes in any second". | §3b.2, §3b.9 |
| Matrix ITA49 and ADR item (1) are reworded; E18 now checks that the vignette is unchanged. Everything else from revision 4 is kept: base-off and settle, transitions only, the white after-state, the base copy in `$XDG_STATE_HOME`, and `probe flash` honouring `lights.toml`. | §3b.7, §3b.9 |

Revision 6 (plan evaluation of revision 5):

| Finding | Resolution | Where |
|---|---|---|
| 1 MAJOR: the copy matched by full identity only | `match_record` (full `id`, else a unique `id_stable`); test 5d (vii) hidraw3 → hidraw7 | §3b.3a, §3b.7 |
| 2 MAJOR: the state directory was not plumbed or isolated | `Options.state_dir` from a pure `state_dir()` helper, resolved in `cli.rs` and `probe.rs`; exact 0700 creation rule; helpers `options()`/`raw_options()` use the per-test temporary directory; tests 8 and 10 set a temporary `XDG_STATE_HOME`; 5d (ix) and a `state_dir()` unit test | §3b.3a, §3b.7, §3b.8 |
| 3: a stale copy plus a new alarm lost the real base | Carry matched entries into the runtime record like a kept record (chosen over replay-before-activation, which adds flash writes and delay); test 5d (viii) | §3b.3a |
| 4: docs called the intruder table universal | `INTRUDER_CRATE.md:29,114` reworded; `LIGHTS_CRATE.md` checked; `test_ita38_pattern_steps_from_intruder` annotated, not renamed | §3b.8, §3b.9 |
| 5: test 5(iii) had no observable grid origin | Grid anchored at the first driver frame | §3b.7 |
| 6: uninstall leftover | Documented, with the removal command | §3b.3a, §3b.9 |

---

## Part 5 — UPower keyboard backlight fallback

Base: `origin/main` `336bd88a` (Parts 1a–4a and 3b merged; ITA1–ITA54; walkthroughs up to 415).
Branch `feat/lights-upower-keyboard`. GitHub #743 follow-up named by Part 3b §3b.0 item 6.
**Revision 2** (2026-12-13) resolves the plan evaluation F1–F11 and applies the owner's QK1
ruling (§5.14). This
part uses **ITA55–ITA61** and **walkthrough 417** (416 is left to PR 4b,
`feat/intruder-lock-widget-vignette`, in flight; if 416 is still free at merge time the PR keeps
417 anyway, so the two PRs never collide). It creates one crate (`soos-kbd-backlight`) and
changes `soos-lights`; `soos-intruder`, the signal, the vignette, `soos-remote`, PAM and the
daemon are unchanged.

### 5.0 Owner decision (binding, 2026-12-12) and host facts

- Owner's words: "make it blink anyway if OpenRGB isn't supported". During the alarm flash, a
  single-colour (white) keyboard backlight that OpenRGB does not drive blinks through UPower
  `org.freedesktop.UPower.KbdBacklight`, and gets its previous level back afterwards.
- **QK1 ruling (owner, binding, 2026-12-13): both keyboards blink.** An OpenRGB keyboard of type
  5 (an external Wooting, the Legion's ITE keyboard) never suppresses the UPower blink. In `auto`
  the UPower blink is suppressed **only** when OpenRGB drives a laptop-type device (type 19),
  which may write the very LED UPower exposes.
- Facts read on the owner's host (NixOS, systemd 260.2, UPower 1.91.3,
  `/nix/store/1ykwnxm6dsgqgifiwk2p047npsg51dcz-upower-1.91.3`):
  - `org.freedesktop.UPower.KbdBacklight.xml`: methods `GetMaxBrightness() -> i`,
    `GetBrightness() -> i`, `SetBrightness(i)`; property `NativePath` (`s`); signals
    `BrightnessChanged(i)` and `BrightnessChangedWithSource(i, s)`. The legacy object path
    `/org/freedesktop/UPower/KbdBacklight` "is going to be deprecated"; new objects are
    `/org/freedesktop/UPower/KbdBacklight/<led name>`.
  - `org.freedesktop.UPower.xml`: `EnumerateKbdBacklights() -> ao` on `/org/freedesktop/UPower`.
    On this host it answers `ao 0`: **UPower present, no keyboard backlight** (the Legion
    keyboard is RGB, driven by OpenRGB).
  - Bus policy `share/dbus-1/system.d/org.freedesktop.UPower.conf`: only root may own
    `org.freedesktop.UPower`; the default context may send to the
    `org.freedesktop.UPower.KbdBacklight` interface.
  - Polkit: the installed `org.freedesktop.upower.policy` (1.91.3) declares one action only,
    `org.freedesktop.UPower.enable-charging-limit`. **There is no polkit action for the keyboard
    backlight**, so `SetBrightness` is allowed to any local caller the bus policy admits (the
    UPower sources are not on the host; this is read from the installed policy and interface
    files, and the `upowerd` strings show `handle-set-brightness` with no action id). Fail-safe if
    another build adds a check: an `AccessDenied` reply drops the backlight with one WARN, and
    nothing was changed (§5.4).
  - systemd's `99-systemd.rules:74` starts `systemd-backlight@leds:<name>.service` for every
    `*kbd_backlight*` LED: the level at shutdown is saved and restored at boot. A reboot during
    the blink therefore brings the keyboard back at 0 or at its maximum (§5.5 replays the real
    level).
  - OpenRGB 1.0rc3 (`RGBController.h:198-219`): `DEVICE_TYPE_KEYBOARD` = 5,
    `DEVICE_TYPE_LAPTOP` = 19. The owner's Legion and Wooting captures report type 5
    (`controller-0-v4.bin`, `controller-3-v4.bin`). The Asus TUF laptop controller
    (`RGBController_AsusTUFLaptop_Linux.cpp:32`, type 19) writes `asus::kbd_backlight` in sysfs,
    the same LED UPower exposes (and `60-openrgb.rules:29-30` makes its `brightness`
    world-writable): **double driving is a real case** for type 19, not a theory. No type-5
    controller of OpenRGB 1.0rc3 is known to write a `*kbd_backlight` sysfs LED (the only
    `kbd_backlight` users in `Controllers/` are the two Asus TUF laptop files); a future one
    would double-drive (residual K8, escape `mode = "off"`).
  - The system bus default policy (`/etc/dbus-1/system.conf:46`,
    `share/dbus-1/system.conf:55`) has `<allow send_type="signal"/>`: **any local uid may send a
    unicast signal to our connection**, up to the bus `max_message_size` (32 MiB by default).
    The client must survive that (§5.2 "Matching", threat K11).
  - `std::os::unix::net::UnixStream::connect` has no timeout; a stalled bus with a full listen
    backlog blocks it. Linux `unix_stream_connect` waits for backlog room for at most the
    socket's `SO_SNDTIMEO` (`sock_sndtimeo`), which gives a safe bounded connect (§5.2).

### 5.1 Scope and crate decision

| Area | Change |
|---|---|
| `crates/kbd-backlight` (**new**, package `soos-kbd-backlight`, lib only) | A minimal **blocking** D-Bus client (SASL `EXTERNAL`, the method-call/reply subset, `std::os::unix::net::UnixStream`), the UPower `KbdBacklight` adapter, the `KbdBus` seam trait, and a scripted fake bus behind the dev-only feature `fake-bus`. `#![forbid(unsafe_code)]`. Dependencies: `thiserror` and `nix` (both workspace dependencies already locked; `nix` gives the bounded connect, F4). |
| `crates/lights` | New modules `src/kbd.rs` (decision, driver, activation, restore) and `src/kbd_record.rs` (durable record codec); `Options.kbd`; `lights.toml` table `[keyboard_backlight]`; CLI flag `--keyboard-backlight`; the loop runs the keyboard activation beside the OpenRGB one; `probe kbd-list` and `probe kbd-flash`; byte-level file helpers in `record.rs`. |
| `nix/module.nix` | `services.soos.lights.keyboardBacklight` (enum, default `"auto"`); the OpenRGB-disabled warning text; the option description. The unit sandbox is unchanged (`AF_UNIX` is already allowed). |
| `packaging/soos-lights.service` | **unchanged** (no flag: `auto`). |
| Workspace | root `members` and `[workspace.dependencies]` `soos-kbd-backlight = { path = "crates/kbd-backlight" }`; `Cargo.lock` gains the workspace member entry only (no external package). |
| `tests/invariants` | new module `kbd_backlight_contract.rs`; `test_business_crates_forbid_unsafe_code` +1; `test_lights_dependency_set_is_exact` gains `soos-kbd-backlight` (migration, §5.10). |

**Crate decision: a new small adapter crate, not a module of `soos-lights`.**
- AGENTS.md "Crate Granularity": a protocol and a platform adapter with its own domain goes
  into its own crate with a narrow API. The D-Bus wire subset is a protocol (like the OpenRGB
  SDK subset of Part 3, which predates the split rule's enforcement for `soos-lights`), and the
  UPower object model is a platform adapter. The strobe timing, the record and the loop stay in
  `soos-lights`, which owns the lights lifecycle.
- **Not zbus, not another D-Bus crate, not another host** (F9). The workspace's `zbus` 6.0.0 is declared with `default-features = false,
  features = ["tokio"]` (`Cargo.toml:86`); `soos-bluez-pairing` and `soos-locate` drive it from a
  current-thread Tokio runtime. Using it would put Tokio into `soos-lights`, which is Tokio-free by
  ADR (Part 3) and by `test_lights_dependency_set_is_exact`. Enabling zbus's `async-io` backend
  would add a second executor stack to `Cargo.lock` (`multiple-versions = "deny"` aside, a new
  heavy dependency tree) for five method calls. Resolver 2 unifies features per build, so zbus
  is always Tokio-backed in this workspace, and it has no executor-free blocking mode.
  - `rustbus` (pure Rust, blocking): a new external tree under `deny.toml` review and a general
    marshaller far larger than five calls need. `dbus` (libdbus FFI): a C library and `unsafe`
    bindings in a business crate's tree. Both rejected.
  - `busctl` as a subprocess: up to 6.7 spawns per second, a `PATH`-dependent binary on NixOS,
    output parsing, no typed errors. Rejected.
  - Hosting the path in `soos-remote` (which already has zbus and Tokio): the crate is past the
    20,000-line threshold, and the keyboard restore would depend on another service's health.
    Rejected.
  - logind `org.freedesktop.login1.Session.SetBrightness("leds", name, level)` is a possible
    future fallback when UPower is absent; not used now because capturing the level would need a
    sysfs read, which this design keeps out of both crates.
- **Why `nix`** (F4): the bounded connect needs `socket(2)` + `setsockopt(SO_SNDTIMEO)` +
  `connect(2)` on a raw fd, which `std` does not expose safely. `nix` 0.29 (already in
  `Cargo.lock`, a workspace dependency of `soos-lights` with the `socket` feature) provides them as
  safe functions, so the crate keeps `#![forbid(unsafe_code)]`; no new feature and no new
  package. `rustix` would be a new direct dependency for the same three calls.
- The subset is small: SASL `EXTERNAL`, one marshaller for a method call with zero or one `i`
  argument, one reader for replies of signature `i`, `s`, `ao` or empty, and error replies.
  About 600 lines plus tests, property-tested against a hostile peer like the OpenRGB codec.
  `proptest` is the chosen hostile-input harness (the OpenRGB codec precedent); no `cargo fuzz`
  target is added.
- Dependencies point one way: `soos-lights → soos-kbd-backlight → {thiserror, nix}`; nothing else
  depends on it. Its manifest carries `version`/`edition`/`license`/`repository`
  `.workspace = true`, `publish.workspace = true` (the `deny.toml` private-crate exemption) and
  `[lints] workspace = true` (F11).
  Reusable later by another Tokio-free crate (it is not a catch-all: UPower `KbdBacklight` only).
- The PR states the `cargo build --timings` critical path before and after (a new leaf library
  with one dependency, built in parallel; expected unchanged). `soos-lights` grows from about
  3,600 to about 4,400 lines of `src/`, far below 20,000.

**Why UPower and not sysfs.** `/sys/class/leds/*kbd_backlight/brightness` is root-owned 0644
(the Asus TUF udev exception aside); the user service cannot write it, and soos never adds a udev
rule for this. UPower is the system service that mediates it for the session. The crate opens no
`/sys` or `/dev` path (invariant).

### 5.2 `soos-kbd-backlight` API (`crates/kbd-backlight/src/`)

```rust
// lib.rs
#![forbid(unsafe_code)]
pub mod wire;      // marshalling and the bounded reader
mod sasl;          // the EXTERNAL handshake
mod client;        // UPowerKbd
#[cfg(feature = "fake-bus")]
pub mod fake_bus;  // scripted bus for tests; never in a production build

/// The pinned system bus socket (never `DBUS_SYSTEM_BUS_ADDRESS`; the same address as
/// `soos_locate::SYSTEM_BUS_ADDRESS` and the others, as a path).
pub const SYSTEM_BUS_SOCKET: &str = "/run/dbus/system_bus_socket";
pub const UPOWER_NAME: &str = "org.freedesktop.UPower";
pub const UPOWER_PATH: &str = "/org/freedesktop/UPower";
pub const UPOWER_IFACE: &str = "org.freedesktop.UPower";
pub const KBD_IFACE: &str = "org.freedesktop.UPower.KbdBacklight";
/// The legacy object (UPower without `EnumerateKbdBacklights`) and the prefix of every accepted
/// backlight path.
pub const KBD_PATH_PREFIX: &str = "/org/freedesktop/UPower/KbdBacklight";
/// Most backlights handled (a longer `ao` is refused as a whole).
pub const MAX_BACKLIGHTS: usize = 8;
/// Largest accepted maximum level (UPower reports sysfs `max_brightness`; real values are 1–255).
pub const MAX_LEVEL: i32 = 65_535;
/// Absolute deadline of one call, from the send to the matching reply (skipped messages included).
pub const CALL_TIMEOUT_MS: u64 = 500;
/// Absolute deadline of the connect, the SASL handshake and `Hello` together.
pub const CONNECT_TIMEOUT_MS: u64 = 500;
/// Largest **matched reply** kept in memory (fixed header + header fields + padding + body).
pub const MAX_MESSAGE_BYTES: usize = 65_536;
/// Most bytes of unsolicited messages discarded while waiting for one reply (streamed through a
/// fixed buffer, never allocated); over it the call is `Protocol`.
pub const MAX_SKIPPED_BYTES: u64 = 1_048_576;
/// Size of the fixed stack buffer used to discard skipped bodies.
pub const DISCARD_BUFFER_BYTES: usize = 4_096;
/// Largest header-field array.
pub const MAX_HEADER_FIELDS_BYTES: usize = 4_096;
/// Largest SASL line, CRLF included.
pub const MAX_SASL_LINE_BYTES: usize = 512;
/// Longest object path or string accepted from the bus.
pub const MAX_NAME_BYTES: usize = 255;

/// A validated backlight object path: `KBD_PATH_PREFIX` itself, or `KBD_PATH_PREFIX/<elem>`
/// with one element of `[A-Za-z0-9_]+`; at most `MAX_NAME_BYTES`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BacklightPath(String);
impl BacklightPath {
    pub fn parse(s: &str) -> Result<Self, KbdError>;   // KbdError::Protocol on any violation
    pub fn as_str(&self) -> &str;
    /// The element after the prefix (`""` for the legacy path); printed by `probe kbd-list` only.
    pub fn suffix(&self) -> &str;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KbdError {
    #[error("system bus unavailable")]      BusUnavailable,     // socket missing, connect refused (a connect over its deadline is Timeout)
    #[error("system bus refused the client")] Auth,             // SASL REJECTED / ERROR / bad line
    #[error("bus call timed out")]          Timeout,
    #[error("upower unavailable")]          ServiceUnavailable, // ServiceUnknown, NameHasNoOwner
    #[error("no such backlight")]           NoSuchObject,       // UnknownObject, UnknownMethod, UnknownInterface
    #[error("backlight change not allowed")] Denied,            // AccessDenied, AuthFailed, InteractiveAuthorizationRequired
    #[error("upower call failed")]          Failed,             // any other error reply (GeneralError …)
    #[error("bus protocol error")]          Protocol,           // malformed, over a bound (reply or skipped bytes), wrong signature, UNIX_FDS
    #[error("bus connection closed")]       Closed,
}

/// The seam `soos-lights` drives (the production `UPowerKbd`, or a test double).
pub trait KbdBus: Send {
    /// `EnumerateKbdBacklights`; on `NoSuchObject` (older UPower) the legacy path is returned
    /// iff its `GetMaxBrightness` answers. An empty `ao` is empty (no legacy probe).
    fn backlights(&mut self) -> Result<Vec<BacklightPath>, KbdError>;
    fn max_brightness(&mut self, p: &BacklightPath) -> Result<i32, KbdError>;
    fn brightness(&mut self, p: &BacklightPath) -> Result<i32, KbdError>;
    fn set_brightness(&mut self, p: &BacklightPath, level: i32) -> Result<(), KbdError>;
}

/// The production client: one bus connection.
pub struct UPowerKbd { /* UnixStream, next serial */ }
impl UPowerKbd {
    /// Connects to `socket`, authenticates as `uid` (SASL EXTERNAL), sends `Hello`, all within
    /// `min(CONNECT_TIMEOUT_MS, budget)`. Production callers pass `SYSTEM_BUS_SOCKET` (invariant,
    /// §5.9); tests pass a fake bus.
    pub fn connect(socket: &Path, uid: u32, budget: Duration) -> Result<Self, KbdError>;
    /// Caps every later call at `min(CALL_TIMEOUT_MS, until - now)` (the restore and start
    /// deadlines, F6/F7); `None` = `CALL_TIMEOUT_MS` only.
    pub fn set_deadline(&mut self, until: Option<Instant>);
}
impl KbdBus for UPowerKbd { … }
```

Wire rules (`wire.rs`, D-Bus specification 0.4x, little-endian sender):
- **SASL.** Send one NUL byte, then `AUTH EXTERNAL <hex of the ASCII decimal uid>\r\n` (uid 1000
  → `31303030`). Accept only `OK <32 hex>\r\n` (line ≤ `MAX_SASL_LINE_BYTES`, read byte by byte
  under the deadline); anything else is `Auth`. Send `BEGIN\r\n`. **No `NEGOTIATE_UNIX_FD`.**
- **Method call.** Fixed header `l`, type 1, flags `0x02` (`NO_AUTO_START`: never start
  `upowerd` by bus activation), version 1, body length, serial (starts at 1, `u32`, wraps to 1,
  never 0); header fields, each 8-aligned: `PATH` (1, `o`), `INTERFACE` (2, `s`), `MEMBER`
  (3, `s`), `DESTINATION` (6, `s`), and `SIGNATURE` (8, `g`) only when the body is non-empty;
  pad to 8; body. The only calls ever encoded:

  | Member | Destination / path / interface | Body |
  |---|---|---|
  | `Hello` | `org.freedesktop.DBus` / `/org/freedesktop/DBus` / `org.freedesktop.DBus` | none; reply `s` (read, bounded, discarded) |
  | `EnumerateKbdBacklights` | `UPOWER_NAME` / `UPOWER_PATH` / `UPOWER_IFACE` | none; reply `ao` |
  | `GetMaxBrightness`, `GetBrightness` | `UPOWER_NAME` / the backlight / `KBD_IFACE` | none; reply `i` |
  | `SetBrightness` | `UPOWER_NAME` / the backlight / `KBD_IFACE` | `i`; reply empty |

- **Connect** (F4). `nix::sys::socket::socket(AF_UNIX, SOCK_STREAM, SOCK_CLOEXEC)`, then
  `setsockopt(SendTimeout, remaining)` **before** `connect(UnixAddr)` (Linux AF_UNIX `connect`
  waits for backlog room at most `SO_SNDTIMEO`; `EAGAIN`/`EINPROGRESS` → `Timeout`; `ENOENT`,
  `ECONNREFUSED` → `BusUnavailable`), then `UnixStream::from(OwnedFd)`. Every read sets
  `set_read_timeout(remaining)` **and every write sets `set_write_timeout(remaining)`** of the
  current absolute deadline.
- **Reader, step 1: classify from the fixed header only** (F12). Read the 16-byte fixed header
  into a stack array (endianness, type, flags, version, body length, serial, and the header-field
  array length at offset 12). Only the endianness byte (`l` or `B`; the bus never forwards
  anything else) is needed to read the two lengths; anything else there is `Protocol`. The full
  size `16 + fields`, padded to 8, `+ body` is computed in `u64` (two `u32` lengths cannot
  overflow it; `checked_*` anyway, i686 CI). **When the type is not `METHOD_RETURN` (2) or
  `ERROR` (3)** — a method call to us, a signal, or any unknown type, legal or hostile — the rest
  of the message (fields, padding, body) is discarded whole by streaming (step "Matching"),
  **without parsing or validating any of it** (version, header fields, their size or content are
  never looked at); its full size counts towards `MAX_SKIPPED_BYTES`.
- **Reader, step 2: replies only** (`METHOD_RETURN`/`ERROR`, which the bus forwards to us only
  from a callee we called): version 1; a field array over `MAX_HEADER_FIELDS_BYTES` is `Protocol`
  before any allocation; otherwise the fields are read into a bounded buffer and parsed. Known
  fields are type-checked (`REPLY_SERIAL` `u`, `ERROR_NAME` `s`, `SIGNATURE` `g`, `SENDER` `s`,
  `PATH` `o`, `INTERFACE`/`MEMBER`/`DESTINATION` `s`); an unknown field code is skipped only when
  its variant signature is one basic type, else `Protocol`; a `UNIX_FDS` field is `Protocol`.
  Strings and paths are bounded by `MAX_NAME_BYTES`, NUL-terminated, valid UTF-8.
- **Matching** (F2, F12). Any local uid may send us unicast signals (§5.0), so unsolicited
  messages are never an error by number, size within the skip cap, or header content. Messages of
  other types are discarded per step 1. For a `METHOD_RETURN` (2) or `ERROR` (3), the parsed
  fields give `REPLY_SERIAL`: equal to the call's serial → the reply, the only message subject to
  `MAX_MESSAGE_BYTES` (a matched reply over the cap is `Protocol`); another serial (a stray
  reply) → its body is discarded and counted. Every discarded message or remainder is
  **discarded by streaming** its padding and body through a fixed
  `DISCARD_BUFFER_BYTES` stack buffer, with no allocation and no count limit, bounded only by the
  call's absolute deadline and `MAX_SKIPPED_BYTES` per call (over it: `Protocol`). A flood
  therefore costs at most the deadline and 1 MiB of reading, then `Timeout` or `Protocol`. A
  reply whose `SIGNATURE` differs from the expected one (`i`, `s`, `ao`, or none for
  `SetBrightness`) is `Protocol`.
- **Error mapping.** `org.freedesktop.DBus.Error.ServiceUnknown` and `.NameHasNoOwner` →
  `ServiceUnavailable`; `.UnknownObject`, `.UnknownMethod`, `.UnknownInterface` → `NoSuchObject`;
  `.AccessDenied`, `.AuthFailed`, `.InteractiveAuthorizationRequired` → `Denied`; any other name
  → `Failed`. The error name and message text never leave the crate.
- **Deadlines.** `min(CONNECT_TIMEOUT_MS, budget)` for connect + SASL + `Hello`;
  `min(CALL_TIMEOUT_MS, set_deadline)` absolute per call; every read and write sets its timeout to
  the remaining time; a zero remaining time is `Timeout`. A
  `Timeout`, `Protocol` or `Closed` leaves the connection unusable (every later call returns
  `Closed`); the caller reconnects.
- **Values.** `GetMaxBrightness` outside `1..=MAX_LEVEL` and `GetBrightness` outside
  `0..=MAX_LEVEL` are `Protocol`. `SetBrightness` refuses (`Protocol`, nothing sent) a level
  outside `0..=MAX_LEVEL`; the caller also clamps to the backlight's own maximum.
- **No signal subscription** (`AddMatch` is never sent). Reason: the restore writes the level
  captured at the start (as the OpenRGB restore does), so `BrightnessChanged*` would change
  nothing; fewer moving parts. Unicast signals still arrive (bus `NameAcquired`, and any uid's
  signals, §5.0); the reader discards them as above.
- **No sender check.** The reply is trusted through the bus: only root may own `UPOWER_NAME`
  (bus policy, §5.0), and both `dbus-daemon` and `dbus-broker` forward only requested replies
  from the callee. A wrong value can at worst set a wrong level in `0..=max` (threat K3).
- **Fake bus** (`fake_bus.rs`, feature `fake-bus`, dev-only): `FakeBus::start(dir: &Path) ->
  FakeBus` binds a `UnixListener` at `dir/bus`, speaks the SASL subset, answers `Hello`, and
  serves a `FakeUpower` script: `present: bool`, `enumerate: Supported | UnknownMethod`, a list of
  `(suffix, max, level)`, per-member delays, injected error names per call number, garbage or a
  close after N messages, unsolicited signals before a reply. It records `(Instant, member, path,
  arg)` per call and counts connections. `std` threads only.

### 5.3 When the keyboard path runs (decision)

```rust
// crates/lights/src/kbd.rs
/// OpenRGB `DEVICE_TYPE_LAPTOP` (OpenRGB 1.0rc3 `RGBController.h:217`): a laptop controller may
/// write the same LED UPower exposes (Asus TUF). The only type that suppresses the UPower blink
/// (QK1 ruling); `DEVICE_TYPE_KEYBOARD` (5) never does, so no constant names it.
pub const OPENRGB_TYPE_LAPTOP: i32 = 19;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KbdMode { #[default] Auto, On, Off }

/// Whether the OpenRGB side of this activation drives a laptop controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenRgbLaptop {
    /// An OpenRGB activation is running and drives (not skips) a device of type 19.
    Driven,
    /// No OpenRGB activation (server absent, refused, unsupported, record not written), or one
    /// that drives no type-19 device (type-5 keyboards included).
    NotDriven,
}

/// `true` iff any driven device's type is `OPENRGB_TYPE_LAPTOP`.
#[must_use] pub fn drives_laptop(driven_types: &[i32]) -> bool;

/// Auto → `NotDriven`; On → always; Off → never.
#[must_use] pub fn kbd_wanted(mode: KbdMode, openrgb: OpenRgbLaptop) -> bool;

#[derive(Debug, Clone, Default)]
pub struct KbdOptions {
    /// Resolved mode: `--keyboard-backlight` wins over `lights.toml`, else `Auto`.
    pub mode: KbdMode,
    /// `lights.toml` `[keyboard_backlight] pattern`, else `None` (strobe).
    pub pattern: Option<Pattern>,
    /// The bus socket; `None` disables the keyboard path entirely (no connection is ever
    /// opened). `cli.rs` sets `Some(SYSTEM_BUS_SOCKET)`; library tests set a fake bus or `None`.
    pub bus_socket: Option<PathBuf>,
}
```

- `Options` gains `pub kbd: KbdOptions`. `Found` gains `device_type: i32` (copied from
  `Controller::device_type`, `sdk/codec.rs:248`, F11), and `Activation` stores
  `laptop_driven: bool = drives_laptop(<types of the Found entries>)` (only driven devices are in
  `Found`; Scope `All`), exposed as `pub fn drives_laptop(&self) -> bool`. `Activation` also gains
  `pub fn request_stop(&self)` (raises its stop flag; `deactivate` is unchanged).
- **Defaults and rationale.**
  - `auto` (default, QK1 ruling): blink the UPower backlight **unless a running OpenRGB
    activation drives a laptop-type device (type 19)**, which may write the very LED UPower
    exposes (Asus TUF, §5.0). OpenRGB absent, refused, or driving only keyboards (type 5: the
    Wooting, the Legion's ITE keyboard), mice or anything else → **both blink**.
  - `on`: force the UPower blink even beside an OpenRGB laptop controller (for a laptop whose
    OpenRGB controller drives a different LED than UPower's; the owner accepts the double-drive
    risk).
  - `off`: never blink the UPower backlight (the escape for any double-drive case `auto` cannot
    see, K8, or a backlight the owner does not want touched). It opens a bus connection **only**
    to replay an existing `lights-kbd.json` (§5.5); without a record it opens none (F5).
- **Switches.** `lights.toml`:

  ```toml
  [keyboard_backlight]
  mode = "auto"      # "auto" | "on" | "off"
  pattern = "strobe" # optional: "strobe" | "pulse" | "steady"
  ```

  The table is optional; a file without it is unchanged in meaning. Unknown keys in the table →
  `Malformed` (exit 78); a bad value → `BadValue` (exit 78); same file rules as Part 3 Revision 10.
  CLI `--keyboard-backlight auto|on|off` (a run flag, parsed by `parse_run_flags`, so also
  accepted by `probe`; a duplicate or bad value → 78) wins over the file. NixOS
  `services.soos.lights.keyboardBacklight` (`lib.types.enum [ "auto" "on" "off" ]`, default
  `"auto"`) appends `--keyboard-backlight <v>` to `ExecStart` only when it is not `"auto"`, so the
  packaged unit and its invariant stay unchanged.
- **Never double-drive a laptop LED** (auto): the decision is taken after the OpenRGB activation
  attempt of the same loop tick, so its verdict is known. If OpenRGB was unavailable and a later
  retry (the existing `RESTORE_RETRY_MS` path) succeeds **and** drives a type-19 device while the
  UPower blink runs in `auto`, the loop restores the UPower backlight at once (INFO
  `keyboard backlight left to openrgb laptop`). Measured from the instant that OpenRGB
  `activate_with` returns, the overlap is at most `DRIVER_JOIN_MS` + `KBD_RESTORE_DEADLINE_MS`
  (4 s); documented, rare (the server appeared during an alarm).
- **One attempt per live period.** The keyboard activation is tried once per not-live → live edge
  (plus the re-evaluation above, which only stops it). UPower absent, no backlight, or a bus error
  → no retry until the next live period (one INFO; the OpenRGB side is not affected).
- **Start deadline** (F7): `KbdActivation::start` runs on the loop thread under
  `KBD_START_DEADLINE_MS` = 2000 in total (connect, enumerate, capture, record); every call uses
  `set_deadline(start + 2000)`. Backlights not captured when it passes are skipped (one INFO
  `keyboard backlight skipped` + index each). The loop is therefore blocked at most 2 s by the
  keyboard start, after the OpenRGB start of the same tick.
- **Order inside the tick**: OpenRGB activation attempt (unchanged), then the keyboard decision and
  activation, then the existing `continue`. The keyboard blink has its own origin (taken after its
  own start), so it is **not** phase-locked with the OpenRGB devices; both follow the same table.
  Documented (cosmetic).

### 5.4 Blink pattern, rate bounds and errors

```rust
// crates/lights/src/kbd.rs
/// Never two `SetBrightness` starts closer than this on one backlight.
pub const KBD_MIN_WRITE_GAP_MS: u64 = 100;
/// A `SetBrightness` round trip longer than this is slow.
pub const KBD_SLOW_CALL_MS: u64 = 100;
/// This many consecutive slow writes switch a strobing backlight to the 1 Hz pulse.
pub const KBD_SLOW_STREAK: u32 = 3;
/// Bound of the whole keyboard restore (all backlights in parallel).
pub const KBD_RESTORE_DEADLINE_MS: u64 = 3_000;
/// Bound of `KbdActivation::start` on the loop thread (connect, enumerate, capture, record).
pub const KBD_START_DEADLINE_MS: u64 = 2_000;
```

- **Levels**: on = the backlight's `GetMaxBrightness`, off = 0. Steady = one write of max, held
  until the end.
- **Table**: `driver::pattern_steps(pattern, reduced)`: `LIGHTS_STROBE_STEPS` (150/150 ×3, 750 ms;
  1.5 s period) by default, `soos_intruder::strobe::steps(true)` (500/500) for `pulse` or reduced
  motion, empty for `steady`. One source of truth: no keyboard-specific table.
- **One driver thread per backlight** (≤ `MAX_BACKLIGHTS`), each with its own `UPowerKbd`
  connection, absolute deadlines from its origin (`clock.now_ms() + DRIVER_START_LEAD_MS`) via the
  injected `Clock`, `step_position` for the current step (Part 3 / 3b rules).
- **Transitions only**: at each step boundary the driver writes the level of the *current* step,
  and only if it differs from the last level written; no keep-alive, no resend. A late wake skips
  to the current step (no catch-up). `SetBrightness` is synchronous in `upowerd` (the reply follows
  the sysfs write), so a slow EC naturally blocks the next write instead of queueing it.
- **Rate bound**: the tables give at most one write per 150 ms (≤ 6.7/s; 6 per 1.5 s period). In
  addition, a write never starts less than `KBD_MIN_WRITE_GAP_MS` after the previous start; when a
  boundary falls inside the gap the driver waits for the gap end and writes the then-current
  level (if it changed).
- **Slow EC**: `KBD_SLOW_STREAK` consecutive round trips over `KBD_SLOW_CALL_MS` while strobing
  switch that backlight to the pulse table (same origin) for the rest of the activation, with one
  INFO `keyboard backlight slow: pulse` and its index. A pulse or steady backlight never changes.
  (Unlike OpenRGB, a round trip does measure the device here, because the write is synchronous.)
- **Errors** (tolerated, never blocking another backlight or the OpenRGB drivers): a call error
  or timeout → one reconnect and one retry of the current level; a second failure → the backlight
  is **dropped** for this activation (one INFO `keyboard backlight dropped` + index) and still
  restored at the end. The stop flag is checked **before the reconnect and before the retry**
  (F6): a raised flag ends the driver instead. `Denied` on the first write → one WARN `keyboard backlight not allowed` +
  index, dropped (nothing changed).
- **Bounds** (F6, F8): ≤ 8 driver threads and connections while blinking; transiently ≤ 16
  during the restore (8 drivers still inside a call + 8 restore connections). Every call ≤
  `CALL_TIMEOUT_MS`. The stop flag is polled at `STOP_POLL_MS` (100) while sleeping and before
  each call, reconnect and retry, so after a stop a driver ends within 100 ms + one call (500 ms)
  = 600 ms, below `DRIVER_JOIN_MS` (1000). A driver still inside a call at the join deadline is
  awaited by its restore thread, never written over.
- **Photosensitivity**: the same commanded rhythm as the RGB lights (at most three flashes in any
  second); reduced motion gives 1 Hz. The keyboard light is dimmer than the RGB lights; the
  existing warning covers it.

### 5.5 Capture, durable record and exact restore

```rust
// crates/lights/src/kbd_record.rs
pub const KBD_RECORD_FILE_NAME: &str = "lights-kbd.json";   // in Options.state_dir
pub const KBD_RECORD_VERSION: u32 = 1;
pub const MAX_KBD_RECORD_BYTES: u64 = 16 * 1024;
/// A record older than this is dropped with a WARN instead of replayed.
pub const KBD_RECORD_MAX_AGE_S: u64 = 7 * 24 * 3600;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KbdRecordEntry { pub path: String, pub level: i32, pub max: i32 }

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KbdRecord { pub v: u32, pub written_unix_ms: u64, pub backlights: Vec<KbdRecordEntry> }

pub fn encode_kbd_record(r: &KbdRecord) -> Result<Vec<u8>, RecordError>;
/// Refuses: another `v`, more than `MAX_BACKLIGHTS` entries, a path `BacklightPath::parse`
/// refuses, duplicate paths, `max` outside `1..=MAX_LEVEL`, `level` outside `0..=max`, oversize.
pub fn parse_kbd_record(bytes: &[u8]) -> Result<KbdRecord, RecordError>;
```

- **One durable file, not a runtime record.** It lives in `Options.state_dir`
  (`$XDG_STATE_HOME/soos`, else `$HOME/.local/state/soos`; Part 3b §3b.3a) so it covers a crash
  **and** a reboot (systemd-backlight brings back 0 or max, §5.0). Directory creation, atomic 0600
  write (temp `O_EXCL | O_NOFOLLOW`, `rename`, directory sync), owner/mode-checked bounded read
  and deletion reuse `record.rs`, whose file helpers gain byte-level variants
  (`write_bytes_file(dir, name, uid, &[u8])`, `read_bytes_file(dir, name, uid, max)`); the
  `RestoreRecord` functions call them, with no behaviour change. `state_dir = None` or an
  unusable directory → one WARN `keyboard backlight record not written: not blinked`, and the
  keyboard is not touched (C17: never change a device without a way back).
- **Activation order** (`KbdActivation::start`): decision (§5.3) → connect (pinned socket) →
  `backlights()` → per backlight (in listing order, index = position): `max_brightness`, then
  `brightness` (failure or a level outside `0..=max` → INFO `keyboard backlight skipped` + index;
  that backlight is never written) → **carry** (F3, the Part 3b §3b.3a rule): an existing record
  entry replaces the fresh level **only** when its path and `max` match a handled backlight, the
  record is within `KBD_RECORD_MAX_AGE_S`, and the fresh level is 0 or `max` (a blink level left
  by a crash); a matched entry under any other condition is dropped (the replay table of the
  next bullet applies; the fresh level is the real one); **entries whose path is not handled in
  this activation are kept unchanged** in the rewritten record → **record written** (handled
  backlights + kept entries) → drivers. Any failure before the record leaves every backlight
  untouched. Zero handled backlights → no record,
  no thread, one INFO `no keyboard backlight` (the owner's host, every alarm).
- **Restore** (`KbdActivation::deactivate`, on expiry, SIGTERM/SIGINT, the `auto` hand-over and
  the panic path of `run`): stop flag, bounded join (`DRIVER_JOIN_MS`; a driver still inside a
  call is awaited, never written over), then per backlight in parallel within
  `KBD_RESTORE_DEADLINE_MS`, each on a fresh connection whose calls use
  `min(CALL_TIMEOUT_MS, remaining restore time)` (`set_deadline`, F6): `brightness()`; equal to the target →
  restored with no write; else `set_brightness(target)` then `brightness()`; a mismatch gives one
  retry, then WARN `keyboard backlight restore unverified` + index. `Denied` during the restore →
  the entry is kept, one WARN `keyboard backlight not allowed` + index (F8). Restored entries are
  removed from the record; the file is deleted when empty; the rest stay for the replay.
- **Replay** (`recover_kbd_record`): at startup (after the OpenRGB record and base-copy recovery)
  and on the idle tick while the file exists, with the base copy's back-off (`RESTORE_RETRY_MS`
  doubling to `COPY_RETRY_MAX_MS`), never while a keyboard activation runs, whatever the mode (a
  crash under `on` must still be undone after a switch to `off`; this is the only bus use of
  `off`, F5), only when `bus_socket` is `Some`; each replay runs under `KBD_START_DEADLINE_MS`:
  - older than `KBD_RECORD_MAX_AGE_S` (by `written_unix_ms`), or unparsable → deleted, WARN
    `keyboard backlight record dropped`;
  - UPower unavailable or the path absent → kept;
  - the backlight's `max` differs from the entry → entry dropped, no write;
  - current level equal to the entry → dropped, no write;
  - current level 0 or `max` (a blink level) → `set_brightness(entry.level)`, verified, dropped
    (one INFO `keyboard backlight replayed` + index); a failure keeps it; `Denied` keeps it with
    one WARN per service run (not per back-off tick), relying on the 7-day bound (F8);
  - any other level (the user set it since) → dropped, no write.
  Known false positive (documented): a user who set exactly 0 or max between the reboot and the
  service start gets the pre-alarm level back. **The carry has the same false positive** (F13): a
  user who set exactly 0 or max after a crash, before the next alarm and before the replay ran,
  gets the pre-alarm level back at the end of that alarm; documented in `Docs/LIGHTS_CRATE.md` with
  the replay one.
- **Captured level wins**: a level changed during the alarm (hotkey, a desktop power manager
  dimming on idle) is overwritten by the restore with the captured level (as the OpenRGB restore;
  QK3 default). UPower writes nothing to flash; only systemd-backlight's shutdown save persists a
  level, which the replay corrects.

### 5.6 The loop (`lifecycle.rs`)

- `run_loop` keeps `active: &mut Active` with `openrgb: Option<Activation>` and
  `kbd: Option<KbdActivation>`; `run`'s panic path restores both (each in its own
  `catch_unwind`). Per-tick live handling: OpenRGB as today; then, when `active.kbd` is `None`
  and the keyboard has not been tried in this live period, `KbdActivation::start(options, clock,
  log, verdict)`; when `active.kbd` is `Some`, mode `auto`, and `active.openrgb` now
  `drives_laptop()`, the keyboard is deactivated (hand-over). On live → not-live and on a stop:
  `request_stop` on both first, then the OpenRGB `deactivate`, then the keyboard `deactivate`.
- **Stop time** (F7): OpenRGB `DRIVER_JOIN_MS` + `RESTORE_DEADLINE_MS` (6 s) then keyboard
  `DRIVER_JOIN_MS` + `KBD_RESTORE_DEADLINE_MS` (4 s) = at most 10 s, well within the user
  manager's default `TimeoutStopSec` (90 s; the unit sets none).
- The OpenRGB failure paths (`blocked`, `next_activation`) are unchanged; the keyboard ignores
  them except through the verdict (`NotDriven`).
- Exit codes unchanged (0 on a signal, 78 on configuration, 1 after an internal error).

### 5.7 `probe kbd-list` and `probe kbd-flash`

The existing `probe list` and `probe flash` are unchanged (their tests and outputs stay as
they are). Two new subcommands, which honour the run flags and `lights.toml`:
- `soos-lights probe kbd-list [run flags]`: connects to the pinned bus and prints `pub const`
  lines:
  - `upower unavailable` (exit 1) or `system bus unavailable` (exit 1);
  - `upower keyboard backlights: N`;
  - per backlight `kbd K: max M, level L (<suffix>)` (the LED name element only; it names
    hardware, not a person), then one of
    `  during the alarm: blinks with the lights rhythm`,
    `  during the alarm: left to OpenRGB (an OpenRGB laptop controller is driven)` (auto, and
    the OpenRGB listing through the existing owner check and `connect` has a non-skipped type-19
    device; type 5 never counts; an unreachable OpenRGB server counts as none),
    `  during the alarm: disabled (keyboard_backlight mode off)`;
  - exit 0 when UPower answered (also with 0 backlights). It writes nothing.
- `soos-lights probe kbd-flash --kbd K [--pattern strobe|pulse|steady] [--seconds S]` (S in
  1–600, default 10): the service path for one backlight (instance lock, refused with 78 when a
  `lights-kbd.json` exists, record before the change, signal flags, verified restore), mode forced
  on (the user asked explicitly); without `--pattern` the `lights.toml` pattern, else strobe.
  Missing `--kbd`, `--seconds` out of range, or an existing record → 78, **checked before any bus
  connection** (F11); an index ≥ N (known only after the listing) → 78 with nothing written.
- The listing and flash logic are library functions over `&mut dyn KbdBus`
  (`kbd::probe_lines(..) -> Vec<String>`, `kbd::flash_one(..)`), tested against the fake bus; the
  binary-level tests cover argument parsing only (they never reach a real bus, §5.9 L10).

### 5.8 Threat model additions

| # | Threat | Handling |
|---|---|---|
| K1 | Any local process can already set the keyboard level through UPower (no polkit action in 1.91.3) | Accepted: a property of UPower; soos adds nothing |
| K2 | Forged signal file (same uid) | At most 35 s of blinking per write (v2 rule), as L2 |
| K3 | A bus peer impersonating UPower | Only root may own `org.freedesktop.UPower` (bus policy); the bus forwards only requested replies; values are bounded (`0..=MAX_LEVEL`) and clamped to the backlight's max; worst case a wrong level, restored by the record |
| K4 | Hostile or broken bus data, a stalled `upowerd` or bus | Bounded reader (sizes checked before allocation, property tests), bounded connect (`SO_SNDTIMEO`), absolute per-call deadlines on reads and writes, `NO_AUTO_START`, no fd passing; a failure drops the backlight, never the OpenRGB drivers |
| K5 | Keyboard left off or at max after a crash or reboot | Durable 0600 record before the first write; replay at start and on the idle tick under the §5.5 conditions; residual: record deleted, or UPower absent for over 7 days |
| K6 | EC wear | UPower persists nothing; ≤ 6 writes per 1.5 s, transitions only; at most one level saved by systemd-backlight at shutdown, corrected by the replay |
| K7 | Privacy | Logs: fixed text + backlight index; the record holds UPower object paths (LED names) and levels, 0600 in the user's state directory; `probe kbd-list` prints the LED name element |
| K8 | Double driving with OpenRGB | `auto` never starts while OpenRGB drives a type-19 (laptop) device, the known same-LED case; hand-over if one appears mid-alarm (bounded overlap, §5.3). Type-5 keyboards blink beside UPower (QK1). Residual: a type-5 OpenRGB controller that writes the same sysfs LED would double-drive; OpenRGB cannot be matched to UPower's `NativePath`, so `mode = "off"` is the escape (documented) |
| K9 | Desktop interplay | Power managers may change the level during the alarm and some desktops may show an OSD; the restore writes the captured level (documented) |
| K10 | Photosensitivity | Same commanded rhythm and reduced-motion pulse as the RGB lights (L8) |
| K11 | Cross-uid signal flood on the system bus (default policy allows any uid to send us signals) | Unsolicited messages are discarded by streaming without allocation, bounded by the call deadline and 1 MiB per call; the worst case is a timed-out call: the blink may stop or skip steps, and a flooded restore leaves the entry in the record for the idle-tick replay (7-day bound). A single unsolicited message declared larger than `MAX_SKIPPED_BYTES` fails the call with `Protocol` the same way (the driver reconnects and retries once, then drops the backlight, which is still restored at the end; a failed restore keeps its record entry). Residual: a persistent flooder, or one oversized message, can stop the blink or delay the restore; accepted because any local process can already call UPower `SetBrightness` directly (K1), so the attacker gains nothing; documented |

### 5.9 Test contract (Part 5)

`crates/kbd-backlight/tests/it/` (one test binary, AGENTS.md grouping rule), with the
`fake-bus` feature enabled through a dev-dependency on itself (the `soos-locate` `mock` pattern):
- **K1 encoding**: byte-exact fixtures for `Hello`, `EnumerateKbdBacklights`,
  `GetMaxBrightness`, `GetBrightness`, `SetBrightness(2)` (fixtures written field by field in the
  test with the offsets commented); flags `0x02` on every call; serials 1, 2, 3…; 8-byte padding
  before the body; `SIGNATURE` present iff a body exists.
- **K2 reader**: replies `i`, `s`, `ao` (0, 1, 8 paths) in both endiannesses; 9 paths →
  `Protocol`; every error name of §5.2 maps to its variant; **in a `METHOD_RETURN` or `ERROR`
  only** (F12): wrong signature, `UNIX_FDS`, unknown field with a container signature, truncated
  body, field array over 4096, total over 65 536 (refused before reading the body), string
  without NUL, invalid UTF-8, version other than 1 → `Protocol`. A fixed header with an endianness
  byte other than `l`/`B` → `Protocol`.
  **Property tests**: any byte string → `Ok` or a typed `Err`, never a panic, never an allocation
  above the bound; mutated valid replies (truncation, length inflation) → `Err`; generated replies
  round-trip.
- **K3 SASL**: `OK <guid>` accepted; `REJECTED`, `ERROR`, a 513-byte line, no `\r\n` → `Auth`;
  silent server → `Timeout` within `CONNECT_TIMEOUT_MS` + 100 ms; uid hex (`1000` → `31303030`,
  `0` → `30`); no `NEGOTIATE_UNIX_FD` in the client bytes.
- **K4 transport** (F2, F4): missing socket → `BusUnavailable` within 100 ms; a listener bound
  with `nix::sys::socket::listen(.., Backlog 0)` that never accepts, its backlog filled by
  earlier clients → `connect` returns `Timeout` within `CONNECT_TIMEOUT_MS` + 100 ms; silent reply
  → `Timeout` within `CALL_TIMEOUT_MS` + 100 ms; one byte every 300 ms still fails at the absolute
  deadline; a fake that stops reading (full socket buffer) makes a large write fail at the
  deadline (write timeout set); **100 unsolicited signals, one of them 200 KiB, then the reply →
  `Ok` within the deadline, with no allocation over `MAX_MESSAGE_BYTES` (the discard path is
  asserted through a counting test reader)**; signals until the deadline → `Timeout`; 1 MiB + 1
  of signals before the reply → `Protocol`; a matched reply over 64 KiB → `Protocol`; a reply with
  another serial is skipped; after a `Timeout` every call is `Closed`; header-size arithmetic
  near `u32::MAX` → `Protocol` (over the skip cap), never a panic. **Hostile headers** (F12): a
  signal with a 4 KiB object path, a signal with an unknown header field of container signature
  `a{sv}`, a signal whose field array is 8 KiB, a message of unknown type 9, a method call to our
  connection, and a signal with version byte 2, each followed by the reply → `Ok`, the connection
  still usable for the next call, nothing allocated for them.
- **K5 objects**: `BacklightPath::parse` (prefix only, one element, `[A-Za-z0-9_]`, 255 accepted /
  256 refused, `//`, trailing `/`, other prefix); `UnknownMethod` on enumerate → legacy path when
  its `GetMaxBrightness` answers, empty when it is `UnknownObject`; an empty `ao` → empty with no
  legacy call; `ServiceUnknown` → `ServiceUnavailable`; levels outside the bounds → `Protocol`;
  `set_brightness(-1)` and `(65_536)` send nothing.

`crates/lights/tests/kbd_tests.rs` (one new binary; `soos-kbd-backlight` with `fake-bus` as a
dev-dependency), injected `FakeClock` where timing is asserted:
- **L1 decision**: `drives_laptop` (19 → true; 5 → **false**; 0–4, 6–18, 20, 21, −1 → false;
  empty → false); `kbd_wanted` over the 3 × 2 table; precedence CLI > `lights.toml` > `Auto`.
- **L2 `lights.toml`**: the table with each valid mode and pattern; a bad value, an unknown key in
  the table → 78; a file without the table → `KbdMode::Auto`, `pattern: None` (existing override
  tests pass unchanged).
- **L3 blink**: the record file exists (0600) before the first `SetBrightness` (fake bus log
  timestamps vs file); levels max/0; with a `FakeClock` returning spurious early wakes, exactly one
  `SetBrightness` per boundary of `boundaries(pattern_steps(Strobe, false), 3000)`, no other write;
  reduced → 500/500; `steady` → one write of max; a late wake skips to the current step; two
  boundaries inside `KBD_MIN_WRITE_GAP_MS` (a table injected through a test-only steps argument of
  the driver function) give writes ≥ 100 ms apart.
- **L4 slow EC** (F10): round trips are measured with the real monotonic clock (`Instant`), not
  the injected `Clock`; `SetBrightness` delayed 350 ms → after 3 writes the frames follow the
  pulse table, one INFO; delayed 30 ms → never downgraded (≥ 3× margins around the 100 ms
  threshold); a pulse backlight is never changed.
- **L5 errors**: one injected `GeneralError` → one reconnect (connection count +1) and the same
  level retried, blinking continues; two in a row → dropped, INFO, still restored; `AccessDenied`
  on the first write → WARN, dropped, the restore reads the level unchanged and writes nothing; a
  backlight whose `GetBrightness` fails is skipped and never written; one stalled backlight
  (2 s delay) never delays another backlight's writes.
- **L6 restore**: expiry, an injected stop flag, and a panicking driver each restore the captured
  level and delete the record; restore reads first and writes nothing when equal; a fake that
  answers a different level after the set → one retry, then WARN and the entry kept.
- **L7 auto with the OpenRGB fake server** (QK1): the driven Legion and Wooting captures (type
  5) → **the UPower backlight blinks too** (both run); a type-19 synthetic device → zero
  `SetBrightness`, INFO `keyboard backlight left to openrgb laptop`; OpenRGB unreachable, or only
  mouse/receiver captures, or a type-19 device that is skipped → the UPower backlight blinks;
  `on` + a driven type-19 device → both run; `off` without a record → the fake bus sees zero
  connections; `off` with a record at 0 or max → one replay connection and the level replayed
  (F5); a type-19 OpenRGB server started during a live alarm → the UPower backlight is restored
  within `DRIVER_JOIN_MS + KBD_RESTORE_DEADLINE_MS` + 500 ms measured from the return of the
  retried OpenRGB activation (F6).
- **L8 absent UPower**: no socket, `ServiceUnknown`, and an empty enumerate each give one INFO and
  no retry during the live period, and the OpenRGB drivers start and strobe as usual (asserted
  through the packet order: OpenRGB driver frames present, no timing comparison, F10); a fake bus
  that delays every reply 3 s → `KbdActivation::start` returns within `KBD_START_DEADLINE_MS` +
  200 ms (F7).
- **L9 record**: format and bounds (8 entries / 9 refused, duplicate paths, invalid path, level >
  max, 16 KiB + 1, unknown field); a symbolic link, a 0644 file, another owner's file → refused,
  WARN, never followed; replay table of §5.5 (equal → drop; 0 or max → write, verify, drop; other
  → drop; max changed → drop; path absent / UPower down → kept; 7 days + 1 ms → dropped with WARN);
  carry at activation (F3): record level 2, fake reads 0 (or max) → the new record still says 2,
  restore writes 2; record level 2, fake reads 1 (a user level) → no carry, the record says 1, the
  restore writes nothing; record older than 7 days → no carry; an entry whose path is not listed
  in this activation survives the activation and the restore unchanged; `Denied` at restore and
  replay → entry kept, one WARN per run (F8); `state_dir = None` → WARN, zero `SetBrightness`.
- **L10 isolation**: the `Options` literals of the existing tests get `kbd: KbdOptions::default()`
  (`bus_socket: None`); the four binary-level spawn helpers (`cli_tests.rs:144`,
  `developer_tests.rs:302`, `probe_tests.rs:75`, `review_tests.rs:59`) add
  `--keyboard-backlight off` to service runs, so no test reaches the real system bus (their
  temporary `XDG_STATE_HOME` has no `lights-kbd.json`, so `off` opens no connection, F5); a unit
  test pins that `Off` without a record opens no connection (fake bus connection count 0).
- **L11 probe**: `probe_lines` against the fake bus (0 backlights, 2 backlights, unavailable;
  each "during the alarm" line; a type-5 OpenRGB device gives "blinks", a type-19 one "left to
  OpenRGB"); `flash_one` restores the level; CLI: `kbd-flash` without `--kbd`, with
  `--seconds 0` or `601`, or with a record present → 78 before any bus connection.
- **L12 signal**: a heartbeat never restarts the keyboard blink (no new record write, no origin
  reset); a forged long `until` stops within 35 s of `refreshed`.

Invariants (`tests/invariants/src/kbd_backlight_contract.rs`, new module; group filter `kbd`):
- the crate exists, `#![forbid(unsafe_code)]`, in `test_business_crates_forbid_unsafe_code`; the
  project-facts forbid count is updated to the list length (the ITA48 relation holds);
- `[dependencies]` is exactly `thiserror = { workspace = true }` and `nix = { workspace = true }`
  (no extra nix feature); `[features]` is exactly `fake-bus = []`; `publish.workspace = true` and
  `[lints] workspace = true` present; no `tokio`, `zbus`, `futures`, `rustbus`, `dbus` or `async`
  crate in its manifest; the only connect site sets `SendTimeout` before `connect`;
- the crate's non-test `src/` has exactly one socket path literal, `/run/dbus/system_bus_socket`;
  no `DBUS_SYSTEM_BUS_ADDRESS` / `DBUS_SESSION_BUS_ADDRESS` / `env::var` read; `UnixListener`
  appears only in `src/fake_bus.rs`, which is `#[cfg(feature = "fake-bus")]`; the only `AUTH`
  mechanism is `EXTERNAL`; the only encoded members are the five of §5.2; `AddMatch` never
  appears; no `/sys/` or `/dev/` literal;
- only `soos-lights` depends on it; `soos-lights` declares it as
  `soos-kbd-backlight = { workspace = true }` without features, and enables `fake-bus` only under
  `[dev-dependencies]`;
- in `soos-lights`, `bus_socket` is assigned `Some(..SYSTEM_BUS_SOCKET..)` in `cli.rs` and
  `probe.rs` only; still no `/dev/` literal, and no `/sys/` literal;
- `nix/module.nix` has `keyboardBacklight`, `lib.types.enum [ "auto" "on" "off" ]` and
  `--keyboard-backlight`; `packaging/soos-lights.service` is unchanged (its invariant passes
  as is);
- `Docs/KBD_BACKLIGHT_CRATE.md` exists; the AGENTS.md and ARCHITECTURE.md trees list
  `kbd-backlight/`.

Host evidence (recorded 🟡 pending device checks where the owner's host cannot run them):
- **E-K1** (owner's host): `soos-lights probe kbd-list` prints `upower keyboard backlights: 0`
  and exits 0; a hand-written live signal file (as E5; never the siren, owner rule) flashes the
  OpenRGB devices exactly as before (E17 unchanged) and
  logs one INFO `no keyboard backlight`.
- **E-K2** (a laptop with a white UPower backlight, pending): `probe kbd-list`, then a hand-written live
  signal file (no siren):
  visible 150/750 blink, level restored when the signal file expires or is removed; the write rate observed with
  `busctl monitor org.freedesktop.UPower`.
- **E-K3** (same, pending): `kill -9 soos-lights` during the blink → the restart replays the level.
- **E-K4** (same, pending): reboot during the blink → the next start replays the level after
  systemd-backlight restored 0 or max.

### 5.10 Migrations, matrix, docs, ADR, walkthrough

Migrations (each additive; justified by the owner's decision of 2026-12-12 and the ADR below):
- `tests/invariants/src/lights_contract.rs::test_lights_dependency_set_is_exact` gains
  `soos-kbd-backlight`; its doc comment names Part 5. No other entry changes.
- `test_business_crates_forbid_unsafe_code`: +1 crate (`kbd-backlight`).
- Test helpers (no assertion change): the `Options` literals (`tests/common/mod.rs:56`,
  `developer_tests.rs:396`, `review_tests.rs:147`, and any other the developer finds) gain
  `kbd: KbdOptions::default()`; the four binary-level spawn helpers gain
  `--keyboard-backlight off` (L10). Any other failing existing test is a production bug.

Matrix (`AI/VERIFICATION_MATRIX.md`):

| Row | Requirement | Tests |
|---|---|---|
| ITA55 | Minimal D-Bus subset codec of `soos-kbd-backlight`: byte-exact calls with `NO_AUTO_START`, bounded defensive reader (sizes before allocation, signatures, no fds), error mapping, property tests | K1, K2, K5 |
| ITA56 | Transport: pinned `/run/dbus/system_bus_socket`, SASL `EXTERNAL` only, bounded connect (`SO_SNDTIMEO`), absolute deadlines on every read and write, unsolicited messages discarded without allocation (deadline and 1 MiB bound), unusable after a failure; Tokio-free, `thiserror` and `nix` only | K3, K4, invariants |
| ITA57 | The UPower keyboard blinks only when wanted: `auto` (blinks unless a running OpenRGB activation drives a laptop-type device, type 19; OpenRGB keyboards of type 5 blink beside it, QK1), `on` (force, even beside a laptop controller), `off` (never; bus only to replay a record); `lights.toml`, `--keyboard-backlight` and the NixOS option; hand-over when a laptop controller appears; start bounded to 2 s; UPower absent or no backlight changes nothing else | L1, L2, L7, L8, E-K1 |
| ITA58 | Blink with the lights table (max / 0), transitions only, ≥ 100 ms between write starts, slow-EC switch to the 1 Hz pulse, reduced motion and steady, errors retried once then dropped, `Denied` fail-safe, one thread and connection per backlight | L3, L4, L5, E-K2 |
| ITA59 | Level captured before the first write in a durable 0600 record in the state directory; exact verified restore on expiry, stop, hand-over and panic; replay after a crash or reboot under the §5.5 conditions, 7-day bound; carry into the next alarm only at a blink level (0 or max) within 7 days, unmatched entries kept; `Denied` keeps the entry; no record → no blink | L6, L9, L12, E-K3, E-K4 |
| ITA60 | `probe kbd-list` and `probe kbd-flash` (fixed lines, LED name element only, record refusal, bounds) | L11, E-K1 |
| ITA61 | Crate isolation: new crate registered, forbid-unsafe, exact dependency sets of both crates (`thiserror`, `nix` for the new one), workspace lints and `publish`, `fake-bus` dev-only, no `/sys` or `/dev`, docs and trees, NixOS option, unit unchanged; binary tests never reach the real bus | invariants, L10 |

Docs:
- `Docs/KBD_BACKLIGHT_CRATE.md` (new): purpose, the D-Bus subset and its bounds, the UPower facts
  of §5.0 (interface, enumerate, legacy path, no polkit action, bus policy), errors, the seam, the
  fake bus, the threat rows K1–K4.
- `Docs/LIGHTS_CRATE.md`: a section "Keyboard backlight through UPower" (decision table, switches,
  pattern and rate bounds, slow-EC pulse, the record and replay, the uninstall leftover
  `lights-kbd.json` and its removal command, residuals K5/K9); §1 banner and the dependency list.
- `Docs/NIXOS.md` section "soos-lights": `keyboardBacklight`; the service is useful without
  OpenRGB (keyboard only).
- `Docs/REMOTE_COMPANION.md` §2n "Room lights" paragraph: one sentence on the keyboard backlight.
- `nix/module.nix`: the option, its description, and the warning text "…needs an OpenRGB SDK
  server on port N for the RGB lights; without it only a UPower keyboard backlight blinks."
- AGENTS.md and `AI/ARCHITECTURE.md` workspace trees (`kbd-backlight/` with a one-line role); the
  project-facts crate map and forbid count.
- The PR body: `cargo build --timings` critical path before and after.

ADR (`AI/DECISIONS.md`): a new entry
`[2026-12-13] UPower Keyboard Backlight Fallback of soos-lights in the New soos-kbd-backlight
Crate (GitHub #743 follow-up; matrix ITA55–ITA61; spec Part 5; walkthrough 417)`, and one pointer
line appended to ADR 2026-12-12 "Intruder Alarm Lights Through OpenRGB" ("Amended by ADR
2026-12-13 UPower Keyboard Backlight Fallback"):

> *Decision*: while the alarm flashes, `soos-lights` blinks every UPower
> `org.freedesktop.UPower.KbdBacklight` (max / 0, the lights table `LIGHTS_STROBE_STEPS`,
> transitions only, ≥ 100 ms between writes, a 1 Hz pulse after three slow writes) unless OpenRGB
> drives a laptop-type device (type 19, which may write the same LED) (`auto`, the default; OpenRGB
> keyboards of type 5 blink beside it, owner ruling QK1 of 2026-12-13; also when OpenRGB is
> absent); `on` forces it even beside a laptop controller, `off` never blinks it; set in
> `lights.toml` `[keyboard_backlight]`, by `--keyboard-backlight` or by
> `services.soos.lights.keyboardBacklight`. *Client*: a new Tokio-free crate `soos-kbd-backlight`
> (`thiserror` and `nix`) with a minimal blocking D-Bus client on the pinned
> `/run/dbus/system_bus_socket` (SASL `EXTERNAL`, five calls, `NO_AUTO_START`, no signal match, a
> connect bounded by `SO_SNDTIMEO`, absolute deadlines on reads and writes, unsolicited messages
> discarded without allocation because any local uid may send signals). The workspace `zbus` was
> rejected because it is built on Tokio, which `soos-lights` must not contain; `rustbus`, `dbus`
> (libdbus), a `busctl` subprocess and hosting in `soos-remote` were rejected; logind
> `SetBrightness` is a possible future fallback. *Restore*: the captured level is written to a
> durable 0600 record in the state directory before the first write, restored and verified on
> every end path, carried into the next alarm and replayed after a crash or reboot only while the
> backlight shows a blink level (0 or max), within seven days. *Limits*: any local process can
> set the level through UPower (no polkit action in UPower 1.91.3); a cross-uid signal flood can
> delay the restore (the record covers it); a type-5 OpenRGB controller writing the same LED would
> double-drive (`off` is the escape); a level changed during the alarm is overwritten by the
> captured one; the keyboard is not phase-locked with the OpenRGB
> devices; the hardware checks are pending on a laptop with a white backlight (the owner's host
> has none).

Walkthrough `AI/walkthroughs/417_lights_upower_keyboard_backlight.md`: the crate decision, the
facts of §5.0, the migrations of §5.10, the timings, and E-K1 (with E-K2–E-K4 pending).

### 5.11 Invariants and bounds (summary)

- No Tokio, async runtime, zbus or new external crate anywhere in `soos-lights`'s tree;
  `#![forbid(unsafe_code)]` in both crates; no `unwrap`/`expect` on bus or file data.
- Bounds: ≤ 8 backlights; ≤ 8 driver threads and connections (≤ 16 transiently during the
  restore); matched reply ≤ 64 KiB, fields ≤ 4 KiB, skipped bytes ≤ 1 MiB per call (streamed, no
  allocation), SASL line ≤ 512 B, names ≤ 255 B; connect ≤ 500 ms; every call ≤ 500 ms; start ≤
  2 s; restore ≤ 3 s; stop ≤ 10 s; record ≤
  16 KiB, ≤ 8 entries, ≤ 7 days; ≤ 6 writes per 1.5 s per backlight.
- Logs: fixed text + backlight index only (`keyboard backlight …`, `no keyboard backlight`,
  `upower unavailable`); never a path, level or error text from the bus.
- C17 extended: no keyboard write before its record is durable.
- No auth path is touched: no latency budget change.

### 5.12 Open questions for the owner (defaults apply if unanswered)

- **QK1 — decided by the owner, 2026-12-13: both keyboards blink.** In `auto` only an OpenRGB
  laptop-type device (type 19) suppresses the UPower blink; a type-5 keyboard (the Wooting) never
  does. `on` now only forces the blink beside a laptop controller; `off` is the escape for a
  double-drive case `auto` cannot see.
- **QK2.** Hardware evidence E-K2–E-K4 needs a laptop with a UPower keyboard backlight; the
  owner's Legion has none. Default: ship with the automated evidence and E-K1, ITA57–ITA59 recorded
  🟡 until such a device is checked.
- Recorded defaults, not questions: the captured level wins over changes made during the alarm
  (QK3); the keyboard blink is not phase-locked with the OpenRGB devices; `NO_AUTO_START` (soos
  never starts `upowerd`).

### 5.13 Exit check

Owner request → §5.0, §5.3, §5.4. Coordinator questions → activation rules §5.3; pattern and rate
limits §5.4; capture, restore and crash safety §5.5; polkit and permissions §5.0 and §5.4;
deadlines, panics and logs §5.2, §5.4, §5.11; UPower missing or without a backlight §5.3, §5.5,
L8, E-K1; probes §5.7; test strategy §5.9; matrix, docs, ADR and walkthrough §5.10; crate
decision §5.1. Every new constant has a stated bound and location; every new field has its
sentinel (`bus_socket: None` = disabled; `state_dir: None` = no blink; a missing table = `auto`,
strobe).

### 5.14 Revision 2: resolution of the plan evaluation of 2026-12-13

| Finding | Resolution | Where |
|---|---|---|
| F1 (MAJOR) QK1 ruling | `auto` suppresses the UPower blink only for a driven type-19 (laptop) device: `drives_laptop`, `OpenRgbLaptop`, `OPENRGB_TYPE_LAPTOP` only, `Activation::drives_laptop`, INFO `keyboard backlight left to openrgb laptop`; type 5 blinks beside UPower; `on` = force beside a laptop controller, `off` = escape; K8 rewritten with the type-5 same-LED residual | §5.0, §5.3, §5.6, §5.7, §5.8, L1, L7, L11, ITA57, ADR, §5.12 |
| F2 (MAJOR) cross-uid signals | Fact recorded (`<allow send_type="signal"/>`); unsolicited messages are streamed through a fixed buffer without allocation, no count limit, bounded by the call deadline and `MAX_SKIPPED_BYTES` (1 MiB); the 64 KiB cap applies to the matched reply only; `MAX_UNSOLICITED` removed; K4 test replaced; threat K11 | §5.0, §5.2, §5.8, K4, ITA56, ADR |
| F3 (MAJOR) carry | Carry only when path and `max` match, within 7 days, and the fresh level is 0 or max; otherwise the fresh level wins; unhandled entries are kept in the rewritten record; tests added | §5.5, L9, ITA59 |
| F4 (MAJOR) connect deadline | `nix` (workspace, already locked, `socket` feature) for `socket` + `setsockopt(SO_SNDTIMEO)` + `connect`, safe, forbid-unsafe kept; write timeouts on every write; dependency invariant `thiserror` + `nix`; filled-backlog test | §5.0, §5.1, §5.2, K4, invariants, ITA56, ITA61, ADR |
| F5 `off` vs replay | `off` connects only to replay an existing record; tests for both cases | §5.3, §5.5, L7, L10 |
| F6 timing | Stop flag checked before reconnect and retry (≤ 600 ms after a stop); restore calls capped by the remaining restore time (`set_deadline`); hand-over bound measured from the OpenRGB activation return and includes `DRIVER_JOIN_MS` | §5.2, §5.3, §5.4, §5.5, L7 |
| F7 loop blocking | `KBD_START_DEADLINE_MS` = 2000 for the whole start (and each replay); stop path ≤ 10 s, within the default 90 s `TimeoutStopSec`; L8 test | §5.3, §5.4, §5.6, L8 |
| F8 bounds and `Denied` | ≤ 16 threads/connections transiently; `Denied` at restore and replay keeps the entry, one WARN per run, 7-day bound | §5.4, §5.5, §5.11, L9 |
| F9 alternatives | `rustbus`, `dbus`, `busctl`, hosting in `soos-remote` rejected; logind `SetBrightness` named as a future fallback; proptest is the hostile-input harness | §5.1, ADR |
| F10 flaky tests | Slow-EC delays 350 ms vs 30 ms around 100 ms, measured with `Instant`; L8 asserts packet order, not ± 50 ms | L4, L8 |
| F11 precision | Header layout (array length at offset 12, `u64` checked arithmetic); `Found.device_type`; manifest `publish.workspace` and `[lints] workspace` in the invariant; `kbd-flash` validates arguments and the record before any connect | §5.1, §5.2, §5.3, §5.7, invariants, L11 |

### 5.15 Revision 3: resolution of the re-evaluation of revision 2 (2026-12-13)

| Finding | Resolution | Where |
|---|---|---|
| F12 (MAJOR) unsolicited headers still validated | Classification from the fixed header only: any type other than `METHOD_RETURN`/`ERROR` is discarded whole by streaming, unparsed, counted in `MAX_SKIPPED_BYTES`; strict checks (version, field size, field types, `UNIX_FDS`, signature) apply to replies only; K2 `Protocol` cases narrowed to replies; K4 hostile-header signals followed by the reply → `Ok` | §5.2 Reader and Matching, K2, K4 |
| F13 (MINOR) carry false positive | Stated next to the replay false positive and documented | §5.5 |

Owner rule recorded for every later phase: nothing that can play sound is run on the owner's host
(the keyboard path plays none; host checks of the full alarm use a hand-written signal file, as
E5, never the siren).

## Part 6 — Bounded runtime-record retry

Base: `origin/main` `ec461395` (Parts 3, 3b and 5 merged). Branch `fix/lights-restore-retry-bound`.
Follow-up of GitHub #743: auditor pre-existing finding 3 of walkthrough 411 ("the runtime record's
pending retry can rewrite a saving mode on each tick while a restore keeps failing verification")
and the optional K8 note of the Part 5 candid review (`lifecycle.rs:1620`). Scope: `soos-lights`
only (`crates/lights/src/lifecycle.rs`), its tests, `Docs/LIGHTS_CRATE.md`, the matrix, the ADR
register and walkthrough 419. No new crate, no new dependency, no record format change, no change
to `soos-kbd-backlight`, `soos-intruder` or the unit.

### 6.0 The defect (current code, read 2026-12-13)

- `restore_device` (`lifecycle.rs:358-432`) writes `UPDATEMODE` (+ `UPDATELEDS` for a per-LED
  mode), re-reads, and retries once (C13): up to 2 `UPDATEMODE` + 2 `UPDATELEDS` per call. When
  the re-read never shows the mode it logs WARN `light device restore unverified` and returns
  `Restore::Failed`; `settle` keeps the entry (C26a).
- The service loop (`run_loop`, `lifecycle.rs:1500-1628`) keeps a `Pending` (`:1405-1436`) and
  calls `recover_once` every `RESTORE_RETRY_MS` (5 s) while the record is kept, until
  `RESTORE_MAX_AGE_S` (3600 s) after the first retry (`:1601-1611`). `recover_once` holds no
  memory, so every pass writes the saving mode again.
- Worst case for one saving entry (the Legion `Static`, `MODE_FLAG_AUTOMATIC_SAVE`) whose restore
  never verifies (OpenRGB drops or ignores the mode update, or reports another active mode): the
  activation's own restore (2 writes) + 720 retries × 2 = **up to 1,442 `UPDATEMODE`** (and as many
  per-LED `UPDATELEDS` for a per-LED saving base) in one hour, each one a firmware flash write.
  This breaks the C11 posture as amended by Part 3b ("two saving steps per activation, at most 2
  packets each, plus one restore retry"; ADR 2026-12-12 "Intruder Alarm Lights Through OpenRGB in
  the New soos-lights Crate", amendment of 2026-12-12).
- The base copy replay (`recover_base_copy`, `:766-846`) is already bounded: an entry whose replay
  fails is put in `CopyState.failed` and never replayed again in this process, and its idle tick
  backs off (`RESTORE_RETRY_MS` doubling to `COPY_RETRY_MAX_MS` = 300 s). The keyboard record
  (Part 5) uses the same back-off. Neither consults the runtime record's outcome, so a Legion
  whose runtime restore failed verification while it still reads its black base-off state is
  written again by the base copy replay in the same process (one more saving episode).

### 6.1 The rule

**R6-1 (C11 for the idle replays).** In one `soos-lights` process, a **saving** entry gets at most
**one restore attempt from the idle replays**, and none once any restore of it (the activation's
own restore included) has sent a saving write that did not verify. After that the idle replays
only **read** the device: when it shows its snapshot the entry is resolved with no write, else it
stays in the record (and in the base copy) with no write until the record's age limit, a new
activation, or the next process.

Definitions (each is normative):

- **Saving entry** (for one restore): the target mode is saving, i.e. `auto_saves` (`driver.rs:93`,
  `MODE_FLAG_AUTOMATIC_SAVE`) holds for the device's mode at the entry's `mode_index` **as read**
  just before the write, **or** for the stored mode record of the entry (`parse_mode_record` of
  `snap.mode`). Either flag is enough (conservative: wear wins over a doubtful flag). A non-saving
  entry is never bounded by this rule: its retry every `RESTORE_RETRY_MS` until
  `RESTORE_MAX_AGE_S` is unchanged (the restore guarantee of Part 3).
- **Attempt** (revised, F3): a `restore_device` call whose first `conn.send(&mode_packet)`
  **returned `Ok`**. `Connection::send` is one `write_bytes` of the whole packet
  (`sdk/transport.rs:356`), so a failed first send means OpenRGB never received a complete
  `UPDATEMODE`. From that first `Ok` on, every later failure (the `UPDATELEDS` send, the re-read,
  the C13 retry's sends, a connection OpenRGB closes after the update) keeps the attempt counted:
  the packet may have been applied. A failed first send, and everything that fails earlier, is
  **not** an attempt and spends nothing: server down or not listening, listener-owner refusal, negotiation failure, connect or
  enumerate error, device absent (`Vanished`), the stored mode refused by the checks of
  `restore_device` (index out of range, unparsable record, other mode name, LED count mismatch),
  a driver not ended by the restore deadline (`restore_all`), the owner check of `deactivate`.
- **Spent**: an attempt on a saving entry that ends without `Restore::Restored` (verification
  mismatch after the C13 retry, or a send or re-read error after the first send). The attempt
  itself keeps its C13 retry: one attempt is still at most 2 `UPDATEMODE` + 2 `UPDATELEDS`.
- **Key**: the entry's full identity `id` (the 64-hex SHA-256 of `record.rs`), the same key as
  `CopyState.failed`; a runtime entry and a base-copy entry of the same device share it, so the
  two replays share one memory.
- **Per-process memory** (`SavingGuard`, §6.2): created empty at the start of `run_loop`; never
  persisted (a new process starts empty, by design: a reboot, a logout, a restart of the unit or
  an upgrade gets one new attempt). An id leaves it when a later restore of that id ends
  `Restored` (a verified write by a new activation, or a read-only check that finds the snapshot).
  It does not leave it when the entry is dropped (age limit, vanished device): a stale id is
  harmless and bounded (below).
- **Who consults it**: the idle replays only, i.e. the startup `recover_once_with`, the pending
  retry of `run_loop`, and `recover_base_copy`. **Who does not**: the restore at the end of an
  activation (`Activation::deactivate_with`): it is that activation's own restore step of the C11
  budget and always writes (a kept record carried into a new alarm, C26b, is therefore restored
  again at that alarm's end). Its outcome still feeds the memory (spent on failure after a write,
  cleared on `Restored`).
- **Who feeds it**: every restore of a runtime entry (deactivation, startup, pending retry) and
  every base-copy replay write.
- **Bound of the memory**: `SAVING_GUARD_MAX` = 64 ids (2 × `MAX_CONTROLLERS`). On an insert
  beyond it the guard **saturates**: every saving entry then counts as spent for the rest of the
  process (fail-safe for the flash; non-saving restores are unaffected), one WARN `light saving
  restore memory full` per process. Reaching it needs 64 distinct identities whose saving restore
  failed after a write in one process (a record holds at most 32 devices), which no host does.

Resulting bound per saving entry and process: the C11 budget of each activation (one base-off +
one restore attempt, each at most 2 packets, plus one C13 retry) **plus at most one idle attempt**,
and that idle attempt only when no restore of it had already been spent. Before: up to 720 extra
attempts per hour.

The restore guarantee that stays:
- non-saving restores: unchanged (retry every 5 s for an hour, then the startup replay of the next
  process within the record's hour);
- a saving restore that failed before any write (server down, OpenRGB restarting, the device
  absent, a refused stored mode): not spent; retried every 5 s exactly as today;
- a spent saving entry: read-only checks drop it as soon as the device shows its snapshot (OpenRGB
  applies updates asynchronously, so a verification read too early can fail on a device that ends
  up correct); otherwise the next activation's restore retries it, or the next process **through
  the base copy** (revised, F1): the runtime record lives in `$XDG_RUNTIME_DIR` (tmpfs, removed at
  logout and reboot), so after a logout or reboot only the copy is left. To keep that path, the
  base copy replay keeps a spent entry **whatever state the device is in** (no write, no drop,
  §6.2). After a reboot the firmware shows the flashed black base-off, i.e. the base-off state, so
  the next process replays the copy once (its own one attempt). After a logout without a reboot
  OpenRGB still shows what the failed restore left (often the last alarm frame in `Direct`); the
  next process then drops the copy entry by the unchanged §3b.3a rule (not the base-off state);
  this logout path is the Part 3b residual R-7 (a record lost before its replay) and is stated in
  Docs R-9.
- **Known limit (F6, not new):** verification (C13) compares the active mode only. When the mode
  verifies but a per-LED `UPDATELEDS` failed or was dropped, the restore is `Restored` and the id is
  cleared although the colours may be wrong; after R6-1 no idle pass looks at that device again.
  No code change; documented in Docs R-9.

### 6.2 Types and signatures (`crates/lights/src/lifecycle.rs`)

```rust
/// At most this many identities in a `SavingGuard` (2 × `MAX_CONTROLLERS`); one more saturates it.
pub const SAVING_GUARD_MAX: usize = 64;

/// WARN (followed by the device index): a saving restore was sent and did not verify; the idle
/// replays of this process will not write that device's saving mode again.
pub const WARN_SAVING_RESTORE_HELD: &str = "light saving restore not repeated";

/// WARN, once per process: the guard is full; every saving restore is now held.
pub const WARN_SAVING_GUARD_FULL: &str = "light saving restore memory full";

/// The per-process memory of spent saving entries (GitHub #743 Part 6, R6-1).
#[derive(Debug, Default)]
pub struct SavingGuard {
    /// Spent ids, at most `SAVING_GUARD_MAX`.
    spent: HashSet<String>,
    /// Set by an insert beyond `SAVING_GUARD_MAX`: every id counts as spent.
    saturated: bool,
}

impl SavingGuard {
    /// `saturated || spent.contains(id)`.
    #[must_use]
    pub fn is_spent(&self, id: &str) -> bool;
    /// Number of ids held (never above `SAVING_GUARD_MAX`).
    #[must_use]
    pub fn len(&self) -> usize;
    #[must_use]
    pub fn is_empty(&self) -> bool;
    /// Marks `id` spent. Already held: no change. Full (`len == SAVING_GUARD_MAX`) and `id` not
    /// held: `saturated = true`, one WARN `WARN_SAVING_GUARD_FULL` on the first saturation only;
    /// the set is not grown.
    pub fn spend(&mut self, id: &str, log: &dyn Log);
    /// Forgets `id` (a verified restore). Does not clear `saturated`.
    pub fn clear(&mut self, id: &str);
}
```

`Restore` (private) gains two variants:

```rust
enum Restore {
    Restored,
    Vanished,
    Failed,
    /// Not restored after a saving write was handed to the connection (re-read mismatch after
    /// the C13 retry, or a send or re-read error after the first send). Kept in the record;
    /// the caller spends the id. `restore_device` logs `WARN_SAVING_RESTORE_HELD` + index.
    SavingUnverified,
    /// Not restored and nothing written: a spent saving entry that does not show its snapshot.
    Held,
}
```

`restore_device` gains `spent: bool` (the caller's `guard.is_spent(&snap.id)`; always `false`
from `deactivate_with`). Order inside, changes only: locate (unchanged) → `shows_snapshot` →
`Restored` (unchanged, read-only, so a spent entry is resolved here) → the stored-mode checks
(unchanged, `Failed`) → `let saving = auto_saves(&current.modes[mode_index]) || auto_saves(&mode)`
→ `if saving && spent { return Restore::Held; }` → encode (unchanged) → the two-pass write loop:
a failed **first** `conn.send(&mode_packet)` stays `Failed` (not an attempt, F3); every failure
return after a first send that returned `Ok` (the `UPDATELEDS` send, the re-read, the retry's
sends) and the final unverified return become `if saving { SavingUnverified } else { Failed }`;
the existing WARN `light device restore unverified` is kept as is and, for `SavingUnverified`, is
followed by WARN `light saving restore not repeated <index>`. A non-saving restore returns exactly
what it returns today.

`restore_all` gains `spent: &[bool]` (one per record entry, same order; a missing value reads as
`false`) and passes `spent[pos]` to each `restore_device`.

Public functions (new; the existing ones stay with their signatures and behaviour, so no existing
test changes):

```rust
/// `recover_once` with the process memory: spent saving entries are only read (R6-1); each
/// `SavingUnverified` spends its id; each `Restored` clears it.
#[must_use]
pub fn recover_once_with(
    options: &Options,
    now_unix_ms: u64,
    log: &dyn Log,
    guard: &mut SavingGuard,
) -> RecoveryOutcome;

/// Unchanged contract: one pass with a fresh, discarded memory.
#[must_use]
pub fn recover_once(options: &Options, now_unix_ms: u64, log: &dyn Log) -> RecoveryOutcome {
    recover_once_with(options, now_unix_ms, log, &mut SavingGuard::default())
}

impl Activation {
    /// `deactivate` that feeds the memory: never consults it (the activation's own restore
    /// always writes), spends each `SavingUnverified` id and clears each `Restored` id.
    #[must_use]
    pub fn deactivate_with(self, guard: &mut SavingGuard) -> RestoreReport;
    /// Unchanged contract: `deactivate_with` with a fresh, discarded memory.
    #[must_use]
    pub fn deactivate(self) -> RestoreReport;
}
```

`RecoveryOutcome` gains one variant (after `Kept`):

```rust
    /// Kept, and every unresolved entry is `Held` (nothing was written; the next pass may
    /// only read). Only `recover_once_with` returns it, never on a fresh memory.
    Held,
```

`RestoreReport` is unchanged (`Copy`, three fields): `Held` and `SavingUnverified` count in
`failed` and keep their entries, exactly as `Failed`.

`settle` (`:479-510`): `Held` and `SavingUnverified` are unresolved like `Failed`. WARN `light
device restore failed` is logged only when at least one result is `Failed` or `SavingUnverified`
(a pass where every unresolved entry is `Held` is silent).

`recover_base_copy` gains `guard: &mut SavingGuard`:
- the early return without I/O becomes `copy.devices.iter().all(|d| state.failed.contains(&d.id)
  || guard.is_spent(&d.id))` (was `state.failed` only);
- (revised, F1) for a matched entry, `guard.is_spent(&entry.id)` is checked **before**
  `in_base_off_state` (`:805-808`): a spent entry is kept with no write **whatever state the device
  is in** (a spent id means the runtime restore is unresolved, so the device's current state was
  not chosen by the user and must not drop the real base); only a non-spent entry goes through the
  unchanged base-off-state check (not in that state → dropped, no write);
- a matched, non-spent entry in its base-off state with `state.failed.contains(id)` is kept with no
  write (unchanged);
- `restore_device` is called with `spent = false` (the check above already ran);
  `SavingUnverified` → `state.failed.insert` (as `Failed` today) **and** `guard.spend`;
  `Restored` → `guard.clear` (and the INFO as today); `Failed` and `Vanished` unchanged. Base-copy
  entries are saving by construction; the existing "one attempt per entry per process, even
  without a write" rule of `CopyState.failed` is kept unchanged (no migration).

`Active::end` gains `guard: &mut SavingGuard` and calls `deactivate_with`. The panic path of
`run` keeps `deactivate()` (the process ends). `probe flash` (`probe.rs:294`) keeps `deactivate()`
(one restore, then the process ends; no idle replay).

`Pending` (`:1405`) gains `delay_ms: u64` (the read-only back-off). `Pending::new` sets it to
`RESTORE_RETRY_MS`. `after_recovery`:
- `Kept` → `next = now + RESTORE_RETRY_MS`, `delay_ms = RESTORE_RETRY_MS` (today's cadence; a pass
  that wrote, or failed before writing, keeps the 5 s retry);
- `Held` → `next = now + delay_ms`, then `delay_ms = min(2 × delay_ms, COPY_RETRY_MAX_MS)` (5, 10,
  20, … 300 s, as the base copy and the keyboard record);
- `NoRecord`, `Restored`, `Dropped` → `None` (unchanged); `since` is kept across `Kept` and `Held`.

`run_loop`: one `let mut saving_guard = SavingGuard::default();` next to `copy_state`; passed to
the startup `recover_once_with`, the pending `recover_once_with`, both `recover_base_copy` calls
and every `active.end(...)`. Order in a tick is unchanged (runtime record first, then the base
copy, so a spend by the runtime pass holds the copy replay of the same tick).

### 6.3 Interplay with the back-off and `RESTORE_MAX_AGE_S`

- `RESTORE_MAX_AGE_S` is unchanged and still bounds everything: the monotonic `Pending.since`
  bound ends the idle retries after an hour, and `replay_decision` drops the record file (WARN
  `lights restore record dropped`) at the next pass or start past `written_unix_ms + 1 h`.
- With a held entry the pending retry makes at most about 17 read-only passes in that hour (5, 10,
  20, 40, 80, 160, then every 300 s), one connection and one enumeration each, no write.
- A record with a held saving entry **and** an unresolved non-saving entry returns `Kept` (the
  non-saving one failed in this pass), so the 5 s cadence continues for the non-saving entry; the
  held one is only re-read on each pass (no write). The guarantee of the non-saving entry is not
  slowed by the saving one.
- A new live period is a new activation: `activate_with` carries the kept record (C26b) and its
  `deactivate_with` restores every entry (spent or not), then updates the memory. The pending
  retry restarts from `Pending::new` when that restore leaves entries.
- Base copy back-off: unchanged (`copy_delay_ms`); a spent entry makes `recover_base_copy` return
  `true` without I/O when every entry is failed or spent, so it backs off to 300 s.

### 6.4 What the user sees (journal)

For a Legion whose restore never verifies, in one process:

```
light device restore unverified 0          (WARN, existing, once per attempt)
light saving restore not repeated 0        (WARN, new, once per spent attempt)
light device restore failed                (WARN, existing, from that pass's settle)
```

then nothing for the held passes.

What the device shows (revised, F5): a held device keeps whatever the failed restore left, most
often the last alarm frame in its non-saving flash mode (`Direct`, red or black), or the right mode
with partial colours when `UPDATEMODE` went through and `UPDATELEDS` did not. The read-only checks
resolve it only when OpenRGB applied the restore late. Otherwise it stays so until the owner sets
the lighting once (OpenRGB GUI or vendor tool), the next alarm's restore, or the next start (after
a reboot, the base copy replay). Docs R-9 and the walkthrough say this in these words. A held entry later found showing its snapshot is resolved
silently (the record is deleted as today). A non-saving device keeps today's lines on each failing
pass. `light saving restore memory full` (WARN) appears at most once per process. No new INFO.
Logs carry indexes and fixed texts only (L7, Part 3 C29): no name, serial, location or colour.

### 6.5 K8 note: the idle keyboard replay during an OpenRGB laptop activation (fixed here)

Today (`lifecycle.rs:1620-1622`) the keyboard record replay runs whenever no keyboard activation
exists, also while a running OpenRGB activation drives a type-19 (laptop) device. Two ways in:
the `auto` hand-over restore failed (`kbd_replay.soon()` at `:1574-1576`), or a crash record whose
startup replay was kept (UPower absent, `Denied`) becomes replayable during such an alarm. The
replay then writes the user level (only when the backlight reads 0 or max, §5.5) while OpenRGB
strobes the same LEDs: one visible overlap per replay, and, worse, the replay deletes the record,
so the OpenRGB restore at the alarm end becomes the last writer of that LED.

Decision: **fixed here**, because it is one condition with no new state, it removes the overlap
(K8's stated goal for the laptop case) and it makes the UPower replay the last writer after the
OpenRGB restore, which is the order the record exists for. Rule **R6-2**: the keyboard record
replay is skipped while `active.openrgb` is `Some` and `drives_laptop()` holds, **in every
keyboard mode** (under `on` a keyboard activation usually exists anyway, under `off` the replay is
the only keyboard write and deferring it is harmless). `kbd_replay.next` is left unchanged, so the
replay runs at the first idle tick after that activation ends (its restore runs first, in the same
tick, before the replay check). The 7-day bound (`KBD_RECORD_MAX_AGE_S`) and the back-off are
unchanged. Code: the condition at `:1621` becomes
`active.kbd.is_none() && !openrgb_laptop && kbd_replay.next.is_some_and(|t| now >= t)` with
`openrgb_laptop = active.openrgb.as_ref().is_some_and(Activation::drives_laptop)` computed **right
at the replay check, after both the live and the idle branches** (revised, F4), never reused from
the live branch: in the tick where the signal stops, `active.end()` has already cleared
`active.openrgb`, so the replay runs in that same tick. Accepted alternative not taken: leaving it as a documented brief
overlap; rejected because the fix is smaller than the documentation. The type-5 same-LED residual
of K8 is unchanged.

### 6.6 Test contract (TDD red list)

No device, no system bus, no sound: the OpenRGB fake server (`tests/common/fake_server.rs`) and
the fake UPower bus (`soos-kbd-backlight` `fake_bus`). Function-level tests pass the time as
`now_unix_ms` and drive passes by calling `recover_once_with` repeatedly, so they need no sleep
and no clock; the loop's 5 s schedule uses `Instant` (not the injected `Clock`), so the three loop
wiring tests (R6-T9, R6-T13, R6-T14) run in real time like `test_ita54_copy_replay_backs_off_and_warns_once`;
a slow host can only make fewer passes, which never fails them falsely in the bounded direction
(they assert upper bounds on writes, plus a generous wait for the expected write in R6-T13).
Fixtures: `fixtures::legion(4)` (active `Static`, auto-saving; served "alarmed" in `Direct`),
`fixtures::g502()` (non-saving `Static`). Writes are counted per device with `of(&packets, 0,
ID_UPDATEMODE)` / `ID_UPDATELEDS`.

`crates/lights/tests/lifecycle_tests.rs` (ITA62):

| # | Test | Asserts |
|---|---|---|
| R6-T1 | `test_ita62_saving_restore_not_repeated_after_failed_verification` | Legion record, `ignore_update_mode {0}`. Pass 1 (`now`) → `Kept`, 2 `UPDATEMODE`, one `light saving restore not repeated 0`, `guard.is_spent(id)`. Passes 2 and 3 (`now + 5000`, `now + 10000`) → `Held` each; still 2 `UPDATEMODE` and the same `UPDATELEDS` count in total; held WARN count 1; `light device restore failed` count 1; record kept with the entry |
| R6-T2 | `test_ita62_held_entry_resolved_when_the_device_shows_its_snapshot` | After R6-T1's pass 1, the served device is set to the original (a test-support setter on `FakeServer` if none exists; adding it is not a test change). Next pass → `Restored`, no new `UPDATEMODE`, record deleted, `!guard.is_spent(id)` |
| R6-T3 | `test_ita62_non_saving_restore_keeps_retrying` | G502 record, `ignore_update_mode {0}`: three passes each `Kept` with 2 `UPDATEMODE` (6 in total), no held WARN, `guard.is_empty()` |
| R6-T4 | `test_ita62_saving_restore_failed_before_any_write_is_retried` | Legion record; pass 1 with the negotiation of connection 0 delayed past the negotiation timeout (`delay_protocol_reply_ms`) → `Kept`, 0 `UPDATEMODE`, not spent; pass 2 → `Restored`, the original visible state, record deleted |
| R6-T5 | `test_ita62_update_mode_handed_over_counts_as_an_attempt` | Legion record, `close_on_update_mode {0: MAX}`: pass 1 → `Kept`, spent; behaviour cleared; pass 2 → `Held`, no `UPDATEMODE` sent in pass 2. (The stateless `test_ita40_failed_restore_keeps_record_and_retries` stays green: `recover_once` uses a fresh memory.) |
| R6-T6 | `test_ita62_deactivation_failure_spends_the_entry` | `activate` on the Legion, flashing; `ignore_update_mode {0}`; `deactivate_with(&mut guard)` → `failed == 1`, held WARN 1, spent; then `recover_once_with` → `Held`, no `UPDATEMODE` after the deactivation's |
| R6-T7 | `test_ita62_new_activation_restores_a_spent_entry` | Continues R6-T6: behaviour cleared; `activate` again (carries the kept record, C26b); `deactivate_with(&mut guard)` writes, `record_deleted`, the original visible state, `!guard.is_spent(id)` |
| R6-T8 | `test_ita62_device_or_stored_flag_makes_a_saving_entry` | Two cases with `ignore_update_mode {0}` and two passes each: (a) the stored mode record has `MODE_FLAG_AUTOMATIC_SAVE`, the served mode at that index does not; (b) the reverse. Both → pass 2 `Held` with no write |
| R6-T9 | `test_ita62_loop_holds_a_saving_restore` (real time) | `run` idle with a Legion record, `ignore_update_mode {0}`, for 11 s → exactly 2 `UPDATEMODE` to device 0 (6 without R6-1: startup, 5 s, 10 s), held WARN 1, `light device restore failed` 1, record still present, exit 0 |
| R6-T10 | `test_ita62_guard_bounds` | `SAVING_GUARD_MAX == 2 * MAX_CONTROLLERS as usize` (64); 64 distinct `spend` → `len() == 64`, no WARN; a 65th → `len() == 64`, any id spent, one `light saving restore memory full`; a 66th → still one WARN; `clear` keeps `saturated`; re-spending a held id changes nothing |
| R6-T11 | `test_ita62_warn_texts` | The two new constants equal the exact texts of §6.2 |
| R6-T12 | `test_ita62_pending_back_off_on_held` | Pure helper made testable: `after_recovery` is private, so the tester asserts the schedule through a `pub(crate)`-free seam: `pub fn pending_delays_ms(outcomes: &[RecoveryOutcome]) -> Vec<u64>` (new, `#[doc(hidden)]`, pure, the delays `after_recovery` would schedule from a fresh `Pending`); `[Held; 8]` → `[5000, 10000, 20000, 40000, 80000, 160000, 300000, 300000]`; `[Held, Held, Kept, Held]` → `[5000, 10000, 5000, 5000]` |

`crates/lights/tests/base_copy_tests.rs` (ITA62):

| # | Test | Asserts |
|---|---|---|
| R6-T15 (revised, F1/F2) | `test_ita62_copy_keeps_a_spent_entry_whatever_the_device_shows` (real time, short) | Runtime record and base copy both holding the Legion capture's real base (`Static` white); the Legion served **alarmed in `Direct`** (not its base-off state) with `ignore_update_mode {0}`; `run` idle; wait for `light saving restore not repeated 0`, then 500 ms (the startup copy pass ran in the same startup); stop → exactly 2 `UPDATEMODE` to device 0 (the runtime attempt and its C13 retry; the copy pass writes nothing either way), `light saving base replayed` 0, and **the copy file still holds the Legion entry** (today it is dropped by the not-base-off-state rule: this assertion is the red one) |
| R6-T16 (new, F2) | `test_ita62_copy_replay_skips_an_entry_spent_by_the_runtime_record` (real time, short) | Runtime record and base copy both holding the Legion's real base; served `legion_black()` (`Static` active, all black: its base-off state) with `close_on_update_mode {0: MAX}` (each `UPDATEMODE` is received, then the connection closes, so the runtime restore is spent after a first `Ok` send and the device stays in the base-off state); `run` idle; wait for `light saving restore not repeated 0`, then 500 ms; stop → exactly **1** `UPDATEMODE` to device 0 (**2** without the shared memory: the copy replay of the same startup sends its own, which the server also closes on), `light saving base replayed` 0, the copy still holds the entry |
| R6-T17 (new, F3) | `test_ita62_failed_first_send_is_not_an_attempt` (in `lifecycle_tests.rs`) | Legion record served alarmed; a fake-server behaviour that closes the restore connection right after it answered the controller read, before any `UPDATEMODE` is read (a new test-support knob in `common/fake_server.rs`, e.g. `close_after_controller_reads: Option<usize>`; adding it is not a test change), so the first `send` fails; pass 1 → `Kept`, 0 `UPDATEMODE` received, `!guard.is_spent(id)`, no held WARN; knob cleared; pass 2 → `Restored`. If the kernel accepts the write before the reset (the send returns `Ok`), the tester restates the setup so that `send` deterministically fails (for example a connection already reset and seen as such); the assertion stays "a failed first send spends nothing" |

`crates/lights/tests/kbd_tests.rs` (ITA63):

| # | Test | Asserts |
|---|---|---|
| R6-T13 | `test_ita63_k8_keyboard_replay_waits_for_the_openrgb_laptop_activation` (real time) | `laptop_device()` server, `auto`; a planted keyboard record (`kbd_a` level 2) with the backlight at 0; UPower `present = false` at start (startup replay kept); live signal; after OpenRGB flashes, `bus.script(present = true)`; for 8 s from the start: no `SetBrightness` on `kbd_a`; then an idle signal → within 6 s exactly one `SetBrightness(2)`, one INFO `keyboard backlight replayed 0`, record deleted |
| R6-T14 | `test_ita63_k8_keyboard_replay_beside_a_non_laptop_activation_runs` (real time) | Same with `fixtures::g502()` (not type 19) and `mode = off` (no blink): `SetBrightness(2)` happens while the signal is still live |

All of R6-T1–R6-T17 fail before the implementation (missing items do not compile; R6-T9, R6-T13,
R6-T15 and R6-T16 also fail on behaviour against the current loop). R6-T12's seam is the only new
test-facing item beyond §6.2; if the plan evaluator prefers, the tester may instead pin the same
schedule through R6-T9 by counting the connections of the held passes (5 s and 15 s), but the pure
seam is deterministic and preferred.

### 6.7 Test migrations

**None.** `recover_once` and `deactivate` keep their signatures and outcomes (a fresh memory per
call never returns `Held` and never holds a write); `RestoreReport` is unchanged;
`RecoveryOutcome` only gains a variant, and no test matches it exhaustively (checked: every use is
`assert_eq!`). The tests that pin today's retry behaviour stay green as written:
`test_ita40_failed_restore_keeps_record_and_retries`,
`test_ita40_restore_verify_mismatch_retries_once_then_keeps` (its "one restore and one retry" =
the C13 pair inside one attempt), `test_ita40_kept_record_carried_into_the_next_activation`,
`test_ita54_copy_replay_backs_off_and_warns_once`, the ITA50 tests, and
`test_ita57_l7_handover_when_a_laptop_controller_appears` (its restore succeeds, no replay).
No owner authorization is needed.

### 6.8 Docs, matrix, ADR, walkthrough

- `Docs/LIGHTS_CRATE.md`:
  - §5 "Saving base modes", bullet "Two saving steps per activation": add "The idle replays
    (startup, the 5 s retry, the base copy) add at most one restore attempt per saving device and
    process, and none once a restore of it was sent and did not verify; later passes only read
    the device (R6-1, WARN `light saving restore not repeated`)."
  - §7 "Replay at startup (and every 5 s while idle)": add the R6-1 rule, the read-only back-off
    (5 s doubling to 300 s) for held entries, and that non-saving restores and failures before any
    write keep the 5 s retry.
  - §10 table L5 "Flash wear": "`SAVEMODE` is never sent; auto-saving modes are held steady; two
    saving steps per activation and at most one idle restore attempt per saving device and
    process". New residual **R-9**: the memory is per process; a unit restart (`Restart=on-failure`,
    systemd's default start limit of 5 starts in 10 s) or a new login gives one more attempt each
    (at most 5 in a crash loop before systemd stops the unit). A held device keeps what the
    failed restore left (often the last alarm frame, or the right mode with partial colours) until
    the owner sets the lighting once, the next alarm's restore, or the next start. After a reboot
    the next start replays the base copy (the runtime record is on tmpfs and is gone); after a
    logout without a reboot the device does not read its base-off state, so the copy entry is
    dropped and the owner sets the lighting (as R-7). Verification compares the mode only: a
    restore whose mode verified but whose per-LED colours were lost counts as restored and is not
    looked at again.
  - §11 "Record, restore and replay" (keyboard): "The replay waits while an OpenRGB activation
    drives a laptop-type device and runs at the first idle tick after it ends (R6-2)." Residual
    K8 text: drop the hand-over replay overlap.
- `AI/VERIFICATION_MATRIX.md`, after ITA61:
  - `| ITA62 | Bounded runtime-record retry (GitHub #743 Part 6, C11): a saving restore attempt
    that was sent and did not verify is never repeated by the idle replays (startup, 5 s retry,
    base copy) in the same process; held entries are only re-read with a 5 s → 300 s back-off and
    resolved when the device shows its snapshot; non-saving restores and saving restores that
    failed before any write keep the 5 s retry; each activation's own restore always writes;
    bounded per-process memory (64, then fail-safe) | crates/lights/tests/lifecycle_tests.rs
    (test_ita62_*), crates/lights/tests/base_copy_tests.rs (test_ita62_*) | ⬜ Pending |`
  - `| ITA63 | K8: the keyboard record replay waits while an OpenRGB activation drives a laptop
    (type 19) device and runs at the first idle tick after it; beside a non-laptop activation it
    runs as before | crates/lights/tests/kbd_tests.rs (test_ita63_*) | ⬜ Pending |`
  - ITA50's row is not changed (its "two saving steps per activation" is what R6-1 enforces).
- `AI/DECISIONS.md`: the C11 posture is **not changed**, it is enforced on a path that broke it.
  Add an amendment line under ADR 2026-12-12 "Intruder Alarm Lights Through OpenRGB in the New
  soos-lights Crate", after the Part 3b amendment:
  *Amendment of 2026-12-13 (Part 6, bounded runtime-record retry, GitHub #743; spec
  `AI/architect_spec_intruder_alarm.md` Part 6; matrix ITA62, ITA63; walkthrough 419)*: the idle
  replays of a `soos-lights` process (startup, the 5 s retry of a kept record, the base copy)
  never repeat a saving restore that was sent and did not verify; they only re-read the device,
  with the 5 s → 300 s back-off, until it shows its snapshot, the record's hour ends, a new
  activation restores it, or the process restarts (a bounded per-process memory keyed by the
  identity hash, 64 ids, fail-safe when full). Non-saving restores and saving restores that
  failed before any write keep the 5 s retry. The keyboard record replay waits while an OpenRGB
  activation drives a laptop device (K8).
  Add one sentence to ADR 2026-12-13 "UPower Keyboard Backlight Fallback of soos-lights in the
  New soos-kbd-backlight Crate": *Amended 2026-12-13 by Part 6 (R6-2): the keyboard record replay
  waits while an OpenRGB activation drives a laptop device.*
- Walkthrough: **`AI/walkthroughs/419_lights_bounded_restore_retry.md`**. The next free number on
  `origin/main` is 418 (417 is the last); a parallel branch may take 418, so this branch uses 419
  to avoid a clash.

### 6.9 Invariants, bounds, exit check

- C11 (amended by 3b) now holds on every path: activation (base-off + restore, unchanged), idle
  replays (at most one attempt per saving entry and process). C13 unchanged (one retry inside an
  attempt). C26a/C26b unchanged (the record keeps unresolved entries; a kept record is carried).
  C17 unchanged (no write before the record).
- Bounds: `SavingGuard` ≤ 64 ids of 64 bytes; held passes ≤ ~17 per hour, read-only; no new
  thread, connection or file. No `unwrap`/`expect`, no `unsafe` (the crate keeps
  `#![forbid(unsafe_code)]`), no new log content beyond fixed text + index.
- No latency budget impact (not on the auth path); the alarm start is unchanged.
- Exit check: every requirement of the task maps to R6-1 (rule, definitions §6.1), §6.2 (types),
  §6.3 (back-off, max age), §6.4 (logs), §6.5 (K8 decision), §6.6 (tests), §6.7 (no migration),
  §6.8 (docs, ITA62/ITA63, ADR amendment, walkthrough 419).
- Owner questions: none blocking. Defaults taken (reversible, stated for the record): the memory
  is not persisted across processes (a persisted counter would need a new state file and its
  owner checks); the read-only checks continue for the record's hour rather than stopping at once.

### 6.10 Revision 1 (Part 6): resolution of the plan evaluation of 2026-12-13

| Finding | Resolution | Where |
|---|---|---|
| F1 (MAJOR) the copy drops a spent entry | `recover_base_copy` checks `guard.is_spent` before `in_base_off_state` and keeps a spent entry with no write whatever the device shows; the §6.1 guarantee now states that after a reboot the next process replays the copy (the runtime record is on tmpfs), and the logout-without-reboot path is the R-7-style residual; test R6-T15 rewritten to pin it | §6.1, §6.2 `recover_base_copy`, R6-T15, Docs R-9 |
| F2 (MAJOR) R6-T15 fixture | R6-T15 serves the Legion alarmed in `Direct` (counts: 2 either way, the red assertion is the kept copy entry); the shared-memory case moved to new R6-T16 with `legion_black()` and `close_on_update_mode` (1 `UPDATEMODE` with the memory, 2 without) | §6.6 |
| F3 an attempt starts at a first `Ok` send | Attempt = first `conn.send(&mode_packet)` returned `Ok`; a failed first send stays `Failed`; new R6-T17 | §6.1, §6.2, §6.6 |
| F4 R6-2 evaluation point | `openrgb_laptop` computed at the replay check after both branches | §6.5 |
| F5 what the device shows | Stated in §6.4 and Docs R-9; the walkthrough repeats it | §6.4, §6.8 |
| F6 mode-only verification | Known limit recorded, no code change | §6.1, Docs R-9 |
| F7 line citations | `restore_device` 358-432, `recover_base_copy` 766-846 (drop branch 805-808), K8 check 1621, `auto_saves` `driver.rs:93`; the walkthrough cites these | §6.0-§6.5 |
| F8-F10 (INFO) | No change; F10: the branch merged second rebases `AI/plan_evaluator_report.md` and `AI/VERIFICATION_MATRIX.md` | — |

Test migrations: still none (R6-T16 and R6-T17 are additions; R6-T17 may add a test-support knob to
`tests/common/fake_server.rs`, which changes no existing assertion).

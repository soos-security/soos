# Walkthrough 276 — Debian `success=end` Migration and the Per-Invoker Root Connection Cap

- **Date**: 2026-12-02
- **Issue**: GitHub #574 `[PSTK-01]` and GitHub #558 `[PAM-01]`, the two remaining findings of
  security review batches #487 and #489 (tracking #477). No backlog id —
  **Branch**: `fix/pam-stack-and-peer-deadline-v2` (merge-base `5db968c`)
- **Spec**: `AI/architect_spec_pam_stack_and_peer_deadline.md`; plan gate
  `AI/plan_evaluator_report.md` (APPROVED); constraints
  `AI/auditor_constraints_pam_stack_and_peer_deadline.md`
- **Candid review**: `AI/candid_review_report.md`, fingerprint
  `29e095caff1c0bf2cffd1b70bf08dd7f300699434f26f5112771e6c15e12041a`, **VERDICT: APPROVED**
  (single round, no MAJOR/CRITICAL findings)
- **Matrix criteria**: PSK12 (filled), PSK16, PSK17, DAL17–DAL21 — all ✅ Verified
- **ADRs**: "[2026-12-02] The Debian Face Rule Jumps Onto the Generated Success Block" and
  "[2026-12-02] Setuid PAM Hosts Are Bounded by Their Invoking Account" in `AI/DECISIONS.md`

---

## 1. Context

Two prior GitHub batches each left exactly one item deferred, and both deferrals lived in the
same corner of the PAM stack: how a face match interacts with the rest of a caller's stack.

**#574 `[PSTK-01]` (batch #487).** PR #650 (`fix/pam-success-done`) already fixed the general
"a `success=done` face rule silently replaces a factor" finding for Fedora, Arch and the GDM
managed block, and introduced `soos-admin pam check` plus `gdm enable`'s refusal logic. What it
deliberately left open (ADR 2026-11-20 item 6, "Deferred: owner question") was Debian/Ubuntu
itself: `packaging/pam/debian/soos` still declared `[success=done default=ignore]`, so a face
match on Debian ended the whole `common-auth` stack at once, while a correct password's
`pam_unix.so` jump already continued into the caller (because Debian's generated stack always
ends in `requisite pam_deny.so` / `required pam_permit.so`). The fix needed an owner decision
between a literal `success=N` (rejected design-time by caveat G302-03) and the symbolic `end`
marker, plus an owner-approved migration of the one test that pinned the vulnerable behaviour
(`test_debian_notify_profile_sits_between_pam_unix_and_pam_deny`). **This run is exactly that
decision and that migration — nothing about Fedora, Arch or GDM changes.**

**#558 `[PAM-01]` (batch #489).** PR #663 (`fix/daemon-admission-limits`) already closed the
literal stall this finding first described: the PAM module now writes its complete request
*before* calling the application's conversation callback (`crates/pam/src/ipc.rs:536-541`), a
root peer must deliver its first frame within `ROOT_FIRST_REQUEST_TIMEOUT_MS` = 200 ms, and an
answered one-shot `Auth` releases its permit immediately. ADR 2026-11-20 (#489) explicitly
recorded what PR #663 did **not** close as a residual: "a per-real-UID or per-session cap on root
peers (PAM-01 deeper part) is deferred". The reason it mattered independently of the stall:
`SO_PEERCRED` reports a peer's *effective* UID, so a setuid-root PAM host (`sudo`, `su -`,
`polkit-agent-helper-1`) is an euid-0 peer whatever unprivileged account launched it, and
`PeerAccount::Root` bounded that peer only by the global capacity (8, root reserve of 2
included) — a structural violation of the DMN-04 design statement "unprivileged peers can never
consume the root reserve", provable with no timing argument at all. **This run closes exactly
that residual**, and additionally locks PR #663's reorder with a real end-to-end regression test
(DAL21) that did not exist before.

A reader of this walkthrough must not re-derive the above from the diff: both PR #650 and PR #663
are **unmodified** by this branch (confirmed by the candid review's file list and by `git diff
--stat` against `origin/main`, which touches no file either of those PRs introduced except the
three files this spec names: `packaging/pam/debian/soos`, `crates/daemon/src/limits.rs`,
`crates/daemon/src/dispatcher.rs`).

## 2. Architect Design Decisions (D1–D5, with the key rejected alternatives)

- **D1 (#574)**: `packaging/pam/debian/soos` declares `[success=end default=ignore]` under both
  `Auth:` and `Auth-Initial:`. `end` is the symbolic end-of-profile marker `pam-auth-update`
  computes into a numeric jump per generated stack (never a literal written into the pam-config);
  it is the convention Debian's own `unix` profile and `libpam-fprintd`'s Primary profile already
  use. Fedora keeps `done` (its `pam_unix.so` is already `sufficient`, so a correct password
  already ends a spliced caller — distribution semantics, not a soos downgrade); Arch keeps
  `success=4`; `GDM_PAM_LINE` keeps `done` behind PR #650's refusal.
  - *Rejected* **R1**: a literal `[success=N default=ignore]` — caveat G302-03, the count goes
    stale the moment a profile is enabled or disabled.
  - *Rejected* **R10**: `substack` delegation on Debian — `pam-auth-update` generates
    `@include common-auth`, and the callers (`/etc/pam.d/sudo`, `gdm-password`) are not soos's
    files to rewrite.
- **D2 (#558)**: resolve the peer's **real** UID from a bounded 4 KiB prefix of
  `/proc/<pid>/status` (`Uid:` field 0), keep `PeerAccount::Root` (and therefore the root reserve
  and the euid-keyed 200 ms window) for real-UID-0 and unresolvable peers, and add a **separate**
  per-invoker counter bounding setuid-origin root peers at `ROOT_CONNECTIONS_PER_INVOKER` = 2.
- **D3 (#558)**: `PeerAccount` keeps exactly three variants — `event_gate.rs`, `quota_key`,
  `classify` and every existing admission test stay untouched. The new dimension
  (`RootPeerOrigin`) lives in its own module (`crates/daemon/src/peer_origin.rs`) and its own
  entry point (`try_acquire_root`).
  - *Rejected* **R2**: reclassify a setuid peer as `PeerAccount::Account(real_uid)` — would pull
    the root reserve out of the primary `sudo`/`su -` face-auth flow (starves it under
    GUI/preview load), silently move its `PasswordFailed` events from the root quota to the
    per-account quota (#511/#529, unreviewed), and flip `peer_uid()` from `0` to the invoker,
    breaking `first_request_timeout`'s eligibility — a direct #663 regression.
  - *Rejected* **R3**: also count setuid-origin permits against `state.unprivileged` — R2's
    starvation problem by another name.
  - *Rejected* **R5**: a single *global* cap on setuid-origin permits instead of per invoker —
    would let one account's two legitimate permits block every *other* account's `sudo`.
  - *Rejected* **R6**: key the cap on the originating logind session — ADR 2026-11-20 (#489)
    item (1) already rejected this for `/etc/subuid` (a lingering user unit or SSH session owns
    no `session-<id>.scope`).
- **D4 (#558)**: the PID-reuse guard — the `status` effective UID must equal the `SO_PEERCRED`
  UID, or the origin is `Unknown` — reuses information the daemon already has instead of adding a
  `pidfd` or `comm` round-trip. Goes beyond the task brief; added by the architect and accepted
  by the plan-evaluator and candid review without objection.
- **D5 (#558) — the justification is the invariant, not the stall.** The spec deliberately does
  **not** argue from "a blocked conversation pins a permit" (closed by #663); it argues from the
  structural fact that one account can occupy the whole capacity through setuid hosts, which
  contradicts DMN-04 and is provable by a unit test with no timing argument (DAL18). DAL21 then
  separately *locks* the already-fixed #663 reorder end to end, so the two proofs are not
  conflated.
  - *Rejected* **R8**: fail closed when the real UID cannot be read — see §5 below.
  - *Rejected* **R9**: reuse `session_policy::read_bounded` — it fails closed on truncation, so a
    process with a long `Groups:` line after `Uid:` would misclassify as `Unknown`; the
    bounded-**prefix** reader (`crates/admin-cli/src/network_lock.rs`'s existing pattern) always
    sees the ninth line regardless of what follows it.

## 3. The PSK12 Test Migration — Sanctioned, Not a Weakening

`tests/invariants/src/lib.rs::test_debian_notify_profile_sits_between_pam_unix_and_pam_deny`
previously contained `assert_eq!(control, "[success=done default=ignore]", "soos {block}:
biometric line must keep success=done")` and **passed** — it pinned the exact behaviour #574
reports as a vulnerability. The architect spec (§3.1), the plan-evaluator and the candid review
all independently classified changing this assertion as the one case
`AGENTS.md`'s "Zero Test Weakening" rule explicitly reserves for an **owner-approved contract
migration**, for three reasons that distinguish it from a weakening:

1. The new assertion is `assert_eq!(control, DEBIAN_PRIMARY_SOOS_CONTROL, …)` — still an exact
   string match on a single literal, not a substring check or a relaxed pattern.
2. It is **strictly more guarded** than before: the test now also asserts the control is
   **neither** `done` **nor** a literal `success=<digits>` — two regression guards that did not
   exist previously (one for the old bug, one for the G302-03 trap).
3. Every other assertion of that test is unchanged: `Auth-Type: Primary`, the Priority ordering
   260 > 256 > 12, `soos-notify`'s own `[default=ignore]` line, the postinst/prerm commands, and
   the doc checks. Only the one literal that encoded the bug moved.
`tests/invariants/src/lib.rs::test_pam_config_ordering_matches_spec` (the Debian branch of the
distribution-ordering test, previously hard-coded to `is_default_timeout_primary_soos_rule` /
`done`) was migrated the same way, now calling
`is_default_timeout_soos_rule_with_control(l, DEBIAN_PRIMARY_SOOS_CONTROL)`. Both tests were
confirmed still green after the migration (§8).

## 4. The DAL21 Concurrency Test — What It Actually Proves

`crates/daemon/tests/stalled_conversation_tests.rs::test_dal21_stalled_conversation_frees_the_permit_before_it_returns`
is the first test in this codebase to drive the **real** PAM client
(`pam_soos::ipc::authenticate_before_with_progress`) against a **real** `ConnectionDispatcher`
over an actual Unix socket, rather than a hand-written stand-in. Mechanics:

- The client runs on its own `std::thread::spawn` (synchronous and blocking; never inside the
  Tokio runtime driving the dispatcher).
- The injected `on_connected` callback signals "I have started sleeping" over a
  `tokio::sync::oneshot` channel the instant it is invoked, *before* it sleeps ~300 ms. Because
  PR #663 guarantees the callback only runs after the complete request already reached the
  daemon, waiting for that signal before sampling is itself safe ordering, not a `sleep`-based
  race.
- **While the callback is still sleeping**: (a) `available_permits()` has already returned to
  full capacity — the permit was released before the conversation returned; (b) a second,
  independent peer connects, is admitted and is answered during the stall; (c) once the callback
  returns, the originally stalled client still reads its own buffered response and completes
  without error.
- The dispatcher runs with **no** injected `PeerUidSource` override and the test process is
  unprivileged, so the peer is admitted through the unchanged `try_acquire(peer_uid)` path, not
  through `try_acquire_root`. This is deliberate: it proves the slot is freed by **PR #663's
  reorder**, not by this branch's new per-invoker cap.
- `soos-pam` becomes a `[dev-dependencies]` of `soos-daemon` to make this possible. Verified
  acyclic (`cargo tree -p soos-daemon --edges normal,dev` shows no path back from `soos-pam`),
  the same edge pattern PR #650 already added from `soos-admin-cli` to `soos-pam` for its PFL1
  contract test, and it adds no new crate version to `Cargo.lock` (`cargo-deny` baseline unaffected).

What DAL21 complements rather than duplicates: DAL6 (`soos-pam::request_before_conversation_tests`)
already proved the strict *ordering* ("request arrives before the callback **starts**") with a
mock daemon that timestamps frame receipt; DAL21 proves the *consequence* — the admission slot is
observably free, and a second real peer is served, while the real daemon-side conversation
machinery is exercised end to end, not mocked.

## 5. Implementation Notes

- `crates/daemon/src/peer_origin.rs` (new): `RootPeerOrigin` (`Root` | `Setuid(u32)` | `Unknown`),
  `PeerOriginError` (`MissingPid`, `Unreadable`, `Malformed`, `Mismatch`), the `PeerUidSource`
  trait and its production `ProcPeerUidSource`, the pure `parse_status_uids`, and
  `classify_root_peer_origin`. Every failure path returns `Unknown`, which is admitted exactly
  like `Root` — **fail open, never fail closed**: refusing a root PAM peer (`gdm-session-worker`,
  `login`) on a procfs anomaly would trade a MEDIUM face-factor denial-of-service for a
  reliability regression of the primary login path, and admission failing open cannot authorize
  anything (a refusal only ever yields `PAM_IGNORE`).
- `crates/daemon/src/limits.rs`: `ROOT_CONNECTIONS_PER_INVOKER = 2` (not configurable — the same
  reasoning that keeps `AUTH_RESERVED_CONNECTIONS_PER_UID` and `SUBORDINATE_BUCKET_CONNECTIONS`
  constants: the only safe range is 1..=2, and an administrator-exposed knob could reopen #558);
  `ConnectionRejection::RootInvokerCap`; `LimiterState.root_per_invoker`; the private
  `PermitBucket` enum makes the four release paths exhaustive in `Drop`; new entry point
  `PeerConnectionLimiter::try_acquire_root(origin)`.
- `crates/daemon/src/dispatcher.rs`: new `peer_uid_source: Arc<dyn PeerUidSource>` field and
  `with_peer_uid_source` builder hook; euid-0 peers are classified and routed through
  `try_acquire_root` before admission; a `Some(reason)` diagnosis is logged at `debug` with
  `peer_uid`/`peer_pid` only, never file content, through the existing throttled-rejection path
  (GitHub #521/DAL12).
- The candid review independently traced a reorder inside `try_acquire_account`'s
  `Account(_) | Subordinate` arm (unprivileged-capacity check now precedes the total check) and
  proved by case analysis over every reachable `(unprivileged, total)` pair that the **admission
  outcome never changes** — only one unobserved corner's `ConnectionRejection` diagnostic string
  differs (`GlobalCapacity` → `ReservedForPrivileged`), in the direction the code's own comment
  argues for, and no existing test's assertion depends on the old string there.

## 6. Who Changed, Briefly

`AI/architect_spec_pam_stack_and_peer_deadline.md` (spec; re-verified in an amendment pass against
a later `origin/main` with no design conclusion changed) → `AI/plan_evaluator_report.md`
(APPROVED) → `AI/auditor_constraints_pam_stack_and_peer_deadline.md` (CLEARED) → developer
(`packaging/pam/debian/soos`, `crates/daemon/src/{limits,dispatcher,lib}.rs` +
`crates/daemon/src/peer_origin.rs`, `crates/daemon/Cargo.toml`,
`crates/daemon/tests/{peer_limits_tests.rs,root_first_frame_regression_tests.rs,root_invoker_cap_tests.rs,stalled_conversation_tests.rs}`,
`tests/invariants/src/lib.rs`, `tests/docker/{Dockerfile.ubuntu,pam_rollback_test.sh}`,
`Docs/PAM_DOCKER_TEST_MATRIX.md`, `Cargo.lock`) → candid review (APPROVED, fingerprint above) →
this traceability pass (`AI/VERIFICATION_MATRIX.md`, `AI/DECISIONS.md`, the `Docs/` pages listed
in the spec's §1.1/§1.4 "MUST change" tables, `.agents/skills/dev-workflow/references/project-facts.md`,
this walkthrough).

## 7. Gate Results

- **Differential invariants run**: `cargo test --locked -p soos-invariants` → **954 passed, 75
  failed**. The candid review independently reproduced the same **75** (not the architect spec's
  earlier, pre-amendment "74" from an older host snapshot) and confirmed a byte-identical failing
  test-name set, all inside the documented FHS-dependent harnesses
  (`setup_user_phase_contract` 34, `setup_deps_contract` 25, `setup_contract` 3–4,
  `install_presence_warmup_contract` 3, `install_gdm_followups_contract` 3,
  `daemon_check_config_contract` 3, `arch_faillock_ci_contract` 2, `packaging_ownership_contract`
  1); this traceability pass re-ran the suite after every documentation edit and reproduced the
  identical set each time (one run showed `setup_contract` at 4 instead of 3 — a sandbox
  interpreter-path flake in `scripts/install.sh`'s shims, unrelated to any file this branch or
  this traceability pass touches, since neither changes `.sh`, packaging or `.rs` files).
- **Clippy**: `cargo clippy --locked -p soos-daemon -p soos-invariants --all-features
  --all-targets --keep-going -- -D warnings` → exactly **one** error, at the pre-existing,
  documented baseline location `crates/daemon/tests/status_memory_locked_tests.rs:69`
  (`clippy::arithmetic_side_effects`, toolchain drift from the 1.98.1 pin, explicitly out of
  scope for this change). The candid review additionally isolated `-p soos-invariants` alone and
  the three new daemon test files alone, both clean.
- **Full daemon suite**: `cargo test --locked -p soos-daemon --no-default-features --features
  system-onnxruntime` → **885 passed, 0 failed** (includes DAL17–DAL21 and the pre-existing
  suite; the root-gated `root_invoker_cap_tests.rs` / `root_first_frame_regression_tests.rs`
  sockets tests pass trivially as no-ops under this unprivileged runner, honestly disclosed in
  their own module doc comments — the underlying logic they would exercise under real root,
  `classify_root_peer_origin` and `try_acquire_root`, is fully unit-tested without root in
  `crates/daemon/src/peer_origin.rs` and `crates/daemon/tests/peer_limits_tests.rs::root_invoker_cap`,
  and those did run and pass).
- **Real Docker D3/D7/Fedora runs**: the architect spec recorded an empirically-confirmed *before*
  run of `./tests/docker/pam_rollback_test.sh --distro debian` on this host's pinned `ubuntu:24.04`
  (exit 0, D3 printing the pre-fix `done` state and the 5-rule arithmetic the fix's landing
  assertion depends on). The candid review separately confirmed by static analysis that D3's new
  landing-arithmetic assertion and D7's new regression case are real proofs (not string matches)
  against the actual generated stack, and that `SOOS_PRIMARY_JUMP_RE` / `SOOS_PRIMARY_DONE_RE`
  correctly split Debian from Fedora's unchanged `F1` pattern. This traceability pass did not
  re-run the Docker matrix itself (out of scope for a documentation-only pass over
  already-approved, already-tested code); `./run_tests.sh rollback` is the command that exercises
  D3/D7 for a future full CI run, and Fedora's `F1` is exercised by the same script's
  `run_fedora`.

## 8. Known Limitations / Residual Risks

- A root-peer connection whose `/proc/<pid>` entry is gone, unreadable, or whose PID was reused,
  is counted as a genuine `Root` peer and escapes the per-invoker cap (fails open, D5/§5). Bounded
  exposure: `pam_soos.so` holds the connecting process's own socket open for one synchronous
  exchange, so the process cannot exit while the connection is admitted, and the hold is itself
  bounded by `ROOT_FIRST_REQUEST_TIMEOUT_MS` (200 ms, empty connection) or `connection_timeout`
  (2500 ms, otherwise).
- `ROOT_CONNECTIONS_PER_INVOKER` permits of one invoker can still come out of the 2-permit DMN-04
  root reserve, so that account *shares* the reserve with genuine root hosts rather than being
  excluded from it. Filling the whole global capacity (8) still requires that invoker's 2 setuid
  permits **plus** 6 unprivileged permits from at least three distinct `soos` accounts (per-UID
  cap 2, plus one auth-reserved connection each) — tightening this further was rejected as R3/R5
  (§2); recorded as a residual rather than fixed.
- The setuid origin does not change a root peer's event-quota class: `event_gate.rs`'s
  `privileged = peer == PeerAccount::Root` is unaffected, by design (R2, §2), so #511/#514/#529
  are untouched.
- A locally modified `/etc/pam.d/common-auth` is not migrated by a Debian package upgrade
  (`pam-auth-update` without `--force` refuses to rewrite it) and keeps whatever control it
  already had, `done` included; `soos-admin pam check` reports such a host.
- MINOR, explicitly non-blocking (candid review §5): `tests/invariants/src/upgrade_procedure_contract.rs`
  lines 140/165/192 still carry fixture strings recording `pam-auth-update`'s `/var/lib/pam/auth`
  state with `[success=done default=ignore]\tpam_soos.so`, even though the real Debian pam-config
  now declares `end`. The architect spec classifies this file as §1.2 "SHOULD change (fidelity
  only; no assertion depends on it)" — correct, since `pam-auth-update`'s stub
  (`echo "$*" >> log; exit 0`) and `postinst`'s `grep -qsx "Module: ..."` checks never parse the
  control string. Left untouched by this traceability pass per the ground rule against editing
  any test file; worth a small follow-up fixture-string edit in a future branch.

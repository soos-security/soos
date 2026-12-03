# Plan Evaluation Report

- **Date**: 2026-12-02
- **Issue**: GitHub #574 `[PSTK-01]` (parent #487) and #558 `[PAM-01]` (parent #489); Part of #477
- **Branch**: `fix/pam-stack-and-peer-deadline-v2`
- **Base commit**: `5db968c`
- **Spec evaluated**: `AI/architect_spec_pam_stack_and_peer_deadline.md` (1118 lines after the
  2026-12-02 amendment pass re-verifying every anchor against `5db968c`)

## 1. Coverage Matrix

| Acceptance line / TDD test | Spec element | Status |
|---|---|---|
| #574 Recommendation: "Better fix for Debian: use `[success=end default=ignore]`" | §2.1–2.3, D1, PSK12 | Mapped |
| #574 Regression test (Docker, `@include common-auth` + stand-in 2FA must fail) | §3.2 D7, PSK16 | Mapped |
| #574 Recommendation "document face is an alternative to the password, not to the caller's rules" | §1.1 Docs rows, PSK17 | Mapped |
| #574 fix-design caveat G302-03 (no literal `success=N`, bracketed/`-auth`/later-include parsing) | §2.2, R1, §3.1 guards | Mapped |
| #558 Recommendation "cap concurrent root-peer connections per real UID of the peer process" | §4.1–4.3, DAL17–DAL19 | Mapped |
| #558 hard requirement "MUST NOT alter `first_request_timeout` for root peers" (task brief) | D5, DAL20 | Mapped |
| #558 regression test, "injected slow conversation callback proves the slot is free while it stalls" (task brief gap) | §4.6, DAL21 | Mapped |
| #663's write-before-conversation reorder | explicitly marked already-fixed, §0.2, D5 — not re-touched | Mapped (exclusion, correctly scoped) |
| #650's `gdm_tail_skips` / `pam check` | explicitly marked already-fixed, §0.1, §1.3 — `gdm.rs`/Fedora excluded | Mapped (exclusion, correctly scoped) |
| AGENTS.md "no error path returns PAM_SUCCESS" | §4.5 fail-open-on-admission argument; §899 hard invariants table | Mapped |
| Crate-granularity / dependency-direction rule (AGENTS.md) | §4.6 acyclicity proof for the `soos-pam` dev-dep | Mapped |

No unmapped acceptance line found in either finding's issue body or the task brief.

## 2. Facts Verified Against Code (re-checked at `5db968c`, not trusted from the spec's prose)

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| `packaging/pam/debian/soos` Auth/Auth-Initial control | `packaging/pam/debian/soos:6,8` | `[success=done default=ignore]\tpam_soos.so` both blocks | Match |
| `ipc.rs` writes request before `on_connected()` | `crates/pam/src/ipc.rs:535-540` | `write_all_before_deadline(...)` then `drop(encoded)` then `on_connected()` | Match (confirms #663 closed) |
| `ROOT_FIRST_REQUEST_TIMEOUT_MS` | `crates/daemon/src/limits.rs:70` | `200` | Match |
| `DEFAULT_RESERVED_ROOT_CONNECTIONS` | `crates/daemon/src/limits.rs:31` | `2` | Match |
| `max_concurrent_connections` default | `crates/daemon/src/config.rs:155` | `8` | Match |
| `DEFAULT_MAX_CONNECTIONS_PER_UID` (cited to justify `ROOT_CONNECTIONS_PER_INVOKER = 2`) | `crates/daemon/src/limits.rs:28` | `2` | Match |
| `AUTH_RESERVED_CONNECTIONS_PER_UID` / `SUBORDINATE_BUCKET_CONNECTIONS` (precedent constants) | `crates/daemon/src/limits.rs:54,77` | `1`, `1` | Match |
| `PeerAccount::Root` carries no quota key in `try_acquire_account` | `crates/daemon/src/limits.rs:~331` | `PeerAccount::Root => None` | Match |
| admission branch routing euid-0 peers | `crates/daemon/src/dispatcher.rs:593-602` (spec originally cited `:578-586`, drifted ~15 lines by unrelated earlier edits; corrected in the amendment pass) | `account == PeerAccount::Subordinate` branch vs. `try_acquire`/`try_acquire_auth_reserve` fallback for everyone else | Match after correction |
| first-frame timeout applied only to `requests_processed == 0` | `crates/daemon/src/dispatcher.rs:660-663` (spec corrected from `:645-650`) | exact `if requests_processed == 0 { first_request_timeout(...) } else { None }` | Match after correction |
| permit released on `one_shot` | `crates/daemon/src/dispatcher.rs:715` / `:818` (spec corrected from `:700`/`:803`) | `if output.one_shot \|\| admission == AdmissionClass::AuthReserve { … break }`; `let one_shot = req.kind == RequestKind::Auth;` | Match after correction |
| `pam_check.rs` already classifies numeric `success=N` as `Act::Jump(n)` | `crates/admin-cli/src/pam_check.rs:~281` (`"done" | "die" => Act::Terminate`, `digits => Act::Jump`) | confirmed | Match |
| `PSK12` matrix row pre-exists as "Pending (owner decision)", not a passing criterion | `AI/VERIFICATION_MATRIX.md:3192` | confirmed verbatim | Match |
| `AI/DECISIONS.md` item (6) explicitly defers the `done`→`end` migration as an "owner question" | `AI/DECISIONS.md:167` | confirmed verbatim, including the rejected-alternatives list the spec's R1/R10 restate | Match |
| `AI/DECISIONS.md` batch-12 residual explicitly defers "a per-real-UID or per-session cap on root peers (PAM-01 deeper part)" | `AI/DECISIONS.md:175` | confirmed verbatim | Match |
| `admin-cli` already has a `soos-pam` dev-dependency precedent (cited to justify the daemon doing the same for DAL21) | `crates/admin-cli/Cargo.toml:31,34` | `[dev-dependencies]` / `soos-pam = { workspace = true }` | Match |
| `crates/daemon/Cargo.toml` does **not** yet have this dev-dependency | `crates/daemon/Cargo.toml:46` (`[dev-dependencies]` section exists, no `soos-pam` entry) | confirmed — this is new work for the developer, correctly scoped as such | Match |

Two stale anchors found during this evaluation beyond the three the architect had already
corrected in the amendment pass (`with_preview_peer_source`, `classify_preview_peer`): none —
the remaining dispatcher.rs citations (`:1676`, `:1882-1895` precedent) were independently
re-checked and are accurate at `5db968c`.

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Failure scenario: a reclassification of setuid root peers as unprivileged `Account(uid)` would
  move `sudo`/`su -` face authentication out from under the root reserve and into the 6-slot
  unprivileged pool, letting ordinary GUI/preview/lock-screen traffic starve privilege escalation.
  The spec's R2/R3 explicitly reject this and keep `PeerAccount`'s three variants untouched,
  adding the new dimension as a separate `RootPeerOrigin` + `try_acquire_root` entry point.
- Result: **PASS**.

### Pillar 2 — PAM deadline & concurrency
- Failure scenario: if the new `/proc/<pid>/status` read for root-peer classification ran inside
  `pam_soos.so` instead of the daemon, it would add unbounded I/O inside the PAM deadline budget
  on the unprivileged side. The spec places `classify_root_peer_origin` entirely in
  `crates/daemon` (Tokio side, synchronous but bounded to 4 KiB), and explicitly states
  `crates/pam/**` gets **no change at all** for #558 (§1.4 consumers list). `MAX_PROC_STATUS_BYTES`
  = 4096 is a hard bound reusing the audited pattern of `network_lock.rs`.
- Result: **PASS**.

### Pillar 3 — Panic safety & fail-closed
- Failure scenario: a `/proc/<pid>/status` that disappears mid-read, or a kernel format change,
  must not panic and must not silently authorize. The spec's §4.5 fail-safe table routes every
  I/O/parse failure to `RootPeerOrigin::Unknown`, which is bounded by the **existing** uncapped
  `Root` admission path (never `Allow`/`PAM_SUCCESS` — admission failure only ever yields
  `PAM_IGNORE` downstream). `parse_status_uids` is specified as pure and panic-free on arbitrary
  bytes (DAL17). For #574, an unanalysable PAM stack in `pam_check`/`gdm enable` already fails
  closed (pre-existing #650 behavior, untouched).
- Result: **PASS**, with one residual explicitly recorded (§4.5 residual 1: an attacker who can
  force their own setuid child's `/proc` entry to look like PID-reuse `Mismatch` escapes the
  per-invoker cap by falling into the uncapped `Unknown`→`Root` bucket). This is a known,
  documented residual, not a silent gap — acceptable for a MEDIUM finding whose root fix (#663)
  already removed the timing-based exploit.

### Pillar 4 — Dependencies
- Failure scenario: a dev-dependency from `soos-daemon` onto `soos-pam` could close a build cycle
  if `soos-pam` (even transitively, even dev-only) depended back on `soos-daemon`. The spec proves
  acyclicity by listing `soos-pam`'s full dependency set (§4.6) and names the exact precedent
  (`admin-cli`'s existing identical edge for PFL1). All four of `soos-pam`'s dependencies are
  already workspace-pinned versions in `Cargo.lock`, so `cargo-deny` gets no new crate version.
- Result: **PASS**.

### Pillar 5 — Data confidentiality
- Not directly touched by either finding: no passwords, embeddings or frames flow through
  `peer_origin.rs` or the Debian packaging change. `/proc/<pid>/status` contains no secret beyond
  UIDs, which the daemon already handles via `SO_PEERCRED`.
- Result: **PASS** (not applicable beyond the existing bar).

### Pillar 6 — Test integrity
- Failure scenario considered: is the `tests/invariants/src/lib.rs:3489-3493` change (`assert_eq!`
  literal changes from `"[success=done default=ignore]"` to `"[success=end default=ignore]"`) a
  forbidden weakening under AGENTS.md's Zero Test Weakening policy?
  **Analysis**: No. The policy targets modifying a test "to make it pass with broken or
  incomplete production code" — i.e., loosening an assertion to paper over a bug. Here the
  opposite happens: the *old* literal encoded the vulnerable behavior as a passing assertion
  (`PSK12` was never a satisfied acceptance criterion — the matrix row at `:3192` has carried
  "⬜ Pending (owner decision on the contract migration)" since batch 10, and `AI/DECISIONS.md:167`
  item (6) independently records this exact migration as deferred pending this task). The new
  assertion is an equally strict `assert_eq!` on a different, security-correct literal, plus two
  new regression guards (must-not-be-`done`, must-not-be-literal-`success=N`) that lock out
  regressing to either the old bug or the G302-03 trap. No other assertion in that test function
  (Auth-Type, Priority ordering, `soos-notify` control/module line, postinst/prerm checks) is
  touched. This matches the precedent already accepted in PR #650's own candid review (PSK10b/
  PSK13-15 added new assertions without loosening old ones) and is explicitly the scenario
  `AI/VERIFICATION_MATRIX.md` reserved `PSK12` for.
- Second scenario: would the proposed DAL21 test actually fail against a plausible wrong
  implementation — e.g., if a regression reintroduced "connect, callback, then write" (the
  pre-#663 bug)? Yes: `available_permits()` would still read below full capacity while the
  injected callback sleeps, because the daemon would not yet have received the `Auth` frame and
  the connection would still be open and counted. The test is powered to fail on exactly that
  regression, which is its stated purpose (a regression lock on #663, not a fresh timing test).
  Would DAL18 fail against a wrong implementation that counted every root peer under one shared
  bucket (R5) instead of per-invoker? Yes: `Setuid(1001)` would incorrectly be blocked by
  `Setuid(1000)`'s permits, which DAL18 explicitly asserts must *not* happen.
- Result: **PASS**.

## 4. Findings

- **[MINOR]** The spec leaves the developer two equally-acceptable internal representations for
  `PeerConnectionPermit` (`PermitBucket` enum vs. `key: Option<u32>` + `invoker: Option<u32>`,
  §4.2). This is a reasonable implementation freedom, not an ambiguity in behavior — no change
  required, but the developer should pick one and the auditor should confirm `Drop` covers every
  variant exhaustively (a `match` with no wildcard arm, to fail to compile rather than silently
  skip a decrement if a bucket is ever added later).
- **[MINOR]** §4.5 residual 1 (PID-reuse/Mismatch escape from the per-invoker cap into the
  uncapped `Unknown` bucket) is correctly recorded as a residual rather than fixed, but the
  developer-facing test contract (DAL18) should include at least one explicit assertion that
  `Mismatch` really does classify as `Unknown` (not silently falling through to some other
  variant) so the residual's boundary stays test-locked even though the residual itself is
  accepted. The spec's DAL18 row already lists this case — confirmed present, no action needed
  beyond flagging it as the test that must not be dropped during implementation.
- No CRITICAL or MAJOR finding.

## 5. Verdict

VALIDATION_VERDICT: APPROVED

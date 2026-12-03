# Architect Spec — GitHub #574 `[PSTK-01]` and #558 `[PAM-01]`: the two remaining PAM findings of review batches #487 and #489

Branch: `fix/pam-stack-and-peer-deadline-v2`, based on `origin/main` = `37e1ddf` originally,
re-verified against `origin/main` = `5db968c` (Amendment pass, 2026-12-02). The 19 intervening
commits (TPM2 key sealing, camera re-resolution fail-safe, cargo env pinning, `CLAUDE.md`,
NixOS flake/module docs) touch none of the files this spec changes or cites. Every file:line
anchor below was re-grepped against `5db968c`; `packaging/pam/debian/soos`, `crates/daemon/src/limits.rs`,
`crates/pam/src/ipc.rs`, `crates/admin-cli/src/pam_check.rs`, `AI/VERIFICATION_MATRIX.md` PSK12
and the `AI/DECISIONS.md` items cited are byte-for-byte as described; a handful of
`crates/daemon/src/dispatcher.rs` line numbers had drifted by ~15 lines (unrelated additions
earlier in the file) and were corrected in place (`:578-586`→`:593-602`, `:645-650`→`:660-663`,
`:700`→`:715`, `:803`→`:818`, `with_preview_peer_source` `:439`→`:454`, `classify_preview_peer`
`:1829-1845`→`:1882-1895`); no design conclusion changed. The §4.6 DAL21 end-to-end harness
(real `pam_soos::ipc::authenticate_before_with_progress` against a real `ConnectionDispatcher`,
injected ~300 ms slow `on_connected`, asserting `available_permits()` is back at full capacity
*while the callback still sleeps*) was already fully specified with concrete assertions and
mechanics in the salvaged draft — it closes the "injected slow conversation callback" gap flagged
for this run and required no further drafting.
Phase 1 deliverable. No tests, no implementation.

Issues read for this spec: `gh issue view 574`, `558`, `487`, `489`.
Merged work verified by reading the code, not the PR bodies: PR #650 (`fix/pam-success-done`)
and PR #663 (`fix/daemon-admission-limits`).

---

## 0. Scope decision per finding (verified against the merged code)

### 0.1 #574 `[PSTK-01]` — REAL remaining change (packaging + contract migration + docs)

The deferred part is confirmed present in the tree:

| Claim | Evidence |
|---|---|
| The packaged Debian pam-config still ends the caller's stack | `packaging/pam/debian/soos:7` and `:9` — `	[success=done default=ignore]	pam_soos.so` under `Auth:` and `Auth-Initial:` |
| `pam-auth-update` lands `done` verbatim, and rewrites `end` into a numeric jump | `tests/invariants/src/upgrade_procedure_contract.rs:140`, `:167`, `:192` record Debian's own `unix` profile as `Module: unix\n[success=end default=ignore]\tpam_unix.so nullok`, and `Docs/DISTRIBUTION_DEPLOYMENT.md:449-452` records the generated result as `auth [success=2 default=ignore] pam_unix.so nullok try_first_pass`. `end` → `2` is the rewrite this fix relies on |
| The password path on Debian continues into the caller, the face path does not | same generated listing: `pam_unix.so` jumps onto `auth required pam_permit.so` (rule 5 of 5), `pam_soos.so` returns to the application |
| The deferral is recorded, not fixed | `AI/DECISIONS.md:166` item (6): "**Deferred (owner question)**: the Debian pam-config control `[success=end default=ignore]` … need an owner-approved contract migration" |
| The matrix already pre-specifies the deliverable | `AI/VERIFICATION_MATRIX.md:3192` — `| PSK12 | Debian pam-config [success=end default=ignore] and a Docker matrix case (stub second factor after @include common-auth) | Deferred: needs an owner-approved migration of test_debian_notify_profile_sits_between_pam_unix_and_pam_deny | ⬜ Pending (owner decision on the contract migration) |` |
| The blocking assertion is exactly one line | `tests/invariants/src/lib.rs:3489-3493`, inside `test_debian_notify_profile_sits_between_pam_unix_and_pam_deny`: `assert_eq!(control, "[success=done default=ignore]", "soos {block}: biometric line must keep success=done");` — currently **passing**, and it pins the vulnerable behaviour |

Verdict: **real change**. The owner question PSK12 is answered by this task, so the contract
migration is in scope and `PSK12` flips from `⬜ Pending` to `✅ Verified`.

### 0.2 #558 `[PAM-01]` — PARTIALLY fixed; the missing per-originating-account cap is the ONLY remaining gap

PR #663's deliverables are present and correct:

| #663 item | Evidence (verified) |
|---|---|
| Request written before the conversation | `crates/pam/src/ipc.rs:536` `write_all_before_deadline(&mut stream, &encoded, deadline)?;` then `:538-540` comment + `on_connected();`. The nonce, the encode and the write all precede the callback |
| 200 ms root first-frame window | `crates/daemon/src/limits.rs:70` `pub const ROOT_FIRST_REQUEST_TIMEOUT_MS: u64 = 200;`; `:82-93` `first_request_timeout(peer_uid, admission)` returns it for `AdmissionClass::Regular if peer_uid == 0` |
| Applied to the first frame only | `crates/daemon/src/dispatcher.rs:660-663` — `if requests_processed == 0 { first_request_timeout(peer.uid, admission) } else { None }` |
| The permit is released as soon as the exchange ends | `crates/daemon/src/dispatcher.rs:818` `let one_shot = req.kind == RequestKind::Auth;` and `:715` `if output.one_shot || admission == AdmissionClass::AuthReserve { … break }`, after which `permit` is dropped |
| Account-keyed limits for `/etc/subuid` | `crates/daemon/src/limits.rs:95-138` `PeerAccount` / `classify` / `quota_key` |

**Therefore the spec does NOT claim that a blocked conversation still pins a permit.** It no
longer can: the request is written before the conversation runs, an empty root connection is
closed after 200 ms, and an answered `Auth` releases its permit immediately. The original
2500 ms stall is closed.

What remains is **exactly one thing**: there is no per-originating-account cap on root peers,
so one unprivileged account's setuid-root PAM hosts can still occupy the whole global capacity
for the duration of their (entirely legitimate-looking) requests, root reserve included.

| Claim | Evidence |
|---|---|
| Every euid-0 peer is one single account | `crates/daemon/src/limits.rs:112-119` `PeerAccount::classify`: `if peer_uid == 0 { Self::Root }` — neither the `/etc/subuid` ranges nor the invoker is consulted |
| A root permit carries no per-account key | `crates/daemon/src/limits.rs:325-330` `try_acquire_account`: `let key = match account { PeerAccount::Root => None, … }`. With `key == None` the permit never touches `state.unprivileged`, `state.per_uid` or `state.reserved_per_uid` |
| The only bound on root peers is the global capacity | `crates/daemon/src/limits.rs:326-328` `if state.total >= shared.capacity { return Err(ConnectionRejection::GlobalCapacity); }`, and nothing else for `Root` |
| The dispatcher takes that path for every euid-0 peer | `crates/daemon/src/dispatcher.rs:593-602` — for `account != PeerAccount::Subordinate` it calls `self.connection_limiter.try_acquire(peer.uid)`, i.e. `PeerAccount::of_uid(0) == Root` |
| Capacity is 8, root reserve 2 | `crates/daemon/src/config.rs:155` `max_concurrent_connections: 8`; `crates/daemon/src/limits.rs:31` `DEFAULT_RESERVED_ROOT_CONNECTIONS: usize = 2` |
| A setuid host *is* an euid-0 peer whose real UID is the unprivileged invoker | `crates/daemon/src/peercred.rs:26-40` returns `ucred.uid()`, the **effective** UID, as `PeerCredentials.uid`; `sudo`, `su -` and (on Debian) `polkit-agent-helper-1` are setuid-root, so euid 0 and real UID = invoker |
| The deferral is recorded | `AI/DECISIONS.md:174` **Residuals**: "a per-real-UID or per-session cap on root peers (PAM-01 deeper part) **is deferred**, since a stalled root connection now needs a `SIGSTOP` between `connect` and `write` and is closed after 200 ms" |

So the residual is a **structural invariant violation**, provable by a unit test with no timing
argument whatsoever: the DMN-04 design statement "unprivileged peers can never consume the root
reserve" (`crates/daemon/tests/peer_limits_tests.rs:7-9`) is bypassed, because one unprivileged
account can hold up to 8 root permits — the 2 reserved ones included — through setuid hosts, and
every other peer is then refused `ConnectionRejection::GlobalCapacity` and falls back to the
password.

Verdict: **real change**, narrower than the original finding, precisely scoped to the
per-originating-account cap. The task brief's analysis is confirmed, with the one correction
that the spec must not rest on the stall (§5.1, D5).

---

## 1. Scope & blast radius

### 1.1 #574 — files that MUST change

| File | Why |
|---|---|
| `packaging/pam/debian/soos` (lines 7, 9) | the change itself: `[success=done default=ignore]` → `[success=end default=ignore]` under `Auth:` and `Auth-Initial:` |
| `tests/invariants/src/lib.rs` ~`2908` | `PRIMARY_SOOS_CONTROL` is shared by the Debian, Fedora and GDM assertions; Debian now needs its own control constant (§3.1) |
| `tests/invariants/src/lib.rs` ~`1205-1212` | the Debian branch of the distribution-ordering test calls `is_default_timeout_primary_soos_rule`, which hard-codes `done` |
| `tests/invariants/src/lib.rs:3489-3493` | **the mandated contract migration**: `test_debian_notify_profile_sits_between_pam_unix_and_pam_deny` asserts `control == "[success=done default=ignore]"`. See §3.1 for why this is a migration, not a weakening |
| `tests/docker/pam_rollback_test.sh:283` | `SOOS_PRIMARY_RE` is **shared** by `run_debian` (D3, `/etc/pam.d/common-auth`, line 355) and `run_fedora` (F1, `/etc/pam.d/system-auth`, line 462). The Debian half must accept a numeric jump; the Fedora half must keep `done`. Targeted runner: `./run_tests.sh rollback` |
| `tests/docker/Dockerfile.ubuntu:59` | the hand-written fixture that models the generated Debian `common-auth` for the Docker matrix (T1, T11) |
| `Dockerfile:107` (and the comment at `:85`) | the root CI image writes the same `common-auth` fixture |
| `Docs/PAM_DOCKER_TEST_MATRIX.md:25` | documents that Debian fixture verbatim |
| `Docs/DISTRIBUTION_DEPLOYMENT.md` `:25`, `:38`, `:43-56`, `:440-452` | the universal-ordering snippet, the Arch-exception sentence, the §2 PSTK-01 per-distribution prose and the §3.2 prose + generated listing all state that the Debian face rule ends the stack |
| `Docs/PACKAGING_AND_PROVISIONING.md:220` | the universal-ordering snippet |
| `Docs/PAM_MODULE.md:114` | the universal-ordering snippet |
| `AI/ARCHITECTURE.md` `:159`, `:179` | `:159` the §5 ordering snippet; `:179` states verbatim "Debian/Ubuntu, Fedora/RHEL and GDM keep `success=done`." |
| `AI/DECISIONS.md` | new ADR A, and ADR 2026-11-20 (#487) item (6) marked answered (§7.2) |
| `AI/VERIFICATION_MATRIX.md` | PSK12 → Verified; PSK16, PSK17 added (§6) |
| `.agents/skills/dev-workflow/references/project-facts.md` | add a Debian pam-config control row next to the existing `GDM_PAM_LINE` row (`:75`), which stays `done` |

### 1.2 #574 — files that SHOULD change (fidelity only; no assertion depends on them)

| File | Why it is not load-bearing |
|---|---|
| `tests/invariants/src/upgrade_procedure_contract.rs:167`, `:192` | the `("auth", "Module: soos\n[success=done default=ignore]\tpam_soos.so…")` strings are fixtures of `/var/lib/pam/auth`. The `pam-auth-update` stub at `:103-107` is a trivial recorder (`echo "$*" >> log; exit 0`) that never interprets controls, and `packaging/debian/postinst:63-68` only runs `grep -qsx "Module: ${soos_profile}"` and `grep -qsx "${soos_profile}"` on `seen` — the **control is never parsed**. Updating the strings keeps the repo's recorded Debian state truthful; no stub needs to learn `end` |

### 1.3 #574 — files that MUST NOT change, with the reason

| File | Reason |
|---|---|
| `packaging/pam/fedora/soos/system-auth:9`, `password-auth:8` | Verifier correction, both lenses: in the same profile `pam_unix.so` is `sufficient` = `[success=done new_authtok_reqd=done default=ignore]`, so a **correct password already ends** a caller that splices `system-auth` with `include`. `done` adds no new skip there; that is distribution semantics, not a soos downgrade. authselect's `with-pam-u2f-2fa` rule sits **before** `pam_soos.so` (`system-auth:8` before `:9`), so `done` enforces it. Fedora `gdm-password` and `su` use `auth substack`, which confines `done` |
| `tests/invariants/src/lib.rs:3061-3094` (`test_fedora_authselect_profile_preserves_faillock_ordering`) | Fedora-only; `is_default_timeout_primary_soos_rule` must keep resolving to `done` for it |
| `tests/docker/authselect_profile_test.sh:130` (+ `:18`, `:240`) | Fedora-only `SOOS_PRIMARY_RE`; must keep `\[success=done default=ignore\]` |
| `tests/distro/fedora_rhel_test.sh:284`, `:337`, `:348` | Fedora |
| `packaging/pam/arch/system-auth`, `.snippet`, `tests/distro/arch_linux_test.sh:281` | already a jump, `[success=4 default=ignore]` (ADR 2026-10-02, #318). `tests/invariants/src/arch_faillock_ci_contract.rs:55-101` pins it and must stay green |
| `crates/admin-cli/src/gdm.rs` `GDM_PAM_LINE` (keeps `done`) | #650 already refuses to insert the block when the password path still runs an enforcing auth rule after the anchor (`gdm_tail_skips`), so the skip cannot be introduced. A literal `success=N` there is exactly fix-design caveat **G302-03** (the block is written into an admin-editable, DM-managed file whose rule count is not stable, and `pam-auth-update`/authselect may rewrite around it), and a `substack` form would change the delegation semantics pinned by ADR 2026-10-05 and the contract `test_gdm_pam_line_includes_timeout_ms_2500`. Out of scope for #574's remainder |
| `crates/admin-cli/src/pam_check.rs`, `pam_stack.rs` | already correct for the new form: `pam_check.rs:281` classifies `[success=<digits> …]` as `Act::Jump(n)` and `:623` follows it, so after the change `pam check` reports **nothing** for a stock Debian service — the intended end state. `end` never appears in `/etc/pam.d` (only in `/usr/share/pam-configs`, which `pam check` does not read); a hand-copied `end` falls to `Act::Unknown`, the existing fail-closed path |
| `scripts/uninstall.sh` | its numeric-jump guard (`:739-745`, `grep -Eq "${PAM_JUMP_RE}" "${pam_file}"`) is **file-wide**, and the generated Debian `common-auth` already contains `[success=2 …] pam_unix.so` today, so the guard already trips and its behaviour is unchanged. Debian rollback goes through `pam-auth-update --package --remove` plus the snapshot, never through line editing of the soos control |
| `packaging/debian/postinst`, `prerm` | control-agnostic (§1.2) |
| `tests/distro/debian_ubuntu_test.sh:277` | a hand-written **standalone** harness service `/etc/pam.d/test-soos-debian` (no `@include`, no caller after it). `done` carries no post-include skip there, and a literal `success=N` would be the G302-03 trap in a file nobody regenerates |
| `tests/docker/test_suite.sh:531`, `:660`; `Dockerfile:96`; `tests/docker/Dockerfile.ubuntu:50`, `Dockerfile.fedora:65`,`:74`, `Dockerfile.arch:41`,`:58` | standalone single-service harness stacks (`test-soos`, the fault-injection service, the T12 GDM-like service which deliberately models `GDM_PAM_LINE`). None is spliced into a caller; `Dockerfile.arch:58` is a 2-rule synthetic stack with no success block to jump onto |
| `tests/invariants/src/distro_matrix.rs:919-941` | fixtures of `pam_stack_timeout_ms` (reading `timeout_ms=` from an arbitrary stack); control-agnostic |
| `tests/invariants/src/security_docs_contract.rs:525` | asserts no `success=done` **`pam_unix.so`** rule in the docs; unaffected |
| `packaging/pam/fedora/soos/fingerprint-auth:5` | `pam_fprintd.so`, not soos |

### 1.4 #558 — crates, modules and consumers

| File | Change |
|---|---|
| `crates/daemon/src/peer_origin.rs` | **new module**: `RootPeerOrigin`, `PeerOriginError`, `PeerUidSource`, `ProcPeerUidSource`, `parse_status_uids`, `classify_root_peer_origin` |
| `crates/daemon/src/lib.rs` | `pub mod peer_origin;` (after `peercred`), plus `RootPeerOrigin` in the existing `pub use` block |
| `crates/daemon/src/limits.rs` | `ROOT_CONNECTIONS_PER_INVOKER`, `ConnectionRejection::RootInvokerCap`, `LimiterState.root_per_invoker`, the private `PermitBucket`, `PeerConnectionLimiter::try_acquire_root` |
| `crates/daemon/src/dispatcher.rs` | new field `peer_uid_source: Arc<dyn PeerUidSource>`, builder hook `with_peer_uid_source`, and the admission branch at `:578-586` routes euid-0 peers through `try_acquire_root` |
| `crates/daemon/Cargo.toml` | `[dev-dependencies] soos-pam = { workspace = true }` for the DAL21 end-to-end test (§4.6). Dev-only, acyclic, adds no new crate version to the lockfile |
| `crates/daemon/tests/stalled_conversation_tests.rs` | **new test file** (DAL21): the real PAM client against a real dispatcher with an injected slow `on_connected` callback (§4.6) |
| `Docs/IPC_PROTOCOL.md` §11 (`:332-351`) | document the per-invoker root cap, the `RootInvokerCap` reason, the fail-safe and the bound |
| `Docs/DAEMON.md:163` (and the request table) | the root reserve is unchanged; add the per-invoker cap as a non-configurable constant |
| `AI/ARCHITECTURE.md` §4 / DMN-04 wording | the root reserve is now reachable only by `Root`/`Unknown` origins and by at most `ROOT_CONNECTIONS_PER_INVOKER` permits per setuid invoker |
| `AI/DECISIONS.md` | new ADR B; the ADR 2026-11-20 (#489) residual marked closed (§7.2) |
| `AI/VERIFICATION_MATRIX.md` | DAL17–DAL21 |
| `.agents/skills/dev-workflow/references/project-facts.md` | add `ROOT_CONNECTIONS_PER_INVOKER` to the constants table |

Consumers checked and deliberately **not** changed (grep of `PeerAccount`, `try_acquire`,
`first_request_timeout`, `peer_uid()`, `.class()` over `crates/` and `tests/`):

* `crates/daemon/src/event_gate.rs:144-156` — takes `PeerAccount` and tests
  `peer == PeerAccount::Root`. `PeerAccount` gains **no variant**, so the event-quota behaviour
  of root peers (#511, #514, #529) is untouched (rejected alternative R2).
* `crates/daemon/tests/peer_limits_tests.rs:318-376` (`test_limiter_reserves_permits_for_root_peers`,
  `test_limiter_root_is_not_subject_to_the_per_uid_cap`), `:796-960` (`test_rsh_*`),
  `crates/daemon/tests/admission_limits_tests.rs:38-96`, `crates/daemon/tests/event_gate_tests.rs`
  — all drive `try_acquire(0)` / `try_acquire_account(PeerAccount::Root)` / `PeerAccount::classify`,
  whose semantics are **unchanged** (uncapped root). They must stay green untouched; that is an
  acceptance criterion (DAL18).
* `crates/daemon/src/subordinate_ids.rs`, `preview_peer.rs`, `session_policy.rs` — unchanged.
* `crates/pam/**` — **no change at all** for either finding.

---

## 2. #574 — the packaging change

### 2.1 The change

`packaging/pam/debian/soos`, both module blocks:

```
Auth:
	[success=end default=ignore]	pam_soos.so
Auth-Initial:
	[success=end default=ignore]	pam_soos.so
```

Everything else in the file (`Name:`, `Default: no`, `Priority: 260`, `Conflicts:`,
`Auth-Type: Primary`) is unchanged. `packaging/pam/debian/soos-notify` is unchanged
(`[default=ignore]`, Priority 12, asserted at `tests/invariants/src/lib.rs:3459-3468`).

### 2.2 Why `end`, and why it respects caveat G302-03

`end` is a **symbolic** marker: `pam-auth-update` computes the jump itself, per generated stack,
from the set of profiles actually enabled. No literal `success=N` is written anywhere, which is
exactly what G302-03 requires ("a literal `success=N` jump miscounts under authselect and
pam-auth-update"). It is the convention Debian's own `unix` profile uses
(`[success=end default=ignore]`, recorded at
`tests/invariants/src/upgrade_procedure_contract.rs:140`) and the one `libpam-fprintd` uses for a
Primary biometric profile.

### 2.3 Predicted generated stacks (the arithmetic the contracts must assert)

`success=N` means "skip the next N rules". With both profiles enabled the generated
`/etc/pam.d/common-auth` has five auth rules and the success block is rule 5:

| # | rule | from |
|---|---|---|
| 1 | `auth  [success=3 default=ignore]  pam_soos.so` | `soos` (Priority 260), `end` → 3 |
| 2 | `auth  [success=2 default=ignore]  pam_unix.so nullok try_first_pass` | `unix` (256), `end` → 2 |
| 3 | `auth  [default=ignore]            pam_soos.so event=password-failed timeout_ms=20` | `soos-notify` (12) |
| 4 | `auth  requisite                   pam_deny.so` | pam-auth-update |
| 5 | `auth  required                    pam_permit.so` | pam-auth-update |

Face match: `1 + 3 + 1 = 5` → lands on `pam_permit.so`. Correct password: `2 + 2 + 1 = 5` → the
same rule. **The two paths now land on the same rule**, which is the whole point: the caller's
rules after `@include common-auth` run on both.

With `soos-notify` disabled the soos jump becomes `2` (`1 + 2 + 1 = 4`); with `soos` as the only
Primary profile it becomes `1`. The contracts must therefore assert the *landing*, never a
literal `N` (§3.2).

**Empirically confirmed on this host.** `./tests/docker/pam_rollback_test.sh --distro debian`
passes today (exit 0) in the pinned `ubuntu:24.04`, and its D3 step prints the pre-fix state:

```
[INFO]  D3: generated /etc/pam.d/common-auth:
        auth	[success=done default=ignore]	pam_soos.so 
        auth	[success=2 default=ignore]	pam_unix.so nullok try_first_pass
[OK]    D3: soos(1) < unix(2, success=2 -> permit) < hook(3) < deny(4) < permit(5)
```

That is the "before" evidence for #574: five auth rules with `pam_permit.so` at index 5, the
password path already landing on it (`2 + 2 + 1 = 5`), the face path ending the stack. It matches
the table above exactly, so the predicted post-fix soos control is `[success=3 default=ignore]`
(rule 1 skips `pam_unix`(2), the notify hook(3) and `pam_deny`(4), landing on
`required pam_permit.so`(5)). The arithmetic is confirmed — and the contract must still *compute*
the landing rather than hard-code `3`, because the digit changes with the enabled profile set.

### 2.4 Behaviour consequences that must be documented

1. **The finding is closed.** An administrator's `auth required pam_u2f.so` /
   `pam_google_authenticator.so` / `pam_oath.so` placed after `@include common-auth` now runs on
   a face match exactly as it runs after a correct password. Face becomes an alternative to the
   *password*, never to the caller's extra rules.
2. **`soos-admin pam check` goes quiet on Debian.** `pam_check.rs:281`/`:623` treat a numeric
   `success` as `Act::Jump(n)`, so the scenario-A run no longer skips the caller's tail and no
   `ServiceFinding` is produced for a stock Debian service. The subcommand stays — it still
   covers Fedora `sufficient`, hand-written `done`/`sufficient` rules and the GDM managed block.
3. **New, intended, behaviour change: `pam-auth-update` "Additional" blocks now run after a face
   match.** They are emitted after `pam_permit.so`; with `done` a face match skipped them, with
   the jump landing on `pam_permit.so` execution continues into them. In practice they are
   `optional` (`pam_cap.so`, `pam_mount.so`, `pam_ecryptfs.so`, `pam_gnome_keyring.so`) and
   cannot deny a login; they simply get their chance, as after a password. An administrator who
   declares a `required` Additional profile now has it enforced on the face path too, which is
   the correct direction (stricter, never laxer). Docs §3.2 must say this.
4. **`pam_soos.so event=password-failed` is still skipped on a face match** (the jump passes over
   rule 3) and still reached on a wrong password (rule 2 fails, falls through to rule 3, before
   `pam_deny.so` at rule 4). The ONB-03 / #161 contract is therefore preserved in substance; only
   the asserted soos control changes.

### 2.5 Sentinel / edge semantics

* `Default: no` is unchanged: the profiles stay opt-in and `postinst` enables them explicitly
  (`packaging/debian/postinst:76`). A plain `pam-auth-update --package` run by another package
  still leaves `common-auth` byte-identical (Docker case D6).
* A **locally modified** `common-auth`: `pam-auth-update` without `--force` refuses to rewrite it
  and exits 0; the postinst's existing warning path (`:78-82`) is unchanged. Such a host keeps
  whatever control it already has — the documentation must say that an upgrade does not migrate a
  hand-edited stack, and that `soos-admin pam check` reports it.
* **Upgrade from a `done` host**: `pam-auth-update --package --enable soos soos-notify`
  regenerates `common-auth` from the new profile, so the control migrates on the first upgrade of
  an unmodified stack. No migration code is needed.

---

## 3. #574 — contract migration (what the tester writes; no test code here)

### 3.1 `tests/invariants/src/lib.rs` — a MIGRATION, not a weakening

The assertion at `tests/invariants/src/lib.rs:3489-3493` currently **passes** and pins the
vulnerable behaviour: `"soos {block}: biometric line must keep success=done"`. Keeping it green
is exactly what blocks the fix. Changing it is therefore a **mandated contract migration** of a
test whose expected value encodes the bug — the case the workflow allows and which PSK12 was
reserved for. It is *not* a relaxation: the new assertion is at least as strict (an exact
`assert_eq!` on a different literal) and gains two extra guards. The auditor and the candid
reviewer must check that:

* the test still exists, still runs, and still `assert_eq!`s an exact control string;
* the new string is `[success=end default=ignore]`;
* two guards are added: the control must **not** be `done` (regression guard for the old bug) and
  must **not** be a literal `success=<digits>` (regression guard for the G302-03 trap);
* no other assertion of that test is removed or loosened (Auth-Type Primary, the Priority
  ordering 260 > 256 > 12, the `soos-notify` `[default=ignore]` control and module line, the
  postinst/prerm commands, the doc checks and the `tests/docker/test_suite.sh` needles all stay).

Helper split in the same file:

```rust
/// Control of the primary soos rule in the Debian/Ubuntu `pam-auth-update` profile
/// (GitHub #574 PSTK-01): `end` is the symbolic marker pam-auth-update rewrites into a
/// numeric jump onto the generated success block (`pam_permit.so`), the convention of
/// Debian's own `unix` profile and of libpam-fprintd. No literal `success=N` is written
/// (fix-design caveat G302-03).
const DEBIAN_PRIMARY_SOOS_CONTROL: &str = "[success=end default=ignore]";

/// Control of the primary soos rule on Fedora and in the GDM managed block. Fedora keeps
/// `done` because its stock `pam_unix.so` is `sufficient`, so the password path already
/// ends a caller that splices `system-auth` (verifier correction on GitHub #574).
const PRIMARY_SOOS_CONTROL: &str = "[success=done default=ignore]";

/// Arch: unchanged (GitHub #318, ADR 2026-10-02).
const ARCH_PRIMARY_SOOS_CONTROL: &str = "[success=4 default=ignore]";
```

* `is_default_timeout_primary_soos_rule` keeps `PRIMARY_SOOS_CONTROL`, so the Fedora and GDM
  callers at `:1240`, `:3071`, `:3092` are untouched.
* The Debian branch at `:1205-1212` switches to
  `is_default_timeout_soos_rule_with_control(l, DEBIAN_PRIMARY_SOOS_CONTROL)`.

### 3.2 `tests/docker/pam_rollback_test.sh` (runner `./run_tests.sh rollback`)

* Split `SOOS_PRIMARY_RE` (`:283`) into two, because it is shared across distributions:
  * `SOOS_PRIMARY_JUMP_RE='\[success=[0-9]+ default=ignore\][[:space:]]+pam_soos\.so([[:space:]]+timeout_ms=1000)?[[:space:]]*$'`
    — used by `run_debian` (D3, `:355`), because `pam-auth-update` emits a numeric jump;
  * `SOOS_PRIMARY_DONE_RE`, the current `done` pattern — used by `run_fedora` (F1, `:462`).
  `soos_primary_auth_index_of` takes the regex as a parameter.
* **D3 gains the landing assertion for the soos rule**, mirroring the existing `pam_unix`
  arithmetic at `:367-372`: read the soos line's `success=N`, compute `soos_index + N + 1`, and
  assert it equals the index of `pam_permit.so` — i.e. the soos jump skips `pam_unix.so`, the
  `soos-notify` hook and `pam_deny.so` and lands on the trailing `required pam_permit.so`. That
  is the proof that `end` was rewritten into a continuing jump.
* **New case D7** (next free id; D0–D6 exist) — the regression test the issue names:
  1. copy the generated `common-auth` to `/etc/pam.d/common-auth-2fa`, replacing the
     `pam_soos.so` module of the primary rule by `pam_permit.so` while keeping its control
     verbatim (a stand-in for a module that returns `PAM_SUCCESS`; no custom stub needed, and
     `pam_exec` is already used by D4);
  2. write `/etc/pam.d/soos-2fa` = `@include common-auth-2fa` followed by
     `auth required pam_exec.so quiet /bin/false` (the stand-in second factor);
  3. assert `pamtester soos-2fa "${TEST_USER}" authenticate` **fails**.
  With `done` this authenticates (the bug); with the jump the stack continues into the caller's
  `required` rule and fails. The case must also assert that the unmodified password path still
  succeeds, so a trivially broken fixture cannot pass.

### 3.3 Fixtures

* `tests/docker/Dockerfile.ubuntu:57-63` and `Dockerfile:105-111`: the 4-rule `common-auth`
  fixture becomes `auth [success=2 default=ignore] pam_soos.so timeout_ms=250` /
  `auth [success=1 default=ignore] pam_unix.so nullok` / `auth requisite pam_deny.so` /
  `auth required pam_permit.so` (both jumps land on rule 4). T1 and T11 outcomes are unchanged:
  the face path now runs `pam_permit.so required`, which returns success, so PAM_SUCCESS with
  zero prompts still holds.
* `Docs/PAM_DOCKER_TEST_MATRIX.md:25` mirrors the new fixture.
* `tests/invariants/src/upgrade_procedure_contract.rs:167`, `:192`: fixture strings updated for
  fidelity (§1.2).

---

## 4. #558 — types, constants and signatures

### 4.1 New module `crates/daemon/src/peer_origin.rs`

Pattern deliberately copied from three audited precedents already in this workspace:
`crates/daemon/src/preview_peer.rs` (pure classifier + `thiserror` error, I/O injected through a
trait), `crates/daemon/src/session_policy.rs:36-37`, `:433-447`, `:451-480` (injectable
`proc_root`, `DEFAULT_PROC_ROOT`, bounded read), and
`crates/admin-cli/src/network_lock.rs:69-71`, `:180-199`, `:610-635` (the bounded-prefix
`/proc/<pid>/status` `Uid:` reader that already exists for exactly this file).

```rust
//! Real UID of a root PAM peer (security review 2026-11-10, finding `PAM-01`, GitHub #558).
//!
//! `SO_PEERCRED` reports the **effective** UID, so every setuid-root PAM host (`sudo`,
//! `su -`, `polkit-agent-helper-1`) is an euid-0 peer whatever account launched it. The
//! real UID of the connecting process distinguishes a genuine root host from a setuid one,
//! so [`crate::limits::PeerConnectionLimiter::try_acquire_root`] can bound how much of the
//! global capacity one unprivileged invoker takes through such hosts.
//!
//! Read-only, byte-bounded, and **fail open to [`RootPeerOrigin::Unknown`]**: a legitimate
//! root PAM host is never refused because its `/proc` entry could not be read (§4.5).
//! No `unsafe`.

use std::path::{Path, PathBuf};

/// Procfs mount point used to resolve a peer PID. Re-exported from
/// [`crate::session_policy::DEFAULT_PROC_ROOT`] so the value lives in exactly one place.
pub use crate::session_policy::DEFAULT_PROC_ROOT;

/// Prefix of `/proc/<pid>/status` examined for the `Uid:` line (the kernel writes it as the
/// ninth line, about 200 bytes in). Only complete lines inside the prefix are parsed, so a
/// long `Groups:` line later in the file is never read and the read stays bounded whatever
/// the process's supplementary groups.
pub const MAX_PROC_STATUS_BYTES: u64 = 4096;

/// Index of the real UID among the four values of the `Uid:` line (real, effective, saved
/// set, filesystem).
pub const STATUS_UID_REAL: usize = 0;
/// Index of the effective UID in the same line.
pub const STATUS_UID_EFFECTIVE: usize = 1;

/// Where a root peer's privileges come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootPeerOrigin {
    /// The peer process's real UID is 0: a genuine root PAM host (`gdm-session-worker`,
    /// `login`, `sshd`, a root shell's `sudo`). Bounded only by the global capacity, as
    /// before this change.
    Root,
    /// A setuid-root host whose real UID is the unprivileged `invoker` (never 0).
    Setuid(u32),
    /// The real UID could not be established. Admitted exactly like [`Self::Root`].
    Unknown,
}

impl RootPeerOrigin {
    /// The invoking account a root permit is counted against; `None` for [`Self::Root`] and
    /// [`Self::Unknown`].
    #[must_use]
    pub const fn invoker(self) -> Option<u32> {
        match self {
            Self::Setuid(uid) => Some(uid),
            Self::Root | Self::Unknown => None,
        }
    }
}

/// Why the real UID of a root peer could not be read. Every variant yields
/// [`RootPeerOrigin::Unknown`]; no variant ever refuses a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PeerOriginError {
    /// The kernel gave no usable peer PID (absent, or `<= 0`: a peer in a PID namespace the
    /// daemon cannot map).
    #[error("peer pid unavailable")]
    MissingPid,
    /// `/proc/<pid>/status` is absent (the host already exited), unreadable, or not
    /// reachable without following a symlink.
    #[error("peer status unreadable")]
    Unreadable,
    /// No complete `Uid:` line inside the bounded prefix, or it does not hold exactly four
    /// ASCII-decimal `u32` values.
    #[error("peer status malformed")]
    Malformed,
    /// The effective UID in `status` differs from the `SO_PEERCRED` UID: the PID was reused
    /// or the process changed credentials, so the file does not describe the connecting
    /// process.
    #[error("peer status effective uid does not match SO_PEERCRED")]
    Mismatch,
}

/// Injectable source of the four UIDs of a peer process (the test seam, as
/// [`crate::session_policy::LogindSource`] is for cgroups).
pub trait PeerUidSource: std::fmt::Debug + Send + Sync {
    /// The four UIDs (real, effective, saved set, filesystem) of `pid`.
    ///
    /// # Errors
    /// Returns [`PeerOriginError`] when they cannot be established.
    fn process_uids(&self, pid: i32) -> Result<[u32; 4], PeerOriginError>;
}

/// Production source: `<proc_root>/<pid>/status`, opened `O_NOFOLLOW | O_CLOEXEC`, at most
/// [`MAX_PROC_STATUS_BYTES`] bytes read, only complete lines parsed.
#[derive(Debug, Clone)]
pub struct ProcPeerUidSource {
    proc_root: PathBuf,
}

impl ProcPeerUidSource {
    /// Source over an explicit procfs root (tests pass a fixture directory).
    #[must_use]
    pub fn with_proc_root(proc_root: PathBuf) -> Self;
}

impl Default for ProcPeerUidSource {
    /// [`DEFAULT_PROC_ROOT`].
    fn default() -> Self;
}

impl PeerUidSource for ProcPeerUidSource {
    fn process_uids(&self, pid: i32) -> Result<[u32; 4], PeerOriginError>;
}

/// The four UIDs of the first complete `Uid:` line of a `/proc/<pid>/status` prefix.
///
/// Pure (no I/O), so the parser is tested without procfs. A value must be ASCII decimal
/// digits only, no sign, and fit `u32`; the line must hold exactly four values.
///
/// # Errors
/// [`PeerOriginError::Malformed`] in every other case.
pub fn parse_status_uids(status: &[u8]) -> Result<[u32; 4], PeerOriginError>;

/// At most `cap` bytes of `path` (`O_NOFOLLOW | O_CLOEXEC`), truncated after the last
/// newline inside them so a line cut by the cap is never parsed (no newline: empty).
/// Mirrors `read_complete_lines` of `crates/admin-cli/src/network_lock.rs:610`.
fn read_complete_lines(path: &Path, cap: u64) -> std::io::Result<Vec<u8>>;

/// Classifies a root peer. `peer_uid` is the `SO_PEERCRED` (effective) UID and must be 0;
/// any other value returns [`RootPeerOrigin::Unknown`] (defensive; the caller gates on 0).
///
/// Never returns an error: every failure becomes [`RootPeerOrigin::Unknown`], which is
/// admitted exactly like [`RootPeerOrigin::Root`]. The reason is returned alongside so the
/// dispatcher can log it at `debug` and a test can assert the diagnosis directly.
#[must_use]
pub fn classify_root_peer_origin(
    peer_uid: u32,
    peer_pid: Option<i32>,
    source: &dyn PeerUidSource,
) -> (RootPeerOrigin, Option<PeerOriginError>);
```

Classification rules, in order:

1. `peer_uid != 0` → `(Unknown, None)` (never reached; the dispatcher only calls this for euid 0).
2. `peer_pid` absent, `0` or negative → `(Unknown, Some(MissingPid))`.
3. `source.process_uids(pid)` fails → `(Unknown, Some(err))`.
4. `uids[STATUS_UID_EFFECTIVE] != peer_uid` → `(Unknown, Some(Mismatch))` (PID-reuse guard).
5. `uids[STATUS_UID_REAL] == 0` → `(Root, None)`.
6. otherwise → `(Setuid(uids[STATUS_UID_REAL]), None)`.

### 4.2 `crates/daemon/src/limits.rs` additions

```rust
/// Concurrent connections one unprivileged invoker may hold through setuid-root PAM hosts
/// (`sudo`, `su -`, `polkit-agent-helper-1`), security review 2026-11-10 `PAM-01`,
/// GitHub #558. `SO_PEERCRED` reports the effective UID, so such a host is an euid-0 peer
/// and was previously bounded only by the global capacity: one local account could hold
/// every permit, the DMN-04 root reserve included, and deny face authentication to everybody.
///
/// Deliberately equal to [`DEFAULT_MAX_CONNECTIONS_PER_UID`]: a setuid host must never give
/// an account more capacity than its own unprivileged account cap. Must be >= 1 so a normal
/// interactive `sudo` or `su -` face authentication always works; 2 leaves room for one
/// concurrent polkit prompt. Not configurable (ADR B, rejected alternative R4).
pub const ROOT_CONNECTIONS_PER_INVOKER: usize = 2;
```

`ConnectionRejection` gains one variant. It is a plain `pub enum` with no
`#[non_exhaustive]`, and the only non-test `match` on it is `dispatcher.rs:579-585`, which has
an `other => other` arm, so no consumer breaks:

```rust
    /// A root peer launched by an unprivileged invoker through a setuid host: that invoker
    /// already holds [`ROOT_CONNECTIONS_PER_INVOKER`] root connections.
    #[error("per-invoker root connection cap reached")]
    RootInvokerCap,
```

`LimiterState` (currently `{ total, unprivileged, per_uid, reserved_per_uid }`,
`crates/daemon/src/limits.rs:253-259`) gains one map, and the permit's bucket becomes explicit:

```rust
#[derive(Debug, Default)]
struct LimiterState {
    total: usize,
    unprivileged: usize,
    per_uid: HashMap<u32, usize>,
    reserved_per_uid: HashMap<u32, usize>,
    /// Regular root permits per **invoking** account (GitHub #558). At most
    /// `capacity / ROOT_CONNECTIONS_PER_INVOKER` live entries, each released on permit drop,
    /// so the map stays bounded by the global capacity like every other table here.
    root_per_invoker: HashMap<u32, usize>,
}

/// Which counters a live permit holds; selects the map `Drop` decrements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PermitBucket {
    /// Root peer with real UID 0 or unknown: the global `total` only.
    RootGlobal,
    /// Root peer launched by a setuid host: `total` + `root_per_invoker[invoker]`.
    RootInvoker(u32),
    /// Unprivileged regular permit: `total` + `unprivileged` + `per_uid[key]`.
    Unprivileged(u32),
    /// Unprivileged auth-reserved permit: `total` + `unprivileged` + `reserved_per_uid[key]`.
    AuthReserve(u32),
}
```

`PeerConnectionPermit`'s private `key: Option<u32>` is replaced by `bucket: PermitBucket`;
`peer_uid: u32` and `class: AdmissionClass` are kept. (An equivalent minimal variant — keeping
`key: Option<u32>` and adding a second `invoker: Option<u32>` field — is acceptable to the
developer; `PermitBucket` is preferred because it makes the four cases exhaustive in `Drop`.)

**Both public accessors keep their exact current values**: `peer_uid()` returns `0` for every
root permit (`PeerAccount::Root.quota_key()`) and `class()` returns `AdmissionClass::Regular`
for `RootGlobal` and `RootInvoker`, so `first_request_timeout(peer.uid, admission)` keeps
yielding `ROOT_FIRST_REQUEST_TIMEOUT_MS` for every root peer and every
`admission == AdmissionClass::AuthReserve` test in the dispatcher is unaffected.

New entry point:

```rust
    /// Admits one regular connection of a root peer (`SO_PEERCRED` euid 0), bounding a
    /// setuid host against its invoking account (GitHub #558).
    ///
    /// Checked in order: the global capacity, then — for [`RootPeerOrigin::Setuid`] only —
    /// `ROOT_CONNECTIONS_PER_INVOKER` for that invoker. [`RootPeerOrigin::Root`] and
    /// [`RootPeerOrigin::Unknown`] behave exactly as `try_acquire_account(PeerAccount::Root)`
    /// did before this change: no per-account key, the reserved root permits reachable,
    /// `state.unprivileged` untouched. Nothing changes on refusal.
    ///
    /// # Errors
    /// [`ConnectionRejection::GlobalCapacity`] or [`ConnectionRejection::RootInvokerCap`].
    pub fn try_acquire_root(
        &self,
        origin: RootPeerOrigin,
    ) -> Result<PeerConnectionPermit, ConnectionRejection>;
```

`try_acquire`, `try_acquire_account`, `try_acquire_auth_reserve`,
`try_acquire_auth_reserve_account`, `in_use`, `available`, `tracked_uids`, `PeerAccount` (still
exactly three variants), `quota_key`, `classify`, `of_uid`, `first_request_timeout` and every
existing `pub const` keep their current signature and semantics. `tracked_uids()` keeps counting
**unprivileged** UIDs only (root invokers are not unprivileged peers and the metric is
documented as such).

### 4.3 `crates/daemon/src/dispatcher.rs`

New field and builder hook, mirroring `with_preview_peer_source` (`:454`):

```rust
    /// Source of `/proc/<pid>/status` used to resolve the real UID of a root peer
    /// (GitHub #558). Default: [`ProcPeerUidSource::default`].
    peer_uid_source: Arc<dyn PeerUidSource>,

    /// Test hook: overrides the source of `/proc/<pid>/status` used to classify root peers
    /// (GitHub #558).
    #[must_use]
    pub fn with_peer_uid_source(mut self, source: Arc<dyn PeerUidSource>) -> Self;
```

`handle_connection` (`:578-586`) becomes, in words:

* `account == PeerAccount::Subordinate` → `try_acquire_account(account)` (unchanged).
* `peer.uid == 0` →
  `let (origin, why) = classify_root_peer_origin(peer.uid, peer.pid, self.peer_uid_source.as_ref());`
  then `self.connection_limiter.try_acquire_root(origin)`. A `Some(why)` is logged at `debug`
  with `peer_uid`, `peer_pid` and the fixed reason string (never any file content), so it is
  diagnosable without adding a client-triggerable `warn` line (GitHub #521 / DAL12).
* otherwise → the existing `try_acquire` / `try_acquire_auth_reserve` pair (unchanged).

The `Err(rejection)` arm is unchanged: it logs through `self.log_rejection` (throttled, #521)
with `reason = %rejection` — `RootInvokerCap` renders as
`"per-invoker root connection cap reached"` — and returns
`DaemonError::ConcurrencyLimitReached`. The stream is closed without reading or answering, so
`pam_soos.so` reads EOF and returns `PAM_IGNORE` (password fallback), never `PAM_SUCCESS`.

`classify_root_peer_origin` is called **synchronously** on the Tokio worker, like
`classify_preview_peer` (`dispatcher.rs:1882-1895`, which reads `/proc/<pid>/cgroup` the same way
on the request path). It is one `openat` plus one bounded read of at most 4 KiB on a
memory-backed filesystem, performed once per connection before admission. It is deliberately
**not** put on the blocking pool: `spawn_blocking` for a 4 KiB procfs read would cost more than
the read itself and would add a second await point before the permit is taken.

### 4.4 Bounds table (every new numeric or collection field)

| Item | Bound | At the bound |
|---|---|---|
| `ROOT_CONNECTIONS_PER_INVOKER` | `2`, compile-time constant, not configurable | the `(N+1)`-th setuid root connection of that invoker is **refused** `RootInvokerCap`; stream closed, nothing read, nothing answered |
| `root_per_invoker` entries | `<= capacity / ROOT_CONNECTIONS_PER_INVOKER` live entries (`<= capacity`) | an entry is removed when its count reaches 0 in `Drop`, exactly as `per_uid` / `reserved_per_uid` already do |
| `root_per_invoker` counter | `usize`, `saturating_add` / `saturating_sub` | saturates; cannot wrap |
| `MAX_PROC_STATUS_BYTES` | `4096` bytes read per root connection | the prefix is truncated after its last newline; `Uid:` is the ninth line (~200 bytes in) so it is always inside. No complete `Uid:` line → `Malformed` → `Unknown` → admitted as `Root` |
| `Uid:` field count | exactly 4 values | fewer or more → `Malformed` |
| `Uid:` value | ASCII decimal, fits `u32` | otherwise `Malformed` |
| `peer_pid` | `> 0` | `None` or `<= 0` → `MissingPid` → `Unknown` |

### 4.5 Fail-safe semantics (explicit)

| Situation | Classification | Admission | Why |
|---|---|---|---|
| `peer.pid` is `None`, `0` or negative | `Unknown` (`MissingPid`) | as `Root` | `SO_PEERCRED` reports pid 0 for a peer in a PID namespace the daemon cannot map; refusing would deny a container-hosted root PAM host |
| `/proc/<pid>` or `/proc/<pid>/status` absent (host already exited) | `Unknown` (`Unreadable`) | as `Root` | the socket closes with the process, so the permit is released on EOF within `ROOT_FIRST_REQUEST_TIMEOUT_MS` anyway |
| `status` unreadable (EACCES, EPERM, ENOTDIR, symlink refused by `O_NOFOLLOW`) | `Unknown` (`Unreadable`) | as `Root` | the daemon runs as root and bypasses `hidepid`, so this is a procfs anomaly, not an attacker channel |
| `status` has no complete `Uid:` line in 4 KiB, or a malformed one | `Unknown` (`Malformed`) | as `Root` | a kernel format change must never break login |
| `status` effective UID != `SO_PEERCRED` UID (PID reused, or credentials changed) | `Unknown` (`Mismatch`) | as `Root` | the file does not describe the connecting process, so its real UID must not key a cap |
| real UID 0 | `Root` | unchanged (uncapped, root reserve reachable) | genuine root host |
| real UID != 0 | `Setuid(uid)` | capped at `ROOT_CONNECTIONS_PER_INVOKER` per `uid`; root reserve still reachable | the finding's case |

**Fail open, not fail closed, and why.** Every unresolvable case keeps the status-quo `Root`
classification. Fail-closed here would mean refusing a root PAM peer — `gdm-session-worker` at
the login screen, `login` on a tty — whenever one procfs read fails, trading a MEDIUM
denial-of-service of the *face factor* for a reliability regression of the *primary login path*.
The general soos rule "no error path authorizes" is untouched: a refusal can only ever yield
`PAM_IGNORE`, so failing open on *admission* cannot authorize anything.

**Residual risks to record in ADR B.**

1. A root-peer connection whose `/proc/<pid>` entry is gone or unreadable, or whose PID was
   reused, is counted as a genuine root peer and escapes the per-invoker cap. To exploit it an
   invoker would need a setuid-root PAM host that keeps the connected socket alive while its own
   `/proc/<pid>` entry disappears. `pam_soos.so` holds the stream in a local variable for one
   synchronous exchange (`crates/pam/src/ipc.rs:518-620`) and closes it before returning, so the
   connecting process cannot exit while the socket is open, and killing the host closes the
   socket and releases the permit. The hold is bounded by `ROOT_FIRST_REQUEST_TIMEOUT_MS`
   (200 ms) for an empty connection and by `connection_timeout` (2500 ms) otherwise.
2. `ROOT_CONNECTIONS_PER_INVOKER` permits of one invoker can still come out of the 2-permit
   DMN-04 root reserve, so one account still *shares* the reserve with genuine root hosts.
   Filling the whole capacity now requires that invoker's 2 setuid permits plus the 6
   unprivileged permits, i.e. at least three distinct `soos` accounts (per-UID cap 2, plus one
   auth reserve each). Tightening this further is rejected alternative R3.
3. The setuid origin does not change a root peer's event-quota class (R2).

### 4.6 The DAL21 end-to-end harness: dependency direction and mechanics

**The `soos-pam` dev-dependency of `soos-daemon` is acyclic. Verified, not assumed.**
`crates/pam/Cargo.toml` `[dependencies]` = `soos-protocol`, `libc`, `pam_bindings`, `zeroize`;
`[dev-dependencies]` = `tempfile`. `crates/protocol/Cargo.toml` `[dependencies]` = `serde`,
`postcard`, `zeroize`. There is no path from `soos-pam` back to `soos-daemon`, directly or
transitively, so the full graph is
`soos-daemon --dev--> soos-pam --> {soos-protocol --> {serde, postcard, zeroize}, libc, pam-bindings, zeroize}`.

Precedent, exactly as the reviewer recalled: PR #650 added the same edge to `soos-admin-cli` for
the PFL1 contract test — `crates/admin-cli/Cargo.toml:31-34`,
`[dev-dependencies]` / `# PSTKC-01 (GitHub #581): pins the gdm flag rule to PamConfig::is_disabled.` /
`soos-pam = { workspace = true }`.

Supply-chain impact: none. `soos-pam` is a workspace path crate and all four of its dependencies
(`soos-protocol` path, `libc`, `pam-bindings` 0.3.0, `zeroize`) are already workspace
dependencies present in `Cargo.lock`, so the edge adds **no new crate version** and
`cargo-deny check` (advisories, bans, licenses, sources) is unaffected — its baseline is already
clean with `soos-pam` in the workspace (§9). `crates/pam` itself gains nothing: no Tokio, no
async, no new dependency enters the PAM crate, so the "never Tokio/async in `crates/pam`"
constraint holds.

`soos-pam` declares `crate-type = ["cdylib", "rlib"]` (`crates/pam/Cargo.toml`, with the comment
"rlib enables integration tests"), so it is linkable from a test target.

Mechanics the tester must respect (these are correctness constraints, not style):

1. **`authenticate_before_with_progress` is synchronous and blocking.** It must run on its own OS
   thread (`std::thread::spawn`) while the Tokio runtime drives the dispatcher; it must not be
   called from inside an async task.
2. **Deadline budget.** The injected callback sleeps ~300 ms *inside* the exchange, so the
   `ExchangeDeadline` must be built with ~2000 ms (within the module's 10..=5000 ms clamp) to
   leave ample budget for the response read after the sleep. A deadline at or below the sleep
   would make the test fail for the wrong reason.
3. **Peer identity in CI.** The test process is unprivileged, so `SO_PEERCRED` reports the test
   user's UID, not 0; the peer is therefore admitted through the unchanged
   `try_acquire(peer_uid)` path and `uid_hint` must equal that UID (`verify_peer_credentials`,
   `crates/daemon/src/peercred.rs:52-56`). The demonstration does not depend on the peer being
   root: `available_permits()` returns to capacity either way. The second, independent peer is a
   second connection from the same UID (allowed: `max_connections_per_uid = 2`), which is why the
   capacity and per-UID cap of the test dispatcher must be chosen to admit it.
4. **Why the slot is observably free.** The dispatcher is built without a pipeline (the
   established pattern of the existing async tests in `crates/daemon/tests/peer_limits_tests.rs`),
   so the `Auth` is answered quickly with `Unavailable`; `one_shot` is true for `Auth`
   (`dispatcher.rs:818`), so `handle_connection` breaks (`:715`) and **drops the permit** while
   the client's own file descriptor is still open inside the sleeping callback. That gap — daemon
   side closed and permit released, client side still mid-call — is precisely the property DAL21
   demonstrates. The response bytes stay readable from the client's receive queue after the
   daemon closes, so step (c) of DAL21 succeeds.
5. **Run with the per-invoker cap in force**, so the released slot cannot be attributed to this
   change's new cap rather than to #663's reorder.
6. **Fallback if the dev-dependency is refused.** If a workspace invariant or a future lint
   rejects the edge, specify instead a byte-faithful client inside `crates/daemon/tests` that
   reproduces the PAM client's exact order — encode the complete framed `Auth` with the same
   `postcard` codec and `u32` big-endian prefix, `write_all` it, *then* stall ~300 ms, then read —
   and record in the spec and the walkthrough **why** the real client could not be used. The real
   client is strongly preferred: a hand-written stand-in can drift from `ipc.rs` and would stop
   locking the regression, which is the whole purpose of DAL21.

### 4.7 Latency budget

The auth path gains one bounded `/proc/<pid>/status` read, for root peers only, once per
connection. The budget arithmetic is unchanged: PAM `timeout_ms` (clamped 10–5000, default 1000)
>= daemon `DECISION_BUDGET_MS` + camera wake + IPC margin. The new read is a single `openat` plus
a `read` of at most 4 KiB on procfs, performed *before* the permit is taken and therefore before
`first_request_timeout` starts (it is armed on the first `read_and_process` call,
`dispatcher.rs:660-663`); it adds tens of microseconds and consumes no part of the 200 ms
first-frame window. `ROOT_FIRST_REQUEST_TIMEOUT_MS` and
`AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS` are unchanged.

---

## 5. Design decisions, with rejected alternatives

### 5.1 Chosen design

**D1 (#574).** `[success=end default=ignore]` in the Debian pam-config; Fedora keeps `done`;
Arch keeps `success=4`; `GDM_PAM_LINE` keeps `done` behind #650's refusal. No literal
`success=N` is written into any generated or admin-editable file.

**D2 (#558).** Resolve the peer process's **real** UID from `/proc/<pid>/status` `Uid:`
(field 0) through a bounded prefix read, keep `PeerAccount::Root` (and therefore the DMN-04 root
reserve and the euid-keyed 200 ms first-frame window) for real-UID-0 and unresolvable peers, and
add a **separate** per-invoker counter `root_per_invoker` bounding setuid-origin root peers at
`ROOT_CONNECTIONS_PER_INVOKER = 2`.

**D3 (#558).** `PeerAccount` keeps exactly three variants, so `event_gate`, `quota_key`,
`classify` and every existing admission test are untouched. The new dimension lives in its own
type (`RootPeerOrigin`) and its own entry point (`try_acquire_root`).

**D4 (#558).** The PID-reuse guard is a cheap consistency check: the `status` effective UID must
equal the `SO_PEERCRED` UID. This reuses information the daemon already has instead of adding a
`pidfd` or a `comm` round-trip.

**D5 (#558) — the justification is the invariant, not the stall.** The spec deliberately does
**not** claim that a blocked PAM conversation still pins a permit; #663 closed that
(`crates/pam/src/ipc.rs:536-540`, `limits.rs:70`, `dispatcher.rs:660-663`, `:715`, `:818`). The
change is justified solely by the structural fact that one unprivileged account can occupy the
whole global capacity, root reserve included, through setuid hosts — which contradicts the DMN-04
design statement and is provable by a unit test with no timing argument. The tester must encode
it that way (DAL18), not as a timing race.

I **agree** with the task brief's preferred design on every point, including its rejection of
outright reclassification (R2). Two places where this spec goes beyond the brief: the `Mismatch`
PID-reuse guard (D4), and D5's reframing of the justification.

### 5.2 Rejected alternatives

**R1 — Replace the Debian `done` by a literal `[success=N default=ignore]`.**
Rejected: fix-design caveat **G302-03**. `pam-auth-update` recomputes the stack whenever a
profile is enabled or disabled, so a literal count written into the pam-config would be wrong as
soon as `soos-notify` or `unix` is disabled, or a third-party Primary profile is added. `end` is
the distribution's own mechanism for exactly this, and Debian's `unix` profile uses it.

**R2 — Reclassify a setuid root peer as `PeerAccount::Account(real_uid)`.**
Rejected (the brief's rejected alternative; I **agree**, and add two further reasons).
(a) It removes the DMN-04 root reserve from the *primary* `sudo` / `su -` face-auth flow and
subjects it to the unprivileged capacity (6 of 8), so a few ordinary accounts' GUI, preview and
lock-screen connections could starve `sudo`.
(b) It would flip `event_gate.rs:156` `privileged = peer == PeerAccount::Root` for setuid hosts,
silently moving their `PasswordFailed` events from the per-service + per-target root quota
(#511, #529) to the per-account quota — an unreviewed behaviour change belonging to a different
finding's fix.
(c) It would change `PeerConnectionPermit::peer_uid()` from `0` to the invoker for those permits,
so `first_request_timeout(peer_uid, …)` would stop returning `ROOT_FIRST_REQUEST_TIMEOUT_MS` for
them — a direct regression of #663.

**R3 — Also count setuid-origin root permits against `state.unprivileged`** (so they can never
touch the root reserve, the literal DMN-04 wording).
Rejected: this is R2's starvation problem by another name. A `sudo` face authentication would be
refused `ReservedForPrivileged` whenever six unprivileged permits are held by GUI or preview
clients, which is precisely the case the root reserve exists for. Recorded as residual 2 instead.

**R4 — Make the cap a `[peer_limits]` configuration key.**
Rejected: it needs config parsing, `validate` rules, docs and tests for a value whose only safe
range is 1..=2, and an administrator who sets it to `max_concurrent_connections` silently reopens
#558. It follows `AUTH_RESERVED_CONNECTIONS_PER_UID` and `SUBORDINATE_BUCKET_CONNECTIONS`, which
are also non-configurable constants.

**R5 — A single global cap on setuid-origin root permits** (instead of per invoker).
Rejected: one account's two legitimate permits would then block *every other* account's `sudo`,
converting a per-account denial into a cross-account one. The finding's own recommendation is per
originating account ("so setuid hosts launched by one user cannot take the whole capacity").

**R6 — Key the cap on the originating logind session** (`/proc/<pid>/cgroup`, DMN-09 machinery).
Rejected for the reason ADR 2026-11-20 (#489) item (1) already recorded when it rejected the same
idea for `/etc/subuid`: "user services with linger and `soos-admin` over SSH own no session". A
`sudo` launched from a lingering user unit or an SSH session has no `session-<id>.scope`, so the
key would collapse into one bucket for all of them. The real UID is always available and is the
option the finding's recommendation names first.

**R7 — Count the unresolvable (`Unknown`) peers in one shared bucket with its own cap**
(as `SUBORDINATE_BUCKET_CONNECTIONS` does).
Rejected: a procfs-wide failure would make *every* root peer `Unknown` at once, and a shared cap
of 1–2 would then deny `gdm-session-worker` and `sudo` simultaneously. Treating `Unknown` as
`Root` keeps the failure mode identical to today's behaviour.

**R8 — Refuse the connection when the real UID cannot be read (fail closed).**
Rejected: see §4.5. A MEDIUM face-factor DoS must not be traded for a reliability regression of
the login path, and admission failing open cannot authorize anything (a refusal only ever yields
`PAM_IGNORE`).

**R9 — Use `crate::session_policy::read_bounded` for `/proc/<pid>/status`.**
Rejected: that helper treats *reaching* the bound as an error ("fail closed on truncation",
`session_policy.rs:433-447`), so a process with many supplementary groups (a long `Groups:` line
after `Uid:`) would be classified `Unknown`. The bounded-**prefix** reader that keeps only
complete lines (`crates/admin-cli/src/network_lock.rs:610-622`, already audited for this exact
file) reads at most 4 KiB and always sees the ninth line, so the `Groups:` length is irrelevant.

**R10 — `substack` delegation on Debian** (the finding's other "deeper" option).
Rejected: `pam-auth-update` generates `@include common-auth` and the *callers*
(`/etc/pam.d/sudo`, `gdm-password`) are not soos's files to rewrite. Changing the control is the
only change inside soos's own packaging, and it achieves the same outcome.

---

## 6. Acceptance criteria, mapped line by line to both findings

Matrix ids: `PSK12` already exists at `AI/VERIFICATION_MATRIX.md:3192` as a reserved
`⬜ Pending` row and is **filled**, not duplicated; new rows use the next free ids `PSK16`,
`PSK17` and `DAL17`–`DAL21` (PSK1–PSK15, PFL1–PFL4 and DAL1–DAL16 are taken).

### #574 `[PSTK-01]`

| id | Acceptance criterion | Maps to |
|---|---|---|
| **PSK12** | `packaging/pam/debian/soos` carries `[success=end default=ignore]` under both `Auth:` and `Auth-Initial:`; it is neither `done` nor a literal `success=<digits>`; `soos-notify` still carries `[default=ignore]`; Priority 260 > 256 > 12 unchanged; the Fedora profiles and the Arch profile are byte-unchanged. `test_debian_notify_profile_sits_between_pam_unix_and_pam_deny` keeps every other assertion | the issue's `Recommendation` "Better fix for Debian: use `[success=end default=ignore]` in the pam-config"; ADR 2026-11-20 (#487) item (6); PSK12's reserved text |
| **PSK16** | Docker, Debian (`tests/docker/pam_rollback_test.sh`, `./run_tests.sh rollback`): **D3** the generated `common-auth` soos rule carries a numeric `success=N` whose landing (`index + N + 1`) is exactly the trailing `required pam_permit.so` — the same rule the `pam_unix` jump lands on, so the jump skips `pam_unix.so`, the notify hook and `pam_deny.so`; **D7** a service `@include`-ing a copy of that stack whose soos rule succeeds, followed by `auth required pam_exec.so quiet /bin/false`, **fails** authentication, while the stock password path still succeeds | the issue's `Regression test`: "Docker matrix (tests/docker/pam_rollback_test.sh, Debian): `/etc/pam.d/sudo` with `@include common-auth` + `auth required pam_exec.so /bin/false` … assert `pamtester sudo user authenticate` fails" |
| **PSK17** | Documentation and records agree: Docs §2 no longer says the Debian face rule ends the caller's stack and states that the Debian face path now lands on the generated success block (so the caller's rules after `@include common-auth` run on both paths) while Fedora keeps `done` for the stated distribution reason; Docs §3.2's generated listing shows the jump; `Docs/PAM_DOCKER_TEST_MATRIX.md`, `Docs/PACKAGING_AND_PROVISIONING.md` §4, `Docs/PAM_MODULE.md` §5 and `AI/ARCHITECTURE.md` §5 no longer state that Debian keeps `success=done`; `AI/ARCHITECTURE.md` §5 still contains `success=4` and `Arch Linux only` (keeps `arch_faillock_ci_contract.rs:139-145` green); ADR A exists and ADR 2026-11-20 (#487) item (6) is marked answered | the issue's `Recommendation` "Document that face is an alternative to the password, not to rules the caller adds after the include"; `pam_success_done_contract.rs:180-188` (PSK11) must stay green |

Pre-existing rows that must stay green unchanged: PSK1–PSK11, PSK10b, PSK13–PSK15, PFL1–PFL4,
plus `test_fedora_authselect_profile_preserves_faillock_ordering`,
`test_arch_face_match_lands_on_faillock_authsucc_and_pam_env`,
`test_debian_pam_configs_are_opt_in_and_deb_enables_explicitly`, UPG4 and UPG5.

### #558 `[PAM-01]`

| id | Acceptance criterion | Maps to |
|---|---|---|
| **DAL17** | `parse_status_uids` (pure) returns the four UIDs of a real kernel `status` prefix; it rejects a line with 3 or 5 values, a non-decimal value, a value above `u32::MAX`, a `Uid:` line cut by the 4 KiB cap (no trailing newline inside the prefix) and a prefix with no `Uid:` line — each `Malformed`; it never panics on arbitrary bytes. `ProcPeerUidSource` reads at most `MAX_PROC_STATUS_BYTES`, does not follow a symlink, and a `Groups:` line far beyond the cap does not prevent the `Uid:` line from being parsed | the finding's `Recommendation` "from `/proc/<pid>/status` `Uid:` real field"; hard invariant 3 (no unbounded I/O) |
| **DAL18** | `classify_root_peer_origin`: real UID 0 → `Root`; real UID 1000 with effective 0 → `Setuid(1000)`; absent / `0` / negative pid → `Unknown(MissingPid)`; missing directory → `Unknown(Unreadable)`; malformed → `Unknown(Malformed)`; effective UID 1000 (PID reused) → `Unknown(Mismatch)`. `try_acquire_root`: `Setuid(1000)` admits exactly `ROOT_CONNECTIONS_PER_INVOKER` permits and refuses the next with `RootInvokerCap`; `Setuid(1001)` is unaffected by `Setuid(1000)`'s permits; `Root` and `Unknown` are admitted up to the global capacity with no per-invoker bound; a setuid permit still reaches the root-reserved permits; no root permit ever increments `state.unprivileged`; every permit is released on drop and `root_per_invoker` removes the entry at zero. **Every pre-existing admission test is unchanged and green**, in particular `peer_limits_tests::{test_limiter_reserves_permits_for_root_peers, test_limiter_root_is_not_subject_to_the_per_uid_cap, test_rsh_permit_reports_admission_class}` and `admission_limits_tests::{test_dal3_*, test_dal5_first_request_window_applies_to_root_and_reserve_only}` | the finding's "Deeper … cap concurrent root-peer connections per … real UID of the peer process … so setuid hosts launched by one user cannot take the whole capacity"; ADR 2026-11-20 (#489) residual; design decision D5 (invariant, not timing) |
| **DAL19** | Dispatcher end to end with an injected `PeerUidSource`: two connections whose `status` says real UID 1000 / effective 0 are admitted; the third is closed **without any read or answer** while `available_permits()` shows the remaining permits free; a connection whose `status` says real UID 0 is still admitted while those two are held, and so is one whose `status` is missing; a refused root peer produces one throttled `warn` carrying `reason = "per-invoker root connection cap reached"` and the client sees EOF | the finding's `Impact` "Denial of service of face authentication for every user … defeating the root-reserved capacity added by DMN-04"; GitHub #521 / DAL12 throttle |
| **DAL20** | #663 is not regressed: `first_request_timeout(0, AdmissionClass::Regular)` is still `Some(200 ms)` for a setuid-origin root permit (`class()` is `Regular`, `peer_uid()` is `0`); a setuid-origin root connection that sends nothing is closed within the 200 ms window and its permit released; a setuid-origin `Auth` sent immediately is answered normally and its permit released right after the response (`one_shot`); `crates/pam/src/ipc.rs` is unchanged (the request is still written before `on_connected`) | the task's hard requirement "MUST NOT alter `first_request_timeout`'s behaviour for root peers"; DAL5, DAL6 |
| **DAL21** | **A stalled application conversation no longer holds an admission slot**, demonstrated end to end: the real PAM client `pam_soos::ipc::authenticate_before_with_progress` runs against a real `ConnectionDispatcher` over a Unix socket with an injected `on_connected` callback that sleeps ~300 ms (a setuid host whose conversation its invoker has blocked). **While that callback is still sleeping**: (a) `DaemonDispatcher::available_permits()` has already returned to the full capacity, i.e. the connection's permit was released before the conversation returned; (b) a second, independent peer connects, is admitted and is answered during the stall; (c) the stalled client then still reads its own buffered response and returns normally. Ordering: the response can only exist because the complete `Auth` frame had already arrived, so the request provably reached the dispatcher **before the callback returned**; the stricter "before the callback *started*" clause stays DAL6's job (its mock daemon timestamps frame receipt). Run with the per-invoker cap in force, so the new cap cannot be what releases the slot | the regression lock on #663's reorder (`crates/pam/src/ipc.rs:536-540`), which is the already-merged half of #558 and must never silently regress. Complements **DAL6** (strict ordering, mock daemon, PAM side) and **DAL20** (deadline arithmetic + file-content guard); DAL20's "`ipc.rs` is unchanged" is a text assertion and is **not** a behavioural demonstration |

### Hard invariants and how they are asserted

1. **No error path returns `PAM_SUCCESS`.** Neither change adds a line to `crates/pam`. The
   mapping stays `crates/pam/src/lib.rs:323-326`
   (`Ok((verdict, _)) if !verdict.should_ignore() => PamResultCode::PAM_SUCCESS`, everything else
   `PAM_IGNORE`). Asserted by: the unchanged `soos-pam` verdict tests; DAL19's "closed without any
   read or answer → the client sees EOF" (a `RootInvokerCap` refusal can only produce
   `PAM_IGNORE`); and, for #574, PSK16/D7, which proves at runtime on a real Debian userland that
   a `PAM_SUCCESS` from the soos rule no longer ends the caller's stack. The tester must add no
   path in which a refusal or an unresolvable `/proc` read can yield `Allow`.
2. **Panic containment and bounded deadlines.** `peer_origin.rs` contains no `unwrap`, `expect`,
   `panic!`, slice indexing or overflowing arithmetic (the workspace lints already deny them
   outside tests); all counters use `saturating_add` / `saturating_sub`; `catch_unwind` and
   `panic = "unwind"` in the release profile are untouched; `connection_timeout`,
   `ROOT_FIRST_REQUEST_TIMEOUT_MS`, `AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS`,
   `max_connection_lifetime` and `max_requests_per_connection` are unchanged (DAL20).
3. **No unbounded I/O.** The only new read is
   `read_complete_lines(path, MAX_PROC_STATUS_BYTES)` = at most 4 KiB,
   `O_NOFOLLOW | O_CLOEXEC`, once per root connection (DAL17).
4. **`unsafe`.** `crates/daemon/src/lib.rs` carries `#![deny(clippy::undocumented_unsafe_blocks)]`
   and no `#![forbid(unsafe_code)]`; this change adds **no** `unsafe` block
   (`OpenOptionsExt::custom_flags` is a safe API). No crate that currently carries
   `#![forbid(unsafe_code)]` is modified, so
   `tests/invariants::test_business_crates_forbid_unsafe_code` is unaffected.
5. **One source of truth.** `ROOT_CONNECTIONS_PER_INVOKER` and `MAX_PROC_STATUS_BYTES` are each
   declared once and imported; `DEFAULT_PROC_ROOT` is re-exported from `session_policy`, never
   redeclared; `DEBIAN_PRIMARY_SOOS_CONTROL` is the only place the Debian control is written in
   the test crate.
6. **IPC is untouched.** No wire type, no `MAX_MESSAGE_SIZE`, no codec change, no new field. No
   password, embedding or raw frame enters a log: the only new log line carries `peer_uid`,
   `peer_pid` and a fixed reason string, never `status` content.

---

## 7. Documentation drift and ADR entries

### 7.1 Drift found (must be corrected, not silently picked)

* `AI/ARCHITECTURE.md:179` — "Debian/Ubuntu, Fedora/RHEL and GDM keep `success=done`." becomes
  false. Rewrite to: Fedora/RHEL and the GDM managed block keep `success=done`; Debian/Ubuntu
  declares `[success=end default=ignore]`, which `pam-auth-update` rewrites into a jump onto the
  generated success block; Arch keeps `[success=4 default=ignore]`. The strings `success=4` and
  `Arch Linux only` must stay in §5 (`arch_faillock_ci_contract.rs:139-145`).
* `AI/ARCHITECTURE.md:159`, `Docs/PACKAGING_AND_PROVISIONING.md:220`, `Docs/PAM_MODULE.md:114`,
  `Docs/DISTRIBUTION_DEPLOYMENT.md:25` — the "universal ordering" snippet shows
  `[success=done default=ignore]` as *the* primary control while two of three packaged
  distributions now jump. Each must present the control as per-distribution and point at
  `Docs/DISTRIBUTION_DEPLOYMENT.md` §2–§5 for the verbatim stacks.
* `Docs/DISTRIBUTION_DEPLOYMENT.md:43-56` — the §2 PSTK-01 block's Debian bullet ("a face match
  replaces 'password and second factor' with 'face' for that service. Place a second factor
  *before* `@include common-auth`") is now wrong for Debian and must state the new behaviour; the
  Fedora and Arch bullets are unchanged. The heading "**A `success=done` face rule ends the whole
  stack, callers included**" must be requalified (it still holds for Fedora and the GDM block).
* `Docs/DISTRIBUTION_DEPLOYMENT.md:440-452` — §3.2 prose and the generated listing.
* `Docs/IPC_PROTOCOL.md:332-351` and `Docs/DAEMON.md:163` — DMN-04 is described as "root peers are
  only bounded by the capacity"; must name the per-invoker cap, `RootInvokerCap` and the fail-open
  semantics.
* `.agents/skills/dev-workflow/references/project-facts.md:75` — add a Debian pam-config row and a
  `ROOT_CONNECTIONS_PER_INVOKER` row; the `GDM_PAM_LINE` row stays as is.

### 7.2 ADR entries to add to `AI/DECISIONS.md`

Both are new dated entries, and both must also **amend the deferral they close**.

**ADR A — `[2026-12-02] The Debian Face Rule Jumps Onto the Generated Success Block`**
(security review 2026-11-10 batch 10, GitHub #487: #574 `PSTK-01`; branch
`fix/pam-stack-and-peer-deadline`; spec `AI/architect_spec_pam_stack_and_peer_deadline.md`;
matrix PSK12, PSK16, PSK17).
*Amends ADR 2026-11-20 "`success=done` Never Silently Replaces a Factor…" item (6), whose owner
question is hereby answered, and ADR 2026-10-02 "Arch Face Match Runs the Stock Success Path"
(Arch is no longer the only jumping distribution).*
Content: (1) the problem restated with the Debian/Fedora asymmetry; (2)
`packaging/pam/debian/soos` declares `[success=end default=ignore]` under `Auth:` and
`Auth-Initial:`, `pam-auth-update` computes the jump (3 with both profiles enabled, 2 with
`soos-notify` disabled, 1 with `soos` alone) so both the face and the password path land on
`pam_permit.so` and the caller's rules after `@include common-auth` run on both; no literal
`success=N` anywhere (caveat G302-03); (3) Fedora keeps `done` because its stock `pam_unix.so` is
`sufficient` and authselect's `with-pam-u2f-2fa` rule precedes the soos rule — distribution
semantics, not a soos downgrade; Arch keeps `success=4`; `GDM_PAM_LINE` keeps `done` behind
#650's refusal; (4) consequence: `pam-auth-update` "Additional" blocks now run after a face match
as after a password (all `optional` in practice; a `required` one becomes enforced, the correct
direction); (5) the migrated contract — `test_debian_notify_profile_sits_between_pam_unix_and_pam_deny`
now asserts `end` and gains two guards (never `done`, never a literal `success=<digits>`), the
Debian/Fedora control constants are split, and the Docker/distro regexes accept a jump for Debian
while keeping `done` for Fedora; (6) rejected: R1 and R10 of §5.2, and changing the Fedora
profiles; (7) residual: a locally modified `/etc/pam.d/common-auth` is not migrated by an upgrade
(`pam-auth-update` without `--force` refuses to rewrite it) and keeps `done`; `soos-admin pam
check` reports it.

**ADR B — `[2026-12-02] Setuid PAM Hosts Are Bounded by Their Invoking Account`**
(security review 2026-11-10 batch 12, GitHub #489: #558 `PAM-01`; same branch and spec; matrix
DAL17–DAL21).
*Refines ADR 2026-09-30 "Per-Peer Connection Admission" (DMN-04) and completes ADR 2026-11-20
"Account-Keyed Admission Limits, a First-Frame Deadline for Root Peers and Bounded Rejection
Logging", whose residual "a per-real-UID or per-session cap on root peers (PAM-01 deeper part) is
deferred" is hereby closed.*
Content: (1) `SO_PEERCRED` reports the effective UID, so every setuid-root PAM host is an euid-0
peer and `PeerAccount::Root` bounded one unprivileged account only by the global capacity of 8,
root reserve included. The stall itself was closed by #663 (request written before the
conversation, 200 ms first-frame window, permit released right after the one-shot `Auth`); what
remained was only the missing per-originating-account cap, i.e. a contradiction of the DMN-04
design statement provable without any timing argument. (2) `crates/daemon/src/peer_origin.rs`
resolves the real UID from a bounded 4 KiB prefix of `/proc/<pid>/status` (`Uid:` field 0,
`O_NOFOLLOW | O_CLOEXEC`, complete lines only) and classifies the peer `Root`, `Setuid(uid)` or
`Unknown`; the `status` effective UID must equal the `SO_PEERCRED` UID (PID-reuse guard).
(3) `PeerConnectionLimiter::try_acquire_root` bounds `Setuid(uid)` at
`ROOT_CONNECTIONS_PER_INVOKER` = 2 in its own `root_per_invoker` map and leaves `Root` and
`Unknown` exactly as before, so the DMN-04 root reserve and the euid-keyed
`ROOT_FIRST_REQUEST_TIMEOUT_MS` = 200 ms window are unchanged; `PeerAccount` keeps three
variants, so the event quotas of #511/#514/#529 are untouched. (4) Fail open: every unresolvable
case is `Unknown` and admitted as `Root`, because refusing would deny `gdm-session-worker` or
`login` on a procfs anomaly, and a refusal can only ever produce `PAM_IGNORE`. (5) **The #663
reorder is now locked by an end-to-end regression** (DAL21): the real `pam_soos` client drives a
real dispatcher with a 300 ms stalled `on_connected` callback, and the admission slot is already
free and a second peer already served while that callback sleeps; `soos-pam` becomes a
dev-dependency of `soos-daemon` for it (acyclic; same edge PR #650 added to `soos-admin-cli`).
(6) Rejected: R2–R9 of §5.2, each with its reason. (7) Residuals: the three listed in §4.5.

---

## 8. Test hooks the tester needs (injectable seams and spy points)

* `DaemonDispatcher::with_peer_uid_source(Arc<dyn PeerUidSource>)` — a fixture source returning a
  canned `[u32; 4]` or a canned `PeerOriginError` per pid, with no filesystem at all (DAL18,
  DAL19, DAL20).
* `ProcPeerUidSource::with_proc_root(PathBuf)` — a `tempfile` procfs tree
  (`<root>/<pid>/status`) for the real reader: a file larger than 4 KiB with `Groups:` after
  `Uid:`, a file whose `Uid:` line is cut by the cap, a symlink, and an absent directory (DAL17).
* `parse_status_uids(&[u8])` — pure; exercised directly and a natural `proptest` target (any byte
  string must return `Ok` or `Malformed`, never panic).
* `classify_root_peer_origin(peer_uid, peer_pid, &dyn PeerUidSource) -> (RootPeerOrigin, Option<PeerOriginError>)`
  — returns the reason, so a test asserts the classification *and* the diagnosis without parsing
  logs.
* `PeerConnectionLimiter::{try_acquire_root, in_use, available, tracked_uids}` and
  `PeerConnectionPermit::{peer_uid, class}` — already public; sufficient to assert the counter
  behaviour and that `class()` / `peer_uid()` are unchanged for root permits.
* `limits::first_request_timeout` — already a public `const fn`; asserted directly for DAL20.
* `DaemonDispatcher::available_permits()` — already public; the spy point for DAL19 **and the
  central observation of DAL21** (polled from the Tokio side while the injected callback sleeps,
  it must already read the full capacity).
* `pam_soos::ipc::authenticate_before_with_progress(config, uid, deadline, on_connected)` — the
  real PAM client, reachable from `crates/daemon/tests` once `soos-pam` is a dev-dependency of
  `soos-daemon` (§4.6: acyclic, precedent `crates/admin-cli/Cargo.toml:31-34`). `on_connected` is
  the injection point for the ~300 ms stall; it must be driven from a `std::thread::spawn`
  because the client is synchronous and blocking.
* `DaemonDispatcher` built without a pipeline over a `tempfile` socket path — the established
  pattern of the existing async tests in `crates/daemon/tests/peer_limits_tests.rs:413-560`;
  it answers `Auth` with `Unavailable` quickly, which is what makes the one-shot permit release
  observable during the stall (DAL21).
* For #574 nothing new is injectable: the invariant tests read the repository files, and the
  Docker cases run on a real `ubuntu:24.04` userland with `pam-auth-update` and `pamtester`.

---

## 9. Verification commands on this host (NixOS, no rustup)

There is no `rustup`; `rust-toolchain.toml` pins 1.98.1 but only the Nix dev shell (Rust 1.95.0)
is available. Every cargo invocation must be wrapped:

```
timeout 580 nix develop /home/belzebuth/Documents/soos --command bash -c '<cmd>'
```

* **Working test gate** (the `--all-features` test gate cannot link here: `ort_sys`
  `_TRIGGER_GENERIC`):
  `cargo test --workspace --no-default-features --features system-onnxruntime`
* **Clippy**: `--all-features` works, with **one pre-existing baseline failure** at
  `crates/daemon/tests/status_memory_locked_tests.rs:69` (clippy 0.1.95 flags `4 + len`; that
  file's allow list omits `arithmetic_side_effects`). This is toolchain drift from the 1.98.1 pin
  and must **not** be "fixed" in this change.
* **Baseline test state on this host**: exactly 74 failures, all in `soos-invariants --lib`
  FHS-dependent harnesses (`setup_user_phase_contract` 34, `setup_deps_contract` 25,
  `setup_contract` 3, `install_presence_warmup_contract` 3, `install_gdm_followups_contract` 3,
  `daemon_check_config_contract` 3, `arch_faillock_ci_contract` 2,
  `packaging_ownership_contract` 1). Everything else is green, and
  `test_debian_notify_profile_sits_between_pam_unix_and_pam_deny` currently **passes** — which is
  precisely why §3.1 is a migration and not a weakening. The developer must compare against this
  baseline, not against zero.
* **`cargo-deny` is NOT in the dev shell.** Run it out of band:
  `nix run nixpkgs#cargo-deny -- --locked --manifest-path <worktree>/Cargo.toml check`.
  The available version is **0.19.6**, below the `>= 0.20` the project facts ask for — a recorded
  host deviation, not something to fix in this change. **Baseline is clean**: "advisories ok,
  bans ok, licenses ok, sources ok". The `soos-pam` dev-dependency added for DAL21 (§4.6)
  introduces no new crate version into `Cargo.lock`, so this gate must stay clean; if it does
  not, the edge is not the cause.
* **Docker cases**: `./run_tests.sh rollback` is the targeted runner for `pam_rollback_test.sh`
  (D3 and the new D7); `./tests/docker/pam_rollback_test.sh --distro debian` runs the Debian half
  alone. It **passes on this host today, exit 0**, in the pinned `ubuntu:24.04` — the pre-fix
  baseline quoted in §2.3. The real toolchain, `pam-auth-update` and `pamtester` live in the
  container, so this gate is not blocked by the host's toolchain drift, and it is the only gate
  that can prove #574 end to end.
* Never run `setup.sh` or `install.sh`, and never touch the host's `/etc/pam.d`, systemd units or
  `/var/lib/soos`.

---

## 10. Exit criteria check

Every acceptance line of both findings maps to a type, a constant or a behaviour above:

* #574 "use `[success=end default=ignore]` in the pam-config" → §2.1, PSK12.
* #574 "pam-auth-update rewrites `end` into a jump onto the success block" → §2.3, PSK16/D3.
* #574 "the caller's post-include rules still run" → §2.4(1), PSK16/D7.
* #574 "Document that face is an alternative to the password, not to rules the caller adds after
  the include" → §7.1, PSK17.
* #574 "Drop Fedora from the affected list" / "Arch is unaffected" / "GDM: refuse or warn" →
  §1.3, ADR A item (3).
* #574 named regression test → §3.2 D7, PSK16.
* #558 "cap concurrent root-peer connections per … real UID of the peer process (from
  `/proc/<pid>/status` `Uid:` real field)" → §4.1, §4.2, DAL17, DAL18.
* #558 "so setuid hosts launched by one user cannot take the whole capacity" → DAL19.
* #558 "keep the first-frame deadline keyed on the euid" → §4.2 (`class()` / `peer_uid()`
  unchanged), DAL20.
* #558 "write the complete request before calling the conversation" → already merged in #663,
  verified at `crates/pam/src/ipc.rs:536-540`; DAL6 stays green, DAL20 asserts the file is
  unchanged, and **DAL21 demonstrates the consequence behaviourally**: with a 300 ms stalled
  conversation the admission slot is already free and a second peer is served during the stall.
* #558 "the module connects, then calls the application's conversation … so eight stalled
  processes deny face authentication to everyone" (the finding's `Lead-reviewer summary`) →
  DAL21 is the end-to-end regression lock proving this is closed and stays closed; DAL18/DAL19
  close the remaining capacity-occupancy gap.

Every new field has a stated bound (§4.4) and every sentinel or edge case a stated meaning
(§2.5, §4.5).

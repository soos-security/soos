# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `feat/nixos-support`
- **Base (merge-base)**: `3f7fbf5`
- **Reviewed-Diff-Fingerprint**: `0442f34834e9f4f00264dd619444b5fe96c3610c94f0d4d1e0edb5579a01f3af`
- **Audited Files**: `.gitignore`, `AI/DECISIONS.md`, `Docs/NIXOS.md`, `Docs/README.md`,
  `flake.lock`, `flake.nix`, `nix/models.nix`, `nix/module.nix`, `nix/package.nix`

## 1. Executive Summary

The change adds NixOS support as a flake plus three Nix expressions and a documentation
record; it touches no Rust source, no test, no script, no workflow and no packaging file. The
review therefore concentrated on the invariants this surface can break: PAM stack generation
(fail-open risk), the fidelity of the ported daemon sandbox, model attestation (digest
divergence), secret or identity leakage into a world-readable store, and documentation-drift
contracts. One finding of the review (the multi-user behaviour of the companion user unit was
undocumented) was fixed during the review by documenting the behaviour and its rationale in
the option description and in `Docs/NIXOS.md` §5.6; the fingerprint above covers the fixed
tree. No CRITICAL or MAJOR finding remains.

## 2. Test Changes (mechanical listing)

From `target/candid_diff.patch`:

- Test files touched: **none** (`grep -E '^diff --git' | grep -E 'tests?[/_.]|/tests/|fixtures'`
  returns nothing).
- Removed or changed assertions: **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerances): **none**.
- Inline `mod tests` added or removed: **none**.
- Rust files in the diff: **none**.

No contract migration is involved. The invariant suite itself was exercised: base `3f7fbf5`
and the branch both fail the identical 71-test set on a NixOS host (FHS-dependent harnesses,
recorded in `Docs/NIXOS.md` §10) and pass the same 853; the differential is empty.

## 3. Deep Reasoning Audit

### Logic & Architecture

- *Scenario: the module builds a PAM stack for a service with no `pam_unix` rule.* The order
  of both inserted rules is computed from `rules.auth.unix.order`; a service without a `unix`
  rule would fail evaluation with an attribute error — fail-closed at build time, not a wrong
  stack at runtime. Checked against the generated host configuration: every candidate service
  (`sudo`, `su`, `login`, `polkit-1`) carries `unix`. PASS.
- *Scenario: order collision with a neighbouring rule.* NixOS `autoOrderRules` spaces rules
  by 100; the inserted orders are `unix ± 10` (observed live: `soos` 11690, `unix` 11700,
  `soos-event` 11710, nearest neighbours 11600/11800). The generated `/etc/pam.d/sudo` was
  read back: `auth sufficient pam_soos.so` directly precedes `pam_unix`, the
  `event=password-failed timeout_ms=20` rule directly follows it, matching line 2 of
  `packaging/pam/*/system-auth.snippet`. PASS.
- *Scenario: version drift.* `version` is read from `[workspace.package]` and the models
  derivation name from `[manifest] version`; no second copy exists to drift. Evaluated:
  `0.1.0` and `soos-models-2.0.0`. PASS.
- *Scenario: the fileset allow-list silently drops a build input.* Attempted: a build without
  `packaging/` fails loudly with the exact missing path
  (`crates/admin-cli/src/network_lock.rs:33`, `include_str!` of the polkit rule); the final
  list builds green. The failure mode is a named error, never a silent omission. PASS
  (recorded in `Docs/NIXOS.md` §2.8).

### PAM Concurrency & Deadlines

No change to `crates/pam` or to any Rust code. The module inserts the same module arguments as
the shipped snippets (`event=password-failed timeout_ms=20`); it introduces no new PAM
pathway. PASS.

### Panic Safety & Fail-Closed

- *Scenario: a module option error produces a permissive stack.* The only failure modes of the
  module are Nix evaluation errors (missing `unix` rule, bad types), which abort the rebuild;
  no evaluation error can emit a stack with `pam_soos.so` as `required`/`requisite` or drop
  `pam_unix`. The inserted rule is `sufficient`, and `pam_soos.so` answers `PAM_IGNORE` on any
  error, so the password path is preserved by the module *and* by the binary. PASS.
- *Scenario: `prepareState` fails mid-way.* `set -eu`; a failed model copy or key provisioning
  aborts `ExecStartPre` and the daemon does not start — fail-closed, and the unit's bounded
  restart policy (5 × within 320 s) is ported unchanged. PASS.

### Test Integrity & Anti-Weakening

No test touched (section 2). The documentation added to `Docs/NIXOS.md` §10 explicitly warns
against treating the NixOS-local invariant failures as a baseline to weaken: it names the
three FHS-dependent harnesses and prescribes the differential method instead of any
modification to the tests. PASS.

### Memory, Bounds & Secrets

- *Scenario: a per-user secret lands in the store.* `remote.toml` (Tailscale login) is
  deliberately not module-managed; the rejected alternative is recorded in the ADR. The
  grep sweep over the diff for tokens, personal logins, tailnet names and `/home/<user>`
  paths returns nothing. PASS.
- *Scenario: the daemon sandbox lost a directive in the port.* Field-by-field comparison of
  `systemd.services.soos-daemon.serviceConfig` against `packaging/soos-daemon.service`: every
  directive is present with the same value; `ProtectProc`/`ProcSubset`/`PrivateDevices` stay
  unset with the same rationale as the shipped unit (peer cgroup reads, `/dev` camera). The
  companion unit carries the same sandbox lines as `packaging/soos-remote.service`, including
  `RestartPreventExitStatus=78`. PASS.
- *Scenario: model digest divergence.* The three `fetchurl` URLs and SHA-256 digests are
  byte-identical to `models/manifest.toml` (`source_url`, `sha256`), and the deployed file
  names equal the manifest `filename` values, so the daemon's own attestation check still
  passes over the deployed tree. PASS.

### Supply Chain & Automation

- No workflow, hook or script is touched; no action pinning or `permissions:` surface changes.
- `flake.lock` pins `nixpkgs` by `narHash` and rev; the models are fixed-output derivations,
  so a content change at the pinned URLs fails the hash check rather than shipping different
  bytes.
- `devShells.android` confines `allowUnfree` and the SDK licence acceptance to its own
  nixpkgs instance; the default shell and the package build remain free of both. The Android
  shell has not produced an APK yet; `Docs/NIXOS.md` §7 records that as unverified rather
  than claiming it works. PASS.
- `Security (cargo-deny)` fails on this PR's CI run with RUSTSEC-2026-0592 (`url` crate,
  reached through `soos-gui`). Reproduced locally on the pristine base `3f7fbf5`: the failure
  pre-exists this change, which does not touch `Cargo.toml`, `Cargo.lock` or `deny.toml`. Out
  of scope here; it needs its own dependency-upgrade PR like #652. NOT A FINDING OF THIS DIFF.

### English-Only Policy

Every added line in the diff is English (automated sweep for French words and accented
characters over the `+` lines: no hit). Commit subjects and the PR title pass
`.githooks/commit-msg`. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR — fixed during review]** `nix/module.nix` (option `services.soos.remote.enable`) —
  the unit is `wantedBy = [ "default.target" ]`, so every user of a shared host gets a unit
  that exits 78 until they write a `remote.toml`; this was undocumented. Fixed: the behaviour,
  its fail-visible rationale (a `ConditionPathExists` guard would silently skip users with a
  non-default `XDG_CONFIG_HOME`) and the home-manager alternative are now stated in the option
  description and in `Docs/NIXOS.md` §5.6. The reviewed fingerprint covers the fix.
- **[SUGGESTION]** `flake.nix` — no `checks` output exists, so nothing automatically proves
  the module evaluates or the package builds; a `nixosTest` VM check would close the gap. The
  gap is recorded in `Docs/NIXOS.md` §11 and in the ADR; acceptable for the first PR.
- **[SUGGESTION]** `nix/module.nix` — the push-sender system units are not ported, so
  `push_notifications = true` has no sender on NixOS. Recorded in §11; needs its own PR with
  the `DynamicUser` socket pair of ADR 2026-10-23.

## 5. Final Verdict

**VERDICT: APPROVED**

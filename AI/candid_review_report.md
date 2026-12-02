# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `chore/agent-build-guide`
- **Base (merge-base)**: `cb409b7`
- **Reviewed-Diff-Fingerprint**: `775eb7f41cc0d9c9bc55a839d504a0c1016bdfb628bf7b28659a6d001fe9ff0c`
- **Audited Files**: `.agents/skills/architect-agent/SKILL.md`, `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_agent_build_guide.md`, `AI/walkthroughs/275_agent_build_guide.md`, `CLAUDE.md`, `Docs/DEVELOPMENT_WORKFLOW.md`, `tests/invariants/src/build_loop_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

Documentation-only change plus one new invariant module (GitHub #670 and the rule part of #671).
No crate, binary, profile, script, dependency or CI file changes. The documented commands match
`.github/workflows/ci.yml` and `save.sh`; the crate sizes, member count and line totals match the
tree; the description of `scripts/setup.sh` (`as_build_user`, `check_cargo_config_ancestors`) is
accurate. `cargo test --locked -q -p soos-invariants --lib`: 1028 passed, 0 failed. Three MINOR
precision defects in the prose (the `install.sh --build` environment, "what CI runs" / "`./save.sh`
runs it") and two suggestions; no CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `tests/invariants/src/build_loop_contract.rs` (new, 6 tests BL1–BL6),
  `tests/invariants/src/lib.rs` (module registration only, `#[cfg(all(test, unix))]` like its
  neighbours).
- Removed or changed assertions: none.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.

No existing contract was modified or weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture

Scenarios attempted:
- Commands vs CI: `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets
  --all-features -- -D warnings`, `cargo test --locked --workspace --all-targets --all-features`,
  `cargo deny --locked check` are verbatim the CI steps (ci.yml lines 113, 194, 262, 291) and
  `save.sh` steps 2–4 → PASS. But CI also runs the i686 `cargo check`, the single-threaded latency
  benches and the candid gate, and `save.sh` runs `cargo fmt` (rewrite, not `--check`) and skips
  `cargo deny` when it is not installed → FINDING (MINOR, "what CI runs" overclaims).
- `scripts/setup.sh`: user flow unsets every `CARGO_*` / `RUST*` (`compgen -e` loop), root flow
  uses `env -i` with an allow-list; both pin `RUSTC_WRAPPER=` / `RUSTC_WORKSPACE_WRAPPER=`;
  `check_cargo_config_ancestors` refuses ancestor `.cargo/config*` and accepts the build user's own
  `~/.cargo/config*` when owned by the user/root and not group/other-writable → the docs' claims are
  accurate → PASS. (`setup.sh` re-passes the caller's resolved `CARGO_TARGET_DIR` explicitly; harmless.)
- `scripts/install.sh --build`: as root with a known invoking user it runs `runuser -u <user> --
  bash -lc ...` (root's environment plus the user's login profile); as a non-root user (line 533)
  and as root in a root-owned checkout it builds directly in the caller's environment. The
  AGENTS.md / DEVELOPMENT_WORKFLOW.md parenthetical "`install.sh --build` runs a login shell" is
  only true for the first case, and "unset them" does not cover accelerators exported from the
  login profile (`~/.profile`, `~/.bash_profile`), which `bash -l` re-sources. The ADR wording
  ("the caller's or a login shell's environment") is correct → FINDING (MINOR).
- `CARGO_TARGET_DIR=<checkout>/target` warning: `install.sh` / `setup.sh` default to
  `${WORKSPACE_ROOT}/target/release` (`resolve_cargo_target_dir`) → claim accurate → PASS.
- Crate facts: 20 workspace members (18 under `crates/` + `tests/invariants` + `tests/fixtures`);
  `crates/` 247,095 lines, all members 323,512; `remote` 64,094, `daemon` 46,751, `gui` 24,483,
  `admin-cli` 20,007, `tests/invariants` 73,130 → all "about" figures correct → PASS.
- Issue numbers: #669 (accelerators / release profile, open), #670, #671, #621 (SETAB-01, closed)
  match their titles → PASS. Out-of-scope items of #670 (`release-fast`, mold/sccache/nextest) are
  explicitly deferred to #669 in spec, ADR and walkthrough → PASS.
- ADR consistency: the new ADR cites ADR "[2026-12-02] Supply-Chain and Repository Hygiene, Code
  Part" for the accepted `~/.cargo/config.toml`; no contradiction with it or with existing
  AGENTS.md rules (developer-agent and tester-agent skills already use `-p <package>`) → PASS.
- Walkthrough number 275 follows 274; base `cb409b7` equals the merge-base → PASS.
- `CLAUDE.md` first line `@AGENTS.md`; the `.claude/skills` symbolic link it mentions is tracked → PASS.

### PAM Concurrency & Deadlines

No PAM code touched → PASS (not applicable).

### Panic Safety & Fail-Closed

No production code touched; the test module's `unwrap`/`panic` are under the same `#![allow]`
pattern as the other invariant modules → PASS.

### Test Integrity & Anti-Weakening

Scenarios attempted: deleting `CLAUDE.md` or moving `@AGENTS.md` below another line (BL1 fails);
removing the loop or granularity section, the `~/.cargo/config.toml` prohibition, the 20,000-line
threshold or the forbid-unsafe registration (BL2/BL3 fail); renumbering the architect item away
from 8 (BL5 fails); deleting the ADR (BL6 fails). Whitespace-collapsing keeps the checks wrap-proof.
These are presence checks: they cannot detect a factually wrong sentence (e.g. the
`install.sh` parenthetical), which is inherent to document contracts → PASS. `section()` treats a
`### <title>` heading as a match for `## <title>` (substring); harmless with the current headings.

### Memory, Bounds & Secrets

No runtime code, no secrets → PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change → PASS.

### English-Only Policy

All added text is English; non-ASCII characters are only en dashes, `§` and the matrix ✅ already
used across the repository → PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `AGENTS.md:177` and `Docs/DEVELOPMENT_WORKFLOW.md:308` — "`install.sh --build` runs a
  login shell" is true only when root runs it with a known invoking user (`runuser -u ... bash -lc`);
  run as the user (or as root in a root-owned checkout) it builds in the caller's environment
  (`install.sh:533`). "Unset them" also misses accelerators exported in the login profile, which
  `bash -l` re-sources, so they would still link the installed `pam_soos.so`. Correction: say
  "keeps the caller's environment, plus the build user's login profile when run through
  sudo/doas/pkexec", and "unset them, and remove them from your login profile, or use
  `scripts/setup.sh`" (the ADR wording is already correct).
- **[MINOR]** `AGENTS.md:172`, `Docs/DEVELOPMENT_WORKFLOW.md:284` — "it is what CI runs" / "Full gate
  (what CI runs)" overclaims: CI also runs the i686 `cargo check`, the `SOOS_LATENCY_BENCH`
  single-threaded benches and the candid gate. Correction: "the core of what CI runs".
- **[MINOR]** `AGENTS.md:172`, `Docs/DEVELOPMENT_WORKFLOW.md:284` — "`./save.sh` runs it" while
  `save.sh` runs `cargo fmt` (rewrites, not `--check`) and only warns and skips `cargo deny` when
  `cargo-deny` is not installed. Correction: note that `save.sh` formats in place and needs
  `cargo-deny` installed for the deny step.
- **[SUGGESTION]** `Docs/DEVELOPMENT_WORKFLOW.md` section 11 / `AGENTS.md:177` — the accelerator
  paragraph is duplicated nearly verbatim, against the stated "single source of truth"; the
  human guide could link the AGENTS.md rule instead of restating the `setup.sh` mechanics, so a
  later correction (like the first finding) is made once. Also worth one line: alternating
  `-p <package>` and `--workspace` builds can recompile shared dependencies because feature
  unification differs between them.
- **[SUGGESTION]** `tests/invariants/src/build_loop_contract.rs:18` — imports `read` from
  `remote_companion_contract`; a shared helper module would avoid coupling a build-loop contract to
  an unrelated module.

## 5. Final Verdict

No CRITICAL or MAJOR finding after checking every claim against `ci.yml`, `save.sh`,
`scripts/setup.sh`, `scripts/install.sh`, the crate tree and the GitHub issues; the MINOR items
are prose precision fixes that can be applied in this branch (with a new review) or a follow-up.

**VERDICT: APPROVED**

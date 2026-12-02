# Walkthrough 275 — Fast Build and Test Loop and Crate Granularity

- **Date**: 2026-12-02
- **Issue**: GitHub #670 and the rule part of GitHub #671. No backlog id.
- **Branch**: `chore/agent-build-guide` (from `origin/main` `cb409b7`)
- **Spec**: `AI/architect_spec_agent_build_guide.md`
- **Matrix criteria**: BL1–BL6 verified
- **ADR**: "[2026-12-02] Fast Build and Test Loop and Crate Granularity"

## 1. Context

Agents build this workspace many times per task. No document told them how to do it fast, so
sessions ran full workspace builds while iterating, ran a release build next to a test build on
a 16 GB laptop, and wrapped builds in short timeouts that killed them. Owner measurements: full
workspace release build 4 min 17 s – 4 min 43 s, full test build up to 9 min 15 s. Claude Code
reads `CLAUDE.md`, which did not exist.

## 2. Phases

- **Architect**: documentation-only change plus one invariant module; `AGENTS.md` keeps the
  rules, `CLAUDE.md` imports it; the root install build stays outside the loop's accelerators.
- **Tester**: `tests/invariants/src/build_loop_contract.rs` (BL1–BL6), red before any document
  existed (6 failures).
- **Auditor**: no code path, dependency, profile or script changed; English only.
- **Developer**: `CLAUDE.md`; `AGENTS.md` "Crate Granularity (MANDATORY)" and "Fast Build and
  Test Loop (MANDATORY)"; `Docs/DEVELOPMENT_WORKFLOW.md` section 11; the per-crate commands in
  `project-facts.md`; item 8 of the architect checklist; the ADR and the matrix rows.

## 3. Verification

`cargo test --locked -p soos-invariants --lib build_loop_contract` (6 passed), then the full
gate of `./save.sh`.

## 4. Follow-ups

GitHub #669 (fast linker, compiler cache, parallel test runner, thin-LTO release profile) and
the split of `remote` and `daemon` (GitHub #671).

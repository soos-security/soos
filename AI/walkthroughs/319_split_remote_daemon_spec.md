# Walkthrough 319 — Split plan for `soos-remote` and `soos-daemon` (spec and rule)

- **Date**: 2026-12-11
- **Issue**: GitHub #671 (split part), PR 0 of the sequence in spec section 6 — **Branch**: `chore/split-remote-daemon`
- **Matrix criteria**: SPL18, SPL19 (verified); SPL1–SPL17 pending their extraction PRs
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" and "Split of `soos-daemon`: Admission Crate and
  Test-Binary Consolidation", both Accepted; ADR 2026-12-02 "Fast Build and Test Loop and Crate Granularity" item (3)
  amended

## 1. Context

The rule part of #671 (walkthrough 275) asked for a split of any crate past about 20,000 lines of Rust, tests
included. The assessment in `AI/architect_spec_split_remote_daemon.md` found that both crates are mostly tests
(`remote` 23,340 lines of `src/` for 70,686 in total, `daemon` 16,055 for 54,043, measured at `8d8a666`), that the
server core of `soos-remote` cannot drop below the threshold with its tests counted, and that the largest test-loop
cost is the number of integration test binaries (63 and 121), each linking the full dependency stack.

On 2026-12-10 the owner accepted the recommended answer of every question Q1–Q7 of the spec.

## 2. Content

- `AI/architect_spec_split_remote_daemon.md`: baseline refreshed at `8d8a666`, the release-build fact (F3) worded so
  that it holds for the fat LTO on `main` and the thin LTO proposed by #669, the conditional crates made firm, and
  section 8 rewritten as the owner's decisions.
- `AI/DECISIONS.md`: both split ADRs now read Accepted and list the owner's answers; the remote ADR amends item (3)
  of ADR 2026-12-02, which gains a pointer to the amendment. The earlier wording "keeps fat LTO" became a statement
  about the final link-time step that does not depend on the LTO mode.
- `AGENTS.md` "Crate Granularity (MANDATORY)" and `.agents/skills/architect-agent/SKILL.md` item 8: the split
  threshold counts the lines of `src/`; test volume is handled by grouping integration tests into few test binaries
  and by test-name filters. The line counts are refreshed (`src/` and total) and every split PR refreshes them.
- `tests/invariants/src/crate_split_contract.rs` (new, registered in `tests/invariants/src/lib.rs`): SPL18 checks
  that both ADRs read Accepted with the owner decision and that the spec records Q1–Q7; SPL19 checks the amended
  rule in `AGENTS.md`, the architect checklist and the pointer in ADR 2026-12-02. The extraction PRs add SPL1–SPL17
  to the same module.
- `AI/VERIFICATION_MATRIX.md`: component `crate-split`, SPL18 and SPL19 verified, SPL19 added.

This PR performs no split: no production code, manifest or file moves. The split is the follow-up PRs 1–10 of spec
section 6, and #671 stays open until they land.

## 3. TDD

Red: `cargo test --locked -p soos-invariants crate_split_contract` failed both tests (the ADRs still read Proposed,
`AGENTS.md` still counted tests). Green after the document changes; `build_loop_contract` (BL1–BL6) still passes
unchanged, so the existing granularity checks are kept.

## 4. Coordination

`chore/build-perf` (#669, unmerged) also edits the line-count sentence of "Crate Granularity" in `AGENTS.md` and moves
the release profile to thin LTO. Whichever merges second resolves that paragraph; the ADR wording needs no change
either way.

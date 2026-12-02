# Architect Spec — GitHub #670 and #671 (rule part): Fast Build and Test Loop, Crate Granularity

## Scope & Blast Radius
Documentation and one invariant module only; no crate, binary, profile or script changes.
- New: `CLAUDE.md` (imports `AGENTS.md`), `tests/invariants/src/build_loop_contract.rs`.
- Changed: `AGENTS.md` (two sections, one line), `Docs/DEVELOPMENT_WORKFLOW.md` (section 11),
  `.agents/skills/dev-workflow/references/project-facts.md` (§5 preamble),
  `.agents/skills/architect-agent/SKILL.md` (item 8), `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md`, `tests/invariants/src/lib.rs` (module registration),
  `AI/walkthroughs/275_agent_build_guide.md`.

## Constraints
- `AGENTS.md` stays the single source of truth; `CLAUDE.md` imports it.
- The build that root installs is untouched: the loop documents that `scripts/setup.sh` pins
  `RUSTC_WRAPPER=` empty and refuses foreign `.cargo/config*` (GitHub #621).
- Existing contracts on `AGENTS.md` keep passing (workspace tree, legacy branches).
- English only.

## Acceptance
Matrix rows BL1–BL6 (`soos-invariants::build_loop_contract`).

## Out of scope
Developer accelerators and the release profile (GitHub #669); the split of `remote` and
`daemon` (GitHub #671, one ADR each).

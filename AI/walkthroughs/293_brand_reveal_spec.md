# Walkthrough 293 — Start-up brand reveal (V17): ADR, normative spec and prototype

- **Date**: 2026-12-07
- **Issue**: GitHub #709, PR 1 of 3 (GitHub-only feature issue, backlog section "Start-Up Brand Reveal", sub-issue
  #709.1 delivered; #709.2 is PR 2, #709.3 is PR 3, #709.4 the owner device check) — **Branch**: `feat/logo-reveal`
- **Matrix criteria**: BRV1 (BRV2–BRV12 pending in PR 2, PR 3 and the owner check)

PR 1 says `Refs #709`; the issue stays open until PR 3. The branch is not registered in `BRANCH_TO_ISSUE` of
`scripts/sync_issue.py` (no backlog id); `python3 scripts/sync_issue.py --check` passes.

## 1. Context & Objectives

The owner reviewed 27 iterations of a start-up "logo reveal" for `soos-gui` and the phone web app and chose V17
"Pinwheel exit": the `SOOS` wordmark is traced by laser lines and filled, the pink star is traced behind it, the
wordmark switches off like a CRT, the star unfolds to four blades and opens as a spinning, zooming window onto the
app, whose cards settle in light 3D before the app "starts up". Owner decisions of 2026-12-07 (issue #709): amend the
Motion System ADR; keep the glow trails and the sheen; play on every launch, skippable by click; the web app copies
V17 (canvas and script included), with recorded contract migrations; Android later.

The 2026-10-13 Motion System ADR and `Docs/UI_MOTION.md` forbid decorative motion, glow and gradients, so the
sequence needs an amendment before any code. PR 1 is that amendment plus the specification the two implementation
pull requests follow.

## 2. Architect Design

`AI/architect_spec_brand_reveal.md`: PR 2 adds a pure crate `soos-brand-reveal` (std only, no egui/Tokio/I/O;
`crates/gui` is above the split threshold) with the timeline (`Reveal`, `RevealFrame`, the constants of
`Docs/UI_MOTION.md` 12.2) and the star geometry in closed form (each blade is a quadrant minus the disc on its outer
corner: `r(θ) = R · (a − √(a² − 1))`, `a = cos θ − sin θ`), sampled on 720 fixed rays so the window, the cover and the
rim are polar rings with no clipping and no allocation per frame; `soos-gui` paints it as an overlay after the motion
preference resolves. PR 3 adds `reveal.js`, a trimmed copy of the V17 engine, and migrates the asset, script and
motion contracts explicitly. Owner questions Q1 (egui has no perspective: affine depth scale proposed) and Q2 (web
mapping of the start-up details) are open in the spec.

## 3. Plan Evaluation

Docs-only pull request: phases 1 to 4 condensed into the architect spec and this walkthrough
(`.agents/skills/dev-workflow/SKILL.md` section 1). The implementation pull requests run the full pipeline,
including `plan-evaluator`, on the spec.

## 4. Tester Contract

New invariant module `tests/invariants/src/brand_reveal_spec_contract.rs` (BRV1):
`test_brv1_adr_records_the_owner_decisions`, `test_brv1_motion_doc_section_twelve_is_normative`,
`test_brv1_spec_maps_every_matrix_row`, `test_brv1_prototype_is_self_contained_and_opens_on_v17`. No existing test
is modified: the existing motion invariants (`ui_motion_spec_contract`, `remote_motion_contract`) only require
phrases to be present, and the old ADR line and sections 1 to 11 are untouched.

## 5. Auditor Constraints

1. The old Motion System ADR line is not edited (its needles are pinned by UIM-S1); the new ADR amends it by
   reference. Met.
2. The prototype makes no network request (no font link) and contains no personal path. Met, pinned by BRV1.
3. Repository-relative paths only, English only. Met.

## 6. Implementation

- `AI/DECISIONS.md`: ADR 2026-12-07 "Start-Up Brand Reveal (V17 "Pinwheel Exit") in soos-gui and the soos-remote
  Web App".
- `Docs/UI_MOTION.md`: section 12 (exception scope, behaviour, wall-clock timeline of 13 steps, drawing rules).
- `AI/architect_spec_brand_reveal.md`: design for PR 2 and PR 3, matrix rows, owner questions.
- `Docs/prototypes/brand_reveal_prototype.html`: the reviewed prototype (every version, opens on V17).
- `Docs/GUI_APPLICATION.md` section 5.5 and `Docs/REMOTE_COMPANION.md` motion bullet: pointers.
- `AI/VERIFICATION_MATRIX.md` component `brand-reveal`; `AI/BACKLOG.md` section "Start-Up Brand Reveal".
- `tests/invariants/src/brand_reveal_spec_contract.rs`, registered in `tests/invariants/src/lib.rs`.

## 7. Candid Review

First independent review (fingerprint `2f873dae…`): APPROVED with three non-blocking findings, all fixed before
the push: (1) `Docs/UI_MOTION.md` 12.2 said the 1.25× intro speed covers steps 1 to 3; it covers steps 1 to 7, as the
spec and the prototype do; (2) step 13 now says the daemon switch settles into its real state, never "on" when the
daemon is not active (truth first, 12.1); (3) the prototype no longer breaks on a non-numeric `?v=`. The fixes change
the fingerprint, so a second, fresh review ran: CHANGES_REQUESTED for one MAJOR finding, the new invariant module was
not rustfmt-formatted (`cargo fmt --all` applied, formatting only); its suggestions were applied too (12.1 now names
the web `visibilitychange` skip the spec already had; the prototype clamps a negative `?t=`). A third, fresh review
produced the final `AI/candid_review_report.md`.

## 8. Verification Results

- `nix develop -c cargo test --locked -p soos-invariants --all-features brv1`: 4 passed.
- Full gate through `./save.sh` before the push (fmt, clippy, workspace tests, cargo-deny, candid layers).

## 9. Known Limitations / Follow-ups

- PR 2 (`soos-gui`) and PR 3 (web app) implement the sequence; BRV12 is the owner device check after PR 3.
- Q1 and Q2 of the spec need the owner's answer before PR 2 and PR 3 are approved by the plan evaluator.
- The Android app is out of scope (owner decision 5).

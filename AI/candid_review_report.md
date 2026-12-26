# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `fix/logo-single-shape`
- **Base (merge-base)**: `58ce053b`
- **Reviewed-Diff-Fingerprint**: `a31a2904794279c629a09f3d6d50a8adffee7c1bc6edcef929e8134238371a69`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_logo_single_shape.md`, `AI/walkthroughs/488_logo_single_shape.md`, `Docs/GUI_APPLICATION.md`, `Docs/REMOTE_COMPANION.md`, `Docs/assets/MANIFEST.toml`, `Docs/assets/screenshots/gui-{guided-enrollment,live-inspection,profiles}.png`, `Docs/prototypes/ui_motion_prototype.html`, `android/app/src/main/res/drawable/ic_launcher_{foreground,monochrome}.xml`, `crates/gui/src/{app,brand}.rs`, `crates/gui/tests/it/theme_tests.rs`, `crates/remote/assets/{icon.svg,index.html}`, `packaging/desktop/io.github.soos_security.soos.svg`, `tests/invariants/src/{brand_logo_contract,desktop_metadata_contract,lib,remote_brand_contract}.rs`

## 1. Executive Summary

Second review. The first one (fingerprint `db3ce337…`, APPROVED) left one minor finding and two suggestions; all three are fixed. Git blob ids show that five files changed since then and every other file is identical: the walkthrough number (486 to 488) in the walkthrough, the decision register and the matrix, and two module comments (`crates/gui/src/brand.rs`, `tests/invariants/src/desktop_metadata_contract.rs`). No code, drawing or test logic changed, so the geometry measurements of the first review, repeated below, still apply.

The change replaces the wordmark (six abutting shapes) and the icon (four abutting shapes) with drawings that have no abutting edges. It touches vector data, one layout constant, tests, documentation and three screenshots. No authentication, PAM, IPC, daemon or script code changes.

The new geometry was compared with the old one by a separate rasterizer written for this review. The silhouette is preserved and the icons are identical. No finding remains.

Run again on this diff: `cargo fmt --all -- --check`; clippy with `-D warnings` and all tests of `soos-invariants` (1745 passed) and `soos-gui` (all passed), all features; `scripts/candid_review.sh` (passed).

Not verified: the full workspace test gate, the `soos-remote` test suite (the author reports it green), `cargo deny` (not installed), rendering in a real browser, an Android build or phone (LOG5 is correctly marked pending), and the walkthrough's statement that PNG icons rendered from the old and new drawings differ by at most 1 level (`rsvg-convert` is not installed). The Figma file is outside the diff.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- `theme_tests.rs`, GUX5: expected width 514/64 becomes 512/64; `polylines.len() >= 6` becomes `== 3`. The drawing changed by owner decision (ADR 2026-12-26). The new check is exact, so stricter. Justified.
- `remote_brand_contract.rs`, RMC-S51: view box and paths now pin the one new path exactly. Justified.
- `remote_brand_contract.rs`, RMC-S52, and `desktop_metadata_contract.rs`, DSK4: blue square plus exactly the two pale spikes, instead of pale square plus four blue shapes. Same strictness. Justified.
- `STAR_SPIKE_PATHS` moved unchanged to `brand_logo_contract.rs`; the tile star checks still use it.
- New: LOG1, LOG2, LOG3 (`brand_logo_contract.rs`) and LOG4 (`theme_tests.rs`).
- No test removed or ignored, no tolerance added to an existing check.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Wordmark silhouette, old (scaled 512/514) against new, 8 x 8 samples per unit: 0.08 of 32,768 square units differ, nowhere thicker than 0.375 unit. PASS.
- Winding mistake that fills or empties a spike: nonzero and even-odd fills are identical, so the result does not depend on the renderer's rule. PASS.
- Half-turn symmetry: no sample differs. The new path also equals the start-up reveal contours (`crates/brand-reveal/src/geometry.rs`) with no sample different, so the hand-off from the reveal to the header does not change shape. PASS.
- Icon: old and new blue areas identical; both Android paths identical to the old icon, under both fill rules. PASS.
- Missed copies: a search of the whole repository for the old numbers finds them only in frozen historical specifications, the decision register, the new documents and the LOG2 deny list. PASS.
- Header width: `app.rs` reserves 512/64, the ratio of `WORDMARK_VIEWBOX`. The web page sizes the mark by height with automatic width. PASS.
- Screenshots: manifest hashes match the files; old and new pictures differ only in rows 0 to 43, the header band. PASS.

### PAM Concurrency & Deadlines

Not touched. PASS.

### Panic Safety & Fail-Closed

`brand.rs` changes constants and comments only; `flatten`, `map_shapes` and `rasterize` are unchanged and handle one shape with three subpaths. PASS.

### Test Integrity & Anti-Weakening

- LOG4 against a plausible wrong drawing: abutting quarter shapes, a stretched view box, or a filled spike break the exact 0/255 checks, the half-turn check, or the LOG1 path equality. PASS.
- LOG1 compares the Rust commands with the web path number by number, so the copies cannot drift. PASS.

### Memory, Bounds & Secrets

No allocation, file or log change. The SVG files carry no script or external reference (still tested). PASS.

### Supply Chain & Automation

No dependency, workflow or script change. PASS.

### English-Only Policy

All additions are in English. PASS.

## 4. Detailed Findings & Action Items

None open. Fixed since the first review:

- **[MINOR]** walkthrough number 486 was also used by `feat/ir-lamp-drive`: now 488, which no local or fetched remote branch uses.
- **[SUGGESTION]** `tests/invariants/src/desktop_metadata_contract.rs:6`: the comment no longer names `Icon_logo.svg`.
- **[SUGGESTION]** `crates/gui/src/brand.rs:4`: the long comment line is rewrapped.

## 5. Final Verdict

**VERDICT: APPROVED**

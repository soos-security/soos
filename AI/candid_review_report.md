# Candid Review Report

- **Date**: 2026-12-26 (third review; replaces the one of `a31a2904…`)
- **Target Branch**: `fix/logo-single-shape`
- **Base (merge-base)**: `aa86b661`
- **Reviewed-Diff-Fingerprint**: `63cc07a4da8299f7e74cf9e621528a9e91ca049615f940f468502d4841fb07ad`
- **Audited Files**: the whole diff at `7dbaf82b` (24 files): decision register, matrix, spec, walkthrough 488, `Docs/`, the
  three GUI pictures, the Android drawables, `crates/gui`, `crates/remote/assets`, `packaging/desktop`, `tests/invariants`

## 1. Executive Summary

The wordmark and the icons become drawings without edge-to-edge shapes. The new drawings were rendered against the old ones
with a small program written for this review: the silhouette is kept and every copy is the same. The merge of main lost
nothing. One MINOR finding: three documents still say that `./setup.sh` draws welded contours, which #998 ended.

## 2. Test Changes

- GUX5 (`theme_tests.rs`): width 512/64 instead of 514/64; exactly 3 subpaths instead of at least 6. Stricter.
- RMC-S51 (`remote_brand_contract.rs`): exactly the one new path in the new view box. Same strictness.
- RMC-S52 and DSK4 (`desktop_metadata_contract.rs`): the blue square and exactly the two pale spikes, instead of the pale
  square and four blue shapes. Same strictness.
- `STAR_SPIKE_PATHS` moved unchanged to `brand_logo_contract.rs`.
- New: LOG1 to LOG3, LOG4. No test removed, ignored or loosened. The drawing changed by owner decision (ADR 2026-12-26).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Old and new wordmark at 4096 x 512: 10 of 2,097,152 pixels differ by more than 32 levels, the leftover step of 0.16 unit that
  the spec names → PASS.
- Nonzero and even-odd rules give the same picture, so a renderer cannot fill a spike by mistake → PASS.
- The new wordmark equals the contours of the start-up reveal (at most 2 levels), so the hand-over to the header fits → PASS.
- Old and new icon at 96, 180, 192, 408, 512 and 2032 px: at most 1 level apart, so the PNG files stay right. At 45 and 33 px
  they differ by up to 63 levels, the removed joints → PASS.
- Both Android marks equal the old ones; the default fill rule of a vector drawable is nonzero → PASS.
- No product file holds the old numbers any more; the header reserves the new width, the page sizes the mark by height → PASS.
- Merge: main's changed lines and the branch's are each unchanged. `AI/DECISIONS.md` holds both ADRs of 2026-12-26, only the
  conflict markers were removed → PASS.
### PAM Concurrency & Deadlines
- Not touched → PASS.
### Panic Safety & Fail-Closed
- Constants and comments only in `brand.rs` → PASS.
### Test Integrity & Anti-Weakening
- See section 2 → PASS.
### Memory, Bounds & Secrets
- No allocation, file or log change; the SVG files hold no script or reference → PASS.
### Supply Chain & Automation
- No dependency or script change; the three digests of `Docs/assets/MANIFEST.toml` match the pictures → PASS.
### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `AI/DECISIONS.md:330` item (3), `AI/architect_spec_logo_single_shape.md:24`,
   `AI/walkthroughs/488_logo_single_shape.md:28`: they say that `./setup.sh` already draws welded contours. The merged #998
   removed `scripts/setup_logo.awk` and draws a pixel logo. Somebody who looks for that copy will not find it. Say that
   `./setup.sh` has its own pixel logo.

Not checked: any cargo command (the author runs the tests); a browser; an Android build or phone (LOG5); the `web-*.png`
pictures, which still show the old drawing as walkthrough 488 says; `cargo deny`.

## 5. Final Verdict

**VERDICT: APPROVED**

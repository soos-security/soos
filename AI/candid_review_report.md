# Candid Review Report

- **Date**: 2026-12-26 (fifth review; replaces the one of `a682fbfd…`)
- **Target Branch**: `feat/gnome-lock-designs`
- **Base (merge-base)**: `309fc5b8` (the merge of `2053e2bb`, which holds `origin/main` `58ce053b`, is staged and not committed)
- **Reviewed-Diff-Fingerprint**: `0da0309396df24e2ff6a9d56d7403e053a2a6f084c773167e51a1c9bb1446d9e`
- **Audited Files**: the 55 files of the patch. Read in full: every change since `d7d3ba4f` except
  `AI/audits/2026-12-24/**` and walkthrough 481, which are byte for byte those of `origin/main`. The design files of
  `d7d3ba4f` that did not change since then rest on the fourth review and on the runs below.

**Fingerprint after the merge commit.** Once the merge is committed, the merge-base becomes `58ce053b` and the same
tree gives `4235b39debc2d91ba52f657a22130066dd77d65851bc6a2a540a6d499f3b1117` (computed by `candid_subagent.sh` in a
scratch clone holding that commit). That diff is this one without the 14 files already in `origin/main`, so this
review covers it too. The pre-push hook and CI will ask for that value.

## 1. Executive Summary

No defect was found. The merge took each side unchanged: the logo files equal `2053e2bb`, the design files equal
`d7d3ba4f`, and `AI/DECISIONS.md` keeps both ADRs of 2026-12-26 with no line lost. The banner draws the welded logo with
sharp edges and no joint. No unlock path, input, spawn, timer or signal changed.

## 2. Test Changes

- `lockscreen_gnome_contract.rs` (LKG8): follows the one-shape `WORDMARK`; still compares every number and letter with
  `brand.rs`, and now also pins one path, the width 512 and the stroke of whole pixels. Stricter.
- `remote_brand_contract.rs` (RMC83, RMC84), `desktop_metadata_contract.rs` (DSK4), `theme_tests.rs` (GUX5): pin the
  new drawing instead of the old one, by owner decision (ADR "The SOOS Logo Is One Welded Shape"). Exact comparisons
  stay exact; GUX5 goes from "at least 6" to "exactly 3" subpaths.
- New: `brand_logo_contract.rs` (LOG1-LOG3), LOG4.
- The card assertions removed from `lockscreen_gnome_contract.rs` belong to `d7d3ba4f` and were justified in the
  fourth review (spec section 7).
- No `#[ignore]`, `should_panic` or tolerance was added.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Old and new wordmark compared at 524,288 points (0.25 unit apart), widths matched: no difference; winding numbers are
  only 0 and 1, so no renderer can fill a spike or a crossing by mistake: PASS.
- Old and new Android mark at 64,516 points: no difference; it is the exact complement of the two icon spikes: PASS.
- Banner in the real shell at 2560 and at 1920 pixels wide (both give the island an odd width): straight edges go from
  background to full in one pixel, the joints of S and O and of the star show no line: PASS.
- Logo against the line below it for the whole range of scales (0.5 to 2): no overlap: PASS.
- Other copies of the old drawing: none left in a product file; the KDE card uses the two-spike star: PASS.
- README pictures: only the header band changed, digests match `MANIFEST.toml`: PASS.
### PAM Concurrency & Deadlines
Not touched: PASS.
### Panic Safety & Fail-Closed
The new banner code runs in the constructor that already falls back to the notice; the injected faults still leave the
banner and the notice: PASS.
### Test Integrity & Anti-Weakening
See section 2: PASS.
### Memory, Bounds & Secrets
No new input, file or log: PASS.
### Supply Chain & Automation
No dependency, workflow or script change since `d7d3ba4f`: PASS.
### English-Only Policy
PASS.

Runs: `soos-invariants` 1755 passed, `soos-gui` all passed, `soos-remote` all passed, `soos-lock-eyes` 38 passed,
`cargo fmt --check` clean, clippy with `-D warnings` clean on `soos-invariants`, `soos-gui` and `soos-lock-eyes`,
`scripts/gnome_lockscreen_check.sh` 105 checks and RESULT ok (and again on a scratch copy at 1920 x 1080),
`scripts/candid_review.sh` passed.

One clippy run first failed with "could not find `design` in `soos_lock_eyes`". The cause is the shared `target`
directory: it holds builds of that crate made from the logo branch, which has no `design.rs`. With an empty target
directory the same commands pass, so it is not a defect of the diff.

## 4. Detailed Findings & Action Items

1. **[SUGGESTION]** `AI/walkthroughs/488_logo_single_shape.md`, section 5 — it still lists the GNOME banner's own copy of
   the logo as left to do; this merge does it. Walkthrough 484 says so, so nothing is wrong, only out of date.

Not covered: GNOME 45 and 47 to 51, X11, HiDPI and fractional scaling, the logo on a real lock screen (LKD12 pending), an
Android phone (LOG5 pending), a browser rendering of the page and icons, `cargo deny` (not installed), and the full
workspace gate.

## 5. Final Verdict

**VERDICT: APPROVED**

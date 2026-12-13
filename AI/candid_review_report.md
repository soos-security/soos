# Candid Review Report

- **Date**: 2026-12-13
- **Target Branch**: `fix/locate-maps-link-ios`
- **Base (merge-base)**: `1c9f8151`
- **Reviewed-Diff-Fingerprint**: `fd4b7d8454eda3c97bb6e5f55470c59fca9522b0ef0501e24185b9345080f2d2`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/415_locate_maps_link_ios.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/remote/assets/app.js`, `crates/remote/tests/it/locate_server_tests.rs`,
  `tests/invariants/src/remote_companion_contract.rs`,
  `tests/invariants/src/remote_cross_browser_contract.rs`,
  `tests/invariants/src/remote_locate_contract.rs`

## 1. Executive Summary

The "Open in maps" tap handler of the locate block (`openLocateInMaps()` in `app.js`) now
navigates to `https://maps.apple.com/?ll=<p>&q=<p>` when `browserCapabilities().homeScreen`
(`"standalone" in navigator`) is true, and keeps `geo:<p>?q=<p>` otherwise. The link is still
built only on the tap, from the in-memory position, with six decimals, through the single
`window.location.assign(`. No server code, CSP or referrer policy changed. Three contracts
(LOC-S7, RMC-S8, RXB-S8) exempt exactly one constant line, once; two new tests (LOC-S10,
RLOC13) pin the new behavior. Docs, ADR amendment, matrix and walkthrough 415 are in place.
No CRITICAL or MAJOR finding.

## 2. Test Changes

Mechanical listing on `target/candid_diff.patch`:
- Removed/changed assertion lines (`^-` with assert/test markers): **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): **none**.
- Inline `mod tests` changes: **none**.
- Test files touched: `crates/remote/tests/it/locate_server_tests.rs` (doc comment range
  RLOC1–RLOC13, new `test_rloc13_...`), `tests/invariants/src/remote_locate_contract.rs`,
  `remote_companion_contract.rs`, `remote_cross_browser_contract.rs`.

Contract migrations (each justified by the ADR amendment of 2026-12-13 and matrix rows):
- **LOC-S7**: the forbidden-token loop now scans `checked = block.replacen(APPLE_MAPS_URL_CONSTANT, "", 1)`
  instead of `block`, and a new assertion requires that exact line to occur exactly once in the
  block. The exemption is the full literal line `const LOCATE_APPLE_MAPS_URL = "https://maps.apple.com/";`,
  removed once; any second https URL, any `//` elsewhere, `fetch(`, `href`, `src`, timers and
  storage are still banned. Narrow and justified.
- **RMC-S8** and **RXB-S8**: an additional `.replacen(APPLE_MAPS_URL_CONSTANT, "", 1)` after the
  existing APK exemption. A shared `pub(crate)` constant avoids drift between the three tests.
  Narrow and justified.
- I tried to break the narrowing: a duplicated constant line would leave one copy in the
  scanned text and fail the `https://` ban (and LOC-S7's `count() == 1`); a reworded constant
  (e.g. `http://maps.apple.com`) would not match the exemption and fail; a second Apple URL
  elsewhere would fail LOC-S10's `app.matches("maps.apple.com").count() == 1`. PASS.

## 3. Deep Reasoning Audit

### Logic & Architecture
- iOS Safari and every iOS browser (WKWebView) expose `navigator.standalone`, so
  `"standalone" in navigator` is true and the Apple Maps link is used. iPadOS in desktop mode
  still runs iOS WebKit with `navigator.standalone`, so the probe holds where a User-Agent check
  would fail (the UA claims macOS). PASS.
- Android Chrome, Firefox and Samsung Internet do not define `navigator.standalone`; the probe is
  false and `geo:` is kept. PASS.
- Home-screen web app (standalone): navigation to an out-of-scope origin is a user-activated
  top-level navigation from a click listener (`locateMapsButton.addEventListener("click", ...)`,
  synchronous handler), which iOS hands to Maps or opens in its in-app browser view showing the
  Apple Maps page. Not verifiable without a device; covered by the owner check LOC-H1
  (walkthrough 415 section 6). See SUGGESTION 2.
- URL shape: `?ll=<lat>,<lon>&q=<lat>,<lon>` with `toFixed(6)` numbers (digits, `-`, `.`, `,`):
  no encoding needed, no injection vector (values are numbers from the validated answer).
- Null position: the `locatePosition === null` guard precedes both branches (asserted by the
  LOC-S10 ordering check). PASS.
- Desktop Safari on macOS: if it also exposes `navigator.standalone` (recent Safari web-app
  support), it gets the Apple Maps link, which is strictly better than an unhandled `geo:`.
  Harmless, but the code comment "iPhone and iPad" may be imprecise. SUGGESTION 1.

### PAM Concurrency & Deadlines
- No PAM, daemon or Rust production code touched. N/A, PASS.

### Panic Safety & Fail-Closed
- No Rust production code changed. JS path has no new failure mode: a failed navigation leaves
  the coordinates on the page (unchanged behavior). PASS.

### Test Integrity & Anti-Weakening
- Section 2. LOC-S10 would fail against plausible wrong implementations: UA sniffing (banned
  tokens `userAgent`, `navigator.platform`, `maxTouchPoints`, `vendor` in the block), building
  the link outside the tap handler, a second navigation, missing null check, wrong query shape.
  RLOC13 checks the served bytes and that CSP keeps `default-src`/`connect-src`/`img-src 'self'`
  without `maps.apple.com`, plus `Referrer-Policy: no-referrer` and zero locator calls. PASS.

### Memory, Bounds & Secrets
- Privacy: tapping on iOS sends the coordinates (and the phone's IP) to Apple, as the map app
  under the original item (5) already learned them; this is a deliberate owner-initiated tap,
  consistent with the owner's "Open in maps" decision. The ADR amendment states "Apple then
  learns the position", and `Docs/REMOTE_COMPANION.md` says the phone's map app learns it and
  names the Apple link explicitly. `no-referrer` keeps the companion address out of the
  request. Nothing is fetched by the page itself (CSP unchanged). PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. N/A, PASS.

### English-Only Policy
- All added code, comments, docs, ADR text and walkthrough are English (non-ASCII characters
  are only typographic dashes, arrows and quotes). PASS.

### Tests run (shared target, under the build lock)
- `cargo test --locked -p soos-invariants` (full): 1425 passed, 0 failed (filtered run on
  `loc`, `rmc`, `rxb`: 247 passed).
- `cargo test --locked -p soos-remote --all-features --test it -- rloc`: 13 passed (RLOC1–RLOC13).

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/remote/assets/app.js:1438` — the comment says the probe identifies
  "iPhone and iPad WebKit"; desktop Safari may also expose `navigator.standalone` and then get
  the Apple Maps link. The outcome is benign (better than `geo:` on macOS); the comment could
  say "Apple WebKit (iPhone, iPad, possibly Mac Safari)". No change required.
- **[SUGGESTION]** `AI/walkthroughs/415_locate_maps_link_ios.md` section 6 — the owner check
  could add the home-screen (standalone) web app case explicitly, since out-of-scope navigation
  there behaves differently from the Safari tab.

## 5. Final Verdict

**VERDICT: APPROVED**

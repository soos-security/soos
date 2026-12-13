# Walkthrough 415 — "Open in maps" on iPhone: Apple Maps universal link

- **Date**: 2026-12-13
- **Issue**: GitHub #679 follow-up (locate merged in #816) — **Branch**: `fix/locate-maps-link-ios`
- **ADR**: 2026-12-12 "Locate the PC on Request From the Phone: a Narrow Exception to the
  No-Location Rule", amendment of 2026-12-13
- **Matrix criteria**: LOC-S7 (narrowed), LOC-S10, RLOC13; LOC-H1 still needs the owner's phone

## 1. Context

On a real iPhone, "Open in maps" failed with "Safari cannot open the page because the address is
invalid". `openLocateInMaps()` in `crates/remote/assets/app.js` navigated to
`geo:<lat>,<lon>?q=<lat>,<lon>`, and iOS has no `geo:` handler (every iOS browser is WebKit).

## 2. Change

- **`app.js`**: a constant `LOCATE_APPLE_MAPS_URL = "https://maps.apple.com/"` in the locate
  block; the tap handler picks
  `LOCATE_APPLE_MAPS_URL + "?ll=" + point + "&q=" + point` when
  `browserCapabilities().homeScreen` is true (iPhone and iPad WebKit, `"standalone" in navigator`,
  iPadOS in desktop mode included), `geo:` otherwise, and still navigates once through
  `window.location.assign(link)`. The point keeps six decimals and comes from the position held
  in memory; nothing is fetched.
- **Why the feature probe, not the User-Agent**: RXB-S6 (spec D-3) bans `userAgent` and
  `navigator.platform` in `app.js`. The `homeScreen` probe already words the iPhone push hints
  and needs no new detection.
- **No `geo:` failure fallback**: detecting a failed navigation needs a timer, which the locate
  block bans; the coordinates stay on the page to copy.

## 3. CSP check

The served CSP (`soos-companion-http` `MANDATORY_HEADERS`) is `default-src 'self'; script-src
'self'; style-src 'self'; img-src 'self'; connect-src 'self'; manifest-src 'self'; base-uri
'none'; form-action 'none'; frame-ancestors 'none'`. None of these governs a top-level
navigation, so the universal link opens; the page still cannot fetch, embed or load anything
from Apple. `Referrer-Policy: no-referrer` keeps the companion's address out of the request.

## 4. Contract changes (old → new)

- **LOC-S7** (`remote_locate_contract.rs`): old: the locate block (comment lines aside) contains
  no `https://` and no `//`. New: the same bans apply to the block with the single line
  `const LOCATE_APPLE_MAPS_URL = "https://maps.apple.com/";` removed once, and that line must
  appear exactly once. Every `geo:` assertion (only in the block, exactly once, inside the tap
  handler) and the single `window.location.assign(` are unchanged.
- **RMC-S8** (`remote_companion_contract.rs`) and **RXB-S8** (`remote_cross_browser_contract.rs`):
  old: `app.js` holds no `https://` except the APK fallback constant, removed once. New: the
  Apple Maps constant line is removed once too; every other ban is unchanged.

## 5. Tests

- `remote_locate_contract::test_loc_s10_apple_maps_universal_link_on_ios`: the Apple branch, its
  `?ll=`/`&q=` shape, the six-decimal point, the null check before it, one navigation, no
  User-Agent read, the URL only in the locate block, and the documentation.
- `locate_server_tests::test_rloc13_apple_maps_link_served_and_csp_unchanged`: the served
  `app.js` carries both branches, the served CSP and referrer policy are unchanged, and serving
  the page asks for no fix.
- The Playwright bench (`tests/browser`) has no locate spec; none was added here.

## 6. Owner check

On the iPhone: locate, tap "Open in maps", the Maps app opens on the position (LOC-H1). On
Android: the `geo:` chooser still opens.

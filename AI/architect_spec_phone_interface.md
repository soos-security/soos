# Architect Spec — New Interface of the Phone Page (GitHub #921)

Umbrella #904, companion of the desktop spec of GitHub #920. ADR "[2026-12-25] New Interface of the Phone Page" in
`AI/DECISIONS.md`; prototype `Docs/prototypes/phone_app_prototype.html`; page design for its readers
`Docs/REMOTE_COMPANION.md` section 2e; motion `Docs/UI_MOTION.md` section 14; matrix PHI1–PHI11. Sections 1 to 17 and
the two annexes are the approved ticket, so that the repository holds the whole contract; line numbers in them are those
of commit `309fc5b8`. Sections 13, 14 and 16 of the ticket (questions to the owner, delivery, "done when") live in the
issue only.

## 0. What the first pull request delivers

Everything that needs no new data from the PC beyond the yes-or-no fields of section 8, in the files of
`crates/remote/assets` and in `crates/remote/src/server.rs`:

| Part | Delivered | Later |
|---|---|---|
| Five tabs, sheets, light and dark, start-up, monitor, reach, tour of four pages, guide | whole | |
| Activity | the answer and the thread made of the attempts and of the offline periods (section 5.5 item 4) | locks, unlocks, methods, "since" and lost mode (P2) |
| Position | coordinates, "Copy", the two buttons of the map apps | the map (P3) |
| Corners of the bar | the table of the iPhones, the average elsewhere, `#r=` read by the page | `#r=` given by the Android app (P4) |
| Battery | the PC, as today | the phone, for the desktop app (P4) |
| Letters | the font of the system | Geist (owner, 2026-12-26) |

What the page says differently from the annexes, and why:

- Annex B gives the notice of a danger as `#9B2947` at 12 % and the border of the code field as the accent at 45 %. On the
  darkest band of the cascade the text of the first and the border of the second were under the contrast of section 11:
  the notice is `#E3D9E9` at 80 % and the border 65 % (light) and 60 % (dark).
- A browser without passkeys reads one sentence everywhere ("This browser cannot use passkeys, so sign-in, unlock, the
  camera view and every other protected action are off here"), also where Annex A has a second one for a PC that asks for
  a session: it is true in both cases, and one sentence is easier to recognise.
- The two dialogs that only read (the tour, the guide) close with Escape without a question. The sheets that ask do too:
  nothing was sent yet.
- The background is drawn under its own guard. A phone that has no memory left for a canvas shows the plain colour of
  the page, and the start-up still ends.
- What waits for the end of the start-up (the tour) runs once every listener is gone, so the gesture that skips it never
  reaches the tour.

New answer of the PC (`GET /api/auth/state`, only with a web session): `lock` and `locate` (`allowed`, `off` or
`tailnet_only`) and `camera_while_unlocked` (yes or no), each for the network the request comes from. A caller without a session gets the answer of before, byte for byte (PHI1–PHI3).

## 1. Goal

Replace the single long page of cards with the design approved by the owner on 2026-12-24 and 2026-12-25: five tabs, one clear answer per screen, the look of the desktop app, on iPhone and Android, light and dark. No function is lost, no protection is relaxed, and the page stays as light as it is today when it is idle.

### Owner decisions this design applies

| Subject | Decision |
|---|---|
| Structure | tabs PC, Live, Protect, Activity, Settings, plus the sign-in and "Link this phone" screens |
| Start-up | **D, "the curtain"**: the bands of the locked PC light up and fall into the cascade, about 3.5 s, a touch skips it |
| Background | the cascade of the desktop, flat, still once the start-up is over. Nothing is drawn behind the logo |
| Appearance of tiles | a slow, pure fade, glass first, then the text. No movement |
| The PC | drawn as a monitor whose bands shut when it is locked and fall into curves when it is open |
| Volume of the ring | **3, "the reach"**: thirteen arcs leave a bell and go as far as the finger pushes them; when the PC rings they follow the real tone |
| Corners | **2, "the bar follows the phone"**: the tab bar takes the curve of the screen of each phone |
| Activity | the answer first ("2 attempts, still locked"), then the thread of the day |
| Position | shown on a **map in soos colours, on OpenStreetMap data, downloaded by the PC and never by the phone**, with buttons to open a map app and to copy. This replaces decision Q4 of 2026-12-12 (#679), "no embedded map and no third-party tiles" |
| Confirmations | sheets of the page, then the passkey |

## 2. What must not change

1. **The Content-Security-Policy stays byte for byte the same** (`crates/companion-http/src/http.rs:278`): no inline style or script, no `data:`, no `blob:`, no other host. The page never loads anything from anyone but the PC.
2. **`soos-remote` opens no Internet socket.** The unit keeps `RestrictAddressFamilies=AF_UNIX AF_NETLINK` (`packaging/soos-remote.service:15`) and the crate keeps no HTTP or TLS client in its tree (RMC-S2, RMC-S33, RMC-S35, ROA-S1).
3. **Nothing is optimistic.** "Locked" and "Unlocked" are shown when the PC says so. After "Lock now", or after the passkey of an unlock, the button is off with the waiting mark and the line says "Asked. Waiting for the PC…". The bands, the large state and the message come only with the status. After 5 s (`LOCK_CONFIRM_UI_MS`, `UNLOCK_CONFIRM_UI_MS`) the page says that the PC did not confirm. `unlock_unconfirmed` keeps waiting and is not a failure (#612).
4. **The passkey policy is untouched**: unlock, camera, ring, lost mode, position, disarming and the alarm threshold ask for a fresh check every time; locking, arming and stopping a sound do not. `userVerification` stays `required`.
5. **The question before the passkey stays** for unlock, camera, ring and lost mode; the position, disarming, the threshold and signing out gain one. It changes from the box of the browser to a sheet, with guarantees at least as strong (section 5.4): no request leaves before the button of the sheet.
6. **A position is never stored, logged, pushed or put in an address of ours.** It lives in the memory of the page and is erased, with its map, by the next request, by signing out, by the end of the session and when the page goes, as today (`clearLocatePosition`).
7. Automatic sign-in, session length, number of sessions, lockout, Funnel rules, one-time enrolment code, stop of the camera when the page is hidden, push only through `soos-push-sender`: unchanged.
8. **No reading of the browser's identity** (`navigator.userAgent`, `platform`, RXB-S6). No storage except what exists: the flag of the tour in the page (PTR-S1) and the one number of the service worker (PSQ8).
9. Text goes to the page through `textContent` only.
10. **A visitor who is not signed in learns nothing new**, from the Internet or from the tailnet: `GET /api/status` keeps its exact five fields and an anonymous Funnel caller still gets exactly `{"mode":"funnel","authenticated":false}`.
11. Every feature that is off on the PC keeps its place and says so, without a button: "Off on this PC. It can be turned on in soos on the PC, in Settings." Nothing is offered that cannot work.
12. Commands, fingerprints and coordinates stay selectable.

## 3. Design language

| Token | Light | Dark |
|---|---|---|
| Glass of a tile | `#EDF1FF` at 81 % | `#101820` at 79 % |
| Edge of a tile, 1 px inside | white at 50 % | white at 12 % |
| Sheet and tab bar | `#EDF1FF` | `#18222E` |
| Text / second text | `#101820` / `#2B3950` | `#EDF1FF` / `#C0CAE0` |
| Accent | `#0047BB` | `#A9C4FF` |
| Refusal and danger | `#9B2947` | `#FF9DB4` |
| Good / to watch | `#0F5A34` / `#7A4300` | `#7FE0A4` / `#FFCF87` |
| Cascade, from top to bottom | `#0047BB`, `#E59BDC` at 67 %, `#EDF1FF` | `#00317F`, `#4D3563`, `#1B2430` |

- Type: Geist 400, 500, 600 (section 9). Text 15/21, small 14/19, title of a tile 21/27, row title 15.5/21, large state 40/44. Never under 12 px.
- Corners 12.5 px, bar 17.5 px, sheets 26 px. Buttons at least 52 px high, every target at least 44 px.
- Tiles 16 px from the edges, 10 px apart, inner margin 16 px. They scroll inside a frame with rounded corners, so nothing slides under the logo.
- On a tablet, a computer or a phone lying down, the tiles, the bar and the sheets keep one centred column of 480 px at most, as today (`style.css:352`), inside the safe areas; the cascade fills the window.
- `theme-color` is `#0047BB` in light and `#00317F` in dark, two `meta` with `media`, so that the bar of the browser has the colour of the top of the cascade.
- Shared colours have the same names and values in `crates/gui/src/theme.rs` and `style.css` (RMC-S44, extended with the new names; no old value changes). The sizes 12.5, 17.5 and 26 px belong to the phone: they get their own names and their own check, because RMC-S44 compares whole numbers only, and `--r-card` keeps its 20 px.
- Every other colour, measure and formula is in Annex B. Every transparent value is listed there, and nowhere else is one allowed.

## 4. Motion

| Event | Behaviour |
|---|---|
| Start-up | the curtain, see below |
| Change of tab (Fondu) | text out in 100 ms, glass plates glide to their new size in 340 ms, text in, 170 ms. The new tab starts at its top; a tap on the open tab goes back to its top |
| Sheet | 400 ms from the bottom, veil 300 ms |
| Lock, unlock | the bands of the monitor, 900 ms, only after the PC has confirmed |
| Reach | the arcs follow the finger; when it rings, cycle of the real tone of `crates/ring/src/tone.rs` (460 ms: 70 "pi", 25 pause, 320 glide, 45 pause; 1 s to rise), 46 ms of delay from one arc to the next. The drawing loop sleeps as soon as nothing moves |
| Small movements | listed in Annex B, with their times |

**Curtain** (seconds): the logo fades in at 0.15, at 42 % of the height and 1.58 times its size; the light climbs in the bands from 0.2 to 1.15, from the centre column outwards, 0.06 later for each band; the bands fall into their curves from 1.05 to 2.6 while the logo flies to its place from 1.1 to 2.25; tiles from 1.85, 0.15 apart, 1.05 long, their text 0.22 later; the tab bar 0.15 after the last tile; the line under the logo from 2.4 to 3.0. The logo is the one of the header, so nothing is swapped at the end. One clock drives everything: a slow frame counts for 0.12 s at most, so it delays the end and never cuts it.

Kept from today: a touch, a key or the wheel skips, and that gesture never reaches a button; nothing plays with reduced motion, in a hidden page or on a return from the history; hard cap of 12 s on the real clock (`REVEAL_HARD_CAP_S`, the same constant as the desktop, RBR-S3); everything is removed at the end. The curtain plays over whatever screen comes first (PC, sign in, link). If the answer of the PC changes that screen while it plays, it ends at once. The automatic passkey (#893) leaves without waiting for it and ends it when its window opens; the first tour opens after it, and skipping it never closes the tour nor marks it as seen.

**At rest nothing moves**: no frame, no new poller, and no timer beyond today's one per second, which only rewrites the age of the status and turns the page to "Unreachable" after 45 s without news (`STALE_UI_MS`). Only a countdown (ring, camera, alarm) or a waiting mark may repaint more.

With reduced motion every change is immediate, and every drawing is still there, still.

## 5. Behaviour of the screens

Annex A gives each screen, state and sentence. These rules hold for all of them.

### 5.1 Tab bar

- **Activity** carries the number of attempts not looked at yet (`unacknowledged_wrong_password` + `unacknowledged_locked_out`), in wine, read as "3 to look at". The same number is on the last tile of PC. It goes with "It was me".
- **Protect** carries the same mark while the intruder alarm rings or flashes, so no warning hides behind a tab. The state of the alarm is asked again when an `alerts` event arrives and when Protect opens, without a new poller.
- The bar is hidden on the sign-in and link screens.

### 5.2 When something cannot be read

- **The PC does not answer**: the page never shows an old state as current. The last tile of PC is not shown; Live, Protect and their buttons are off with "The PC does not answer."; Activity keeps its last list under "Last answer at 18:55" and never says "still locked", "Locked since" or "Unlocked since"; Settings keeps what it last read. The page tries again by itself, with longer and longer pauses, only while it is visible and unreachable.
- **The PC answers but cannot read its session** ("Unavailable"), or nobody is signed in: "Try again" or "Lock now" as they apply; lost mode stays offered, as today (`app.js:646`), because it only adds a restriction.
- **"All quiet" and "Nothing to report"** are written only when `GET /api/alerts` says `active`, up to date and watching the lock screen. Otherwise the page says what is missing.
- **On your own network without a session** (`session_required: true`, `session: false`, also right after "This phone is linked"): the five tabs show everything that can be read. The first action that needs a session opens "Sign in to soos" with "Sign in to act on your PC", then comes back to the same place; nothing is sent by itself.

### 5.3 Lines and messages

Each function has its own line under its button, read aloud, where the answer of the PC stays until the next action. The message at the bottom lasts 2.4 s and is only for a success or for "The check was cancelled". It never carries a refusal. Every refusal the server can answer keeps its own sentence.

### 5.4 Sheets

- `<dialog>` elements opened with `showModal()`: the browser keeps the focus inside, makes the rest inert, and closes them with Escape and with the back gesture of Android. The full-screen camera and map close with the same gesture.
- The button works only once the sheet stands still and at least 0.5 s after it opened, and only for a press that starts on it; a repeated key never confirms; the focus starts on "Cancel". One sheet at a time, never opened by itself (except the first tour). A test for a double tap and one for a held key.
- It closes without sending anything when the page is hidden, when the session ends or when the state of the PC changes. One case is decided apart (independent review, 2026-12-25): a passkey check that already runs goes on when the page is hidden or the PC is silent, because on a phone the window of the passkey itself can hide the page; its answer is a new act of the person.
- The passkey is asked for inside that same press. "Cancel", Escape and a tap outside really stop the check: the page passes the signal of an `AbortController` to `navigator.credentials.get` and `create`, and an answer that arrives after "Cancel" is thrown away without a request to the PC. One test per action.
- `frame-ancestors 'none'` and `X-Frame-Options: DENY` stay.

### 5.5 Activity

1. **The answer.** Attempts always come first: "2 attempts, still locked", "2 attempts, then unlocked at 18:41", then "Unlocked since 18:41", "Locked since 18:41", "Nothing to report". One wine band per attempt over the bands of the monitor, twelve places; beyond twelve the number in the title is the real one.
2. **"It was me"** is the acknowledgement of today (`POST /api/alerts/ack`, for exactly the attempts on screen, no passkey), offered as long as the number of section 5.1 is not zero, in every state of the PC. Nothing is erased: the attempts leave the answer and the marks and stay in the thread for 24 hours, marked "Seen", so a stolen session cannot hide them (#563). When new attempts came in between (`stale_view`), the page shows the fresh list and says "New attempts since then. Look at them first."
3. **The thread**, newest first: a wide blue line when the PC was open, a thin pink line when it was locked, dots when it was off or asleep. Time that nobody recorded is an empty gap, never a locked or an open line. One line per period when the PC was open, off or asleep, one for the present state, one per attempt.
4. **Before P2** the page has no time for the lock state: it writes "3 wrong passwords" / "The last one at 19:12, on the lock screen. The PC is locked now.", and the thread holds the attempts and the offline periods only.
5. A time or a method that the PC does not know is not written. Locks and unlocks are information, never proof: any program of the account can change them (`LockedHint`), they never hide an attempt, never stop an alarm and never decide anything, and the page says so once.

## 6. The map (P3)

| Step | Who | What |
|---|---|---|
| 1 | phone | asks for the position, with a passkey, exactly as today. The answer does not change, so a map that fails never hides the position |
| 2 | phone | works out the 2 x 2 squares nearest to the point, zoom 14, and asks the PC for them: `POST /api/locate/map`, three small integers in the body (zoom, then x and y of the north-west square), never in an address |
| 3 | `soos-remote` | own file, own action header, same-origin check, web session on the tailnet too, over Funnel the rule of the position (`locate_funnel`), `404` when the map is off, one audit line with the outcome only; checks the bounds and the rate, passes the integers to the fetcher over a local socket, and treats its answer as untrusted: size, time, fixed format |
| 4 | `soos-map-fetch`, new system service, one instance per user, sandbox of `soos-push-sender@.service` plus `LimitCORE=0`, `MemorySwapMax=0`, `MemoryMax=`, `TasksMax=` and a stop after ten idle minutes | answers only its own account, checks zoom, range and rate again, builds the address itself, downloads the vector squares over HTTPS (one allowed host, no redirect, no proxy, GET only, every address that is not public refused after the name is resolved), decodes them inside its sandbox, and returns a small drawing: water, parks, buildings, roads by class, names |
| 5 | phone | draws it on a canvas in the colours of soos |

- Setting `locate_map` in `remote.toml`, off by default, refused at start without `locate = "on_request"`, turned off with it; its row "Show a map" is in the Settings of the desktop app (#920) and arrives with P3.
- Shown before the first use and next to the switch: "OpenStreetMap sees the public address of this PC, that it runs soos, when you ask, and which squares you ask for: 1.6 km wide in France, up to 2.4 km at the equator. Never the exact position."
- Limits, counted after unpacking: 2 MiB per square, 4 s each, 8 s in all, 256 KiB for the drawing, 40,000 points, bounded layers, shapes and text; one request at a time, one per 10 s. The answer goes out in pieces, each under the 2 s write limit, as the camera view does. Names lose control and text-direction characters. Every failure is one fixed word, without an address or a square in the log.
- **Cache.** The usage policy of the vector service asks programs to keep the squares they download; the decision of 2026-12-12 says that a position is "never cached, stored, logged or pushed", and the squares are a rough position. Rule: memory of the service only, 8 MiB at most, never on disk, erased when the service stops (ten idle minutes), when the switch is turned off and at sign-out of the desktop session. The ADR of P3 amends item (4) of ADR 2026-12-12 in these words, and quotes the policy as it reads on the day (own User-Agent naming the project, visible credit, no bulk download, no guarantee of service).
- The address of the map server is a setting of the service, writable by root only, one host at a time, because the policy asks that a change of address needs no new version.
- "© OpenStreetMap" is always visible on the map, and one line in Settings names the licence as plain text: "Map data: OpenStreetMap contributors, Open Database License, openstreetmap.org/copyright".
- Moving or zooming never asks for other squares: the view never leaves the four it has (Annex B).
- The decoder is its own small crate, `forbid(unsafe_code)`, bounded, tested with broken input and fuzzed.
- Buttons under the map: on iPhone and iPad "Apple Maps" (`https://maps.apple.com/?ll=<lat>,<lon>&q=<lat>,<lon>`, as today) and "Google Maps" (`https://www.google.com/maps/search/?api=1&query=<lat>%2C<lon>`); on other phones "Open in maps" (`geo:`, as today, the app the person chose) and "Google Maps". The address is built only when the button is pressed, by one function with one `window.location.assign`. Above them: "Your position goes to the app you choose." These buttons come with P1.

## 7. Corners of the bar

The bar is 16 px from the left and right edges, like the tiles, and `max(16px, env(safe-area-inset-bottom) - 18px)` from the bottom, which is the same 16 px on an iPhone. `--rc = max(17.5px, screen radius - 16px)`. Only the corners near the corners of the screen follow it: the two bottom corners of the bar take `--rc`, the two top ones stay at 17.5 px. The blue mark has 12.5 px corners, except its bottom left corner on PC and its bottom right corner on Settings, which take `max(12.5px, --rc - 5px)`. Sheets and the panel of the map: 26 px at the top, `max(26px, --rc)` at the bottom.

| Where | Radius of the screen |
|---|---|
| Browser tab, tablet, computer, phone lying down | none to follow, 17.5 px |
| soos app for Android, Android 12 or later | exact, read by the app (`RoundedCorner`) and given to the page in the fragment of the address (`/#r=47`), which never reaches the server |
| iPhone, home-screen app, upright | table by screen size in the style sheet: 375x812 41, 414x896 40, 390x844 47, 428x926 53, 393x852 55, 430x932 55, 402x874 62, 440x956 62, 420x912 62, square screens 0, any other size 55. Only under `@supports (-webkit-touch-callout: none)` and `display-mode: standalone` |
| Other phones, home-screen app | 40, an average |

No web page can read this value; the last two rows are close, not exact. The table is written as media queries, so no script reads the phone.

`#r=`: a whole number from 0 to 80, one or two digits, anything else is ignored; used as a number only; left in the address so that a reload keeps it; kept nowhere else. It is never sent with `#enroll=`, whose exact form does not change (`app.js:1758`, PPF3): on that first opening the average is used. `app.js` checks the number and hands it to `scene.js`, the only file that writes a style.

## 8. New data the PC must give

| Need | Today | Addition | Privacy rule |
|---|---|---|---|
| Is locking allowed from here; can the position be asked; is the map on; is the camera allowed while unlocked | only known by a refusal (`lock_disabled`, `lock_tailnet_only`, `404`) | yes or no in `GET /api/auth/state` (P1), for the network the request comes from | only for a caller who holds a web session. Everybody else gets exactly the answer of today. Amends item (2) of ADR 2026-12-12 for signed-in callers only |
| Since when it is locked or open | not sent, and not known: the PC looks at the lock only while a page is open (decision of 2026-10-05) | `since` in `GET /api/activity` only (P2). When the history is on, the PC also looks every 5 s with no page open. The time is sent only when it has watched without a break since that change | web session; no name, no session number |
| Locks and unlocks of the day, with their method | nothing keeps them | `GET /api/activity` (P2): `{state, since, watching_since, events: [{kind, time, method}]}`, 64 events at most | first read route that needs a web session on the tailnet too, because it tells when the owner is in front of the PC; over the Internet it follows the wrong-password alerts; no score, no account name, no phone name; an unlock by `sudo` is not an unlock |
| Method of an unlock | the daemon knows face, arrival, tap and key (it gives a key the same reason as a face, `hwkey_unlock.rs:653`); `soos-remote` knows its own; nobody knows a typed password for certain | recorded by the daemon when it says yes, one word each for face, arrival, tap, key and plain stick, for the lock screen only, given only to the account the socket shows (P2) | "Unlocked" without a method when it is not known. Never "with your password" as a fact |
| Lost mode is on | never said, on purpose (decision of 2026-12-23, #908, LMV14 to LMV16) | yes, no or unknown in `GET /api/auth/state` (P2), read from the latch like `soos-admin lost-mode status`, never through the unlock permit | web session, on the tailnet too; never in the status, never for a visitor. An unlock still answers `403 unlock_disabled` only. Owner decision D |
| Battery of the phone, for the desktop app | nothing, and the desktop app can read nothing from `soos-remote` | sent by the page only, while it is open (P4): `POST`, own action header, web session, 0 to 100 and charging yes or no, once a minute at most. Kept with its time in one 0600 file of the private folder of `soos-remote` under `$XDG_RUNTIME_DIR` (memory, gone at sign-out) | the desktop reads only that file and shows nothing when the value is older than 15 minutes. iPhone and Firefox do not give it: nothing is sent. No battery code in the Android app, whose only request stays its heartbeat |

A field name of the status may not contain `uid`, `session`, `seat` or `name` (`session_tests.rs:454`). Every addition is a new optional field or a new route: an older page keeps working with a newer PC and the other way round. On a PC without `rp_id` no web session can exist: `GET /api/activity` answers `403 passkeys_not_configured` and the tab shows wrong passwords and offline periods only.

**History file** (only if the owner chooses it, decision A): 0600, written through `soos-companion-state`, 48 hours, checked when it is read too, without an account name. "Forget everything" asks for a fresh passkey with its own purpose and leaves one line, "History erased at 18:41"; it never erases wrong-password alerts. The switch "Remember who opened this PC" is a row of the Settings of the desktop app, group Alerts, and arrives with P2.

## 9. Architecture

| Piece | Role |
|---|---|
| `index.html` | the five panels, the bar, the sheets, the icons. One page, no router, no address per tab. No new id is created by script; the tabs are a `nav` with `aria-current`, the panels are hidden by a class |
| `scene.js` (takes the place of `reveal.js`) | drawing only, on canvas or on elements of the markup, in two marked parts. **The curtain** keeps every ban of RBR-S4 to S8 and S11: one canvas, nothing read from the app, no text drawn, nothing at all with reduced motion. **The drawings** (cascade, monitor, reach, map, glass plates of the tiles, blue mark of the bar, opening of a row) have their own contract with an exact list: they read the listed data attributes and the values `app.js` hands to them by a function call, and write only the names and the credit of the map, never a state. It asks the network for nothing. It is the only file that writes a style, by script and never in the markup, so the policy header does not change |
| `app.js` | the logic of today, kept function by function: about sixty functions are read by the contracts. It gains tabs, sheets, the thread and the map request, and still has no `.style.`, `.animate(` or `requestAnimationFrame` (RMO-S8) |
| `style.css` | tokens, one dark block, one reduced-motion block; every new CSS function is Baseline widely available or has a fallback, as in `style.css:1175-1215` |
| `sw.js` | unchanged, except the tap on a notification: it brings the open page to the front and asks it to show Activity (a message with one fixed word), or opens `/#activity`. The page reads this fragment like `#enroll=`: exact word, removed at once, anything else ignored. Still no `fetch` handler |
| Geist | one file with the Latin letters, their accents and the signs of the page, served by the PC. A name that needs any other character, for example on the map, is written entirely in the font of the phone (with the map, part 3; until then only the letters that Geist lacks). The style sheet names Geist only under a class that `app.js` adds once it runs, with `font-display: swap` and no preload: over Funnel without a session a third request at the same time is refused (`503 busy`), not queued. The licence (OFL 1.1) is in `LICENSES/`, outside `crates/remote/assets`, and named with the copyright inside the font file itself, which goes wherever the program goes |
| `soos-activity` (`crates/activity`, P2) | pure: changes, join with a method, limits, view |
| `soos-map-protocol`, `soos-map-tiles`, `soos-map-fetch` (P3) | local messages, decoder, sandboxed service. Only the last one has a network client |

**The position and the drawing.** The position never leaves its marked block of `app.js` except in these ways: three small integers to the PC for the map; two offsets inside the squares and a radius, handed to `scene.js` by a function call and erased with the position; and, on a tap, the address of a map app or the clipboard. It is never in a data attribute, an address of ours or a log.

**Cache of the font.** `MANDATORY_HEADERS` stays byte-identical (RSH-S6, RLC-S6) and goes with every answer but one: a `200` with the content type of the font, which only that file has and whose name carries the hash of its bytes. It has the same lines with `Cache-Control: private, max-age=31536000, immutable` in place of `no-store`, never both. Tests check the head of the font, of refusals and of the other files.

`crates/remote/src` holds 17,758 lines out of 20,000 (BL7): every new domain goes in its own crate, with its page and its entries in both workspace trees. `soos-activity` and `soos-map-protocol`, which run inside `soos-remote`, join the list of crates checked for the companion (`REMOTE_FAMILY_SRC_DIRS`). `soos-map-tiles` and `soos-map-fetch` do not, because that list forbids network types and a User-Agent: they get their own contract, on the model of `push_sender_system_contract.rs`.

## 10. Performance budget

Measured on the current page first; both series go into the pull request.

| Measure | Limit |
|---|---|
| Weight of a first load without the font | 260 kB (today 224 kB) |
| Font | 30 kB, downloaded once |
| Requests before the page is usable | 3 besides the page, as today; the font is not one of them. A refused font leaves the font of the phone until the next opening |
| Idle page, visible | no frame, no timer beyond today's one per second, no new poller |
| Start-up and change of tab | 60 frames per second on a phone of 2021, no frame above 32 ms |
| Scroll | no blur, no filter; the glass is a flat colour |
| Time to the first real state on screen | not above today; the curtain never delays a request |
| `soos-remote` with the history on and no page open | one reading of the lock every 5 s, no measurable processor use over 10 minutes |

## 11. Accessibility

- Real tabs with focus handling; sheets as in 5.4, focus given back; `select` gets the focus ring it lacks today.
- `main` is no longer a live region (with tabs it would read a whole page at each change): only the state, the line of each function and the message at the bottom are. The lines rewritten each second (age of the status, countdowns of the ring, the alarm and the camera) stay out of them; only the start and the end are announced.
- Contrast 4.5:1 in both themes against the darkest and brightest band behind the glass, computed by a test. Nothing said by colour alone.
- Zoom allowed; large text of the system respected; a text for the monitor, the reach, the thread and the map.
- A disabled button is the same button at 42 % opacity, and the line under it always says why it is off. This replaces "a grey fill, never a faded copy" (section 2e of `Docs/REMOTE_COMPANION.md`).

## 12. Contracts that change

The project forbids weakening a test. About 225 checks touch this page. No rule on behaviour, privacy or security is relaxed. A test that fixes a text, a file name, a list or a size that this design replaces is migrated in the test phase, even when the rule behind it stays: only that text, name, list or size changes, old and new assertion side by side in the pull request, with at least the same strength.

| Contract | Today | Becomes |
|---|---|---|
| RMC-S44, S45, S46, S47 | 25 colours, 55 roles, no transparency, contrast of fixed pairs | the new names added; the exact transparent values listed; contrast computed against every colour that can be behind |
| RMC-S49, S50, S51, S54, RXB-S8, RMO-S12, RAC8, `reveal_asset_tests.rs`, `routes_tests.rs` | two scripts, 30 ids, 10 labels, system font, 12 files, their order | two scripts (`scene.js`, `app.js`), the new exact list, exactly one font from our own address, 13 files |
| RMC-S52, S53 | two stars in the page, one browser colour | the mark kept in the icons; one colour per theme |
| RMO-S1 to S4, S6, S8, S9 | motion values, shadows, `window.confirm`, exact list of five delays of `app.js` | new exact values; the list gains the next try after a failure and the end of the short message |
| RMO-S7, S10, S11, PTR-S8, S9, UIM-S2 | sections that fade in, star of a waiting button, lists in steps, focus rule, elements of the tour | the fade of the tiles, the waiting mark (5 s limit kept), no steps, the focus rule with `select`, the tour in a sheet |
| RMC-S18, RXB-S3, RMO-S9, UIM-S5, `test_rmc_unlock_is_opt_in_and_documented` | the box of the browser before the first request; "Unlock now" | the button of the sheet before the first request; RXB-S3 looks for the sheet, or it would check nothing; "Unlock the PC"; `Docs/UI_MOTION.md` line W3 |
| RBR-S1 to S11, BRV rows of the web | V17 and its constants | the curtain and its constants; skip, cap, reduced motion, removal keep their checks; the second part of `scene.js` gets its own exact list |
| LOC-S7, S10, RLOC13, RMC-S8, ROA-S3 | no map in the block, one maps button, one `geo:` link, two https addresses in `app.js` | the buttons of section 6 with their exact addresses, three https addresses; one drawing area; ROA-S3 also reads `scene.js`; the ways out of section 9 and no other |
| RMC-S30, S38, S43, RLC-S6, RAN-S6, RJA11, HWK45, ROR12, ROA-S4, RBS-S4, PPF1, PPF2, ATW3, RNG rows on the look, ITA texts, PTR-S5 to S7, RPV | exact words of buttons, refusals, cards and the pairing landing | the new words, exact; a sentence that does not need to change keeps its words; every refusal keeps its meaning and every ban stays |
| RXB-S7, RLC on the full screen | `:has()` rules of the status tile; Portrait and Landscape | the fallbacks of the new classes; the new meaning of the two words (Annex A) |
| Exact answers: `session_tests.rs:406`, `harness.rs:649`, `server_tests.rs:683`, `battery_server_tests.rs:244`, `auth_server_tests.rs:424`, `camera_server_tests.rs:161`, RAC9 | exact keys of the status, sign-in and camera answers | the status does not change; each new optional field added to its exact list, and a test answer for each new route in `tests/fixtures` |
| RSH-S6, RLC-S6, the `no-store` checks of `companion-http` and `remote` | every answer carries `no-store` | every answer except the font, checked by name; the policy header stays pinned on both |
| RMC-S4, RBS-S6, SPL2 | exact list of the crates used by `crates/remote` | `soos-activity` (P2) and `soos-map-protocol` (P3) added, nothing else |
| `test_rmc_poller_runs_only_while_a_stream_is_open`, RMC11 (P2) | no reading of the lock without an open page | the same when the history is off; a slow reading when it is on |
| RTSR1 (P2) | list of the routes that need a session on the tailnet | `GET /api/activity` added |
| LMV14, LMV15, LMV16 (P2) | lost mode answers `unlock_disabled` and no other handler reads it | the refusal stays; the one field for a signed-in caller added to the list |
| PPF6, ATW3 (P4) | address opened by the Android app, word for word | the same with `#r=` and one or two digits, never with `#enroll=` |
| `tests/browser`, RPW-S3 | seven spec files with fixed titles; cards visible at load; words, selectors and times of today | a step that opens the tab; each line that states an old word, card or start-up is rewritten one by one with at least the same strength; no check may pass only because a file name or a time is old (`reveal.spec.mjs:45`, `:293`, `:463`); new checks for tabs, sheets, thread and map |

LOC-S1, LOC-S3, LOC-S5 and RMO-S5 stay as they are.

**ADRs.** One new ADR for P1 amends those of 2026-10-06 (look), 2026-10-07 (headers, for the font), 2026-10-13 (motion, box of the browser), 2026-10-17 (tour) and 2026-12-07 (start-up). The ADR of P2 amends 2026-10-05 (reading of the lock), 2026-12-12 (sessions on the tailnet) and 2026-12-23 (lost mode); the ADR of P3 amends 2026-12-12 (position); P4 touches the launch address only. Old lines are not edited (UIM-S1 and BRV1 check their words).

## 15. Defects fixed on the way

1. The ring card stays on the sign-in screen: `showLogin` hides the other cards of the app but not this one (`app.js:560-595`).
2. After a failed return to the page nothing tries again until the next change of app. Worse, when the last answer is less than 45 s old, `renderUpdated` puts the old "Locked" or "Unlocked" and its buttons back within a second, as if they were current (`app.js:707-718`).
3. The position refused over the Internet shows "Locate refused (403)"; `misdirected_request` has no text.
4. The position card is offered even when the function is off.
5. On the tailnet without a session, the first protected action says "Your session ended" to someone who never signed in.
6. `resume()` runs twice at each load, so every request is sent twice.
7. A browser without passkeys is told that locking still works on your own network (`app.js:199-200`). Since #751 this is wrong on every PC set up with `scripts/setup.sh`: the tap leads to a sign-in screen whose button is off. The sentence, RXB-S3 and section 2i of `Docs/REMOTE_COMPANION.md` change together.

## 17. Out of scope

Linking a phone without Tailscale (#915, which starts after this rework; the "Link this phone" screen leaves room for it), other languages, a native iPhone app, notifications of locks and unlocks, ending lost mode from a phone, live tracking of the PC, several PCs in one page, a map that moves beyond its four squares.

# Annex A. Screens, states and sentences of the phone page

Texts in quotation marks are final. A sentence of today that is not replaced here keeps its words (`crates/remote/assets/app.js`, `index.html`). "Wine" is the colour of refusal and danger.

## Header

The logo, 138 x 17 px, 4 px below the safe area. Under it a line as wide as the logo, 2.5 px thick, shows the link with the PC: `#3DDC84` connected, `#EDF1FF` at 53 % while connecting, `#FF8FA8` when the PC does not answer, `#EDF1FF` at 33 % before the app. The colour changes in 300 ms. It is a decoration: the state is always written.

## PC

| Large state | Line under it | Monitor |
|---|---|---|
| "Locked" | "Active session" | bands shut, padlock on a pale square of 46 px |
| "Unlocked" | "Active session", "Active session, idle for 4 min", "Inactive session" | bands open in curves |
| "No session" | "Nobody is signed in on the PC" | dark, no bands |
| "Unavailable" | "The PC answers, but its session cannot be read" | dark |
| "Unreachable" | "Off, asleep or without network" | dark |
| "Connecting" | "Reaching your PC" | dark |

**Battery of the PC**, at the right: level and one word, "On battery", "Charging", "Full", "Plugged in", "Plugged in, not charging", "Low, on battery" (wine, 20 % or less and not plugged in); "Battery unknown" without a number when the PC cannot read it; nothing on a PC without a battery, when the option is off, and while the page has no live stream, so an old level never looks current.

**Main button**, one: "Unlock the PC", "Lock now" or "Try again". Line under it:

| Case | Line |
|---|---|
| at rest | "Updated 3 s ago" |
| asked | "Asked. Waiting for the PC…" |
| no confirmation after 5 s | "The PC did not confirm. Check that it is really locked." / "The PC did not confirm the unlock." |
| no answer | "Last answer at 18:55" |
| `unlock_enabled: false` | button off, "Unlocking from a phone is turned off on this PC." |
| no passkey | button off, "No passkey is registered yet" |
| locking not allowed from here | button off, "Locking from a phone is turned off on this PC." / "Locking works only on your own network." |
| `403 unlock_disabled` | "Unlocking from a phone is turned off on this PC, or lost mode is on." With the field of section 8 (P2): "Lost mode is on. Only the password opens this PC." and the button off |
| any other refusal | the sentence of today for that word |

**Last tile**, opens Activity: "3 failed passwords" in wine / "Last at 19:12, on the lock screen"; "All quiet" / "No failed password to look at"; otherwise the sentences of the table of Activity.

## Live

| State | Title / text | Button |
|---|---|---|
| Ready | "See through the PC" / "{Two minutes} at most. The camera light of the PC turns on, and nothing is recorded." The duration is written from `max_view_s` | "Start the view" |
| Starting | "Starting the camera…", the closed bands stay until the first picture, then part to the left and right | none |
| Live | "Camera of the PC" / "The camera light of the PC is on. Nothing is recorded."; label on the picture "Live, 1:59 left" | "Stop the view", full screen |
| The PC is unlocked and refuses it | "The PC is unlocked" / "The camera view works only while the PC is locked, so nobody is watched at their desk." | "Lock the PC" |
| Off | "Off on this PC. It can be turned on in soos on the PC, in Settings." | none |
| Not reachable from here | "The camera view works only on your own network." | none |
| Busy | "A camera view is already open on the PC." | none |
| Browser that cannot show it | `CAMERA_UNSUPPORTED_TEXT` | none |
| No session, no answer | "Nobody is signed in on the PC." / "The PC does not answer." | off |

The end says why: stopped, time over, page hidden, or one of the eleven sentences of `CAMERA_REASONS`. Leaving the tab stops the view, as hiding the page does today.

**Full screen**: the button or a tap on the picture, Enter or Space; left with the cross, a tap, Escape, the back gesture, and always when the view ends; a fixed layer where the browser has no full screen, as on iPhone; "Stop" always at hand. "Landscape" turns the picture by 90 degrees so that it fills a phone held sideways, "Portrait" shows it as the camera takes it. These words are the opposite of today's (`camera-portrait` is the turned picture): labels, class, section 2f of `Docs/REMOTE_COMPANION.md` and the checks change together. The choice is kept for the next view, in memory only.

## Protect

One row per function, one open at a time. Every row is there even when its function is off.

| Row | Closed line |
|---|---|
| Find my PC | "It rings at the volume you choose"; "Ringing, 24 s left"; "The intruder alarm is ringing"; "Off on this PC" |
| Locate this PC | "Only when you ask, never stored"; "Position found at 19:42"; "Off on this PC" |
| Intruder alarm | "Off", "Armed", "Armed, but it cannot ring now", "Starting", "Ringing, 22 s left", "It went off, the screen flashes" |
| Lost mode | "Only the password opens the PC"; "On, sent at 19:42" (only "On" after a reload, with the field of P2) |

**Find my PC.** "Volume" and its value in percent, 1 to 100, 60 at first: the reach is a drawing over a real range field with name, value and keyboard. Durations "5 s", "15 s", "30 s" (chosen at first), "1 min", "2 min". "Ring the PC"; "Starting the ring…"; "Ringing on the PC speakers, 24 s left" or "Ringing on the current output, 24 s left"; "Stop the ring"; "Stopping the ring…". Volume and duration cannot be changed while it rings. At the end "The ring stopped", or `RING_RESTORE_FAILED_TEXT`. The fourteen refusals of `RING_REASONS` under the button. "With headphones plugged in, the PC rings in the headphones." When the intruder alarm rings, `GET /api/ring` says so too: the row offers no second stop button.

**Locate this PC.** Before: "One position, shown here only. The PC must be on and online: a closed lid or a switched-off PC cannot answer." / "Locate this PC". After the passkey: "Looking for the position, up to 15 seconds" with the waiting mark. Then the picture of the map (P3), the coordinates with six decimals, "Within 35 m, today at 19:42", "Copy", "Your position goes to the app you choose.", the two buttons of section 6, "Ask again", "In case of theft, give this to the police. Do not go there yourself." Or the exact reason: "No position within 15 seconds. The Wi-Fi of the PC may be off."; no location service on the PC; refused by the location service; no usable position; a search already running; "Please wait a few seconds before asking again"; "The position can be asked only on your own network." (`locate_tailnet_only`, no text today); "The PC sent an unreadable position".

**Intruder alarm.**

- "Armed" is written only when the PC says `watching: true`. Otherwise "Armed, but it cannot ring now" and one of the seven reasons of `INTRUDER_REASONS`. A saved setting that the PC could not read is said too: "The saved setting could not be read. The alarm is treated as off."
- "Wrong passwords before it rings" / "Counted on the lock screen only", 1 to 10 with − and +. "Save 4 wrong passwords" appears only when the number was changed; a number not saved is never used, not even by arming, and a refresh does not erase it. "Wrong passwords so far: 2" when there are some.
- "Arm the alarm" (no passkey), "Disarm the alarm" and the number (passkey), "Stop the sound" (no passkey, leaves it armed).
- Ringing: "Someone typed 3 wrong passwords on the lock screen. The PC rings at full volume." Flashing: "The sound is over. The lock screen flashes until you disarm the alarm or unlock the PC."
- Off: "It rings for 30 seconds. A closed lid or a switched-off PC cannot ring." Armed: "Disarming stops the alarm. It never unlocks the PC."
- Function off (`intruder_alarm = false`): "Off on this PC. Settings, Protection, in soos on the PC says how to turn it on."

**Lost mode.** Before: "Locks the PC at once and refuses the face, the phone and the security key. It stays on after a restart. Only an administrator can end it, on the PC." / "Turn on lost mode". After: "Face, phone and security key no longer open this PC. The screen is locked." / "An administrator ends it on the PC. It cannot be ended from a phone, so a stolen phone cannot either."

## Activity

**The answer** (with the data of P2; before it, section 5.5 item 4):

| Case | Title / text | Buttons |
|---|---|---|
| Locked, attempts since it was locked | "2 attempts, still locked" / "Wrong passwords on the lock screen at 19:12. The PC has been locked since 18:41." and, when there are older ones, "1 more before that, with sudo." | "It was me", "Arm the alarm" (opens the alarm row and arms nothing by itself; "See the alarm" when it is armed; left out when it is off on this PC) |
| Attempts, then an unlock | "2 attempts, then unlocked at 19:20" / "Opened with your face." | "Not you? Lock it" (locks at once), "It was me" |
| Locked, only older attempts | "1 attempt to look at" / "With sudo at 14:03." | "It was me" |
| Locked, nothing waiting, watched the whole time | "Nothing to report" / "Locked since 18:41, and nobody typed a wrong password." | none |
| Locked, watched only since a moment ago | "Nothing seen since 18:41" / "This PC was not watching before." | none |
| Open | "Unlocked since 18:41", "Unlocked since yesterday" / "Opened with your face." | "Not you? Lock it" |
| Nobody signed in | "Nobody is signed in on the PC" | "It was me" when attempts wait |

| `GET /api/alerts` | Text instead of "Nothing to report" and "All quiet" |
|---|---|
| `disabled` | "Wrong passwords are not recorded on this PC" |
| `starting` | "The PC is still reading its journal" |
| `unavailable` | "Wrong passwords cannot be read" and one of the five reasons of `ALERT_REASONS` |
| `active`, `lock_screen: not_configured` | "The lock screen is not monitored on this PC, so soos cannot see attempts there. See `lock_screen_programs` in `remote.toml`." |

Attempts already counted stay shown in every case.

**The thread**, title "Today". Under each title "Until 17:06, 4 h 22 min", "42 min so far" or "just now"; from 48 hours, days. The five latest lines first, an attempt not looked at yet always among them; "Show everything" opens the rest of the day, then "Yesterday", then "Earlier" for older offline periods (the ten newest, whatever their age, as today), and becomes "Show less".

- Attempt: count, place ("On the lock screen", "With sudo", "At the login screen", "Elsewhere on the PC") and account ("your account", "root", "another account"); "2 attempts while locked out" when the account was locked out; "Seen" once acknowledged.
- Open: "Unlocked with your face", "Unlocked when you arrived", "Unlocked by tapping the paired phone", "Unlocked with a security key", "Unlocked with a USB stick", "Unlocked from a phone", "Unlocked from a phone, over the Internet", otherwise "Unlocked".
- Locked, present state only: "Locked".
- Offline: "Network lost", "Wi-Fi turned off", "Asleep", "Shut down or crashed". When the PC does not watch its network, or cannot read its history file, the two sentences of today (`app.js:1024`, `1041`).
- Last line: "soos keeps the time, the place and the count, never what was typed. Any program of your account can change the locks and unlocks shown here."
- Without a session: "Sign in to see who opened the PC" and the button; no conclusion is drawn from a list that could not be read.

## Settings

- **Notifications.** "Know at once when someone tries a password on your PC." / "Turn on notifications". On: "Failed passwords, unlocks over the Internet, the intruder alarm and passkey changes.", with "the PC back online" only when it is on; "Last one delivered today at 19:12", with its present meanings (confirmed by the phone, accepted by the push service only, refused, not sent); "Send a test", "Turn off". "On" is about this phone: permission granted, subscription made with the key of this PC, accepted by the PC. When this cannot be known yet, neither "on" nor "off" is written. iPhone in the browser: "On iPhone they need the home-screen app." / "Tap Share, then Add to Home Screen, and open soos from the new icon." Every other reason of `app.js:174-198` and `1802-1812` keeps its sentence.
- **Devices.** "2 devices receive them": name of the push service ("Apple", "Android / Chrome (Google)", "Firefox (Mozilla)") and date, because the PC does not know the model. "One you do not know? Remove it on the PC, in Settings, Phone, or with `soos-remote push remove N`."
- **Passkeys.** Number, fingerprint, "synced" or "this device only", date. "One you do not know? Remove it on the PC, in Settings, Phone, or with `soos-remote passkeys remove N`." "Add a passkey" / "With the code shown on the PC", only when `enrollment` is true; over the Internet it opens the screen that explains why; without `rp_id` "Passkeys are not set up on this PC".
- **Discover soos** / "What this phone can do": the tour. **What each function does**: the nine explanations of today with their "Off:" sentence, where to turn it off, and "Show it", which opens the right tab. The six shared with the desktop stay identical on both sides (PTR-S5).
- **Source code**, licence line, map credit (P3).
- **Sign out** / "Your passkey opens it again", only when a session is open.

## Sign in and link

**Sign in**: monitor shut, "Welcome back" / "Your passkey opens the way to your PC." / "Sign in with your passkey". Line under it: "Face ID, fingerprint or screen lock", or why the person is there: "Sign in to act on your PC", "Your session ended, please sign in again", "Signed out", "The passkey check was cancelled or timed out", "The PC did not answer in time: check the connection and try again", or the reason of the PC. An automatic attempt refused by the browser or the person shows no error (#893).

**Link this phone**: monitor open, "Link this phone" / "The code comes from your PC. It works once, for five minutes." / code field, filled in after a scan / "Create my passkey", only when the code is complete. Under it: "On the PC: soos, Settings, Phone, Show the code. Or run `soos-remote enroll-code`." The refusals take the place of that line (`PASSKEY_REASONS`, `ENROLL_ERROR_TEXTS`). After any pairing link, and nowhere else, the link "Open in the soos app": the page does not know what phone it runs on. Opened from Settings, the screen has a way back. Success: "This phone is linked".

**Over the Internet**: "Link this phone" / "This page came over the Internet. To link this phone, connect Tailscale on it, with Tailscale DNS on, then scan the code again." / "Try again" / "Open in the soos app" / "Sign in with your passkey" for a phone that already has one.

## Sheets

| Action | Title / text | Button |
|---|---|---|
| Unlock | "Unlock the PC?" / "Its screen opens for anyone sitting in front of it." | "Unlock with my passkey" |
| Live | "Start the camera view?" / "The camera light of the PC turns on. {Two minutes} at most, nothing is recorded." | "Start with my passkey" |
| Ring | "Ring the PC now?" / "It plays a loud alarm at {60} % for {30 seconds}." | "Ring with my passkey" |
| Position | "Ask for the position?" / "The PC looks up where it is, once." | "Ask with my passkey" |
| Lost mode | "Turn on lost mode?" / "The PC locks at once. Only the password opens it, until an administrator ends lost mode on the PC." | "Turn on with my passkey" |
| Disarm | "Disarm the alarm?" / "The PC no longer rings after wrong passwords." and, when it is locked, "It stays locked." | "Disarm with my passkey" |
| Number | "Change the alarm?" / "It will ring after {4} wrong passwords on the lock screen." | "Save with my passkey" |
| Forget the history (P2) | "Forget everything?" / "The locks and unlocks kept on the PC are erased. Wrong passwords stay for 24 hours." | "Erase with my passkey" |
| Sign out | "Sign out?" / "This phone stops showing your PC until you sign in again. Its notifications are turned off." | "Sign out" |

All have "Cancel".

**Waiting for the passkey**, same sheet: titles "Sign in to soos", "Unlock the PC", "Start the camera view", "Ring the PC", "Locate the PC", "Turn on lost mode", "Disarm the alarm", "Change the alarm", "Add this device's passkey"; text `PASSKEY_PROMPT_TEXT`; waiting mark; "Cancel".

**Messages at the bottom**, 2.4 s: "The PC is locked", "The PC is unlocked", "The ring stopped", "Armed: 3 wrong passwords", "The sound stopped. Still armed", "The alarm is off", "It rings after 4 wrong passwords", "This phone is linked", "Position copied", "Test sent, look at your notifications", "Notifications are on", "Notifications are off on this phone", "The view is over", "The check was cancelled".

## Tour

Four pages, each with the monitor (locked, open, open, locked), four dots, "Next" and "Skip", then "Start" and "Close"; Escape closes it. It opens once by itself, after the first sign-in or at the first visit on your own network, never over the sign-in screen and never after a pairing link, as today.

1. "Your PC, in your pocket" / "See if it is locked, and lock it with one tap. This guide changes no setting."
2. "Unlock it from anywhere" / "Your passkey is asked every time. With a security key or lost mode on, the phone cannot unlock." When Funnel is off the title is "Unlock it from your phone".
3. "Find it, protect it" / "Make it ring, ask where it is, arm the alarm, or turn on lost mode."
4. "You decide" / "A message when someone tries a password. Each function can be turned off on the PC, in Settings."

## A browser that lacks something

Mandatory browsers stay Safari (iPhone, iPad, macOS), Chrome, Firefox and Samsung Internet; detection by features only (section 2i of `Docs/REMOTE_COMPANION.md`).

| Missing | What the page does |
|---|---|
| Passkeys | sign in, unlock, view, ring, position, disarm, number, lost mode and "Add a passkey" are off, with the sentence. When the PC asks for a session, no session can be opened either: "This browser cannot use passkeys, so it can only show the state of the PC", and no action is offered |
| Live updates (`EventSource`), or a stream refused by the PC (`503`) | the status is asked every 15 s, without the battery: today's fallback, not a new poller |
| Streamed download or picture decoding | `CAMERA_UNSUPPORTED_TEXT` |
| Notifications: private window, Brave, Edge on a computer, iPhone outside the home-screen app, permission blocked, older subscription, slow push service | the sentence of today for each case |
| A CSS function used by the new look | the same screen without the effect |

# Annex B. Drawings, colours, measures and times of the phone page

All values come from the approved design. Where a formula gives a position, a rounding of half a CSS pixel is accepted.

## 1. Colours that are not in section 3

| Use | Light | Dark |
|---|---|---|
| Line between rows | `#0047BB` 15 % | `#EDF1FF` 14 % |
| Main button, text | `#0047BB`, white | `#2362D6`, white |
| Danger button, text | `#9B2947`, white | `#9B2947`, white |
| Second button | white 40 %, border accent 42 % | white 8 %, border accent 42 % |
| Choice of durations, stepper | white 25 %, border accent 34 % | white 5 %, border accent 34 % |
| Notice / danger / to watch | `#0047BB` 8 % / `#9B2947` 12 % / `#C47700` 12 % | white 8 % / `#FF9DB4` 14 % / `#FFCF87` 14 % |
| Veil behind a sheet | `#0A1438` 50 % | same |
| Message at the bottom, text | `#0C1B45` 95 %, white | same |
| Labels on the camera, text | `#0C1B45` 78 %, white | same |
| Full screen of the camera | `#060B14` | same |
| Frame of the monitor / foot | `#101820` / `#101820` | `#05080D`, line of 1 px white 18 % / `#8A93A3` |
| Padlock: square, sign | `#EDF1FF`, `#0047BB` | same |
| Thread: open / locked | `#0047BB` / `#E59BDC` | `#6F9BFF` / `#E59BDC` |
| Thread: off | dots of 3 px, second text colour 60 % | same |
| Thread: number of attempts | white on `#9B2947`, ring of 2 px `#EDF1FF` | ring `#18222E` |
| Attempt band over the monitor | from `#9B2947` 0 % at the top to 100 % at 55 % | same |
| Reach: first arc, last arc, unlit | `#0047BB`, `#E59BDC`, accent 17 % | `#6F9BFF`, `#E59BDC`, accent 17 % |
| Bell of the reach | `#0047BB` | `#2461D8` |
| Battery | gradient `#0047BB`, `#7A6BD6` at 60 %, `#E59BDC`; low `#9B2947` | same |
| Code field | white 60 %, border accent 45 % | white 8 %, border accent 45 % |
| Shadow of a tile / bar / sheet | `0 8px 26px #0047BB` 14 % / `0 8px 30px #0047BB` 22 % / `0 -10px 50px #0A1C55` 40 % | same |

Focus: line of 3 px in the accent colour, 2 px away, with 2 px of white between.

## 2. Cascade of the background

- View box `680 0 1199 1449`, stretched to the window. Sky behind: vertical gradient from `#E59BDC` at the top to `#0047BB` at the bottom (dark: `#4D3563` to `#00317F`).
- Strip i from 0 to 5, painted in that order, q from 0 to 1 in 24 steps, a = 1 - q, h = 1449 + 100 i, h1 = 0.39797 h: x = 780 + 100 i - 900 q³, y = 3 a² q h1 + 3 a q² h + q³ h. The derivative is dx = -2700 q², dy = 3 a² h1 + 6 a q (h - h1). The outer edge is the point (x - dy/n x 100, y + dx/n x 100) with n = √(dx² + dy²). The strip fills everything from that edge to the middle.
- The six strips are mirrored about x = 1279.5. The centre column goes from 1180 to 1379.
- Each strip has its own vertical gradient over its height h (the centre column over 2050): the three colours of section 3 at 0, 67 % and 100 %. Hairline of 1 px, white 16 % (dark 9 %), except on the centre column.
- During the curtain, `o` from 0 (straight) to 1 (curves): X = 680 + 100 i, the point becomes (X + (x - X) o, y + (y / (1349 + 100 i) x 1500 - y)(1 - o)). The light of strip number n counted from the centre (n = 6 - i, centre 0) moves its gradient down by 1500 (1 - l), with l = 1 - (1 - s)³ and s = clamp((t - 0.2 - 0.06 n) / 0.95). `o` = cubic in and out of clamp((t - 1.05) / 1.55).

## 3. Monitor

- Tile with an inner margin of 7 px. Frame 5 px thick with corners of 12.5 px, screen 16 to 9.4 with corners of 8 px, foot 54 x 13 px, base 124 x 4 px.
- View box `0 0 2559 1449`, stretched. Strips i from 0 to 5, the right half mirrored about x = 1279.5. t = 0 shut, t = 1 open, m(a, b) = a + (b - a) t, x = 1280 i / 6, X = 680 + 100 i, Y = 1349 + 100 i. Path: `M m(x,X) -5 C m(x,X) m(500,700+40i) m(x,X-190) m(1000,Y-20) m(x,X-800) m(1460,Y) V2100 H1420 V-5 Z`.
- Gradient of strip i over 2318: `#0047BB` at 0, `#E59BDC` at (0.62 + 0.066 i) / 1.6, `#EDF1FF` at (0.9 + 0.12 i) / 1.6. Sky from `#E59BDC` to `#0047BB`. White hairline of 20 %. Same colours in both themes.
- Padlock: 46 px square, corners 12.5 px, sign 22 px. It fades in during 300 ms after 250 ms and leaves without waiting.
- Live: the same bands, shut, over the picture 480 to 362 with corners of 10 px; when the first picture arrives the two halves leave to the left and the right in 800 ms, `cubic-bezier(.5, 0, .15, 1)`.
- Activity: the same drawing, 112 px high with corners of 8 px, and twelve places for the attempt bands. n attempts take the places from 6 - floor(n / 2). Each band rises in 700 ms; when the tab opens, in 800 ms after 250 ms.

## 4. The reach

Field W wide and 96 px high, bell in a disc of 44 px at the left, 26 px from the top. Arcs i from 0 to 12 around (22, 48).

- s = (W - 70) / 12, level = (volume - 1) / 99, l = clamp(12 level + 1 - i, 0, 1).
- `a` is 0 at rest, rises to 1 in 1 s when the PC rings, and comes back at 3.2 per second. p = a l beat(t - 0.046 i).
- Radius r = 39 + i s + 2.5 p. Half angle min(0.72, asin(min(1, (37 + 5 p) / r))) radians, on the right side.
- Thickness 0.46 s (1 - 0.3 a l + 0.62 p), round ends. Colour: mix from the first to the last arc by i / 12. Opacity (0.16 + 0.84 l)(1 - 0.42 a (1 - p)). An arc with l under 0.02 is unlit.
- beat(u), period 460 ms: 0.5 sin(π u / 0.07) up to 70 ms, 0 up to 95 ms, sin(π ((u - 0.095) / 0.32)^0.55) up to 415 ms, then 0.
- The level follows the finger with 1 - e^(-26 dt). The loop stops when the difference is under 0.0008 and nothing rings. A step of the clock is 50 ms at most.
- The real range field covers the drawing from x = 52 px, transparent, `touch-action: pan-y`.

## 5. The map (P3)

| Part | Light | Dark |
|---|---|---|
| Land | `#E7ECFB` | `#17212F` |
| Small streets, 9 m wide | `#F6F8FF` | `#223044` |
| Roads, 19 m wide / their edge, 25 m | `#FFFFFF` / `#C3CFF2` | `#3A4B66` / `#101820` |
| Water | `#A9C1FB` | `#0A3A8C` |
| Parks | `#F1D3EE` | `#3B2C4B` |
| Buildings | `#D3DCF6` | `#26344A` |
| Names / on water / on parks | `#33445F` / `#0047BB` / `#7C3A74` | `#CFDAF0` / `#A9C4FF` / `#F0B4E8` |
| Pin | `#0047BB` | `#2461D8` |
| Circle of the real precision: 20 % inside, line of 1.5 px | `#0047BB` | `#A9C4FF` |

- Widths are in metres on the ground; a road never gets thinner than 1 px. Names: 12 px, weight 500, edge of 3 px in the colour of what lies behind (2 px on water).
- **In the tile**: still picture 216 px high, corners 9 px, the PC a little above the middle, 2.3 m per px. The credit "© OpenStreetMap" at the bottom left, 12/18 px, on the colour of the land at 82 %. The pin falls in 700 ms after 100 ms, the circle grows in 1.1 s after 250 ms.
- **Full screen**: opens from the tile in 560 ms, closes in 420 ms, `cubic-bezier(.4, 0, .15, 1)`, at once with reduced motion; the PC at 42 % of the height. One finger moves, with a short glide; two fingers, the wheel, a double tap, "+" and "−" (x 0.6 and x 1.67 in 300 ms) zoom around the place that was touched; "Back to the PC" returns. The panel at the bottom repeats the coordinates, "Copy" and the buttons of the map apps. The cross, Escape and the back gesture close it.
- **Edges.** The view never leaves the four squares: sliding stops at their edge. The scale on opening is 2.3 m per px, or less when the squares do not fill the screen (about 1.6 m per px in the worst case in France). Zooming goes from 0.5 m per px to the scale at which the squares still fill the screen.
- In light mode a strip in the colour of the header stays under the clock of the phone, because its text is white on iPhone (`black-translucent`, `index.html:7`).

## 6. Measures

| Part | Measure |
|---|---|
| Top of the tiles | safe area + 52 px |
| Tab bar | 70 px high, 5 px inside, tabs of 60 px, Settings 1.14 times as wide, icon 23 px with a line of 1.9 px, label 12.5/15 |
| Mark on a tab | 17 px high, 12 px digits, white on `#9B2947` |
| Large state | 40/44, letter spacing -0.045 em |
| Battery | figure 22/26, drawing 50 x 24 px with corners of 8 px |
| Row | at least 58 px, icon 22 px, arrow 18 px |
| Row of the thread | time 40 px wide, line column 22 px, locked line 4 px, number in a disc of 22 px, 58 px high plus 0.2 px per minute up to 44 px more, text 15.5/21 |
| Headline of Activity | 24/30 |
| Durations / stepper | buttons 44 px / 46 px |
| Buttons on the camera and the map | 44 px, corners 12 px |
| Code field | 56 px high, corners 14 px, text 22 px, letter spacing 0.09 em |
| Notice | corners 12 px, margin 11 x 13 px |
| Sheet | 16 px from the sides, inner margin 24, 16 and 16 px, 86 % of the height at most, then it scrolls |
| Message at the bottom | corners 14 px, 12 px above the bar |

## 7. Times

| Movement | Value |
|---|---|
| Row of Protect | opens and closes in 340 ms, arrow turns by 90 degrees in 300 ms |
| Glass plates | 340 ms |
| Blue mark of the bar, its corners | 360 ms |
| Bands of the monitor | 900 ms, cubic in and out |
| Waiting mark | bar of 132 x 3 px, a part of 44 px goes back and forth, 1.3 s each way |
| Message at the bottom | appears in 200 ms, stays 2.4 s |
| Press of a button | scale 0.975 in 120 ms |
| Level of the battery | 600 ms |
| Full screen of the camera | fade of 280 ms |
| Choice of a duration | 200 ms |
| Colour of the line under the logo | 300 ms |

Curve of the movements, unless said otherwise: `cubic-bezier(.22, 1, .36, 1)`. Curve of the fades of the start-up: `cubic-bezier(.4, 0, .4, 1)`. Flight of the logo: `cubic-bezier(.65, 0, .15, 1)`.

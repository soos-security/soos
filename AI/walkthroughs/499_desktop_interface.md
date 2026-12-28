# Walkthrough 499 — New interface of the soos app (GitHub #920)

Branch `feat/gui-interface-rework`. ADR 2026-12-25 "New Interface of the soos App". Spec
`AI/architect_spec_desktop_interface.md`. Look `Docs/UI_DESIGN.md`,
motion `Docs/UI_MOTION.md` section 13, drawings `Docs/SCENE_CRATE.md`, settings `Docs/SETTINGS_CRATE.md`, app
`Docs/GUI_APPLICATION.md` section 5. Matrix DUI1–DUI128.

## 1. What changes for a person

- The window has the look the owner chose: a cascade of light behind clear glass tiles, one grid, four tabs around the
  logo. Changing the page crosses the texts over 0.28 s; the glass never disappears.
- **Live** says what the analysis read in the frame on screen, or a dash. The score is large, with three reliefs behind
  it, and leaves with the face. An avatar turns with the measured pose.
- **Enrollment** raises one pipe of light per sample that the session holds; nothing covers the face.
- **Profiles** reads nothing before "Show profiles", so opening it asks for no password.
- **Settings** is new: eleven sections, a search field, every value that was read, and what each row needs. What the app
  could already change has its switch; the rest names the exact command.
- The **tour** has four pages instead of eleven. The long texts are behind "More" in Settings.
- The logo still opens the app, then the cascade lights up like the pipes of an organ. It can be skipped, turned off and
  played again. Reduced motion removes every movement.

## 2. How it is built

- `soos-scene`: the drawings as pure functions of numbers, `std` only, no allocation per frame after the first one.
- `soos-settings`: the closed catalogue of the settings and the state of each row, from the text of the files. The
  three programs that own the files read the texts of the page with their real parsers in their own tests (DUI51).
- `soos-gui-onboarding`: what the app reads and changes on this PC, moved out of `soos-gui` as it was.
- `crates/gui/src/interface/`: a page is a function of the state that returns what the person asked for (`Ask`).
  `app.rs` alone carries it out; `submit_task` stays the only door to a task and one administrator prompt is open at a
  time.
- No shader, no paint callback, no new dependency from outside the workspace.

Found on the way and corrected:

- egui takes one frame off every delay it is asked for: the background asked for 30 pictures per second instead of 20.
- `soos-remote` refuses `locate_funnel` without `allow_funnel`, and the app before could write exactly that. The page now
  has the position over the Internet turned off first, by the person. `keys_to_clear`, pinned by a test, is unchanged:
  its extension is a question to the owner.

An independent audit of the finished branch (Phase 3, read only, fresh context) found no way to open two administrator
prompts, no prompt without a click, no leak and no reachable panic. It found ten defects; each was reproduced by a test
that failed before its correction, except the two of the review script, which have their own:

- "Copy commands" joined steps that are opposites or a check to read first (seal then unseal the key; publish the page
  before the check of port 443). Each step now has its own "Copy" (DUI110).
- The camera stayed on while Profiles or Settings was shown, as in the app before, although the page said otherwise: the
  thread of the service preview went on asking, and the camera opened by the app itself had no standby (DUI111).
- After a new enrolment of the person being compared, Live went on comparing with the replaced template (DUI112).
- A camera that froze left its values, its box and its pose on screen; only the score left (DUI113).
- The score could belong to the analysis after the picture on screen (DUI114).
- Thresholds changed in `daemon.toml` while the app was open were not applied, and nothing said so (DUI115).
- A click on a switch just after its change asked for the same change again, with a second password (DUI116).
- `pkexec` 127 was always called a password that was not given (DUI37).
- The question before a deletion from a developer store spoke of this PC (DUI91).
- `scripts/candid_review.sh`: see section 3.

The independent reviews before the push (fresh context, raw diff only) found, and tests now hold:

- An administrator action started while the change of a setting ran was mistaken for that change: "Try again" repeated
  the wrong one, and the notice of its failure went away with the success of the other. Each of the two now remembers
  its own request (DUI37).
- `remote.toml` could still lose `allow_funnel` under `locate_funnel` when its values were not known on the page. The
  file is checked again just before it is written (DUI62).
- Several warnings came in with the page that holds them. A tile that holds a warning now stands whole on its first
  frame, on every page, in a section of Settings and in the tour too (DUI74, DUI87).
- The score tile could show the last number of the person before for a third of a second, and their curve for some
  seconds, when Live was opened again or when another person was chosen in "Compare with". It now starts again from
  nothing (DUI14).
- The question before closing did not say why a resume that was asked for before it had failed (DUI37).
- "Enroll now" of the tour could open what an earlier session had left (DUI116).
- Two sheets copied lines of a file and a command together. A command pasted in the file of the location service would
  make it refuse the whole file. What is copied at once now goes to one place (DUI110).

## 3. Contracts that changed

The list was approved with GitHub #920 (section 11). The rows marked "added" were found while building, on 2026-12-25:
section 11 names them too, and the owner approved them on 2026-12-26. Every other test is untouched. No row lost a guarantee: when the function under test left, the test follows the function that
draws the same thing now.

| Contract | Before | Now |
|---|---|---|
| GUX3 | `Metrics::for_width`: right column 250 to 300 points, margins 20 to 40 | `Grid::new`: exact values at the design frame; margin at least 20 and right column at least 250 points down to 900 x 600; never above the size of the design |
| GUX4 (added) | the switch of the header: on and `PauseDaemon` when active, off and `ResumeDaemon` when inactive, inert when not known or busy, "Waiting for authorization..." | the menu of the service: `Ask::Pause`, `Ask::Resume`, no button when not known or busy, "Waiting for the administrator password."; "paused" only for a pause made by this window |
| GUX8 | three tab names; old widgets draw in a bare context | "Live", "Enrollment", "Profiles", "Settings", exact; the new controls draw in a bare context |
| GUX9 (added) | passes of the false bold land on distinct whole pixels | weights are font families installed by `theme::apply`; no letter is painted twice, at 1, 1.25, 1.5 and 2 |
| GUX10 (added) | progress bar: no fill at 0, label readable | pipes: none stands at 0, exactly one per sample, sixteen at most, the waiting ones stay low |
| GUX11 | tiles shrink, then leave, before the card scrolls; the profiles column ends level | the decoration shrinks, then leaves, before a function loses its place, also under three notices; every column ends level |
| GUX12 | picture at least 500 x 350 at 1120 x 780, 450 x 300 at 900 x 600, 450 x 250 for a 16:9 enrolment | the same numbers on the real grid |
| GFP3 (added) | ids inside a card do not depend on what is drawn before | the same for every control and for the buttons of a dialog |
| GRE6 (added) | `render_status_banner` draws in a bare context | the card of `interface::feed` draws in a bare context, and its title and sentence are on screen |
| GMO7 | the panel of the daemon repaints only while busy | the bar asks for nothing over 120 frames in each state; the dialog that waits for the password only for the ambient repaint |
| GMO8 (added) | overlay colours from the last frame | the same, with the unit of the window and the verdict of the frame |
| GMO9 | no `Spinner` in two files; "Waiting for authorization..." visible | no `Spinner` in any source; the sentence of the dialog and the star visible, full and reduced motion |
| GMO11 | the pill slides between tabs | the pill fades in at its place in 0.2 s, nowhere else, goes on from what is on screen when interrupted, at once with reduced motion |
| GMO13 | the star tile turns when the daemon is paused | the line under the logo tells a confirmed state, whole on its first frame |
| GMO21 | a stat tile that flickers is whole within `T_SHORT` | the same for the score tile, and a refusal or a missing reading never fades, compared with a profile or not, during a change of page and the start-up too |
| GMO22 (added) | camera problems whole on their first frame, title in `WARN_TEXT` or `DANGER` | the same on the new card, for every error kind, title in the colour of a title; the strength is read from the colour, which is how egui fades a text. Each notice of the window has the same test (DUI74) |
| BRV2, BRV6 (frame counts of BRV6: added) | V17 to 9.5 s, switch of the header last | V17 to 8.0 s, then "Orgue" to 10.0 s, status line last; frame counts 590 to 610 and 630 |
| GLP2, GLP3, GLP6 | the list is asked for once, when the tab opens | only by a click, one question per click, never again by itself |
| RAC3 (added) | "12.5 ms" on the picture | "12 ms", whole milliseconds |
| PXY45, HWG3, SSW8 | exact words of the state rows | the new words, as exact, with their note |
| OBT1, OBT14-OBT16 | `FEATURES.len() + 2` = 11 pages, an overview reopened by "Features" | 4 pages in order, saturating at both ends, reopened by Settings; the same assertions on `interface/tour.rs` |
| GDP2 (`test_550_every_tour_page_...`) | the note of a paused feature names the header | the exact note on the three rows that need the service, and "Not known for your account" where the state is unknown |
| BRV5, BRV6 (tour in the harness, added) | fields of the old `TourView` | fields of the new one, same assertions |
| ITA17, ITA34 (part, added), ITA70 | constants and `threshold_line` of the old row; the old sentence of the alarm that went off | the row of Settings from the files: off, armed, kill switch, unreadable, root; the same seven cases of the threshold; the sentence of Annex B, as exact |
| LEY5, review 6 of #840 (added) | constants of the old row, `row_detail` | `file_refused` and the exact words of the row; the switch works without quickshell |
| PTR-S5, CWD1 | "Features" in the phone tour and the setup | "Settings" |
| Paths of the crate split (IA1b, AFC7, CWD2, LEY, polkit, presence, PTR; added) | `crates/gui/src/...` | `crates/gui-onboarding/src/...`, both crates scanned where a rule covers the app (GPA6, the restart check), each place proven to hold sources |
| SORT-S1 (added) | the five crates that contain `ort`, exact | six: `soos-gui-onboarding` left `soos-gui` |
| Rules of the interface thread (OBT, GLP6, and added: `test_app_ui_code_spawns_no_process`), LEF10 (added) | `app.rs`; the first level of each `src` | the same, and `app/settings_page.rs` and every page of `interface/`; every level |
| PFP1 | closed list of the files that name `presence.disable` | the catalogue added |
| `gcv_review_tests` (two faces: added) | two invented times in a frame; the message of two faces contains "one face" | the fields that remain; the message is exactly "Only one person at a time" |
| `store_task_tests` (added) | the message of a busy store contains "another soos operation is using the template store" and "try again" | exactly "Another soos operation is using the profiles. Try again." |

`scripts/candid_review.sh` (added): a deleted file counted as a dropped `forbid(unsafe_code)`. The rule now looks at
the roots of its crate, and at the roots of every crate that gains a file: all of them must forbid unsafe code. The
crates `gui-onboarding`, `scene` and `settings` join the list of business crates. Seven tests, the first ones of this rule.

## 4. Checks

Figures of 2026-12-27, one laptop on mains power in the mode "power-saver", simulated camera, window of 2568 x 1482,
release builds. "Before" is `3fb6136f` (branch of #1012), whose `crates/gui` is that of `main`. Both were measured on
the same day and in turn; section 8 says what was changed to get there.

| Measure | Before | First version (`4191a8cf`) | Now | Budget of #920 |
|---|---|---|---|---|
| First window (median) | 160 ms (21 starts, 138 to 187) | 203 ms (21 starts, 175 to 230) | 158 ms (21 starts, 137 to 185) | not above before |
| Memory in use, Live | 148 MB | 153 MB | 155 MB | + 30 MB |
| Program | 38,484,592 bytes | not measured again | 39,853,856 bytes | + 3 MB |
| Interface thread per frame, Live | 0.55 ms | 0.81 ms | 0.58 ms | + 10 % |
| Interface thread at rest, Profiles / Settings | Profiles kept the camera and its analysis running / no such page | 4.1 % / 5.1 % of one core | 2.9 % / 3.8 % of one core, camera off | 4 % |
| Pictures per second at rest | those of the camera | 20 | 20, none without the focus or with reduced motion | 20 |

Every budget is met; the first window takes as long as before, within the spread of the measure. The analysis of a real
face is not in these figures.

Clean `cargo build --locked --offline -p soos-gui --timings`, dev profile, no compiler cache, an empty target directory
for each run; "before" is `309fc5b8`. Seconds.

| Run | Total | Critical path | `soos-gui` lib | bin | `soos-gui-onboarding` | `soos-scene` | `soos-settings` |
|---|---:|---|---:|---:|---:|---:|---:|
| Before | 40.5 | `libc` → `mio` → `tokio` → `zbus` → `soos-gui` lib → bin | 2.7 | 1.0 | — | — | — |
| Now | 38.4 | same | 3.1 | 0.9 | 3.1 | 4.0 | 1.8 |

The path is the same and the three new crates build beside `zbus`, off the path. The difference of the totals is within
the spread of the measure. `crates/gui/src` is 19,147 lines, under the 20,000 of BL7.

The four commands of the full gate (format, clippy, tests, `cargo deny`) and the candid review are recorded in the pull
request. `cargo deny` is not installed on this machine: only CI runs it, and `Cargo.lock` gains no package from outside
the workspace.

## 5. After the first try by the owner (2026-12-26)

The owner started the app on a screen of 2560 x 1600 at one pixel per point.

- **The tabs did not follow the window.** The scale stopped at 0.62, on the wrong idea that the design frame was always
  shown at two pixels per point. On that screen the interface was drawn at 62 % of the design and each pair of tabs took
  less than half of its side of the bar. The scale now goes up to 1, the size of the design. In a window that is wider in
  proportion than the design frame the columns and the tabs keep their share of the width. Up to 1587 points wide, a
  window that is not low (900 x 600, 1120 x 780, 1366 x 768) does not change, nor do the pictures of the README.
- **The start-up did not play.** This was right: the command had `--dev-store`, whose notice stays on screen, and a
  notice ends the start-up at once (DUI74). But "Play now" in Settings was offered and did nothing. While a notice is on
  screen or the camera has a problem, the row now says which of the two it is instead of the button.

- **Found by the review.** At some scales, for example in a window of 2048 x 1152, a rounding error cut the link "More"
  to "M...". A line now has a tenth of a point more than the room measured for it (`test_dui69_more_is_never_cut`).

Contracts: the largest scale of GUX3 and DUI32 goes from 0.62 to 1 by this decision; DUI30 is checked at both scales;
DUI31 gains the rule of the widths; DUI69 and DUI106 gain windows of 2560 x 1536, 3440 x 1400 and 3840 x 2160, DUI98 the
last two. In DUI98 the free sides of a glyph, 2 points for letters at half the size of the design, now grow with the
letters.

Time of a frame of Live in a window of 2560 x 1536, program optimized, no screen: 0.70 ms before, 0.71 ms now.

## 6. After the second try by the owner (2026-12-26)

The owner saw the start-up and the tabs, and agreed to the typeface. Three changes.

- **A black picture.** Live showed a black rectangle while the light of the camera was on, and said "No face in view".
  The app draws what it receives: `soos-daemon` had chosen the infrared camera, and nothing on the way to the screen
  changes a grey picture. That the infrared light does not work is likely and not measured yet. The app now says that
  the picture is black, in Live and in Enrollment, as a warning, after 0.3 s without light: some infrared lights light
  every other picture only (DUI118).
- **A flash every 30 seconds.** `soos-daemon` ends every connection after 30 s. The app took this for a failure: it
  withdrew the picture and showed the card of a lost camera for a tenth of a second. It now connects again at once and
  says a failure only if that fails too (DUI117). A service that hangs is still a failure after 2.5 s.
- **Geist**, 400 and 500, in place of the font of egui (DUI119). `scripts/build_fonts.py` checks the SHA-256 of the
  official files of release v1.10.0, leaves out the signs that the interface never writes and gives every digit the same
  width, so the figures of Live do not move. The same source gives the same bytes. 95 kB in the program. The licence
  allows changed copies under the same licence and no name is reserved; the names, the copyright and the licence stay
  in the files. The pictures of the README are drawn again.

## 7. Brought up to date with `main` (2026-12-27)

- **Colour cameras only** (ADR 2026-12-26). `soos-daemon` no longer uses an infrared camera, so the app says it. A
  camera that is not a colour camera has its own card, the card "No camera found" asks for a colour camera, and a grey
  picture gives the advice "Turn on more light", in Live and in Enrollment. The app takes that rule from the same file
  as the daemon (DUI120), marks the faces it enrols as colour ones (CCO18), and opens the camera with the same rule
  when the service is paused.
- **No camera to use.** On a PC without a colour camera the service answers without a picture for ever, and the app
  stayed on "Connecting to camera". After 5 s it now says that the camera of the service is not available (DUI121).
- **The closed view** said "soos uses the camera and works normally", which the app cannot know. It now says that
  the service does not show the camera to this account, and that this does not change face unlock.
- **Settings.** "Preferred sensor" and "Which one is infrared?" are gone: an installed soos ignores
  `sensor_preference`, and a row that does nothing would not be true. "Liveness" no longer speaks of infrared. 92 rows
  instead of 93.
- **Face for administrator actions** (ADR 2026-12-26 "Face Only For Known Login and Lock-Screen Services"): the sentence
  now says that "on" is for every program that asks for the password, and "off" for known logins and lock screens only.
- **The logo** is the one-shape SOOS logo of `main`. The pictures of the README are drawn again.
- This walkthrough was number 481, which `main` took for the audit report.

## 8. The three budgets that were missed (2026-12-27)

The owner asked for them to be met before the merge. The places, colours and movements are the same.

- **What a tile hides is not painted** (DUI122, DUI124). The cascade has 7,048 corners, and most of them lie under
  opaque glass. The tiles of a page tell the background where they are, and what they hide is left out: about 2,250
  corners are left. A tile that fades hides nothing.
- **A tile that stands still is kept** from one frame to the next instead of being built again.
- **The picture of the camera is prepared by the thread that analyses it** (DUI123). It is given once and let go
  with the frame, so no picture stays longer than before.
- **The glass takes the light of every second step**, ten times per second. Three quarters of it are pale, so its light moves four times less
  than that of the cascade.
- **The blur** gives the same pixels in half the time (compared on 600 pictures).
- **The head, its table of lights and the cascade are made while the window opens**, on another thread.
- **Geist is drawn without its hinting program**, which took 15 ms of the first picture. This can be
  seen: the letters keep their widths and are a fraction of a pixel lower or softer. With hinting, the pictures of
  the README were the same as before but for eight points that differ by one level out of 255. They are drawn again.

## 9. The code that links a phone (2026-12-27)

The first trial by the owner found that nothing in the app could link a phone, while the tour and the note of a pairing
that is not valid both sent people to "Settings, Phone". The rows were in the catalogue and hidden until #920.7. The
owner chose to have the code in the app before the merge.

- **"Link another phone" has the button "Show the code"** (DUI125 to DUI127). It opens a dialog with the symbol to scan
  and the time that is left. When a new passkey is registered the dialog says it. The other states say what to do: a new
  code, two commands to remove a passkey when there are four, or "Try again".
- **How.** The new module `phone_link` of `soos-gui-onboarding` runs `soos-remote phone`, reads the symbol out of its
  half blocks and wipes what it read. `soos-remote` is not changed, no crate is added, and who may link a phone is still
  decided there. The rules, L1 to L8, are in section 9 of the spec.
- **The program is `~/.local/bin/soos-remote`**, the one of the unit, with the home folder that the password database
  gives. The terminal of the owner did not find `soos-remote` by its name, so the commands that the dialog shows are
  written with their folder too.
- **"Bluetooth pairing" is on the page** with its commands and the state that the service gives, or "Unknown"
  (DUI128). Its sentence no longer says "Not known" while the state is known.
- **Contracts.** DUI64 listed "Show the code" among the words that this version must not show, because it did nothing.
  It does now, so the word left that list and DUI127 says when it is there. The snapshot of the catalogue has the new
  sentence.
- **ATW6 kept in step.** The tests of the app read `crates/gui/tests/phone_code.txt`, a false code. Two tests of
  `soos-remote` fail when its output is no longer that text, or when the life of a code or the number of passkeys is no
  longer the one that the app says.
- **Found by the independent review and corrected**: a dialog closed at once still had a code made; three rules had no
  test (a PC that slept, an app run as root, the state of the nearby phone); three sentences said more than the app
  knows; a window that is not drawn kept the picture after its end.

## 10. The linked phones, the drawn phone, and what came meanwhile (2026-12-27)

The owner asked for the list of the linked devices with a way to take their access away, for the small phone of the
prototype, and for a check that nothing merged since the prototype is missing.

- **The list** (DUI129 to DUI131): one row per phone with "Unlink", the notification devices with "Remove", and "Sign
  out every phone". `soos-remote` does the work and is not changed. The number of a phone is looked up by its fingerprint
  just before the removal, and the list is read again after it. The rules, P1 to P7, are in section 10 of the spec.
- **The drawn phone** (DUI132, DUI133): the place, the colours, the movement and the words of the prototype, without the
  battery. It holds the code, or the four options with "Unlink" and "Settings".
- **The design of the lock screen** (LKD13): the row that was ready on `feat/gui-lock-design-choice` for GNOME, for every
  desktop since #1008. The card that "Scan status" spoke of no longer exists: its sentence is corrected.
- **Rows that waited** and have a command today: "Lost mode", "Your security keys", "Configuration file".
- **Checked and complete**: every key of `daemon.toml`, `remote.toml` and `lights.toml` was compared with the catalogue.
  Technical keys stay out, as GitHub #920 says.
- **Found by the independent review and corrected**: the question said that an unlinked phone can still lock this PC,
  which it cannot; a phone linked while the window was being drawn did not refresh the list; a notification device whose
  registration was renewed was said to be removed; a switch that is on but paused looked simply on.
- **Room under BL7**: `proximity_status`, `hwkey_status` and `sonar_status` moved to `soos-gui-onboarding` as they were.
  PXY14 names that crate in the place of `soos-gui`, which no longer depends on `soos-proximity`.
- **Contracts.** DUI64 listed "Lost mode" and "Sign out" among the words that this version must not show, because it did
  nothing with them. It does now. "Unlink" stays in the list, which has no phone, and the placeholders of the catalogue
  join it. The fake
  programs of `settings_state_tests` accept the two lists. The catalogue has 93 rows.

## 11. Limits and what is left

- Not seen with a real camera nor with a real administrator prompt: DUI109, by the owner.
- The menu of the service says "Face unlock is turned on" where the approved text said "ready": lost mode refuses the
  face too, and only an administrator can read it. #920.6 brings that reading.
- No screen reader hears the app yet: every control has its name, eframe is built without `accesskit`.
- The values of `daemon.toml` are read only. One Save with one password is #920.6, in its own pull request. The battery
  of the drawn phone waits for the phone page that sends it (#921).
- No real phone was unlinked from the app: the tests use a companion that keeps its lists in memory.
- The code was read back from the pixels that the app draws, not yet scanned with a real phone: DUI109.
- `[auth] extra_face_services` (lock screens added by hand) is only named, and `unlock_history` (history for the phone) is
  not on the page yet: #920.6 writes the first, step S5 of `AI/architect_spec_phone_activity.md` adds the second.

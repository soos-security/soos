# Walkthrough 454 — "Blink twice to unlock" on the KDE and GNOME lock screens (GitHub #680, #352)

- **Date**: 2026-12-19
- **Issue**: GitHub #680 (double-blink intent) and #352 (lock-screen adapters) —
  **Branch**: `feat/lockscreen-blink-prompt`
- **ADR**: 2026-12-19 "Double-Blink Prompt on the KDE and GNOME Lock Screens"
- **Matrix criteria**: LKG5, LKG13 and LKK5 migrated and verified; LKG15 and LKK15 are owner
  hardware checks
- **Behaviour**: only with `[presence] presence_intent = "double_blink"`. KDE now shows the prompt's
  own words instead of drawing it as Scanning, and GNOME shows the prompt instead of ignoring the
  line.

## 1. Context

Walkthrough 402 added the lock-screen state `AwaitingIntent`: wire byte 3, text "Blink twice to
unlock", JSON `awaiting_intent`. At that time:

- the swaylock-plugin widget, the hyprlock bridge and the lock-eyes companion showed it;
- the KDE wallpaper plugin, which came later (walkthrough 442), drew it as Scanning;
- the GNOME extension dropped the line as malformed.

On 2026-12-19 the owner decided that every lock screen shows a dedicated prompt state. The
daemon-side wiring of the eye-state model is a separate change set (walkthrough 453). The
change-set invariants LKK9 and LKG7 forbid a KDE or GNOME change next to a daemon change.

## 2. Changes

- **KDE** (`packaging/kde/org.soos.lockscreen/contents/ui/`):
  - `once.js` maps "Blink twice to unlock" to `awaiting_intent`, the fourth `STATE_NAMES` entry;
  - `SoosCard.qml` adds the words and the bright ring for that state, and the new `pending`
    property makes the star turn for both Scanning and the prompt;
  - only a comment changes in `SoosFeed.qml`: it already accepts any `STATE_NAMES` entry.
- **GNOME** (`packaging/gnome-shell/soos-lockscreen@soos/`):
  - `STATES`, `LABELS` and `RING_CLASSES` gain `awaiting_intent`;
  - `isPending()` drives the star turn and the scan-age tracking for both states;
  - `stylesheet.css` adds `.soos-lock-ring.soos-awaiting-intent` in the bright Scanning colour.
- **Docs**: `Docs/LOCKSCREEN_WIDGET.md` §2, §11 and §15.

## 3. Test migrations (old → new)

| Test | Old | New |
|------|-----|-----|
| `test_lkk5_closed_vocabulary_and_three_states` | `STATE_NAMES` has three entries; the card words have three states | four entries; the prompt maps to `awaiting_intent`; the card words include "Blink twice to unlock" |
| `test_lkk5_reader_behaviour_with_node_when_available` | "Blink twice to unlock" parses as `scanning` | parses as `awaiting_intent`; one more case, the prompt with the remote-view suffix |
| `test_lkk6_kill_switch_and_reduced_motion` | `if (shown === "scanning" && !reducedMotion) {` | the `pending` property covers both states; `if (pending && !reducedMotion) {` |
| `test_lkg5_three_states_four_fields_bounded_lines` | three `STATES`, three quoted state words, two labels | four, four, three |
| `test_lkg8_palette_tokens_and_star_mirror_their_sources` | ring rules for three states | plus `.soos-lock-ring.soos-awaiting-intent` |
| `test_lkg13_parse_line_behaviour_with_node_when_available` | no `awaiting_intent` case | one valid `awaiting_intent` line |

Every other assertion is unchanged: the closed vocabulary, the bounded reads, no input, no unlock
path, the kill switch, the palette and the change-set guards.

## 4. Remaining

Owner hardware checks: LKG15 (Ubuntu GNOME) and LKK15 (KDE Plasma 6). Both need the eye-state model
installed and `presence_intent = "double_blink"`.

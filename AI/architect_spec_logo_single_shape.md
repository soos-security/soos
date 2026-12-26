# Architect Spec: One-Shape SOOS Logo

Owner request of 2026-12-26: thin light lines show on the small squares between the two O of the
logo. The owner chose proposal A (same silhouette, repaired) on a before/after sheet.

## 1. Cause

- `text_logo.svg` is six separate shapes and `Icon_logo.svg` four, laid edge to edge. A renderer
  that blends each shape on its own leaves a line where two edges meet inside a pixel.
- The project's wordmark is a copy stretched to 514 x 64. The owner's drawing is 1752 x 219, which
  is 512 x 64: in the copy no letter edge falls on a whole unit.

## 2. Contract

1. **Wordmark**: one path, view box 512 x 64, stroke width 16 units. One clockwise outline, then the
   two star spikes between the O counter-clockwise, so the nonzero rule cuts them out. The outline
   crosses itself only at points. Same silhouette, except a leftover step of 0.16 unit in the second O.
2. **Icon** (`icon.svg`, desktop icon): the brand blue square, then the two pale star spikes
   (`STAR_SPIKES`) on top. View box 508 x 508 and both colours unchanged.
3. **Android** foreground and monochrome: one path, the square with the two spikes cut out
   (nonzero), because the background is another layer.
4. The PNG icons do not change: at 96, 180, 192, 408 and 512 px the centre falls on a pixel edge.
5. `crates/gui/src/brand.rs` stays the source; the web page and the motion prototype carry the same
   path. The start-up reveal already uses welded contours, and `./setup.sh` draws its own pixel logo
   (GitHub #998): both stay as they are.

## 3. Out of scope

- The wordmark of the GNOME banner lives on `feat/gnome-lock-designs`, which takes this branch in.
- The web page of `feat/remote-interface-rework` takes the path when it takes in `main`.
- PAM, the daemon, IPC, authentication: untouched. No new dependency, no `unsafe`.

## 4. Tests

LOG1 one path on the whole grid, shared by every copy; LOG2 the old shapes are gone; LOG3 icons;
LOG4 the app's mask is sharp on the grid and unchanged by a half-turn. The rows RMC83, RMC84, DSK4
and GUX5 pinned the old numbers: they are amended to the new drawing and stay as strict.

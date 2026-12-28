# 507: The exit of the GNOME lock screen is seen

## What changed

- `packaging/gnome-shell/soos-lockscreen@soos/extension.js`: `leave(ms)` of the three designs draws the exit at a given time;
  `_leave()` counts that time and moves the frame above the desktop.
- `scripts/gnome_lockscreen_check.sh` and `.js`: one of the other extensions takes a second to start, and the check
  counts the places at which each design is drawn during its exit.
- Contract LKD15, new. LKG3 allows one more signal, `new-frame`, the frame clock of the shell. It carries no input. The
  owner confirmed it on 2026-12-28.
- `Docs/LOCKSCREEN_WIDGET.md` section 11, spec section 5, ADR of 2026-12-28.

## Why

The owner saw the lock screen vanish without its transition once soos had recognised them.

## How the cause was found

In the isolated GNOME Shell the exit was smooth, frame by frame. With the four extensions of Ubuntu (dock, desktop
icons, indicators, tiling) the shell drew nothing for 270 to 330 ms after the unlock. The first frame then showed the
bands where they were, and the second one showed ten or twelve of them at the same place, most of the way up. On the PC
of the owner the journal has about a second between the recognition and the start of these extensions. The banner
and the eyes were not drawn at all: the shell hides its shield, which held them, in the same pause.

## Tests

The contract and the isolated check failed before the change (no place seen for any design). After it, with one and with
two monitors, every design is seen on its way. With the extensions of Ubuntu the bands rise frame by frame from the
centre. Each of these faults, put back, makes the isolated check fail: a long frame that counts whole, the limit on the
clock of the machine, the frame left in the shield, the word of a scan over the desktop.

The independent review then found five points, all corrected. An exit that failed in its first step left its clock
running for a minute, and that clock moved the design of the next lock, with the notice of the remote view: seen in the
isolated shell with a design made to fail. A full-screen window could hide the end of the exit. The banner still showed
"Scanning" for a moment over the desktop, and the check looked at the eyes only. On a monitor below another one the
banner slid over the upper one. Reduced motion turned on during an exit did not end it, although the spec says so. The
check now covers each of them but the full-screen window and the second monitor, which need a real screen.

## Limits

- Not run on GNOME 45 and 47 to 51 (GitHub #1018), nor on a real lock screen: the trial of the owner.
- The pause itself is GNOME's: the still picture of the lock screen stays until the shell draws again.
- KDE, quickshell and swaylock-plugin are not changed.

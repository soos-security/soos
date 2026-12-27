# 504: The GNOME lock screen takes an update over without a new login

## What changed

- `packaging/gnome-shell/soos-lockscreen@soos/extension.js`: `stampOf`, `_lookForNewer`, `_handOver`, `takeOver`, `_reloadStyle`; `enable()`
  and `disable()` pass the calls of the shell on once a newer version runs.
- `scripts/gnome_lockscreen_check.js` and `.sh`: updates installed while the session is open.
- Contract LKD14, new; LKD8 counts two dynamic imports in place of one.
- `Docs/LOCKSCREEN_WIDGET.md` section 11, spec section 9, ADR of 2026-12-28.

## Why

The owner chose another design in the settings and saw no change: the shell had started 32 minutes before the
extension was updated, and it reads an extension only at login. The setting itself is read at every lock. The
owner asked that nobody has to open a new session for the look of the lock screen.

## How the way was found

GJS 1.80 keeps one module per address. A query, a fragment, `./`, a double slash and an encoded letter all come
back to the same module; `/proc/self/root` does not, and names the same file.

## Tests

LKD14, LKD8 and seven checks of the isolated GNOME Shell 46 failed before the change. After it: two updates in a
row, the style sheet, a broken file, a file that others can write, a good file after them, and the extension
turned off and on again by the shell. With one and with two monitors.

The check first failed with a user mask that lets the group write: the folder of the sandbox was then not
trusted, which is the rule. The script now sets the rights of the installed files itself.

The independent review then found three faults that these checks did not see: every update of the check had the
same style, so nobody noticed that the second one kept the style of the first; a version that loads but does
not start left the lock without its design and without the notice of the remote view; an update of the eyes was
not taken over. The code was corrected and the check now gives each update its own style, installs versions that
do not start, a missing and a broken style, new eyes, two updates in a row, and looks at every frame of a
take-over during a remote view.

## Limits

- One new login remains after the first installation, and after the update from a version without this change.
- Not run on GNOME 45 and 47 to 51 (GitHub #1018), nor on a real lock screen.
- An extension installed as a symbolic link is refused: a new login, as before.

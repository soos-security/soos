# Lock-Screen Widget — `soos-lockstatus` and `soos-lock-widget`

Shows whether soos is scanning your face while the screen is locked, in the soos brand, on the
lock screens that allow it. Epic GitHub #352; this page covers PR 2 (GitHub #401): the
`soos-lockstatus` bridge, the **hyprlock** label and the **swaylock-plugin** background widget,
PR 4 (GitHub #405): the **GNOME Shell** system extension `soos-lockscreen@soos` (§11), and PR 6
(GitHub #432): the installer opt-in through `scripts/install.sh` and `scripts/setup.sh` (§3), and
item 5 of the epic: the **KDE Plasma 6** lock screen wallpaper `org.soos.lockscreen` (§15; owner
decision of 2026-10-13: swaylock-plugin and hyprlock first, then GNOME, then KDE). The three designs
of the GNOME lock screen, on every locker that can draw them, are §17 (GitHub #1008).

Decisions: ADR 2026-10-13 "Read-Only Lock-Screen State Channel" (the daemon side, PR 1, GitHub
#380) and ADR 2026-10-15 "Lock-Screen Adapters for swaylock-plugin and hyprlock" in
`AI/DECISIONS.md`, ADR 2026-10-17 "GNOME Shell Lock-Screen Extension" and ADR 2026-12-26
"Three Lock-Screen Designs on GNOME" for §11, and ADR
2026-10-18 "Installer Opt-In of the Lock-Screen Adapters and the Shipped Widget Build" for §3, and
ADR 2026-12-18 "KDE Plasma 6 Lock-Screen Adapter as a Wallpaper Plugin" for §15, and ADR 2026-12-26
"The Three Lock-Screen Designs on Every Supported Locker" for §17. Wire contract: `Docs/IPC_PROTOCOL.md` §14. Motion: `Docs/UI_MOTION.md`.

## 1. Why adapters

Wayland's `ext-session-lock-v1` gives the locker exclusive ownership of every locked output, so no
other program can draw over a lock screen. That is a security property soos keeps. The daemon
therefore exposes one read-only state (`RequestKind::LockState`) and each locker gets a thin
adapter that reads it:

| Locker | Adapter | Animation |
|---|---|---|
| swaylock-plugin (`--command`, wlr-layer-shell background) | `soos-lock-widget` | full: the curtain or the banner (§17), words |
| hyprlock (`label` with `cmd[update:N]`) | `soos-lockstatus --once` and `packaging/lockscreen/hyprlock-soos.conf` | a still island at the top edge, a glyph and words per poll |
| GNOME Shell 45 or later (lock screen and unlock dialog) | system extension `soos-lockscreen@soos` (`packaging/gnome-shell/`), through `soos-lockstatus --watch --remote-view` (§11) | full: three designs to choose from, words |
| quickshell (a QML locker) | the three designs `packaging/quickshell/SoosLockDesigns/`, through `soos-lockstatus --watch --remote-view` (§17) | full: three designs to choose from, words |
| quickshell (opt-in companion) | the lock-screen eyes `packaging/quickshell/SoosLockEyes/`, through `soos-lockstatus --watch --remote-view --alarm --eyes` (§14) | full: LED-dot eyes reacting to the soos states |
| KDE Plasma 6 | lock screen wallpaper `org.soos.lockscreen` (`packaging/kde/`), picked in System Settings, through `soos-lockstatus --once --format text` (§15) | full: three designs to choose from (§17), words (blurred while the password prompt is shown) |
| plain swaylock, i3lock, xscreensaver | none (no extension point); use swaylock-plugin | — |

No adapter can unlock, start a scan, wake the camera or send input to the locker. Removing or
killing one leaves password and presence unlock exactly as they were.

## 2. What the lock screen shows

Only three states are ever shown (owner decision Q2 of 2026-10-13), plus the opt-in presence intent
prompt of GitHub #680 (owner decisions of 2026-12-12 on #680). Every adapter shows the prompt as its
own state with its own words, never drawn as Scanning (owner decision of 2026-12-19):

| State | When | swaylock-plugin widget | hyprlock label |
|---|---|---|---|
| Idle | no scan running, nothing to report — and also whenever the daemon cannot be asked (stopped, older than #380, refusing, socket missing, no private runtime directory) | the design at rest, no words | `✦` |
| Scanning | a face scan of **your** user is running: a PAM face request (Enter in the locker) or a presence auto-unlock scan (owner decision Q3) | the light of the curtain rises in a wave, or a segment travels on the line of the banner; "Scanning" | turning `◜◝◞◟` (static `◌` with reduced motion) and "Scanning" |
| Not recognized | the last scan ended without verifying your face, **whatever the reason** (no face, low score, presentation attack, camera or model failure, timeout) | the light goes out and dark red shows in the four centre bands, or the line of the banner is amber; "Not recognized" | `✕` and "Not recognized" |
| Blink twice to unlock | only with `[presence] presence_intent = "double_blink"`: a presence scan of **your** user is running and waits for a double blink; shown from the scan start instead of Scanning, whatever the face check decides (it never says your face matched) | the light goes down twice, or two segments close twice; "Blink twice to unlock" | turning `◜◝◞◟` (static `◌` with reduced motion) and "Blink twice to unlock" |

There is no "recognized" state: the screen unlocking is the success signal. The daemon reveals a
failure no earlier than 3.24 s after the scan started and holds it 3 s (`Docs/IPC_PROTOCOL.md`
§14), so the screen never tells a presentation attack from an ordinary non-match. Transport errors
look exactly like Idle on the screen; only `--watch` reports `"available":false` for diagnostics.
Since review VPAD-01 (GitHub #631, remediation batch 8) this indistinguishability holds on the raw
PAM response too, not only on this board: a face request answered directly over the socket (no
locker involved) used to return in about one inference for a spoof veto versus near the full
client budget for a non-match, a timing oracle this widget's own 3.24 s reveal floor never closed
because it is a lock-screen-side mechanism, independent of the PAM wire response
(`crates/daemon/src/lock_state.rs` header, `Docs/PAM_MODULE.md` §8).

### 2.1 Remote camera view line (GitHub #763, on by default)

While `soos-remote` serves a live camera view of this PC (`Docs/REMOTE_COMPANION.md` section 2f),
the daemon raises a **remote view** flag that every lock-screen adapter shows next to the scan state, whatever
that state is. It is device-wide: every local user's lock screen shows it, whoever's companion
runs the view. The daemon raises it with the first admitted view request, before the first frame
is captured; an adapter shows it within one lock-screen poll interval (500 ms by default, the
hyprlock `update` period for the labels), plus at most the 250 ms shared cache (§7). It clears at
most `REMOTE_VIEW_HOLD_MS` (5 s) after the last request, before the camera LED goes off (10 s by
default), and the adapters drop it within one more poll interval. There is no option to hide it.

| Adapter | Shown while a remote view runs |
|---|---|
| swaylock-plugin widget | "Remote camera view" in amber at the top centre, below the design, or in the banner itself when no scan runs, with every design and with `off` (no motion) |
| hyprlock `--once --format label` | the scan label, two spaces, `◉  Remote camera view` |
| hyprlock `--once --format glyph` / `text` | the scan glyph or words, two spaces, `◉` or "Remote camera view" (alone while idle in `text`) |
| `soos-lockstatus --watch --remote-view` | every JSON line gains `"remote_view":true` (or `false`); a change of the flag alone writes a line (§6) |
| GNOME Shell extension | a second, motionless line "Remote camera view" in amber below the design, or in the banner itself when no scan runs, with every design and with `off` (it runs `--watch --remote-view` and requires the fourth key, §11) |
| KDE Plasma lock screen wallpaper | the same motionless notice at the top centre, with every design and with `off` (it reads the `--once --format text` suffix, §15) |
| quickshell designs (§17) | the same motionless notice |
| `soos`, session unlocked | an amber notice "Remote camera view: soos-remote is showing this PC's camera on another device right now." at the top of the window, within about 1 s |
| any status bar, session unlocked | `soos-lockstatus --once --format text` polled every second or slower (the daemon answers the flag to any UID with a local seat session, locked or not), for example a waybar `custom` module with `"exec": "soos-lockstatus --once --format text"` and `"interval": 1`: it prints "Remote camera view" while a view runs and nothing while idle |

A transport error drops the flag like every other datum (the line disappears). The flag only says
that a view is being served: never who views, from where, or what the camera sees.

## 3. Build and install

Both programs run as the locked user; they need no privilege beyond the `soos` group membership
face unlock already requires (`/run/soos/daemon.sock` stays `0660 root:soos`).

**With the installer (default).** `scripts/install.sh` (and the packages, which stage through it
or list the same files) installs, root-owned:

| File | Mode |
|---|---|
| `/usr/bin/soos-lockstatus`, `/usr/bin/soos-lock-widget` (when built; a build without them installs and says so) | 0755 |
| `/usr/share/gnome-shell/extensions/soos-lockscreen@soos/` (`metadata.json`, `extension.js`, `stylesheet.css`) | 0755 / 0644 |
| `/usr/share/soos/lockscreen/hyprlock-soos.conf` (the snippet of §5) and `soos-banner.png` (its picture) | 0644 |
| `/usr/share/soos/quickshell/SoosLockDesigns/` (the designs of KDE Plasma and quickshell, §17) | 0755 / 0644 |
| `/usr/share/plasma/wallpapers/org.soos.lockscreen/` (`metadata.json`, `contents/ui/main.qml`, `SoosCard.qml`, `SoosFeed.qml`, `once.js`; §15) | 0755 / 0644 |

Every file is journaled: a failed install removes them again, and `scripts/uninstall.sh` removes
exactly these files (never through a symbolic link; a file you added to the extension directory
keeps it). The installer enables nothing. `scripts/setup.sh` then opts you in, on by default:

- it detects `swaylock-plugin`, `hyprlock` and `gnome-shell` (`command -v` only; the dry run and
  the plan show what it found and what it will do);
- **GNOME**: as you (never root), from a local seat whose desktop is GNOME
  (`XDG_CURRENT_DESKTOP`), after the system phase it runs
  `gnome-extensions enable soos-lockscreen@soos`; GNOME Shell reads a new system extension at
  login, so on the first install the enable is usually refused: log out and back in, then run
  that command (setup prints it; a refusal never fails setup). From SSH, as root or from another
  desktop the command is printed instead;
- **swaylock-plugin** and **hyprlock**: setup prints the exact line (§4, §5) and never edits a
  locker configuration;
- **KDE Plasma** (detected through `plasmashell`): setup prints the choice to make in System
  Settings and the equivalent
  `kwriteconfig6 --file kscreenlockerrc --group Greeter --key WallpaperPlugin org.soos.lockscreen`
  (§15); it never runs it and never edits `kscreenlockerrc`;
- `--lock-widget off` creates `/etc/soos/lockwidget.disable` (no GNOME design for any user; setup
  enables no adapter and prints no locker line, only an off notice saying that the swaylock-plugin
  widget and the hyprlock label do not read the file), `--lock-widget on` removes it, and without
  the option the current state is kept (`Docs/PACKAGING_AND_PROVISIONING.md` §3.0). The extension
  reads only `/etc/soos/lockwidget.disable`: with another `--sysconfdir` setup still records the
  request in `<sysconfdir>/soos/lockwidget.disable` but reports the step "not applied" and prints
  the exact `sudo touch` or `sudo rm -f` command for `/etc/soos/lockwidget.disable` (GitHub #451).

**Shipped build.** Every installer path (`install.sh --build`, `setup.sh`, the PKGBUILD, the Debian
rules and the RPM spec) runs `cargo build --release --locked --workspace`. That whole-workspace build
unifies features with `soos-gui`, which enables the `libwayland-client` backend of
`wayland-backend` loaded at run time (`dlopen`): the installed widget needs `libwayland-client.so.0`
(present wherever swaylock-plugin runs, since swaylock-plugin itself links it; a missing library
is reported as a setup error on stderr). Built on its own (`-p soos-lock-widget`) the widget uses
the pure-Rust backend and links no Wayland C library; that variant is not installed by any
script.

**By hand (user level, swaylock-plugin and hyprlock only).**

```sh
cargo build --locked --release -p soos-lockstatus -p soos-lock-widget
install -Dm0755 target/release/soos-lockstatus  ~/.local/bin/soos-lockstatus
install -Dm0755 target/release/soos-lock-widget ~/.local/bin/soos-lock-widget
```

## 4. swaylock-plugin (driftwm, sway, any wlroots compositor)

swaylock-plugin runs a wlr-layer-shell program as the animated lock background; the program must
"promptly provide a full-size background layer surface for each Wayland output" and is restarted
whenever it closes its connection (`swaylock-plugin(1)`). Add the widget to the command that
starts the locker, for example in the `SetLockedHint` wrapper of `Docs/DISTRIBUTION_DEPLOYMENT.md`
§5.5 (needed for presence auto-unlock on wlroots lockers):

```sh
swaylock-plugin --command 'soos-lock-widget'
```

After the installer, `scripts/setup.sh` prints this line with the absolute path
(`swaylock-plugin --command '/usr/bin/soos-lock-widget'`).

`--command` (one process for every output) is recommended. `--command-each` also works (one
instance per output); every instance shares the same coordination, so the daemon still sees one
connection at a time.

The widget draws the design of `~/.config/soos/lock-screen.toml` (§17): the curtain over the whole
output with its words at 69 % of the height, below swaylock's own indicator, or the banner at the top
edge on a dark background. `eyes` is drawn as the banner: the eyes are a JavaScript core that this
program has no engine for. `off` leaves the brand blue. The file is read once per lock. It binds no seat (no
keyboard, pointer or touch), draws a `background` layer with `KeyboardInteractivity::None`, and
never covers the password prompt (swaylock-plugin draws its indicator on top).

Options: `--reduce-motion`, `--interval-ms N` (clamped to 250..=2000, default 500), `--socket PATH`
(diagnostics).

Budgets: at most 8 outputs; buffers at the logical size (scale 1; a HiDPI compositor upscales),
one buffer per output, a second only while the compositor still holds the first (never more than
two), at most 8192 pixels per side, 33 554 432 pixels per output and 67 108 864 pixels in total (an
output over budget gets no widget surface; that swaylock-plugin then shows its own colour there is
an assumption to confirm on hardware, matrix LKA14). Shared memory is therefore 4 bytes per pixel
of each output (128 MiB for an output at the per-output budget, 256 MiB for two of them) when the
compositor releases each buffer promptly, and at most twice that (512 MiB) on a compositor that
keeps holding the buffer it last received. The intruder alarm vignette (§13.2) adds a colour cache
of at most `MAX_VIGNETTE_CACHE_BYTES` (9 000 000 bytes for all outputs together, about 0.13 byte
per output pixel; an output whose cache would pass it shows no vignette). The widget redraws at
most 30 times per second and only while something moves; once the state is stable it draws
nothing. It re-reads the alarm signal file every 500 ms; while the alarm is live it repaints the
vignette bands at each strobe edge (about 7.9 times per second, 2 with reduced motion), at a cost
of about 2 % of one core with the banner and 7 to 9 % with the curtain, which is repainted at every edge
(2560x1600, headless sway, software rendering; host measurement E-W2 pending).

## 5. hyprlock

Append `packaging/lockscreen/hyprlock-soos.conf` (installed as
`/usr/share/soos/lockscreen/hyprlock-soos.conf`) to `~/.config/hypr/hyprlock.conf`, for example
`cat /usr/share/soos/lockscreen/hyprlock-soos.conf >> ~/.config/hypr/hyprlock.conf` (the line
`scripts/setup.sh` prints; it never runs it):

```ini
image {
    monitor =
    path = /usr/share/soos/lockscreen/soos-banner.png
    size = 94
    rounding = 0
    border_size = 0
    position = 0, 0
    halign = center
    valign = top
}

label {
    monitor =
    text = cmd[update:500] soos-lockstatus --once --format label
    color = rgba(237, 241, 255, 1.0)
    font_size = 18
    position = 0, -108
    halign = center
    valign = top
}
```

The first block is the island of the banner with the logo, a still picture at the top edge; the second
is the state right under it. hyprlock draws pictures and text only, so the setting of §17 has no effect
here: remove a block to turn it off. The label uses a format that always prints something, because
hyprlock keeps its last text when a command prints nothing. With another prefix than `/usr` change the
`path` of the picture (NixOS: `/run/current-system/sw/share/soos/lockscreen/soos-banner.png`); without
the file hyprlock draws nothing there.

`soos-lockstatus --once` prints one rendering without a newline and exits 0 within 300 ms in
every case (daemon down, socket missing, stalled answer), never writes to stderr (hyprlock renders
stdout as Pango markup; the output never contains `<`, `>` or `&`). Formats: `text` (words only,
nothing while idle), `glyph`, `label` (glyph, two spaces, words). `--format` is accepted only
with `--once`; with `--once`, any usage error (a flag of another mode included) prints nothing and
exits 0, so the label goes empty. Keep `update:500` or slower. The
glyphs come from the hyprlock host's font fallback (DejaVu Sans covers them).

## 6. `soos-lockstatus --watch` (desktop adapters, diagnostics)

```sh
soos-lockstatus --watch
{"state":"scanning","available":true,"sequence":3}
```

One JSON line (at most 96 bytes) for the first state and for every change; keys exactly `state`
(`idle`, `scanning`, `not_recognized`, and `awaiting_intent` for the intent prompt of GitHub #680), `available` and `sequence` (the daemon's per-user transition
counter, restarting with the daemon). Polls every 500 ms by default (`--interval-ms`, clamped to
250..=2000: at most 4 Hz), backs off 1 s, 2 s, then 4 s while the daemon fails, and exits 0 when
stdout closes. The JSON is for programs; a lock screen must render `state` only.

```sh
soos-lockstatus --watch --remote-view
{"state":"idle","available":true,"sequence":3,"remote_view":true}
```

With `--remote-view` (GitHub #763) every line carries a fourth key, `remote_view`: `true` while a
`soos-remote` live camera view is served (§2.1), `false` otherwise and whenever `available` is
`false`; a change of the flag alone also writes a line, and a line is at most 128 bytes. Plain
`--watch` never writes the key, so a consumer that checks the exact key set of plain `--watch` is
unaffected; the GNOME Shell extension (§11) runs `--watch --remote-view` and requires the four
keys. `--remote-view` and `--interval-ms` require `--watch` (any other use is a usage error).

```sh
soos-lockstatus --watch --alarm
{"state":"idle","available":false,"sequence":0,"alarm":true}
```

With `--alarm` (GitHub #743 part 4) every line ends with an `alarm` key, after `remote_view` when
both flags are given (key order `state`, `available`, `sequence`, [`remote_view`], `alarm`):
`true` while the intruder alarm signal of §12.1 is live, `false` otherwise. It is opt-in and
independent of `available`: the signal is a file of the user's runtime directory, read without the
daemon, so a missing daemon never hides a live alarm and a live alarm never changes the scan state.
The file is re-read every 500 ms whatever the daemon back-off, and the daemon is never polled more
often than without `--alarm`; a change of `alarm` alone writes a line (start and end within about
500 ms), and a line is at most 144 bytes. Plain `--watch` and `--watch --remote-view` are unchanged
byte for byte, even while the alarm is live, so the GNOME Shell extension (§11), which accepts an
exact key set, is unaffected. `--alarm` requires `--watch` (any other use is a usage error).

```sh
soos-lockstatus --watch --remote-view --alarm --eyes
{"state":"idle","available":false,"sequence":0,"remote_view":false,"alarm":false,"eyes":0}
```

With `--eyes` (GitHub #840) every line ends with an `eyes` key, last (key order `state`,
`available`, `sequence`, [`remote_view`], [`alarm`], `eyes`): `0` while the lock-screen eyes
setting of §14 is off (the default), else its density (124, 160 or 200). The setting file is
re-read on its own 500 ms tick whatever `--alarm`, `--interval-ms` or the daemon back-off, and a
change of `eyes` alone writes a line. While `eyes` is 0 the daemon is **never polled** (no request,
no shared-cache lock): the line is the unavailable view with `"eyes":0`, so with the setting off
the cost is one process and one `open` + `fstat` every 500 ms. A line is at most 160 bytes (the
worst case is 123). Plain `--watch` and every other combination without `--eyes` are unchanged
byte for byte. `--eyes` requires `--watch` (any other use is a usage error).

### Options by mode

Exactly one mode is given: `--once`, `--watch`, `--alarm-frame` or `--alarm-svg`. (`--lost-mode`, §16, is one more mode: it takes only `--socket`, and its usage errors are quiet like those of `--once`.) "Used" means the
mode reads the option; "refused" means a usage error (see the exit table below). Presence, not
value, decides: an explicit default such as `--watch --format text` or `--once --interval-ms 500`
is refused like any other value.

| Option | `--once` | `--watch` | `--alarm-frame` | `--alarm-svg` |
|---|---|---|---|---|
| `--format <text\|glyph\|label>` | used | refused | refused | refused |
| `--interval-ms <N>` | refused | used (clamped to 250..=2000) | refused | refused |
| `--remote-view` | refused | used | refused | refused |
| `--alarm` | refused | used | refused | refused |
| `--eyes` | refused | used | refused | refused |
| `--on-path`, `--off-path` | refused | refused | used (both required) | refused |
| `--frame-size` | refused | refused | refused | used (required) |
| `--socket` | used | used | ignored | ignored |
| `--reduce-motion` | used | ignored | ignored | ignored |

| The command line contains | Result of a usage error (a refused option included) |
|---|---|
| `--once` or `--alarm-frame` | exit 0, stdout and stderr empty (hyprlock shows an empty label or keeps the current image) |
| neither | exit 2, the error on stderr, stdout empty |

`--help` and `--version` keep priority over every check.

## 7. Per-user coordination

The daemon allows each user two regular connections, one extra connection reserved for an `Auth`
request, and 8 `LockState` requests per second. Uncoordinated pollers (one hyprlock label per
monitor, one widget per output) could hold the connection `pam_soos.so` needs. Every
`soos-lockstatus` and `soos-lock-widget` process of a user therefore:

- takes an exclusive lock on `$XDG_RUNTIME_DIR/soos-lockstatus.lock` before contacting the daemon
  (so at most one connection exists at a time, one request per connection);
- reuses an answer at most 250 ms old stored in that file (so all clients together make at most
  about 4 requests per second), and after daemon failures waits 1 s, 2 s, then 4 s before the next
  attempt, shared by all clients;
- keeps showing the last state for a poll in which another client holds the lock (`--watch` and the
  widget; `--once` reads Idle when it cannot take the lock within its budget);
- never contacts the daemon when `XDG_RUNTIME_DIR` is missing, relative, a symlink, not owned by
  the user or accessible by group or others, or when the lock file is not a private (`0600`),
  single-link regular file of the user; the state then reads Idle (`--once` stays silent; the widget
  writes one line to stderr at start when `XDG_RUNTIME_DIR` is missing or not private, and stays
  silent for an unsafe lock file).

The file holds one line such as `v1 scanning 3 0 123456 6db2722693fa5425` (state, sequence,
failure count, `CLOCK_BOOTTIME` milliseconds, a hash of the socket path), followed by the field
` remote_view` while a remote camera view is served (§2.1; never on an unavailable record). The
remote view monitor of `soos` (§2.1) is one more client of this coordination. It is the user's own
coarse state; another process of the same user can make the adapters show a wrong state or none,
never a success state and never another user's state.

Accepted residual: when two other clients of the same user (for example a `soos` camera
preview and a `soos-remote` camera view) already hold both regular connections, the single
lock-status connection falls back to the reserved one for its short exchange; the daemon refuses
`LockState` there and the clients back off. The daemon cannot refuse it when the connection is
accepted, because the lock-status clients and `pam_soos.so` in the locker run as the same user; it
refuses it as soon as it has read and classified the request, without answering, without counting
it against the `LockState` quota, and it frees the reserved connection right away for the next
face `Auth`.

## 8. Reduced motion

`--reduce-motion`, else `SOOS_REDUCE_MOTION=1` (reduced) or `SOOS_REDUCE_MOTION=0` (full motion),
else full motion. Reduced motion: the still picture of every state at once, static glyphs. The desktop
portal setting is not read on the lock screen (that would need a D-Bus client in this path, which the
lock-state ADR excludes). KDE Plasma follows its own animation speed (§15.3).

Motion with full motion (`Docs/UI_MOTION.md` tokens): the words of the curtain change on the first
frame, those of the banner fade out, then in, over 180 ms each; the light and the red settle over 260 ms
from what is on the screen, so they never jump; the line of the banner changes at once. A scan has four beats of 1200 ms at most, counted from
its first poll: nothing moves later than 4.8 s after the scan started.

## 9. Troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| Always idle | daemon stopped or older than #380; user not in `soos`; `XDG_RUNTIME_DIR` not private | `systemctl status soos-daemon`; `id`; `soos-lockstatus --watch` shows `"available":false` |
| Never "Scanning" on swaylock-plugin | presence needs `LockedHint` (wrapper of `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5); PAM face runs only on Enter | add the wrapper and `swayidle` hooks |
| Widget missing, swaylock-plugin colour shown | no wlr-layer-shell in swaylock-plugin's nested server, `libwayland-client.so` missing (workspace build only), or an output over the pixel budget or out of shared memory | read the widget's stderr (swaylock-plugin forwards it): one line names the setup error or the skipped output, never the state |
| Always idle although the daemon runs and scans | the daemon's logind session check (at most 250 ms, `LOCK_STATE_SESSION_CHECK_TIMEOUT_MS`) answers after the client's 250 ms budget: every poll times out and backs off (the daemon would answer Idle on such a timeout anyway) | check `systemd-logind` health; `soos-lockstatus --watch` shows `"available":false` |
| GNOME: nothing on the lock screen | `design = "off"` in `~/.config/soos/lock-screen.toml`, extension not enabled for this user, shell version not in `metadata.json`, kill switch present, or no root-owned `soos-lockstatus` in `/usr/bin` or `/usr/local/bin` (the design then stays Idle) | §11: `gnome-extensions info soos-lockscreen@soos`; `journalctl --user -b \| grep soos-lockscreen` |
| KDE: the lock screen shows only the blue background | `soos-lockstatus` not in `/usr/bin` (or `/usr/local/bin` for a package under `/usr/local/share`), `plasma5support` missing, `/etc/soos` missing, kill switch present | §15: `soos-lockstatus --once --format text`; `journalctl --user -b \| grep -i kscreenlocker_greet` (QML load errors, never a state) |
| hyprlock label empty | `soos-lockstatus` not on hyprlock's `PATH`; idle with `--format text`; a flag of another mode next to `--once` (for example `--interval-ms` or `--remote-view`): a usage error with `--once` prints nothing | use an absolute path; use `--format label`; compare the command with the Options by mode table (§6): with `--once` only `--format`, `--reduce-motion` and `--socket` (running the command without `--once` cannot show the error: the missing mode is reported first) |

## 10. Security notes

- Nothing biometric leaves the daemon: the answer is three states and a counter. Neither program
  logs the state; neither has a logger.
- No new socket, no permission change, no privileged component, no network, no D-Bus.
- `pam_soos.so`, the daemon and the protocol are unchanged by these PRs.
- Kill switch: remove the `--command` argument or the hyprlock label. The `/etc/soos/lockwidget.disable`
  file (`scripts/setup.sh --lock-widget off`) applies to the GNOME adapter, where an extension
  runs inside the shell (§11), and to the KDE Plasma wallpaper, which runs inside the greeter
  (§15); the swaylock-plugin widget and the hyprlock label do not read it.
- The lock-screen eyes (§14) are cosmetic and off by default; `soos-lockstatus` reads one more
  user file (bounded, owner-checked, never written by it) and only `soos`, as the user, writes
  it. The eyes never take the keyboard focus, never see a key value or the password length, and
  play no sound.

## 11. GNOME Shell (system extension `soos-lockscreen@soos`)

PR 4 of #352 (GitHub #405, ADR 2026-10-17 "GNOME Shell Lock-Screen Extension"). GNOME Shell is
its own locker, so the adapter is a GJS extension in the `unlock-dialog` session mode (owner
decision of 2026-10-12: a **system** extension; extensions.gnome.org is out of scope). Files:
`packaging/gnome-shell/soos-lockscreen@soos/` (`metadata.json`, `extension.js`, `stylesheet.css`).

**What it does.** While the session is locked (lock screen and unlock dialog), the extension
runs `soos-lockstatus --watch --remote-view` with `Gio.Subprocess` (fixed argument list, no shell), reads its
JSON lines (at most 256 bytes per line; a longer one stops the bridge) and shows the state in one of
three designs (GitHub #924, ADR 2026-12-26 "Three Lock-Screen Designs on GNOME"). The words are
"Scanning", "Not recognized" and "Blink twice to unlock", the four states of §2: the intent prompt of
GitHub #680 has its own words and its own movement (owner decision of 2026-12-19: a dedicated
prompt, never drawn as Scanning). `"available":false` looks like Idle.

| Design | At rest | Scanning | Blink twice to unlock | Not recognized | After the unlock |
|---|---|---|---|---|---|
| `curtain` | twelve blue bands over every monitor, behind the clock and the prompt, with a little pink light at the bottom | the word under the prompt; the light rises in a wave from the centre | the light of every band goes down twice | the light goes out, dark red in the four centre bands | the bands rise one after the other from the centre |
| `banner` (without a choice) | an island with the logo at the top edge of the primary monitor | the word takes the place of the logo; a segment goes back and forth on the line | two segments close twice | the line is amber | the line is green and the island slides up |
| `eyes` | the eyes of §14, at the top edge of the primary monitor | the eyes look around, the word below | the eyes show the double blink, the word below | the eyes react, the word below | the band slides up |
| `off` | nothing | nothing | nothing | nothing | nothing |

The island never changes its size: only what is inside it changes.

**Choosing.** One line in `~/.config/soos/lock-screen.toml` (`$XDG_CONFIG_HOME/soos/lock-screen.toml`
when that variable is set), read at every lock, so it applies from the next lock:

```toml
design = "curtain"
```

The words are `curtain`, `banner`, `eyes` and `off`. Without the file the design is `banner`. The same
holds for a file that is not valid (one `design` line, blank lines and `#` lines only, at most
512 bytes, UTF-8), is a link, belongs to somebody else or can be written by the group or by others.
The same line chooses the design on KDE Plasma, quickshell and swaylock-plugin (§17).

**The remote camera view.** The notice of a remote camera view always stays: no design and no
setting hides it, `off` included. While a `soos-remote` live camera view runs (§2.1), the words
"Remote camera view" show in amber on brand blue. The banner says them itself when no scan runs;
otherwise they have their own line at the top centre, below the design. They never slide or fade: when a scan starts or ends they change place at once. A line is
accepted only with exactly the four keys `state`, `available`, `sequence` and a
boolean `remote_view`: any other line (a missing or extra key, a non-boolean flag, invalid JSON) is
ignored, and when the bridge ends the design shows Idle without the notice until a valid line arrives.
`soos-lockstatus` and the extension ship together: an older `soos-lockstatus` without
`--remote-view` exits at once, so the design stays Idle (and the bridge is restarted with the back-off
below) instead of guessing the flag.

**What it cannot do.** Nothing it draws is reactive and the extension connects no input signal: it
cannot take input, unlock, start a scan or wake the camera. The curtain is placed between the
background of the shell's own dialog and its content, so the clock, the prompt and the notifications
stay in front of it; on a shell where that place is not found, the banner shows instead. When the
session unlocks the extension stops the bridge at once; the design then plays its exit over the
desktop, which already has the input, for at most 1.2 s, and is removed. GNOME turns the other
extensions on at that moment and may draw nothing for a second: the exit waits for it, and that pause does
not count in the 1.2 s. A new lock ends an exit that still runs. When the bridge ends the design shows Idle and the bridge is restarted after 1 s,
2 s, 4 s, then every 8 s while the session stays locked.

**The eyes on GNOME** run the core of §14 unchanged, from the root-owned
`/usr/share/soos/quickshell/SoosLockEyes/core` (or `/usr/local/share/…`), at its default density and
without the options of §14 (`lock-eyes.toml`, the face signal, the alarm). When the core is missing,
not trusted, broken or too slow on this PC, the banner takes its place for that lock. The same holds
for a curtain that cannot be built or drawn. If the banner itself fails, the notice of the remote
view stays.

**Limits.** When a monitor is plugged in or removed while the session is locked, the design is built
again for the new arrangement at the next change of state, not at once. While there is no monitor at
all it waits as it is.

**Updates.** GNOME Shell reads an extension only at login. This one looks at its own file at every
lock: when soos was updated meanwhile, it loads the new file and hands the lock over to it, so the new
version shows from the next lock, without a new login. The file and its folder must belong to root and
nobody else may write them; a file that is broken or not trusted is left alone, and a version that does
not start gives the lock back to the one before (one warning in the journal). The notice of the remote
view stays on the screen meanwhile. The style and the eyes are updated with it. Two cases still need one new login: the first installation, and the
update from a version older than this rule (2026-12-28). After about 19 updates in one login the version
stays as it is until the next one.

**Requirements.** GNOME 45 or later (the ESM extension format; `shell-version` lists 45 to 51).
`soos-lockstatus` must be a root-owned file, not writable by group or others, in `/usr/bin` or
`/usr/local/bin`: the extension never looks in `PATH` or in your home directory, so the
`~/.local/bin` install of §3 is not used here. The user must be in the `soos` group (§3).

**Install.** `scripts/install.sh` copies the extension to `/usr/share/gnome-shell/extensions/` and
`soos-lockstatus` to `/usr/bin`, and `scripts/setup.sh` runs `gnome-extensions enable` for you from
a local GNOME seat (§3), for your own account only: with `--user <other>` it prints the command
for that account's own session (GitHub #624). **Manual install**, the same steps by hand:

```sh
cargo build --locked --release -p soos-lockstatus
sudo install -Dm0755 -o root -g root target/release/soos-lockstatus /usr/local/bin/soos-lockstatus
sudo cp -r packaging/gnome-shell/soos-lockscreen@soos /usr/share/gnome-shell/extensions/
sudo chown -R root:root /usr/share/gnome-shell/extensions/soos-lockscreen@soos
# Log out and back in (the shell reads system extensions at start), then, as the user:
gnome-extensions enable soos-lockscreen@soos
gnome-extensions info soos-lockscreen@soos   # State: ACTIVE (ENABLED on GNOME 45)
```

Uninstall: `gnome-extensions disable soos-lockscreen@soos`, then remove
`/usr/share/gnome-shell/extensions/soos-lockscreen@soos`.

**Kill switch.** `sudo touch /etc/soos/lockwidget.disable` turns the extension off for every user
(the notice of the remote camera view too) without uninstalling anything; it is read at every lock, so it applies from the next lock.
Remove the file to turn it back on. Disabling the extension, removing it, the kill switch
or an error inside the extension each leave the stock GNOME unlock dialog and password unlock
exactly as they are (presence unlock does not depend on the extension either).

**Reduced motion.** The extension follows `org.gnome.desktop.interface enable-animations`
(Settings → Accessibility → Reduce Animation, or
`gsettings set org.gnome.desktop.interface enable-animations false`), read through the shell:
the words and the colours change at once, the banner and the curtain do not move while a scan
runs, the eyes only look around slowly and blink (§14), and the design disappears at the unlock
without an exit.
`SOOS_REDUCE_MOTION` and `--reduce-motion` (§8) do not apply to GNOME.

**Motion** (tokens of `Docs/UI_MOTION.md`): lines change in 180 ms, a word of the banner leaves
and the next one comes in 180 ms each, the light of the
curtain in 260 ms; while a scan runs there is one movement per 1200 ms, for at most 4.8 s after the
scan started, then nothing is redrawn until the state changes. The banner and the curtain draw
nothing at rest. The eyes are paced by their core, which slows down and sleeps by itself (§14): about
20 frames per second at rest, 6 to 8 % of one core, and 30 while they look around during a scan, about
40 % (at most 5.5 s, then a pause; measured headless at 2560x1600, battery use: GitHub #1018).

**Checking a change.** `scripts/gnome_lockscreen_check.sh [directory]` plays every design and every
state in a real GNOME Shell inside a sandbox (no network, no system bus, its own home), checks what
is on the stage and writes pictures. `MONITORS=2` adds a second monitor. It never touches your
session, and does nothing on a PC without `gnome-shell` or `bwrap`.

**Troubleshooting.**

| Symptom | Check |
|---|---|
| `gnome-extensions enable` prints that the extension does not exist | the shell reads system extensions at start: log out and back in after copying |
| State `OUT OF DATE` | the running GNOME version is not in `shell-version`; nothing is shown and the stock lock screen is unchanged |
| State `ERROR` | `journalctl --user -b -g soos-lockscreen` (or `journalctl -b /usr/bin/gnome-shell`); the stock lock screen is unchanged |
| Design always idle | `soos-lockstatus` missing from `/usr/bin` and `/usr/local/bin`, not root-owned, or writable by group or others (one warning per lock in the journal); `soos-lockstatus --watch --remote-view` fails with a usage error (a `soos-lockstatus` older than the extension: update both); otherwise as in §9 |
| Nothing at all | `design = "off"`; kill switch `/etc/soos/lockwidget.disable` present; extension disabled for this user |
| A small card with a star, or a card in the middle of the screen | an installed extension older than 2026-12-26: update soos, then log out and back in once (versions before 2026-12-28 do not take an update over by themselves) |

## 12. Intruder alarm vignette (quickshell)

> **Photosensitivity warning.** When the intruder alarm goes off, this vignette flashes the screen
> until the alarm is disarmed or the PC is unlocked, well after the 30 s siren ends. It flashes the
> screen edges in saturated red at about **8.3 Hz** inside each burst (3 flashes of 60 ms on and 60 ms off,
> then 400 ms dark, a 760 ms period). That is above the **WCAG 2.3.1** general flash threshold of
> 3 flashes per second, and the red-flash rule applies. The transparent centre (64 % × 64 % of the
> screen) reduces the flashing area but does not remove the risk. If anyone who may see the screen
> is sensitive to flashing light, set **`SOOS_REDUCE_MOTION=1` in the locker's environment**: the
> vignette then pulses at **1 Hz** (500 ms on, 500 ms off), below the threshold. The
> `--reduce-motion` flag of §8 belongs to the soos binaries and does not apply to a QML locker;
> only the variable does. The strobe stays the default (owner decision Q9 of GitHub #743).

GitHub #743 part 2, ADR 2026-12-10 "Intruder Alarm: Local Lock-Screen Trigger of the Ring Through
the New `soos-intruder` Crate" (amendments "PR 2, screen vignette" and "Part 2b, flash until disarm
or unlock"), matrix ITA26 to ITA35. The alarm itself is described in `Docs/REMOTE_COMPANION.md`
section 2n. Disarming never unlocks the PC.

### 12.1 The signal file

`$XDG_RUNTIME_DIR/soos-intruder-alarm.json` (`soos_intruder::alarm_signal`, `Docs/INTRUDER_CRATE.md`)
is signal **v2** (GitHub #743 part 2b). Its meaning does not depend on the reader:
**`flash: true` means "the lights should flash now"**. `soos-remote` writes it when the intruder
alarm fires (even when the siren cannot play), and refreshes it every **10 s** while the flash
lasts:

```json
{"v":2,"flash":true,"since_unix_ms":1765450000000,"refreshed_unix_ms":1765450020000,"until_unix_ms":1765450055000}
```

When nothing flashes the file says
`{"v":2,"flash":false,"since_unix_ms":0,"refreshed_unix_ms":0,"until_unix_ms":0}`. The times are
wall-clock unix milliseconds (QML has no monotonic clock):
- `since_unix_ms` is when the flash began (informational; readers may ignore it);
- `refreshed_unix_ms` is the writer's last heartbeat;
- `until_unix_ms = refreshed_unix_ms + 35000`.

The flash outlives the 30 s siren: it lasts until the alarm is disarmed (the `soos` switch,
the phone with a passkey, or deleting the state file) or a successful unlock of the session is
observed. The kill switch, session loss and a stop or crash of `soos-remote` end it too.
**Disarming never unlocks the PC.** The file is mode 0600, written atomically (temp file and rename;
a symbolic link planted at the path is replaced, never followed), cleared when the flash ends and at
every start of `soos-remote` while the intruder alarm is configured. Only the intruder alarm writes
`flash: true`; a find-my-PC ring never starts the flash.

**Reader rule** (one rule for every reader). The signal is live only when `v` is `2`, `flash` is
`true`, both `refreshed_unix_ms` and `until_unix_ms` are numbers, the file is at most 256 bytes, and

```text
refreshed_unix_ms - 1000 <= now < until_unix_ms   and   now < refreshed_unix_ms + 35000
```

Liveness is bounded by the **last refresh**: a crashed, killed or frozen writer stops every reader
within 35 s, and the second bound caps a hand-written or forged expiry the same way. Three missed
heartbeats still fit in the 35 s. Anything else (no file, bad JSON, another version, a larger file)
is not live. A wall clock that steps forward, or back by more than 1 s, ends the vignette early
(fail-off); a live writer refreshes at once after a step, so the vignette resumes within about 1 s.

**Rollout.** A snippet written for signal v1 (it tested `s.v === 1`) treats a v2 file as not live,
so the vignette stays off until the snippet below is pasted; a v2 snippet against an older
`soos-remote` that still writes v1 is off too. Update both in the same rebuild.

### 12.2 The snippet

One reader and one strobe per locker process, at the root of the shell, so every screen flashes in
step. The strobe is a table-driven single `Timer`: `[60, 60, 60, 60, 60, 460]` ms (on, off, on, off,
on, off plus the 400 ms pause; even steps are on), which runs exactly the 760 ms period of
`soos_intruder::strobe` (an invariant pins the table to the crate's constants). A burst starts when
the reader sees the signal go live, never mid-burst. The vignette is four gradient bands, red at the
edge and transparent inward, each 18 % of the smaller screen side deep, so the central 64 % × 64 %
stays fully transparent and the clock and the password field stay visible. It never takes input:
`enabled: false`, `focus: false`, `activeFocusOnTab: false`, no pointer or key handler. The
password is typed and checked exactly as before. The snippet contains no `${` and no two single
quotes in a row, so it pastes unchanged into a Nix indented string.

**Part A**, at the root of the shell (inside `ShellRoot { id: root … }`; it uses `root.active`, true
while the session lock is shown, and `root.preview`, true in a preview window; rename them to your
locker's own properties):

```qml
// soos intruder alarm vignette, signal v2 (Docs/LOCKSCREEN_WIDGET.md section 12).
readonly property string soosAlarmPath: (Quickshell.env("XDG_RUNTIME_DIR") || "") + "/soos-intruder-alarm.json"
readonly property bool soosAlarmReduced: Quickshell.env("SOOS_REDUCE_MOTION") === "1"
readonly property var soosAlarmStrobeSteps: [60, 60, 60, 60, 60, 460]
readonly property var soosAlarmReducedSteps: [500, 500]
readonly property var soosAlarmSteps: soosAlarmReduced ? soosAlarmReducedSteps : soosAlarmStrobeSteps
property real soosAlarmRefreshed: 0
property real soosAlarmUntil: 0
property int soosAlarmStep: 0
property bool soosAlarmFlash: false

function soosAlarmRead(text) {
    let refreshed = 0;
    let until = 0;
    if (text.length > 0 && text.length <= 256) {
        try {
            const s = JSON.parse(text);
            if (s.v === 2 && s.flash === true && typeof s.refreshed_unix_ms === "number" && typeof s.until_unix_ms === "number") {
                refreshed = s.refreshed_unix_ms;
                until = s.until_unix_ms;
            }
        } catch (e) {
        }
    }
    soosAlarmRefreshed = refreshed;
    soosAlarmUntil = until;
}
function soosAlarmLive() {
    const now = Date.now();
    return soosAlarmUntil > 0 && now >= soosAlarmRefreshed - 1000 && now < soosAlarmUntil && now < soosAlarmRefreshed + 35000;
}

FileView {
    id: soosAlarmFile
    path: root.soosAlarmPath
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.soosAlarmRead(text())
    onLoadFailed: root.soosAlarmRead("")
}
// An atomic rename can drop the file watch: re-read every second while locked.
Timer {
    interval: 1000
    repeat: true
    running: root.active || root.preview
    onTriggered: soosAlarmFile.reload()
}
Timer {
    id: soosAlarmStrobe
    repeat: true
    running: (root.active || root.preview) && root.soosAlarmLive()
    interval: root.soosAlarmSteps[root.soosAlarmStep]
    onRunningChanged: {
        root.soosAlarmStep = 0;
        root.soosAlarmFlash = running;
    }
    onTriggered: {
        if (!root.soosAlarmLive()) {
            root.soosAlarmUntil = 0;
            root.soosAlarmFlash = false;
            return;
        }
        root.soosAlarmStep = (root.soosAlarmStep + 1) % root.soosAlarmSteps.length;
        root.soosAlarmFlash = root.soosAlarmStep % 2 === 0;
    }
}
```

- `running` of the strobe is a binding over `soosAlarmLive()`, re-evaluated on each read; the expiry
  is caught by the `onTriggered` check, which zeroes `soosAlarmUntil` and so stops the timer.
- A heartbeat rewrites the file and the reader updates `soosAlarmRefreshed`, then `soosAlarmUntil`;
  the signal stays live throughout, so `running` stays `true` and the burst is never restarted
  mid-rhythm.
- Changing `interval` on a running Qt `Timer` restarts it, so each step lasts exactly its table value.
- The `FileView` keeps its default asynchronous loading (never `blockLoading` or `blockAllReads`), so
  a FIFO planted at the path can never freeze the locker's interface or the password entry.

**Part B**, a component anywhere in the same file (for example next to the locker's other inline
components):

```qml
component AlarmVignette: Item {
    id: vignette

    readonly property real band: Math.round(Math.min(width, height) * 0.18)
    readonly property color edge: Qt.rgba(1, 0, 0, 0.85)
    readonly property color clear: Qt.rgba(1, 0, 0, 0)

    visible: root.soosAlarmFlash
    enabled: false
    focus: false
    activeFocusOnTab: false
    z: 1000

    Rectangle {
        anchors { left: parent.left; right: parent.right; top: parent.top }
        height: vignette.band
        gradient: Gradient { GradientStop { position: 0; color: vignette.edge } GradientStop { position: 1; color: vignette.clear } }
    }
    Rectangle {
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        height: vignette.band
        gradient: Gradient { GradientStop { position: 0; color: vignette.clear } GradientStop { position: 1; color: vignette.edge } }
    }
    Rectangle {
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
        width: vignette.band
        gradient: Gradient { orientation: Gradient.Horizontal; GradientStop { position: 0; color: vignette.edge } GradientStop { position: 1; color: vignette.clear } }
    }
    Rectangle {
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        width: vignette.band
        gradient: Gradient { orientation: Gradient.Horizontal; GradientStop { position: 0; color: vignette.clear } GradientStop { position: 1; color: vignette.edge } }
    }
}
```

**Part C**, the use, as the **last** child of each `WlSessionLockSurface` (after the element that
holds the clock and the password field):

```qml
AlarmVignette {
    anchors.fill: parent
}
```

Optionally, the same three lines go after the content of a preview window, which allows a dry test
with a hand-written signal file.

### 12.3 Plugging it into a quickshell locker

**Any quickshell locker:** part A at the root, part B anywhere in the file, part C as the last child
of each `WlSessionLockSurface`. Declared last with `z: 1000`, the vignette draws above the
background, the clock and the field; with `enabled: false` it receives no pointer or key event, and
the element that has the keyboard focus keeps it.

**The owner's `mono-lock` scene** (NixOS home-manager: the QML is the `monoLockQml` string, copied as
`shell.qml` of the `mono-lock-scene` derivation and run by the user unit `mono-lock.service`, so
`XDG_RUNTIME_DIR` is set):

1. Part A goes inside `ShellRoot { id: root`, for example right after the `IpcHandler { target:
   "lock" … }` block; it uses the scene's `root.active` and `root.preview`.
2. Part B goes next to `component Glass: Rectangle { … }`, at the end of `ShellRoot`.
3. Part C goes inside `WlSessionLockSurface { id: surf`, after the `Face { … }` element (`Face` keeps
   the keyboard focus, so the password is still typed and checked). Optionally also after the `Face`
   of the preview `FloatingWindow`.
4. For the 1 Hz pulse, add `export SOOS_REDUCE_MOTION=1` to the `monoLockDaemon` script.
5. Rebuild (`sudo nixos-rebuild switch --flake /etc/nixos#nixos`), then
   `systemctl --user restart mono-lock.service` (the scene runs as a daemon).

**Dry check** (no alarm needed): write a live signal by hand, then open the preview
(`MONO_LOCK_PREVIEW=1` on the owner's scene) or lock the screen:

```sh
now=$(date +%s%3N)
printf '{"v":2,"flash":true,"since_unix_ms":%s,"refreshed_unix_ms":%s,"until_unix_ms":%s}' "$now" "$now" "$((now+35000))" > "$XDG_RUNTIME_DIR/soos-intruder-alarm.json"
```

The vignette flashes for 35 s (no writer refreshes a hand-written file), then stops by itself; the
password field keeps working meanwhile.
With `SOOS_REDUCE_MOTION=1` it pulses once per second instead.

**Other lockers**: hyprlock shows a 0.5 Hz approximation of this vignette and `soos-lock-widget`
(swaylock-plugin) draws the strobe itself; see §13. GNOME has no vignette yet (a
follow-up of GitHub #743 through `--watch --alarm`).

### 12.4 Limits

- **Start and end delay.** The signal is written within about 1 s of the fire. After a disarm, an
  unlock or the kill switch the engine clears it on its next tick (about 1 s), plus up to 1 s more
  when the file watch was lost (the 1 s re-read). A find-my-PC ring never starts the vignette; one
  started while an earlier alarm still flashes leaves the flash on.
- **Stale file.** A crashed, killed or frozen `soos-remote`, or a power loss, never leaves a vignette
  for more than 35 s after the last heartbeat; the next start of `soos-remote` with the intruder
  alarm configured clears the file at once.
- **Suspend.** Nothing is written while suspended. After a resume the reader may be past
  `refreshed + 35 s` until the next heartbeat (at most one engine tick), so the vignette pauses
  briefly, then resumes while the alarm still flashes.
- **A stuck lock hint (GitHub #706).** When logind does not report an unlock, the flash lasts until a
  disarm. The lock-screen vignette is not visible once the locker is gone; disarm from `soos` or
  the phone.
- **Same-uid writers.** `$XDG_RUNTIME_DIR` is private (0700), so only your uid (or root) can write the
  file. A program running as you can fake it (a nuisance flash, at most 35 s after each forged
  `refreshed_unix_ms`, never an input block) or delete it (no vignette; the sound is unaffected).
- **A write failure** never changes the alarm: the sound, the push and the status go on, and
  `soos-remote` writes one rate-gated audit line `intruder alarm light failed`.

## 13. Intruder alarm vignette on other lockers

GitHub #743 part 4, ADR 2026-12-10 "Intruder Alarm …" (amendment "Part 4, other lockers"), matrix
ITA43 to ITA48. The same red edge vignette as §12 (band `0.18 × min(width, height)` per edge,
`rgba(255, 0, 0, 0.85)` at the edge fading to transparent, a clear 64 % × 64 % centre) on lockers
that cannot run the QML snippet.

### 13.1 The reader and the photosensitivity warning

> **Photosensitivity warning.** On `soos-lock-widget` (swaylock-plugin) the vignette is the §12
> strobe: about **8.3 Hz** inside each burst, above the **WCAG 2.3.1** threshold of three flashes
> per second, with the red-flash rule. `SOOS_REDUCE_MOTION=1` in the locker's environment (or the
> widget's `--reduce-motion`) gives the **1 Hz** pulse instead. On **hyprlock** the vignette is a
> **0.5 Hz blink** (about 1 s on, 1 s off): each output changes **at most once per second**, below
> the WCAG 2.3.1 threshold. With several outputs each one blinks on its own timer, so the outputs
> together can show more changes per second, still at most one change per second per output. Do
> not take the hyprlock rate as a reason to consider the strobe safe.

Every reader goes through `soos-lockstatus` (`soos_lockstatus::alarm`), which applies the reader
rule of §12.1 through `soos_intruder::alarm_signal::read_alarm_signal`: the runtime directory must
be absolute, owned by the user and private (no group or other bit); the file is opened with
`O_NOFOLLOW | O_NONBLOCK`, must be a regular file of the user, not group- or other-writable, and at
most 256 bytes; then `AlarmSignal::is_live` decides. Any error reads as "not live" (fail-off). No
reader ever writes the signal: only `soos-remote` does.

### 13.2 `soos-lock-widget` (swaylock-plugin)

> **Photosensitivity warning.** The widget shows the §12 **strobe** by default: three 60 ms
> flashes, then 460 ms dark (a 760 ms period, about 8.3 Hz inside each burst), in saturated red over
> about 59 % of the screen. That is above the **WCAG 2.3.1** threshold of three flashes per second.
> Set `SOOS_REDUCE_MOTION=1` in the locker's environment, or start the widget with
> `--reduce-motion`, to get the **1 Hz** pulse (500 ms on, 500 ms off) instead.

Nothing to configure: the widget of §4 shows the vignette by itself (GitHub #743 part 4b,
`crates/lock-widget/src/vignette.rs`).

- **Reading.** A timer re-reads the signal every 500 ms (`ALARM_WATCH_POLL_MS`) on the widget's
  main thread through `soos_lockstatus::alarm::alarm_live` (the reader rule of §13.1). It never
  waits for the daemon: the scan-state poller is unchanged. The vignette starts at most 0.5 s after
  the signal is written and ends at most 0.5 s after it stops being live (expiry, idle write or
  deletion). A read that changes nothing draws nothing.
- **Rhythm.** The steps come from `soos_intruder::strobe::steps` (strobe ×3, or the 1 Hz pulse
  under reduced motion, the widget's existing `resolve_motion_prefs`). A burst starts on at the
  widget's monotonic time of the first live read; a heartbeat that keeps the signal live never
  restarts it, and a gap starts a new one. One strobe timer, armed only while live, wakes at the
  absolute deadline of each edge computed from the burst origin, so the steps never drift and every
  output flashes in step (one draw of all outputs per edge).
- **Layering.** The vignette is drawn on the widget's background layer: what lies behind the design
  (the bands of the curtain included), vignette, then the island, the words and the remote view line,
  which stay on top of it where they overlap. The light of the curtain shows through the red. The vignette never writes the centre
  (64 % × 64 %), and swaylock-plugin draws its own indicator above the layer. No seat is bound: the
  vignette can neither read nor block input.
- **Skipped, never shifted.** When the compositor still holds every buffer of an output, the frame
  is retried after 33 ms and draws the state of its own time: a flash can be skipped on that
  output, but the rhythm is never shifted.
- **Cost and memory.** The colours of the bands are computed once per output size into a cache of
  `4 × (band + band²)` bytes (151 320 bytes at 1920 × 1080), built at the first live frame and
  dropped when the output is resized or removed. Each edge only copies cached rows into the four
  bands, with no per-pixel arithmetic and no allocation. All caches together stay within
  `MAX_VIGNETTE_CACHE_BYTES` (9 000 000 bytes); an output whose cache would pass it, or cannot be
  allocated, shows no vignette (fail-off, one stderr line per run, never the alarm state). The CPU
  figure of §13.4 is an offline estimate until the host measurement E-W2.
- **Pending host checks.** The swaylock-plugin device checks E-W1 to E-W4 (look, CPU, multi-output
  phase, start and end latency) are recorded as pending owner device checks (matrix ITA46, ITA47).

### 13.3 hyprlock

hyprlock (checked against **0.9.5**) cannot show the strobe: the strobe is **not achievable** on
hyprlock, because the only image reload clock counts whole seconds (`reload_time`,
`src/renderer/widgets/Image.cpp:70-76`, and the same in `Background.cpp:299-304`), there is no
animated image path in `Image.cpp`, and a `label` renders text only. The closest approximation is
an `image` whose `reload_cmd` switches between an "on" SVG frame and a transparent "off" frame:
a **0.5 Hz** blink (1 s on, 1 s off) with the geometry and colour of §12.

**Set-up, once per output size** (the frames are plain files of your choice; `soos-lockstatus`
only prints them):

```sh
soos-lockstatus --alarm-svg on  --frame-size 1920x1080 > ~/.config/hypr/soos-alarm-on-1920x1080.svg
soos-lockstatus --alarm-svg off --frame-size 1920x1080 > ~/.config/hypr/soos-alarm-off-1920x1080.svg
```

`--frame-size` is the output's size in pixels, `WxH`, each side 1 to 8192. The "on" frame holds
the four gradient bands; the "off" frame is an empty transparent document of the same size. Both
are fixed text (no script, no external reference, no text element).

**Block**, appended to `~/.config/hypr/hyprlock.conf`, one per output:

```ini
# soos intruder alarm vignette for hyprlock (Docs/LOCKSCREEN_WIDGET.md section 13.3).
image {
    monitor = DP-1
    path =
    size = 1080
    rounding = 0
    border_size = 0
    reload_time = 1
    reload_cmd = soos-lockstatus --alarm-frame --on-path ~/.config/hypr/soos-alarm-on-1920x1080.svg --off-path ~/.config/hypr/soos-alarm-off-1920x1080.svg
    position = 0, 0
    halign = center
    valign = center
    zindex = 0
}
```

Put only `--on-path` and `--off-path` after `--alarm-frame`: any other flag of another mode
(`--format`, `--interval-ms`, `--remote-view`, `--alarm`) is a quiet usage error, the command
prints nothing and hyprlock keeps the transparent frame, so the vignette never shows.

- `monitor =` names the output; `size =` is the output **height** in pixels. hyprlock draws an image
  at `size` pixels on its shorter side and scales the texture by `max(size / w, size / h)`
  (`Image.cpp:150-160`), so a frame with the output's aspect ratio and `size` = its height covers
  the output. One block per output, each with its own `monitor =`, `size =` and frame files. On a
  scaled output `size` is in hyprlock's viewport units (to confirm on the host, E-H2).
- `path =` is empty: hyprlock draws nothing until the first reload (at most 1 s) and may log one
  image error. If your hyprlock refuses an empty path, use
  `path = ~/.config/hypr/soos-alarm-off-1920x1080.svg`.
- `rounding = 0` and `border_size = 0` keep the frame edge to edge (the defaults draw a 4 px border).
- `zindex = 0`: the centre is transparent, so the input field and the labels stay visible whatever
  the (unspecified) order of widgets of equal `zindex` (`Renderer.cpp:396` sorts unstably). A widget
  you place inside the edge bands should get `zindex = 1`.
- `reload_cmd` runs through `/bin/sh -c` (`spawnSync`, `src/helpers/MiscFunctions.cpp:145-156`),
  so the shell expands the word-initial `~` of each path. `soos-lockstatus` prints the path
  **verbatim** and never expands it; hyprlock resolves `~` and symbolic links itself
  (`MiscFunctions.cpp:16-31`). A path that contains spaces must be quoted inside `reload_cmd`
  (for example `--on-path '/home/me/my frames/on.svg'`). A path is at most 1024 bytes and has no
  control character.

`soos-lockstatus --alarm-frame` prints the on path while the signal is live and the wall clock is
in the first half of a 2 s period, else the off path, without a newline, and exits 0. It never
contacts the daemon, never writes a file, never writes to stderr, reads only `XDG_RUNTIME_DIR` and
the one signal file, and is meant to finish within 50 ms (it runs on hyprlock's main loop:
`src/core/hyprlock.cpp:458-482` processes timers there, so a slow command would block the
rendering). Every error, and a panic, prints the off path. A usage error (missing or invalid path,
unknown flag) prints **nothing** and exits 0, like `--once`: hyprlock then never loads a frame, so
no vignette is shown. `--reduce-motion` and `SOOS_REDUCE_MOTION` do not change it (0.5 Hz is
already slower than the 1 Hz reduced pulse). `packaging/lockscreen/hyprlock-soos.conf` does not
include this block: it depends on each output's size.

### 13.4 Limits

One table for all lockers.

| | quickshell snippet (§12) | `soos-lock-widget` (swaylock-plugin) | hyprlock 0.9.5 |
|---|---|---|---|
| Flash pattern | strobe ×3, exact | strobe ×3, exact (absolute timer deadlines; one compositor frame of jitter) | **about 0.5 Hz blink** (1 s on, 1 s off). The reload period is 1 s plus the command's run time plus loop latency, because the timer is re-planted after each callback (`Image.cpp:20-25`, `Timer.cpp:3-10`), so a periodic 2 s on or 2 s off phase appears; it can only get slower, never faster. The strobe is impossible: `reload_time` counts whole seconds (`Image.cpp:70-76`) |
| Reduced motion (`SOOS_REDUCE_MOTION=1`) | 1 Hz pulse | 1 Hz pulse (or `--reduce-motion`) | unchanged 0.5 Hz (already slower than 1 Hz) |
| WCAG 2.3.1 | above the threshold by default (about 8.3 Hz in a burst); warning | same as quickshell | below the threshold: at most one change per second per output |
| Start after the signal is written | ≤ 1 s (watch, else 1 s re-read) | ≤ 0.5 s (500 ms re-read) | about 2 s, at worst about 3 s (a reload that lands at the end of an off half pushes the next ones into the following off half) |
| End after the signal stops being live | ≤ 1 s | ≤ 0.5 s | about 1 s (the next reload prints the off frame) |
| Multi-monitor | in step (one strobe per locker process) | in step (one strobe timer) | one block per output; each block reloads on its own timer, so outputs can be up to about 1 s out of phase |
| Centre | transparent 64 % × 64 % | untouched 64 % × 64 % | transparent 64 % × 64 % |
| Input | never (`enabled: false`) | never (no seat) | never (an `image` without `onclick`) |
| If the soos command fails | n/a | n/a | **the last frame stays** (`Image.cpp:35-45`: an empty output keeps the image; an invalid texture keeps the old asset) until the next successful reload or the unlock; a frozen "on" frame is possible if `soos-lockstatus` disappears mid-lock; a flag of another mode on the `reload_cmd` line prints nothing on every reload, so the vignette never shows (compare the line with the Options by mode table of §6). Cosmetic, lock-screen only |
| Cost | Qt timers | < 2 % of one core while live (offline estimate; host measurement E-W2 pending), nothing when not live except a 500 ms file read | one `/bin/sh` and one `soos-lockstatus` per second per block, on hyprlock's main loop (50 ms budget, typically a few ms) |
| HiDPI | Qt | logical size, as today | `size` in hyprlock's viewport units (to confirm on a scaled output, E-H2) |
| Not covered | — | — | per-output set-up by hand; no packaged file |

## 14. Lock-screen eyes (quickshell, opt-in)

GitHub #840, ADR 2026-12-14 "Opt-In Lock-Screen Eyes Companion", spec
`AI/architect_spec_lock_eyes.md`, matrix LEY0 to LEY19. A band of LED dots flush with the top edge
of the main monitor (an inverted trapezoid: flat wide top, slanted sides, a narrower rounded
bottom) with two upright capsule eyes. The eyes look around, blink, fall asleep when nothing
happens, and react to what the lock screen already shows: the soos scan (wide eyes, a laser sweep,
sonar rings and sparkles drawn only on the background dots, never on the eyes), the presence
intent prompt (a slow double blink), a face that was not recognised, the intruder alarm vignette
(steady red eyes), the remote camera view line (a glance up at the camera), the locker's own wrong
password and unlock, and the clock (night owl lids, a few date eggs). Poking the band makes it
wobble, then dizzy, then squeeze its eyes shut; the fifth poke peels it off into a small padlock
companion that lives at the bottom of the screen until it climbs back (§14.7). **Off by default.**

### 14.1 Turning it on and off

The per-user file `$XDG_CONFIG_HOME/soos/lock-eyes.toml` (else `~/.config/soos/lock-eyes.toml`),
next to `remote.toml`, is the only switch. `soos` writes it with its **Lock-screen eyes** row:

```toml
# soos lock-screen eyes (Docs/LOCKSCREEN_WIDGET.md section 14). Off by default.
enabled = true
density = 124
```

`density` is the number of dots across the band: 124 (default), 160 or 200. No file, an empty or
invalid file, an unknown or duplicate key, another density, a file larger than 512 bytes, a
symbolic link, a file of another user or a group- or other-writable file all read as **off**
(0644 written by hand is accepted). The GUI writes the file 0600, atomically, under
`lock-eyes.toml.lock`, and keeps a valid density; it refuses to run the change as root.

| Kill path | Effect | Delay |
|---|---|---|
| the `soos` switch | on or off | the next 500 ms tick, also on an open lock screen |
| `rm ~/.config/soos/lock-eyes.toml` (from anywhere, SSH too) | off | at most 500 ms |
| editing the file by hand | on, off or another density (an invalid edit is off) | at most 500 ms |
| `SOOS_LOCK_EYES=0` in the locker's environment | the `Loader`s stay inactive: the module is never loaded and the feed never started (a locker-side safety gate, not a user toggle) | locker restart |
| removing the plugging lines from the locker | gone | locker rebuild |

There is no phone toggle and no NixOS option (owner ruling of 2026-12-14). The setting is
cosmetic and same-uid only: a program running as you can turn the eyes on or off or feed them
fake states, which it could already do worse as that user.

### 14.2 What it reads

Only what the lock screen already shows. `soos-lockstatus --watch --remote-view --alarm --eyes`
(§6) gives the scan state, the remote view flag, the alarm flag and the setting; the locker may
call three content-free hooks: `passwordRejected()` (its own PAM conversation failed),
`unlocking()` (optional, only if it keeps its surface for an exit animation) and `keystroke()`
(optional; no key value, no length). There is still **no "recognized" state** (§2): the happy
reaction follows the locker's own unlock. The eyes never see a key value, text, the password
length, a camera image, a user name or a path. A daemon that does not answer looks idle.

**Face in view** (GitHub #840, ADR 2026-12-20 "Face-in-View Signal for the Lock-Screen Eyes").
With `--eyes` the bridge asks the daemon with `LockStateFace` (`Docs/IPC_PROTOCOL.md` §14.1) and,
when the daemon gives the signal, writes one more key right before `eyes`:
`"face":true|false`, true while the face detector has seen a face during the current scan (a
coarse bit: never whether the face matched or passed presentation-attack detection, never a
score or an identity; visible 400 ms after the inference that saw it, cleared when the scan's end
is revealed). A daemon older than the signal gives none: the line keeps its six keys and the eyes
behave as before (`T.scanCooldown` alone). The key is read by `Core.parseFeedFace`; no other
adapter reads or shows it, and it is never rendered as words. When the daemon closes the
connection on the face request (a daemon older than the signal, but also a daemon restarting),
the bridge asks the plain way and does not send the face request again for 30 s: the eyes behave
as without the signal meanwhile.

### 14.3 Plugging it into a quickshell locker

The module is installed in `<prefix>/share/soos/quickshell/SoosLockEyes/` (`LockEyesFeed.qml`,
`LockEyesEyes.qml`, `core/*.mjs`). The locker **never imports it**: a static import of a missing
or broken module makes quickshell refuse the whole configuration. It is loaded only through two
`Loader`s with constant `file:` URLs; a missing file, a syntax error or a construct the engine
rejects only leaves the `Loader` empty (`Loader.Error`), and the locker keeps working.

Part A goes at the root of the shell (it uses `root.active` and `root.preview`, as in §12.3).
Part B goes **last** inside the `WlSessionLockSurface` (here `id: surf`) of the main monitor only,
the one with the password field. Replace `/usr/share` with your install prefix (on NixOS the
profile path `/run/current-system/sw/share`, or a store path interpolated by home-manager):

```qml
// soos lock-screen eyes, part A (Docs/LOCKSCREEN_WIDGET.md section 14), at the shell root.
readonly property bool soosEyesAllowed: Quickshell.env("SOOS_LOCK_EYES") !== "0"
Loader {
    id: soosEyesFeedLoader
    active: root.soosEyesAllowed && (root.active || root.preview)
    source: "file:///usr/share/soos/quickshell/SoosLockEyes/LockEyesFeed.qml"
}
readonly property int soosEyes: soosEyesFeedLoader.status === Loader.Ready && soosEyesFeedLoader.item ? soosEyesFeedLoader.item.eyes : 0

// soos lock-screen eyes, part B: the last child of the main monitor's WlSessionLockSurface.
Loader {
    id: soosEyesLoader
    anchors.fill: parent
    active: root.soosEyesAllowed && root.soosEyes > 0 && surf.screen === Quickshell.screens[0]
    source: "file:///usr/share/soos/quickshell/SoosLockEyes/LockEyesEyes.qml"
}
Binding {
    target: soosEyesLoader.item
    when: soosEyesLoader.item !== null
    property: "feed"
    value: soosEyesFeedLoader.item
}
```

`Quickshell.screens[0]` is the default for the main monitor; a locker whose field lives on another
output compares with its own screen instead. The `Binding` hands the feed to the eyes and re-binds
when the feed reloads. Each optional hook call is the **first statement** of its caller, on
one line inside its own guard, so that a missing, half-destroyed or broken module, or anything it
throws, is a no-op and the locker's own code (the unlock, the key) always runs:

```js
try { if (soosEyesLoader.item) soosEyesLoader.item.passwordRejected(); } catch (e) {}
try { if (soosEyesLoader.item) soosEyesLoader.item.unlocking(); } catch (e) {}
try { if (soosEyesLoader.item) soosEyesLoader.item.keystroke(); } catch (e) {}
```

The first one goes in the locker's failed-password handler, the second in its unlock handler, the
third at the top of its key handler (every key, before any early return). Inside the module each
hook body is itself a single `try` block that only sets a bounded counter. The module takes no
keyboard focus, has no key handler and no text input: its only input items are a passive
`HoverHandler` (the eyes follow the pointer) and one `MouseArea` over the band (pokes) and, once
the band has fallen off, over the padlock companion (§14.7). It accepts only a press on the band's
outline or on the companion; every other pointer event reaches the locker unchanged, and the
password field keeps the keyboard focus.

**The owner's `mono-lock` scene**: part A inside `ShellRoot { id: root`, next to the part A of the
§12 vignette; part B inside `WlSessionLockSurface { id: surf`, after the §12 part C; rebuild, then
`systemctl --user restart mono-lock.service`.

**Dry check** (turns the eyes on, then open the preview with `MONO_LOCK_PREVIEW=1` or lock):

```sh
mkdir -p ~/.config/soos && printf 'enabled = true\n' > ~/.config/soos/lock-eyes.toml
```

`rm ~/.config/soos/lock-eyes.toml` turns them off again within 500 ms.

### 14.4 Motion, light and sound

- **Reduced motion** (`SOOS_REDUCE_MOTION=1` in the locker's environment, as §8): slow gaze, no
  stretch, shake, hop, jelly, sweep, ripples, sparks, darting or jitter; longer blinks; the band
  never falls off (no companion, pokes still poke).
- **Photosensitivity**: nothing flashes. A blink is 190 ms (420 ms reduced) and at most two
  happen per second; the alarm red is steady and its halo breathes once every 2.4 s; the scan
  effects only touch background dots. The Node suite checks every mood against the WCAG 2.3.1
  general and red flash thresholds and a stricter band-local rule (no change of the band's mean
  brightness faster than 3 per second), and runs the same checks on every frame of the companion
  (peel off, fall, throw, flight home, alarm and wrong-password reactions).
- **Scanning**: soos reports `scanning` for as long as the camera looks, often the whole lock.
  The scan look (the band's sweep, ripples and sparkles, the companion's look up, the giant's
  scan look) lasts 5.5 s after each switch into `scanning` (`T.scanLook`); then the eyes behave
  as when idle (and fall asleep) until the state leaves `scanning` and enters it again.
  A host that restarts its scan in cycles would replay the look in a loop, so a new look waits
  for a cooldown (owner ruling of 2026-12-17): 12 s from the start of the previous look
  (`T.scanCooldown`), doubled at each look while the scan keeps cycling, up to 5 minutes
  (`T.scanCooldownMax`), and back to 12 s once the feed stays out of `scanning` for 60 s
  (`T.scanCooldownReset`). A scan restart inside the cooldown is not a new feed state for the
  giant either, so it does not shrink the wall.
  **With the face-in-view signal** (§14.2, a daemon with GitHub #840) a scan look starts only when a
  face is in view: on the switch into `scanning` with a face, or when a face appears while the
  state stays `scanning`. It lasts `T.scanLook`, or as long as the face stays (a face missing for
  less than `T.faceGap`, 1.5 s, between two back-to-back host scans keeps it), at most
  `T.faceLookMax` (15 s) from its start, then the eyes rest. The cooldown above still caps the
  looks; its 60 s reset counts from the last face seen while scanning. Scanning without a face
  shows no look and does not shrink the giant.
- **Sound**: none, ever. The module has no sound element and runs no audio program.

### 14.5 Cost and fail-safe

The band is a `Canvas` (`Canvas.Cooperative`, `Canvas.Image`) on the locker's GUI thread: the
simulation steps at 30 fps during reactions, 20 fps awake idle, 10 fps asleep, and **no timer at
all** after 300 s without input or feed change (deep sleep) until the next input or change. A
step repaints only what changed on screen: an identical frame paints nothing (so the locker's
window draws no frame), a change repaints only the strip of dots around it (edges on the device
pixel grid, between two dot columns), and in the calm moods a change of a few dots waits up to
0.5 s and paints happen at most 10 times a second; the sleeping "z" moves in 0.5 s hops. With the setting off nothing is
loaded and the feed costs one `open` + `fstat` every 500 ms. Every failure ends with no eyes and
the lock screen exactly as without the module: a missing `soos-lockstatus` (quickshell's
`Process` reports no exit when the program cannot start, so it is not retried: the eyes stay off
for this lock), a helper that exits after it started (restarted with a 1, 2, 4, 8, 16, 30 s
back-off, reset by any valid line), a bad feed line (read as off), an exception in the core or
the painter (the band is removed for the rest of this lock), or five slow frames in a row (the
band drops to 10 fps, and five more remove it, with no further frame or repaint).

### 14.6 Limits

- quickshell, and GNOME Shell as one of its three designs (§11); `soos-lock-widget` (swaylock-plugin) only
  through a Rust port checked against golden frames; hyprlock is not supported (no sub-second
  animation path, §13.3).
- One monitor: the main one, with the password field.
- The happy reaction needs the locker's `unlocking()` hook and a surface that stays during its
  exit animation; most lockers drop the surface at once.
- Host checks pending on the owner's machine: the offscreen load probe and a deliberately broken
  module (E-LEY0), the look and reactions (E-LEY1), focus kept after pokes (E-LEY2), the CPU cost
  measured on quickshell (E-LEY3) and the switch while a preview runs (E-LEY4); for the companion,
  its look and feel (E-LEY5) and its CPU budgets (E-LEY6, §14.7).

### 14.7 The padlock companion

Spec `AI/architect_spec_lock_eyes_mascot.md` (PR B1a), matrix LEY20–LEY33 and LEY58. The fifth
poke within 4 s peels the band off: the notch wobbles, falls while it shrinks into a small
"Classic" padlock (a square body with the two eyes, no mouth, a plain white shackle that grows out
on the way down), lands dazed under orbiting stars, grows dotted legs and arms, and lives at the
bottom of the screen as a companion. It is the owner-approved mockup's own code
(`AI/reference/lock_eyes_mascot_v27.html`, its `Walker` class and the eye model it uses, ported to
`core/mascot_walker.mjs` and `core/mascot_eyes.mjs` with the mockup's constants, timings and
weights): a small brain (energy, annoyance, dizziness) picks each next move from the whole library
(resting, fidgets, walks and runs, tricks, a dozen props pulled from behind its back, music,
skateboard, climbing onto the clock, leaning on the field), limbs on springs and inverse
kinematics with the arm rule (hands beside the body in everyday poses, over it only for the
gestures that need its front), legs always behind, at most two limbs on the floor when it lies;
the shackle springs open on joy. It reacts to soos: scanning (it looks up and points, for at most
2.8 s even when the host reports `scanning` for minutes; only a new scan starts another), an unlock
(cheers, runs home), a wrong password or a missed face (facepalm or stomp), the intruder alarm
(panics), each new minute (points at the clock); its eyes follow a pointer seen in the last
1.2 s and it may walk over, wave or offer a high five. Drag it to carry it; shake it and it gets
dizzy; let it go while moving and it is thrown (it spins, bounces off the edges and lands on its
feet, its bottom or its back); drop it in the top third of the screen and it packs its limbs and
shackle, jumps up and spreads back into the band. After 40 s on the floor it may also go home by
itself. It also plays with the pointer (§14.8), and the notch can be pulled down into a giant LED
wall (§14.9).

- **Cosmetic only.** The companion is not in the authentication path and needs no key to leave;
  presses outside it (and outside the band) reach the locker unchanged, the password field keeps
  the keyboard focus, and every failure removes it with the rest of the module (§14.5).
- **Keep-out rectangles.** The companion keeps the field, the status line, the clock and the
  locker's buttons clear. A locker passes at most 4 rectangles in surface coordinates,
  `{ x, y, w, h, kind }`, with an optional `Binding`; `kind` is `"field"` or `"clock"` (any other
  value, or none, is a plain rectangle; the companion climbs onto the `"clock"` (feet above it)
  and leans next to the `"field"`); an entry with a
  non-finite, zero or negative size is dropped, and when no entry is valid the central 50 % × 50 %
  of the screen is kept clear. A companion that lands in a rectangle (grown by one dot pitch) walks
  off it (it runs when the free floor is far), it never picks a walk across one, and when no free
  floor is left it goes home. The rectangles shape where it walks, not what is drawn: on the lock
  screen the companion is always drawn whole, over everything (owner ruling of 2026-12-16; its
  layer sits above every other item of the module). It takes no input, so a press next to it
  still reaches the field. The core keeps the older cut as an option (`clipKeepOut: true`, the
  default of `createMascot`, used by the Node suite), which the module turns off with its
  `clipKeepOut: false` property.

```qml
// Optional (Docs/LOCKSCREEN_WIDGET.md section 14.7): rectangles the companion keeps clear.
Binding {
    target: soosEyesLoader.item
    when: soosEyesLoader.item !== null
    property: "keepOut"
    value: root.soosKeepOutRects()
}
```

  `soosKeepOutRects()` is a locker function that never throws, for example:

```js
function soosKeepOutRects() {
    try {
        const p = field.mapToItem(null, 0, 0);
        return [{ x: p.x, y: p.y, w: field.width, h: field.height, kind: "field" }];
    } catch (e) {
        return [];
    }
}
```

  (`mapToItem(null, …)` gives surface coordinates when the eyes fill the lock surface, as part B
  does; the value refreshes only when a property it reads changes.)
- **Hooks.** The three hooks of §14.3 keep their guarded form. A locker that wires all three
  declares it with the `lockerHooks` property (§14.9); only then can the giant mode be pulled.
- **Reduced motion**: the band never falls off; there is no companion at all.
- **Renderer.** The band stays the single `Canvas` of §14.5. The companion is not painted on it:
  its drawing code (the mockup's, unchanged) runs against a recording context
  (`core/mascot_canvas.mjs`) where every arc becomes a dot record, and a GPU dot renderer shows
  the records (`core/mascot_plan.mjs`): one pooled QtQuick `Image` per dot sharing a small disc
  texture generated once as a PNG `data:` URL (`core/mascot_texture.mjs`; no file, no second
  Canvas), the body plate a `Shape`, the sleepy "z" a `Text`. The dots of the limbs and the shadow
  sit in a frame at the walker's grid origin and the body's dots in an offscreen picture of the
  body, so a companion that walks moves a few items, not every dot; a dot that stays where it is
  keeps its item and only changed properties are written. The translucent glows around the lit
  dots are rendered offscreen and composited with their alpha, so overlapping glows are lit once,
  as a canvas fill does. The pools are capped (a dot past a pool's cap is dropped, never an
  error). The mockup's two per-dot rasterisers run as faster twins (`core/mascot_fast.mjs`) that
  the Node suite compares with the mockup's own, frame after frame.
- **Pacing and watchdog.** While it moves (walking, a trick, flying, held) a `FrameAnimation`
  steps it on every display frame (vsync, 60 Hz on the owner's host) with the real frame time,
  clamped to 100 ms; the mockup's simulation takes any time step (sub-stepped by 50 ms at most),
  so every display frame shows a new pose. Before, a 33 ms timer stepped it, so it moved at
  30 fps at best. 20 fps on the frame timer in a resting behaviour (standing,
  sitting, looking around, sighing, meditating, sleeping, leaning) with nothing flying around.
  At rest (standing, a dozing or sulking sit, asleep on its side) the simulation still runs every
  step with the mockup's timings, but a step is drawn only when its eyes or behaviour change (a
  glance, a blink, a lid, a mood), and its slow drifts (breathing, settling limbs, under half a
  device pixel per step) every 200 ms: about 6 drawn frames a second instead of 20. Five steps in
  a row over 50 ms cap it at 15 fps, five more send it home at once; an exception removes the
  module for the rest of the lock.
- **Cost.** On the owner's host (`scripts/lock_eyes_paint_bench.sh --window`, Hyprland at scale
  1.6, quickshell 0.3.1, Qt 6.11, a 1600 × 1000 floating window, a field keep-out rectangle,
  measured unlocked, 40 s a mode, one core), and the budgets the owner set on 2026-12-16 from it
  (the B1a budgets, 1.5 % resting and 15 % walking and airborne, were for a limbless body):

  | Mode | Measured (`46531398`) | Budget |
  |---|---|---|
  | eyes off | 0.3 % | — |
  | band only | 3.6 % | (PR A) |
  | companion resting | 18.4 % (every step drawn) | ≈ 5 % |
  | companion walking | 25.4 % | ≤ 27 % |
  | companion airborne | 32.3 % | ≤ 34 % (transient) |
  | free run | 25.9 % | ≤ 28 % |

  The ported companion runs the mockup's full simulation and drawing in the locker's JavaScript
  engine (about twenty times slower than a browser's on this code); most of the cost is that
  JavaScript, not the rendering. The owner accepted the walking, airborne and free-run figures
  to keep the mockup's quality; resting is cut by drawing only visible changes (above): offscreen,
  the companion's JavaScript at rest went from 3.7 ms a step at 20 drawn frames a second to
  1.7 ms a step at about 6 (the host figure is pending). Stepping it at the display rate
  (walkthrough 427) roughly doubles the frames while it moves; offscreen (software scene graph,
  one core) walking went from 30 to about 52 drawn frames a second and from 63 % to 96 % of a
  core, so the walking and free-run figures above will rise on the host (the owner prefers the
  smoothness; the host figure is pending).
- **If a locker ever dies while the session is locked**: switch to a text console, roll the system
  back to the previous generation (on NixOS `sudo nixos-rebuild switch --rollback`), restart the
  locker's user service, and unlock with the password. `loginctl unlock-session` only helps while
  the locker still runs.


### 14.8 Pointer games and the notch paw

Spec `AI/architect_spec_lock_eyes_mascot.md` §6, matrix LEY42–LEY45 (PR B3). The companion plays
the mockup's own pointer games (`Walker.pointerPlay`), picked by its brain with a cooldown each,
at least 2.5 s between any two, the last two rarely repeated, gated by its mood:

| Game | Trigger | What it does | Cooldown |
|---|---|---|---|
| catch | the pointer resting low on the screen or near it (one roll per resting pointer) | notices, crouches and wiggles, stalks, leaps; caught: holds up a dotted copy of the arrow (the trophy); missed: looks around and grumbles; too high: a few jumps, then a shrug | 14 s |
| pet | slow strokes over its head | leans in with happy eyes, then follows a little | 8 s |
| tickle | fast wiggles over its body | squirms and giggles, pushes the pointer away; annoyed: stomps instead | 9 s |
| flinch | the pointer rushing at it | ducks and covers; twice within 20 s: a suspicious stare | 4 s |
| inspect | the pointer resting far away for 2.5 s | looks, sometimes walks over to study the spot | 16 s |
| peekaboo | the pointer leaves the screen while it watched | searches with a hand over its eyes, waves when it comes back | 9 s |
| cuddle | the pointer resting on it for 1.8–5 s, not annoyed | hugs it and dozes; any move wakes it | 25 s |

A game never takes it off the free floor it started from (keep-out, §14.7): a stalk or an
inspection stops at the edge of a blocked floor. The real pointer is never moved, hidden or
reshaped: the trophy is dots, and the module has no cursor property.

**The notch paw.** Rarely, a pointer resting 0.7–6 s just below the notch (0.2 to 2.6 band
heights below it, within 30 % of the band's width of its centre) gets a little dotted paw with
toe beans reaching down at it and swatting (1 s; one roll per resting pointer, 55 %, then 12 s of
cooldown), while the eyes look at it. The notch only (not while the companion is out, the wall
is shown or a pull is held), never with reduced motion. It takes no input.

### 14.9 Giant mode

Spec `AI/architect_spec_lock_eyes_mascot.md` §7 and owner ruling M10, matrix LEY46–LEY57 (PR C).
The mockup's giant mode (`startGiant`, `giantState`, `giantBrain`, `giantOverlay`, `renderGiant`,
`pullView`), ported to `core/giant.mjs` with its constants, timings and weights.

- **Entry, only by a pull.** Press on the notch and drag down: the notch is pulled like a blind,
  its bottom edge following the pointer with a rubber band and the eyes growing with it. Let go
  past 35 % of the screen height, or flick down (faster than 2.2 heights a second over the last
  120 ms, with at least 5 % of travel), and it opens into a full-screen LED wall; let go earlier
  and it springs back into the notch with a small wobble. A press that moves 6 px or less is still
  a poke. It never starts by itself, never from the companion on the floor, and only when every
  gate holds: the locker declared its hooks (`lockerHooks`, below), no reduced motion, the band
  idle or asleep, no wrong password, no new face scan, no intruder alarm, no remote view, and at
  least 1 s since the last giant ended.
- **The wall.** The eyes fill the screen on a pinned LED wall (one dot every `max(6, width/112)`
  px, at most 12,000 dots), dark `#111113` over a 90 % black dim. **It covers the whole lock
  screen, the password field included** (owner ruling M10); keyboard focus never leaves the
  field. It never ends by itself and has its own resting-heavy brain: a long search for you
  beyond the glass, slow blinks, a doze with slow breathing in the dot brightness, a wink, rolling
  eyes, a yawn with a soft ripple, a glance at the clock (with a `"clock"` keep-out rectangle), a
  dotted fist knocking on the glass, the eyes becoming two padlocks, a heart on 14 February. With
  the pointer it follows it with huge eyes, squints when it comes close, widens when it moves
  fast, flinches when it rushes at an eye, and goes cross-eyed when it rests between them. A tap
  sends a ring of brighter dim dots from the tap (at most one new ring every 0.45 s). After 300 s
  without input its eyes close and its timer stops.
- **Exits.** Push the wall up (press anywhere on it, drag up past 35 % or flick up; short of it
  the wall falls back) or double-tap it (two taps within 400 ms and 12 px): it shrinks back into
  the notch in 2 s. **Any key** (Escape included) starts a 400 ms shrink in the same step, and the
  key still reaches the password field: the module never sees it, the locker's own `keystroke()`
  call tells it. A wrong password, a new feed state other than idle (a new face scan, a missed
  face, an intent request) and the remote view shrink it the same way; unlocking removes it in
  the same step, with no animation. The intruder alarm does not: the eyes turn steady red and
  dart, and the wall stays until a key or an exit gesture (the §12 vignette stays above it).
  If the locker stops declaring its hooks, it shrinks. A scan the host keeps reporting for minutes
  is a reaction of a few seconds, not a reason to stay shrunk.
- **Safeguards.** It is cosmetic: not in the authentication path, no hook is awaited, every hook
  is a single `try` block, and any exception, a watchdog fault or the feed going away removes the
  wall at once. A wall still up 1 s after a key removes the whole module for this lock.
- **Locker requirement.** Giant mode exists only for a locker that calls `keystroke()` on every
  key press, Escape included (the first statement of its key handler, §14.3), `passwordRejected()`
  and `unlocking()`, and declares it:

```qml
// Required for giant mode (Docs/LOCKSCREEN_WIDGET.md section 14.9): this locker calls
// keystroke() on every key press (Escape included), passwordRejected() and unlocking().
Binding {
    target: soosEyesLoader.item
    when: soosEyesLoader.item !== null
    property: "lockerHooks"
    value: true
}
```

  `lockerHooks` is the author's declaration: declaring it without the `keystroke()` call breaks
  the first-key exit. Without it, a pull springs back and giant mode never opens.
- **Renderer.** The wall uses the companion's GPU dot renderer (`core/wall.mjs`): every dot of the
  lattice is one pooled `Image` in a lattice item that moves and scales with the wall while it
  grows, shrinks or is pulled, so those frames move one item; a pinned live wall writes only the
  dots whose class changes (the eyes, the ripples), and only the dots of the eyes' boxes are
  classified. The dim is a `Rectangle`, the outline a `Shape`.
- **Pacing.** While it animates (the pull, the grow and the shrink, a live pointer, ripples, an
  activity) it is stepped on every display frame like the moving companion; resting at 15 fps,
  dozing at 10 fps, and no timer in its deep sleep. Watchdog: five steps over 50 ms raise the
  pitch 1.5 times, five more cap it at 15 fps, five more or a single step over 250 ms remove it.
- **Cost** (offscreen, quickshell's engine, the core plus the item updates per step, scale 1.6,
  1600 × 1000): pull about 1.9 ms, grow and shrink about 5–6 ms, live with a pointer about 3.2 ms,
  live resting about 1.5 ms, dozing about 1.8 ms, the knock about 4.5 ms. Host budgets (owner
  check E-LEY10, pending): giant idle ≤ 10 %, giant active ≤ 30 % of one core.
- **OLED.** A giant wall left asleep is static: an OLED screen should still blank (DPMS).

### 14.10 Hover stays the locker's

The module never takes hover or pointer moves from the locker under it, in every mode (band,
companion out, held, pull, giant): only presses it accepts on the notch, the companion or the
wall are its own. Qt Quick delivers hover along one parent chain only, so a `HoverHandler` on the
module's own item, `blocking` or not, hid every hover from the locker's items below it (the
owner's dot field that follows the pointer only reacted to clicks). The module's one passive
`HoverHandler` (`acceptedButtons: Qt.NoButton`, `blocking: false`) therefore sits on the window's
content item, the common ancestor of the module and the locker, maps its point back into the
module for the pointer games, and goes back under the module when the module is destroyed.
`scripts/lock_eyes_hover_check.sh` reproduces it offscreen with `qmltestrunner` (set
`QMLTESTRUNNER`, and on NixOS a `QT_PLUGIN_PATH` holding the qtbase plugins); without
`qmltestrunner` it warns and exits 0.

## 15. KDE Plasma 6 (lock screen wallpaper `org.soos.lockscreen`)

Plasma's locker, `kscreenlocker_greet`, has no plugin API: its lock screen is QML from the Plasma
shell package (Plasma 6.1 and later; the Look-and-Feel package in 6.0), and replacing that file
means shadowing the whole shell package. What it does offer, from 6.0 to today, is the **lock
screen wallpaper**: a `Plasma/Wallpaper` package the user picks in System Settings, loaded by the
greeter behind its own lock screen UI. soos ships one, `org.soos.lockscreen`
(`packaging/kde/org.soos.lockscreen/`), that draws the design of `~/.config/soos/lock-screen.toml`
(curtain, banner, eyes or none, §17) from the installed module `SoosLockDesigns`, the words
"Scanning", "Not recognized" or "Blink twice to unlock", and the amber "Remote camera view" notice (§2.1). The stock lock
screen, its password field and its clock are unchanged and drawn above it. Decision: ADR
2026-12-18 "KDE Plasma 6 Lock-Screen Adapter as a Wallpaper Plugin".

### 15.1 Turning it on and off

`scripts/install.sh` installs the package under `<prefix>/share/plasma/wallpapers/` (§3) on every
host; it does nothing until a user picks it. As the user:

- System Settings, Screen Locking, Appearance: Configure..., wallpaper type **soos lock screen**;
- or `kwriteconfig6 --file kscreenlockerrc --group Greeter --key WallpaperPlugin org.soos.lockscreen`
  (the line `scripts/setup.sh` prints when it finds `plasmashell`; it never runs it).

It applies at the next lock. To turn it off pick another wallpaper type, or, for every user at
once, create `/etc/soos/lockwidget.disable` (`scripts/setup.sh --lock-widget off`): the wallpaper
then shows only its blue background and runs nothing. The package has no settings page: the design is
chosen in `lock-screen.toml` (§17) and applies at the next lock.

### 15.2 How it reads the state

The greeter's QML cannot open a socket or read a file through `XMLHttpRequest` (Qt 6 refuses
local files without `QML_XHR_ALLOW_FILE_READ`, and kscreenlocker installs a network access manager
that blocks every non-local URL). The wallpaper therefore runs
`/usr/bin/soos-lockstatus --once --format text` (the hyprlock path of §5) every 500 ms through
the Plasma5Support `executable` engine:

- the command is a fixed absolute path without shell metacharacters, so KProcess runs it
  directly, without a shell; a package installed under `/usr/local/share` runs
  `/usr/local/bin/soos-lockstatus` instead; nothing is looked up on `PATH`;
- at most one run at a time; a run that has not answered after 3 s is dropped and the screen
  shows Idle; a view older than 3 s is cleared;
- only the exit code, the exit status and stdout are read (stderr never is); the output must be
  one of the closed set `""`, `Scanning`, `Not recognized`, `Blink twice to unlock`, optionally
  followed by two spaces and `Remote camera view` (or that line alone), at most 64 characters;
  anything else, a non-zero exit or a crash reads Idle;
- four states are shown. "Blink twice to unlock" (the opt-in intent prompt of §2) is its own
  state `awaiting_intent` (owner decision of 2026-12-19: a dedicated prompt, never drawn as
  Scanning): the design shows its words with their own movement;
- the design is read once per lock with a second fixed command, `soos-lockstatus --design`, from the
  same path; no answer after 3 s, or any other word, is the banner.

Every screen of the greeter loads its own wallpaper, so a two-screen lock runs two
`soos-lockstatus` per poll; they share the per-user cache and lock of §7, so the daemon still
sees one connection at a time.

### 15.3 Motion

The motion of §8. Reduced motion follows Plasma's animation speed (System Settings, General Behavior,
Animation speed at "Instant"): no beat, no fade, the still picture of every state.

### 15.4 Fail-safe and limits

- **Crash guard.** `kscreenlocker_greet` does not check the wallpaper component before using it,
  so a wallpaper root file that does not compile would crash the greeter (after four crashes
  Plasma shows its "screen locker is broken" screen). `main.qml` therefore imports only `QtQuick`
  and `org.kde.plasma.plasmoid`, the two modules every Plasma wallpaper uses, and loads the card through
  a `Loader`: a missing `plasma5support` or Kirigami module, or an error in the card, leaves only the
  blue background. The card loads the designs through a `Loader` too: without the module the words are
  missing but the notice of the remote view stays. The QML is checked by
  `scripts/kde_lockscreen_qml_check.sh` (a Qt 6 `qmllint` syntax pass and an offscreen probe with
  stub Plasma modules; it warns and skips without Qt 6 tools).
- **Read-only.** The card subtree is disabled and holds no pointer, key or touch handler; the
  wallpaper is drawn below the lock screen UI. It cannot unlock, start a scan, wake the camera or
  send input. Removing the package or picking another wallpaper leaves password and presence
  unlock exactly as they were (the greeter then draws a black background until another
  wallpaper is picked).
- **Blur while the password prompt shows.** When the lock screen UI is shown (a key press or a
  mouse move, so also during a PAM face attempt after Enter), the stock Breeze lock screen blurs
  and darkens the wallpaper. The colours and the motion stay visible; the words are not readable
  until the prompt hides again. Presence scans run while the prompt is hidden and read clearly.
- **Your lock screen picture.** The wallpaper replaces the lock screen picture with a plain colour:
  dark behind the banner, brand blue otherwise (the desktop wallpaper is unchanged).
- **Not a desktop wallpaper.** Picked as the desktop wallpaper it shows the same status and polls
  every 500 ms while visible; it is meant for the lock screen only.
- **The `/etc/soos` folder must exist** (it does wherever soos is installed): the kill switch is
  read through a folder listing of `/etc/soos`, and until that listing is ready nothing runs.
- Owner hardware check on a real Plasma 6 session: matrix LKK13 (pending).

## 16. Lost-mode sign (discreet by default)

GitHub #908, ADR 2026-12-23 "Lost Mode Survives a Reboot, Locks on Arming and Refuses the Remote
Unlock", amendment "Lock-screen sign". While lost mode is armed (`Docs/REMOTE_COMPANION.md` §2m)
the lock screen can show a **steady** red frame and the line `Lost mode: password only`, with an
optional owner-defined contact line under it. It never flashes, never drives the keyboard or RGB
lights and never rings: those stay the intruder alarm's (§12, §13).

### 16.1 Turning it on

**Nothing is shown unless the administrator turns the sign on** in `/etc/soos/daemon.toml`
(`Docs/DAEMON.md` `[lost_mode]`), then restarts `soos-daemon`:

```toml
[lost_mode]
lock_screen_sign = true
# Optional: at most 64 characters: letters (Latin, Greek, Cyrillic), digits and common signs;
# never a control, invisible, bidirectional or markup character (< > & are refused).
lock_screen_contact = "Reward if found: call +33 6 00 00 00 00"
```

Off (the default), the daemon gives every lock screen the same answer whether lost mode is armed
or not: the lock screen learns nothing. Some owners prefer not to warn whoever holds the PC.

### 16.2 What the lock screen reads

`soos-lockstatus --lost-mode` (a mode of its own, §6) makes one bounded `RequestKind::LostModeSign`
exchange (`Docs/IPC_PROTOCOL.md` §20; 250 ms budget, the lock-screen quota of §7) and prints the
sign, one or two lines followed by a newline, or nothing: when the sign is off, when lost mode is
not armed, and on every failure (no daemon, an older daemon, a refusal, a malformed answer). It
always exits 0 and never writes to stderr. The answer carries the show flag and the contact line
only: no identity, no time of arming, nothing about face or presentation-attack detection.

### 16.3 quickshell (the owner's `mono-lock`)

Part A goes at the root of the shell (`ShellRoot { id: root`, next to the parts A of §12 and §14);
part B goes inside the `WlSessionLockSurface` of **every** monitor, after the §12 part C. Replace
the binary path with your own (on NixOS the profile path `/run/current-system/sw/bin`). The
snippet contains no `${` and no two single quotes in a row, so it pastes unchanged into a Nix
indented string. Rebuild, then `systemctl --user restart mono-lock.service`.

```qml
// soos lost-mode sign, part A (Docs/LOCKSCREEN_WIDGET.md section 16), at the shell root.
property string soosLostSign: ""
property string soosLostNext: ""
Process {
    id: soosLostProc
    command: ["/run/current-system/sw/bin/soos-lockstatus", "--lost-mode"]
    stdout: SplitParser {
        onRead: data => root.soosLostNext = root.soosLostNext === "" ? data : root.soosLostNext + "\n" + data
    }
    onExited: {
        root.soosLostSign = root.soosLostNext;
        root.soosLostNext = "";
    }
}
Timer {
    interval: 2000
    repeat: true
    triggeredOnStart: true
    running: root.active || root.preview
    onTriggered: if (!soosLostProc.running) soosLostProc.running = true
}

// soos lost-mode sign, part B: inside the WlSessionLockSurface of every monitor. Steady, no input.
Rectangle {
    anchors.fill: parent
    visible: root.soosLostSign !== ""
    enabled: false
    color: "transparent"
    border.color: "#e02424"
    border.width: Math.max(4, Math.round(Math.min(width, height) / 80))
}
Text {
    visible: root.soosLostSign !== ""
    enabled: false
    anchors.horizontalCenter: parent.horizontalCenter
    anchors.bottom: parent.bottom
    anchors.bottomMargin: Math.max(12, Math.round(parent.height / 27))
    horizontalAlignment: Text.AlignHCenter
    textFormat: Text.PlainText
    color: "#e02424"
    font.pixelSize: Math.max(16, Math.round(parent.height / 40))
    text: root.soosLostSign
}
```

`textFormat: Text.PlainText` keeps the contact line plain text (no markup, no link). The first poll
runs as soon as the screen locks (`triggeredOnStart`), so a sign cleared while the session was
unlocked disappears within one exchange. The parts hold
no handler and take no focus: the password field and the unlock are unchanged.

**Dry check**: set `lock_screen_sign = true`, restart `soos-daemon`, then run
`soos-lockstatus --lost-mode`; it prints nothing while lost mode is not armed. Do not arm lost mode
only to test the sign: it lasts until `sudo soos-admin lost-mode clear` and locks every session.

### 16.4 hyprlock

```ini
label {
    monitor =
    text = cmd[update:2000] soos-lockstatus --lost-mode
    color = rgb(e02424)
    font_size = 20
    position = 0, 60
    halign = center
    valign = bottom
}
```

hyprlock has no conditional border: the label alone shows the sign (empty while hidden). hyprlock
renders label text as Pango markup, which is why the contact line can never hold `<`, `>` or `&`.

### 16.5 `soos-lock-widget` (swaylock-plugin)

The widget polls the same answer every 2 s on its own thread and, while the sign is shown, paints a
steady red frame around every output and the fixed line near the top, below the banner and its notice
(the curtain covers the whole output: there the sign is painted again over every frame); the contact line is drawn only when every character has a
glyph in the widget's bitmap font (the ASCII letters, digits, space and `+ @ . , - / ( ) ' ! ? :`),
otherwise it is left out. Three failed polls in a row are needed to hide a shown sign (no blink on
one slow answer). The frame stays on top of the intruder alarm vignette when both are on.

### 16.6 Limits

The GNOME Shell extension (§11) and the KDE wallpaper (§15) do not show the sign yet. A lock screen
that shows it tells whoever holds the PC that it is in lost mode: that is the point, and the
reason it is off by default.

## 17. The three designs on every locker (GitHub #1008)

The designs of the GNOME lock screen (§11 describes them) are drawn by every locker that can:

| Locker | `curtain` | `banner` (without a choice) | `eyes` | `off` |
|---|---|---|---|---|
| GNOME Shell (§11) | yes | yes | yes | nothing |
| KDE Plasma 6 (§15) | yes | yes, on a dark background | yes | the blue background |
| quickshell (below) | yes | yes, over the locker's own background | yes | nothing |
| swaylock-plugin (§4) | yes | yes, on a dark background | the banner | the blue background |
| hyprlock (§5) | no | a still island and the state under it, whatever the setting | no | no |
| plain swaylock, i3lock, xscreensaver | no extension point | — | — | — |

**One setting.** `~/.config/soos/lock-screen.toml`, one line, described in §11, applies to all of them
from the next lock. The app writes it: Settings, Lock screen, "Lock screen design" (Curtain, Banner, Eyes, None).
`soos-lockstatus --design` prints the word that applies (`curtain`, `banner`,
`eyes` or `off`) without a newline and exits 0. It asks no daemon, and prints `banner` whenever the
file is missing, not valid or not trusted. It combines with no other mode (`--once`, `--watch`…).

**What never changes.** The notice "Remote camera view" shows with every design and with `off`, and
never moves. No design takes input, unlocks, starts a scan or wakes the camera. A design that does not
load is replaced by the banner until the next lock; when the banner fails too, the notice stays. A
scan has four beats of 1.2 s at most.

### 17.1 The QML module

`<prefix>/share/soos/quickshell/SoosLockDesigns/` holds `SoosDesigns.qml` (picks the design, holds the
notice and the beats), `Curtain.qml`, `Banner.qml`, `Eyes.qml` (it uses the core of §14) and, for
quickshell only, `DesignsFeed.qml` with `designs.js`. Everything but the feed imports only `QtQuick`.
The KDE wallpaper finds it by the path between the two installed folders.

### 17.2 Plugging it into a quickshell locker

As in §14.3 the locker **never imports it**: it is loaded through two `Loader`s with constant `file:`
URLs, and a missing or broken file only leaves a `Loader` empty. Part A goes at the root of the shell.
Part B goes in every `WlSessionLockSurface` (here `id: surf`), right after the locker's own background
and **before** its clock and its password field, which stay in front:

```qml
// soos lock-screen designs, part A (Docs/LOCKSCREEN_WIDGET.md section 17), at the shell root.
Loader {
    id: soosDesignsFeed
    active: root.active || root.preview
    source: "file:///usr/share/soos/quickshell/SoosLockDesigns/DesignsFeed.qml"
}

// soos lock-screen designs, part B: behind the content of each WlSessionLockSurface.
Loader {
    id: soosDesigns
    anchors.fill: parent
    source: "file:///usr/share/soos/quickshell/SoosLockDesigns/SoosDesigns.qml"
    onLoaded: {
        item.primary = Qt.binding(() => surf.screen === Quickshell.screens[0]);
        item.design = Qt.binding(() => soosDesignsFeed.item ? soosDesignsFeed.item.design : "");
        item.shown = Qt.binding(() => soosDesignsFeed.item ? soosDesignsFeed.item.shown : "idle");
        item.remoteView = Qt.binding(() => soosDesignsFeed.item ? soosDesignsFeed.item.remoteView : false);
        item.reduced = Qt.binding(() => soosDesignsFeed.item ? soosDesignsFeed.item.reduced : false);
    }
}
```

- **With the eyes of §14.** They hang at the top edge too. Add
  `item.topTaken = Qt.binding(() => root.soosEyes > 0);` to part B: while they are on, `banner` and
  `eyes` make room and only the curtain is drawn. The notice stays.
- **Without a background of its own** the locker sets `item.ground = true`: dark behind the banner,
  brand blue otherwise.
- **The exit is optional.** After the password or the face was accepted, `leave()` plays the exit and
  returns for how many milliseconds it runs (at most 900, 0 with reduced motion). The locker may keep
  its surface that long before it unlocks the session; nothing is lost when it does not. Call it in a
  guard so that the unlock always runs:
  `let ms = 0; try { if (soosDesigns.item) ms = soosDesigns.item.leave(); } catch (e) {}`
- **Reduced motion**: `SOOS_REDUCE_MOTION=1` in the environment of the locker.

### 17.3 Checks and limits

- `scripts/lock_designs_qml_check.sh` runs the module offscreen in every design and state, with
  stand-ins for the Quickshell modules; `--pictures DIR` saves one picture of each. It warns and skips
  without a Qt 6 `qml` runtime.
- `soos-lock-widget` draws the words with its small bitmap font and leaves with the locker: it learns
  nothing of the unlock, so it plays no exit. The KDE wallpaper plays none either.
- A curtain on swaylock-plugin repaints the whole output while something moves: 9 to 11 % of one core
  at 2560x1600 during the 4.8 s of a scan (4 % for the banner), nothing at rest (measured in a headless sway, software
  rendering).
- Real Plasma 6, quickshell, swaylock-plugin and hyprlock sessions: matrix LDE13 (pending, GitHub #1017,
  #1021, #1020 and #1022).

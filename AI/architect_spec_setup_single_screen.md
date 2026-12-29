# Architect Spec — One Command, One Screen (`./setup.sh`)

- **Issue**: GitHub #901 (completes the goal of #707 and #362) — **Branch**: `feat/setup-single-screen`
- **Owner decisions of 2026-12-23**: one simple command after the clone; it is the only thing the user interacts
  with; it never leaves its screen for compiler output; it ends only when soos works; password, camera and phone
  questions are fine as long as they stay in that screen; the start on a blank PC must stay fast, light and secure.
- **Owner decision of 2026-12-23, after the first real run**: the setup never asks for a face, because soos is also a
  security companion for a PC without a camera. It ends by opening the soos app, where the face is added.
- **Owner decisions of 2026-12-26**: the logo is in pixels and does not move; a small padlock lives on the screen; the
  opening is the one the owner chose for the lock screen ("Lames"); the progress must be more refined and logical than one
  bar with a percentage.
- **Matrix**: SSC1–SSC38

## 1. The screen on a blank PC

A Rust screen cannot run before Rust is installed. Options considered:

| Option | Verdict |
|---|---|
| Download a prebuilt `soos-setup` | refused: a new binary to publish, pin and trust; there is no release today; needs the network before the first screen |
| Small shell splash, then the Rust wizard | refused: two interfaces, a visible hand-over, still a build before the real screen |
| `whiptail`, `dialog` or Python curses | refused: not present on every supported distribution |
| **The whole screen in bash** | **chosen**: bash is present on every supported distribution and `scripts/setup.sh` already needs it. It opens at once, adds no dependency, no download and no trust decision |

## 2. Structure

- `setup.sh` (repository root, executable): the screen. It holds no installation logic.
- `scripts/setup_slats.awk`: draws the band and plays the opening. Without it, or without `awk`, the band is one line of
  text and there is no opening.
- `scripts/setup.sh`: the engine, unchanged in its phases, privilege split, rollback and exit codes. Additions:
  1. `--progress` (internal): the workspace build reports `done/total` without a terminal
     (`CARGO_TERM_PROGRESS_WHEN=always` and `CARGO_TERM_PROGRESS_WIDTH=80`, passed to that build only). The cargo
     command is the one of today.
  2. a failed package install on the debian and fedora families refreshes the package index once and tries again;
     apt waits for its lock (`-oDPkg::Lock::Timeout=600`). Arch is not refreshed (a partial upgrade is unsupported):
     the screen offers a full update as an explicit choice. Ctrl-C there never starts the second try.
  3. with `--progress`, root is asked with `sudo -n` or `doas -n`: a lost ticket is an error, never a question hidden
     by the progress bar. The screen then asks for the password again.
  4. with `--progress`, the `pam` phase needs no face template: the app adds the face later, and does not activate the
     PAM profile itself. `scripts/setup.sh` alone keeps the rule (SPA6).
  5. a companion that waits for its Tailscale identity installs the packages that read it (`jq`).
- `scripts/wait_daemon_ready.sh --optional-camera <DIR>`: a daemon that lacks only its camera is ready, at once when DIR
  holds no `video*` node, else at the end of the wait with a warning. The installer and the engine pass `/dev`.

`./setup.sh` accepts `--help` and the five directory options of the engine. Any other option exits 2 and names
`scripts/setup.sh`, which stays the scriptable entry point.

## 3. Flow

| # | Step shown | What runs |
|---|---|---|
| — | Welcome | Enter starts, `q` quits; nothing has changed yet |
| — | Your password | `sudo -v` reads it on the terminal, inside the screen |
| 1–4 | Check this PC, Install the tools, Build soos, Install soos | engine `--yes --progress --no-enroll --no-remote` |
| 5 | Prepare the lock screen | the `pam` phase of the same run; when it is not `[DONE]`, engine `--only-phase pam`; a `[SKIP] pam` line is a problem to show, not a success |
| 6 | Connect your phone | optional, section 4 |
| — | Ready | shown as ready only when step 5 passed; "Open soos" starts the app, detached, through `sg soos` while the new group is not in the session yet |

The engine runs in the foreground with its output in the log, so Ctrl-C reaches it and its own rollback runs. A
painter process draws the progress from the log's `[DONE]`/`[INFO]` markers and cargo's counter, and never writes to it.

**Problems.** One plain sentence, the engine's reason, then: Try again, Skip (steps 5 and 6 only), Show details (the
last log lines, in the screen), Quit. Typed-ahead keys are discarded before every question.

## 4. Phone (optional)

"Later" is the default. "Set up" asks one question: only the user's Tailscale devices (default) or also from the
Internet (`--funnel on`). Then:
1. Tailscale missing or stopped: a full engine run installs and starts it. When a `remote.toml` exists it
   carries the same `--funnel on|off`, which the engine does not refuse with `--progress` while the identity is still
   unknown. With no file it carries none, and `--progress` keeps Funnel off until the answer comes.
2. Not signed in: "Sign in" or "Skip", then `scripts/setup_exposure.sh prepare --action login --sign-in yes`, in the foreground, its link printed
   straight to the terminal.
3. Engine `--no-enroll --funnel on|off`: the node name and account come from Tailscale.
4. Pairing: `soos-remote phone` prints the QR code straight to the terminal; the screen waits for the new passkey.
   A PC that already has a passkey skips this.

Only a `remote.toml` that setup wrote skips the questions (its marker line and an `allow_funnel` line, in a regular
readable file): the companion is then only brought up to date. Any other file is asked about, and every engine run of
this step then carries the answer (GitHub #934). A file that the engine refuses to write (a symbolic link, unreadable,
of another account, in a folder that others can change) is not asked about: one page gives the reason, and the step ends.

## 5. Security constraints (audit)

- **C1** the password is read by `sudo`/`doas` only: no `sudo -S`, no askpass, no variable.
- **C2** the sign-in link and the pairing code never reach the log, a variable or a file.
- **C3** the log is `${XDG_STATE_HOME:-~/.local/state}/soos/setup.log`, created 0600 under umask 077, never through a
  symbolic link.
- **C4** the screen never runs as root and never edits `/etc`; every privileged change stays in the engine or the
  exposure helper. The only direct package command is Arch's full update, after an explicit choice.
- **C5** the `sudo` ticket is kept alive while the screen runs, and dropped (`sudo -k`) on every exit path but C10. Accepted
  exposure: a build script of a dependency could use the ticket. That code is also linked into the daemon that runs as
  root, and `Cargo.lock` pins it, so the ticket gives it nothing it could not already get.
- **C6** log text shown on the screen is reduced to printable ASCII and cut to the width.
- **C7** no `eval`; every wait is bounded; the terminal is restored on every exit path.
- **C8** "ready" is never shown when the daemon is not ready or the PAM profile is not active.
- **C10** a PAM stack that could not be restored ends the setup on "Do not log out or restart yet": no new try, no skip.
  The `sudo` ticket is then kept, because the repair needs it and the password may no longer be accepted. A Ctrl-C never
  stops the restore nor hides its result.
- **C9** the engine keeps its local-seat rule (GitHub #624): the screen needs a terminal on both ends and refuses SSH.

## 6. Look

Owner request of 2026-12-23: the screen must be on a par with the rest of soos. It takes the look of the desktop app.

- **Colours** of `crates/gui/src/theme.rs`: a pale page, the chosen row of a list as a blue button. True colour with
  `COLORTERM`, else the nearest of the 256 colours. `NO_COLOR`, no UTF-8 or a Linux console: plain text in the terminal's
  own colours. Every state also has a sign and a text, never a colour alone.
- **Band**: the twelve slats that the owner chose for the soos lock screen (in development on `feat/gnome-lock-designs`), in three blues, each with its pink light at its foot, and the logo on
  them in pixels: the wordmark in pale, the propeller of the brand in light pink. It never moves. A pixel is half a cell
  (`▄`, in every terminal font), or two whole cells from 40 x 156 on. A window under 24 x 80 gets a one-line band.
- **Opening**, once, on the first page (1.8 s): the slats cover the window and the logo writes itself; their light goes up;
  they rise one after the other from the centre, 0.6 s each and 60 ms apart, with the logo, as on the lock screen. Here
  they stop at the top and become the band. A row of the page comes once every slat is past it. A key or a new window size
  ends it. Only what changed is written, 28 times a second.
- **Progress**: a thin line under the step that runs. The build has a count, shown at the end of its row, so its line fills,
  with a light at its head. No other step has one, so a light passes along its line. There is no percentage of the whole
  on the page, as it would be a guess; the window title keeps one, to be read from afar. The time is on the title row.
- **Padlock**: a mascot of 5 x 3 cells, drawn with quarters of a cell (`▘ ▝ ▖ ▗` and their kin), in the colours of
  soos: a round blue body, two white eyes, a pink keyhole below them and a pink shackle. It has no legs, so it hops; its two
  arms show only when it waves or jumps. A step takes 0.1 s, and it moves by whole cells, as a cell holds two colours only. It
  plays short scenes: a scene is a list of drawings in `setup.sh`, each five signs long (shackle, eyes, arms, body, height).
  - **The first time** it comes out of the ground: its shackle, its eyes that look left and right, a jump, then it waves.
  - **While something runs** it stands on the progress line, in four rows kept free above it. When the line fills, it lets it
    go ahead by four cells, hops after its end, then sits down and waits: it looks up at the count, at the user, along the
    line, and nods. When only a light passes, it runs after it, is left behind, and goes back once it is at the end. A step
    that ends makes it jump twice, arms up, with its shackle open.
  - **At a question** it lives right below the page, not at the bottom of a high window. It hops and stretches to look at the page when a
    key moves the choice; else it does something on the spot (looks at the page then at the user, waves, hops, looks around, sits
    down), then takes a walk of 3 to 11 cells, in turn. It looks where it goes before it goes. It nods off after 26 s without a
    key and sleeps after 30 s. It also sleeps on the progress line when the count does not move for 30 s.
  - **At the password** it turns its back, with a longer keyhole, and stands still. It stands below the rows of
    three tries. All that `sudo` writes, its lecture to a new user included, scrolls between the band and the padlock (a scroll
    region of the terminal, removed once `sudo` ends).
  - On a problem page it looks at the text, makes itself small, and its shackle rattles; it does not walk or sleep there. The last page starts
    with its two jumps.
  - It is not drawn without four free rows below a page, on a page where another program writes (Tailscale link, pairing
    code), in plain text, nor when the login is at risk (C10). In plain text no row is kept free for it. Nothing is written
    when it did not move. The whole drawing of the progress page took 0.2 to 0.5 s of processor time in 8 s (3 to 6 % of one
    processor, measured at 24 x 80 on the development PC); the wait between two steps starts no process.
- **Motion**: while something runs, a small sign turns before the step and its line moves. Only the padlock moves at a
  question.
- **Window size**: the page is as wide as the logo and its propeller, centred, with a third of the free rows above it, at most 4. A new
  size (`SIGWINCH`) draws every page again within about 0.2 s, in one write. While `sudo` reads the password, a background
  process does it. The pairing page gets a new code, once the window is still. The Tailscale link is on the terminal only
  (C2), so its page keeps its place and only the new area is coloured. Under 20 x 60 the screen says "Make this window
  larger", takes no answer but `q`, and comes back by itself; a login at risk (C10) is still named there. Limit: a
  terminal that forgets what a smaller window hides loses the Tailscale link; Ctrl-C, then Try again, gives a new one.
- **Comfort**: the window title shows the percentage; the terminal rings when a step of 30 s or more ends; the last page
  lists what is ready and what is not.
- **Keys**: a key is read only once it is there. bash can swallow a key that comes just when a timed `read` ends.
- **Limits**: nothing is written below the last row. When a page is too long, its last lines are left out, never its choices.
- **Pairing code**: `soos-remote` draws its light modules, so its page is blue.
- The `sudo` prompt holds cursor movements for the original `sudo` only; `sudo-rs` and `doas` get plain ones.

## 7. Out of scope

Removing `crates/setup-tui` (`soos-setup`), superseded by this screen: its own pull request. NixOS (`nix/module.nix`).

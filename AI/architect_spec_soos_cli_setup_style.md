# Architect Spec: the `soos-cli` Menu in the Style of `./setup.sh`

- **Date**: 2026-12-28. **Branch**: `feat/soos-cli-setup-style`. **Matrix**: SCM1 to SCM12.
- **Owner decisions of 2026-12-28**: the menu takes the look of `./setup.sh` (approved on a filmed preview); an action
  never leaves the screen; the five root entries ask for the password in the screen, as `./setup.sh` does.
- **Also fixes** four findings of GitHub #965 in the same code: F-059, F-060, F-061 and F-062.
- **Crate touched**: `crates/cli` only. No new dependency (SCL10 stays as is).

## 1. Problem

The menu predates the new design of soos: a plain box, no colour. For each action it left the alternate screen, let the
program write into the shell, waited for Enter there and came back. The five root entries only printed a `sudo` command,
so the user had to leave the menu to use them.

## 2. Modules

| Module | Content |
|---|---|
| `style` | `Look` (`Plain`, `Indexed`, `Rgb`), found by crossterm from the terminal; the tones of `setup.sh` |
| `slats` | the band with the pixel logo and the opening, the arithmetic of `scripts/setup_slats.awk` |
| `padlock` | the padlock of `setup.sh`: its drawings and its scenes at a question |
| `report` | what a program wrote: cleaned, wrapped, scrolled; `LiveText` places it on the page while it runs |
| `elevate` | the `sudo` commands |
| `ui` | the pages: menu, running, report, password, notice |
| `terminal` (binary) | the key loop, one run, the password |

`Look::Plain` is used with fewer than 256 colours or with `NO_COLOR`: ASCII only, no band, no padlock, no opening. `ui::render`
keeps its signature and draws it, so SCL5 is unchanged.

## 3. One run

1. **Report** (default): standard input is `/dev/null`; standard output and standard error share one pipe, read by a
   thread. At most 256 KiB are kept, the rest is read and dropped. When the program ends, its text is a page that
   scrolls. Rule lines (`====`) become blank lines and the heading that a report starts with is dropped, as the page has a title.
2. **Live** (`enroll enroll`, `enroll verify`): the same, but standard input stays the terminal, for the question before a
   template is saved, and each piece of text is written below the band as it comes, in a scroll region.

The setup wizard was a third way, with the whole terminal; its entry was removed on the same day (walkthrough 512).

The terminal is out of raw mode during a run, so a Ctrl-C reaches the program and not the menu. A Ctrl-Z stops both and gives
the screen back until `fg`. SIGTERM ends a program of the user, then the menu; `sudo` and a program of root cannot be
ended from here and are never left on the terminal: the menu ends after them. `soos-cli COMMAND` typed in
a shell is not touched: it is still an `exec`.

Text of a program is not trusted: control characters, terminal sequences and direction marks never reach the screen.

## 4. Root entries

`Menu::allow_sudo` is called when the menu is not root and `sudo` is found at `/run/wrappers/bin/sudo` (NixOS) or
`/usr/bin/sudo`: never through `PATH`. Then Enter on a root entry gives `MenuAction::RunAsRoot`:

1. The sibling program must exist, else its error is shown and no password is asked.
2. `sudo -n -v`: a ticket that is still valid is used, as in `setup.sh`.
3. Else the password page: the terminal leaves raw mode and `sudo -v -p PROMPT` reads the password itself, with its own echo rules.
   soos never reads, holds or passes it.
4. `sudo -n -- SIBLING ARGS`, with the fixed arguments of the entry and no shell.
5. When the menu ends, whatever the reason, `sudo -k` drops the ticket, if the menu used `sudo`.

Without `sudo`, after a refused password, or on a PC where `sudo` keeps no ticket, the page shows the command to type, as before.

**Threats.** No new privilege: `sudo` decides, and `soos-cli` stays 0755 without a polkit action. The arguments are constants of
`menu.rs`. The program is the sibling of `/proc/self/exe`, the rule of `Docs/SOOS_CLI_CRATE.md` section 2, so a copy in a
user-writable directory runs the programs of that directory, now also as root after the password, exactly as the
printed `sudo soos-cli` command did. Keys typed ahead are dropped before a page takes keys.

## 5. Contracts that change

- SCL11 bans `sudo` in the whole crate. By owner decision it now allows it in `elevate.rs` only, with one `Command::new`, and
  pins the two fixed paths. Every other ban stays (`PATH`, environment, shell, `pkexec`, setuid).
- SCL4 is unchanged for a menu without `sudo`. SCM8 covers the menu with it.

## 6. Out of scope

`doas` (the command is shown), the other findings of GitHub #965 (they are in `soos-admin`), the text of the forwarded
programs, and the removal of `crates/setup-tui`.

# `soos-cli` Crate — The Terminal Entry Point

## 1. Purpose

`soos-cli` (`crates/cli`, package and program `soos-cli`) is the terminal half of the two
user-facing entry points of soos (GitHub #832; ADR 2026-12-18 "Two User-Facing Entry Points:
`soos` and `soos-cli`", PR 2 amendment). The graphical half is the app `soos`
(`Docs/GUI_APPLICATION.md`). PR 2 of the issue gathered `soos-admin` and `soos-enroll`; PR 3
adds `soos-setup`, `soos-lights` and `soos-lockstatus` on the same rule (section 4.1).

```text
soos-cli                          a small menu (needs a terminal)
soos-cli admin [ARGS...]          exactly soos-admin [ARGS...]
soos-cli enroll [ARGS...]         exactly soos-enroll [ARGS...]
soos-cli setup [ARGS...]          exactly soos-setup [ARGS...]        (PR 3)
soos-cli lights [ARGS...]         exactly soos-lights [ARGS...]       (PR 3)
soos-cli lockstatus [ARGS...]     exactly soos-lockstatus [ARGS...]   (PR 3)
soos-cli --help | --version
```

The old commands `soos-admin` and `soos-enroll` stay what they are: the programs that scripts,
the units, `scripts/setup.sh`, the GUI (`pkexec /usr/bin/soos-admin …`,
`pkexec /usr/bin/soos-enroll …`) and the polkit `exec.path` annotations name. They print no
deprecation notice (section 4).

## 2. The forwarding rule

`soos-cli <command> ARGS` (`admin`, `enroll`, `setup`, `lights`, `lockstatus`) **replaces the
`soos-cli` process** with the sibling program, by `execv`
(`std::os::unix::process::CommandExt::exec`, no `unsafe`):

1. **Sibling, never `PATH`.** The program is `<directory>/soos-admin` (or `soos-enroll`,
   `soos-setup`, `soos-lights`, `soos-lockstatus`), where `<directory>` is the directory of the
   running `soos-cli`, read from `/proc/self/exe` (an absolute path the kernel resolved; a link
   to `soos-cli` is followed to the real file). No environment variable is read and nothing is
   looked up on `PATH`. A relative or root-level path gives no sibling.
   The rule trusts the directory of the binary, as any program trusts the files installed
   beside it: a copy or a hard link of `soos-cli` placed in a user-writable directory and run by root runs that
   directory's siblings, exactly as running any program from that directory would; installed
   in a root-owned bin directory it only ever runs the programs installed there.
2. **Arguments unchanged.** Every argument after the command is passed as an `OsString`,
   never parsed, re-quoted or re-encoded (non-UTF-8 bytes included). `argv[0]` is the bare
   program name (`soos-admin`, `soos-enroll`, …), as when it is typed in a shell.
3. **Exit code, signals, terminal, environment and privileges are the program's own**: the
   process *is* the program after the exec. When the exec itself fails, `soos-cli` prints the
   absolute path it tried and leaves with **127** (no such file) or **126** (any other error),
   as a shell; it never falls back to another program. For a missing `soos-setup`,
   `soos-lights` or `soos-lockstatus` a fixed hint follows the path (`Tool::missing_hint`: the
   setup wizard runs from a source checkout; the two others are optional programs).
4. **No new privilege.** `soos-cli` is installed `0755`, never setuid, and has no polkit action:
   `pkexec soos-cli …` matches none of the `org.soos.*` actions (their `exec.path` names
   `soos-admin` and `soos-enroll`), so it gets the generic administrator prompt of `pkexec`, if
   any. A user gets from `soos-cli admin` exactly what `soos-admin` gives them; root actions
   still need `sudo soos-cli …`, exactly as the old programs need `sudo`.

Every packaging path installs `soos-cli` in the same directory as `soos-admin`, `soos-enroll`,
`soos-lights` and `soos-lockstatus` (section 5); a `soos-cli` copied elsewhere without them
fails with 127. No package installs `soos-setup` (section 4.1).

## 3. The menu

`soos-cli` without arguments, with a terminal on standard input and output, opens a full-screen
menu. Without a terminal it prints the usage on standard error and exits **2**. The menu is built
on the stack of the setup wizard (`crates/setup-tui`): ratatui with its crossterm backend, a key
reader thread that reads one chunk per request and ends on a closed terminal instead of
spinning, `signal-hook` flags, and the same full-screen enter and leave handling. It does not
depend on the `soos-setup-tui` crate, which must stay without dependents (contract STW12).

| Entry | Runs | Who |
|---|---|---|
| Daemon status | `soos-cli admin status` | any user |
| Cameras | `soos-cli admin camera list` | any user |
| PAM stack check | `soos-cli admin pam check` | any user |
| Lost mode status | `soos-cli admin lost-mode status` | any user |
| Recent daemon logs | `soos-cli admin logs` | any user |
| Lock-screen scan state | `soos-cli lockstatus --once` | any user |
| Alarm lights devices | `soos-cli lights probe list` | any user |
| Proximity token status | `soos-cli admin proximity status` | root |
| Security keys | `soos-cli admin key list` | root |
| Enrol my face | `soos-cli enroll enroll` | root |
| Verify my face | `soos-cli enroll verify` | root |
| Enrolled users | `soos-cli enroll list` | root |
| Setup wizard | `soos-cli setup --setup-script scripts/setup.sh` | your user, not root |

Enter on an entry runs it through the forwarding rule (as a child process, with the terminal
handed over), then waits for Enter and shows its exit code. An entry marked root runs only when
the menu itself runs as root (effective uid 0 in `/proc/self/status`; an unreadable uid counts as
not root). Otherwise the menu shows the exact command, for example
`sudo soos-cli enroll list`, and runs nothing: like the wizard, it never calls `sudo` or `pkexec`
itself. An entry for the user's own account (the setup wizard, which refuses root) does not run
from a menu that runs as root: the menu shows the command to type as the normal user instead.
`soos-enroll` targets the user behind `sudo` by default, so `sudo soos-cli enroll enroll`
enrols the user who typed it. Keys: Up/Down (and Tab/Shift-Tab) move, Enter runs, `q`, Esc,
Ctrl-C or Ctrl-D quit (exit 0). A signal ends the menu with 130 (129 after a hang-up); a Ctrl-C
while a program runs is for that program.

## 4. Decisions of PR 2

- **Forward by `exec`, not by linking.** The `main` logic of `soos-admin` (about 880 lines) and
  `soos-enroll` (about 520 lines) lives in their binaries, not in library functions. Moving it
  would churn two of the largest crates and link the camera, security-key, BLE and ONNX adapters
  into `soos-cli`; the `pkexec` `exec.path` annotations must keep naming the real programs
  anyway. `exec` keeps the behaviour identical by construction.
- **No deprecation notice for `soos-admin` and `soos-enroll`.** They are not aliases of
  `soos-cli`: the GUI, `scripts/setup.sh` and polkit run them, so a notice would be printed on
  every internal call. Retiring them is the later, separate decision of the ADR.
- **Optional artifact of `install.sh`.** Like the lock-screen adapters and `soos-lights`: an
  artifact set built before `soos-cli` existed still installs (with a notice); every workspace
  build produces it. The fixture artifact lists of the installer contracts and the Docker
  packaging tests therefore stay unchanged.
- **Business crate.** `#![forbid(unsafe_code)]` in the library and the binary, listed in
  `test_business_crates_forbid_unsafe_code`.

### 4.1 Decisions of PR 3 (`setup`, `lights`, `lockstatus`)

- **Same rule, no exception.** `soos-cli setup`, `soos-cli lights` and `soos-cli lockstatus`
  use the sibling rule of section 2 unchanged. `soos-lights` and `soos-lockstatus` are installed
  next to `soos-cli` by `install.sh` (optional artifacts, like `soos-cli` itself), the PKGBUILD,
  the RPM spec and the Nix package, so the sibling exists wherever they are installed.
  `soos-setup` is different: it is built by the workspace but **installed by no package**; it
  drives `scripts/setup.sh` of a source checkout (`Docs/SETUP_TUI_CRATE.md`). The Nix package,
  which builds the whole workspace, removes it from `$out/bin` in its `postInstall` (otherwise
  `soos-cli setup` from that package would run a `scripts/setup.sh` of the current directory on
  a non-NixOS system). The safest rule is
  still the sibling: in a checkout, `./target/release/soos-cli setup` runs
  `./target/release/soos-setup`; on an installed system `soos-cli setup` exits 127 with the
  path and a fixed hint (run it from a source checkout, or run `scripts/setup.sh`). It never
  searches `PATH`, the current directory or a checkout for it.
- **Service and locker modes are forwarded, not offered.** `soos-cli lights` without arguments
  runs the lights service in the foreground, and `soos-cli lockstatus --watch`,
  `--alarm-frame` or `--alarm-svg` run the locker modes. Forwarding them is harmless: the
  process becomes the same program with the same arguments and the same privileges as typing
  `soos-lights` or `soos-lockstatus`, and `soos-cli` adds nothing. The user unit keeps
  `ExecStart=<prefix>/bin/soos-lights` and the lockers keep calling `soos-lockstatus` directly.
  Only the user-facing, read-only modes are menu entries: `lockstatus --once` (the scan state
  once) and `lights probe list` (the OpenRGB devices; it writes nothing and takes no lock).
- **The setup wizard is a menu entry for the normal user.** It runs as
  `soos-setup --setup-script scripts/setup.sh` (its own default, relative to the current
  directory, shown in full so the menu says which script runs). `soos-setup` refuses root, so
  a root menu does not run it and shows the command to type instead (`Privilege::User`).
- **Menu entries are pinned to the real programs.** The contract SCF6 reads `menu.rs` and
  resolves every entry against the clap subcommands and long flags of `soos-admin`,
  `soos-enroll` and `soos-lockstatus` (their `args.rs`) and the hand-written parsers of
  `soos-lights` and `soos-setup`; SCF5 pins each forwarded program to a `[[bin]]` of its crate.
  A rename in one of those programs fails in CI.

## 5. Packaging

`scripts/install.sh` installs `<prefix>/bin/soos-cli` 0755 (journaled, rolled back on failure)
when the build has it; the Debian package goes through it. `scripts/uninstall.sh` removes it.
The Arch PKGBUILD and the RPM spec install `/usr/bin/soos-cli` (listed in `%files`). The Nix
package builds the workspace and installs every program in `$out/bin` except `soos-setup`
(removed, section 4.1), so `soos-cli` sits next to `soos-admin` and `soos-enroll` (a wrapped `soos-cli` would resolve to
`$out/bin/.soos-cli-wrapped`, still in the same directory). `scripts/setup.sh` treats the system
as up to date only when an installed `soos-cli` equals the built one.

## 6. Public API

| Module | Items |
|---|---|
| `args` | `parse`, `Invocation`, `USAGE`, `EXIT_USAGE` |
| `forward` | `Tool` (`Admin`, `Enroll`, `Setup`, `Lights`, `Lockstatus`; `missing_hint`), `SELF_EXE`, `sibling_path`, `resolve_sibling`, `command`, `exec`, `failure_message`, `exit_code_of_error`, `exit_code_of_status`, `EXIT_NOT_FOUND`, `EXIT_CANNOT_RUN` |
| `menu` | `ENTRIES`, `Entry`, `Privilege`, `Menu`, `MenuAction`, `command_line` |
| `input` | `Key`, `KeyReader`, `Poll`, `parse_keys` |
| `ui` | `render` |
| `privilege` | `effective_uid_from_status` |

Dependencies: `ratatui` and `signal-hook` only (no soos crate, no Tokio, egui or `ort`). No crate
depends on `soos-cli`.

## 7. Tests

`cargo test --locked -p soos-cli --all-features` (one `tests/it` binary): SCL1 command line,
SCL2 forwarding functions, SCL3–SCL4 menu model, SCL5 keys and screen, SCL6 effective uid,
SCL7 the forwarding contract on the real binary (a hard link of `soos-cli` next to fake siblings,
with decoys first on `PATH`: argv unchanged, exit code propagated, 127 without a sibling, 126 for
a sibling that cannot run), SCL8 usage and exit 2 without a terminal; PR 3: SCF1 the three new
subcommands, SCF2 the missing-program hint, SCF3 the new menu entries and the root-menu rule of
the setup wizard, SCF4 the new subcommands on the real binary. The repository contracts
SCL9–SCL14 live in `tests/invariants/src/soos_cli_contract.rs`, SCF5–SCF8 in
`tests/invariants/src/soos_cli_forward_contract.rs`.

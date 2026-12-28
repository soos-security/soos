# `soos-lock-eyes` Crate — Opt-In Setting of the Lock-Screen Eyes

## 1. Purpose

`soos-lock-eyes` (`crates/lock-eyes`) owns the per-user setting of the lock-screen eyes companion
(GitHub #840, ADR 2026-12-14 "Opt-In Lock-Screen Eyes Companion", architect spec
`AI/architect_spec_lock_eyes.md` §3, matrix LEY1 to LEY3 and LEY16, user-facing description
`Docs/LOCKSCREEN_WIDGET.md` section 14).

The eyes are **off by default**. The only way to turn them on is the file
`$XDG_CONFIG_HOME/soos/lock-eyes.toml` (else `$HOME/.config/soos/lock-eyes.toml`), written by the
`soos-gui` switch or by hand. Every error reads as off.

It is a business crate: `#![forbid(unsafe_code)]`, no Tokio, no logging, no clock. Its
dependencies are exactly `serde`, `toml`, `nix` (open flags and errno), `thiserror` and
`soos-companion-state` (the owner-checked lock and atomic write, single source; the second
consumer outside the companion, migration authorized by the owner on 2026-12-14). Only
`soos-lockstatus` (`--watch --eyes`) and `soos-gui` (the switch) depend on it. Through
`soos-lockstatus`, `soos-lock-widget` now also pulls `toml` and `serde` transitively; nothing in the
widget uses them.

## 2. The file

```toml
# soos lock-screen eyes (Docs/LOCKSCREEN_WIDGET.md section 14). Off by default.
enabled = true
density = 124
```

| Key | Type | Bound | Missing |
|---|---|---|---|
| `enabled` | bool | — | the file is invalid (off) |
| `density` | integer | exactly 124, 160 or 200 (`DENSITIES`, pinned to `core/constants.mjs`) | 124 |

Empty, invalid TOML, a duplicate or unknown key, a wrong type, another density, non-UTF-8, more
than `MAX_SETTING_BYTES` (512), unreadable or insecure: **off**.

## 3. API

| Item | Role |
|---|---|
| `SETTING_DIR_NAME`, `SETTING_FILE_NAME`, `MAX_SETTING_BYTES`, `DENSITIES`, `DEFAULT_DENSITY`, `EYES_WATCH_POLL_MS` (500) | constants of spec §3.2 |
| `Density` | a value of `DENSITIES`, built only through `new` |
| `Setting`, `parse_setting`, `encode_setting` | the strict codec (`deny_unknown_fields`, `enabled` required) and the fixed text of §2 |
| `LockEyes`, `OffReason`, `LockEyes::wire_value` | the effective state; `wire_value` is the `eyes` key of `--watch --eyes` (0 when off) |
| `setting_path(xdg_config_home, home)` | an absolute non-empty `XDG_CONFIG_HOME`, else an absolute `HOME` + `.config`; else `None` |
| `read_setting(path, uid)` | one bounded owner-checked read (§4) and its stamp |
| `SettingWatcher::{new, poll, content_reads}` | one `open` + `fstat` per poll; the owner, mode and size rules on every poll; the content re-read only when the stamp (dev, ino, len, mtime, ctime with nanoseconds, mode, uid) changed or the file appeared |
| `set_enabled(path, uid, enabled, random)`, `set_density(path, uid, density, random)` and `WriteError` | the only writers (§5) |

The path rule equals the one of `soos-gui`'s `remote.toml` (`onboarding::soos_config_file`): the
GUI uses the directory of `remote.toml`, so both programs resolve the same file. The two rules
must stay equal.

## 4. Reading

`open(O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC | O_NOCTTY)` without a prior `stat` (no
race): a missing file or directory is `NotConfigured`, a symbolic link (dangling too) is
`Insecure`, any other error `Unreadable`. Then `fstat` on the same descriptor: not a regular file
(a FIFO, a directory, a device) is `Insecure` and is never read; an owner other than `uid` or
`mode & 0o022 != 0` is `Insecure` (0644 written by hand with `umask 022` is accepted); more than
512 bytes is `TooLarge`. The read goes through `take(513)` into a buffer of at most 513 bytes, so a
file that grew after `fstat` is `TooLarge` too.

## 5. Writing

`set_enabled` (used by `soos-gui` off its UI thread, never as root):

1. uid 0 → `Root`, before any file-system call;
2. the configuration directory (parent of `soos`) must exist, be a directory owned by the user and
   not group- or other-writable (`check_parent_dir`), else `Insecure`; it is never created;
3. `soos` is created with mode 0700 when missing (non-recursive);
4. `try_lock_file` on `lock-eyes.toml.lock`: a second holder is `Locked`; an insecure `soos`
   directory is `Insecure`;
5. under the lock, the current file is read with the reader of §4: a valid density is kept, an
   untrusted or invalid file gives 124;
6. `write_atomic` writes the fixed text with mode 0600 (temp file, `fsync`, `rename`, directory
   `fsync`); a symbolic link at the path is replaced, never followed. Its errors are `Io`.

`set_density` follows the same steps and keeps whether the eyes are on; an untrusted or invalid file is off.

Nothing in the crate logs, and no error carries a path or OS text.

## 6. The design of the lock screen (`design`)

The module `design` owns a second per-user setting, `lock-screen.toml` in the same directory
(GitHub #924, ADR 2026-12-26 "Three Lock-Screen Designs on GNOME", spec
`AI/architect_spec_gnome_lock_designs.md` section 2, matrix LKD1 and LKD2, user-facing description
`Docs/LOCKSCREEN_WIDGET.md` sections 11 and 17). Every locker but hyprlock follows it since GitHub
#1008. It is here because the rules are the same: the reader of §4
and the writer of §5, shared through `write_locked`.

| Item | Role |
|---|---|
| `Design::{Curtain, Banner, Eyes, Off}`, `ALL`, `word`, `from_word` | the choice; `Banner` is the default |
| `parse_design`, `encode_design` | the codec: blank lines, `#` lines and exactly one line `design = "<word>"` |
| `design_path(xdg_config_home, home)` | the rule of `setting_path` |
| `read_design(path, uid)` | `Ok(None)` without a file, an `OffReason` when it is not used |
| `chosen_design(xdg_config_home, home, uid)` | the design that applies, `Banner` in every doubtful case; used by `soos-lockstatus --design` and `soos-lock-widget` |
| `set_design(path, uid, design, random)` | the only writer |

The grammar is one line of TOML instead of all of TOML because the GNOME extension reads the file
with its own few lines of JavaScript. `tests/it/design_cases.txt` is the shared list of cases: the
crate and the extension (LKD1) must answer all of it alike.

## 7. Tests

`crates/lock-eyes/tests/it` (one target): `setting_tests` (LEY1, LEY16 pins), `read_tests` (LEY2),
`watcher_tests` (LEY2), `write_tests` (LEY3). `cargo test -p soos-lock-eyes --test it`.

# Walkthrough 325 — `uninstall.sh --remove-companion`

- **Date**: 2026-12-11
- **Issue**: GitHub #557 (finding INST-02, tracking #477, no backlog id) — **Branch**:
  `fix/uninstall-remove-companion`
- **Matrix criteria**: UCR1 to UCR6 (component `uninstall-remove-companion`); ILC5 wording updated
- **ADR**: 2026-12-11 "Uninstaller Removes the Remote Companion on Request", which amends item (6)
  of ADR 2026-11-20 "Uninstall, Purge and Update Lifecycle"
- **Number**: 319 is the last number on `main` and 320 to 323 are used by open pull requests;
  the grouped install and setup batch carries 324 (#597), 325 (this one, #557) and 326 (#606).

## 1. Context

Batch 7 (#658, walkthrough 263) made `scripts/uninstall.sh` detect the per-user remote companion,
print how to remove it and exit `2` instead of "cleanly uninstalled". Two gaps remained: the
uninstaller could not remove the companion itself, and its stores (passkeys, the VAPID private key,
histories, `remote.toml` backups) survived `--purge-data`. The owner decided (2026-12-10): active
removal only behind an explicit option (Q1 b), run as the user through `runuser` (Q2 a), Tailscale
never touched by root (Q3 a), stores deleted only by `--purge-data --remove-companion` (Q4 a), the
non-standard `XDG_CONFIG_HOME` case is an accepted residual (Q5 a).

## 2. Change

- **`scripts/uninstall.sh`**: new option `--remove-companion` (default off, shown in the plan). In
  step 6, for each account with companion files, on the live system only, the new function
  `remove_companion_as_user` validates the name, a non-zero decimal uid and an absolute home,
  requires a regular (non-link) `scripts/install_remote.sh` and `runuser`, then runs
  `runuser -u <user> -- env -i HOME=... USER=... LOGNAME=... PATH=<fixed> XDG_RUNTIME_DIR=/run/user/<uid> DBUS_SESSION_BUS_ADDRESS=... bash install_remote.sh --uninstall [--purge]`.
  The files are tested again afterwards: when none is left the account no longer blocks the clean
  result and the Tailscale teardown is printed as information. A failure, a missing tool or a
  staged root (`--destdir`, "acts only on the live system") keep the existing report and exit `2`.
  The uid comes from the same `/etc/passwd` line as the home (or `getent` for `SUDO_USER`).
- **`scripts/install_remote.sh`**: `--uninstall --purge` deletes `remote.toml`, `remote.toml.bak-*`
  and every `remote-*.json*` entry directly in `~/.config/soos` (regular files and links, with
  `find -delete`, never following a link; a linked `~/.config/soos` is refused) and says that a
  store moved with `credentials_path` is not removed. `--purge` alone or an unknown second argument
  exits `2`. `--uninstall` now also removes the `default.target.wants` links that a disable could
  not reach when the user manager is not running.
- **Docs**: `README.md` §5, `Docs/PACKAGING_AND_PROVISIONING.md` §5 (option, purge pairing,
  residual), `Docs/DISTRIBUTION_DEPLOYMENT.md` §3.5, `Docs/REMOTE_COMPANION.md`.

## 3. Tests (written first)

`tests/invariants/src/uninstall_companion_contract.rs` (UCR1 to UCR6). UCR4 extracts the real
`remove_companion_as_user` function from the script and runs it against a scratch home with stub
`runuser` (checks `-u <user> --`, logs the user, prepends the stub directory to the cleared `PATH`)
and stub `systemctl`, so the real `install_remote.sh --uninstall` runs end to end without touching
the host's user manager. Before the change UCR1 to UCR5 failed (no option, no function, no
`--purge`), UCR6 failed until the docs, ADR and this walkthrough existed.

The static half of ILC5 (`test_ilc5_uninstaller_never_drives_the_user_manager`) asserted that the
script never contains `runuser`. The owner decision makes exactly one `runuser` call part of the
contract, so the check now skips only that call (`runuser -u "${user}" -- env -i ...
"${COMPANION_UNINSTALLER}" --uninstall`) and its `command -v runuser` probe; every other
`runuser`, any `systemctl --user` and any `tailscale` command still fail it. UCR3 pins that this
call is the only one and that it is gated by the option on the live system.

## 4. Security notes

- Root never drives a user manager: the user's own `install_remote.sh` (which refuses root) calls
  `systemctl --user` with that user's runtime directory. No environment of the invoking shell
  reaches it (`env -i`).
- Nothing is removed by default; `--purge-data` alone never deletes a user's files.
- The purge never follows a link and never leaves `~/.config/soos`.
- Residuals (documented): non-standard `XDG_CONFIG_HOME`, stores moved with `credentials_path`,
  and the Tailscale Serve/Funnel mapping, which the owner removes with the printed command.

## 5. Verification

```bash
cargo test --locked -p soos-invariants --all-features
cargo fmt --all -- --check
cargo clippy --locked -p soos-invariants --all-targets --all-features -- -D warnings
```

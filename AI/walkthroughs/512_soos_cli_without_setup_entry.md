# 512: No "Setup wizard" in the `soos-cli` menu

Branch `fix/soos-cli-setup-entry`, matrix SCF3, SCF6 and SCL11, ADR 2026-12-28.

## Why

No package installs `soos-setup`, so on an installed soos the entry only showed an error. The owner asked to remove it. A
source install is `./setup.sh`; `soos-cli setup` stays for a source checkout.

## What changed

- The entry is gone, and with it what only it used: `Privilege::User`, and the run that gave the whole terminal to a
  program, with its own rule for Ctrl-Z. The limit of Ctrl-Z without a shell went away with that run.
- Contracts, by owner decision: SCF3 now says that the wizard is not an entry and is still a subcommand; SCF6 expects 12
  entries and none of `soos-setup`; SCL11 still pins that a run goes through `forward::command`, no longer through
  `.status()`, which was the call of the removed run.

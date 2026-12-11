# Walkthrough 326 — `install.sh` restarts the running push sender instances

- **Date**: 2026-12-11
- **Issue**: GitHub #606 (review finding RPSHC-01, tracking #477) — **Branch**: `fix/install-restart-push-sender`
- **Owner decision**: 2026-12-10, #606 Q1 a (amend PSS11 and the ILC10 assertion), Q2 a (on every
  live install, like soos-daemon), Q3 a (no idle exit of the sender)
- **Spec**: `AI/architect_spec_install_lifecycle.md` §5 (step 8b, now delivered)
- **ADR amended**: 2026-11-20 "Uninstall, Purge and Update Lifecycle" item 8 and 2026-10-23
  "Push Sender as a Sandboxed System Service" (PSS11)
- **Matrix criteria**: PSS11, ILC10

## 1. Context

`soos-push-sender@<uid>.service` is socket-activated and never exits on its own. The package
upgrade scriptlets and `scripts/setup.sh` already try-restart every enabled instance (#658), but
`scripts/install.sh` run on its own replaced the binary and the units and left the old process
running with the old sandbox until a reboot. The contract PSS11 forbade any `systemctl` call on the
sender in `install.sh`, so the gap stayed open until the owner decided.

## 2. Change

- **`scripts/install.sh`**: new helper `restart_running_senders` (same shape as the one in
  `scripts/setup.sh`): it walks `${SYSCONFDIR}/systemd/system/sockets.target.wants/soos-push-sender@*.socket`,
  keeps only all-digit instance names, and runs
  `timeout --kill-after=5 30 systemctl try-restart "soos-push-sender@<uid>.service"` for each. A
  failure prints the manual `sudo systemctl restart …` command and does not fail the install.
- **Step 8b**: called once the install is committed, right after the `daemon-reload` of step 8
  (so the new unit sandbox applies) and before the readiness wait of step 9 (which may exit 70).
  It runs only with the sender built, an empty `DESTDIR`, no `--skip-systemd`, systemd running and
  `systemctl` present. `try-restart` never starts a stopped instance; nothing is enabled.
- **Contracts** (owner-authorized rewrite): PSS11 now allows exactly one kind of sender
  `systemctl` call in `install.sh`, a bounded `try-restart` of a digit-filtered instance (never
  enable, start, stop, disable or restart), and requires the digit filter before any instance
  use. ILC10 now requires the restart in `install.sh`; a new test checks the guard, the order
  (sender install < daemon-reload < `COMMITTED=true` < call < readiness wait) and runs the
  extracted helper against a stub `systemctl`: only `1000` and `1001` reach it, the failure of
  `1000` is reported and the loop goes on.
- **Docs**: `Docs/PACKAGING_AND_PROVISIONING.md` (push sender bullet, Upgrade Lifecycle item 7)
  and the architect spec.

## 3. Residuals

- A staged (`--destdir`) or `--skip-systemd` install restarts nothing; the docs give the manual
  command.
- With `scripts/setup.sh`, the instances are try-restarted twice (by `install.sh`, then by
  setup's own helper); `try-restart` is idempotent, so this is harmless.
- No idle exit of the sender (owner decision Q3).

## 4. Verification

- `cargo test --locked -p soos-invariants --all-features` (ILC10, PSS11 red before the change,
  green after).

# Walkthrough 376 — `soos-admin remote serve-check`: is the node name dedicated to the companion?

- **Date**: 2026-12-12
- **Issue**: GitHub #586 (security review 2026-11-10, PWEB-01, LOW) — **Branch**:
  `chore/remote-shared-origin-docs`
- **Owner decisions**: no section for #586 in the decisions of 2026-12-10; decided under the owner's standing
  instruction (the fix the issue recommends, safest and smallest option, recorded in an ADR).
- **ADR**: 2026-12-12 "Read-Only Dedicated Node Name Check for the Remote Companion"
- **Matrix criteria**: TSV1–TSV11

## 1. Context

The browser-side defences of `soos-remote` (the `X-Soos-Action` CSRF gate, the service worker at scope `/`, the
`__Host-` session cookie) hold only if `https://<rp_id>` serves the companion and nothing else. Another path of
port 443 (`tailscale serve --set-path`) is the same origin; another port of the same name receives the session
cookie, because browsers do not isolate cookies by port. Item 1 of the finding (the dedicated-node statement in
`Docs/REMOTE_COMPANION.md` section 8 and in the setup guide) shipped with #722 (walkthrough 300, DRF5). This
walkthrough delivers item 2 and records the decision on item 3.

## 2. Change

- `crates/admin-cli/src/serve_check.rs` (new module of the non-biometric diagnostic CLI):
  - `audit_serve_status` parses `tailscale serve status --json` (the `TCP`, `Web` and `Foreground` parts of
    `ipn.ServeConfig`; `Services` ignored) and returns `Dedicated`, `NotPublished` or `Shared(findings)`:
    `OtherPort` for any port other than 443, `OtherPath` for any handler other than `/` on port 443,
    `RootNotUnixSocket` when `/` does not proxy to `unix:/…`, `NonHttpsOn443` when the `TCP` entry of port 443
    is not plain HTTPS (`TCPForward`, `TerminateTLS` or `HTTP`, e.g. `tailscale serve --tcp 443`: tailscaled
    routes 443 to that handler, so a companion `Web` handler next to it is not reached). Findings are sorted and deduplicated; paths are
    printable ASCII cut to 64 characters.
  - `read_serve_status_with` runs `<program> serve status --json` with a cleared environment, null stdin and
    stderr, stdout drained on a helper thread up to 256 KiB + 1, and a 5 s deadline after which the child is
    killed and reaped (same pattern as the bounded `systemctl show` of `status.rs`).
  - Every unreadable status (missing program, failure, timeout, oversized, malformed, more than 256 entries) is
    `unknown`, exit 2, never `dedicated`. Exit 0 dedicated or nothing published, 1 shared.
- `crates/admin-cli/src/programs.rs`: `TAILSCALE_PROGRAM` `/usr/bin/tailscale`; `nix/package.nix` rewrites it
  to `/run/current-system/sw/bin/tailscale` (the package does not run the tests).
- `crates/admin-cli/src/args.rs`, `main.rs`: `soos-admin remote serve-check` (table or `--format json`).
- `scripts/setup.sh`: after the Funnel and the Serve command of the printed guide, one more line tells the owner
  to run the check. Setup still runs no `tailscale` command, and the DRF5 and SRD7 lines are unchanged.
- `Docs/REMOTE_COMPANION.md` section 8: the check, its exit codes and bounds, and the declined item 3.

## 3. Placement

The check is one module of `soos-admin-cli` (about 10,000 lines, below the split threshold, already depending on
`serde_json` and holding a bounded child runner). `soos-remote` is above the threshold and its dependency set is
pinned by RMC-S4; a new crate for one module and no new dependency would add a workspace member, docs page and
invariant entries for no build-time gain. No `cargo build --timings` critical path changes: no crate or
dependency was added.

## 4. Decisions taken

- Item 3 (a second per-session secret for Funnel requests) is declined and the residual accepted (ADR point 4).
- Tailscale Services are not reported: each has its own DNS name, another site under the `ts.net` public suffix.
- The check is advisory and never blocks or changes anything; setup only prints it.

## 5. Tests

- `crates/admin-cli/tests/remote_serve_check_tests.rs` (TSV1–TSV9, TSV11): fixed JSON documents and `/bin/sh`
  stub programs in a temporary directory; no test runs the real `tailscale`. Writing and spawning a stub is
  serialized by a `SPAWN_LOCK` (same pattern as `crates/ring/tests/tools_tests.rs`), so a stub is never
  inherited open for writing by another test's child (`ETXTBSY`).
- `tests/invariants/src/remote_serve_check_contract.rs` (TSV10): setup prints the check in both branches, the
  documentation describes it, the NixOS rewrite exists, the module clears the environment and never prints.
- No existing test assertion changed.

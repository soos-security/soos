# Walkthrough 468 — The `soos-remote` unit allows `AF_NETLINK` for the self-origin check

- **Date**: 2026-12-22
- **Issue**: GitHub #898 (regression of GitHub #601, review RIDN-01) — **Branch**: `fix/remote-netlink-self-origin`
- **ADR**: 2026-12-22 "The `soos-remote` Unit Allows `AF_NETLINK` for the Self-Origin Enumeration"
- **Matrix criteria**: RSO8, RSO9 (new); RSO1–RSO7 still hold

## 1. Problem

Since the self-origin refusal of #601, every request that reached `soos-remote` over the tailnet (Tailscale
Serve) was answered `503 {"result":"unavailable"}`. Funnel requests worked. The tailnet web app, the Android app
(its Trusted Web Activity opens the origin over the tailnet) and passkey enrolment were unusable.

## 2. Root cause

`server.rs` calls `check_tailnet_origin` on every forwarded tailnet request. Its production source,
`self_origin::system_self_addresses`, calls `nix::ifaddrs::getifaddrs()`, and glibc implements `getifaddrs` with
an `AF_NETLINK` (`NETLINK_ROUTE`) socket. The user unit set `RestrictAddressFamilies=AF_UNIX`, so the socket
failed with `EAFNOSUPPORT`, the list was unavailable and the check failed closed (`OriginError::Unavailable`).
Confirmed on the owner's host with a transient user unit restricted to `AF_UNIX` that opens a netlink socket.
RSO5 ran the enumeration outside the unit sandbox, and no contract tied it to the unit's address families.

## 3. Owner decision (2026-12-22)

Allow `AF_NETLINK` in the `soos-remote` unit sandbox only, in both unit definitions. Nothing else is widened:
never `AF_INET`, `AF_INET6` or `AF_PACKET` for this unit; other units are unchanged. The owner authorized
migrating the existing tests that pinned `AF_UNIX` for this unit to require exactly `AF_UNIX AF_NETLINK`.

## 4. Change

- `packaging/soos-remote.service`: `RestrictAddressFamilies=AF_UNIX AF_NETLINK`, with a comment naming the reason.
- `nix/module.nix`: the same value in `systemd.user.services.soos-remote` only (the daemon, sonar helper and
  lights units keep theirs).
- `Docs/REMOTE_COMPANION.md` sections 1 and 8, the ADR, matrix rows RSO8 and RSO9.

## 5. Tests

- New `soos-invariants::remote_self_origin_unit_contract::test_rso8_remote_unit_allows_the_self_origin_enumeration`:
  the source still calls `getifaddrs`; the packaged unit has exactly one `RestrictAddressFamilies=AF_UNIX AF_NETLINK`
  line with no IP or packet family; the NixOS `soos-remote` block carries the same value; no other packaged unit and
  no other NixOS unit allows `AF_NETLINK`.
- New `test_rso9_docs_adr_matrix_walkthrough`: documentation, ADR, matrix rows and this walkthrough.
- `soos-remote::self_origin_tests::test_rso5_system_source_lists_the_loopback_address` (unchanged) already runs the
  real enumeration and asserts it succeeds on a normal host.
- **Owner-authorized migration** (exact value, still forbids IP families): UHD8
  (`unit_hardening_contract`), RMC-S5/S11 and RMC-S7 (`remote_companion_contract`), RMC-S19
  (`remote_passkey_contract`, tightened from a substring to an exact line), RMC-S26 (`remote_alerts_contract`),
  RMC-S35 (`remote_push_contract`), ROA-S1 (`remote_offline_contract`), RNG-S17 (`remote_ring_contract`) and ITA42
  (`lights_contract::test_lights_remote_stays_af_unix_only`, unit and NixOS block). Pins of other units are unchanged.

## 6. Residual risk

A code-execution bug in `soos-remote` can open netlink sockets: it can read interface, address and route state
(readable by any local user anyway) but not change it (needs `CAP_NET_ADMIN`), and a netlink socket carries no
traffic off the host. The service still opens no network socket.

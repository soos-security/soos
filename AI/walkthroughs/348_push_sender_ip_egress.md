# Walkthrough 348 — Egress IP filter for the push sender system unit

- **Date**: 2026-12-11
- **Issue**: GitHub #605 (review finding RPSHB-01, tracking #477) — **Branch**: `fix/push-sender-ip-egress`
- **Owner decisions**: 2026-12-10, #605 Q1 a (fix with a restricted filter on the system unit), Q2 a
  (update PSS1 and record an ADR), Q3 a (deny loopback, link-local, multicast, `0.0.0.0/8` and
  `100.64.0.0/10`; allow the resolver hosts; keep LAN ranges reachable), Q4 a (document the legacy
  user unit as unprotected and plan its removal), Q5 a (ship after #601)
- **Matrix criteria**: PSS1 (updated line set), PSS20 (new); ADR 2026-12-11 "Push Sender System
  Unit Egress IP Filter"
- **Number**: 348, assigned for this delivery and free on `main` and in every open pull request.

## 1. Context

The push sender is the only network-capable part of the remote companion. Its sandbox was purely
file-system based, so code injected into it (for example through a parser bug in the HTTP or TLS
stack) could still open TCP to loopback and to this PC's own Tailscale address, where
`tailscale serve` forwards the request to `remote.sock` with the owner's tailnet identity. The
`FilteringResolver` that refuses private destinations is a userspace check of the well-behaved
code path only. #601 closes the main path inside `soos-remote` (requests forwarded from the host
itself are refused); this change removes the path from the sender's side as defense in depth.

## 2. Change

- **`packaging/soos-push-sender@.service`**: after `RestrictAddressFamilies=`, two directives and a
  comment naming the ADR:
  - `IPAddressDeny=localhost link-local multicast 0.0.0.0/8 ::/128 100.64.0.0/10 fd7a:115c:a1e0::/48`
  - `IPAddressAllow=127.0.0.53/32 127.0.0.54/32 100.100.100.100/32 fd7a:115c:a1e0::53/128`

  systemd attaches a cgroup BPF program that checks every packet of the service, so injected code
  is bound too. `IPAddressAllow=` takes precedence, which lets only the systemd-resolved stubs and
  Tailscale MagicDNS back in. `::/128`, `fd7a:115c:a1e0::/48` and `fd7a:115c:a1e0::53` are the IPv6
  counterparts of the owner's IPv4 list (unspecified address, tailnet range, MagicDNS).
- **Not denied**: `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `fc00::/7` (LAN DNS servers keep
  working; the sender's resolver still refuses them as push destinations).
- **Legacy user unit** `packaging/soos-push-sender.service`: unchanged. A user service manager
  cannot attach the BPF program and ignores the directives silently, so the guide now says this
  unit has no egress IP filter; its removal is tracked by #752.
- **Docs**: `Docs/REMOTE_COMPANION.md` §2d describes the filter, what it blocks and allows, the
  fail-closed case of a loopback or link-local resolver with its `IPAddressAllow=` drop-in, and the
  unprotected legacy unit; the "Limits" paragraph says outbound access is now public and LAN only.
- **ADR**: new entry amending item (3) of ADR 2026-10-06 and ADR 2026-10-23.

## 3. Tests (written first)

- `test_pss1_system_units_are_exact`: the pinned line set of the system unit gains the two lines
  (49 lines). It failed against the old unit.
- `test_pss20_system_unit_egress_ip_filter` (new): exactly one deny and one allow line; the deny
  set contains every required token and none of `any` or the LAN ranges; the allow set is exactly
  the four single-host resolvers; no `PrivateNetwork=`; the legacy unit carries no IP filter; §2d
  names the directives, the resolver addresses, `100.64.0.0/10`, #605 and "no egress IP filter",
  and no longer calls the filter pending; the ADR and this walkthrough exist. It failed before the
  change.
- `test_rti8_sender_isolation_states_the_tcp_path` (unchanged) still holds: §2d still explains the
  TCP path and names `IPAddressDeny=` and #605.

## 4. Verification

- `cargo test --locked -p soos-invariants --all-features` green.
- `systemd-analyze verify` of the unit runs in the Docker job `push-sender-unit` (PSS14), which
  also exercises DNS, TLS and HTTP to `web.push.apple.com` inside the sandbox when the runner has
  network access.
- Owner hardware check of the filter on Ubuntu 24.04 joins the pending PSS15 check.

## 5. Integration With the Legacy Unit Retirement (#752)

This fix ships in the grouped branch `fix/remote-security-p1-batch`, after #752 retired the legacy
user unit `packaging/soos-push-sender.service`. PSS20 no longer reads that file: it asserts that
the file stays absent (a stronger guarantee than "carries no IP filter", since no unfiltered sender
unit is packaged at all), and §2d describes the retired unit as having been unprotected.

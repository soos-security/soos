# Walkthrough 345 — Tailnet requests forwarded from the host itself are refused

- **Date**: 2026-12-11
- **Issue**: GitHub #601 (security review 2026-11-10, finding RIDN-01, tracking #477; batch #479)
  — **Branch**: `fix/remote-self-origin`
- **Owner decisions**: 2026-12-10, #601 Q1 (a) and Q3 (a); Q2 (a) is tracked by follow-up
  issue #751 (section 5)
- **Matrix criteria**: RSO1 to RSO7; ADR 2026-12-11 "Tailnet Requests Forwarded From the Host
  Itself Are Refused"
- **Number**: 345, free on `main` and unused by every open pull request (assigned by the batch workflow).

## 1. Context

`soos-remote` classified every request without a Funnel marker and with an allowed
`Tailscale-User-Login` as the owner's tailnet caller. In kernel-TUN mode `tailscaled` also proxies
connections that any local process opens to the node's own tailnet address, port 443, and stamps
the owner's login on them. A second account, a service account, a host-network container or the
push sender could therefore read the status, alerts and devices, acknowledge alerts, change push
subscriptions, lock the PC and stop a camera view, with no session and no passkey.

## 2. Change

- **`crates/remote/src/self_origin.rs`** (new module):
  - `forwarded_source` reads the single `X-Forwarded-For` value (`None` without it,
    `Malformed` for a repeat, a list, a port, brackets, a zone or garbage; IPv4-mapped IPv6 is
    returned as IPv4).
  - `check_tailnet_origin` refuses loopback and unspecified sources at once, then compares the
    source with the host's addresses; the list is read only when a valid header is present, and
    a read failure is `Unavailable` (fail closed).
  - `system_self_addresses` lists every interface address with `nix::ifaddrs::getifaddrs` (nix
    `net` feature, safe API, no new crate); more than `MAX_SELF_ADDRESSES` fails closed.
  - `SelfAddressCache` keeps a successful read for `SELF_ADDRESS_CACHE_MS` (1 s) behind a
    `std::sync::Mutex` (poisoning recovered, no panic); a failure is never cached.
- **`server.rs`**: `ServerState` owns the cache (production source by default,
  `with_self_addresses` for tests). Right after classification, a tailnet request goes through
  `check_tailnet_origin`: `SelfOrigin` and `Malformed` answer `403 forbidden`, `Unavailable`
  answers `503 unavailable`, before any route, logind read or permit.
- **`lib.rs`**: `SELF_ADDRESS_CACHE_MS`, `MAX_SELF_ADDRESSES`; the `FORWARDED_FOR_HEADER` doc names
  its second reader. **`identity.rs`**: module doc updated.
- **`Cargo.toml`**: `nix` gains the `net` feature (no lock file change).

## 3. Tests

- `crates/remote/tests/self_origin_tests.rs` (RSO1 to RSO6), written first: seven of eight failed
  against the stub (the Funnel guard passed by design).
- RSO6 is the regression test the issue asks for: the self IPv4, IPv6 and loopback addresses are
  `403` on every route of the tailnet surface, logind is never read and nothing is locked; a peer
  address is still `200`.
- `tests/common/harness.rs`: new `Options::self_addresses` (setup only).
- `soos-invariants::remote_passkey_contract::test_rmc_s21_forwarded_for_is_read_only_by_client_hint`
  (RSO7): every earlier assertion is kept; a new branch admits `self_origin.rs` as the only other
  reader and pins that it can only refuse (`Result<(), OriginError>`) and never names a caller, an
  identity check or a limiter key. This is the F-2 contract migration that ADR 2026-11-20 item (4)
  left to the owner, who chose remedy (a).

## 4. Audit notes

- No `unwrap`/`expect`/indexing in production code; the list is bounded; no address is logged
  (the refusal logs only the error class at `debug`).
- `getifaddrs` is a fast netlink dump, called at most once per second while forwarded tailnet
  requests arrive, under a mutex so concurrent requests do not stampede.
- A request without `X-Forwarded-For` can only come from a direct client of the `0600` socket (the
  owner); Serve always sets the header, so the local-listener path is always checked.

## 5. Not in this change

- Q2 (a), a web session on the state-changing tailnet routes (lock, alerts ack, push subscribe,
  unsubscribe and test, camera stop): login is Funnel-only today and `rp_id` is optional on
  tailnet-only installs, and the one-tap tailnet behaviour is pinned by many existing tests. It
  is tracked by GitHub #751 so that the owner can authorize that test migration.
- `IPAddressDeny=` on the push-sender units stays with #605.

## 6. Verification

`cargo fmt --all -- --check`; `cargo clippy --locked -p soos-remote --all-targets --all-features --
-D warnings`; `cargo nextest run --locked -p soos-remote --all-features`; `cargo test --locked -p
soos-invariants --all-features`. The full workspace gate runs in the pull request CI.

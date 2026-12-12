# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/remote-locate-pc`
- **Base (merge-base)**: `df9d6737` (rebased onto #815; comparing every added and removed line of `81d82056..ff6eae37` with `df9d6737..HEAD` shows one difference: a comment in the business-crate list of `tests/invariants/src/lib.rs` now ends with "(30 -> 31)". The union conflicts in AGENTS.md, AI/ARCHITECTURE.md, AI/DECISIONS.md and Docs/README.md touch context lines only, and Cargo.lock adds only `soos-locate`. After the rebase, the `forbid_unsafe` and `loc_s` invariants pass, 14/14)
- **Reviewed-Diff-Fingerprint**: `c22cdf38b21c8d7d07bef08961998677d4e6c6102a6c71fe9340f5ce7659210c`
- **Audited Files**: AGENTS.md, AI/ARCHITECTURE.md, AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md,
  AI/architect_spec_remote_locate.md, AI/walkthroughs/407_remote_locate_pc.md, Cargo.lock,
  Cargo.toml, Docs/LOCATE_CRATE.md, Docs/README.md, Docs/REMOTE_COMPANION.md,
  crates/companion-http/src/http.rs, crates/locate/{Cargo.toml, src/fix.rs, src/gate.rs,
  src/geoclue.rs, src/lib.rs, src/mock.rs, src/source.rs, tests/locate_tests.rs},
  crates/remote/{Cargo.toml, assets/app.js, assets/index.html, src/audit.rs, src/challenge.rs,
  src/config.rs, src/lib.rs, src/main.rs, src/routes.rs, src/server.rs,
  src/server/locate_handlers.rs, tests/common/harness.rs, tests/common/locate.rs,
  tests/common/mod.rs, tests/it/locate_server_tests.rs, tests/it/main.rs},
  tests/invariants/src/{crate_split_contract.rs, lib.rs, presence_unlock_contract.rs,
  remote_battery_contract.rs, remote_companion_contract.rs, remote_direct_biometric_contract.rs,
  remote_locate_contract.rs, remote_offline_contract.rs}

## 1. Executive Summary

This is the second review of GitHub #679, locating the PC on request from the phone. The first
review approved the branch with four MINOR findings. The branch was then rebased onto
`81d82056`, and two commits were added:

- `a596badd`: `locate_funnel`, and wiping of the answered response body;
- `ff6eae37`: documentation, ADR and the LOC-S9 contract.

I re-read the whole frozen patch, with extra attention on the new code.

All four MINOR findings are resolved, and each fix fails closed:

1. **Funnel opt-in.** `locate_funnel` defaults to `false`; it mirrors `camera_view_funnel`.
2. **GeoClue documentation.** The docs now show `users=<UID>` and explain the spoofing risk.
3. **Wiping.** The answered body and its encoded copy are wiped, and the `Debug` output of
   `Response` no longer shows the body.
4. **Crate size.** The figures in `AGENTS.md` are refreshed.

The design points verified in the first review still hold:

- the position flows only from the GeoClue reply into the HTTP body;
- `no-store` is on every response;
- the audit line carries the outcome only;
- the passkey purpose is bound, single use and requires user verification;
- `off` returns `404` for every method;
- every GeoClue call is bounded.

One new SUGGESTION is added.

Tests run (through the shared lock, `CARGO_TARGET_DIR=/home/willi363/projet/soos-wf/target`):

| Package and filter | Result |
|---|---|
| `soos-companion-http` | 22/22 |
| `soos-locate` | 8/8 |
| `soos-remote --test it rloc` (RLOC1–RLOC12) | 12/12 |
| `soos-invariants`, filter `loc` (includes LOC-S9) | 158/158 |
| `soos-invariants`, filter `roa` | 5/5 |

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`.

**Removed or changed assertions.** Unchanged since the first review, and still justified:

- `remote_direct_biometric_contract.rs` RDB-S2: the `getAssertion` counts go up by 1 for the
  one new step-up, `requestLocate`, which also joins the credential list.
- `remote_offline_contract.rs` ROA-S3: `latitude` and `longitude` are exempt only inside the
  locate block of `app.js`. That block is delimited by markers that must each occur exactly once
  and in order. Every other identifier stays banned inside the block, and everything outside it
  keeps the full list.

**Allow-list extensions.** `soos-locate` is added to the PAU zbus users, RBS-S6, RMC-S4 and
`REMOTE_SOOS_DEPS`, and `locate` is added to the forbid-unsafe list.

**New escape hatches.** None.

**Harness setup change (`a596badd`).**

- `Options` gains `locate_funnel: bool`, default `false`.
- `harness_with` and the RLOC2 `bare` harness pass `locate_funnel: true`.
- This is setup only: no assertion changed.
- It does not hide a regression. The default `false` path is asserted on its own by RLOC11:
  - a signed-in Funnel session gets `403 locate_tailnet_only` on both routes;
  - zero fixes are asked;
  - the tailnet still answers `200`;
  - with the flag set, the same session is located.
- Without the setup change, the existing Funnel cases of RLOC1–RLOC3 would test the
  tailnet-only refusal instead of the session and passkey rules they are written for.
- RLOC1 (`off` returns 404) runs with `locate_funnel: true`. The `off` check comes before the
  Funnel check, so the flag cannot affect that result.

**New tests.**

- RLOC11 (Funnel default) and RLOC12 (config key):
  - default `false`;
  - `true` needs `locate = "on_request"` and `allow_funnel = true`, with a typed error for each;
  - a non-boolean value is `Syntax`.
- LOC-S9 (static contract):
  - the `Debug` output of `Response` prints the body length, not the body;
  - the dispatcher and both writers wipe;
  - the Funnel check sits in `gate_csrf`;
  - the config default is `false`.

## 3. Deep Reasoning Audit

### Logic & Architecture

**Can `locate_funnel` be bypassed?** No. The scenarios I tried:

- **How the Funnel path is detected.** `ctx.class` comes from `caller.class()` in the
  dispatcher, which is how every Funnel rule already decides (camera, lock, unlock push). The
  class is derived from the connection, not from anything the client sends in the request.
- **Both routes, every method.**
  - `locate_options` and `locate` both call `gate_csrf` as their first step.
  - Inside `gate_csrf`, the Funnel check runs immediately after the `off` check, and before the
    CSRF check, the body read, the lockout, the challenge and the fix.
  - Only POST resolves to the two handlers. GET and HEAD resolve to `MethodNotAllowed`, which
    cannot reach a fix. With `off`, they become `404` through `visible()`.
  - An anonymous Funnel caller is refused earlier still, with `403 login_required`, before
    routing.
- **Wiring in the service.** `with_locate_funnel(locate_funnel)` is applied only inside the
  `OnRequest` branch. Config parsing rejects `locate_funnel = true` without `on_request` or
  without `allow_funnel`. The value is copied into `LocateRuntime` when `Shared` is built, so a
  stale or default state cannot turn it on.

PASS.

**ADR wording.** The ADR now says locate is tailnet-only by default, under the camera-view rule.
PASS.

### PAM Concurrency & Deadlines

Not applicable: the PAM crate is untouched. The bounds of the GeoClue adapter are unchanged:

- 3 s per call;
- 3 s to connect;
- at most 60 polls;
- a 15 s deadline for the whole fix.

PASS.

### Panic Safety & Fail-Closed

- The new code paths contain no `unwrap` or `expect`.
- `Vec::zeroize` cannot panic.
- A Funnel caller without the flag gets a fixed `403` and no fix.

PASS.

### Test Integrity & Anti-Weakening

See section 2. Only setup changed, and the default path has its own test. PASS.

### Memory, Bounds & Secrets

**Wiping.**

- `handle_connection` wipes `response.body` after `answer()` returns, on every answered path.
- Both writers, `respond_with` and the anonymous-Funnel branch of `answer`, wipe the encoded
  bytes after the bounded write, whether or not the write succeeded.

**Stale heap copies.** `response_body` reserves 128 bytes. The longest possible body is 119
bytes (latitude -90, longitude -180, accuracy 1,000,000 and a `u64::MAX` timestamp), so the
string never reallocates. `encode_response` reallocates only when it grows the head buffer,
which holds no body at that point. No unwiped copy of the position is left on the normal path.
The docs state the best-effort limits: kernel, Tailscale and phone copies are out of reach.

**Debug output.** The manual `Debug` of `Response` prints `body_len` only.

**Documentation.** `Docs/REMOTE_COMPANION.md` section 2p now shows `users=<UID>`. It explains
why `system=true` is needed, why `users=` must stay set, and the `DesktopId` spoofing risk.

PASS.

### Supply Chain & Automation

- No new external crate.
- `deny.toml` is unchanged and needs no change.
- `soos-companion-http` changes only the `Debug` of `Response`, and its 22 tests pass.

PASS.

### English-Only Policy

All code, comments, docs, UI strings and commit messages are in English. PASS.

## 4. Detailed Findings & Action Items

The four MINOR findings of the first review are resolved:

- **MINOR-1 (Funnel opt-in):** fixed by `locate_funnel`.
- **MINOR-2 (GeoClue `users=`):** fixed in the docs.
- **MINOR-3 (body wiping):** fixed.
- **MINOR-4 (`AGENTS.md` figures):** refreshed. The follow-up #671 extraction is now stated as
  due.

Open suggestions:

- **[SUGGESTION-1]** `crates/remote/assets/app.js` (`locateFailed`): the reasons table has no
  text for `locate_tailnet_only`, so a Funnel user sees the generic "Locate refused (403)". Add a
  line such as "Locating is available on the tailnet only (locate_funnel)", following
  `camera_tailnet_only`.
- **[SUGGESTION-2]** `app.js` (`showApp`): the "Locate this PC" card is shown even when
  `locate = "off"`. Carried over from the first review.
- **[SUGGESTION-3]** `locate_handlers.rs`: when `gate.begin()` refuses after the passkey has
  been verified, the passkey prompt is wasted. This fails closed and is acceptable. Carried over
  from the first review.

## 5. Final Verdict

No CRITICAL or MAJOR findings. All earlier MINOR findings are fixed, and every fix fails closed.

**VERDICT: APPROVED**

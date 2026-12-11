# Walkthrough 324 — `allowed_hosts` defaults to `rp_id`; setup carries the push settings

- **Date**: 2026-12-11
- **Issue**: GitHub #597 (RCFG-02, security review 2026-11-10, tracking #477) — **Branch**:
  `fix/setup-pin-allowed-hosts`
- **Owner decision**: 2026-12-10, Q1/Q2 b (runtime default in `soos-remote`) and Q3 a (carry
  `vapid_subject` and `poll_interval_ms`)
- **ADR**: 2026-12-11 "`soos-remote` Defaults an Absent `allowed_hosts` to `[rp_id]`; Setup Carries
  `vapid_subject` and `poll_interval_ms`" (amends ADR 2026-11-20 items (3) and (6))
- **Matrix criteria**: RMC89, SRD10
- **Number**: 319 is the last number on `main` and 320 to 323 are used by open pull requests;
  the grouped install and setup batch carries 324 (this one, #597), 325 (#557) and 326 (#606).

## 1. Context

Batch 3 (#480, walkthrough 259) already made setup carry `allowed_hosts` (pinned to `rp_id`),
`push_previews`, `battery_status`, `lock_screen_programs` and `credentials_path` from a user
`remote.toml`. Two points stayed open: a `remote.toml` without `allowed_hosts` (every setup render,
and any hand-written file) still accepted any `*.ts.net` effective host, and `vapid_subject` and
`poll_interval_ms` were dropped on a rewrite.

## 2. Change

- **`crates/remote/src/config.rs`**: `parse_config_with_android` remembers whether `allowed_hosts`
  was absent; once `rp_id` is validated, an absent list becomes `[rp_id]`. An explicit list, empty
  included, is unchanged, so `allowed_hosts = []` still opts into "any `*.ts.net` name". Without
  `rp_id` nothing changes. `rp_id` is validated against the explicit list only, as before.
- **`scripts/setup.sh`**: `CARRIED_SETTING_KEYS=(vapid_subject poll_interval_ms)` and the render order
  `ALL_CARRIED_KEYS`. `carried_value` accepts a quoted `vapid_subject` that passes
  `carry_subject_ok` (`mailto:` or `https://` form, at most 256 bytes, no space, quote, backslash,
  `?` or `#`) and a bare `poll_interval_ms` in 250..=10000. The user reader, the managed classifier,
  the render and the summary note iterate the full list. Setup never adds either key.
- **`scripts/install_remote.sh`**: the commented template states the new default.
- **Docs**: `Docs/REMOTE_COMPANION.md` (Host rule, key table, setup paragraph) and
  `Docs/PACKAGING_AND_PROVISIONING.md` (setup defaults).

## 3. Tests (written first, red before the change)

- `soos-remote::config_tests::test_rmc89_absent_allowed_hosts_defaults_to_rp_id` (RMC89): absent
  key with `rp_id` accepts only the node name (with `:443` and case folding) and refuses other
  `*.ts.net` names; explicit `[]` and an explicit list are kept; without `rp_id` any `*.ts.net`.
- `soos-invariants::setup_deps_contract::test_srd10_vapid_subject_and_poll_interval_carried_over`
  and `soos-remote::setup_render_tests::test_srd10_carried_push_render_is_accepted` (SRD10), with
  the new fixture `tests/fixtures/setup/remote_carried_push.toml`.
- SDP9 and SRD6 named `vapid_subject` / `poll_interval_ms` as dropped keys. Their inputs now use
  values outside the new grammar, so the keys are still dropped and named; no assertion changed.

## 4. Security notes

- The change only narrows the accepted host set; passkey routes already required the effective
  host to equal `rp_id`, so no flow that worked through the node name breaks. A client that reached
  the service through another `*.ts.net` name (a second node name or an alias) now gets `421` until
  the owner lists that name or writes `allowed_hosts = []`.
- The carried values are written back verbatim only after a grammar stricter than `soos-remote`,
  so no quote or control character can reach the rendered TOML, and no value is printed.

## 5. Verification

`cargo test --locked -p soos-remote --all-features` (config and setup render tests),
`cargo test --locked -p soos-invariants --all-features`, `cargo fmt --all -- --check`,
`cargo clippy --locked -p soos-remote --all-targets --all-features -- -D warnings`. The full
workspace gate runs in the PR CI.

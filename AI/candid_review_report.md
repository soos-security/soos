# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/setup-strict-restrictions`
- **Base (merge-base)**: `3aa31918`
- **Reviewed-Diff-Fingerprint**: `8b2d5811a1898fd82c6745048186efab61e2cd1cde07d7ca914b57d33357078c`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_single_screen.md`, `AI/walkthroughs/520_setup_strict_restrictions.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `scripts/setup.sh`, `setup.sh`, `tests/invariants/src/setup_deps_contract.rs`, `tests/invariants/src/setup_screen_contract.rs`

## 1. Executive Summary

The diff removes two exceptions: the first engine call of the phone step without a Funnel answer, and the five values of
a restriction that were dropped. Both removals hold. On a host without Tailscale and without `remote.toml`, the earlier
call neither writes a file nor exposes anything, with either answer. The two existing tests that changed are stricter.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

The mechanical search finds no removed assertion, `#[ignore]`, `should_panic` or tolerance. Read by hand:
- `test_srd12_the_choices_of_the_app_are_kept`: five cases left the "dropped and named" list. The same five values are now
  in a second loop that asks for exit 2, the file unchanged, no backup, an unchanged snapshot, the key named and the value
  not printed. The other five cases and every other assertion are unchanged. Stricter, owner agreement of 2026-12-29
  as reported by the coordinator and in walkthrough 520.
- `test_ssc12_phone_in_the_same_screen`: `publish` was the first call with `--funnel off`. It is now the second of exactly two
  phone calls, both with `--funnel off`, the first before the sign-in. The order sign-in, publish, pairing and every other
  assertion stay. Stricter, same agreement.
- `test_srd18_no_spelling_of_a_restriction_is_lost`: comment only.
- Run in this review, all passed: filter `test_srd1` (10 tests) and filter `test_ssc` (46 tests).

## 3. Deep Reasoning Audit

### Logic & Architecture
- First setup, no Tailscale, no `remote.toml`: a throwaway test in a copy of the checkout ran the real engine, not as a dry
  run, in the test harness with stub commands and a stub Tailscale helper that reports "signed in" as soon as it has
  installed. States absent, daemon down, no state and unreadable, each with `--funnel on` and `off`: exit 0, no
  `remote.toml`, no `expose` call, the root half asked only to install or start Tailscale. PASS
- Why: `resolve_companion` runs once, before the install, and nothing resolves the companion again in the same run. PASS
- Skip at the sign-in page: the step ends, no file exists, so the next run asks again. Failure there: "Try again" keeps the
  answer, and the first call is not repeated once Tailscale waits for a sign-in. PASS (by reading)
- Restrictions: the five values, `allow_lock_funnel = 1` and earlier spellings stop; `10`, `300 # ]`, `[ ]` are carried;
  `camera_fps = 11` and `locate_funnel = nope` are still dropped, as intended. PASS
- A legitimate file stopped without a way out: none that is new. The five values are refused by `soos-remote` too, and the
  message gives the accepted form. Every `remote.toml` fixture is still read without a stop. PASS

### PAM Concurrency & Deadlines
Not touched. PASS

### Panic Safety & Fail-Closed
The change only adds stops before any write. PASS

### Test Integrity & Anti-Weakening
See section 2. SSC12 fails if either call loses the answer; SRD12 fails if one of the five values is dropped again. PASS

### Memory, Bounds & Secrets
The refusal still names the key, never the value. PASS

### Supply Chain & Automation
`carry_stops` has no caller left. ShellCheck was not run. PASS

### English-Only Policy
PASS

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `tests/invariants/src/setup_deps_contract.rs` (SRD15) — it covers the first call with a dry run only, as
  walkthrough 520 says. The same call without `--dry-run`, with a stub Tailscale helper, works in the harness and would pin
  "no file, no exposure".

Not checked: a real run of setup, real Tailscale or Funnel, `soos-remote` on the crafted files, ShellCheck, bash older
than 5.2, the full workspace gate, the owner's agreement itself.

## 5. Final Verdict

**VERDICT: APPROVED**

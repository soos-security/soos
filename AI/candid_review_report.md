# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/setup-remote-config`
- **Base (merge-base)**: `6441a671`
- **Reviewed-Diff-Fingerprint**: `9501e81f7d00c1909dedfac66f2818e8a5213d563d80d76f6d22b25947a1ad68`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_single_screen.md`, `AI/walkthroughs/516_setup_keeps_remote_restrictions.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/REMOTE_COMPANION.md`, `scripts/setup.sh`, `setup.sh`, `tests/invariants/src/setup_deps_contract.rs`, `tests/invariants/src/setup_screen_contract.rs`

## 1. Executive Summary

Second round, on the complete diff at `3c7af2a8`. The three defects of the first round are gone, checked with the same
reproductions. No new CRITICAL or MAJOR defect was found. One wrong message remains on the new screen path (MINOR).

First-round findings:
- Comment ending in `]` after `device_bound_actions` (MAJOR): fixed. The rendered file now keeps the line.
- `["unlock", "camra"]` dropped (MINOR): fixed, it stops the run.
- Questions asked for a file the engine refuses (MINOR): fixed, one page gives the reason and nothing is asked.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Against the merge-base: no assertion removed or changed, no `#[ignore]`, `should_panic` or tolerance added.
- New: SRD13 to SRD19, SSC39 to SSC41. The `link` and `unreadable` cases that SSC39 had in the previous commit of this
  branch moved to SSC41 with the opposite expectation; they never were on `main`.
- The shared stub engine now refuses `--funnel` for a link or an unreadable file, like the real one (pinned by SRD19).
- Run in this review, all passed: filter `test_srd1` (10 tests) and filter `test_ssc` (46 tests).

## 3. Deep Reasoning Audit

### Logic & Architecture
The readers, `render_remote_config`, `phone_file_refused` and `phone_answered` were extracted and fed with crafted files.
- Restrictions: comments with `]`, single quotes, CRLF, a byte order mark, a duplicate in both orders, `09`, a list closed
  on another line, a bracket inside the items, a key after a multi-line array: carried over or stopped. Only the five
  values pinned by SRD12 are dropped, and `soos-remote` refuses those. PASS
- False stops: every `remote.toml` fixture of an earlier setup is still read as managed (the `[android]` one as a user
  file) and none is stopped, nor are the values that the desktop app writes. What now stops is a value `soos-remote`
  refuses, or a spelling that would have been lost; the message names the key and its form. PASS
- `phone_file_refused` against `resolve_companion`: same paths, owner, type, link, read and mode checks. No false refusal
  for a missing `~/.config`, a folder without file, mode 2755 or a path with a space. Dangling link, FIFO, linked
  `~/.config`, mode 0775: refused, as in the engine. PASS, except the last page (finding 1).
- Funnel on without an explicit yes: no path found. A marker file with `allow_funnel` only inside a table skips the
  questions, and the engine then resolves Funnel off. PASS

### PAM Concurrency & Deadlines
Not touched. PASS

### Panic Safety & Fail-Closed
An unreadable restriction stops before any change; an unmodeled file turns every feature off. PASS

### Test Integrity & Anti-Weakening
SRD18 holds the line that broke the first version, so it fails on it. SRD19 and SSC41 check the same states on the engine
and on the screen. PASS

### Memory, Bounds & Secrets
No value is printed; the path on the new page goes through `plain_text`. PASS

### Supply Chain & Automation
No exit status lost; the `case` patterns are quoted, so `[` is literal. ShellCheck was not run. PASS

### English-Only Policy
PASS

## 4. Detailed Findings & Action Items

- **[MINOR]** `setup.sh:1369-1377` — when the companion already works from a linked `remote.toml` (dotfiles manager) or
  from a folder with mode 0775, the phone step returns 1, so the last page says "Phone not connected: run ./setup.sh again
  to add it". The phone is still connected; only its update was left out. Say on the page that the companion was left as it
  is, or use another last line.
- **[SUGGESTION]** `scripts/setup.sh:169` — a `push_previews = "generic"` or `battery_status = false` in a spelling that
  setup cannot read is still dropped and named, and goes back to the more talkative default. This is outside #935, which
  is about access, but the same rule could cover them.
- **[SUGGESTION]** With no `remote.toml` the first engine call carries no answer (last acceptance line of #934; SSC12 pins
  the order, and the engine keeps Funnel off). Say so in the pull request.

Not checked: a real run of setup, real Tailscale or Funnel, `soos-remote` itself on the crafted files, ShellCheck, bash
older than 5.2, the full workspace gate.

## 5. Final Verdict

**VERDICT: APPROVED**

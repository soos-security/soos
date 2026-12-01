# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `fix/url-rustsec-2026-0592`
- **Base (merge-base)**: `3f7fbf5`
- **Reviewed-Diff-Fingerprint**: `93e5dd85423802cabd9e84ae55eb4d541d50f6c2379e59a86010c132e6875f3c`
- **Audited Files**: `Cargo.lock`

## 1. Executive Summary

Lock-only patch bump answering RUSTSEC-2026-0592: `url` 2.5.8 → 2.5.9 and its sibling
`form_urlencoded` 1.2.2 → 1.2.3, via `cargo update -p url`. The advisory is a stack overflow
in `Url::origin()` on nested `blob:` URLs — a crash `catch_unwind` cannot contain — reached in
this workspace only through `soos-gui` (`url ← webbrowser 1.2.4 ← egui-winit 0.35.0 ←
eframe 0.35.0`). No manifest, no source file and no policy file changes. No finding.

## 2. Test Changes (mechanical listing)

From `target/candid_diff.patch` (28 lines, 10 changed lines, `Cargo.lock` only): no test file
touched, no assertion removed or changed, no escape hatch added, no inline `mod tests`
change, no Rust file in the diff.

## 3. Deep Reasoning Audit

### Logic & Architecture

- *Scenario: the bump changes resolution elsewhere.* The lock diff is exactly four
  version/checksum pairs (`url`, `form_urlencoded`); 109 dependencies stay behind latest,
  untouched. `Cargo.toml` declares no direct `url` dependency, so no manifest edit is due.
  PASS.
- *Scenario: 2.5.9 changes observable behaviour.* Upstream (servo/rust-url#1186) makes
  `Url::origin()` follow the URL Standard for non-http(s)/file inner schemes: previously
  tuple origins for exotic nested `blob:` URLs become opaque. The only consumer path is the
  `webbrowser` crate opening help links from `soos-gui`; it calls no `origin()`. PASS.

### PAM Concurrency & Deadlines

`crates/pam` has no dependency on `url` (checked in the lock graph: `url` is reached only
through the `soos-gui` tree). No PAM pathway is affected. PASS.

### Panic Safety & Fail-Closed

The advisory itself is the panic-safety issue: a stack overflow aborts the process and
`catch_unwind` does not catch it. Upgrading removes the overflow; nothing else changes. PASS.

### Test Integrity & Anti-Weakening

No test touched. The invariant suite was run on the branch with the differential method
against the same base used by the NixOS review (identical failing set on this NixOS host,
853 passed; the failures are the FHS-dependent harnesses recorded in `Docs/NIXOS.md` §10 of
PR #653, present on the pristine base as well). PASS.

### Memory, Bounds & Secrets

Lock-only change; both checksums in the lock are the crates.io digests. `cargo deny --locked
check` passes all four gates (`advisories ok, bans ok, licenses ok, sources ok`), which
covers duplicate-version bans (`multiple-versions = "deny"`) and licence policy for the two
new versions. PASS.

### Supply Chain & Automation

Both crates come from crates.io (`registry+https://github.com/rust-lang/crates.io-index`),
same source as before; no new dependency enters the graph; no workflow, hook or script is
touched; `deny.toml` needs no new exception and none is added. `cargo check --locked -p
soos-gui` compiles the direct consumer green. PASS.

### English-Only Policy

The diff is machine-generated lock content; this report and the commit message are English.
PASS.

## 4. Detailed Findings & Action Items

None.

## 5. Final Verdict

**VERDICT: APPROVED**

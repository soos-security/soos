# Candid Review Report

- **Date**: 2026-12-04
- **Target Branch**: `fix/nix-models-manifest`
- **Base (merge-base)**: `9af9ad9`
- **Reviewed-Diff-Fingerprint**: `54057918b671b6d42a683297d32671f300224c77c9cf7fd12bcb03bd5e968c9e`
- **Audited Files**: `nix/package.nix`

## 1. Executive Summary
The patch adds `../models/manifest.toml` to the `lib.fileset.unions` source list of the Nix package. It fixes a build failure: `crates/inference-ort/src/pinned.rs:21` embeds that file with `include_str!("../../../models/manifest.toml")`, which was missing from the sandboxed source. No other compile-time include outside the fileset was found. No production Rust code changes.

## 2. Test Changes (mechanical listing)
No test files touched; no assertions removed or changed; no escape hatches added.

## 3. Deep Reasoning Audit
### Logic & Architecture
- Grepped every `include_str!`/`include_bytes!` in `crates/` and `tests/`. Paths reaching outside a crate are only `models/manifest.toml` (now added) and `packaging/...` (already in the fileset). All others are crate-local (`../src`, `../assets`, `fixtures`). PASS.
- Single file added (not the whole `models/` dir), so no model weights enter the Nix store source. PASS.
### PAM Concurrency & Deadlines
Not affected (build packaging only). PASS.
### Panic Safety & Fail-Closed
Not affected. PASS.
### Test Integrity & Anti-Weakening
`tests/invariants/src/repo_hygiene_contract.rs:137` checks that pinned.rs embeds the manifest; no invariant pins the fileset content or `nix/package.nix`. `doCheck = false`, so runtime test reads of other repo files do not matter to the Nix build. PASS.
### Memory, Bounds & Secrets
The manifest holds model ids and SHA-256 checksums only. PASS.
### Supply Chain & Automation
No Cargo, CI or script changes. PASS.
### English-Only Policy
Comment and commit message are English. PASS.

## 4. Detailed Findings & Action Items
None.

## 5. Final Verdict
**VERDICT: APPROVED**

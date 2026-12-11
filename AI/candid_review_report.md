# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `fix/p3-enroll-models-batch` (GitHub #525 ENRL-02, #555 INFR-03, #554 INFR-02)
- **Base (merge-base)**: `32189b03`
- **Reviewed-Diff-Fingerprint**: `5bd9e740ad25d96082699b55023a615ab3349e5eaf427e653ab7f33f339dc835`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/335_enroll_daemon_thresholds.md`,
  `AI/walkthroughs/336_model_store_owner_check.md`,
  `AI/walkthroughs/337_onnx_provenance_graph_check.md`, `Cargo.lock`, `Docs/DAEMON.md`,
  `Docs/ENROLLMENT_CLI.md`, `Docs/INFERENCE_ORT_CRATE.md`, `Docs/PACKAGING_AND_PROVISIONING.md`,
  `Docs/POLICY_CRATE.md`, `crates/camera-v4l/src/daemon_config.rs`,
  `crates/camera-v4l/tests/daemon_config_text_parse_tests.rs`, `crates/daemon/src/config.rs`,
  `crates/daemon/src/pipeline.rs`, `crates/enrollment-cli/Cargo.toml`,
  `crates/enrollment-cli/src/error.rs`, `crates/enrollment-cli/src/lib.rs`,
  `crates/enrollment-cli/src/main.rs`, `crates/enrollment-cli/src/service.rs`,
  `crates/enrollment-cli/src/thresholds.rs`,
  `crates/enrollment-cli/tests/daemon_thresholds_tests.rs`, `crates/gui/src/main.rs`,
  `crates/inference-ort/src/error.rs`, `crates/inference-ort/src/lib.rs`,
  `crates/inference-ort/src/pinned.rs`, `crates/inference-ort/src/store_owner.rs`,
  `crates/inference-ort/tests/model_store_owner_tests.rs`, `crates/policy/Cargo.toml`,
  `crates/policy/src/lib.rs`, `crates/policy/src/threshold_file.rs`,
  `crates/policy/tests/threshold_file_tests.rs`, `models/README.md`, `models/manifest.toml`,
  `models/optional_models.toml`, `packaging/soos-daemon.service`,
  `scripts/compare_pad_models.py`, `scripts/convert_pad_models.py`,
  `scripts/onnx_graph_digest.py`, `tests/invariants/src/enroll_thresholds_contract.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/model_store_contract.rs`,
  `tests/invariants/src/onnx_provenance_contract.rs`

## 1. Executive Summary

Three P3 security-review fixes, each matching the bold owner option of 2026-12-10, plus one
follow-up commit closing findings of the previous review of this branch:

- **#525**: `soos-enroll enroll` / `verify` build their `VisionPipelineConfig` from the
  `[pipeline.thresholds]` of `daemon.toml` through the new shared, I/O-free parser
  `soos_policy::pipeline_thresholds_from_toml` / `ThresholdConfigFile::apply_with_security_floor`.
  The file is read once (bounded reader); a missing file yields the built-in defaults, and any
  other read, parse or floor failure is `InvalidDaemonThresholds` before the key, store, models
  or camera are touched. The daemon deserializes the same type (`#[serde(transparent)]`).
- **#555**: `ModelRegistry::verify_store_owner_for_euid` refuses, under euid 0, a models
  directory, manifest or model file that is not root-owned, is a symlink, or is group/world
  writable; called by daemon, enroll and gui between `verify_pinned` and `verify_integrity`.
  The daemon unit adds `ReadOnlyPaths=/var/lib/soos/models`.
- **#554**: stdlib-only `scripts/onnx_graph_digest.py` computes a name-independent structural
  digest; `compare_pad_models.py` checks it first and `convert_pad_models.py` pins the expected
  digests; manifests record `structural_digest` or `provenance = "unverified-third-party"` (SCRFD).
- **Follow-up (`316095fe`)**: the digest now fails closed (exit 2) on any repeated single-valued
  field (ONNX Runtime merges repeated embedded messages) and records initializers also listed as
  graph inputs (`overridable_initializers`, emitted only when present).

Rebase check: the code diff (everything outside `AI/` and `Cargo.lock`) of the first three
commits is identical to the previously reviewed version except one blank line. The 3-way union
merge of `AI/DECISIONS.md` and `AI/VERIFICATION_MATRIX.md` adds exactly the three ADRs and the
ETH1-ETH23, MDH1-MDH10, OGP1-OGP9 rows; no duplicated ADR, row ID or line (checked with
`sort | uniq -d`; only generic table headers repeat).

No CRITICAL or MAJOR finding. One MINOR note remains. No cargo build or test was run by this
reviewer (instructed). The digest self-test was run (`python3 -I scripts/onnx_graph_digest.py
--self-test`, all `ok`), and the pinned digests were reproduced on the local files: the deployed
`minifasnet_v2_80x80.onnx` and the local V2 conversion both give `c1eff45d...`, the V1SE
conversion gives `856f90b5...`, so the follow-up leaves the recorded digests valid.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Removed or changed assertions (`^-` lines with `assert`/`#[test]`/`proptest!`/`should_panic`)
  in the frozen patch: **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, `tolerance`, `epsilon`):
  **none**.
- `mod tests` changes: **none**.
- Test files touched, all new relative to `origin/main` (additive):
  `crates/camera-v4l/tests/daemon_config_text_parse_tests.rs`,
  `crates/enrollment-cli/tests/daemon_thresholds_tests.rs`,
  `crates/inference-ort/tests/model_store_owner_tests.rs`,
  `crates/policy/tests/threshold_file_tests.rs`,
  `tests/invariants/src/{enroll_thresholds_contract,model_store_contract,onnx_provenance_contract}.rs`;
  `tests/invariants/src/lib.rs` only registers the three modules. Within the branch, the
  follow-up commit only adds OGP8/OGP9 and four self-test cases; it changes no earlier assertion.

No existing test was modified, so no owner-decision mapping is required.

Privileged host commands: none. The enroll tests use temporary directories and mock backends;
the full-service refusal test names `/var/lib/soos/eth19-absent/...` paths only to assert they
are never created. The store-owner tests check against the current UID of a temporary directory
(`uid + 1` for the refusal case) and never `chown`. The provenance contracts run `python3 -I` on
repository scripts over synthetic models in a scratch directory.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Daemon equivalence: the daemon merges the section over `config.pipeline.thresholds` (the
  default at that point) and `pipeline_thresholds_from_toml` merges over
  `ThresholdConfig::default()`; same type, same `build_with_security_floor`, same serde visitor.
  Tried: `pad_threshold = 0`, `nan`, `inf`, `1.5`, string, array, `thresholds = 3`,
  `pipeline = 1`, empty section, absent section: all handled and covered. PASS.
- Enroll consumers: `build_real_pipeline` and the mock branch both receive the applied config;
  `verify` reads `pipeline.config().match_threshold` (`service.rs:1244`). GUI capture still on
  defaults is documented as out of scope in the ADR. PASS.
- Store owner: directory checked first with `symlink_metadata`, then manifest (and its
  directory when separate), then each manifest file in sorted id order, refusing a non-plain
  `filename` before join. Non-root euid skips by design (owner decision Q3). Deployment paths
  (`download_models.sh`, packages, Docker harness) produce root:root 0644/0755. PASS.
- Digest follow-up: every `one()`/`string()` call now refuses more than one occurrence, which
  covers `graph`, value-info `type`, `tensor_type`, `shape`, dimension fields, tensor attribute,
  `data_type`, `raw_data`, `data_location` and names; a dimension carrying both `dim_value` and
  `dim_param` is refused. Repeated scalars are refused too (stricter than protobuf's last-wins,
  fail closed). Overridable initializers keep their input position and canonical tensor name;
  a duplicate graph input name is still refused. The key is added only when non-empty, so
  existing digests are unchanged (verified above). PASS.

### PAM Concurrency & Deadlines
No change under `crates/pam`. The daemon-side check is a few `lstat` calls at start-up, before
any model read, not in the request path. PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/indexing in the new production Rust (`thresholds.rs`, `threshold_file.rs`,
  `store_owner.rs`).
- An unreadable, oversized, non-UTF-8, non-regular or malformed `daemon.toml` makes enroll
  refuse; only `NotFound` maps to defaults, as for the daemon. Every store defect is
  `ModelStoreNotTrusted` propagated before `verify_integrity`. No path turns an error into
  `Allow`. The digest scripts exit 2 on every `Unsupported` case. PASS.

### Test Integrity & Anti-Weakening
Section 2: additive only. OGP8 builds a model with a second `graph` field holding a hidden
`Constant` node and requires exit 2 from both scripts; OGP9 requires exit 1 when an initializer
is also exposed as a graph input. Both would fail against the previous implementation. PASS.

### Memory, Bounds & Secrets
`daemon.toml` is read through the existing bounded reader; error messages name the sanitized
path and the key, never a file line. No embedding, frame or key is logged.
`onnx_graph_digest.py` reads at most `MAX_MODEL_BYTES + 1`. PASS.

### Supply Chain & Automation
`soos-policy` gains `serde` and `toml`, both already workspace dependencies (no new package in
`Cargo.lock`). Python scripts are stdlib only on the structural path and run with `-I`. No
`.github/` or hook change. PASS.

### English-Only Policy
All added text is English; the only non-ASCII characters are the existing matrix status marks
and en-dashes. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/inference-ort/src/store_owner.rs:72` — only the final models directory is
  checked with `lstat`; a symlinked or non-root-writable ancestor (e.g. a configured
  `models_dir` under a user-writable path) is not detected. Documented as out of scope in the
  ADR and harmless for the default `/var/lib/soos/models` (root-owned 0755 parents); a later
  ancestor walk would make a custom `models_dir` equally safe.
- Resolved since the previous review: the repeated single-valued field gap and the
  overridable-initializer suggestion in `scripts/onnx_graph_digest.py` (commit `316095fe`).

## 5. Final Verdict

**VERDICT: APPROVED**

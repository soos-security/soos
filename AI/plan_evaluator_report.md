# Plan Evaluation Report
- **Date**: 2026-12-02
- **Issue**: Security review 2026-11-10 batch 16, code part (GitHub #493; findings #617, #555, #621, #506; tracking #477; no backlog id)
- **Branch**: `chore/repo-hygiene`
- **Base commit**: `5ee31f3`
- **Plan**: `AI/architect_spec_repo_hygiene.md`

## 1. Coverage Matrix
| Acceptance line (owner decision 2026-12-02 + finding fix designs) | Spec element | Status |
|---|---|---|
| (1) Stale repository URLs (19 counted) replaced outside `AI/` | §(1) file list, RH1 invariant | Covered |
| (2) Model SHA-256 values compiled into the binary; tampered `manifest.toml` cannot change them | §(2) `pinned` module, `verify_pinned`, three production callers | Covered |
| (2) caveat: optional #212 members stay opt-in (allow-list, not byte equality) | §(2) opt-in constant equal to `optional_models.toml` (PVA2 kept) | Covered |
| (2) caveat: absolute / `..` `filename`, key ≠ `id`, unbounded manifest read | §(2) `check_manifest_pinned`, `MAX_MANIFEST_BYTES` | Covered |
| (3) No inherited `RUSTFLAGS` / `CARGO_*` in the build root installs | §(3) `as_build_user` both flows | Covered |
| (3) No ancestor `.cargo/config` injection | §(3) `check_cargo_config_ancestors` | Covered (point-in-time; residual recorded) |
| (3) `--locked` | §(3) unchanged build line, static test | Covered |
| (4) Companion secret shapes in `secret_scan.sh`; fixture caveat (`remote.toml`) | §(4) name rule without `remote.toml`, content patterns, fixture test | Covered |
| Deferred items recorded (required checks, signed tags) | Scope map, ADR | Covered |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Production registries load `models_dir/manifest.toml` | `daemon/src/pipeline.rs` `initialize_pipeline`, `enrollment-cli/src/service.rs` `build_real_pipeline`, `gui/src/main.rs` | `ModelRegistry::new(RegistryConfig::new(..))` | Yes |
| Synthetic-model tests use `ModelRegistry::new` with computed hashes | `inference-ort/tests/registry_*`, `daemon/tests/pad_ensemble_wiring_tests.rs` | yes | Yes: `new` must keep its behaviour |
| Daemon tests through `initialize_pipeline` with a temp manifest | `daemon/tests/model_deployment_tests.rs` | only `scrfd_500m_kps` with the shipped hash, expects `ModelNotFound` / `ChecksumMismatch` | Yes: subset acceptance keeps them valid |
| Optional member hash source | `models/optional_models.toml` | `minifasnet_v1se_pad`, `sha256 = a258…` | Yes |
| No exhaustive `match` on `InferenceError` outside the crate | grep | none | Yes: a new variant is safe |
| Setup harnesses live under `std::env::temp_dir()` | `setup_contract.rs`, `setup_user_phase_contract.rs` | `/tmp/soos_setup_*` | Yes: refusing other-writable ancestors would break them, hence deferred |
| Non-root harness tests depend on inherited `STUB_*` variables | `setup_contract.rs` SET15 `STUB_CARGO_RC` | inherited env | Yes: a full `env -i` in the non-root flow would break SET15; the plan strips only `CARGO_*`/`RUST*` |
| Empty `RUSTC_WRAPPER` overrides a config `rustc-wrapper` | real cargo, scratch crate with `rustc-wrapper = "/bin/false"` | build fails without, succeeds with the empty pin | Yes |
| Tracked fixtures named `remote.toml` | `tests/fixtures/setup/` | `remote.toml`, `remote_android.toml`, `remote_carried.toml` | Yes: no `remote.toml` name rule |

## 3. Pillar Analysis
### Pillar 1 — Architecture & threat model
- Scenario: a tampered manifest drops the PAD entry. Result: PASS: `get_or_load_session(PAD)` fails, the daemon does not start (password).
- Scenario: a tampered manifest changes `output_shapes` / `input_layout` of a pinned graph. Result: PASS: the session shape attestation compares them with the pinned graph; any change only fails closed.
- Scenario: an attacker swaps both a model and its manifest hash. Result: PASS: the compiled pin refuses before any model read.
### Pillar 2 — PAM deadline & concurrency
- PAM untouched. One parse of two embedded strings at start-up. Result: PASS.
### Pillar 3 — Panic safety & fail-closed
- Scenario: a corrupt embedded manifest after a bad repository edit. Result: PASS: `ManifestNotPinned` at start, plus a unit test that fails CI first.
### Pillar 4 — Dependencies
- No new crate (`toml`, `serde` already used). Result: PASS.
### Pillar 5 — Data confidentiality
- The scan test strings are assembled at run time; no real secret is committed. Result: PASS.
### Pillar 6 — Test integrity
- Contract migration only for the URL literals (same exact assertions, canonical value). No assertion removed. Result: PASS.

## 4. Findings
- **[MINOR]** Non-root operators with a custom `RUSTUP_HOME`/`CARGO_HOME` lose it in the build (fails loudly, nothing installed) — document in the ADR.
- **[MINOR]** The ancestor check is point-in-time for other-writable ancestors — the wrapper pins cover the code-execution keys; residual in the ADR.

## 5. Verdict
VALIDATION_VERDICT: APPROVED

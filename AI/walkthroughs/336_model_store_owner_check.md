# Walkthrough 336 — Root-owned, read-only model store

- **Date**: 2026-12-11
- **Issue**: GitHub #555 (review finding INFR-03, severity LOW, batch 16 #493, tracking #477; no backlog id) — **Branch**: `fix/model-attestation-anchor`
- **Matrix criteria**: MDH1–MDH10
- **ADR**: 2026-12-11 "Root-Owned Read-Only Model Store"

## 1. Context

The finding: the expected model hashes came from `manifest.toml`, a file in the same writable tree as the models,
so the runtime check detected corruption but not tampering. The parser and trust-anchor half was already delivered by
the compiled `(id, sha256)` allow-list (`soos_inference_ort::pinned`, batch 16 code part). Three items were left: a
read-only mount of the models in the daemon unit, an owner and mode check of the store, and an overstated sentence in
`Docs/INFERENCE_ORT_CRATE.md`. The owner decisions of 2026-12-10 chose: keep `ReadWritePaths=` (Q1), add only
`ReadOnlyPaths=/var/lib/soos/models` (Q2), check owner and mode only under euid 0 and fail closed (Q3), and close the
issue with this subset (Q4).

## 2. Change

- `crates/inference-ort/src/store_owner.rs` (new): `ModelRegistry::verify_store_owner(owner_uid)` inspects, without
  following links, the models directory, the manifest (and its directory when it lives elsewhere) and every model file
  of the manifest. Each must be owned by `owner_uid`, must not be a symbolic link, and must have neither the group- nor
  the world-write bit. The directory is checked first: once it is root-owned and not writable by others, only root can
  replace the files checked after it. A `filename` that is not one plain file name is refused before any join.
  `verify_store_owner_for_euid(euid)` applies the check with UID 0 when `euid == 0` and does nothing otherwise.
- `crates/inference-ort/src/error.rs`: new `InferenceError::ModelStoreNotTrusted { path, detail }`.
- `crates/daemon/src/pipeline.rs`, `crates/enrollment-cli/src/service.rs`, `crates/gui/src/main.rs`: call
  `verify_store_owner_for_euid(nix::unistd::geteuid().as_raw())` between `verify_pinned()` and `verify_integrity()`.
- `packaging/soos-daemon.service`: `ReadOnlyPaths=/var/lib/soos/models`. The deeper path wins over
  `ReadWritePaths=/var/lib/soos` and `StateDirectory=`. `ConditionPathExists=` on the manifest guarantees the directory
  exists, so the mount never fails at start. The daemon never writes a model. `ReadWritePaths=` is unchanged, so the
  three contracts that pin it are untouched.
- `Docs/INFERENCE_ORT_CRATE.md` (invariant 3 reworded, new invariant 3d), `Docs/PACKAGING_AND_PROVISIONING.md` §8.1.

## 3. Tests (written first, red before the change)

- `crates/inference-ort/tests/model_store_owner_tests.rs` (MDH1–MDH7). The tests run as an ordinary user, so the
  accepting path uses the test user's own UID through `verify_store_owner(uid)`. The refusing paths use another UID,
  group- or world-write modes, symbolic links, a missing model and non-plain filenames. MDH6 checks that a non-root euid
  skips the check and that euid 0 refuses a user-owned store.
- `tests/invariants/src/model_store_contract.rs` (MDH8–MDH10): the unit directive, the call order in the three
  binaries, and the docs, ADR and walkthrough.

## 4. Residuals and out of scope

- The NixOS module keeps no read-only mount. Its `ExecStartPre` step copies the models inside the daemon sandbox, so a
  read-only mount would break the deployment. The owner check still applies there.
- The ancestors of the models directory are not checked, and `ReadWritePaths=` is not narrowed (owner decision Q1).
  A root attacker is out of the threat model (`AI/ARCHITECTURE.md`). Such an attacker could already replace
  `master.key` or the templates in the same tree.
- The check is path-based, so it has a time-of-check to time-of-use window. Only a writer that the directory check
  already excludes (root) could use it.

# Architect Spec — Supply-Chain and Repository Hygiene (security review batch 16, code part)

- **Issue**: GitHub #493 (batch 16 of the security review of 2026-11-10, tracking #477); no backlog id
- **Branch**: `chore/repo-hygiene` (GitHub-only issue: not registered in `scripts/sync_issue.py`)
- **Base**: `origin/main` `5ee31f3`
- **Owner decision of 2026-12-02**: deliver only items (1)–(4) below; server-side required checks
  on `main` (needs the organisation owner) and signed tags as the update channel (needs the
  owner's signing key) are deferred. `RUSTSEC-2026-0387` is already fixed on `main` (#652, #505
  closed).
- **Matrix**: rows RH1–RH9 (section "Component: `repo-hygiene`"); walkthrough 274.

## Scope map

| Item | Findings | Delivered here | Closes |
|---|---|---|---|
| (1) Stale repository URLs | #617 SECR-01 | every `github.com/<former owner>/soos` outside `AI/` → `soos-security/soos` | #617 |
| (2) Model hashes in the binary | #555 INFR-03 (part) | compiled `(id, sha256)` allow-list, production registries refuse any other entry; bounded manifest read; `filename` and table-key checks on the pinned path | — (stays open: unit `ReadOnlyPaths`, owner/mode checks deferred) |
| (3) Clean cargo environment | #621 SETAB-01 | ancestor `.cargo/config*` refusal, `CARGO_*`/`RUST*` stripped in both flows, wrapper pins, `--locked` kept | #621 |
| (4) Secret scan of companion shapes | #506 CISC-03 | names and content patterns for the soos-remote state, `.gitignore` entries | #506 |
| Deferred | #504, #582, #619 (accepted residuals), #554 | recorded in the ADR | — |

## (1) Repository URLs

Replace the stale namespace in: `Cargo.toml` `repository`, `crates/remote/assets/index.html`
footer, the five unit files (`soos-daemon.service`, `soos-remote.service`,
`soos-push-sender.service`, `soos-push-sender@.service`, `soos-push-sender@.socket`),
`packaging/arch/PKGBUILD`, `packaging/debian/control` (Homepage, Vcs-Git),
`packaging/rpm/soos.spec`, `scripts/build_arch.sh` (`.PKGINFO`), `scripts/sync_issue.py` `REPO`,
`scripts/pr_loop.sh` (two lines), `save.sh`. Test expectations that pin the URL
(`remote_companion_contract.rs`, `remote_cross_browser_contract.rs`, `push_sender_system_contract.rs`,
`remote_push_contract.rs`, `crates/remote/tests/config_tests.rs` accepted `vapid_subject` sample)
move to the canonical URL: the same exact-string assertions with the canonical value (contract
migration, not a weakening; each still fails on any other URL). `AI/` keeps its historical records.

New invariant `repo_hygiene_contract::test_rh1_no_stale_repository_namespace`: every tracked file
outside `AI/` and `Cargo.lock`, every `github.com/<owner>/soos…` reference has owner
`soos-security`; `scripts/sync_issue.py` sets `REPO = "soos-security/soos"`.

## (2) Compiled model-hash allow-list (`soos-inference-ort`)

New module `pinned`:

```rust
/// Embedded at build time; a deployed manifest cannot change them.
pub const PINNED_MANIFEST_SOURCE: &str = include_str!("../../../models/manifest.toml");
/// Opt-in models absent from the repository manifest (the runtime never reads the opt-in
/// file, PVA2); RH3 keeps them equal to that file.
pub const PINNED_OPT_IN_MODELS: [(&str, &str); 1] = [("minifasnet_v1se_pad", "a258…")];
pub fn pinned_model_hashes() -> Result<BTreeMap<String, String>, InferenceError>;
pub fn check_manifest_pinned(manifest: &ModelManifest) -> Result<(), InferenceError>;
```

- `pinned_model_hashes`: parses the embedded manifest and adds the opt-in constants (only `models.<key>.id` and `.sha256` are
  read; other keys ignored), requires table key == `id`, `sha256` = 64 lowercase hex, no id in
  both sources; returns id → sha256. Any defect is `ManifestNotPinned` (fail closed; also pinned
  by a unit test so a bad repository edit fails CI, not a host).
- `check_manifest_pinned` (ids in sorted order, first defect wins): table key must equal `id`;
  `filename` must be exactly one `Component::Normal` (no `/`, `.`, `..`, empty, absolute);
  `id` must be in the allow-list; `sha256` must equal the pinned value (ASCII case-insensitive, the
  same comparison as `read_verified_model`). A manifest that is a subset of the allow-list is
  accepted (tests and partial deployments), an entry outside it is refused.
- New error variant `InferenceError::ManifestNotPinned { id: String, detail: String }` (no hash
  of the deployed manifest is echoed beyond the id and a fixed reason).
- `ModelRegistry::verify_pinned(&self)`: `check_manifest_pinned(self.manifest())`;
  `ModelRegistry::new` / `with_manifest` keep their behaviour (synthetic-model tests).
  Revision after the first invariant run: a `new_pinned` constructor would remove the
  `ModelRegistry::new(` call that the immutable SORT-S4 contract orders after the CPU provider
  check, and embedding `optional_models.toml` would break PVA2 ("no runtime crate reads the
  optional file"); the separate call and the opt-in constant satisfy both.
- `ModelManifest::from_file` bounds the read: `MAX_MANIFEST_BYTES = 64 * 1024`, a larger file is
  `ManifestIo` with `InvalidData` (read through `take(MAX + 1)`).
- Production callers call `registry.verify_pinned()?` right after `ModelRegistry::new` and before `verify_integrity`: `soos-daemon` `initialize_pipeline`, `soos-enroll`
  `build_real_pipeline`, `soos-gui` `main`.
- The optional PAD member (#212) stays opt-in: its pinned hash is a constant equal to its
  `models/optional_models.toml` entry (verifier caveat: allow-list, not byte equality).
- `Docs/INFERENCE_ORT_CRATE.md` corrects the overstatement: the hash anchor is the binary.

## (3) Clean cargo environment (`scripts/setup.sh`)

- `check_cargo_config_ancestors` (preflight, next to `check_target_dir_owner`, before any
  package, toolchain or build step): for the checkout and every ancestor up to `/`, a
  `.cargo/config` or `.cargo/config.toml` (any file type, symlinks included) is refused with
  `preflight_fail`, naming the path; the one exception is the build user's own
  `${BUILD_HOME}/.cargo` (cargo reads it as `$CARGO_HOME` anyway) when that directory and file
  are owned by the build user (or root) and not group/other-writable.
- `as_build_user` (both flows): the root flow keeps its `env -i` allow-list; the non-root flow
  removes every inherited `CARGO_*` and `RUST*` variable (`env -u`), so `RUSTFLAGS`,
  `CARGO_BUILD_TARGET`, `CARGO_HOME`, `RUSTUP_TOOLCHAIN`, `RUSTC_WRAPPER` … never reach the
  build; both flows set `RUSTC_WRAPPER=` and `RUSTC_WORKSPACE_WRAPPER=` (empty overrides any
  config wrapper — checked against real cargo); setup passes `CARGO_TARGET_DIR` explicitly.
- `--locked` unchanged.
- Residual (ADR): an ancestor writable by another account (e.g. `/tmp`) could create a config
  after the check; refusing such ancestors is deferred (it would refuse every checkout below
  `/tmp`, the existing harnesses included).

Tests (setup harness of `setup_contract.rs`, new SET rows): a `.cargo/config.toml` in the
checkout → exit 2, path named, no cargo/sudo/runuser call, nothing written; a non-root run with
`RUSTFLAGS`, `CARGO_HOME`, `RUSTUP_HOME` set → the build sees them empty; static: the build line
keeps `--locked` and the wrappers are pinned in both branches.

## (4) Secret scan (`scripts/secret_scan.sh`, `.gitignore`)

- Name rule: `remote-push.json|remote-passkeys.json|remote-passkeys-seen.json|remote-alerts.json|remote-network.json|enroll-code`
  (not `remote.toml`: tracked fixtures under `tests/fixtures/setup/`).
- Content patterns: `Tailscale auth key|tskey-[a-z]+-[A-Za-z0-9]{8,}` and
  `VAPID private key|"vapid_private_key"[[:space:]]*:`.
- `.gitignore`: the same state-file names.
- Test (`repo_hygiene_contract`): a temporary git repository stages each name, a VAPID-key line,
  a Tailscale-key line → `--staged` exits 1; a copy of `tests/fixtures/setup/remote.toml` → exit 0.
  Test strings are assembled at run time so the committed test does not trip the scan.

## Invariants touched

No PAM, IPC, camera or unsafe change. Fail-closed: an unpinned model entry stops the daemon,
`soos-enroll` and `soos-gui` before any session (password fallback). No new dependency.

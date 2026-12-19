# Architect Spec — Pure Locate Types and Extraction of `soos-companion-audit` From `soos-remote` (GitHub #671)

Status: implemented on `chore/remote-extract-config-audit` (ADR 2026-12-19 "Pure Locate Types in `soos-locate-types`
and Extraction of `soos-companion-audit` From `soos-remote`", walkthrough 457). Parent spec:
`AI/architect_spec_split_remote_daemon.md` (rules of section 5 apply unchanged). Owner decision 2026-12-19 on LOC-S1:
move the pure `soos-locate` types into a small I/O-free crate re-exported at the old paths, keep LOC-S1 for
`soos-locate` itself, add an invariant that the types crate has no I/O dependency, then move `config.rs` and/or
`audit.rs` out of `soos-remote`. The open points were decided under the owner's standing instruction for #671: the
safest option, smallest change, no behaviour change.

## 1. Problem

At `cf47be97` `crates/remote/src` holds 18,431 lines (`wc -l` of every `*.rs`). ADR 2026-12-19 "Extraction of
`soos-companion-identity` From `soos-remote`" found its two next cuts, `config.rs` (1,392 lines) and `audit.rs`
(1,017), blocked by LOC-S1 (only `soos-remote` may depend on `soos-locate`) because they name
`soos_locate::LocateMode` and `soos_locate::LocateOutcome`.

## 2. The types crate

`crates/locate-types` (`soos-locate-types`, business crate, `#![forbid(unsafe_code)]`, one file) takes, verbatim
with their doc lines, `LocateMode`, `LocateError` and `LocateOutcome` out of `crates/locate/src/lib.rs`. Two
adaptations at the boundary, no behaviour change:

- `LocateOutcome::of` becomes generic over the success value (`&Result<T, LocateError>`), so the crate never names
  `Fix`; its only caller passes `&Result<Fix, LocateError>` unchanged and the mapping is the same.
- `impl From<GateRefusal> for LocateOutcome` stays in `soos-locate` next to the gate (allowed by the orphan rule:
  `GateRefusal` is local there).

Two intra-doc links to `LOCATE_DEADLINE_MS` and `LOCATE_MIN_INTERVAL_MS`, which stay in `soos-locate`, become plain
code text. `soos-locate` re-exports the three enums (`pub use soos_locate_types::{LocateError, LocateMode,
LocateOutcome};`). Dependencies: `thiserror` only. `Fix`, `GateRefusal`, the gate, the source seam, the GeoClue2
adapter, the mock and every constant stay in `soos-locate`, which keeps LOC-S1 (only `soos-remote` depends on it).

## 3. Candidates for the companion cut

| Candidate | `src/` lines | Verdict |
|---|---:|---|
| `audit.rs` | 1,017 | **chosen**: after section 2 its outside reads are `PathClass` (`soos-companion-identity`), `PasskeySetChange` (`soos-companion-credentials`), `soos_intruder::{ArmSource, ThresholdSource}` and `LocateOutcome` (`soos-locate-types`); no crate constant, no `pub(crate)` item, no tokio |
| `config.rs` | 1,392 | stays (owner decision 2026-12-19: the Android pin is not moved): besides `LocateMode` it reads about 30 crate constants of `crates/remote/src/lib.rs`, among them `BUILT_IN_ANDROID_CERT_FINGERPRINT` and `ANDROID_APP_PACKAGE` (`AndroidAppConfig::built_in`). The fingerprint is the release-signing pin: `scripts/android_release_fingerprint.sh`, `scripts/setup_android_app.sh`, `Docs/RELEASING.md` section 2.7 and the release-signing and setup contracts read it from `crates/remote/src/lib.rs`. Moving it would change the owner's release procedure; `scripts/setup.sh` (owned by another open branch) also names `config.rs` in a comment |
| one crate for both | — | rejected: the two are different domains (the `remote.toml` file and its validation; the audit log lines), they share no item, and their dependency sets differ (`nix`, `serde`, `toml` against `tracing`) |

## 4. Cut

`crates/companion-audit` (`soos-companion-audit`, business crate) takes `audit.rs` whole as its module `audit`; only
its `use` lines change (`crate::identity::PathClass`, `crate::passkey_watch::PasskeySetChange` and
`soos_locate::LocateOutcome` become the extracted crates' paths). `soos_remote` re-exports it
(`pub use soos_companion_audit::audit;`). Every callsite keeps the literal target `soos_remote::audit` (log filter and
journal output unchanged); the `module_path!()` and `file!()` metadata now name the new crate, which the service's
`tracing_subscriber::fmt` output never prints.

No suite moves: `log_filter_tests` checks the companion's own service filter, and every other suite that observes an
audit line drives the server harness (spec rule 4 moves pure suites of the moved module only).

## 5. Invariants touched

- Business crates: both new crates carry `#![forbid(unsafe_code)]` and join `test_business_crates_forbid_unsafe_code`.
- LOC-S11 (new): the types crate has no I/O dependency (`thiserror` only, no feature, dev or build table), never
  touches a file, the environment, the network, a process or a logger, defines exactly the three enums and no
  coordinate type; `soos-locate` re-exports them and defines none again.
- SPL24 (new): `audit` moved whole and re-exported, single module, no constant, no callsite or target defined again in
  the family, every callsite keeps the target `soos_remote::audit`, no tokio, process, bus, `soos_remote::`,
  `soos_locate::`, file, socket, spawn, environment or wall clock, exact `[dependencies]`, no test target, single
  dependent.
- SPL1–SPL4: the audit crate joins `EXTRACTED`, `REMOTE_SOOS_DEPS`, `REMOTE_FAMILY_SRC_DIRS` and the planted fixture.
- Planned Contract Migrations (same property, new owner): LOC-S1 (the types crate is a sixth dependency of
  `soos-locate`; the consumer scan matches the exact key `soos-locate`), LOC-S3 (the no-data enums are read from the
  types crate), LOC-S5 (files naming the identifier `soos_locate`, word-bounded, and the audit file naming `soos_locate_types` checked
  separately; the `locate_request` signature names `soos_locate_types::LocateOutcome`), SPL22 and SPL23 (the audit
  crate is a further dependent of `soos-companion-credentials` and `soos-companion-identity`), IA1b (the audit crate
  is a consumer of `soos-intruder`), RBS-S6 and RMC-S4 (a new allowed soos dependency of the companion, held to the
  same forbidden list), and the audit path of RCAT, ROA-S3, RMC-S25, RNG-S11, RLC-S3 and RMC-S37.

## 6. Acceptance

`soos-locate` and `soos-remote` keep every test with assertions unchanged; `cargo test -p soos-invariants` is green;
`crates/remote/src` is about 17,415 lines.

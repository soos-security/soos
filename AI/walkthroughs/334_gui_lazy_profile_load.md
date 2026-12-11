# Walkthrough 334 — No administrator prompt when soos-gui starts

- **Date**: 2026-12-11
- **Issue**: GitHub #553 (review finding GUI-08, severity INFO, tracking #477; no backlog id), part A — **Branch**: `fix/gui-polkit-profiles-prompt`
- **Matrix criteria**: GLP1–GLP6
- **Follow-up**: GitHub #758 (part B: dedicated `org.soos.*` polkit actions and `soos-admin face|presence` subcommands)

## 1. Context

In Polkit mode (any non-root launch without `--dev-store`) the `SoosApp` constructor called `refresh_profiles()`,
which submitted `PrivilegedAction::ListProfiles`, i.e. `pkexec /usr/bin/soos-enroll list --format json`. So every
launch showed the generic "run a program as the super user" administrator dialog before the user did anything. That
trains users to type the administrator password into the generic `org.freedesktop.policykit.exec` dialog, which
same-uid malware can raise at the same moment. The owner split the issue (Q1): part A, the lazy load, now; part B,
dedicated polkit actions, in #758. The load trigger is the first open of the Profiles tab (Q2), which is not the
opening tab.

## 2. Change

- `crates/gui/src/profiles_load.rs` (new, pure): `ProfilesLoadGate` records whether a load was requested and whether a
  list was received. `take_first_open(profiles_tab_shown)` returns `true` exactly once, on the first frame showing the
  Profiles tab with nothing requested or listed, so a dismissed dialog is never repeated on its own.
  `save_needs_confirmation(uid, Option<&[u32]>, armed)` keeps the #547 rule with a known list and, with no list yet,
  makes the first Save warn and the second (armed) click proceed.
- `crates/gui/src/app.rs`: the constructor no longer calls `refresh_profiles()`; a root or `--dev-store` session still
  reads its local store there (no prompt). `ui()` calls the gate after polling outcomes; `refresh_profiles` notes the
  request; a received list (Polkit answer or local store) notes the list. `save_enrollment` uses
  `save_needs_confirmation` and, when the list is unknown, says the profiles are not loaded yet.
- `crates/gui/src/app/capture.rs`: the README capture app starts with a listed gate, so its fixed Profiles scene never
  submits a load to its refusing executor.
- `Docs/GUI_APPLICATION.md` "No administrator prompt at start-up"; ADR 2026-10-13 amendment of 2026-12-11.

Without the Save change, a user going straight to Guided Enrollment in Polkit mode would have overwritten an existing
template without the "Replace" confirmation of #547, because an unloaded list looked empty. Asking for the list at Save
time would have added a second prompt, so an unknown list is treated as "may be enrolled" instead.

Residuals: every privileged GUI operation still uses the generic dialog until #758; if the privileged runner is busy
at the first open, the load is not retried (the Profiles tab shows why and Refresh loads it); in Polkit mode the live
verification combo lists no profile until the Profiles tab was opened (it already needed a readable local template).

## 3. Tests

`crates/gui/tests/profiles_lazy_load_tests.rs` (new, 6 tests). The red phase was the missing `profiles_load` module;
the issue's regression is `test_glp5_constructor_submits_no_privileged_action` (the constructor body names no
privileged submission). `SoosApp::new` needs an `eframe::CreationContext` and spawns threads, so the constructor and the
wiring (GLP5, GLP6) are source contracts, as in `enrollment_target_tests.rs`; the gate and the Save rule (GLP1–GLP4)
are behavioral.

## 4. Verification

`cargo fmt --all -- --check`, `cargo clippy -p soos-gui --all-targets --all-features -- -D warnings`,
`cargo test -p soos-gui --all-features` and `cargo test -p soos-invariants --all-features`; the full workspace gate
runs in the pull request CI.

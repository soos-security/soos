# Walkthrough 363 — soos-gui desktop entry, AppStream metainfo and icon

- **Date**: 2026-12-12
- **Issue**: GitHub #361 (umbrella "distribution packaging"), slice 4 "ship soos-remote, push sender and soos-gui
  desktop/AppStream metadata", first part — **Branch**: `feat/packaging-release-artifacts`
- **Owner decisions**: no section for #361 in the decisions of 2026-12-10. Owner answers on the issue: the maintainer
  identity is the `soos-security` organization (2026-10-12); nothing is published (2026-10-21). The rest was decided
  under the owner's standing instruction (safest option, smallest change).
- **ADR**: 2026-12-12 "Desktop Entry and AppStream Metadata for soos-gui"
- **Matrix criteria**: DSK1–DSK9

## 1. Context

Slices 1 (system ONNX Runtime, #375) and 2 (tarballs, release dry run and draft-only release workflow, #444, #716)
of #361 are merged. Slice 3 (a `soos-models` package) waits for owner question 3 on #361 (redistributing the
weights). Slice 4 asks the packages to ship `soos-remote` and the push sender, and to make `soos-gui` visible in
app launchers and software centres. The push sender is already packaged. No package installed a `.desktop` entry,
AppStream metadata or an icon, so `soos-gui` had no launcher, and on Wayland its window had no app id the shell could
match to anything.

## 2. Change

- `packaging/desktop/` (new), three files named after the app id `io.github.soos_security.soos`:
  - `.desktop`: `Exec=soos-gui`, `Icon=` and `StartupWMClass=` set to the app id, `Terminal=false`,
    `Categories=System;Security;`.
  - `.metainfo.xml`: one `desktop-application` component (`CC0-1.0` metadata, `AGPL-3.0-or-later` project license,
    launchable, `<provides><binary>soos-gui`, OARS 1.1, developer `io.github.soos_security`, three README screenshots
    from `main`, homepage and issue tracker).
  - `.svg`: the brand icon of `Icon_logo.svg` (same shapes and colours as the window icon).
- `crates/gui`: `brand::APP_ID`, and `main.rs` sets it with `ViewportBuilder::with_app_id` (Wayland app id and X11
  class).
- Recipes: `packaging/arch/PKGBUILD`, `packaging/rpm/soos.spec` (install and `%files`) and `nix/package.nix` install
  the three files under `share/applications`, `share/metainfo` and `share/icons/hicolor/scalable/apps`.
- `scripts/install.sh` (the Debian package's install step and source installs) installs them under
  `<prefix>/share`, journaled, refusing a symbolic link on the way; `scripts/uninstall.sh` removes exactly these three
  files, never through a link, and in a staging tree also the directories they emptied.
- `scripts/validate_desktop_metadata.sh` (new) and the CI job `desktop-metadata` (ubuntu-24.04, in `CI Success`):
  `desktop-file-validate` and `appstreamcli validate --strict --no-net`.
- Tests: `tests/invariants/src/desktop_metadata_contract.rs` (DSK1–DSK9) and
  `crates/gui/tests/brand_layout_tests.rs::test_dsk6_app_id_is_a_valid_reverse_dns_id`.
- Docs: `Docs/PACKAGING_AND_PROVISIONING.md` §7.6, `Docs/RELEASING.md` §2.3 (the release pull request adds the
  `<release>`), the ADR and the matrix rows.

## 3. Design notes

- **Why an underscore**: `appstreamcli validate --strict` refuses a hyphen in a component id
  (`cid-rdns-contains-hyphen`), and Flathub writes `soos-security` as `soos_security` too.
- **Why the window sets the id**: without an app id, GNOME and KDE cannot tie the window to the entry and show a
  generic icon in the dock and task switcher; `StartupWMClass` does the same for X11.
- **No elevation in the entry**: `Exec=pkexec soos-gui` would run the whole GUI as root. The privileged steps stay
  inside the GUI through `pkexec` and the `org.soos.*` polkit actions.
- **Releases follow the changelog**: 0.1.0 is still `Unreleased`, so the metainfo has no `<releases>` (only a
  pedantic hint for `appstreamcli`). DSK5 forces the release pull request to add the dated release.
- **Screenshots**: the metainfo points at the README images on `main`; DSK3 checks each one exists in the tree, so a
  renamed screenshot breaks the build instead of the software centre page. CI validates with `--no-net`, so no URL is
  fetched.
- **Icon cache**: package managers refresh the hicolor cache with their own triggers. The scripts never run
  `gtk-update-icon-cache` on the host.

## 4. Deferred (still open in #361)

- `soos-remote` and its user unit in the packages: the unit runs `%h/.local/bin/soos-remote` with a drop-in that
  pins the configuration path (#533), so a packaged `/usr/lib/systemd/user` unit needs its own path and migration
  design, and it would put the Internet-facing companion into every package install. It stays the per-user
  `scripts/install_remote.sh` opt-in.
- The "no maintainer script enables anything" invariant proposed by #361: `packaging/debian/postinst` runs
  `pam-auth-update --package --enable soos soos-notify` and `systemctl enable soos-daemon.service` today. Changing
  the Debian behaviour needs an owner decision.
- The other slices: `soos-models` package (owner question 3), AUR/COPR/PPA/OBS recipes, reproducibility job,
  package-based `tests/distro`, and the owner-only account and signing steps.

## 5. Verification

- `cargo test --locked -p soos-invariants --all-features` (DSK1–DSK9 and every existing contract).
- `cargo test --locked -p soos-gui --all-features --test brand_layout_tests`.
- `scripts/validate_desktop_metadata.sh` locally (desktop-file-utils 0.29, AppStream 1.2.3): valid, one pedantic hint
  (`releases-info-missing`).
- `cargo fmt --all -- --check`; `cargo clippy --locked -p soos-gui -p soos-invariants --all-targets --all-features
  -- -D warnings`.

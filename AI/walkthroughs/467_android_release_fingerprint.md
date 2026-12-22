# Walkthrough 467 — The owner's Android release key is pinned

- **Date**: 2026-12-22
- **Issue**: GitHub #735 (owner checklist item 8 of `Docs/RELEASING.md` §3) — **Branch**: `feat/android-release-fingerprint`
- **ADR**: 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install", amendment of 2026-12-22
- **Matrix criteria**: ATW12 (new); SPP2–SPP4 and ATW7 still hold

## 1. Problem

`BUILT_IN_ANDROID_CERT_FINGERPRINT` (`crates/remote/src/lib.rs`), the default of the `[android]` table, was the
all-zero placeholder. No released APK could match it: Chrome showed the app with an address bar, the `android-apk`
job of `release.yml` failed before any build (`scripts/android_release_fingerprint.sh` exits 1 on the placeholder),
and `scripts/setup_android_app.sh` skipped every USB install.

## 2. Owner decision (2026-12-22)

The owner created the dedicated release key outside the repository (`~/soos-android.jks`, alias `soos`, EC P-256,
DN `CN=soos`). `apksigner verify --print-certs` on the APK it signed prints the certificate SHA-256
`c6f055c6fb07ae6c043d19ea5396d5e7a3898b4a59a32b1cc2226ee254e80f1d`. That value becomes the constant.

## 3. Change

- `crates/remote/src/lib.rs`: the constant holds the 32 bytes; its comment records the owner decision and points to
  `Docs/RELEASING.md` §2.7 (still required by ATW7).
- Docs: `Docs/RELEASING.md` §2.7 ("The fingerprint", the CI job's step 2) and §3 item 8, `Docs/REMOTE_COMPANION.md`
  §2o and its residual risks, `Docs/PACKAGING_AND_PROVISIONING.md` and `Docs/CI_CD_AND_SECURITY.md` name the
  pinned key instead of a placeholder pending the owner.
- The placeholder refusals stay: the fingerprint script still exits 1 and the setup helper still skips on an
  all-zero source.

## 4. Tests

- `soos-remote::android_app_tests::test_atw12_built_in_fingerprint_is_the_owner_release_key`: the constant equals
  the exact fingerprint and the built-in `assetlinks.json` names it in `AA:BB:..` form.
- `soos-invariants::android_release_signing_contract::test_atw12_fingerprint_script_prints_the_owner_release_key`:
  the script exits 0 on the real checkout and prints the 64 hex digits.
- `soos-invariants::android_release_signing_contract::test_atw12_pinned_key_is_documented`: §2.7, §3 item 8, the
  ADR amendment, the matrix row, this walkthrough and the companion pages.
- **Owner-authorized migration (2026-12-22, given directly by the owner)** of
  `soos-invariants::setup_user_phase_contract::test_spp_usb_install_only_of_a_verified_apk`: its placeholder case
  fed the real `lib.rs` to the helper, which can no longer be a placeholder. The case now uses a synthetic
  `[0; 32]` source with the same expected skip and nothing fetched, and a new assertion requires the real checkout
  to read as pinned: with one signer equal to the owner's certificate, the APK is installed. Nothing else in the
  test changed, so no check got weaker.

## 5. Still the owner's

The four secrets `SOOS_ANDROID_KEYSTORE_B64`, `SOOS_ANDROID_KEYSTORE_PASSWORD`, `SOOS_ANDROID_KEY_ALIAS` and
`SOOS_ANDROID_KEY_PASSWORD` of the environment `release` (`Docs/RELEASING.md` §2.7 step 3), and an offline backup of
the keystore and its passwords. Until the secrets are set the `android-apk` job writes a notice and attaches no APK.
The hardware check ATW9 can now run against the first signed release.

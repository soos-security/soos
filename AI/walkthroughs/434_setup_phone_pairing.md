# Walkthrough 434 — Setup Pairs the Phone and Installs the Android App Over USB

- **Date**: 2026-12-18
- **Issue**: GitHub #707 and #735 (owner decisions of 2026-12-13) — **Branch**: `feat/setup-phone-pairing`
- **ADR**: 2026-12-18 "Setup Exposes the Phone Companion Through Tailscale", item (7) (OD-Q3) amended
- **Docs**: `README.md` (setup), `Docs/PACKAGING_AND_PROVISIONING.md` §3.0, `Docs/REMOTE_COMPANION.md` §2o
- **Matrix criteria**: STX24 (amended), SPP1–SPP6 (new)

## 1. Context

The owner wants one command, `./scripts/setup.sh`, to give any user the PC side and the phone app. Until now
an interactive run ended with `soos-remote enroll-code`: the user typed a code on the phone and still had to
find the Android app. `soos-remote phone` (GitHub #735 PR 3) already draws the pairing QR code.

## 2. Design

- **`show_phone_pairing`** replaces `show_enroll_code`. Guards are unchanged (interactive, no `--yes`, local
  seat, companion OK, Tailscale running with our serve handler). It prints the phone steps (VPN on, scan, **Open
  in the soos app**, VPN off) and runs `"${BIN_DIR}/soos-remote" phone` with no pipe, redirection or
  substitution, so the code reaches the terminal only. `enroll-code` is now only printed, in the fallback line
  and in the companion guide.
- **`install_android_app_usb`** runs first, under the interactive, local-seat and companion guards only.
  Without an `adb` already on `PATH`, or as root, it does nothing. Otherwise it starts the new helper
  `scripts/setup_android_app.sh install`, and a failure of the helper never fails setup. The helper keeps the
  rule of SET3: `setup.sh` itself never downloads anything, and `curl` appears only in the helper. The helper has
  its own `REQUIRED_TOOLS` (`adb`, `apksigner`, `sha256sum`, all optional), and SDP2/SDP3 now check it as well.
  This extends those checks and weakens nothing.
- **The helper.** `usb_phone` reads `adb devices -l` (10 s) and accepts exactly one authorized device with a
  `usb:` field and a plain serial. `pinned_fingerprint` parses `BUILT_IN_ANDROID_CERT_FINGERPRINT` from
  `crates/remote/src/lib.rs` with the rules of `scripts/android_release_fingerprint.sh` (that script is not on
  `main` yet). Return 1 means the all-zero placeholder and return 2 an unreadable constant. Without `apksigner`,
  the helper stops before any download: the APK signature block is never parsed in bash, because correctness
  comes before coverage. `download` fetches into a `mktemp -d` directory with `curl -q --proto =https
  --proto-redir =https --tlsv1.2 --fail --max-time 120 --max-filesize` (32 MiB for the APK, 4 KiB for the
  checksum), then checks the size again. The SHA-256 must match the release `.sha256` file.
  `apksigner verify --print-certs` must report one `Signer #1` digest equal to the pinned one. Only then does
  `adb -s <serial> install -r` run (180 s). Every failure is one `[SKIP] android app:` line, the exit status
  is 0, and the private directory is always removed.
- **Funnel N follow-up (#855).** The plan is made before the y/N answer. An N now turns an `already done`
  action into `rewrite` and clears `UNITS_CURRENT`, so `allow_funnel = false` is really written.
- **Exit 6 in `soos-setup` (#854).** `SetupOutcome::PamRolledBack` has its own summary, and a retry makes
  sense. `failure_step` uses the report, as `Failed` does.

## 3. Tests

- `test_stx_b18_pairing_qr_only_when_guarded` runs the function under util-linux `script`. Its stub prints
  `QR-SENTINEL-7731` only when its stdout is a terminal. Through a pipe the sentinel never appears.
- `test_spp1_setup_starts_the_helper_only_with_adb` covers the setup.sh side.
  `test_spp_usb_install_only_of_a_verified_apk` runs the helper from a scratch checkout with stubs for `adb`,
  `curl` and `apksigner` and a restricted `PATH`, so the host `adb` never runs. It covers the success path,
  every skip and the usage error.
- `test_stx_b17_first_funnel_exposure_asks_y_n` gains the `already done` → `rewrite` case.
  `test_stw7b_exit_6_maps_to_pam_rolled_back` is new.

Assertion changes (old → new):

- U1 (M16): "exactly one executed `enroll-code`, in `show_enroll_code`" → "`enroll-code` only quoted, exactly
  one executed `"${BIN_DIR}/soos-remote" phone`, in `show_phone_pairing`, same guards".
- STX24: stub `enroll-code` printing `CODE-424242` anywhere → stub `phone` printing a sentinel only on a pty,
  with "Scan the QR code below" in the steps.
- STW7: `(Some(6), Unknown, false)` → `(Some(6), PamRolledBack, true)`, and 10 → 11 distinct summaries.

## 4. Limits

No GitHub release carries `soos-android.apk` yet, and the pinned fingerprint is still the placeholder. Until both
exist, every USB install is skipped with "not pinned yet". Hosts without `apksigner` always skip. A phone that
already has an app signed with another key needs it uninstalled first: `adb` refuses, and setup reports it.

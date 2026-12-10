# Walkthrough 312 — Android app as a Trusted Web Activity shell (decision and spec)

- **Date**: 2026-12-11
- **Issue**: GitHub #735 (epic), PR 1 of 4 — **Branch**: `feat/android-twa-spec`
- **Matrix criteria**: ATW1 (ATW2–ATW8 planned for PRs 2–4); ADR 2026-12-11 "Android App as a Trusted Web Activity
  Shell With a One-QR Install"

## 1. Context

A read-only mapping of `android/` (2026-12-11) found 2,806 Kotlin lines duplicating `crates/remote/assets/app.js`,
held byte-equal by five invariant files; the app lacked unlock, camera, push, ring and lost mode, its only exclusive
feature was the heartbeat, and installation took about 17 manual steps with a debuggable APK. The owner asked for a
full refactor, "simple, not over-engineered, functional and efficient", "best optimized and least messy", with a
simpler install, and chose: TWA shell plus heartbeat, prebuilt owner-signed APK, tailnet plus Funnel, QR pairing.

## 2. Content

- `AI/architect_spec_android_twa.md`: target app (four or five files, under 400 Kotlin lines), the full-screen
  limit over a tailnet-only PC, the heartbeat switch carried by the web app, server changes (assetlinks relation,
  removed Android login origin, default fingerprint), `soos-remote phone`, distribution, the invariant migration and
  the four-PR delivery.
- `AI/DECISIONS.md`: the ADR, superseding item (1) of ADR 2026-10-13 and recording the owner-approved retirement of
  the native-feature invariants.
- `AI/VERIFICATION_MATRIX.md`: component `android-twa`, ATW1 verified, ATW2–ATW8 pending.

Plan evaluation: round 1 REVISION_REQUIRED (F1–F12: custom-scheme QR, silent re-pairing, heartbeat switch, release
path, missing files, `[android]` meaning, heartbeat facts, launcher, minSdk, code lifetime, reproducibility,
housekeeping) led to revision 2; round 2 APPROVED with minor notes N1–N11, folded into revision 3.

No code changes in this PR.

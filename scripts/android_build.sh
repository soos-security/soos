#!/usr/bin/env bash
# =============================================================================
# scripts/android_build.sh — Build and test the soos Android app
# =============================================================================
# GitHub #735, ADR 2026-12-11 "Android App as a Trusted Web Activity Shell With
# a One-QR Install" (PR 4: release APK). Needs a JDK 17 and the Android SDK
# (ANDROID_HOME); never installs either. The Gradle distribution is the one
# pinned in android/gradle/wrapper/gradle-wrapper.properties: it is downloaded
# over HTTPS and refused unless its SHA-256 equals distributionSha256Sum. No
# gradlew and no wrapper jar are committed. No signing key is ever read: the
# release APK is unsigned, and the owner signs it outside the repository
# (Docs/RELEASING.md section 2.7).
#
# Usage: scripts/android_build.sh [verify|bootstrap|ci|release [<sha256>]|version]
#   verify     (default) unit tests, lint and the unsigned release APK with
#              Gradle dependency verification strict (every artifact must match
#              android/gradle/verification-metadata.xml)
#   bootstrap  same tasks, but (re)writes the SHA-256 verification metadata
#              (trust on first use: review the diff before committing it)
#   ci         verify, then the mandatory release APK checks (permissions, not
#              debuggable, application id and version); writes apk_sha256 to
#              $GITHUB_OUTPUT; when the metadata lists no component, writes it,
#              records bootstrap=true in $GITHUB_OUTPUT and FAILS so that an
#              unverified build never passes
#   release    rebuilds the unsigned release APK from clean (strict), runs the
#              same APK checks and prints its SHA-256 (also to
#              $GITHUB_STEP_SUMMARY); with <sha256>, fails unless the APK has
#              exactly that SHA-256 (the reproducibility check of CI and of the
#              owner before signing)
#   version    prints the versionName and versionCode derived from
#              [workspace.package] version of Cargo.toml and exits
#
# versionCode = major * 10000 + minor * 100 + patch, so each part of the
# workspace version must be at most 99 (refused otherwise, exit 1).
#
# Exit codes: 0 success, 1 failure (including a bootstrap run in ci mode and a
#             SHA-256 mismatch in release mode), 2 usage error.
# =============================================================================

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
readonly ROOT
readonly ANDROID_DIR="${ROOT}/android"
readonly PROPS="${ANDROID_DIR}/gradle/wrapper/gradle-wrapper.properties"
readonly METADATA="${ANDROID_DIR}/gradle/verification-metadata.xml"
readonly CACHE="${SOOS_ANDROID_CACHE:-${HOME}/.cache/soos-android}"
readonly TASKS=(testDebugUnitTest lintDebug assembleRelease)
readonly BUILD_TOOLS_VERSION="35.0.0"
# The only APK this script builds: the unsigned, non-debuggable release build.
readonly APK="${ANDROID_DIR}/app/build/outputs/apk/release/app-release-unsigned.apk"
readonly APP_ID="org.soos.remote"
# Bound of every part of the version (versionCode = major*10000 + minor*100 + patch).
readonly MAX_VERSION_PART=99
# The only permissions the merged manifest may request: the four of the
# heartbeat (ACCESS_NETWORK_STATE for the validated-network check, INTERNET for
# the probe, POST_NOTIFICATIONS for its runtime-prompted alerts,
# RECEIVE_BOOT_COMPLETED for the persisted job and, since GitHub #913, the
# proximity token's resume receiver), the
# four of the proximity token approved by the owner on GitHub #682
# (BLUETOOTH_ADVERTISE for the advertising, BLUETOOTH_CONNECT for the GATT
# server, FOREGROUND_SERVICE and FOREGROUND_SERVICE_CONNECTED_DEVICE for its
# connectedDevice foreground service), USE_BIOMETRIC for the tap unlock's
# BiometricPrompt (owner decision on GitHub #684, 2026-12-20), CAMERA for the
# pairing scan, asked only when the user taps Scan (owner decision on GitHub
# #899, 2026-12-22) and the
# signature-level receiver permission androidx.core declares for the app itself. Any other permission,
# from a library included, fails the build. Pinned by
# soos-invariants::android_twa_contract and android_proximity_contract.
readonly ALLOWED_PERMISSIONS=(
    "android.permission.ACCESS_NETWORK_STATE"
    "android.permission.INTERNET"
    "android.permission.POST_NOTIFICATIONS"
    "android.permission.RECEIVE_BOOT_COMPLETED"
    "android.permission.BLUETOOTH_ADVERTISE"
    "android.permission.BLUETOOTH_CONNECT"
    "android.permission.FOREGROUND_SERVICE"
    "android.permission.FOREGROUND_SERVICE_CONNECTED_DEVICE"
    "android.permission.USE_BIOMETRIC"
    "android.permission.CAMERA"
    "org.soos.remote.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION"
)

fail() {
    echo "[FAIL]  android_build: $*" >&2
    exit 1
}

usage() {
    echo "usage: scripts/android_build.sh [verify|bootstrap|ci|release [<sha256>]|version]" >&2
    exit 2
}

MODE="${1:-verify}"
EXPECTED_SHA=""
case "$MODE" in
    verify|bootstrap|ci|version) [[ $# -le 1 ]] || usage ;;
    release)
        [[ $# -le 2 ]] || usage
        EXPECTED_SHA="${2:-}"
        # A second argument given explicitly (even empty) must be a SHA-256: an empty value
        # would otherwise skip the comparison silently.
        if [[ $# -eq 2 && ! "$EXPECTED_SHA" =~ ^[0-9a-f]{64}$ ]]; then
            echo "android_build: the expected SHA-256 must be 64 lower-case hex digits" >&2
            exit 2
        fi
        ;;
    *) usage ;;
esac

# The version of the app is [workspace.package] version of Cargo.toml (spec section 3.6).
workspace_version() {
    local line section=""
    while IFS= read -r line || [[ -n "$line" ]]; do
        if [[ "$line" =~ ^[[:space:]]*\[ ]]; then
            section="${line//[[:space:]]/}"
            continue
        fi
        if [[ "$section" == "[workspace.package]" \
                && "$line" =~ ^version[[:space:]]*=[[:space:]]*\"([^\"]*)\"[[:space:]]*$ ]]; then
            printf '%s' "${BASH_REMATCH[1]}"
            return 0
        fi
    done < "${ROOT}/Cargo.toml"
    return 1
}

VERSION_NAME="$(workspace_version)" || fail "no [workspace.package] version in Cargo.toml"
[[ "$VERSION_NAME" =~ ^(0|[1-9][0-9]?)\.(0|[1-9][0-9]?)\.(0|[1-9][0-9]?)$ ]] \
    || fail "version ${VERSION_NAME} is not MAJOR.MINOR.PATCH with every part at most ${MAX_VERSION_PART}"
VERSION_CODE=$(( BASH_REMATCH[1] * 10000 + BASH_REMATCH[2] * 100 + BASH_REMATCH[3] ))
[[ "$VERSION_CODE" -ge 1 ]] || fail "version ${VERSION_NAME} gives no positive versionCode"
readonly VERSION_NAME VERSION_CODE
readonly GRADLE_VERSION_ARGS=("-Psoos.versionName=${VERSION_NAME}" "-Psoos.versionCode=${VERSION_CODE}")

if [[ "$MODE" == version ]]; then
    printf 'versionName=%s versionCode=%s\n' "$VERSION_NAME" "$VERSION_CODE"
    exit 0
fi

property() {
    local key="$1" line
    line="$(grep -E "^${key}=" "$PROPS" | head -n 1)" || fail "${key} missing in ${PROPS}"
    # Java properties escape ':' as '\:'.
    printf '%s' "${line#*=}" | sed 's/\\:/:/g'
}

URL="$(property distributionUrl)"
SHA="$(property distributionSha256Sum)"
[[ "$URL" =~ ^https://services\.gradle\.org/distributions/gradle-[0-9]+\.[0-9]+(\.[0-9]+)?-bin\.zip$ ]] \
    || fail "distributionUrl is not a pinned services.gradle.org -bin.zip"
[[ "$SHA" =~ ^[0-9a-f]{64}$ ]] || fail "distributionSha256Sum is not a SHA-256"

ZIP_NAME="${URL##*/}"
VERSION_DIR="${ZIP_NAME%-bin.zip}"
DIST_DIR="${CACHE}/${SHA}"
ZIP="${DIST_DIR}/${ZIP_NAME}"
GRADLE="${DIST_DIR}/${VERSION_DIR}/bin/gradle"

mkdir -p "$DIST_DIR"
if [[ ! -x "$GRADLE" ]]; then
    if [[ ! -f "$ZIP" ]] || ! echo "${SHA}  ${ZIP}" | sha256sum --check --status; then
        rm -f "$ZIP" "${ZIP}.part"
        curl --fail --silent --show-error --location \
            --proto '=https' --proto-redir '=https' --max-redirs 5 --tlsv1.2 \
            --connect-timeout 20 --max-time 600 --retry 3 \
            --output "${ZIP}.part" "$URL"
        mv "${ZIP}.part" "$ZIP"
    fi
    if ! echo "${SHA}  ${ZIP}" | sha256sum --check --status; then
        rm -f "$ZIP"
        fail "Gradle distribution SHA-256 mismatch (file deleted)"
    fi
    rm -rf "${DIST_DIR:?}/${VERSION_DIR}"
    unzip -q "$ZIP" -d "$DIST_DIR"
fi
[[ -x "$GRADLE" ]] || fail "Gradle executable missing after unpacking"

cd "$ANDROID_DIR"

run_strict() {
    "$GRADLE" --no-daemon --stacktrace --dependency-verification strict \
        "${GRADLE_VERSION_ARGS[@]}" "${TASKS[@]}"
}

run_bootstrap() {
    "$GRADLE" --no-daemon --stacktrace --write-verification-metadata sha256 \
        "${GRADLE_VERSION_ARGS[@]}" "${TASKS[@]}"
}

# A second, independent build of the release APK: every output is deleted and every task runs
# again (no build cache, see android/gradle.properties).
run_release() {
    "$GRADLE" --no-daemon --stacktrace --dependency-verification strict --rerun-tasks \
        "${GRADLE_VERSION_ARGS[@]}" clean assembleRelease
}

check_permissions() {
    local aapt2="${ANDROID_HOME:-}/build-tools/${BUILD_TOOLS_VERSION}/aapt2"
    [[ -n "${ANDROID_HOME:-}" && -x "$aapt2" ]] || fail "aapt2 ${BUILD_TOOLS_VERSION} not found under ANDROID_HOME"
    [[ -f "$APK" ]] || fail "release APK missing: ${APK}"
    local dump line name allowed permission found=0
    # aapt2 prints a <uses-permission> request as `uses-permission: name='X'` and a
    # <uses-permission-sdk-23> request as `uses-permission-sdk-23: name='X'` (either may be
    # followed by attributes such as maxSdkVersion). Both reach the allowlist; any other
    # `uses-permission*` line, indented or not, fails closed.
    local re="^uses-permission(-sdk-23)?: name='([^']+)'"
    dump="$("$aapt2" dump permissions "$APK")" || fail "aapt2 dump permissions failed"
    while IFS= read -r line; do
        [[ "$line" =~ ^[[:space:]]*uses-permission ]] || continue
        [[ "$line" =~ $re ]] || fail "unrecognized aapt2 permission line: ${line}"
        name="${BASH_REMATCH[2]}"
        allowed=0
        for permission in "${ALLOWED_PERMISSIONS[@]}"; do
            if [[ "$name" == "$permission" ]]; then
                allowed=1
            fi
        done
        [[ "$allowed" -eq 1 ]] || fail "unexpected permission in the APK: ${name}"
        if [[ "$name" == "android.permission.INTERNET" ]]; then
            found=1
        fi
    done <<< "$dump"
    [[ "$found" -eq 1 ]] || fail "android.permission.INTERNET not found (unexpected aapt2 output)"
    echo "[OK]    android_build: APK permissions are INTERNET plus the allowlisted app and library permissions"
}

# The shipped APK is never debuggable (GitHub #498) and carries the application id and the
# version derived from Cargo.toml. `aapt2 dump badging` prints `application-debuggable` for an
# APK whose manifest sets android:debuggable="true".
check_release_apk() {
    local aapt2="${ANDROID_HOME:-}/build-tools/${BUILD_TOOLS_VERSION}/aapt2"
    [[ -n "${ANDROID_HOME:-}" && -x "$aapt2" ]] || fail "aapt2 ${BUILD_TOOLS_VERSION} not found under ANDROID_HOME"
    [[ -f "$APK" ]] || fail "release APK missing: ${APK}"
    local badging first
    badging="$("$aapt2" dump badging "$APK")" || fail "aapt2 dump badging failed"
    if grep -q "application-debuggable" <<< "$badging"; then
        fail "the release APK is debuggable"
    fi
    first="$(head -n 1 <<< "$badging")"
    [[ "$first" == "package: name='${APP_ID}' versionCode='${VERSION_CODE}' versionName='${VERSION_NAME}'"* ]] \
        || fail "unexpected application id or version: ${first}"
    echo "[OK]    android_build: the release APK is not debuggable, ${APP_ID} ${VERSION_NAME} (${VERSION_CODE})"
}

apk_sha256() {
    local sum
    sum="$(sha256sum "$APK")" || fail "sha256sum failed"
    printf '%s' "${sum%% *}"
}

case "$MODE" in
    verify)
        run_strict
        ;;
    bootstrap)
        run_bootstrap
        echo "[WARN]  android_build: verification metadata rewritten; review and commit android/gradle/verification-metadata.xml"
        ;;
    ci)
        if ! grep -q '<component ' "$METADATA"; then
            run_bootstrap
            if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
                echo "bootstrap=true" >> "$GITHUB_OUTPUT"
            fi
            echo "::error::Gradle dependency verification metadata is empty: this bootstrap run generated it (artifact android-verification-metadata). Review it, commit it on the branch and re-run; an unverified build never passes."
            exit 1
        fi
        run_strict
        check_permissions
        check_release_apk
        SUM="$(apk_sha256)"
        echo "[OK]    android_build: unsigned release APK SHA-256 ${SUM}"
        if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
            echo "apk_sha256=${SUM}" >> "$GITHUB_OUTPUT"
        fi
        ;;
    release)
        run_release
        check_permissions
        check_release_apk
        SUM="$(apk_sha256)"
        echo "[OK]    android_build: unsigned release APK ${APK}"
        echo "[OK]    android_build: SHA-256 ${SUM}"
        if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
            printf 'Unsigned release APK `app-release-unsigned.apk` (%s, versionCode %s): SHA-256 `%s`\n' \
                "$VERSION_NAME" "$VERSION_CODE" "$SUM" >> "$GITHUB_STEP_SUMMARY"
        fi
        if [[ -n "$EXPECTED_SHA" ]]; then
            [[ "$SUM" == "$EXPECTED_SHA" ]] \
                || fail "the release APK is not reproducible: SHA-256 ${SUM}, expected ${EXPECTED_SHA}"
            echo "[OK]    android_build: reproducible (the SHA-256 equals the expected one)"
        fi
        ;;
esac

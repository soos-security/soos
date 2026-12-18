#!/usr/bin/env bash
# scripts/setup_android_app.sh — USB install of the soos Android app for scripts/setup.sh
# (GitHub #707 and #735, owner decision of 2026-12-13; ADR 2026-12-18 "Setup Exposes the Phone
# Companion Through Tailscale" item (7) as amended; Docs/PACKAGING_AND_PROVISIONING.md §3.0).
#
# Usage: scripts/setup_android_app.sh install
#
# Run by setup.sh as the user, never as root, at the end of an interactive local-seat run, and
# only when adb is already installed (setup never installs adb or the Android SDK for this).
# With exactly one phone that `adb devices -l` lists as an authorized USB device, it downloads
# soos-android.apk and soos-android.apk.sha256 from the latest GitHub release over HTTPS only,
# bounded in size and time, checks the SHA-256, and requires `apksigner verify --print-certs` to
# report one signer whose certificate SHA-256 is BUILT_IN_ANDROID_CERT_FINGERPRINT of this
# checkout (crates/remote/src/lib.rs, read as scripts/android_release_fingerprint.sh reads it).
# Only then it runs `adb install -r`. It never parses the APK signature block itself: without
# apksigner the install is skipped (correctness over coverage).
#
# Output: one "[DONE] android app: ..." or "[SKIP] android app: <reason>" line, or nothing when
# no phone is connected over USB. Exit status: 2 on a usage error; otherwise 0, whatever
# happened (the step never fails setup).

set -euo pipefail
export LC_ALL=C
umask 077

readonly RELEASE_URL="https://github.com/soos-security/soos/releases/latest/download"
readonly APK_NAME="soos-android.apk"
readonly MAX_APK_BYTES=33554432
readonly MAX_SHA_BYTES=4096
readonly DOWNLOAD_TIMEOUT_S=120
readonly ADB_DEVICES_TIMEOUT_S=10
readonly APKSIGNER_TIMEOUT_S=60
readonly ADB_INSTALL_TIMEOUT_S=180
readonly MAX_DECL_LINES=40

# The commands this helper runs that scripts/setup.sh's own table does not list (invariant
# SDP3 reads both tables for this file).
declare -rA REQUIRED_TOOLS=(
    [adb]=optional [apksigner]=optional [sha256sum]=optional
)

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FINGERPRINT_SOURCE="${SCRIPT_DIR}/../crates/remote/src/lib.rs"
ANDROID_SERIAL=""
ANDROID_SKIP=""

skip() {
    printf '[SKIP] android app: %s\n' "$*"
}

# The pinned release signing certificate, printed as 64 lower-case hex digits. Returns 1 for
# the all-zero placeholder, 2 when it cannot be read (exactly one declaration, a value of
# [0; 32] or exactly 32 0x.. byte literals).
pinned_fingerprint() {
    local decl='pub const BUILT_IN_ANDROID_CERT_FINGERPRINT: [u8; 32] = '
    local line="" value="" on=false n=0 count=0
    [[ -f "${FINGERPRINT_SOURCE}" && -r "${FINGERPRINT_SOURCE}" ]] || return 2
    while IFS= read -r line || [[ -n "${line}" ]]; do
        if [[ "${line}" == *"${decl}"* ]]; then
            count=$((count + 1))
            if [[ "${count}" -eq 1 ]]; then
                on=true
                line="${line#*"${decl}"}"
            fi
        fi
        if [[ "${on}" == true ]]; then
            value+="${line} "
            n=$((n + 1))
            if [[ "${line}" == *"]"* || "${n}" -ge "${MAX_DECL_LINES}" ]]; then
                on=false
            fi
        fi
    done < "${FINGERPRINT_SOURCE}"
    [[ "${count}" -eq 1 ]] || return 2
    value="${value%%]*}]"
    value="${value//[[:space:]]/}"
    [[ "${value}" != "[0;32]" ]] || return 1
    [[ "${value}" =~ ^\[(0[xX][0-9a-fA-F]{2},){31}0[xX][0-9a-fA-F]{2},?\]$ ]] || return 2
    value="${value//0x/}"
    value="${value//0X/}"
    value="${value//\[/}"
    value="${value//\]/}"
    value="${value//,/}"
    value="${value,,}"
    [[ "${value}" =~ ^[0-9a-f]{64}$ ]] || return 2
    [[ ! "${value}" =~ ^0{64}$ ]] || return 1
    printf '%s\n' "${value}"
}

# The one phone adb lists as an authorized USB device: sets ANDROID_SERIAL and returns 0;
# otherwise returns 1 with ANDROID_SKIP set, empty when no phone is connected.
usb_phone() {
    local out="" serial="" state="" rest="" found="" devices=0 unauthorized=0
    if ! out="$(timeout --kill-after=5 "${ADB_DEVICES_TIMEOUT_S}" adb devices -l < /dev/null 2> /dev/null)"; then
        ANDROID_SKIP="adb devices did not answer within ${ADB_DEVICES_TIMEOUT_S} s"
        return 1
    fi
    while read -r serial state rest; do
        [[ -n "${serial}" && "${serial}" != List && "${serial}" != \** ]] || continue
        [[ " ${rest} " == *" usb:"* ]] || continue
        case "${state}" in
            device)
                devices=$((devices + 1))
                found="${serial}"
                ;;
            unauthorized) unauthorized=$((unauthorized + 1)) ;;
        esac
    done <<< "${out}"
    if [[ "${devices}" -gt 1 ]]; then
        ANDROID_SKIP="${devices} phones are connected over USB; connect only the one to install"
        return 1
    fi
    if [[ "${devices}" -eq 0 ]]; then
        if [[ "${unauthorized}" -gt 0 ]]; then
            ANDROID_SKIP="the phone connected over USB has not allowed USB debugging from this PC (accept the prompt on the phone and re-run setup)"
        fi
        return 1
    fi
    if [[ ! "${found}" =~ ^[A-Za-z0-9._:-]{1,64}$ ]]; then
        ANDROID_SKIP="adb reports a device serial setup does not accept"
        return 1
    fi
    ANDROID_SERIAL="${found}"
}

# Downloads one release file over HTTPS only (redirects included, no ~/.curlrc), bounded in
# time and size. Returns curl's status, or 1 for an empty, oversized or odd file.
download() {
    local url="$1" out="$2" max="$3" size="" rc=0
    curl -q --proto '=https' --proto-redir '=https' --tlsv1.2 --fail --silent --location \
        --max-redirs 5 --connect-timeout 15 --max-time "${DOWNLOAD_TIMEOUT_S}" \
        --max-filesize "${max}" --output "${out}" "${url}" < /dev/null 2> /dev/null || rc=$?
    [[ "${rc}" -eq 0 ]] || return "${rc}"
    [[ -f "${out}" && ! -L "${out}" ]] || return 1
    size="$(stat -c '%s' -- "${out}")" || return 1
    [[ "${size}" =~ ^[0-9]+$ && "${size}" -gt 0 && "${size}" -le "${max}" ]] || return 1
}

# Fetches, verifies and installs the APK in the private directory $2.
fetch_verify_install() {
    local want="$1" work="$2" rc=0 line="" expected="" got="" out="" digest="" signers=0
    local apk="${work}/${APK_NAME}" sum="${work}/${APK_NAME}.sha256"
    download "${RELEASE_URL}/${APK_NAME}.sha256" "${sum}" "${MAX_SHA_BYTES}" || rc=$?
    if [[ "${rc}" -eq 0 ]]; then
        download "${RELEASE_URL}/${APK_NAME}" "${apk}" "${MAX_APK_BYTES}" || rc=$?
    fi
    case "${rc}" in
        0) ;;
        22)
            skip "no GitHub release of soos publishes ${APK_NAME} yet"
            return 0
            ;;
        63)
            skip "the release ${APK_NAME} is larger than ${MAX_APK_BYTES} bytes"
            return 0
            ;;
        *)
            skip "the download of ${APK_NAME} failed or was refused (status ${rc})"
            return 0
            ;;
    esac
    IFS= read -r line < "${sum}" || true
    expected="${line%%[[:space:]]*}"
    expected="${expected,,}"
    if [[ ! "${expected}" =~ ^[0-9a-f]{64}$ ]]; then
        skip "${APK_NAME}.sha256 holds no SHA-256"
        return 0
    fi
    got="$(sha256sum < "${apk}")" || got=""
    got="${got%%[[:space:]]*}"
    if [[ "${got}" != "${expected}" ]]; then
        skip "the downloaded APK does not match ${APK_NAME}.sha256; nothing installed"
        return 0
    fi
    if ! out="$(timeout --kill-after=5 "${APKSIGNER_TIMEOUT_S}" apksigner verify --print-certs "${apk}" < /dev/null 2> /dev/null)"; then
        skip "apksigner rejects the APK signature; nothing installed"
        return 0
    fi
    while IFS= read -r line; do
        case "${line}" in
            *"certificate SHA-256 digest:"*)
                signers=$((signers + 1))
                digest="${line##*digest:}"
                digest="${digest//[[:space:]:]/}"
                digest="${digest,,}"
                # Any form other than the single "Signer #1" line counts as a second signer.
                [[ "${line}" == "Signer #1 certificate SHA-256 digest:"* ]] || signers=$((signers + 1))
                ;;
        esac
    done <<< "${out}"
    if [[ "${signers}" -ne 1 || "${digest}" != "${want}" ]]; then
        skip "the APK is not signed by the pinned release certificate alone (BUILT_IN_ANDROID_CERT_FINGERPRINT); nothing installed"
        return 0
    fi
    if ! timeout --kill-after=5 "${ADB_INSTALL_TIMEOUT_S}" adb -s "${ANDROID_SERIAL}" install -r "${apk}" < /dev/null > /dev/null 2>&1; then
        skip "adb install failed (an app signed by another key must be uninstalled from the phone first); scan the QR code below and tap \"Open in the soos app\" instead"
        return 0
    fi
    printf '[DONE] android app: installed on the phone connected over USB (signature verified)\n'
}

install_app() {
    local want="" rc=0 work=""
    if [[ "$(id -u)" == 0 ]]; then
        skip "never run as root"
        return 0
    fi
    command -v adb > /dev/null 2>&1 || return 0
    if ! usb_phone; then
        [[ -z "${ANDROID_SKIP}" ]] || skip "${ANDROID_SKIP}"
        return 0
    fi
    want="$(pinned_fingerprint)" || rc=$?
    case "${rc}" in
        0) ;;
        1)
            skip "the release signing certificate is not pinned yet (BUILT_IN_ANDROID_CERT_FINGERPRINT is the placeholder), so no APK can be verified; scan the QR code below and tap \"Open in the soos app\" instead"
            return 0
            ;;
        *)
            skip "BUILT_IN_ANDROID_CERT_FINGERPRINT cannot be read from crates/remote/src/lib.rs"
            return 0
            ;;
    esac
    if ! command -v apksigner > /dev/null 2>&1; then
        skip "apksigner is not installed, so the APK signature cannot be verified (this script never parses it itself); scan the QR code below and tap \"Open in the soos app\" instead"
        return 0
    fi
    if ! command -v curl > /dev/null 2>&1 || ! command -v sha256sum > /dev/null 2>&1; then
        skip "curl or sha256sum is not installed"
        return 0
    fi
    work="$(mktemp -d)" || work=""
    if [[ -z "${work}" || ! -d "${work}" ]]; then
        skip "no private temporary directory"
        return 0
    fi
    fetch_verify_install "${want}" "${work}" || true
    rm -rf -- "${work}"
}

if [[ $# -ne 1 || "$1" != install ]]; then
    printf 'usage: %s install\n' "$0" >&2
    exit 2
fi
install_app || true
exit 0

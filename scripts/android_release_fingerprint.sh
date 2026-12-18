#!/usr/bin/env bash
# =============================================================================
# android_release_fingerprint.sh — the pinned Android signer certificate SHA-256
# =============================================================================
# GitHub #735, owner decision of 2026-12-13 (CI signs the release APK);
# Docs/RELEASING.md section 2.7.
#
# Usage: scripts/android_release_fingerprint.sh [<path to crates/remote/src/lib.rs>]
#
# Prints BUILT_IN_ANDROID_CERT_FINGERPRINT of soos-remote as 64 lower-case hex
# digits without separators, the form of the "Signer #1 certificate SHA-256
# digest" line of `apksigner verify --print-certs`. The release workflow signs
# the APK only when its signer certificate has exactly this digest.
#
# Exit codes:
#   0  the fingerprint is printed
#   1  the constant is the all-zero placeholder: no key is pinned yet, so no
#      APK may be signed or attached (fail closed)
#   2  the file or the constant cannot be read (exactly one declaration, a
#      value of `[0; 32]` or exactly 32 `0x..` byte literals)
#
# Reads one file, writes nothing, never reads a key.
# =============================================================================

set -euo pipefail

readonly DECL='pub const BUILT_IN_ANDROID_CERT_FINGERPRINT: [u8; 32] = '

if [[ $# -gt 1 ]]; then
    echo "usage: $0 [<path to crates/remote/src/lib.rs>]" >&2
    exit 2
fi
src="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/crates/remote/src/lib.rs}"
if [[ ! -f "$src" ]]; then
    echo "error: ${src} not found" >&2
    exit 2
fi
count="$(grep -cF -- "$DECL" "$src" || true)"
if [[ "$count" != 1 ]]; then
    echo "error: expected exactly one BUILT_IN_ANDROID_CERT_FINGERPRINT declaration, found ${count}" >&2
    exit 2
fi

# The value: from the declaration to the first `]`, joined on one line (at most 40 lines).
value="$(awk -v decl="$DECL" '
    !on && index($0, decl) { on = 1; $0 = substr($0, index($0, decl) + length(decl)) }
    on { buf = buf $0 " "; n++; if (index($0, "]") || n >= 40) { print buf; exit } }
' "$src")"
value="${value%%]*}"
value="$(tr -d '[:space:]' <<< "${value}]")"

if [[ "$value" == "[0;32]" ]]; then
    echo "error: BUILT_IN_ANDROID_CERT_FINGERPRINT is the all-zero placeholder; set it from the release key first (Docs/RELEASING.md section 2.7)" >&2
    exit 1
fi
if [[ ! "$value" =~ ^\[(0[xX][0-9a-fA-F]{2},){31}0[xX][0-9a-fA-F]{2},?\]$ ]]; then
    echo "error: BUILT_IN_ANDROID_CERT_FINGERPRINT is not 32 hex byte literals" >&2
    exit 2
fi
hex="$(grep -oE '0[xX][0-9a-fA-F]{2}' <<< "$value" | cut -c3- | tr -d '\n' | tr 'A-F' 'a-f')"
if [[ "$hex" =~ ^0{64}$ ]]; then
    echo "error: BUILT_IN_ANDROID_CERT_FINGERPRINT is all zeros; set it from the release key first (Docs/RELEASING.md section 2.7)" >&2
    exit 1
fi
printf '%s\n' "$hex"

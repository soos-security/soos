#!/usr/bin/env bash
# =============================================================================
# scripts/validate_desktop_metadata.sh — validates the soos-gui desktop entry and
# AppStream metainfo with the reference tools (GitHub #361; ADR 2026-12-12
# "Desktop Entry and AppStream Metadata for soos-gui"; matrix DSK9).
# =============================================================================
# Runs in the "Desktop metadata" CI job and locally:
#   - desktop-file-validate (desktop-file-utils) on the .desktop entry;
#   - appstreamcli validate --strict --no-net (appstream) on the metainfo:
#     warnings fail, and no URL is fetched (screenshots are checked to exist in
#     the tree by the soos-invariants suite instead).
#
# Usage: scripts/validate_desktop_metadata.sh
# Exit codes: 0 valid, 1 invalid, 2 a validator is missing.
# =============================================================================

set -euo pipefail
export LC_ALL=C

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DESKTOP="${REPO_ROOT}/packaging/desktop/io.github.soos_security.soos.desktop"
METAINFO="${REPO_ROOT}/packaging/desktop/io.github.soos_security.soos.metainfo.xml"

for tool in desktop-file-validate appstreamcli; do
    if ! command -v "${tool}" >/dev/null 2>&1; then
        echo "ERROR: ${tool} is not installed (packages desktop-file-utils and appstream)." >&2
        exit 2
    fi
done

status=0
echo "desktop-file-validate ${DESKTOP#"${REPO_ROOT}"/}"
desktop-file-validate "${DESKTOP}" || status=1
echo "appstreamcli validate --strict --no-net ${METAINFO#"${REPO_ROOT}"/}"
appstreamcli validate --strict --no-net "${METAINFO}" || status=1

if [[ "${status}" -ne 0 ]]; then
    echo "ERROR: the soos-gui desktop metadata is not valid." >&2
    exit 1
fi
echo "The soos-gui desktop metadata is valid."

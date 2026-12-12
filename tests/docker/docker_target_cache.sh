#!/usr/bin/env bash
# =============================================================================
# tests/docker/docker_target_cache.sh — Cargo target cache of the ubuntu
# package-deploy job (GitHub #789 C3, ADR "CI Wall Time" item (3))
# =============================================================================
# The `package-deploy` CI job builds the release workspace inside the
# soos-distro-val-ubuntu container, into the named Docker volume
# soos-distro-target-ubuntu (mounted on /workspace/target). This helper lets the
# job restore the registry-dependency outputs of that build from the GitHub
# Actions cache, and lets `main` refresh the entry. It never mounts the checkout
# and never starts a container: it works on the volume's host mountpoint.
#
# Usage:
#   docker_target_cache.sh key  <workspace-dir>
#       Print the SHA-256 of the registry entries of <workspace-dir>/Cargo.lock
#       (name, version, source, checksum of every package with a source) and of
#       the [profile.*] sections of <workspace-dir>/Cargo.toml, comments and
#       blank lines ignored. Workspace members (new crates, version bumps) do not
#       change it, so `main` keeps reusing one cache entry until a registry
#       dependency or a profile changes.
#   docker_target_cache.sh seed <volume> <archive>
#       Create <volume>. When <archive> (a zstd tar made by `pack`) exists, list
#       it, require every member to be a regular file or a directory under
#       release/deps, release/.fingerprint or release/build with no `..`
#       component (no symlink or hardlink), and extract it into the volume.
#       A missing archive is a cache miss; an unreadable, corrupt or foreign
#       archive is reported with a ::warning:: and the volume is recreated empty.
#       Both build cold (exit 0): a cache problem never fails or skips a check.
#       The archive is deleted afterwards to free the runner disk.
#   docker_target_cache.sh pack <volume> <archive>
#       Write <archive> (zstd tar) with release/deps, release/.fingerprint and
#       release/build of <volume>, minus every workspace output (`*soos*`: no
#       third-party crate name contains it), so no final binary, package or
#       workspace crate is cached. The archive is handed to the runner user. A
#       volume without a release build is an error.
#
# The volume is written by root inside the container, so reading and writing
# its mountpoint uses sudo (passwordless on GitHub-hosted runners). Only `main`
# runs `pack` and saves the archive (matrix CIW3, CIW-S1), so a pull request can
# never write build-script executables that a later run executes.
# Environment: SOOS_DOCKER overrides the docker binary (default: docker).
# =============================================================================

set -euo pipefail

DOCKER_BIN="${SOOS_DOCKER:-docker}"

info()  { echo "[INFO]  $*"; }
error() { echo "[ERROR] $*" >&2; }

usage() {
    echo "Usage: $(basename "$0") key <workspace-dir> | seed <volume> <archive> | pack <volume> <archive>" >&2
}

# Volume names as Docker accepts them; never a path.
check_volume() {
    if [[ ! "$1" =~ ^[A-Za-z0-9][A-Za-z0-9_.-]*$ ]]; then
        error "invalid volume name: '$1'"
        exit 2
    fi
}

check_archive() {
    if [[ "$1" != /* ]]; then
        error "the archive path must be absolute: '$1'"
        exit 2
    fi
}

volume_mountpoint() {
    local mp
    mp="$("${DOCKER_BIN}" volume inspect -f '{{ .Mountpoint }}' "$1")"
    if [[ "${mp}" != /* ]] || ! sudo test -d "${mp}"; then
        error "volume '$1' has no usable mountpoint: '${mp}'"
        return 1
    fi
    printf '%s\n' "${mp}"
}

cmd_key() {
    local ws="$1"
    if [[ ! -f "${ws}/Cargo.lock" || ! -f "${ws}/Cargo.toml" ]]; then
        error "Cargo.lock and Cargo.toml are required in '${ws}'"
        exit 1
    fi
    {
        echo "# registry packages of Cargo.lock"
        awk '
            function flush() { if (has_source) printf "%s", block; block = ""; has_source = 0 }
            /^\[\[package\]\]$/ { flush(); next }
            /^\[/ { flush(); next }
            /^(name|version|source|checksum) = / {
                block = block $0 "\n"
                if ($1 == "source") has_source = 1
            }
            END { flush() }
        ' "${ws}/Cargo.lock"
        echo "# profile sections of Cargo.toml"
        awk '
            /^[[:space:]]*\[/ { in_profile = ($0 ~ /^[[:space:]]*\[profile(\.|\])/) }
            in_profile && !/^[[:space:]]*(#|$)/ { print }
        ' "${ws}/Cargo.toml"
    } | sha256sum | cut -d' ' -f1
}

# Every member must be a regular file or a directory (no symlink, hardlink,
# device or FIFO) under one of the three cached directories.
archive_is_ours() {
    local listing verbose member entry
    listing="$(tar --zstd -tf "$1" 2>/dev/null)" || return 1
    verbose="$(tar --zstd -tvf "$1" 2>/dev/null)" || return 1
    [[ -n "${listing}" ]] || return 1
    [[ "$(wc -l <<< "${listing}")" -eq "$(wc -l <<< "${verbose}")" ]] || return 1
    while IFS= read -r member; do
        [[ "${member}" =~ ^release/(deps|\.fingerprint|build)(/.*)?$ ]] || return 1
        [[ "/${member}/" != *"/../"* ]] || return 1
    done <<< "${listing}"
    while IFS= read -r entry; do
        [[ "${entry:0:1}" == "-" || "${entry:0:1}" == "d" ]] || return 1
    done <<< "${verbose}"
}

cmd_seed() {
    local volume="$1" archive="$2" mp
    check_volume "${volume}"
    check_archive "${archive}"
    "${DOCKER_BIN}" volume create "${volume}" >/dev/null
    if [[ ! -f "${archive}" ]]; then
        info "no cached Docker target: cold build"
        return 0
    fi
    mp="$(volume_mountpoint "${volume}")"
    if archive_is_ours "${archive}" \
        && sudo tar --zstd -xf "${archive}" -C "${mp}" --no-same-owner --no-same-permissions; then
        rm -f "${archive}"
        info "Docker target restored into volume '${volume}'"
        return 0
    fi
    echo "::warning::Docker target cache archive is unreadable or invalid; building cold"
    rm -f "${archive}"
    "${DOCKER_BIN}" volume rm -f "${volume}" >/dev/null
    "${DOCKER_BIN}" volume create "${volume}" >/dev/null
    info "volume '${volume}' recreated empty: cold build"
}

cmd_pack() {
    local volume="$1" archive="$2" mp dir parts=()
    check_volume "${volume}"
    check_archive "${archive}"
    mp="$(volume_mountpoint "${volume}")"
    for dir in release/deps release/.fingerprint release/build; do
        if sudo test -d "${mp}/${dir}"; then
            parts+=("${dir}")
        fi
    done
    if ! sudo test -d "${mp}/release/deps" || ! sudo test -d "${mp}/release/.fingerprint"; then
        error "volume '${volume}' holds no release build to cache"
        exit 1
    fi
    mkdir -p "$(dirname "${archive}")"
    rm -f "${archive}"
    sudo tar --zstd -cf "${archive}" -C "${mp}" --exclude='*soos*' "${parts[@]}"
    sudo chown "$(id -u):$(id -g)" "${archive}"
    info "Docker target archive: $(du -h "${archive}" | cut -f1) (${archive})"
}

case "${1:-}" in
    key)
        [[ $# -eq 2 ]] || { usage; exit 2; }
        cmd_key "$2"
        ;;
    seed)
        [[ $# -eq 3 ]] || { usage; exit 2; }
        cmd_seed "$2" "$3"
        ;;
    pack)
        [[ $# -eq 3 ]] || { usage; exit 2; }
        cmd_pack "$2" "$3"
        ;;
    *)
        usage
        exit 2
        ;;
esac

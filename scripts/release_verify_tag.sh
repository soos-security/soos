#!/usr/bin/env bash
# =============================================================================
# scripts/release_verify_tag.sh — gate of the tag-triggered release workflow
# (GitHub #716 PR 3; ADR 2026-12-09 "Release Versioning, Changelog, SSH
# Release Signing and a Draft-Only Tag Workflow" item (5); matrix RLW6)
# =============================================================================
# A release tag passes only when every check holds:
#   1. its name is v<MAJOR.MINOR.PATCH> (no pre-release suffix);
#   2. it is an annotated tag object (not a lightweight tag) whose own "tag"
#      header names this tag (a signed object cannot be re-pushed under
#      another name);
#   3. the tagged commit is an ancestor of MAIN-REF (default origin/main);
#   4. the tip of MAIN-REF carries packaging/release_signers (OpenSSH
#      allowed_signers format) with at least one signer: the reviewed, current
#      list, so a signer removed on main can no longer sign; without it no tag
#      is ever accepted (fail closed);
#   5. git verify-tag accepts the SSH signature against that file (principal
#      and namespace "git" checked by git);
#   6. [workspace.package] version of the commit equals the tag version;
#   7. the newest CHANGELOG.md section of the commit is that version, dated
#      YYYY-MM-DD (an "Unreleased" section is not a release).
# On success the version is printed on stdout and nothing else; every message
# goes to stderr. The script reads git only and never signs, tags or pushes.
#
# Usage:
#   scripts/release_verify_tag.sh [--main-ref REF] TAG
#   scripts/release_verify_tag.sh --help
#
# Exit codes: 0 accepted, 1 refused, 2 usage error.
# =============================================================================

set -euo pipefail
export LC_ALL=C

SIGNERS_PATH="packaging/release_signers"
TAG_RE='^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'

usage() {
    sed -n '/^# Usage:/,/^# Exit codes/p' "$0" | sed 's/^# \{0,1\}//'
}
refuse() {
    printf '[FAIL]  release tag %q refused: %s\n' "$tag" "$*" >&2
    exit 1
}
ok() {
    printf '[OK]    %s\n' "$*" >&2
}

main_ref="origin/main"
tag=""
have_tag=0
while (($# > 0)); do
    case "$1" in
        -h | --help)
            usage
            exit 0
            ;;
        --main-ref)
            (($# >= 2)) || { usage >&2; exit 2; }
            main_ref="$2"
            shift 2
            ;;
        -*)
            echo "[FAIL]  unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
        *)
            ((have_tag == 0)) || { usage >&2; exit 2; }
            tag="$1"
            have_tag=1
            shift
            ;;
    esac
done
((have_tag == 1)) || { usage >&2; exit 2; }

# 1. Name.
[[ "$tag" =~ $TAG_RE ]] || refuse "the name must be v<MAJOR.MINOR.PATCH>"
version="${tag#v}"
ok "name ${tag}"

# 2. Annotated tag object.
[[ "$(git cat-file -t "refs/tags/${tag}" 2>/dev/null || true)" == "tag" ]] \
    || refuse "not an annotated tag (create it with git tag -s)"
commit="$(git rev-parse --verify --quiet "refs/tags/${tag}^{commit}")" \
    || refuse "the tag does not point at a commit"
object_name="$(git cat-file tag "refs/tags/${tag}" | sed -n 's/^tag //p' | head -n 1)"
[[ "$object_name" == "$tag" ]] \
    || refuse "the signed tag object is named '${object_name}', not ${tag}"
ok "annotated tag on ${commit}"

# 3. On main.
main_sha="$(git rev-parse --verify --quiet "${main_ref}^{commit}")" \
    || refuse "unknown main reference ${main_ref}"
git merge-base --is-ancestor "$commit" "$main_sha" \
    || refuse "the tagged commit is not on ${main_ref}"
ok "tagged commit is on ${main_ref}"

# 4 and 5. Signature against the signers file of the main tip.
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
git show "${main_sha}:${SIGNERS_PATH}" >"${work}/allowed_signers" 2>/dev/null \
    || refuse "${SIGNERS_PATH} is missing on ${main_ref}; no release signer is registered (Docs/RELEASING.md section 2.4)"
grep -qvE '^[[:space:]]*(#|$)' "${work}/allowed_signers" \
    || refuse "${SIGNERS_PATH} lists no signer"
if ! git -c gpg.format=ssh -c "gpg.ssh.allowedSignersFile=${work}/allowed_signers" \
    verify-tag "refs/tags/${tag}" >/dev/null 2>"${work}/verify.log"; then
    refuse "the signature does not verify against ${SIGNERS_PATH}: $(tr '\n' ' ' <"${work}/verify.log" | cut -c1-300)"
fi
ok "SSH signature verified against ${SIGNERS_PATH}"

# 6. Workspace version.
workspace_version="$(git show "${commit}:Cargo.toml" 2>/dev/null | awk '
    /^\[/ { in_ws = ($1 == "[workspace.package]"); next }
    in_ws && $1 == "version" { gsub(/[" ]/, "", $3); print $3; exit }' || true)"
[[ "$workspace_version" == "$version" ]] \
    || refuse "[workspace.package] version is '${workspace_version}', not ${version}"
ok "[workspace.package] version ${version}"

# 7. Changelog.
newest="$(git show "${commit}:CHANGELOG.md" 2>/dev/null | grep -m1 '^## \[' || true)"
[[ "$newest" =~ ^"## [${version}] - "[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] \
    || refuse "the newest CHANGELOG.md section must be '## [${version}] - YYYY-MM-DD', found '${newest}'"
ok "CHANGELOG.md section ${newest#\#\# }"

printf '%s\n' "$version"

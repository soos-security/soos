#!/usr/bin/env bash
# =============================================================================
# scripts/release_notes.sh — CHANGELOG.md section and next version from the
# Conventional Commit squash subjects of main (GitHub #716 PR 2; ADR
# 2026-12-09 "Release Versioning, Changelog, SSH Release Signing and a
# Draft-Only Tag Workflow"; matrix RLW2-RLW4)
# =============================================================================
# Reads only git (no network). The same range gives the same bytes:
# LC_ALL=C, TZ=UTC, first-parent history, the date is the committer date of
# TO-REF unless --date is given (--date Unreleased writes the placeholder of
# a section that is not tagged yet).
#
#   FROM-REF  the previous release tag (v<x.y.z>), or ROOT for the first
#             release (the whole history up to TO-REF)
#   TO-REF    the last commit of the release (usually main)
#
# Groups: "Breaking changes" (a '!' after the type/scope or a footer
# "BREAKING CHANGE:" / "BREAKING-CHANGE:"), "Features" (feat), "Fixes" (fix),
# "Other changes" (any other subject, reverts and Dependabot included).
# A trailing " (#NNN)" becomes a link to pull request NNN. A footer is any
# body line that starts with "BREAKING CHANGE: " or "BREAKING-CHANGE: "
# (git log --grep matches every line of the message, not only the trailer).
#
# English only: scripts/release_notes_subjects.tsv (or the file named by
# RELEASE_NOTES_SUBJECTS) maps the full SHA of a commit whose subject is not
# in English to the subject used instead, "<40-hex sha><TAB><subject>" per
# line, '#' comments and blank lines allowed. A malformed line is an error.
#
# Next version (Semantic Versioning 2.0.0), from the version of FROM-REF:
#   0.x:   breaking or feat -> minor, anything else -> patch
#   >=1:   breaking -> major, feat -> minor, anything else -> patch
# With FROM-REF = ROOT there is no previous version: the suggestion is the
# [workspace.package] version of TO-REF (0.1.0 for the first release).
#
# Usage:
#   scripts/release_notes.sh [--version X.Y.Z] [--date YYYY-MM-DD|Unreleased] FROM-REF TO-REF
#   scripts/release_notes.sh --suggest FROM-REF TO-REF
#   scripts/release_notes.sh --help
#
# Exit codes: 0 success, 1 failure (unknown ref, empty range, bad version),
# 2 usage error. Needs bash >= 4.4 (associative arrays, empty arrays under
# set -u) and git.
# =============================================================================

set -euo pipefail
export LC_ALL=C
export TZ=UTC

REPO_URL="https://github.com/soos-security/soos"
SUBJECTS_FILE="${RELEASE_NOTES_SUBJECTS:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/release_notes_subjects.tsv}"
SEMVER_RE='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
SUBJECT_RE='^([a-z]+)(\(([a-z0-9._/-]+)\))?(!)?: (.+)$'

usage() {
    sed -n '/^# Usage:/,/^# Exit codes/p' "$0" | sed 's/^# \{0,1\}//'
}
die() {
    echo "[FAIL]  $*" >&2
    exit 1
}
usage_error() {
    echo "[FAIL]  $*" >&2
    usage >&2
    exit 2
}

version=""
date=""
suggest_only=0
positional=()
while (($# > 0)); do
    case "$1" in
        -h | --help)
            usage
            exit 0
            ;;
        --suggest)
            suggest_only=1
            shift
            ;;
        --version | --date)
            (($# >= 2)) || usage_error "$1 needs a value"
            if [[ "$1" == "--version" ]]; then version="$2"; else date="$2"; fi
            shift 2
            ;;
        --)
            shift
            positional+=("$@")
            break
            ;;
        -*) usage_error "unknown option: $1" ;;
        *)
            positional+=("$1")
            shift
            ;;
    esac
done
((${#positional[@]} == 2)) || usage_error "expected FROM-REF and TO-REF"
from_ref="${positional[0]}"
to_ref="${positional[1]}"

if [[ -n "$version" && ! "$version" =~ $SEMVER_RE ]]; then
    die "--version '$version' is not MAJOR.MINOR.PATCH"
fi
if [[ -n "$date" && "$date" != "Unreleased" && ! "$date" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]; then
    die "--date '$date' is not YYYY-MM-DD or Unreleased"
fi

to_sha="$(git rev-parse --verify --quiet "${to_ref}^{commit}")" || die "unknown TO-REF '$to_ref'"
if [[ "$from_ref" == "ROOT" ]]; then
    range=("$to_sha")
else
    from_sha="$(git rev-parse --verify --quiet "${from_ref}^{commit}")" || die "unknown FROM-REF '$from_ref'"
    git merge-base --is-ancestor "$from_sha" "$to_sha" || die "FROM-REF '$from_ref' is not an ancestor of TO-REF '$to_ref'"
    range=("${from_sha}..${to_sha}")
fi

# [workspace.package] version of a commit; empty when the commit has no
# Cargo.toml or no such table (the caller turns that into a clean failure).
workspace_version() {
    { git show "$1:Cargo.toml" 2>/dev/null || true; } | awk '
        /^\[/ { in_ws = ($1 == "[workspace.package]") ; next }
        in_ws && $1 == "version" { gsub(/[" ]/, "", $3); print $3; exit }'
}

# Commits of the range, newest first, one "<sha> <subject>" per line.
mapfile -t commits < <(git log --first-parent --no-merges --format='%H %s' "${range[@]}")
# A merge commit on the first-parent line of main does not happen with squash
# merges; --no-merges keeps a manual merge out of the notes.
((${#commits[@]} > 0)) || die "no commit in the range ${from_ref}..${to_ref}"

declare -A replacement=()
if [[ -f "$SUBJECTS_FILE" ]]; then
    line_no=0
    while IFS= read -r entry || [[ -n "$entry" ]]; do
        line_no=$((line_no + 1))
        [[ -z "$entry" || "$entry" == \#* ]] && continue
        if [[ ! "$entry" =~ ^([0-9a-f]{40})$'\t'(.+)$ ]]; then
            die "${SUBJECTS_FILE}:${line_no}: expected '<40-hex sha><TAB><subject>'"
        fi
        replacement["${BASH_REMATCH[1]}"]="${BASH_REMATCH[2]}"
    done <"$SUBJECTS_FILE"
fi

declare -A footer_breaking=()
while read -r sha; do
    [[ -n "$sha" ]] && footer_breaking["$sha"]=1
done < <(git log --first-parent --no-merges --format='%H' -E --grep='^BREAKING[ -]CHANGE: ' "${range[@]}")

breaking=()
features=()
fixes=()
other=()
for line in "${commits[@]}"; do
    sha="${line%% *}"
    subject="${line#* }"
    subject="${replacement[$sha]:-$subject}"
    link=""
    if [[ "$subject" =~ ^(.*)\ \(#([0-9]+)\)$ ]]; then
        subject="${BASH_REMATCH[1]}"
        link=" ([#${BASH_REMATCH[2]}](${REPO_URL}/pull/${BASH_REMATCH[2]}))"
    fi
    if [[ "$subject" =~ $SUBJECT_RE ]]; then
        type="${BASH_REMATCH[1]}"
        scope="${BASH_REMATCH[3]}"
        bang="${BASH_REMATCH[4]}"
        text="${BASH_REMATCH[5]}"
        label="${scope:+**${scope}**: }"
        entry="- ${label}${text}${link}"
        if [[ -n "$bang" || -n "${footer_breaking[$sha]:-}" ]]; then
            breaking+=("- ${type}${scope:+(${scope})}: ${text}${link}")
        elif [[ "$type" == "feat" ]]; then
            features+=("$entry")
        elif [[ "$type" == "fix" ]]; then
            fixes+=("$entry")
        else
            other+=("- ${type}${scope:+(${scope})}: ${text}${link}")
        fi
    elif [[ -n "${footer_breaking[$sha]:-}" ]]; then
        breaking+=("- ${subject}${link}")
    else
        other+=("- ${subject}${link}")
    fi
done

if [[ -n "$version" ]] && ((suggest_only == 0)); then
    suggested="$version"
elif [[ "$from_ref" == "ROOT" ]]; then
    suggested="$(workspace_version "$to_sha")"
    [[ "$suggested" =~ $SEMVER_RE ]] || die "no [workspace.package] version in ${to_ref}:Cargo.toml"
else
    previous="${from_ref#v}"
    [[ "$previous" =~ $SEMVER_RE ]] || previous="$(workspace_version "$from_sha")"
    [[ "$previous" =~ $SEMVER_RE ]] || die "cannot read the version of FROM-REF '$from_ref'"
    IFS=. read -r major minor patch <<<"$previous"
    if ((${#breaking[@]} > 0)) && ((major > 0)); then
        suggested="$((major + 1)).0.0"
    elif ((${#breaking[@]} > 0 || ${#features[@]} > 0)); then
        suggested="${major}.$((minor + 1)).0"
    else
        suggested="${major}.${minor}.$((patch + 1))"
    fi
fi

if ((suggest_only == 1)); then
    echo "$suggested"
    exit 0
fi

[[ -n "$version" ]] || version="$suggested"
[[ -n "$date" ]] || date="$(git log -1 --format=%cd --date=format-local:%Y-%m-%d "$to_sha")"

print_group() {
    local title="$1"
    shift
    (($# > 0)) || return 0
    printf '\n### %s\n\n' "$title"
    printf '%s\n' "$@"
}

printf '## [%s] - %s\n' "$version" "$date"
print_group "Breaking changes" "${breaking[@]}"
print_group "Features" "${features[@]}"
print_group "Fixes" "${fixes[@]}"
print_group "Other changes" "${other[@]}"

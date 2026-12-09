#!/usr/bin/env bash
# =============================================================================
# scripts/check_branch_name.sh — branch-prefix policy of AGENTS.md, enforced
# locally (save.sh, scripts/pr_loop.sh) and on every pull request (the
# "PR Title (Conventional Commits)" job of .github/workflows/pr-title.yml).
# GitHub #715; matrix BRN1-BRN5.
# =============================================================================
# A branch passes when it is either:
#   - <prefix><suffix>, <prefix> one of ALLOWED_PREFIXES below (kept equal to
#     ALLOWED_BRANCH_PREFIXES of scripts/sync_issue.py by an invariant) and
#     <suffix> lowercase kebab-case: ^[a-z0-9][a-z0-9._-]*$, at most
#     MAX_BRANCH_LEN characters in total; or
#   - dependabot/<anything>, opened by the author dependabot[bot] from this
#     repository (not a fork). This is a written exemption for Dependabot
#     version updates, decided from the pull request author, never from the
#     actor that started the run.
# Anything else fails, including main/master (a fork's default branch).
#
# Usage:
#   scripts/check_branch_name.sh BRANCH [--author LOGIN] [--cross-repo true|false]
#   scripts/check_branch_name.sh --help
#
# Exit codes: 0 allowed, 1 rejected, 2 usage error.
# =============================================================================

set -euo pipefail
export LC_ALL=C

ALLOWED_PREFIXES=("feat/" "fix/" "test/" "chore/")
MAX_BRANCH_LEN=100
DEPENDABOT_AUTHOR="dependabot[bot]"

usage() {
    sed -n '/^# Usage:/,/^# Exit codes/p' "$0" | sed 's/^# \{0,1\}//'
}

reject() {
    local branch="$1" reason="$2"
    printf "[FAIL]  branch '%s' %s\n" "$branch" "$reason" >&2
    local joined
    joined="$(printf '%s, ' "${ALLOWED_PREFIXES[@]}")"
    printf "[FAIL]  Allowed: %s followed by a lowercase-kebab-name (AGENTS.md, Branching & Pull Request Policy).\n" \
        "${joined%, }" >&2
    printf "[FAIL]  Rename it: git branch -m <prefix><name> && git push -u origin <prefix><name>, then open a new pull request.\n" >&2
    exit 1
}

branch=""
author=""
cross_repo="false"
have_branch=0
while (($# > 0)); do
    case "$1" in
        -h | --help)
            usage
            exit 0
            ;;
        --author)
            (($# >= 2)) || { echo "[FAIL]  --author needs a value" >&2; exit 2; }
            author="$2"
            shift 2
            ;;
        --cross-repo)
            (($# >= 2)) || { echo "[FAIL]  --cross-repo needs a value" >&2; exit 2; }
            case "$2" in
                true | false) cross_repo="$2" ;;
                *) echo "[FAIL]  --cross-repo takes true or false" >&2; exit 2 ;;
            esac
            shift 2
            ;;
        --)
            shift
            (($# == 1)) || { usage >&2; exit 2; }
            branch="$1"
            have_branch=1
            shift
            ;;
        -*)
            echo "[FAIL]  unknown option: $1" >&2
            exit 2
            ;;
        *)
            ((have_branch == 0)) || { echo "[FAIL]  only one branch name is accepted" >&2; exit 2; }
            branch="$1"
            have_branch=1
            shift
            ;;
    esac
done
((have_branch == 1)) || { usage >&2; exit 2; }

# Printed names are escaped so a crafted name cannot forge terminal output.
shown="$(printf '%q' "$branch")"

if [[ -z "$branch" ]]; then
    reject "$shown" "is empty"
fi
if ((${#branch} > MAX_BRANCH_LEN)); then
    reject "$shown" "is ${#branch} characters long; the maximum is ${MAX_BRANCH_LEN}"
fi
case "$branch" in
    main | master | HEAD | detached)
        reject "$shown" "is not a topic branch; never open a pull request from main, also not from a fork's main"
        ;;
esac

if [[ "$branch" == dependabot/* ]]; then
    if [[ "$author" == "$DEPENDABOT_AUTHOR" && "$cross_repo" == "false" ]]; then
        echo "[OK]    branch '$shown' is a Dependabot update branch (written exemption)"
        exit 0
    fi
    reject "$shown" "uses the dependabot/ prefix, which only Dependabot itself may use"
fi

for prefix in "${ALLOWED_PREFIXES[@]}"; do
    if [[ "$branch" == "$prefix"* ]]; then
        suffix="${branch#"$prefix"}"
        if [[ "$suffix" =~ ^[a-z0-9][a-z0-9._-]*$ ]]; then
            echo "[OK]    branch '$shown' follows the branch-prefix policy"
            exit 0
        fi
        reject "$shown" "has an invalid name after '${prefix}' (lowercase letters, digits, '.', '_' and '-' only, starting with a letter or digit)"
    fi
done

reject "$shown" "does not start with an allowed prefix"

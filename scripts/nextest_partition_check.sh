#!/usr/bin/env bash
# =============================================================================
# nextest_partition_check.sh — prove that the CI test partitions drop nothing
# =============================================================================
# The `test` job of .github/workflows/ci.yml runs
#   cargo nextest run --locked --workspace --all-targets --all-features --partition hash:K/N
# on N runners (ADR 2026-12-12 "CI Wall Time", amendment "Partitioned Test
# Phase"). This script lists the full selection of the same command and the
# selection of every partition K = 1..N (lists only, no test is run) and fails
# unless the partitions are pairwise disjoint and their union is exactly the
# full selection, so no test can be silently skipped by the partitioning.
#
# Usage:
#   scripts/nextest_partition_check.sh <N>
#       list with cargo-nextest (test binaries must already be built)
#   scripts/nextest_partition_check.sh --compare <full.txt> <part1.txt> ... <partN.txt>
#       compare prepared lists, one "<binary-id> <test-name>" per line
#       (used by the invariant tests; no cargo involved)
# Exit status: 0 when the partitions cover the full selection exactly once,
# 1 otherwise, 2 for a usage error.
# =============================================================================
set -euo pipefail

readonly MAX_PARTITIONS=16

usage() {
    echo "usage: scripts/nextest_partition_check.sh <N> | --compare <full> <part>..." >&2
    exit 2
}

# compare <full> <part>...: every line of <full> appears in exactly one part,
# and no part holds a line outside <full>.
# Runs in a subshell so its EXIT trap removes only its own scratch directory.
compare() (
    local full="$1"
    shift
    local work
    work="$(mktemp -d)"
    trap 'rm -rf -- "$work"' EXIT
    LC_ALL=C sort "$full" > "$work/full"
    if [[ -n "$(LC_ALL=C uniq -d "$work/full")" ]]; then
        echo "[ERROR] the full list has duplicate entries" >&2
        return 1
    fi
    local full_count
    full_count="$(wc -l < "$work/full")"
    if (( full_count == 0 )); then
        echo "[ERROR] the full list is empty" >&2
        return 1
    fi
    local k=0 sum=0 count
    : > "$work/all"
    for part in "$@"; do
        k=$((k + 1))
        count="$(wc -l < "$part")"
        echo "[INFO]  partition ${k}/$#: ${count} tests"
        sum=$((sum + count))
        cat "$part" >> "$work/all"
    done
    LC_ALL=C sort "$work/all" > "$work/all.sorted"
    local dup
    dup="$(LC_ALL=C uniq -d "$work/all.sorted" | sed -n 1,5p)"
    if [[ -n "$dup" ]]; then
        echo "[ERROR] tests in more than one partition:" >&2
        echo "$dup" >&2
        return 1
    fi
    local missing extra
    missing="$(LC_ALL=C comm -23 "$work/full" "$work/all.sorted" | sed -n 1,5p)"
    extra="$(LC_ALL=C comm -13 "$work/full" "$work/all.sorted" | sed -n 1,5p)"
    if [[ -n "$missing" ]]; then
        echo "[ERROR] tests in no partition:" >&2
        echo "$missing" >&2
        return 1
    fi
    if [[ -n "$extra" ]]; then
        echo "[ERROR] partition tests outside the full selection:" >&2
        echo "$extra" >&2
        return 1
    fi
    if (( sum != full_count )); then
        echo "[ERROR] ${sum} partition tests for ${full_count} selected tests" >&2
        return 1
    fi
    echo "[OK]    ${full_count} tests, each in exactly one of $# partitions"
)

# list_selected [nextest args...]: "<binary-id> <test-name>" of every test the
# selection matches (ignored tests are not run by the reference command either).
list_selected() {
    cargo nextest list --locked --workspace --all-targets --all-features \
        --message-format json "$@" |
        jq -r '."rust-suites" | to_entries[] | .key as $bin
               | .value.testcases | to_entries[]
               | select(.value."filter-match".status == "matches")
               | "\($bin) \(.key)"'
}

[[ $# -ge 1 ]] || usage
if [[ "$1" == "--compare" ]]; then
    shift
    [[ $# -ge 2 ]] || usage
    for f in "$@"; do
        [[ -f "$f" ]] || { echo "[ERROR] no such list: $f" >&2; exit 2; }
    done
    compare "$@"
    exit $?
fi

[[ $# -eq 1 && "$1" =~ ^[1-9][0-9]*$ ]] || usage
readonly N="$1"
(( N >= 2 && N <= MAX_PARTITIONS )) || usage
command -v jq >/dev/null || { echo "[ERROR] jq is required" >&2; exit 2; }

work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
list_selected > "$work/full"
parts=()
for ((k = 1; k <= N; k++)); do
    list_selected --partition "hash:${k}/${N}" > "$work/part${k}"
    parts+=("$work/part${k}")
done
compare "$work/full" "${parts[@]}"

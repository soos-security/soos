#!/usr/bin/env bash
# Runs the Node contract suite of the lock-screen eyes core (GitHub #840, architect spec
# `AI/architect_spec_lock_eyes.md` §9.2 and §9.4): every `tests/lock-eyes/*.test.mjs` against
# the dependency-free `packaging/quickshell/SoosLockEyes/core/*.mjs`.
#
# No package manager and nothing downloaded: `node --test` with the files listed by a shell
# glob (a directory argument fails on Node >= 22). Node 20 or newer is required.

set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

if ! command -v node > /dev/null 2>&1; then
    echo "lock_eyes_tests: node is not installed (Node 20 or newer is required)." >&2
    exit 1
fi

version="$(node --version)"
major="${version#v}"
major="${major%%.*}"
if ! [[ "$major" =~ ^[0-9]+$ ]] || (( major < 20 )); then
    echo "lock_eyes_tests: Node 20 or newer is required, found ${version}." >&2
    exit 1
fi

shopt -s nullglob
files=(tests/lock-eyes/*.test.mjs)
shopt -u nullglob
if (( ${#files[@]} == 0 )); then
    echo "lock_eyes_tests: no tests/lock-eyes/*.test.mjs file found." >&2
    exit 1
fi

exec node --test "${files[@]}"

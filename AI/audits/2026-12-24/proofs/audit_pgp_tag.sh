#!/usr/bin/env bash
# Audit proof for F-072 (verifier V-low-install-ci-low): does scripts/release_verify_tag.sh accept
# an annotated tag that carries a PGP signature (key present in the caller's GnuPG keyring, NOT
# listed in packaging/release_signers)?
#
# Everything runs in a scratch repository in the given scratch directory with a throw-away GNUPGHOME
# and a throw-away SSH key. Nothing in a soos checkout is written; the script under test is only
# executed (it reads git and writes to stdout/stderr). No network.
#
# Usage: audit_pgp_tag.sh <worktree> <scratch-dir>
set -euo pipefail
WT="${1:?worktree}"
T="${2:?scratch dir}"
SCRIPT="${WT}/scripts/release_verify_tag.sh"

[[ "${T}" == /* ]] || { echo "refused: give an absolute scratch path" >&2; exit 2; }
[[ -z "$(ls -A -- "${T}" 2>/dev/null)" ]] || { echo "refused: the scratch directory must be absent or empty" >&2; exit 2; }
mkdir -p "${T}/repo" "${T}/gnupg" "${T}/gnupg-empty" "${T}/tmp"
chmod 700 "${T}/gnupg" "${T}/gnupg-empty"
export TMPDIR="${T}/tmp"
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=audit GIT_AUTHOR_EMAIL=audit@example.invalid
export GIT_COMMITTER_NAME=audit GIT_COMMITTER_EMAIL=audit@example.invalid
export GNUPGHOME="${T}/gnupg"

cleanup() {
    GNUPGHOME="${T}/gnupg" gpgconf --kill all >/dev/null 2>&1 || true
    GNUPGHOME="${T}/gnupg" gpgconf --remove-socketdir >/dev/null 2>&1 || true
    GNUPGHOME="${T}/gnupg-empty" gpgconf --kill all >/dev/null 2>&1 || true
    GNUPGHOME="${T}/gnupg-empty" gpgconf --remove-socketdir >/dev/null 2>&1 || true
}
trap cleanup EXIT

# The registered release signer: an SSH key, as Docs/RELEASING.md prescribes.
ssh-keygen -q -t ed25519 -N '' -C soos-release -f "${T}/release_key"
# A PGP key that is NOT registered anywhere in the repository; it only sits in the keyring.
gpg --batch --quiet --pinentry-mode loopback --passphrase '' \
    --quick-gen-key 'Unregistered Audit Key <unregistered@example.invalid>' ed25519 sign never
FPR="$(gpg --batch --list-keys --with-colons | awk -F: '/^fpr/ { print $10; exit }')"

cd "${T}/repo"
git init -q -b main
mkdir packaging
printf '# soos release signers\nsoos-release namespaces="git,file" %s\n' \
    "$(cut -d' ' -f1,2 "${T}/release_key.pub")" > packaging/release_signers
printf '[workspace.package]\nversion = "0.1.0"\n' > Cargo.toml
printf '# Changelog\n\n## [0.1.0] - 2026-12-25\n\n- audit fixture\n' > CHANGELOG.md
git add -A
git commit -q -m "chore: audit fixture"

run_case() {
    local label="$1" tag="$2" rc=0
    echo "=== ${label}"
    echo "signature armor in the tag object: $(git cat-file tag "refs/tags/${tag}" | grep -o 'BEGIN [A-Z ]*SIGNATURE' | head -n 1)"
    bash "${SCRIPT}" --main-ref main "${tag}" || rc=$?
    echo "exit code: ${rc}"
}

# Control A: tag signed with the registered SSH key -> must be accepted.
git -c gpg.format=ssh -c "user.signingkey=${T}/release_key.pub" tag -s v0.1.0 -m "soos 0.1.0 (ssh, registered)"
run_case "A. SSH tag, key registered in packaging/release_signers (expected: accepted)" v0.1.0
git tag -d v0.1.0 >/dev/null

# Case B: tag signed with the unregistered PGP key, verifier keyring holds that public key.
git -c gpg.format=openpgp -c "user.signingkey=${FPR}" tag -s v0.1.0 -m "soos 0.1.0 (pgp, unregistered)"
run_case "B. PGP tag, key NOT in packaging/release_signers but in the verifier's keyring (contract: refused)" v0.1.0

# Case C: the same PGP tag, verified with an empty keyring (the state of a fresh CI runner).
GNUPGHOME="${T}/gnupg-empty" run_case "C. same PGP tag, empty keyring (expected: refused)" v0.1.0

# Case D: the same PGP tag, verified with a keyring that only imported the public key: no
# secret key, no owner trust, no certification (a contributor's or a package signer's key).
mkdir -p "${T}/gnupg-pubonly"
chmod 700 "${T}/gnupg-pubonly"
gpg --batch --armor --export "${FPR}" > "${T}/unregistered.pub.asc"
GNUPGHOME="${T}/gnupg-pubonly" gpg --batch --quiet --import "${T}/unregistered.pub.asc"
echo "trust of the imported key (field 2 of the pub record; '-' or 'q' = unknown): $(GNUPGHOME="${T}/gnupg-pubonly" gpg --batch --list-keys --with-colons 2>/dev/null | awk -F: '/^pub/ { print $2; exit }')"
GNUPGHOME="${T}/gnupg-pubonly" run_case "D. same PGP tag, keyring with only the imported public key, unknown trust (contract: refused)" v0.1.0
GNUPGHOME="${T}/gnupg-pubonly" gpgconf --kill all >/dev/null 2>&1 || true
GNUPGHOME="${T}/gnupg-pubonly" gpgconf --remove-socketdir >/dev/null 2>&1 || true

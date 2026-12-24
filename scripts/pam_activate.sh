#!/usr/bin/env bash
# =============================================================================
# scripts/pam_activate.sh — activate the distribution's PAM profile of soos, with rollback
# =============================================================================
# Run as root by the `pam` phase of scripts/setup.sh (GitHub #707; owner decision of
# 2026-12-13; ADR 2026-12-18 "Setup Activates the Distribution PAM Profile by Default"). It is
# the only soos script that edits the shared PAM stack on its own. Every step is bounded and
# checked; on any failure after the first change the exact pre-step bytes (or the recorded
# authselect selection) are put back and verified, so the stack is never left half-edited.
#
# Order:
#   1. read-only checks: scripts/pam_stack_probe.sh verdict, family tool, stack shape; any
#      unmet condition is a skip (exit 3), nothing changed
#   2. scripts/pam_snapshot.sh snapshot: the pre-install store scripts/uninstall.sh restores
#      (an existing snapshot is kept); a failed snapshot is a skip, nothing changed
#   3. a private copy of what this step can change (<localstatedir>/lib/soos/state/
#      .pam-activate.XXXXXX, mode 0700), restored on failure
#   4. the family edit:
#        arch    <sysconfdir>/pam.d/system-auth: the four-line edit of
#                packaging/pam/arch/system-auth.snippet, only on the stock pambase auth
#                shape (or that shape with the notification rule already in place), after a
#                system-auth.soos-backup copy that scripts/uninstall.sh restores; written
#                through a temporary file in the same directory, same mode and owner, renamed
#        debian  pam-auth-update --package --enable soos soos-notify; when it leaves the stack
#                unchanged (a locally modified stack), --remove undoes its selection and the
#                step is a skip; a rollback runs --remove first, then restores the bytes and
#                deletes any common-* file the tool created
#        fedora  authselect select custom/soos <current features> --force, only from the
#                `local` profile the custom profile derives from; the current selection is
#                recorded first in <sysconfdir>/soos/authselect.previous (uninstall.sh); a
#                rollback reselects it and puts the record back as it was (or removes it)
#      Debian and Fedora tools only manage /etc: with another --sysconfdir they are a skip.
#   5. post-check: the probe reports `active`, the stack file is non-empty and still holds an
#      `auth` pam_unix.so rule with the same arguments as before (the password prompt stays);
#      Debian: also with try_first_pass, which pam-auth-update adds to a rule after the first
#
# Never touches pam.d/gdm-password (`soos-admin gdm` stays separate) or any other service file.
#
# Usage: pam_activate.sh --family <arch|debian|fedora> --sysconfdir <dir> --localstatedir <dir>
# Output: diagnostics on stderr, then exactly one line on stdout:
#   active<TAB><text>    the stack already calls pam_soos.so (nothing changed)       exit 0
#   done<TAB><text>      activated and verified                                     exit 0
#   skip<TAB><reason>    a condition is not met, nothing changed                     exit 3
#   fail<TAB><reason>    activation failed, the stack was restored and verified      exit 1
#   fail<TAB><reason>    activation failed and the restore is incomplete             exit 4
# Exit 2: usage error. Signals (HUP, INT, QUIT, TERM) restore like a failure.
# =============================================================================

set -euo pipefail
# Until the restoring traps below, nothing is changed: a signal is a skip.
trap 'exit 3' HUP INT QUIT TERM
umask 077
export LC_ALL=C

readonly MAX_STACK_BYTES=65536
readonly PROBE_TIMEOUT_S=5
readonly TOOL_TIMEOUT_S=60
readonly EXIT_SKIP=3
readonly EXIT_RESTORE_INCOMPLETE=4

# The two rules of packaging/pam/arch/system-auth.snippet, byte for byte (invariant SPA2).
readonly ARCH_FACE_RULE='auth  [success=4 default=ignore]  pam_soos.so'
readonly ARCH_EVENT_RULE='auth  optional                       pam_soos.so event=password-failed timeout_ms=20'
# The files pam-auth-update regenerates.
readonly DEBIAN_STACK_FILES=(common-auth common-account common-password common-session common-session-noninteractive)
# The only configuration directory pam-auth-update and authselect manage.
readonly PAM_TOOL_SYSCONFDIR="/etc"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROBE="${SCRIPT_DIR}/pam_stack_probe.sh"
SNAPSHOT="${SCRIPT_DIR}/pam_snapshot.sh"

usage_error() {
    printf 'pam_activate.sh: %s\n' "$1" >&2
    printf 'Usage: pam_activate.sh --family <arch|debian|fedora> --sysconfdir <dir> --localstatedir <dir>\n' >&2
    exit 2
}

FAMILY=""
SYSCONFDIR=""
LOCALSTATEDIR=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --family|--sysconfdir|--localstatedir)
            [[ $# -ge 2 ]] || usage_error "$1 needs a value"
            case "$1" in
                --family) FAMILY="$2" ;;
                --sysconfdir) SYSCONFDIR="$2" ;;
                --localstatedir) LOCALSTATEDIR="$2" ;;
            esac
            shift 2
            ;;
        *) usage_error "unknown argument" ;;
    esac
done
case "${FAMILY}" in
    arch|debian|fedora) ;;
    *) usage_error "--family must be arch, debian or fedora" ;;
esac
for dir in "${SYSCONFDIR}" "${LOCALSTATEDIR}"; do
    [[ "${dir}" == /* && "${dir}" != *[[:cntrl:]]* && "/${dir}/" != */../* ]] \
        || usage_error "--sysconfdir and --localstatedir must be absolute paths without '..'"
done

PAM_D="${SYSCONFDIR}/pam.d"
STATE_DIR="${LOCALSTATEDIR}/lib/soos/state"
AUTHSELECT_PREVIOUS_FILE="${SYSCONFDIR}/soos/authselect.previous"

# Verdict helpers: one stdout line, then exit.
skip() {
    printf 'skip\t%s\n' "$1"
    exit "${EXIT_SKIP}"
}

bounded() {
    local seconds="$1"
    shift
    if command -v timeout >/dev/null 2>&1; then
        timeout --kill-after=5 "${seconds}" "$@"
    else
        "$@"
    fi
}

# Verdict of the read-only probe: "<status>" or "<status> <file>".
probe_status() {
    local out
    out="$(bounded "${PROBE_TIMEOUT_S}" bash "${PROBE}" --sysconfdir "${SYSCONFDIR}" --family "${FAMILY}" 2>/dev/null)" || return 1
    [[ "${out}" != *$'\n'* ]] || return 1
    printf '%s\n' "${out}"
}

# Arguments of the first `auth` rule of pam_unix.so in $1 (the password rule), or nothing.
unix_rule_args() {
    local line body
    local -a words=()
    while IFS= read -r line || [[ -n "${line}" ]]; do
        body="${line%%#*}"
        read -r -a words <<< "${body}" || true
        [[ ${#words[@]} -ge 3 ]] || continue
        [[ "${words[0],,}" == auth || "${words[0],,}" == -auth ]] || continue
        local i=1
        if [[ "${words[1]}" == "["* ]]; then
            while [[ ${i} -lt ${#words[@]} && "${words[i]}" != *"]" ]]; do
                i=$((i + 1))
            done
        fi
        [[ "${words[i + 1]:-}" == pam_unix.so || "${words[i + 1]:-}" == */pam_unix.so ]] || continue
        printf 'found %s\n' "${words[*]:i + 2}"
        return 0
    done < <(head -c "${MAX_STACK_BYTES}" -- "$1")
    return 0
}

# A regular, non-empty, bounded stack file (a link is followed only for Fedora, where
# authselect manages pam.d through links).
stack_file_ok() {
    local file="$1" size
    [[ -f "${file}" && -r "${file}" && -s "${file}" ]] || return 1
    size="$(stat -L -c '%s' -- "${file}")" || return 1
    (( size <= MAX_STACK_BYTES ))
}

# =============================================================================
# Arch: the documented four-line edit, on the stock pambase auth shape only
# =============================================================================
# Fields of a rule line, joined by one space, comment removed ("" for a comment or blank line).
rule_key() {
    local body="${1%%#*}"
    local -a words=()
    read -r -a words <<< "${body}" || true
    printf '%s' "${words[*]}"
}

# Writes the edited system-auth ($1) to $2. Returns 1 when the auth section is not the stock
# pambase shape: right after `auth required pam_faillock.so preauth`, the next rules are exactly
#   shape A  -auth [success=2 default=ignore] pam_systemd_home.so
#            auth [success=1 default=bad] pam_unix.so <args>
#            auth [default=die] pam_faillock.so authfail
#            auth optional pam_permit.so
#   shape B  the same with the notification rule after pam_unix.so and both jumps already
#            widened (success=3, success=2): only the face rule is missing
# with only comment or blank lines between them, no continuation line anywhere, and no other
# pam_soos.so rule. The face rule goes right before the pam_systemd_home.so rule (after the
# comments that follow preauth, as in packaging/pam/arch/system-auth). Every other line is
# copied unchanged.
arch_edit() {
    local src="$1" dst="$2" line key n=0 i
    local -a lines=() rules=() rule_index=()
    while IFS= read -r line || [[ -n "${line}" ]]; do
        lines+=("${line}")
    done < <(head -c "${MAX_STACK_BYTES}" -- "${src}")
    for i in "${!lines[@]}"; do
        key="$(rule_key "${lines[i]}")"
        [[ -n "${key}" ]] || continue
        [[ "${key}" != *'\' ]] || return 1
        rules+=("${key}")
        rule_index+=("${i}")
    done
    local preauth=-1 soos_count=0
    for i in "${!rules[@]}"; do
        if [[ "${rules[i]}" == "auth required pam_faillock.so preauth" ]]; then
            [[ ${preauth} -lt 0 ]] || return 1
            preauth=${i}
        fi
        [[ "${rules[i]}" != *pam_soos.so* ]] || soos_count=$((soos_count + 1))
    done
    [[ ${preauth} -ge 0 ]] || return 1
    local home="${rules[preauth + 1]:-}" unix="${rules[preauth + 2]:-}" shape=""
    local -a after=("${rules[@]:preauth + 3:3}")
    if [[ ${soos_count} -eq 0 && "${home}" == "-auth [success=2 default=ignore] pam_systemd_home.so" \
            && ( "${unix}" == "auth [success=1 default=bad] pam_unix.so" || "${unix}" == "auth [success=1 default=bad] pam_unix.so "* ) \
            && "${after[0]:-}" == "auth [default=die] pam_faillock.so authfail" \
            && "${after[1]:-}" == "auth optional pam_permit.so" ]]; then
        shape=A
    elif [[ ${soos_count} -eq 1 && "${home}" == "-auth [success=3 default=ignore] pam_systemd_home.so" \
            && ( "${unix}" == "auth [success=2 default=bad] pam_unix.so" || "${unix}" == "auth [success=2 default=bad] pam_unix.so "* ) \
            && "${after[0]:-}" == "$(rule_key "${ARCH_EVENT_RULE}")" \
            && "${after[1]:-}" == "auth [default=die] pam_faillock.so authfail" \
            && "${after[2]:-}" == "auth optional pam_permit.so" ]]; then
        shape=B
    else
        return 1
    fi
    local home_line="${rule_index[preauth + 1]}"
    local unix_line="${rule_index[preauth + 2]}"
    {
        for i in "${!lines[@]}"; do
            line="${lines[i]}"
            if [[ ${i} -eq ${home_line} ]]; then
                printf '%s\n' "${ARCH_FACE_RULE}"
            fi
            if [[ "${shape}" == A && ${i} -eq ${home_line} ]]; then
                line="${line/success=2/success=3}"
            elif [[ "${shape}" == A && ${i} -eq ${unix_line} ]]; then
                line="${line/success=1/success=2}"
            fi
            printf '%s\n' "${line}"
            if [[ "${shape}" == A && ${i} -eq ${unix_line} ]]; then
                printf '%s\n' "${ARCH_EVENT_RULE}"
            fi
        done
    } > "${dst}"
}

# Replaces $1 with the bytes of $2: temporary file in the same directory, mode and owner of
# $3, flushed, renamed. Never through a link.
atomic_replace() {
    local target="$1" source="$2" reference="$3" tmp
    [[ ! -L "${target}" ]] || return 1
    tmp="$(mktemp "$(dirname -- "${target}")/.soos-activate.XXXXXX")" || return 1
    if ! cat -- "${source}" > "${tmp}" \
            || ! chmod --reference="${reference}" -- "${tmp}" \
            || ! chmod go-w -- "${tmp}"; then
        rm -f -- "${tmp}"
        return 1
    fi
    if [[ "$(id -u)" == 0 ]] && ! chown --reference="${reference}" -- "${tmp}"; then
        rm -f -- "${tmp}"
        return 1
    fi
    if command -v sync >/dev/null 2>&1 && ! sync -- "${tmp}"; then
        rm -f -- "${tmp}"
        return 1
    fi
    if ! mv -f -- "${tmp}" "${target}"; then
        rm -f -- "${tmp}"
        return 1
    fi
    if command -v sync >/dev/null 2>&1; then
        sync -- "$(dirname -- "${target}")" || true
    fi
}

# =============================================================================
# Read-only checks (a skip changes nothing)
# =============================================================================
for tool in cat chmod cmp cp head mktemp mv rm stat; do
    command -v "${tool}" >/dev/null 2>&1 || skip "the tool ${tool} is missing"
done
[[ "$(id -u)" != 0 ]] || command -v chown >/dev/null 2>&1 || skip "the tool chown is missing"
[[ -f "${PROBE}" ]] || skip "scripts/pam_stack_probe.sh is missing"
[[ -f "${SNAPSHOT}" ]] || skip "scripts/pam_snapshot.sh is missing"

verdict="$(probe_status)" || skip "the PAM stack probe gave no answer"
status="${verdict%%$'\t'*}"
case "${status}" in
    active)
        printf 'active\t%s\n' "${verdict#*$'\t'}"
        exit 0
        ;;
    inactive|gdm-active|notify-only) ;;
    unreadable) skip "the PAM stack cannot be read (${verdict#*$'\t'})" ;;
    *) skip "the PAM stack probe gave an unexpected answer" ;;
esac

TARGET=""
case "${FAMILY}" in
    arch)
        TARGET="${PAM_D}/system-auth"
        [[ ! -L "${TARGET}" ]] || skip "${TARGET} is a symbolic link"
        stack_file_ok "${TARGET}" || skip "${TARGET} is missing, empty, unreadable or larger than ${MAX_STACK_BYTES} bytes"
        if [[ -e "${TARGET}.soos-backup" || -L "${TARGET}.soos-backup" ]]; then
            skip "${TARGET}.soos-backup already exists (an earlier manual edit?): activate by hand, Docs/DISTRIBUTION_DEPLOYMENT.md section 5.2"
        fi
        ;;
    debian)
        [[ "${SYSCONFDIR}" == "${PAM_TOOL_SYSCONFDIR}" ]] || skip "pam-auth-update only manages /etc, not ${SYSCONFDIR}"
        command -v pam-auth-update >/dev/null 2>&1 || skip "pam-auth-update is not installed"
        TARGET="${PAM_D}/common-auth"
        stack_file_ok "${TARGET}" || skip "${TARGET} is missing, empty, unreadable or too large"
        ;;
    fedora)
        [[ "${SYSCONFDIR}" == "${PAM_TOOL_SYSCONFDIR}" ]] || skip "authselect only manages /etc, not ${SYSCONFDIR}"
        command -v authselect >/dev/null 2>&1 || skip "authselect is not installed"
        [[ -d "${SYSCONFDIR}/authselect/custom/soos" ]] || skip "the custom/soos authselect profile is not installed"
        CURRENT="$(bounded "${PROBE_TIMEOUT_S}" authselect current --raw 2>/dev/null)" || CURRENT=""
        [[ -n "${CURRENT}" ]] || skip "authselect does not manage this PAM stack (no current profile): activate by hand, Docs/DISTRIBUTION_DEPLOYMENT.md section 4.3"
        [[ "${CURRENT}" != *$'\n'* && "${CURRENT}" =~ ^[A-Za-z0-9/_.\ -]+$ ]] || skip "authselect current --raw gave an unexpected answer"
        read -r -a SELECTION <<< "${CURRENT}"
        [[ "${SELECTION[0]}" == local ]] || skip "the authselect profile is ${SELECTION[0]}, not local, the profile custom/soos derives from: activate by hand, Docs/DISTRIBUTION_DEPLOYMENT.md section 4.3"
        FEATURES=("${SELECTION[@]:1}")
        for feature in "${FEATURES[@]}"; do
            [[ "${feature}" =~ ^[a-z0-9-]+$ ]] || skip "authselect current --raw lists an unexpected feature"
        done
        TARGET="${PAM_D}/system-auth"
        stack_file_ok "${TARGET}" || skip "${TARGET} is missing, empty, unreadable or too large"
        ;;
esac
UNIX_BEFORE="$(unix_rule_args "${TARGET}")"
[[ "${UNIX_BEFORE}" == found* ]] || skip "${TARGET} has no auth rule of pam_unix.so (the password rule this step must keep)"
if [[ "${FAMILY}" == arch ]]; then
    arch_edit "${TARGET}" /dev/null \
        || skip "${TARGET} is not the stock pambase auth stack this step knows: activate by hand, Docs/DISTRIBUTION_DEPLOYMENT.md section 5.2"
fi

[[ ! -L "${LOCALSTATEDIR}/lib/soos" && ! -L "${STATE_DIR}" ]] || skip "the soos state directory is a symbolic link"
[[ -d "${STATE_DIR}" ]] || mkdir -p -m 0700 -- "${STATE_DIR}" || skip "cannot create ${STATE_DIR}"
WORK="$(mktemp -d "${STATE_DIR}/.pam-activate.XXXXXX")" || skip "cannot create a private directory in ${STATE_DIR}"
cleanup_work() { rm -rf -- "${WORK}"; }
trap cleanup_work EXIT

if [[ "${FAMILY}" == arch ]]; then
    arch_edit "${TARGET}" "${WORK}/system-auth.new" || skip "${TARGET} changed while it was read"
fi

# =============================================================================
# Snapshot, private copy, edit, post-check, restore
# =============================================================================
bash "${SNAPSHOT}" snapshot --sysconfdir "${SYSCONFDIR}" --localstatedir "${LOCALSTATEDIR}" >&2 \
    || skip "scripts/pam_snapshot.sh could not record the PAM stack, so it was not activated"

# The private copy of everything this step can change.
case "${FAMILY}" in
    arch) cp -p -- "${TARGET}" "${WORK}/system-auth" || skip "cannot copy ${TARGET}" ;;
    debian)
        for name in "${DEBIAN_STACK_FILES[@]}"; do
            if [[ -e "${PAM_D}/${name}" || -L "${PAM_D}/${name}" ]]; then
                [[ -f "${PAM_D}/${name}" && ! -L "${PAM_D}/${name}" ]] || skip "${PAM_D}/${name} is not a regular file"
                cp -p -- "${PAM_D}/${name}" "${WORK}/${name}" || skip "cannot copy ${PAM_D}/${name}"
            fi
        done
        ;;
    fedora)
        if [[ -e "${AUTHSELECT_PREVIOUS_FILE}" || -L "${AUTHSELECT_PREVIOUS_FILE}" ]]; then
            [[ -f "${AUTHSELECT_PREVIOUS_FILE}" && ! -L "${AUTHSELECT_PREVIOUS_FILE}" ]] \
                || skip "${AUTHSELECT_PREVIOUS_FILE} is not a regular file"
            cp -p -- "${AUTHSELECT_PREVIOUS_FILE}" "${WORK}/authselect.previous.orig" \
                || skip "cannot copy ${AUTHSELECT_PREVIOUS_FILE}"
        fi
        ;;
esac

# Debian: the profiles this step enables, and the ones a rollback removes again (soos-notify is
# left enabled when the stack already had the notification rule before this step).
DEBIAN_REMOVE=(soos soos-notify)
[[ "${status}" == notify-only ]] && DEBIAN_REMOVE=(soos)

# True when no common-* file differs from its private copy and none was created.
debian_unchanged() {
    local name
    for name in "${DEBIAN_STACK_FILES[@]}"; do
        if [[ -f "${WORK}/${name}" ]]; then
            cmp -s -- "${PAM_D}/${name}" "${WORK}/${name}" || return 1
        elif [[ -e "${PAM_D}/${name}" || -L "${PAM_D}/${name}" ]]; then
            return 1
        fi
    done
}

# Undoes the selection pam-auth-update recorded for this step (debconf and /var/lib/pam).
debian_remove() {
    bounded "${TOOL_TIMEOUT_S}" pam-auth-update --package --remove "${DEBIAN_REMOVE[@]}" >&2
}

CHANGED=false
BACKUP_CREATED=false
RECORD_WRITTEN=false

# Puts back what this step changed and checks it. Returns 1 when the restore is incomplete.
restore() {
    local ok=0 name now
    case "${FAMILY}" in
        arch)
            if [[ "${CHANGED}" == true ]] && ! cmp -s -- "${TARGET}" "${WORK}/system-auth"; then
                atomic_replace "${TARGET}" "${WORK}/system-auth" "${WORK}/system-auth" || ok=1
            fi
            cmp -s -- "${TARGET}" "${WORK}/system-auth" || ok=1
            # Only a backup holding the private copy, or a prefix of it (a signal during the
            # write), is ours; it may also be absent (a signal before the write).
            if [[ "${BACKUP_CREATED}" == true && ${ok} -eq 0 ]]; then
                if [[ -f "${TARGET}.soos-backup" && ! -L "${TARGET}.soos-backup" ]] \
                        && cmp -s -- "${TARGET}.soos-backup" \
                            <(head -c "$(stat -c '%s' -- "${TARGET}.soos-backup")" -- "${WORK}/system-auth"); then
                    rm -f -- "${TARGET}.soos-backup" || ok=1
                fi
            fi
            ;;
        debian)
            # The recorded selection first, then the exact bytes: a byte restore alone would
            # leave pam-auth-update's own state saying soos is enabled.
            if [[ "${CHANGED}" == true ]]; then
                debian_remove || ok=1
            fi
            for name in "${DEBIAN_STACK_FILES[@]}"; do
                if [[ -f "${WORK}/${name}" ]]; then
                    if ! cmp -s -- "${PAM_D}/${name}" "${WORK}/${name}"; then
                        atomic_replace "${PAM_D}/${name}" "${WORK}/${name}" "${WORK}/${name}" || ok=1
                    fi
                    cmp -s -- "${PAM_D}/${name}" "${WORK}/${name}" || ok=1
                elif [[ -f "${PAM_D}/${name}" && ! -L "${PAM_D}/${name}" ]]; then
                    # Created by this step: it did not exist before.
                    rm -f -- "${PAM_D}/${name}" || ok=1
                fi
            done
            ;;
        fedora)
            if [[ "${CHANGED}" == true ]]; then
                # shellcheck disable=SC2086 # The selection is a profile id and feature words.
                bounded "${TOOL_TIMEOUT_S}" authselect select ${CURRENT} --force >/dev/null 2>&1 || ok=1
                now="$(bounded "${PROBE_TIMEOUT_S}" authselect current --raw 2>/dev/null)" || now=""
                [[ "${now}" == "${CURRENT}" ]] || ok=1
            fi
            if [[ "${RECORD_WRITTEN}" == true ]]; then
                if [[ -f "${WORK}/authselect.previous.orig" ]]; then
                    atomic_replace "${AUTHSELECT_PREVIOUS_FILE}" "${WORK}/authselect.previous.orig" \
                        "${WORK}/authselect.previous.orig" || ok=1
                    cmp -s -- "${AUTHSELECT_PREVIOUS_FILE}" "${WORK}/authselect.previous.orig" || ok=1
                else
                    rm -f -- "${AUTHSELECT_PREVIOUS_FILE}" || ok=1
                fi
            fi
            ;;
    esac
    return "${ok}"
}

fail() {
    local reason="$1"
    # A second Ctrl-C must not stop the restore.
    trap '' HUP INT QUIT TERM
    if restore; then
        printf 'fail\t%s; the PAM stack was restored to its content before this step\n' "${reason}"
        exit 1
    fi
    case "${FAMILY}" in
        arch) printf 'fail\t%s, and the restore is INCOMPLETE: copy %s back to %s as root\n' "${reason}" "${WORK}/system-auth" "${TARGET}" ;;
        debian) printf 'fail\t%s, and the restore is INCOMPLETE: as root run pam-auth-update --package --remove %s, then copy the files of %s back to %s\n' "${reason}" "${DEBIAN_REMOVE[*]}" "${WORK}" "${PAM_D}" ;;
        fedora) printf 'fail\t%s, and the restore is INCOMPLETE: run as root: authselect select %s --force\n' "${reason}" "${CURRENT}" ;;
    esac
    # The private copy is the way back: it is kept.
    trap - EXIT
    exit "${EXIT_RESTORE_INCOMPLETE}"
}

on_signal() {
    fail "interrupted by signal $1"
}
trap 'on_signal HUP' HUP
trap 'on_signal INT' INT
trap 'on_signal QUIT' QUIT
trap 'on_signal TERM' TERM

case "${FAMILY}" in
    arch)
        # The backup scripts/uninstall.sh restores (Docs/DISTRIBUTION_DEPLOYMENT.md section 5.2).
        # Set before the write: a signal during it still lets the restore remove what was written.
        BACKUP_CREATED=true
        (set -C; cat -- "${WORK}/system-auth" > "${TARGET}.soos-backup") 2>/dev/null \
            || fail "could not write ${TARGET}.soos-backup"
        chmod --reference="${WORK}/system-auth" -- "${TARGET}.soos-backup" \
            || fail "could not set the mode of ${TARGET}.soos-backup"
        CHANGED=true
        atomic_replace "${TARGET}" "${WORK}/system-auth.new" "${WORK}/system-auth" \
            || fail "could not write ${TARGET}"
        ;;
    debian)
        CHANGED=true
        bounded "${TOOL_TIMEOUT_S}" pam-auth-update --package --enable soos soos-notify >&2 \
            || fail "pam-auth-update --package --enable soos soos-notify failed"
        # pam-auth-update --package leaves a locally modified stack as it is (exit 0): undo the
        # selection it recorded and skip, nothing else changed.
        if debian_unchanged; then
            trap '' HUP INT QUIT TERM
            debian_remove || fail "pam-auth-update left the stack unchanged (locally modified?) and its recorded selection could not be removed"
            debian_unchanged || fail "the stack changed while its recorded selection was removed"
            printf 'skip\tpam-auth-update left %s unchanged (a locally modified stack?): activate by hand, Docs/DISTRIBUTION_DEPLOYMENT.md\n' "${TARGET}"
            exit "${EXIT_SKIP}"
        fi
        ;;
    fedora)
        mkdir -p -m 0755 -- "${SYSCONFDIR}/soos" || fail "cannot create ${SYSCONFDIR}/soos"
        printf '%s\n' "${CURRENT}" > "${WORK}/authselect.previous" || fail "cannot record the authselect selection"
        chmod 0644 -- "${WORK}/authselect.previous" || fail "cannot record the authselect selection"
        RECORD_WRITTEN=true
        atomic_replace "${AUTHSELECT_PREVIOUS_FILE}" "${WORK}/authselect.previous" "${WORK}/authselect.previous" \
            || fail "could not write ${AUTHSELECT_PREVIOUS_FILE}"
        CHANGED=true
        bounded "${TOOL_TIMEOUT_S}" authselect select custom/soos "${FEATURES[@]}" --force >&2 \
            || fail "authselect select custom/soos ${FEATURES[*]} --force failed"
        ;;
esac

# Post-check: active, non-empty, password rule kept.
after="$(probe_status)" || fail "the PAM stack probe gave no answer after the edit"
[[ "${after%%$'\t'*}" == active ]] || fail "the PAM stack probe does not report pam_soos.so as active after the edit"
stack_file_ok "${TARGET}" || fail "${TARGET} is empty or unreadable after the edit"
UNIX_AFTER="$(unix_rule_args "${TARGET}")"
# With the face rule in front, pam-auth-update writes the `Auth:` form of the unix profile instead
# of its `Auth-Initial:` form. try_first_pass still asks for the password when there is none yet.
[[ "${UNIX_AFTER}" == "${UNIX_BEFORE}" \
        || ( "${FAMILY}" == debian && "${UNIX_AFTER/ try_first_pass/}" == "${UNIX_BEFORE% }" ) ]] \
    || fail "${TARGET} no longer holds the original auth rule of pam_unix.so"
if [[ "${FAMILY}" == arch ]]; then
    cmp -s -- "${TARGET}" "${WORK}/system-auth.new" || fail "${TARGET} does not hold the edit that was written"
fi
trap '' HUP INT QUIT TERM

case "${FAMILY}" in
    arch) printf 'done\tpam_soos.so added to %s (backup %s.soos-backup)\n' "${TARGET}" "${TARGET}" ;;
    debian) printf 'done\tpam-auth-update --package --enable soos soos-notify (%s)\n' "${TARGET}" ;;
    fedora)
        printf 'done\tauthselect select custom/soos%s --force (previous selection in %s)\n' "${FEATURES[*]:+ ${FEATURES[*]}}" "${AUTHSELECT_PREVIOUS_FILE}"
        ;;
esac
exit 0

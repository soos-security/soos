#!/usr/bin/env bash
# =============================================================================
# scripts/pam_stack_probe.sh — read-only probe: does the active PAM stack call pam_soos.so?
# =============================================================================
# Used by scripts/setup.sh (GitHub #623, review finding SETAB-03) to tell a fresh host from
# one where the owner already activated pam_soos.so by hand, so that its detection block,
# plan and summary never claim "PAM is not activated" while an enrolled face already opens
# sudo, su or the display manager. setup.sh never edits the PAM stack; neither does this
# probe.
#
# It PARSES (never runs) the shared auth stack of the family below --sysconfdir:
#   arch    pam.d/system-auth
#   debian  pam.d/common-auth                       (written by pam-auth-update)
#   fedora  pam.d/system-auth, pam.d/password-auth, then authselect/system-auth and
#           authselect/password-auth (the files authselect manages; pam.d links to them)
# and then, for every family, pam.d/gdm-password: the GDM service file that
# `soos-admin gdm enable` edits (GitHub #623 review), so a host where soos runs only at the GDM
# login is not reported as inactive. Other per-service files are not read; `soos-admin pam
# check` is the per-service report.
# Nothing is executed: no PAM call, no authselect, no pam-auth-update.
#
# Bounds: at most the five files above, each a regular file (symbolic links are resolved,
# FIFOs and devices skipped), each read through `head -c MAX_STACK_BYTES`.
#
# Line assembly. On each physical line everything from '#' to the end of the line is removed
# first, so a backslash inside a comment never continues the line; a blank or comment-only line
# holds nothing and is skipped, even inside a continuation; a backslash that ends what is left,
# trailing blanks ignored, joins the next line. Checked against the Linux-PAM sources: in
# Linux-PAM 1.5 (_pam_assemble_line, libpam/pam_handlers.c) and 1.6 to 1.7
# (_pam_line_assemble, libpam_internal/pam_line.c), a physical line with a '#' after its content
# always ends the logical line, even when a backslash precedes the '#'; Linux-PAM 1.5 skips a
# blank or comment-only line inside a continuation, 1.6 and later end the logical line there.
# This probe joins in both cases on purpose: it can then only report "active" for a stack that
# Linux-PAM would parse as a broken rule, never "inactive" for one that runs pam_soos.so, which
# is the safe direction for a report (setup never acts on the verdict beyond its wording).
# The type is case-insensitive and may carry the '-' prefix, a bracketed control may span
# several words.
# A rule counts only when its type is `auth` and its module path ends in pam_soos.so. A rule
# with the argument `event=password-failed` is the password-failure notification hook (it
# never authenticates); any other one, an unknown `event=` value included (pam_soos.so warns
# and runs it as the face rule, crates/pam/src/config.rs), is the face rule.
#
# Usage: pam_stack_probe.sh --sysconfdir <absolute dir> --family <arch|debian|fedora>
# Output: exactly one line on stdout, the first that applies:
#   active<TAB><file>        a face rule of pam_soos.so is in the shared stack file <file>
#   gdm-active<TAB><file>    the only face rule of pam_soos.so is in the GDM file <file>
#   notify-only<TAB><file>   only the password-failure notification rule is in <file>
#   unreadable<TAB><file>    <file> exists but cannot be read (no verdict)
#   inactive                 no file above calls pam_soos.so
# Exit codes: 0 verdict printed, 2 usage error.
# =============================================================================

set -euo pipefail

readonly MAX_STACK_BYTES=65536
readonly MAX_PATH_LEN=4096

usage_error() {
    printf 'pam_stack_probe.sh: %s\n' "$1" >&2
    printf 'Usage: pam_stack_probe.sh --sysconfdir <absolute dir> --family <arch|debian|fedora>\n' >&2
    exit 2
}

SYSCONFDIR=""
FAMILY=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --sysconfdir|--family)
            [[ $# -ge 2 ]] || usage_error "$1 needs a value"
            if [[ "$1" == "--sysconfdir" ]]; then
                SYSCONFDIR="$2"
            else
                FAMILY="$2"
            fi
            shift 2
            ;;
        *) usage_error "unknown argument" ;;
    esac
done
[[ "${SYSCONFDIR}" == /* && ${#SYSCONFDIR} -le ${MAX_PATH_LEN} ]] \
    || usage_error "--sysconfdir must be an absolute path"
[[ "${SYSCONFDIR}" != *[[:cntrl:]]* ]] || usage_error "--sysconfdir must not hold control characters"

STACK_FILES=()
case "${FAMILY}" in
    arch) STACK_FILES=("${SYSCONFDIR}/pam.d/system-auth") ;;
    debian) STACK_FILES=("${SYSCONFDIR}/pam.d/common-auth") ;;
    fedora)
        STACK_FILES=("${SYSCONFDIR}/pam.d/system-auth" "${SYSCONFDIR}/pam.d/password-auth"
            "${SYSCONFDIR}/authselect/system-auth" "${SYSCONFDIR}/authselect/password-auth")
        ;;
    *) usage_error "--family must be arch, debian or fedora" ;;
esac
readonly GDM_FILE="${SYSCONFDIR}/pam.d/gdm-password"

# Classifies one logical stack line: prints "face" or "event" for an auth rule of
# pam_soos.so, nothing otherwise.
classify_line() {
    local line="${1%%#*}" type control_end=1 module arg
    local -a words=()
    # read -a splits on blanks only: no pathname expansion.
    read -r -a words <<< "${line}" || true
    [[ ${#words[@]} -ge 3 ]] || return 0
    type="${words[0],,}"
    type="${type#-}"
    [[ "${type}" == "auth" ]] || return 0
    if [[ "${words[1]}" == "["* ]]; then
        while [[ ${control_end} -lt ${#words[@]} && "${words[control_end]}" != *"]" ]]; do
            control_end=$((control_end + 1))
        done
    fi
    module="${words[control_end + 1]:-}"
    [[ "${module##*/}" == "pam_soos.so" ]] || return 0
    for arg in "${words[@]:control_end + 2}"; do
        if [[ "${arg}" == "event=password-failed" ]]; then
            printf 'event\n'
            return 0
        fi
    done
    printf 'face\n'
}

# Prints "face" when the file holds a face rule, else "event" when it holds the
# notification rule, else nothing. Reads at most MAX_STACK_BYTES.
scan_file() {
    local file="$1" raw body logical="" kind found=""
    while IFS= read -r raw || [[ -n "${raw}" ]]; do
        # Linux-PAM order: drop the comment, skip a line with nothing left (it never ends a
        # continuation), drop trailing blanks, then test for the continuation backslash.
        body="${raw%%#*}"
        [[ "${body}" == *[![:blank:]]* ]] || continue
        body="${body%"${body##*[![:blank:]]}"}"
        if [[ "${body}" == *'\' ]]; then
            logical+="${body%\\} "
            continue
        fi
        logical+="${body}"
        kind="$(classify_line "${logical}")"
        logical=""
        if [[ "${kind}" == "face" ]]; then
            printf 'face\n'
            return 0
        fi
        if [[ "${kind}" == "event" ]]; then
            found="event"
        fi
    done < <(head -c "${MAX_STACK_BYTES}" -- "${file}")
    if [[ -n "${logical}" && "$(classify_line "${logical}")" == "face" ]]; then
        printf 'face\n'
        return 0
    fi
    if [[ -n "${found}" ]]; then
        printf '%s\n' "${found}"
    fi
}

notify_file=""
unreadable_file=""
gdm_face=false
for file in "${STACK_FILES[@]}" "${GDM_FILE}"; do
    [[ -f "${file}" ]] || continue
    if [[ ! -r "${file}" ]]; then
        [[ -n "${unreadable_file}" ]] || unreadable_file="${file}"
        continue
    fi
    case "$(scan_file "${file}")" in
        face)
            if [[ "${file}" == "${GDM_FILE}" ]]; then
                gdm_face=true
                continue
            fi
            printf 'active\t%s\n' "${file}"
            exit 0
            ;;
        event) [[ -n "${notify_file}" ]] || notify_file="${file}" ;;
    esac
done
# A face rule read in the GDM file is a fact; an unreadable shared stack only a doubt.
if [[ "${gdm_face}" == true ]]; then
    printf 'gdm-active\t%s\n' "${GDM_FILE}"
elif [[ -n "${unreadable_file}" ]]; then
    printf 'unreadable\t%s\n' "${unreadable_file}"
elif [[ -n "${notify_file}" ]]; then
    printf 'notify-only\t%s\n' "${notify_file}"
else
    printf 'inactive\n'
fi
exit 0

#!/usr/bin/env bash
# =============================================================================
# scripts/uninstall.sh — Safe Uninstallation and Rollback for soos
# =============================================================================
# Safely rolls back PAM configuration, stops and disables systemd services,
# removes installed binaries and PAM shared libraries, and optionally preserves
# or purges biometric templates and cryptographic master keys.
#
# Supported Options:
#   -d, --destdir <DIR>      Staging destination root directory (default: /)
#   --prefix <DIR>           Installation prefix (default: /usr)
#   --sysconfdir <DIR>       Configuration directory (default: /etc)
#   --localstatedir <DIR>    State directory (default: /var)
#   --runstatedir <DIR>      Runtime directory (default: /run)
#   --pam-dir <DIR>          Explicit PAM module directory
#   --keep-data              Preserve biometric database, master key, and evidence (DEFAULT)
#   --purge-data             Permanently purge all biometric templates and cryptographic keys
#   --remove-companion       Also remove the per-user remote companion: runs
#                            scripts/install_remote.sh --uninstall as each user that has it
#                            (with --purge-data, --uninstall --purge also deletes its stores)
#   --skip-systemd           Skip systemctl reload/disable operations
#   --dry-run                Display uninstallation plan without modifying filesystem
#   -h, --help               Display this help message
#
# Invariants:
#   - PAM stack is restored to a safe state without breaking authentication.
#   - PAM files are only replaced atomically and durably (temp file in the same
#     directory, checked fsync, rename, checked directory fsync); a failed write, a stale
#     *.soos-backup or a residual pam_soos.so line that cannot be removed under the rules
#     of step 2 keeps the file and pam_soos.so, and the script exits 1 (GitHub #166, #484).
#   - The rollback is verified against the pre-install snapshot recorded by
#     scripts/pam_snapshot.sh (/var/lib/soos/state/pam-backup), which is
#     discarded only once the PAM state is identical.
#   - Biometric data and master key are preserved unless --purge-data is explicitly specified;
#     --purge-data destroys the keys first (GitHub #556).
#   - The per-user remote companion (scripts/install_remote.sh) is removed only with
#     --remove-companion, on the live system, by running scripts/install_remote.sh
#     --uninstall as that user through runuser with a cleared environment: root never drives
#     a user manager itself and never runs Tailscale. Its stores go only with --purge-data
#     --remove-companion together. Any companion left (no option, a staged root or a failed
#     removal) is reported with the removal commands and the script exits 2 instead of
#     reporting a clean uninstall (GitHub #557, ADR 2026-12-11).
#
# Exit status: 0 clean uninstall; 1 incomplete PAM rollback (or a usage error); 2 the system
# install is removed but a per-user remote companion is still installed.
# =============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Terminal Colors
if [[ -t 1 ]]; then
    readonly GREEN='\033[0;32m'
    readonly RED='\033[0;31m'
    readonly YELLOW='\033[1;33m'
    readonly BLUE='\033[0;34m'
    readonly BOLD='\033[1m'
    readonly NC='\033[0m'
else
    readonly GREEN=''
    readonly RED=''
    readonly YELLOW=''
    readonly BLUE=''
    readonly BOLD=''
    readonly NC=''
fi

info()    { echo -e "${BLUE}[INFO]${NC}  $*"; }
success() { echo -e "${GREEN}[OK]${NC}    $*"; }
warn()    { echo -e "${YELLOW}[WARN]${NC}  $*"; }
error()   { echo -e "${RED}[ERROR]${NC} $*" >&2; }

DESTDIR=""
PREFIX="/usr"
SYSCONFDIR="/etc"
LOCALSTATEDIR="/var"
RUNSTATEDIR="/run"
PAM_DIR=""
KEEP_DATA=true
PURGE_DATA=false
REMOVE_COMPANION=false
SKIP_SYSTEMD=false
DRY_RUN=false

usage() {
    cat <<EOF
Usage: $(basename "$0") [OPTIONS]

Safely uninstalls soos and rolls back PAM configurations.

Options:
  -d, --destdir <DIR>      Staging destination directory (default: /)
  --prefix <DIR>           Installation prefix (default: /usr)
  --sysconfdir <DIR>       Configuration directory (default: /etc)
  --localstatedir <DIR>    State directory (default: /var)
  --runstatedir <DIR>      Runtime directory (default: /run)
  --pam-dir <DIR>          Explicit PAM module directory (auto-detected if omitted)
  --keep-data              Preserve biometric templates, evidence, and master key (DEFAULT)
  --purge-data             Permanently remove /var/lib/soos and cryptographic keys
  --remove-companion       Also remove the per-user remote companion on the live system:
                           runs scripts/install_remote.sh --uninstall as each user that has it
                           (with --purge-data it also deletes the companion stores); the
                           Tailscale Serve/Funnel commands are printed, never run
  --skip-systemd           Skip systemctl stop, disable, and reload operations
  --dry-run                Print actions without modifying filesystem
  -h, --help               Display this help message and exit

Exit status: 0 clean uninstall, 1 incomplete PAM rollback, 2 a per-user remote companion
(scripts/install_remote.sh) is still installed: remove it as that user.
EOF
}

# Parse command line options
while [[ $# -gt 0 ]]; do
    case "$1" in
        -d|--destdir)
            DESTDIR="$2"
            shift 2
            ;;
        --prefix)
            PREFIX="$2"
            shift 2
            ;;
        --sysconfdir)
            SYSCONFDIR="$2"
            shift 2
            ;;
        --localstatedir)
            LOCALSTATEDIR="$2"
            shift 2
            ;;
        --runstatedir)
            RUNSTATEDIR="$2"
            shift 2
            ;;
        --pam-dir)
            PAM_DIR="$2"
            shift 2
            ;;
        --keep-data)
            KEEP_DATA=true
            PURGE_DATA=false
            shift
            ;;
        --purge-data)
            PURGE_DATA=true
            KEEP_DATA=false
            shift
            ;;
        --remove-companion)
            REMOVE_COMPANION=true
            shift
            ;;
        --skip-systemd)
            SKIP_SYSTEMD=true
            shift
            ;;
        --dry-run)
            DRY_RUN=true
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            error "Unknown option: $1"
            usage >&2
            exit 1
            ;;
    esac
done

DESTDIR="${DESTDIR%/}"

TARGET_BIN_DIR="${DESTDIR}${PREFIX}/bin"
TARGET_LIBEXEC_DIR="${DESTDIR}${PREFIX}/libexec/soos"
TARGET_SYSTEMD_DIR="${DESTDIR}${SYSCONFDIR}/systemd/system"
TARGET_STATE_DIR="${DESTDIR}${LOCALSTATEDIR}/lib/soos"
TARGET_RUN_DIR="${DESTDIR}${RUNSTATEDIR}/soos"
TARGET_PAM_D="${DESTDIR}${SYSCONFDIR}/pam.d"

# Auto-detect PAM candidate directories
PAM_CANDIDATES=(
    "${DESTDIR}/lib/x86_64-linux-gnu/security"
    "${DESTDIR}/lib/aarch64-linux-gnu/security"
    "${DESTDIR}/usr/lib64/security"
    "${DESTDIR}/lib64/security"
    "${DESTDIR}/usr/lib/security"
    "${DESTDIR}/lib/security"
)
if [[ -n "${PAM_DIR}" ]]; then
    PAM_CANDIDATES=("${DESTDIR}${PAM_DIR}" "${PAM_CANDIDATES[@]}")
fi

info "=== soos Uninstallation Plan ==="
info "Destination root:   ${DESTDIR:-/}"
info "Purge Biometrics:   ${PURGE_DATA}"
info "Keep Biometrics:    ${KEEP_DATA}"
info "Remove companion:   ${REMOVE_COMPANION}"
info "================================="

if [[ "${DRY_RUN}" = true ]]; then
    success "Dry run complete. No modifications made to system."
    exit 0
fi

# 1a. Push sender system service (ADR 2026-10-23 "Push Sender as a Sandboxed System
#     Service"): on a live install every enabled per-user instance is disabled and stopped,
#     then the two template units are removed (the binary goes with the other binaries below).
#     Only names of the form soos-push-sender@<digits>.socket are ever passed to systemctl.
LIVE_SYSTEMD=false
if [[ "${SKIP_SYSTEMD}" = false && -z "${DESTDIR}" && -d "/run/systemd/system" ]] && command -v systemctl >/dev/null 2>&1; then
    LIVE_SYSTEMD=true
fi
if [[ "${LIVE_SYSTEMD}" = true ]]; then
    for wants_link in "${TARGET_SYSTEMD_DIR}"/sockets.target.wants/soos-push-sender@*.socket; do
        [[ -e "${wants_link}" || -L "${wants_link}" ]] || continue
        instance="$(basename -- "${wants_link}")"
        if [[ "${instance}" =~ ^soos-push-sender@[0-9]+\.socket$ ]]; then
            info "Stopping and disabling ${instance}..."
            systemctl disable --now "${instance}" 2>/dev/null || true
            systemctl stop "${instance%.socket}.service" 2>/dev/null || true
        fi
    done
    systemctl stop 'soos-push-sender@*.service' 'soos-push-sender@*.socket' 2>/dev/null || true
fi
for unit in soos-push-sender@.socket soos-push-sender@.service; do
    if [[ -f "${TARGET_SYSTEMD_DIR}/${unit}" ]]; then
        success "Removing ${TARGET_SYSTEMD_DIR}/${unit}"
    fi
done
rm -f "${TARGET_SYSTEMD_DIR}/soos-push-sender@.socket"
rm -f "${TARGET_SYSTEMD_DIR}/soos-push-sender@.service"
# The --prefix drop-in of install.sh, recognised by its marker line like the package hooks (an
# administrator's file of that name is kept); a symbolic link is never followed.
PUSH_SENDER_DROP_IN_DIR="${TARGET_SYSTEMD_DIR}/soos-push-sender@.service.d"
if [[ -L "${PUSH_SENDER_DROP_IN_DIR}" ]]; then
    warn "${PUSH_SENDER_DROP_IN_DIR} is a symbolic link: not followed, left in place."
elif [[ -d "${PUSH_SENDER_DROP_IN_DIR}" ]]; then
    drop_in="${PUSH_SENDER_DROP_IN_DIR}/prefix.conf"
    drop_in_first=""
    if [[ -f "${drop_in}" && ! -L "${drop_in}" ]] \
            && IFS= read -r drop_in_first < "${drop_in}" \
            && [[ "${drop_in_first}" == "# Written by scripts/install.sh for --prefix "* ]]; then
        rm -f "${drop_in}"
    elif [[ -e "${drop_in}" || -L "${drop_in}" ]]; then
        warn "Keeping ${drop_in}: it was not written by scripts/install.sh"
    fi
    rmdir "${PUSH_SENDER_DROP_IN_DIR}" 2>/dev/null || true
fi
# The security key sandbox drop-ins setup installs (GitHub #817 PR 5, packaging/hwkey),
# recognised by their marker line (an administrator's file of that name is kept); a symbolic
# link is never followed.
DAEMON_DROP_IN_DIR="${TARGET_SYSTEMD_DIR}/soos-daemon.service.d"
if [[ -L "${DAEMON_DROP_IN_DIR}" ]]; then
    warn "${DAEMON_DROP_IN_DIR} is a symbolic link: not followed, left in place."
elif [[ -d "${DAEMON_DROP_IN_DIR}" ]]; then
    for drop_in_name in 50-soos-hwkey-fido2.conf 50-soos-hwkey-stick.conf; do
        drop_in="${DAEMON_DROP_IN_DIR}/${drop_in_name}"
        drop_in_first=""
        if [[ -f "${drop_in}" && ! -L "${drop_in}" ]] \
                && IFS= read -r drop_in_first < "${drop_in}" \
                && [[ "${drop_in_first}" == "# soos-daemon drop-in: "* ]]; then
            rm -f -- "${DAEMON_DROP_IN_DIR:?}/${drop_in_name:?}"
            success "Removed ${drop_in}"
        elif [[ -e "${drop_in}" || -L "${drop_in}" ]]; then
            warn "Keeping ${drop_in}: it is not a soos drop-in"
        fi
    done
    rmdir "${DAEMON_DROP_IN_DIR}" 2>/dev/null || true
fi
if [[ "${LIVE_SYSTEMD}" = true ]]; then
    systemctl daemon-reload 2>/dev/null || true
fi

# 1. Teardown Systemd Service
if [[ -f "${TARGET_SYSTEMD_DIR}/soos-daemon.service" || -z "${DESTDIR}" ]]; then
    if [[ "${SKIP_SYSTEMD}" = false && -z "${DESTDIR}" && -d "/run/systemd/system" ]] && command -v systemctl >/dev/null 2>&1; then
        info "Stopping and disabling soos-daemon.service..."
        systemctl stop soos-daemon.service 2>/dev/null || true
        systemctl disable soos-daemon.service 2>/dev/null || true
    fi
    if [[ -f "${TARGET_SYSTEMD_DIR}/soos-daemon.service" ]]; then
        rm -f "${TARGET_SYSTEMD_DIR}/soos-daemon.service"
        success "Removed ${TARGET_SYSTEMD_DIR}/soos-daemon.service"
    fi
    if [[ "${SKIP_SYSTEMD}" = false && -z "${DESTDIR}" && -d "/run/systemd/system" ]] && command -v systemctl >/dev/null 2>&1; then
        systemctl daemon-reload 2>/dev/null || true
    fi
fi

# 1b. Remove the opt-in network lock (GitHub #365, Docs/NETWORK_LOCK.md) before any
# step that can end this script early.
NETWORK_LOCK_FILES=(
    "${DESTDIR}${SYSCONFDIR}/polkit-1/rules.d/49-soos-network-lock.rules"
    "${DESTDIR}${SYSCONFDIR}/udev/rules.d/72-soos-network-lock-rfkill.rules"
)
# Returns 0 when a directory component of $2 (absolute) below the root $1 is a symbolic
# link; the root itself is not checked, like `soos-admin network-lock` (GitHub #370).
path_has_symlink_component() {
    local path="$1" part
    local -a parts
    IFS='/' read -r -a parts <<<"$2"
    for part in "${parts[@]}"; do
        [[ -n "${part}" ]] || continue
        path="${path}/${part}"
        if [[ -L "${path}" ]]; then
            return 0
        fi
    done
    return 1
}

for lock_file in "${NETWORK_LOCK_FILES[@]}"; do
    lock_dir="$(dirname "${lock_file}")"
    lock_name="$(basename "${lock_file}")"
    if path_has_symlink_component "${DESTDIR}" "${lock_dir#"${DESTDIR}"}"; then
        warn "Keeping ${lock_file}: a directory on its path is a symbolic link."
        continue
    fi
    # Temp files of an interrupted `soos-admin network-lock install` (.<name>.<pid>.tmp,
    # pid 1..2147483647 without a leading zero): removed only when no process of this host
    # has that pid (host /proc, never ${DESTDIR}/proc; GitHub #370).
    if [[ -d /proc/self ]]; then
        stale_re="^\\.${lock_name//./\\.}\\.([1-9][0-9]{0,9})\\.tmp$"
        for stale in "${lock_dir}/.${lock_name}."*.tmp; do
            [[ -e "${stale}" || -L "${stale}" ]] || continue
            if [[ "$(basename "${stale}")" =~ ${stale_re} ]] \
                && (( BASH_REMATCH[1] <= 2147483647 )) \
                && [[ -f "${stale}" && ! -L "${stale}" && ! -e "/proc/${BASH_REMATCH[1]}" ]]; then
                rm -f -- "${stale}"
                success "Removed ${stale}"
            fi
        done
    fi
    if [[ -e "${lock_file}" || -L "${lock_file}" ]]; then
        rm -f -- "${lock_file}"
        success "Removed ${lock_file}"
    fi
done

# 2. Roll Back PAM Configurations
info "Rolling back PAM configurations..."

# Pre-install PAM snapshot recorded by scripts/pam_snapshot.sh (GitHub #166).
PAM_SNAPSHOT_HELPER="${SCRIPT_DIR}/pam_snapshot.sh"
PAM_SNAPSHOT_DIR="${TARGET_STATE_DIR}/state/pam-backup"
PAM_SNAPSHOT_ARGS=(--sysconfdir "${SYSCONFDIR}" --localstatedir "${LOCALSTATEDIR}")
if [[ -n "${DESTDIR}" ]]; then
    PAM_SNAPSHOT_ARGS+=(--destdir "${DESTDIR}")
fi
# An active (non-comment) PAM line loading pam_soos.so.
readonly PAM_SOOS_LINE_RE='^[[:space:]]*-?(auth|account|password|session)[[:space:]].*pam_soos\.so'
# Numeric jump controls ([success=2 ...]): removing a line would shift the target.
readonly PAM_JUMP_RE='\[[^]]*=[0-9]+'
# The block written by `soos-admin gdm enable`: exactly GDM_BLOCK_BEGIN / GDM_BLOCK_END of
# crates/admin-cli/src/gdm.rs (pinned by the invariant ILC4).
readonly GDM_BLOCK_BEGIN='# BEGIN soos-admin gdm enable (managed block, do not edit)'
readonly GDM_BLOCK_END='# END soos-admin gdm enable'
# PAM directories whose files may include the file being edited (GitHub #535).
PAM_SEARCH_DIRS=("${TARGET_PAM_D}" "${DESTDIR}/usr/lib/pam.d" "${DESTDIR}/usr/etc/pam.d")
# Upper bound of include rounds followed upwards; reaching it counts as a jumping parent.
readonly MAX_PAM_INCLUDE_ROUNDS=8
PAM_ROLLBACK_INCOMPLETE=false

# Atomically and durably replaces $1 with the content of $2, using the mode and owner of $3:
# temporary file in the same directory, fsync (checked), rename, fsync of the directory
# (checked). Group/world write is never granted. Returns non-zero when the content may not
# be on disk; the target is then untouched, except after a failed directory fsync (the new
# file is in place but its rename may not be durable). Callers treat any failure as an
# incomplete rollback and never rely on `set -e` (GitHub #536).
atomic_replace() {
    local target="$1" source="$2" reference="$3" tmp
    tmp="$(mktemp "$(dirname "${target}")/.soos-rollback.XXXXXX")" || return 1
    if ! cat "${source}" > "${tmp}"; then
        rm -f "${tmp}"
        return 1
    fi
    chmod --reference="${reference}" "${tmp}" 2>/dev/null || chmod 0644 "${tmp}"
    chmod go-w "${tmp}"
    if [[ "$(id -u)" -eq 0 ]]; then
        chown --reference="${reference}" "${tmp}" 2>/dev/null || true
    fi
    if ! sync "${tmp}"; then
        rm -f "${tmp}"
        return 1
    fi
    if ! mv -f "${tmp}" "${target}"; then
        rm -f "${tmp}"
        return 1
    fi
    sync "$(dirname "${target}")"
}

# True when files $1 and $2 have identical bytes (sha256; no diffutils dependency).
same_content() {
    local a b
    a="$(sha256sum < "$1")" || return 1
    b="$(sha256sum < "$2")" || return 1
    [[ "${a}" == "${b}" ]]
}

# Writes $1 without the `soos-admin gdm enable` managed block and without any active
# pam_soos.so line into $2 (GitHub #576). Returns non-zero on a read or write error
# (awk status, grep status above 1) and on an unbalanced or unterminated block. The
# intermediate file lives next to $2.
strip_soos_rules() {
    local src="$1" dst="$2" block rc=0
    block="$(mktemp "${dst}.XXXXXX")" || return 1
    if ! awk -v begin="${GDM_BLOCK_BEGIN}" -v end="${GDM_BLOCK_END}" '
            { t = $0; sub(/^[ \t\r]+/, "", t); sub(/[ \t\r]+$/, "", t) }
            inblock { if (t == end) inblock = 0; next }
            t == begin { inblock = 1; next }
            t == end { bad = 1; exit 2 }
            { print }
            END { if (bad || inblock) exit 2 }' "${src}" > "${block}"; then
        rm -f "${block}"
        return 1
    fi
    grep -Ev "${PAM_SOOS_LINE_RE}" "${block}" > "${dst}" || rc=$?
    rm -f "${block}"
    (( rc <= 1 ))
}

# True when restoring backup $2 over the soos-stripped current file $1 drops or reorders no
# rule: the active rules of $1 (comments from `#` and blank lines removed, blanks squashed)
# form a subsequence of those of $2 (GitHub #576). A rule added or changed after the backup
# was taken (an added gate, a merged .pacnew, a distribution update) makes it false; a
# changed comment does not. Returns non-zero on any read error.
backup_keeps_current_rules() {
    local current="$1" backup="$2" norm_current norm_backup rc=0
    norm_current="$(mktemp "${current}.n.XXXXXX")" || return 1
    norm_backup="$(mktemp "${current}.b.XXXXXX")" || { rm -f "${norm_current}"; return 1; }
    local normalize='{ sub(/#.*/, ""); gsub(/[ \t\r]+/, " "); sub(/^ /, ""); sub(/ $/, ""); if ($0 != "") print }'
    if awk "${normalize}" "${current}" > "${norm_current}" \
            && awk "${normalize}" "${backup}" > "${norm_backup}"; then
        # FILENAME, not NR == FNR: the stripped file may have no rule at all (empty input).
        awk 'FILENAME == ARGV[1] { cur[++n] = $0; next }
             i < n && $0 == cur[i + 1] { i++ }
             END { exit (i == n) ? 0 : 1 }' "${norm_current}" "${norm_backup}" || rc=1
    else
        rc=1
    fi
    rm -f "${norm_current}" "${norm_backup}"
    return "${rc}"
}

# True when backup $2 differs from the current file $1 only by the soos rules and by the
# numeric jump values (success=N) the documented soos edit widens (the Arch system-auth edit of
# Docs/DISTRIBUTION_DEPLOYMENT.md section 5.2, GitHub #576). Required, or it is false:
#   - neither file has the managed block, an include, a substack or an @include line (a jump
#     over an included stack counts modules this check cannot see), and every rule parses;
#   - the rules of $1 that do not load pam_soos.so equal those of $2, in order and in number
#     (no rule added, removed or reordered), once every `=<digits>` of a bracketed control is
#     masked;
#   - every numeric jump that differs lands, in $1, on a rule that does not load pam_soos.so
#     and that is the very rule the jump of $2 lands on (jumps count the rules of the same
#     type: auth, account, password or session).
# A jump changed to reach another rule (an administrator's later change) makes it false.
# Pure awk (POSIX): no external state, returns non-zero on any read error.
backup_differs_only_by_soos_jumps() {
    awk -v begin="${GDM_BLOCK_BEGIN}" -v end="${GDM_BLOCK_END}" '
        function land(g, from, skip,    j, seen) {
            seen = 0
            for (j = from + 1; j <= cnt[g]; j++) {
                if (type[g, j] != type[g, from]) continue
                if (seen == skip) return j
                seen++
            }
            return 0
        }
        {
            f = (FILENAME == ARGV[1]) ? 1 : 2
            t = $0; sub(/^[ \t\r]+/, "", t); sub(/[ \t\r]+$/, "", t)
            if (t == begin || t == end) bad = 1
            sub(/#.*/, "", t); gsub(/[ \t\r]+/, " ", t); sub(/^ /, "", t); sub(/ $/, "", t)
            if (t == "") next
            sp = index(t, " ")
            if (substr(t, 1, 1) == "@" || sp == 0) { bad = 1; next }
            tok = substr(t, 1, sp - 1); ty = tok; sub(/^-/, "", ty)
            if (ty != "auth" && ty != "account" && ty != "password" && ty != "session") { bad = 1; next }
            rest = substr(t, sp + 1)
            if (substr(rest, 1, 1) == "[") {
                cl = index(rest, "]")
                if (cl == 0) { bad = 1; next }
                ctl = substr(rest, 1, cl); rest = substr(rest, cl + 1); sub(/^ /, "", rest)
            } else {
                sp = index(rest, " ")
                if (sp == 0) { ctl = rest; rest = "" } else { ctl = substr(rest, 1, sp - 1); rest = substr(rest, sp + 1) }
                if (ctl == "include" || ctl == "substack") { bad = 1; next }
            }
            mod = rest; sp = index(mod, " "); if (sp > 0) mod = substr(mod, 1, sp - 1)
            n = ++cnt[f]
            rule[f, n] = t; type[f, n] = ty; ctlv[f, n] = ctl
            soos[f, n] = (mod ~ /(^|\/)pam_soos\.so$/) ? 1 : 0
            key = ctl; gsub(/=[0-9]+/, "=#", key)
            shape[f, n] = tok " " key " " rest
        }
        END {
            if (bad) exit 1
            m = 0
            for (i = 1; i <= cnt[1]; i++) {
                if (soos[1, i]) continue
                map[i] = ++m
                if (m > cnt[2] || soos[2, m] || shape[1, i] != shape[2, m]) exit 1
            }
            if (m != cnt[2]) exit 1
            for (i = 1; i <= cnt[1]; i++) {
                if (soos[1, i] || rule[1, i] == rule[2, map[i]]) continue
                sc = ctlv[1, i]; sb = ctlv[2, map[i]]
                while (match(sc, /=[0-9]+/)) {
                    nc = substr(sc, RSTART + 1, RLENGTH - 1) + 0; sc = substr(sc, RSTART + RLENGTH)
                    if (!match(sb, /=[0-9]+/)) exit 1
                    nb = substr(sb, RSTART + 1, RLENGTH - 1) + 0; sb = substr(sb, RSTART + RLENGTH)
                    tc = land(1, i, nc)
                    if (tc == 0 || soos[1, tc]) exit 1
                    tb = land(2, map[i], nb)
                    if (tb == 0 || tb != map[tc]) exit 1
                }
            }
            exit 0
        }' "$1" "$2"
}

# Restore backups created by soos (e.g. `soos-admin gdm enable`); only regular,
# non-symlinked backups are trusted. A backup is restored only when that discards no rule
# of the current file: the current file without the soos rules (the managed block of
# `soos-admin gdm enable` and every pam_soos.so line, like `soos-admin gdm restore`, GitHub
# #312) must keep its rules, in order, in the backup (GitHub #576). A rule added or changed
# after the backup (an added gate, a merged .pacnew, a distribution update) is never
# discarded. The one accepted difference is the jump widening of the documented soos edit:
# a backup that differs from the current file only by the soos rules and by numeric jump
# values that land on the same rules is restored too (backup_differs_only_by_soos_jumps).
# A backup whose original no longer exists is not resurrected.
for backup in "${TARGET_PAM_D}/"*.soos-backup; do
    if [[ -f "${backup}" && ! -L "${backup}" ]]; then
        orig="${backup%.soos-backup}"
        if [[ -L "${orig}" ]]; then
            warn "Not restoring ${backup}: ${orig} is a symlink."
            PAM_ROLLBACK_INCOMPLETE=true
            continue
        fi
        if [[ ! -e "${orig}" ]]; then
            warn "Not restoring ${backup}: ${orig} no longer exists (backup kept, nothing recreated)."
            continue
        fi
        if ! current_stripped="$(mktemp "${TARGET_PAM_D}/.soos-strip.XXXXXX")"; then
            warn "Not restoring ${backup}: no temporary file could be created in ${TARGET_PAM_D}."
            PAM_ROLLBACK_INCOMPLETE=true
            continue
        fi
        backup_ok=false
        if strip_soos_rules "${orig}" "${current_stripped}"; then
            if backup_keeps_current_rules "${current_stripped}" "${backup}"; then
                backup_ok=true
            elif backup_differs_only_by_soos_jumps "${orig}" "${backup}"; then
                info "${orig} differs from ${backup} only by the soos rules and the jump values they widened."
                backup_ok=true
            fi
        fi
        rm -f "${current_stripped}"
        if [[ "${backup_ok}" != true ]]; then
            warn "Not restoring ${backup}: ${orig} has rules the backup lacks or orders differently (stale"
            warn "  backup); restoring it would discard them. Both files are kept: remove the soos lines"
            warn "  from ${orig} by hand AND restore the original jump values (success=N) of the rules"
            warn "  around them (the backup shows the content before soos), delete the backup, then run"
            warn "  this script again."
            PAM_ROLLBACK_INCOMPLETE=true
            continue
        fi
        info "Restoring PAM backup: ${backup} -> ${orig}"
        if ! atomic_replace "${orig}" "${backup}" "${backup}"; then
            warn "Could not write ${orig} durably (write or fsync failure); ${backup} is kept."
            PAM_ROLLBACK_INCOMPLETE=true
            continue
        fi
        rm -f "${backup}"
        success "Restored ${orig}"
    fi
done

# Clean up Debian pam-auth-update profiles
DEBIAN_PAM_DIR="${DESTDIR}/usr/share/pam-configs"
if [[ -f "${DEBIAN_PAM_DIR}/soos" || -f "${DEBIAN_PAM_DIR}/soos-notify" ]]; then
    if [[ -z "${DESTDIR}" ]] && command -v pam-auth-update >/dev/null 2>&1; then
        info "Deregistering soos from pam-auth-update..."
        pam-auth-update --package --remove soos soos-notify 2>/dev/null || true
    fi
    rm -f "${DEBIAN_PAM_DIR}/soos" "${DEBIAN_PAM_DIR}/soos-notify"
    success "Removed Debian pam-auth-update profiles."
fi

# Clean up Fedora authselect custom profile. When custom/soos is the selected
# profile, the previously recorded profile is restored first: deleting the
# selected profile would leave authselect without a valid configuration
# (GitHub #145). If no restoration is possible, the profile is kept in place. A missing or
# unusable record is never replaced by a stock profile without features: that would silently
# drop with-faillock, with-pamaccess or the directory accounts of the original selection
# (GitHub #534); custom/soos is kept and the operator selects the right profile by hand.
FEDORA_AUTH_DIR="${DESTDIR}${SYSCONFDIR}/authselect/custom/soos"
AUTHSELECT_PREVIOUS_FILE="${DESTDIR}${SYSCONFDIR}/soos/authselect.previous"
AUTHSELECT_RESTORED=true
if [[ -z "${DESTDIR}" ]] && command -v authselect >/dev/null 2>&1; then
    AUTHSELECT_CURRENT="$(authselect current --raw 2>/dev/null || true)"
    if [[ "${AUTHSELECT_CURRENT}" == custom/soos* ]]; then
        AUTHSELECT_PREVIOUS=""
        if [[ -f "${AUTHSELECT_PREVIOUS_FILE}" ]]; then
            # Profile id and feature names only (defensive filtering of the recorded line).
            AUTHSELECT_PREVIOUS="$(head -n 1 "${AUTHSELECT_PREVIOUS_FILE}" | tr -cd 'A-Za-z0-9/_. -')"
        fi
        if [[ "${AUTHSELECT_PREVIOUS}" == custom/soos* ]]; then
            AUTHSELECT_PREVIOUS=""
        fi
        if [[ -z "${AUTHSELECT_PREVIOUS// /}" ]]; then
            error "No usable authselect selection is recorded in ${AUTHSELECT_PREVIOUS_FILE}:"
            error "custom/soos is kept rather than replaced by a profile without your features."
            AUTHSELECT_RESTORED=false
        else
            info "Restoring authselect profile: ${AUTHSELECT_PREVIOUS}"
            # shellcheck disable=SC2086 # word splitting intended: profile id followed by features
            if authselect select ${AUTHSELECT_PREVIOUS} --force >/dev/null; then
                success "Restored authselect profile '${AUTHSELECT_PREVIOUS}'."
            else
                error "Failed to restore authselect profile '${AUTHSELECT_PREVIOUS}'."
                AUTHSELECT_RESTORED=false
            fi
        fi
    fi
fi
if [[ "${AUTHSELECT_RESTORED}" = true ]]; then
    rm -f "${AUTHSELECT_PREVIOUS_FILE}"
    if [[ -d "${FEDORA_AUTH_DIR}" ]]; then
        rm -rf "${FEDORA_AUTH_DIR}"
        success "Removed Fedora authselect custom profile."
    fi
else
    warn "Keeping ${FEDORA_AUTH_DIR}: it is still the selected authselect profile."
    warn "Run 'authselect select <profile> [features] --force' and remove it manually."
fi

# <prefix>/share/soos holds the Arch PAM snippet and the hyprlock snippet. A symbolic link in
# its place is never followed: nothing below it is removed (GitHub #451).
SOOS_SHARE_DIR="${DESTDIR}${PREFIX}/share/soos"
SOOS_SHARE_LINKED=false
if [[ -L "${SOOS_SHARE_DIR}" ]]; then
    SOOS_SHARE_LINKED=true
    warn "${SOOS_SHARE_DIR} is a symbolic link: not followed, nothing below it is removed."
fi

# Clean up the Arch snippet: current location (GitHub #209) and the legacy
# /etc/pam.d/soos.snippet shipped by older releases.
ARCH_SNIPPET_DIR="${SOOS_SHARE_DIR}/pam"
if [[ "${SOOS_SHARE_LINKED}" == false && ! -L "${ARCH_SNIPPET_DIR}" && -f "${ARCH_SNIPPET_DIR}/system-auth.snippet" ]]; then
    rm -f "${ARCH_SNIPPET_DIR}/system-auth.snippet"
    rmdir "${ARCH_SNIPPET_DIR}" 2>/dev/null || true
    rmdir "${SOOS_SHARE_DIR}" 2>/dev/null || true
    success "Removed Arch PAM snippet."
fi
if [[ -f "${TARGET_PAM_D}/soos.snippet" ]]; then
    rm -f "${TARGET_PAM_D}/soos.snippet"
    success "Removed legacy Arch PAM snippet from ${TARGET_PAM_D}."
fi

# True when a PAM file of PAM_SEARCH_DIRS reaches the service $1 through `include` or
# `@include` (directly or through other including files) and holds a numeric jump: Linux-PAM
# flattens an include into the including stack, so a parent's [success=N] counts the
# included modules and removing one of them moves its target (GitHub #535). A `substack` is
# skipped by a parent jump as one unit and does not count. Reaching MAX_PAM_INCLUDE_ROUNDS
# counts as a jumping parent (fail closed). Pure bash: no external command is involved.
pam_included_by_jumping_parent() {
    local -A targets=(["$1"]=1) seen=()
    local round dir file name line inc grew jump_re include_re at_include_re
    jump_re="${PAM_JUMP_RE}"
    include_re='^[[:space:]]*-?(auth|account|password|session)[[:space:]]+include[[:space:]]+([^[:space:]]+)'
    at_include_re='^[[:space:]]*@include[[:space:]]+([^[:space:]]+)'
    for (( round = 0; round < MAX_PAM_INCLUDE_ROUNDS; round++ )); do
        grew=false
        for dir in "${PAM_SEARCH_DIRS[@]}"; do
            [[ -d "${dir}" && ! -L "${dir}" ]] || continue
            for file in "${dir}"/*; do
                [[ -f "${file}" && ! -L "${file}" && -r "${file}" ]] || continue
                name="${file##*/}"
                case "${name}" in
                    *.soos-backup|soos.snippet|.soos-*) continue ;;
                esac
                [[ -z "${seen[${file}]:-}" ]] || continue
                local includes_target=false has_jump=false
                while IFS= read -r line || [[ -n "${line}" ]]; do
                    inc=""
                    if [[ "${line}" =~ ${include_re} ]]; then
                        inc="${BASH_REMATCH[2]}"
                    elif [[ "${line}" =~ ${at_include_re} ]]; then
                        inc="${BASH_REMATCH[1]}"
                    fi
                    if [[ -n "${inc}" && -n "${targets[${inc##*/}]:-}" ]]; then
                        includes_target=true
                    fi
                    if [[ "${line}" =~ ${jump_re} ]]; then
                        has_jump=true
                    fi
                done < "${file}"
                if [[ "${includes_target}" == true ]]; then
                    seen["${file}"]=1
                    if [[ "${has_jump}" == true ]]; then
                        JUMPING_PARENT="${file}"
                        return 0
                    fi
                    targets["${name}"]=1
                    grew=true
                fi
            done
        done
        [[ "${grew}" == true ]] || return 1
    done
    JUMPING_PARENT="(more than ${MAX_PAM_INCLUDE_ROUNDS} include levels)"
    return 0
}

# Residual pam_soos.so lines (Arch system-auth edited by hand, edits made before
# backups existed, pam-auth-update or authselect unavailable). A line is removed
# only under these rules:
#   - the stripped file equals its pre-install snapshot copy (exact restore), or
#   - neither the file nor any file that includes it (include/@include, followed upwards)
#     has a numeric jump control, so removing a line cannot move a jump (GitHub #535);
#   - the stripped copy was written completely: grep status 0 or 1 and as many lines as
#     the original's non-pam_soos.so lines (GitHub #643);
#   - the file has no pending *.soos-backup (a stale backup refused above).
# Otherwise the file is left untouched, pam_soos.so is KEPT (a present module
# degrades to PAM_IGNORE, a missing one could fail a 'required' line) and the
# uninstaller exits non-zero with manual instructions.
if [[ -d "${TARGET_PAM_D}" ]]; then
    for pam_file in "${TARGET_PAM_D}"/*; do
        pam_name="$(basename "${pam_file}")"
        case "${pam_name}" in
            *.soos-backup|soos.snippet|.soos-*) continue ;;
        esac
        [[ -f "${pam_file}" ]] || continue
        grep -Eq "${PAM_SOOS_LINE_RE}" "${pam_file}" 2>/dev/null || continue
        if [[ -L "${pam_file}" ]]; then
            warn "${pam_file} is a symlink (managed by authselect?) and still loads pam_soos.so."
            PAM_ROLLBACK_INCOMPLETE=true
            continue
        fi
        if [[ -e "${pam_file}.soos-backup" || -L "${pam_file}.soos-backup" ]]; then
            warn "${pam_file} still loads pam_soos.so and its backup was not restored: not edited."
            PAM_ROLLBACK_INCOMPLETE=true
            continue
        fi
        # The copy lives in the PAM directory (same filesystem as the target, root-only,
        # never a shared /tmp) and every grep status is checked (GitHub #643).
        if ! stripped="$(mktemp "${TARGET_PAM_D}/.soos-strip.XXXXXX")"; then
            warn "${pam_file} still loads pam_soos.so: no temporary file could be created in ${TARGET_PAM_D}, not edited."
            PAM_ROLLBACK_INCOMPLETE=true
            continue
        fi
        strip_rc=0
        grep -Ev "${PAM_SOOS_LINE_RE}" "${pam_file}" > "${stripped}" || strip_rc=$?
        expected_lines=0
        if (( strip_rc <= 1 )); then
            expected_lines="$(grep -cvE "${PAM_SOOS_LINE_RE}" "${pam_file}")" || true
        fi
        stripped_lines="$(grep -c '' "${stripped}")" || true
        snapshot_copy="${PAM_SNAPSHOT_DIR}/pam.d/${pam_name}"
        JUMPING_PARENT=""
        if (( strip_rc > 1 )) || [[ "${stripped_lines}" != "${expected_lines}" ]]; then
            warn "Could not write a complete copy of ${pam_file} without its pam_soos.so lines: not edited."
            PAM_ROLLBACK_INCOMPLETE=true
        elif [[ -f "${snapshot_copy}" ]] && same_content "${stripped}" "${snapshot_copy}"; then
            if atomic_replace "${pam_file}" "${stripped}" "${pam_file}"; then
                success "Restored ${pam_file} to its pre-install content."
            else
                warn "Could not write ${pam_file} durably (write or fsync failure): rollback incomplete."
                PAM_ROLLBACK_INCOMPLETE=true
            fi
        elif grep -Eq "${PAM_JUMP_RE}" "${pam_file}"; then
            warn "${pam_file} still loads pam_soos.so and uses numeric jumps (success=N): not edited."
            PAM_ROLLBACK_INCOMPLETE=true
        elif pam_included_by_jumping_parent "${pam_name}"; then
            warn "${pam_file} still loads pam_soos.so and is included by ${JUMPING_PARENT}, which uses"
            warn "  numeric jumps (success=N) that count its modules: not edited."
            PAM_ROLLBACK_INCOMPLETE=true
        elif atomic_replace "${pam_file}" "${stripped}" "${pam_file}"; then
            success "Removed pam_soos.so lines from ${pam_file}."
        else
            warn "Could not write ${pam_file} durably (write or fsync failure): rollback incomplete."
            PAM_ROLLBACK_INCOMPLETE=true
        fi
        rm -f "${stripped}"
    done
fi

# Verify the rollback against the pre-install snapshot, then discard it.
if [[ -f "${PAM_SNAPSHOT_HELPER}" && -f "${PAM_SNAPSHOT_DIR}/SHA256SUMS" ]]; then
    info "Verifying PAM state against the pre-install snapshot..."
    snapshot_rc=0
    bash "${PAM_SNAPSHOT_HELPER}" verify "${PAM_SNAPSHOT_ARGS[@]}" || snapshot_rc=$?
    if [[ "${snapshot_rc}" -eq 0 && "${PAM_ROLLBACK_INCOMPLETE}" = false ]]; then
        bash "${PAM_SNAPSHOT_HELPER}" discard "${PAM_SNAPSHOT_ARGS[@]}"
        success "Discarded the verified pre-install PAM snapshot."
    else
        warn "PAM state differs from the pre-install snapshot; copies kept in ${PAM_SNAPSHOT_DIR}/pam.d"
    fi
fi

# 3. Remove Binaries and Shared Libraries
info "Removing binaries and shared libraries..."
rm -f "${TARGET_LIBEXEC_DIR}/soos-daemon"
rm -f "${TARGET_LIBEXEC_DIR}/provision-master-key"
rm -f "${TARGET_LIBEXEC_DIR}/soos-push-sender"
rmdir "${TARGET_LIBEXEC_DIR}" 2>/dev/null || true
rm -f "${TARGET_BIN_DIR}/soos-admin"
rm -f "${TARGET_BIN_DIR}/soos-enroll"
# The terminal entry point soos-cli (GitHub #832 PR 2).
rm -f "${TARGET_BIN_DIR}/soos-cli"
rm -f "${TARGET_BIN_DIR}/soos"
# The deprecated alias soos-gui (a symbolic link to soos; a regular file on an older install).
rm -f "${TARGET_BIN_DIR}/soos-gui"

# 3b. Lock-screen adapters (GitHub #432, PR 6 of #352): the two programs, exactly the three
#     files of the GNOME Shell extension (a symbolic link is never followed) and the hyprlock
#     snippet. The kill switch <sysconfdir>/soos/lockwidget.disable is configuration and is kept,
#     like presence.disable. A GNOME user who enabled the extension keeps that per-user
#     setting; with the files gone the shell lists the extension no more.
rm -f "${TARGET_BIN_DIR}/soos-lockstatus"
rm -f "${TARGET_BIN_DIR}/soos-lock-widget"

# 3a. Intruder alarm lights (GitHub #743 part 3): the binary and its user unit. Root never
#     drives a user's manager: a user who turned the unit on keeps a dangling wants link
#     until `systemctl --user disable soos-lights.service` (printed below).
LIGHTS_USER_UNIT="${DESTDIR}${PREFIX}/lib/systemd/user/soos-lights.service"
if [[ -e "${LIGHTS_USER_UNIT}" || -L "${LIGHTS_USER_UNIT}" || -e "${TARGET_BIN_DIR}/soos-lights" ]]; then
    rm -f "${TARGET_BIN_DIR}/soos-lights"
    rm -f "${LIGHTS_USER_UNIT}"
    info "Removed soos-lights; users who turned it on run: systemctl --user disable soos-lights.service"
fi
# 3a2. Experimental ultrasonic sonar helper (GitHub #819 PR 2): the binary and its user unit,
#      removed the same way (root never drives a user's manager).
SONAR_USER_UNIT="${DESTDIR}${PREFIX}/lib/systemd/user/soos-sonar-helper.service"
if [[ -e "${SONAR_USER_UNIT}" || -L "${SONAR_USER_UNIT}" || -e "${TARGET_BIN_DIR}/soos-sonar-helper" ]]; then
    rm -f "${TARGET_BIN_DIR}/soos-sonar-helper"
    rm -f "${SONAR_USER_UNIT}"
    info "Removed soos-sonar-helper; users who turned it on run: systemctl --user disable soos-sonar-helper.service"
fi
GNOME_EXT_DIR="${DESTDIR}${PREFIX}/share/gnome-shell/extensions/soos-lockscreen@soos"
if [[ -L "${GNOME_EXT_DIR}" ]]; then
    warn "${GNOME_EXT_DIR} is a symbolic link: not followed, left in place."
elif [[ -d "${GNOME_EXT_DIR}" ]]; then
    for ext_file in metadata.json extension.js stylesheet.css; do
        rm -f "${GNOME_EXT_DIR}/${ext_file}"
    done
    if rmdir "${GNOME_EXT_DIR}" 2>/dev/null; then
        success "Removed the GNOME Shell lock-screen extension ${GNOME_EXT_DIR}"
    else
        warn "Kept ${GNOME_EXT_DIR}: it holds files soos did not install."
    fi
fi
# KDE Plasma lock screen wallpaper (GitHub #352 item 5): exactly its five files, then the
# emptied package directories; never through a symbolic link, never a recursive removal. A user
# who picked it as the lock screen wallpaper gets a plain black background behind the stock lock
# screen until they pick another wallpaper (kscreenlocker skips a missing wallpaper package; the
# lock screen and password unlock are unaffected); share/plasma/wallpapers stays.
KDE_WALLPAPER_DIR="${DESTDIR}${PREFIX}/share/plasma/wallpapers/org.soos.lockscreen"
if [[ -L "${DESTDIR}${PREFIX}/share/plasma" || -L "${DESTDIR}${PREFIX}/share/plasma/wallpapers" \
        || -L "${KDE_WALLPAPER_DIR}" || -L "${KDE_WALLPAPER_DIR}/contents" || -L "${KDE_WALLPAPER_DIR}/contents/ui" ]]; then
    warn "${KDE_WALLPAPER_DIR} goes through a symbolic link: not followed, left in place."
elif [[ -d "${KDE_WALLPAPER_DIR}" ]]; then
    for kde_file in metadata.json contents/ui/main.qml contents/ui/SoosCard.qml contents/ui/SoosFeed.qml contents/ui/once.js; do
        rm -f "${KDE_WALLPAPER_DIR}/${kde_file}"
    done
    rmdir "${KDE_WALLPAPER_DIR}/contents/ui" 2>/dev/null || true
    rmdir "${KDE_WALLPAPER_DIR}/contents" 2>/dev/null || true
    if rmdir "${KDE_WALLPAPER_DIR}" 2>/dev/null; then
        success "Removed the KDE Plasma lock screen wallpaper ${KDE_WALLPAPER_DIR}"
    else
        warn "Kept ${KDE_WALLPAPER_DIR}: it holds files soos did not install."
    fi
fi
LOCKSCREEN_SHARE_DIR="${SOOS_SHARE_DIR}/lockscreen"
# The quickshell lock-screen eyes module (GitHub #840): the installed files one by one, then
# the emptied directories; never through a symbolic link, never a recursive removal. The
# user's own lock-eyes.toml (in their configuration directory) is left alone.
QUICKSHELL_SHARE_DIR="${SOOS_SHARE_DIR}/quickshell"
LOCK_EYES_DIR="${SOOS_SHARE_DIR}/quickshell/SoosLockEyes"
# The lock-screen designs (GitHub #1008), removed the same way. The user's own lock-screen.toml is
# left alone.
LOCK_DESIGNS_DIR="${SOOS_SHARE_DIR}/quickshell/SoosLockDesigns"
LOCK_DESIGNS_FILES=(SoosDesigns.qml Curtain.qml Banner.qml Eyes.qml DesignsFeed.qml designs.js)
LOCK_EYES_CORE_FILES=(constants.mjs eyes.mjs feed.mjs fx.mjs geometry.mjs index.mjs math.mjs moods.mjs pacing.mjs painter.mjs palette.mjs rng.mjs tap.mjs)
# Core files of versions before GitHub #1045; the same list as scripts/install.sh.
LOCK_EYES_RETIRED_FILES=(brain.mjs gesture.mjs giant.mjs mascot.mjs mascot_canvas.mjs mascot_eyes.mjs mascot_fast.mjs mascot_plan.mjs mascot_texture.mjs mascot_walker.mjs padlock.mjs pointer.mjs shape.mjs stage.mjs stagepaint.mjs swipe.mjs walker.mjs wall.mjs)
if [[ "${SOOS_SHARE_LINKED}" == false ]]; then
    if [[ -L "${QUICKSHELL_SHARE_DIR}" || -L "${LOCK_EYES_DIR}" || -L "${LOCK_EYES_DIR}/core" ]]; then
        warn "${LOCK_EYES_DIR} goes through a symbolic link: not followed, left in place."
    elif [[ -d "${LOCK_EYES_DIR}" ]]; then
        for lock_eyes_core in "${LOCK_EYES_CORE_FILES[@]}" "${LOCK_EYES_RETIRED_FILES[@]}"; do
            rm -f "${LOCK_EYES_DIR}/core/${lock_eyes_core}"
        done
        rm -f "${LOCK_EYES_DIR}/LockEyesFeed.qml" "${LOCK_EYES_DIR}/LockEyesEyes.qml"
        rmdir "${LOCK_EYES_DIR}/core" 2>/dev/null || true
        if rmdir "${LOCK_EYES_DIR}" 2>/dev/null; then
            success "Removed the quickshell lock-screen eyes ${LOCK_EYES_DIR}"
        else
            warn "Kept ${LOCK_EYES_DIR}: it holds files soos did not install."
        fi
        rmdir "${QUICKSHELL_SHARE_DIR}" 2>/dev/null || true
    fi
    if [[ -L "${QUICKSHELL_SHARE_DIR}" || -L "${LOCK_DESIGNS_DIR}" ]]; then
        warn "${LOCK_DESIGNS_DIR} goes through a symbolic link: not followed, left in place."
    elif [[ -d "${LOCK_DESIGNS_DIR}" ]]; then
        for lock_designs_file in "${LOCK_DESIGNS_FILES[@]}"; do
            rm -f "${LOCK_DESIGNS_DIR}/${lock_designs_file}"
        done
        if rmdir "${LOCK_DESIGNS_DIR}" 2>/dev/null; then
            success "Removed the lock-screen designs ${LOCK_DESIGNS_DIR}"
        else
            warn "Kept ${LOCK_DESIGNS_DIR}: it holds files soos did not install."
        fi
        rmdir "${QUICKSHELL_SHARE_DIR}" 2>/dev/null || true
    fi
    if [[ -f "${LOCKSCREEN_SHARE_DIR}/hyprlock-soos.conf" && ! -L "${LOCKSCREEN_SHARE_DIR}" ]]; then
        rm -f "${LOCKSCREEN_SHARE_DIR}/hyprlock-soos.conf" "${LOCKSCREEN_SHARE_DIR}/soos-banner.png"
        success "Removed the hyprlock snippet."
    fi
    [[ -L "${LOCKSCREEN_SHARE_DIR}" ]] || rmdir "${LOCKSCREEN_SHARE_DIR}" 2>/dev/null || true
    rmdir "${SOOS_SHARE_DIR}" 2>/dev/null || true
fi

# 3c. Dedicated polkit actions (GitHub #758): only org.soos.policy, installed only with the /usr
#     prefix, never removed through a symbolic link. In a staging tree the directories it
#     emptied are removed too; on a live system the polkit package owns them.
POLKIT_DIR="${DESTDIR}/usr/share/polkit-1"
POLKIT_ACTIONS_DIR="${POLKIT_DIR}/actions"
if [[ "${PREFIX}" != "/usr" ]]; then
    :
elif [[ -L "${POLKIT_DIR}" || -L "${POLKIT_ACTIONS_DIR}" ]]; then
    warn "${POLKIT_ACTIONS_DIR} goes through a symbolic link: org.soos.policy left in place."
elif [[ -f "${POLKIT_ACTIONS_DIR}/org.soos.policy" || -L "${POLKIT_ACTIONS_DIR}/org.soos.policy" ]]; then
    rm -f "${POLKIT_ACTIONS_DIR}/org.soos.policy"
    success "Removed the polkit actions ${POLKIT_ACTIONS_DIR}/org.soos.policy"
    if [[ -n "${DESTDIR}" ]]; then
        rmdir "${POLKIT_ACTIONS_DIR}" 2>/dev/null || true
        rmdir "${POLKIT_DIR}" 2>/dev/null || true
    fi
fi

# 3d. Desktop entry, AppStream metainfo and icon of soos-gui (GitHub #361): exactly these three
#     files, never removed through a symbolic link. In a staging tree the directories they
#     emptied are removed too; on a live system other packages share them.
DESKTOP_SHARE_DIR="${DESTDIR}${PREFIX}/share"
for desktop_item in \
    "io.github.soos_security.soos.desktop:applications" \
    "io.github.soos_security.soos.metainfo.xml:metainfo" \
    "io.github.soos_security.soos.svg:icons/hicolor/scalable/apps"; do
    desktop_name="${desktop_item%%:*}"
    desktop_dirs=()
    desktop_dir="${DESKTOP_SHARE_DIR}"
    desktop_linked=false
    IFS=/ read -r -a desktop_parts <<< "${desktop_item#*:}"
    for desktop_part in "${desktop_parts[@]}"; do
        desktop_dir="${desktop_dir}/${desktop_part}"
        desktop_dirs=("${desktop_dir}" "${desktop_dirs[@]}")
        if [[ -L "${desktop_dir}" ]]; then
            desktop_linked=true
        fi
    done
    if [[ "${desktop_linked}" = true ]]; then
        warn "${desktop_dir} goes through a symbolic link: ${desktop_name} left in place."
        continue
    fi
    if [[ -f "${desktop_dir}/${desktop_name}" || -L "${desktop_dir}/${desktop_name}" ]]; then
        rm -f "${desktop_dir}/${desktop_name}"
        success "Removed ${desktop_dir}/${desktop_name}"
    fi
    if [[ -n "${DESTDIR}" ]]; then
        for desktop_dir in "${desktop_dirs[@]}"; do
            rmdir "${desktop_dir}" 2>/dev/null || break
        done
    fi
done

for cand in "${PAM_CANDIDATES[@]}"; do
    if [[ -f "${cand}/pam_soos.so" ]]; then
        if [[ "${PAM_ROLLBACK_INCOMPLETE}" = true ]]; then
            warn "Keeping ${cand}/pam_soos.so: PAM files still reference it."
            continue
        fi
        rm -f "${cand}/pam_soos.so"
        success "Removed ${cand}/pam_soos.so"
    fi
done

# 4. Clean Runtime Directory
if [[ -d "${TARGET_RUN_DIR}" ]]; then
    rm -rf "${TARGET_RUN_DIR}"
    success "Removed runtime directory ${TARGET_RUN_DIR}"
fi

# Destroys the key files of the state directory $1 before anything else is removed
# (GitHub #556): without the keys the encrypted templates and evidence left in recoverable
# blocks cannot be decrypted. Regular files are overwritten and unlinked with `shred -u`
# (plain `rm -f` when shred is missing or fails); a symbolic link is removed, never followed.
# Overwriting is best effort on journaling filesystems and SSDs: only full-disk encryption
# or a full disk wipe protects a disposed disk.
destroy_keys() {
    local dir="$1" key
    for key in master.key evidence.key master.key.next evidence.key.next master.key.cred evidence.key.cred master.key.cred.next evidence.key.cred.next master.key.cred.tmp evidence.key.cred.tmp master.key.unseal.tmp evidence.key.unseal.tmp .master.key.upgrade; do
        if [[ -L "${dir}/${key}" ]]; then
            rm -f -- "${dir}/${key}"
        elif [[ -f "${dir}/${key}" ]]; then
            shred -u -- "${dir}/${key}" 2>/dev/null || rm -f -- "${dir}/${key}"
            success "Destroyed ${dir}/${key}"
        fi
    done
}

# 5. Handle State and Biometric Data
if [[ "${PURGE_DATA}" = true ]]; then
    if [[ -d "${TARGET_STATE_DIR}" && ! -L "${TARGET_STATE_DIR}" ]]; then
        destroy_keys "${TARGET_STATE_DIR}"
    fi
    if [[ -d "${PAM_SNAPSHOT_DIR}" && ! -L "${TARGET_STATE_DIR}" && ! -L "${TARGET_STATE_DIR}/state" ]]; then
        # The snapshot survives step 2 only when the PAM rollback is incomplete or
        # unverified: it is the operator's only pre-install copy, so purge
        # everything else and keep it.
        warn "Purging biometric templates, evidence, and master keys at ${TARGET_STATE_DIR}..."
        find "${TARGET_STATE_DIR}" -mindepth 1 -maxdepth 1 ! -name state -exec rm -rf -- {} +
        find "${TARGET_STATE_DIR}/state" -mindepth 1 -maxdepth 1 ! -name pam-backup -exec rm -rf -- {} +
        warn "Keeping ${PAM_SNAPSHOT_DIR}: the PAM rollback is incomplete or unverified and it holds the pre-install PAM copies."
        warn "Delete it manually once the PAM stack is restored."
    elif [[ -d "${TARGET_STATE_DIR}" ]]; then
        warn "Purging all biometric templates, evidence, and master keys at ${TARGET_STATE_DIR}..."
        rm -rf "${TARGET_STATE_DIR}"
        success "Purged ${TARGET_STATE_DIR}."
    fi
else
    info "Preserving biometric templates, evidence, and master key at ${TARGET_STATE_DIR}."
fi

# 6. Per-user remote companion (GitHub #557). scripts/install_remote.sh installs soos-remote
#    per user (~/.local/bin, a user unit started at every login); it unlocks through logind
#    without soos-daemon, so removing the system install does not stop it. Root never drives
#    a user's manager or tailnet node itself (no `systemctl --user` or Tailscale command):
#    the uninstaller tests whether the companion files exist (nothing is read, written or
#    followed) and prints how to remove them. Only with --remove-companion, on the live
#    system, it runs scripts/install_remote.sh --uninstall (plus --purge under --purge-data)
#    as that user through runuser, with a cleared environment (ADR 2026-12-11 "Uninstaller
#    Removes the Remote Companion on Request"). Homes come from <destdir>/etc/passwd and, on
#    a live run, from a valid SUDO_USER. A companion configured under a non-standard
#    XDG_CONFIG_HOME is not detected (documented residual).
readonly EXIT_COMPANION_REMAINS=2
COMPANION_UNINSTALLER="${SCRIPT_DIR}/install_remote.sh"
BASH_BIN="${BASH}"

# Runs scripts/install_remote.sh --uninstall [--purge] as <user> (uid <uid>, home <home>).
# Refuses root, an invalid name or uid, a relative home and a missing or linked uninstaller
# without running anything. Returns 0 when the user's uninstaller succeeded.
remove_companion_as_user() {
    local user="$1" uid="$2" home="$3" purge_flag=""
    if [[ ! "${user}" =~ ^[a-z_][a-z0-9_-]{0,31}$ || ! "${uid}" =~ ^[0-9]{1,10}$ || "${uid}" -eq 0 || "${home}" != /?* ]]; then
        warn "Not removing the companion of '${user}': invalid user name, uid or home, or root."
        return 1
    fi
    if [[ ! -f "${COMPANION_UNINSTALLER}" || -L "${COMPANION_UNINSTALLER}" ]]; then
        warn "Not removing the companion of '${user}': ${COMPANION_UNINSTALLER} is missing."
        return 1
    fi
    if ! command -v runuser >/dev/null 2>&1; then
        warn "Not removing the companion of '${user}': runuser is not available."
        return 1
    fi
    if [[ "${PURGE_DATA}" = true ]]; then
        purge_flag="--purge"
    fi
    info "Removing the remote companion of '${user}' as that user (install_remote.sh --uninstall ${purge_flag})..."
    if ! runuser -u "${user}" -- env -i HOME="${home}" USER="${user}" LOGNAME="${user}" PATH=/usr/local/bin:/usr/bin:/bin:/run/current-system/sw/bin XDG_RUNTIME_DIR="/run/user/${uid}" DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/${uid}/bus" "${BASH_BIN}" "${COMPANION_UNINSTALLER}" --uninstall ${purge_flag:+"${purge_flag}"}; then
        warn "Removing the remote companion of '${user}' failed."
        return 1
    fi
    return 0
}

readonly COMPANION_MARKERS=(
    ".config/systemd/user/soos-remote.service"
    ".local/bin/soos-remote"
    ".config/systemd/user/soos-push-sender.service"
    ".local/bin/soos-push-sender"
)
COMPANION_FOUND=false
declare -A COMPANION_HOMES=()
declare -A COMPANION_UIDS=()
if [[ -f "${DESTDIR}/etc/passwd" && ! -L "${DESTDIR}/etc/passwd" ]]; then
    while IFS=: read -r pw_name _ pw_uid _ _ pw_home _; do
        [[ -n "${pw_name}" && "${pw_home}" == /?* ]] || continue
        COMPANION_HOMES["${pw_home}"]="${pw_name}"
        COMPANION_UIDS["${pw_home}"]="${pw_uid}"
    done < "${DESTDIR}/etc/passwd"
fi
if [[ -z "${DESTDIR}" && "${SUDO_USER:-}" =~ ^[a-z_][a-z0-9_-]{0,31}$ ]] && command -v getent >/dev/null 2>&1; then
    sudo_entry="$(getent passwd "${SUDO_USER}")" || sudo_entry=""
    sudo_home="$(printf '%s\n' "${sudo_entry}" | cut -d: -f6)"
    if [[ "${sudo_home}" == /?* ]]; then
        COMPANION_HOMES["${sudo_home}"]="${SUDO_USER}"
        COMPANION_UIDS["${sudo_home}"]="$(printf '%s\n' "${sudo_entry}" | cut -d: -f3)"
    fi
fi
companion_files() {
    local home="$1" marker
    found=()
    for marker in "${COMPANION_MARKERS[@]}"; do
        if [[ -e "${DESTDIR}${home}/${marker}" || -L "${DESTDIR}${home}/${marker}" ]]; then
            found+=("${home}/${marker}")
        fi
    done
}
for home in "${!COMPANION_HOMES[@]}"; do
    owner="${COMPANION_HOMES[${home}]}"
    owner_uid="${COMPANION_UIDS[${home}]:-}"
    companion_files "${home}"
    [[ ${#found[@]} -gt 0 ]] || continue
    if [[ "${REMOVE_COMPANION}" = true && -z "${DESTDIR}" ]] && remove_companion_as_user "${owner}" "${owner_uid}" "${home}"; then
        companion_files "${home}"
        if [[ ${#found[@]} -eq 0 ]]; then
            success "Removed the remote companion of '${owner}'."
            info "  Tailscale may still publish its socket path; as '${owner}' run:"
            info "    tailscale serve reset        (or: tailscale funnel --https=443 off)"
            if [[ "${PURGE_DATA}" != true ]]; then
                info "  Its configuration and stores in ${home}/.config/soos were kept (add --purge-data to delete them)."
            fi
            continue
        fi
    fi
    if [[ "${REMOVE_COMPANION}" = true && -n "${DESTDIR}" ]]; then
        warn "--remove-companion acts only on the live system: nothing was run for '${owner}' under ${DESTDIR}."
    fi
    COMPANION_FOUND=true
    echo ""
    warn "The soos remote companion is still installed for user '${owner}': ${found[*]}"
    warn "  It unlocks this PC through logind without soos-daemon, so it keeps working over"
    warn "  Tailscale (and over the Internet with Funnel) after this uninstall. As '${owner}', run:"
    warn "    scripts/install_remote.sh --uninstall"
    warn "  (or run this script again with --remove-companion, which runs it as '${owner}'),"
    warn "  then stop publishing it on the tailnet and the Internet:"
    warn "    tailscale serve reset        (or: tailscale funnel --https=443 off)"
    warn "  Its configuration and stores in ${home}/.config/soos are kept unless --purge-data and"
    warn "  --remove-companion are given together (install_remote.sh --uninstall --purge):"
    warn "  remote.toml (and remote.toml.bak-*), remote-passkeys.json, remote-push.json and the"
    warn "  alert and network histories. Delete them to revoke every registered passkey."
done

if [[ "${PAM_ROLLBACK_INCOMPLETE}" = true ]]; then
    echo ""
    error "PAM rollback is INCOMPLETE: some PAM files still load pam_soos.so or could not be"
    error "written safely (see warnings above)."
    error "pam_soos.so was kept so that these stacks keep working (it returns PAM_IGNORE)."
    error "Restore them from ${PAM_SNAPSHOT_DIR}/pam.d (or remove the pam_soos.so lines and"
    error "fix any success=N jump), then run this script again."
    exit 1
fi

if [[ "${COMPANION_FOUND}" = true ]]; then
    echo ""
    warn "==================================================================="
    warn "  soos system components were removed and the PAM stack restored,"
    warn "  but the remote companion is STILL INSTALLED (see warnings above)."
    warn "==================================================================="
    exit "${EXIT_COMPANION_REMAINS}"
fi

echo ""
success "==================================================================="
success "  soos has been cleanly uninstalled and PAM stack restored.       "
success "==================================================================="
exit 0

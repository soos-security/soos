#!/usr/bin/env bash
# =============================================================================
# setup.sh — Set up soos: one command, one screen
# =============================================================================
# GitHub #901; ADR 2026-12-23 "One Command, One Screen: `./setup.sh`"; spec
# AI/architect_spec_setup_single_screen.md.
#
# The screen only: every change is made by scripts/setup.sh (the engine) and, for the Tailscale
# sign-in, by scripts/setup_exposure.sh. Written in bash so that it opens at once on a PC where
# nothing is installed yet. The engine's output goes to a private log. The sudo prompt, the
# Tailscale link and the pairing code go straight to the terminal, never to the log.
# =============================================================================

set -euo pipefail
umask 077

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
readonly ROOT_DIR
readonly ENGINE="${ROOT_DIR}/scripts/setup.sh"
readonly EXPOSURE="${ROOT_DIR}/scripts/setup_exposure.sh"

readonly MIN_ROWS=20
readonly MIN_COLS=60
readonly PAIR_ROWS=36          # the pairing QR code and its lines
readonly PAIR_WAIT_S=300       # lifetime of a pairing code
readonly TICKET_REFRESH_S=50
readonly SKIPPED=3            # what an optional step returns when the user skips it
readonly MAX_REST=8192         # longest unfinished log line kept by the painter

# Steps: title, sentence shown while it runs, start on the progress bar (percent).
readonly STEPS=("Check this PC" "Install the tools" "Build soos" "Install soos"
    "Prepare the lock screen" "Connect your phone (optional)")
readonly NOTES=("Looking at this PC."
    "Installing what soos needs."
    "The first build takes several minutes. You can keep using this PC."
    "Your password keeps working as usual."
    "Your password keeps working as usual."
    "Preparing the link with your phone. This can take a few minutes.")
readonly STARTS=(0 3 12 75 92 96)
readonly BUILD_STEP=2 LOCK_STEP=4 PHONE_STEP=5
STATES=(todo todo todo todo todo todo)

PREFIX="/usr"
SYSCONFDIR="/etc"
LOCALSTATEDIR="/var"
DIR_ARGS=()
CURRENT=0
BUILD_DONE=0
BUILD_TOTAL=0
MARK=0
PROBLEM=""
REASON=""
READY=false
AT_RISK=false
TAILNET_ONLY=false
SCREEN_OPEN=false
PAINTER=""
KEEPER=""
SAVED_TTY=""
LOG=""

usage() {
    cat <<'EOF'
Usage: ./setup.sh

Sets up soos on this PC, in one screen: installs what is missing, builds and installs soos,
prepares the lock screen and, if you want, connects your phone. Your face is added later, in the
soos app: a PC without a camera is fine.
Run it again at any time: what is done already is not done twice.

Options:
  -h, --help   Display this help message and exit
  --prefix, --sysconfdir, --localstatedir, --runstatedir, --pam-dir <DIR>
               Directories, as in scripts/setup.sh

For scripts, or to choose every option yourself: ./scripts/setup.sh --help
EOF
}

refuse() {
    printf 'setup: %s\n' "$1" >&2
    exit 2
}

# --- terminal ---------------------------------------------------------------

out() { printf '%b' "$1"; }

measure() {
    local size
    size="$(stty size 2>/dev/null)" || size=""
    ROWS="${size%% *}"
    COLS="${size##* }"
    # A terminal that does not know its size answers 0 0.
    [[ "${ROWS}" =~ ^[1-9][0-9]{0,3}$ ]] || ROWS=24
    [[ "${COLS}" =~ ^[1-9][0-9]{0,3}$ ]] || COLS=80
    WIDTH=$((COLS - 4 < 64 ? COLS - 4 : 64))
    LEFT=$(((COLS - WIDTH) / 2))
    PAD="$(printf '%*s' "${LEFT}" '')"
}

choose_style() {
    BOLD='\e[1m' DIM='\e[2m' ACCENT='\e[36m' GOOD='\e[32m' BAD='\e[31m' PLAIN='\e[0m'
    if [[ -n "${NO_COLOR:-}" ]]; then
        ACCENT='' GOOD='' BAD=''
    fi
    local charset="${LC_ALL:-${LC_CTYPE:-${LANG:-}}}"
    if [[ "${charset,,}" =~ utf-?8 && "${TERM}" != linux ]]; then
        SPIN=(⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏)
        TICK='✓' CROSS='✗' DOT='·' FULL='━' EMPTY='─' POINT='›'
    else
        SPIN=('|' '/' '-' "\\\\")
        TICK='*' CROSS='x' DOT='.' FULL='#' EMPTY='-' POINT='>'
    fi
}

line() { out "${PAD}$1${PLAIN}\e[K\r\n"; }

# A blank page with its title; the cursor is left below it. CAN ends a sequence that a killed
# painter may have left unfinished.
page() {
    measure
    out "\030${PLAIN}\e[2J\e[H\r\n"
    line "${BOLD}soos${PLAIN}"
    line ""
    line "${BOLD}$1"
    line ""
}

# Prints text as lines of at most WIDTH characters.
paragraph() {
    local style="$1" word row=""
    local -a words
    read -r -a words <<< "$2" || true
    for word in "${words[@]}"; do
        if ((${#row} + ${#word} + 1 > WIDTH)) && [[ -n "${row}" ]]; then
            line "${style}${row}"
            row=""
        fi
        row+="${row:+ }${word}"
    done
    line "${style}${row}"
}

# Printable ASCII only: a log line can hold anything, terminal sequences included.
plain_text() {
    local LC_ALL=C text="$1"
    text="${text//[^ -~]/}"
    printf '%s' "${text//\\/\/}"
}

open_screen() {
    SAVED_TTY="$(stty -g)"
    SCREEN_OPEN=true
    stty -echo
    out '\e[?1049h\e[?25l'
}

stop_painter() {
    if [[ -n "${PAINTER}" ]]; then
        kill "${PAINTER}" 2>/dev/null || true
        wait "${PAINTER}" 2>/dev/null || true
        PAINTER=""
    fi
}

close_screen() {
    local rc=$?
    trap - EXIT
    trap '' INT TERM HUP
    stop_painter
    if [[ -n "${KEEPER}" ]]; then
        kill "${KEEPER}" 2>/dev/null || true
    fi
    # The repair of a login at risk needs this ticket: the password may no longer be accepted.
    if [[ "${#ESCALATE[@]}" -gt 0 && "${ESCALATE[0]}" == sudo && "${AT_RISK}" != true ]]; then
        sudo -k </dev/null >/dev/null 2>&1 || true
    fi
    if [[ "${SCREEN_OPEN}" == true ]]; then
        stty "${SAVED_TTY}" 2>/dev/null || true
        out '\030\e[0m\e[?25h\e[?1049l' 2>/dev/null || true
        case "${rc}" in
            0) printf 'soos is ready.\n' ;;
            *) if [[ "${AT_RISK}" == true ]]; then
                   printf 'Do not log out, restart or run ./setup.sh again: repair the login settings of this PC now, in this terminal, where %s still works for a few minutes.\n%s\n' "${ESCALATE[0]}" "${REASON}"
               else
                   printf 'Setup is not finished. Run ./setup.sh again to continue.\n'
               fi ;;
        esac 2>/dev/null || true
        [[ ! -f "${LOG}" ]] || printf 'Details: %s\n' "${LOG}" 2>/dev/null || true
    fi
    exit "${rc}"
}

# Leaving the optional last questions once soos is ready is not a failure.
quit() {
    [[ "${READY}" != true ]] || exit 0
    exit "${1:-1}"
}

# Reads one key into KEY: enter, up, down, a character, or none (nothing within $1 seconds).
read_key() {
    local key="" rest="" rc=0
    KEY=none
    if [[ -n "${1:-}" ]]; then
        IFS= read -rsn1 -t "$1" key || rc=$?
        ((rc <= 128)) || return 0
    else
        IFS= read -rsn1 key || rc=$?
        ((rc <= 128)) || { KEY=q; return 0; }
    fi
    ((rc == 0)) || exit 129 # the terminal is gone
    case "${key}" in
        '') KEY=enter ;;
        $'\e')
            IFS= read -rsn2 -t 0.1 rest || true
            case "${rest}" in
                '[A'|OA) KEY=up ;;
                '[B'|OB) KEY=down ;;
            esac
            ;;
        *) KEY="${key}" ;;
    esac
}

# Keys typed before a question never answer it.
drop_keys() {
    local _
    while IFS= read -rsn1 -t 0.01 _; do :; done
}

# Shows the options at the cursor and waits; the answer is the index in CHOICE. `q` quits.
choose() {
    local -a options=("$@")
    local at=0 i
    drop_keys
    out '\e7'
    while true; do
        out '\e8'
        for i in "${!options[@]}"; do
            if ((i == at)); then
                line "${ACCENT}${POINT} ${BOLD}${options[i]}"
            else
                line "  ${options[i]}"
            fi
        done
        line ""
        line "${DIM}Up/Down  Choose    Enter  Confirm    q  Quit"
        read_key
        case "${KEY}" in
            up) at=$(((at + ${#options[@]} - 1) % ${#options[@]})) ;;
            down) at=$(((at + 1) % ${#options[@]})) ;;
            enter) CHOICE="${at}"; return 0 ;;
            q|Q) quit ;;
        esac
    done
}

# Waits for Enter; `q` quits.
confirm() {
    line ""
    line "${ACCENT}Enter${PLAIN}  $1    ${DIM}q  Quit"
    drop_keys
    while true; do
        read_key
        case "${KEY}" in
            enter) return 0 ;;
            q|Q) quit ;;
        esac
    done
}

# --- progress ---------------------------------------------------------------

# Follows one line of the engine's log. A step never goes back: later lines look alike.
track() {
    local to=0
    case "$1" in
        '[INFO]  Installing '*) to=1 ;;
        '[INFO]  Building: '*) to="${BUILD_STEP}" ;;
        '[DONE] build'*) to=$((BUILD_STEP + 1)) ;;
        '[INFO]  Activating the '*) to="${LOCK_STEP}" ;;
    esac
    ((to <= CURRENT)) || CURRENT="${to}"
    if [[ "$1" =~ Building\ \[[^]]*\]\ ([0-9]{1,5})/([0-9]{1,5}) ]]; then
        BUILD_DONE=$((10#${BASH_REMATCH[1]}))
        BUILD_TOTAL=$((10#${BASH_REMATCH[2]}))
    fi
}

draw_progress() {
    local i note="" percent filled bar="" left="" mark
    out '\e[H\r\n'
    line "${BOLD}soos"
    line ""
    for i in "${!STEPS[@]}"; do
        if ((i == CURRENT)); then
            note=""
            if ((i == BUILD_STEP && BUILD_TOTAL > 0)); then
                note="  ${DIM}${BUILD_DONE} of ${BUILD_TOTAL}"
            fi
            mark="${SPIN[TICKS % ${#SPIN[@]}]}"
            line "${ACCENT}${mark}${PLAIN}  ${BOLD}${STEPS[i]}${PLAIN}${note}"
        elif [[ "${STATES[i]}" == "done" ]] || ((i < CURRENT && CURRENT <= LOCK_STEP)); then
            line "${GOOD}${TICK}${PLAIN}  ${STEPS[i]}"
        elif [[ "${STATES[i]}" == skipped ]]; then
            line "${DIM}-  ${STEPS[i]}"
        else
            line "${DIM}${DOT}  ${STEPS[i]}"
        fi
    done
    percent="${STARTS[CURRENT]}"
    if ((CURRENT == BUILD_STEP && BUILD_TOTAL > 0)); then
        percent=$((percent + (STARTS[BUILD_STEP + 1] - percent) * BUILD_DONE / BUILD_TOTAL))
    fi
    filled=$(((WIDTH - 6) * percent / 100))
    for ((i = 0; i < WIDTH - 6; i++)); do
        if ((i < filled)); then bar+="${FULL}"; else left+="${EMPTY}"; fi
    done
    line ""
    line "${ACCENT}${bar}${PLAIN}${DIM}${left}${PLAIN} ${percent}%"
    line ""
    line "${NOTES[CURRENT]}"
    line "${DIM}$((SECONDS / 60)) min $((SECONDS % 60)) s"
    out '\e[J'
}

# Background process: draws while the engine runs and reads what it adds to the log on file
# descriptor 7. $1 fixes the step (the phone run installs and builds too, but stays one step).
paint() {
    local fixed="$1" chunk="" rest="" row
    trap - EXIT
    trap 'exit 0' TERM
    SECONDS=0
    TICKS=0
    measure
    out "${PLAIN}\e[2J"
    while kill -0 "$$" 2>/dev/null; do
        sleep 0.15
        # At the end of the file, read fails and keeps what it got.
        IFS= read -r -N 65536 -u 7 chunk || true
        rest+="${chunk//$'\r'/$'\n'}"
        while [[ "${rest}" == *$'\n'* ]]; do
            row="${rest%%$'\n'*}"
            rest="${rest#*$'\n'}"
            [[ -n "${fixed}" ]] || track "${row}"
        done
        ((${#rest} <= MAX_REST)) || rest="${rest: -MAX_REST}"
        ((TICKS % 10 != 0)) || measure
        draw_progress
        TICKS=$((TICKS + 1))
    done
}

# Runs a command in the foreground (Ctrl-C reaches it) with its output in the log, while the
# painter draws. $1: the step, `-` to follow the log.
work() {
    local step="$1" fixed="" rc=0
    shift
    if [[ "${step}" != - ]]; then
        CURRENT="${step}"
        fixed=1
    fi
    MARK="$(stat -c %s -- "${LOG}")"
    trap ':' INT # the command stops and rolls back by itself
    exec 7< "${LOG}"
    cat <&7 >/dev/null
    # A background job reads /dev/null unless told otherwise; stty needs the terminal.
    paint "${fixed}" < /dev/tty &
    PAINTER=$!
    exec 7<&-
    "$@" >> "${LOG}" 2>&1 || rc=$?
    stop_painter
    trap 'quit 130' INT
    stty "${SAVED_TTY}" -echo
    if [[ -z "${fixed}" ]]; then
        local row
        while IFS= read -r row; do track "${row}"; done < <(this_run)
    fi
    return "${rc}"
}

engine() {
    local step="$1" rc=0
    shift
    work "${step}" bash "${ENGINE}" --yes --progress "${DIR_ARGS[@]}" "$@" || rc=$?
    ! marker 'the PAM stack could NOT be restored' || login_at_risk
    # Every run of the engine prepares the lock screen, the phone's included.
    if ((rc == 0 || rc == 8)) && marker '[DONE] pam'; then
        READY=true
        STATES[LOCK_STEP]="done"
    fi
    return "${rc}"
}

# The one failure that must not be passed: the password may no longer be accepted. No new try, as
# the engine would find soos in the stack and call it done.
login_at_risk() {
    local row
    READY=false
    AT_RISK=true
    REASON=""
    while IFS= read -r row; do
        [[ "${row}" != '[FAIL] pam: '* ]] || REASON="$(plain_text "${row#'[FAIL] pam: '}")"
    done < <(this_run)
    while true; do
        page "${BAD}${CROSS}${PLAIN}${BOLD}  Do not log out or restart yet"
        paragraph "" "The login settings of this PC could not be put back after a failed change. Your password may not be accepted at the next login. Quit, then repair them now, in this same terminal: it keeps its administrator rights for a few minutes."
        line ""
        paragraph "${DIM}" "${REASON:0:400}"
        line ""
        choose "Show details" "Quit"
        ((CHOICE == 0)) || exit 1
        show_details
    done
}

# The log of the last run only, one row per line.
this_run() { tail -c "+$((MARK + 1))" -- "${LOG}" | tr '\r' '\n'; }

# The last line of the run that names a reason, without its tag.
find_reason() {
    local row
    REASON=""
    while IFS= read -r row; do
        case "${row}" in
            '[ERROR] Preflight failed with '*) ;; # a count; the reason is the line before
            '[FAIL] '*|'[ERROR] '*|'[SKIP] '"$1"*) REASON="${row#*] }" ;;
        esac
    done < <(this_run)
    REASON="${REASON#"$1: "}"
    REASON="$(plain_text "${REASON:0:400}")"
}

# Reads the whole log: grep -q would end tr early, a failure under pipefail.
marker() { this_run | grep -cF -- "$1" >/dev/null; }

# --- problems ---------------------------------------------------------------

show_details() {
    local row
    page "Details"
    while IFS= read -r row; do
        line "${DIM}$(plain_text "${row:0:WIDTH}")"
    done < <(this_run | grep -v '^[[:space:]]*$' | tail -n "$((ROWS - 10))")
    line ""
    paragraph "" "Everything is in ${LOG}"
    confirm "Back"
}

# Runs a step until it works. $1: `required` or `optional`. Returns 1 when it was skipped, on the
# problem page or by the step itself.
attempt() {
    local kind="$1" pick rc
    local -a options
    shift
    while true; do
        PROBLEM=""
        REASON=""
        rc=0
        { have_ticket || get_password; } && keep_ticket && "$@" || rc=$?
        ((rc != 0)) || return 0
        ((rc != SKIPPED)) || return 1
        while true; do
            page "${BAD}${CROSS}${PLAIN}${BOLD}  ${PROBLEM}"
            if [[ -n "${REASON}" ]]; then
                paragraph "${DIM}" "${REASON}"
                line ""
            fi
            options=("Try again")
            [[ "${kind}" == required ]] || options+=("Skip")
            if [[ "${PACKAGES_FAILED:-false}" == true && "${FAMILY}" == arch ]]; then
                options+=("Update this PC, then try again")
            fi
            options+=("Show details" "Quit")
            choose "${options[@]}"
            pick="${options[CHOICE]}"
            case "${pick}" in
                "Try again") break ;;
                "Skip") return 1 ;;
                "Update"*)
                    work 1 as_root pacman -Syu --noconfirm || true
                    break
                    ;;
                "Show details") show_details ;;
                "Quit") quit ;;
            esac
        done
    done
}

# --- steps ------------------------------------------------------------------

as_root() { "${ESCALATE[@]}" "$@"; }

# Asked from a child process, as the engine does: some PCs keep one ticket per parent.
have_ticket() {
    if [[ "${ESCALATE[0]}" == sudo ]]; then
        (sudo -n -v; exit $?) 2>/dev/null
    else
        (doas -n true; exit $?) 2>/dev/null
    fi
}

get_password() {
    page "Your password"
    paragraph "" "soos needs administrator rights to install itself. Type the password of this account; it is not shown."
    line ""
    out '\e[?25h'
    local rc=0
    stty "${SAVED_TTY}"
    if [[ "${ESCALATE[0]}" == sudo ]]; then
        # sudo reads the password itself; this script never sees it.
        sudo -v -p "${PAD}Password: " 2>&1 || rc=$?
    else
        doas true || rc=$?
    fi
    stty "${SAVED_TTY}" -echo
    out '\e[?25l'
    if ((rc != 0)); then
        PROBLEM="That did not work"
        REASON="Check the password, and that this account may administer this PC."
        return 1
    fi
    # Such a PC would ask again under the progress bar.
    if ! have_ticket; then
        PROBLEM="This PC asks for the password at every command"
        REASON="This screen cannot work that way. Run ./scripts/setup.sh in this terminal instead."
        return 1
    fi
}

# Refreshes the sudo ticket while the screen is open. The refresher ends when the ticket is lost,
# for example while the PC sleeps; the next step starts a new one.
keep_ticket() {
    [[ "${ESCALATE[0]}" == sudo ]] || return 0
    [[ -z "${KEEPER}" ]] || ! kill -0 "${KEEPER}" 2>/dev/null || return 0
    (
        trap - EXIT
        while kill -0 "$$" 2>/dev/null; do
            sudo -n -v || exit 0
            sleep "${TICKET_REFRESH_S}"
        done
    ) </dev/null >/dev/null 2>&1 &
    KEEPER=$!
}

REINSTALL=()
install_soos() {
    local rc=0 i
    CURRENT=0
    BUILD_TOTAL=0
    PACKAGES_FAILED=false
    # The repository's own tests leave read-only files there, and the engine refuses them.
    [[ ! -d "${ROOT_DIR}/target" ]] || chmod -R u+rwX -- "${ROOT_DIR}/target" 2>/dev/null || true
    engine - --no-enroll --no-remote "${REINSTALL[@]}" || rc=$?
    local family
    for family in arch debian fedora; do
        if this_run | grep -c "^\[DETECT\] distribution: .*(family: ${family})" >/dev/null; then
            FAMILY="${family}"
        fi
    done
    # 6: installed, but the lock screen is not prepared; the next step tries again.
    if ((rc == 0 || rc == 6)); then
        for ((i = 0; i < LOCK_STEP; i++)); do STATES[i]="done"; done
        return 0
    fi
    find_reason preflight
    case "${rc}" in
        2) PROBLEM="This PC is not ready for soos" ;;
        40) PROBLEM="soos could not be built" ;;
        70)
            PROBLEM="soos is installed but did not start"
            REINSTALL=(--reinstall)
            ;;
        129|130|131|143) PROBLEM="Setup was stopped" ;;
        *) PROBLEM="${STEPS[CURRENT]}: this step did not finish" ;;
    esac
    if marker '[FAIL] packages'; then
        PACKAGES_FAILED=true
        PROBLEM="Some tools could not be installed"
        REASON="Check the Internet connection, then try again. If it keeps failing, open Show details."
    fi
    return 1
}

PAM_ARGS=()
prepare_lock_screen() {
    [[ "${READY}" != true ]] || return 0
    engine "${LOCK_STEP}" --only-phase pam "${PAM_ARGS[@]}" || true
    [[ "${READY}" != true ]] || return 0
    PROBLEM="The lock screen could not be prepared"
    find_reason pam
    if marker '[SKIP] pam: --pam off'; then
        PROBLEM="soos was kept out of the lock screen on this PC earlier"
        REASON="Try again adds it. Skip leaves the lock screen as it is."
        PAM_ARGS=(--pam on)
    fi
    return 1
}

# --- phone ------------------------------------------------------------------

read_tailscale() {
    local row
    TS_STATE="" TS_HANDLER="" TS_HTTPS=""
    while IFS= read -r row; do
        case "${row}" in
            state=*) TS_STATE="${row#*=}" ;;
            handler=*) TS_HANDLER="${row#*=}" ;;
            caps_https=*) TS_HTTPS="${row#*=}" ;;
        esac
    done < <(bash "${EXPOSURE}" detect --uid "$(id -u)" 2>/dev/null || true)
}

passkeys() {
    local count
    count="$("${HOME}/.local/bin/soos-remote" passkeys list 2>/dev/null | grep -c 'kind=')" || count=0
    printf '%s' "${count}"
}

connect_phone() {
    local rc=0
    read_tailscale
    if [[ "${TS_STATE}" != Running && "${TS_STATE}" != NeedsLogin && "${TS_STATE}" != Stopped ]]; then
        engine "${PHONE_STEP}" --no-enroll || true
        read_tailscale
    fi
    case "${TS_STATE}" in
        Running) ;;
        NeedsLogin|NoState|Stopped)
            page "Sign in to Tailscale"
            paragraph "" "Tailscale is the private link between this PC and your phone. You sign in, or create a free account, in a browser."
            line ""
            choose "Sign in" "Skip"
            ((CHOICE == 0)) || return "${SKIPPED}"
            page "Sign in to Tailscale"
            paragraph "" "Open the link below in a browser. This page continues by itself."
            paragraph "${DIM}" "It waits up to 10 minutes. Ctrl-C stops."
            line ""
            trap ':' INT # back to the choices, not out of the screen
            # Straight to the terminal: the link is a one-time secret. Without the helper's own
            # status lines.
            as_root bash "${EXPOSURE}" prepare --action login --family "${FAMILY}" \
                --sysconfdir "${SYSCONFDIR}" --sign-in yes </dev/null 2>&1 \
                | grep --line-buffered -v '^\[[A-Z]*\]' || true
            trap 'quit 130' INT
            read_tailscale
            if [[ "${TS_STATE}" != Running ]]; then
                PROBLEM="This PC is not signed in to Tailscale"
                return 1
            fi
            ;;
        *)
            PROBLEM="Tailscale could not be installed"
            find_reason tailscale
            return 1
            ;;
    esac
    engine "${PHONE_STEP}" --no-enroll "${FUNNEL_ARGS[@]}" || rc=$?
    read_tailscale
    if [[ "${TS_HTTPS}" == no ]]; then
        PROBLEM="One Tailscale setting is missing"
        REASON="Open https://login.tailscale.com/admin/dns, turn on HTTPS Certificates, then try again."
        return 1
    fi
    TAILNET_ONLY=false
    ((rc != 8)) || TAILNET_ONLY=true
    # 6: the lock screen is not prepared; 8: reachable from the tailnet only. The phone works in both cases.
    if [[ "${TS_HANDLER}" != ours ]] || ((rc != 0 && rc != 6 && rc != 8)); then
        PROBLEM="The link with your phone is not ready"
        find_reason companion
        return 1
    fi
    (("$(passkeys)" > 0)) || pair_phone
}

pair_phone() {
    local end
    measure
    while ((ROWS < PAIR_ROWS || COLS < MIN_COLS)); do
        page "Make this window taller"
        paragraph "" "The code for your phone needs ${PAIR_ROWS} lines; this window has ${ROWS}."
        paragraph "${DIM}" "Enlarge it, or make its text smaller. s  Skip    q  Quit"
        read_key 1
        case "${KEY}" in
            s|S) return "${SKIPPED}" ;;
            q|Q) quit ;;
        esac
        measure
    done
    page "Scan this code with your phone"
    paragraph "" "First install Tailscale on the phone and sign in to the same account."
    # Straight to the terminal: the code lets a phone register.
    if ! "${HOME}/.local/bin/soos-remote" phone 2>/dev/null; then
        PROBLEM="The code for your phone could not be shown"
        return 1
    fi
    out "${PAD}${DIM}Waiting for your phone...    s  Skip${PLAIN}"
    end=$((SECONDS + PAIR_WAIT_S))
    while ((SECONDS < end)); do
        (("$(passkeys)" == 0)) || return 0
        read_key 2
        case "${KEY}" in
            s|S) return "${SKIPPED}" ;;
            q|Q) quit ;;
        esac
    done
    PROBLEM="Your phone was not added"
    REASON="The code works for 5 minutes. Try again to get a new one."
    return 1
}

phone() {
    FUNNEL_ARGS=()
    if [[ ! -e "${XDG_CONFIG_HOME:-${HOME}/.config}/soos/remote.toml" ]]; then
        page "Add your phone?"
        paragraph "" "See from your phone whether this PC is locked, lock it, and get an alert when somebody tries a wrong password. It uses a free Tailscale account."
        line ""
        choose "Later" "Set up"
        ((CHOICE == 1)) || return 1
        page "Where will you use it?"
        paragraph "" "The second choice makes the sign-in page of this PC reachable from the Internet; only your passkey opens it."
        line ""
        choose "On my own devices, through Tailscale (recommended)" "From any browser on the Internet"
        FUNNEL_ARGS=(--funnel off)
        ((CHOICE == 0)) || FUNNEL_ARGS=(--funnel on)
    fi
    attempt optional connect_phone
}

# --- the app ----------------------------------------------------------------

in_group() { [[ " $(id -nG) " == *" soos "* ]]; }

# A new member of the soos group gets it at the next login; `sg` gives it to the app now.
can_open() {
    [[ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]] || return 1
    in_group || command -v sg >/dev/null 2>&1
}

# The app outlives this terminal.
open_app() {
    local app="${PREFIX}/bin/soos"
    if in_group; then
        setsid -f "${app}" </dev/null >/dev/null 2>&1 || true
    else
        setsid -f sg soos -c "exec $(printf '%q' "${app}")" </dev/null >/dev/null 2>&1 || true
    fi
}

# --- run --------------------------------------------------------------------

while [[ $# -gt 0 ]]; do
    case "$1" in
        -h|--help) usage; exit 0 ;;
        --prefix|--sysconfdir|--localstatedir|--runstatedir|--pam-dir)
            [[ $# -ge 2 && "$2" == /* ]] || refuse "$1 needs an absolute directory"
            case "$1" in
                --prefix) PREFIX="$2" ;;
                --sysconfdir) SYSCONFDIR="$2" ;;
                --localstatedir) LOCALSTATEDIR="$2" ;;
            esac
            DIR_ARGS+=("$1" "$2")
            shift 2
            ;;
        *) refuse "this command takes no such option; for every option, use ./scripts/setup.sh" ;;
    esac
done

[[ -t 0 && -t 1 && "${TERM:-dumb}" != dumb ]] || refuse "open a terminal on this PC and run ./setup.sh there (for scripts: ./scripts/setup.sh)"
[[ "$(id -u)" != 0 ]] || refuse "run ./setup.sh as yourself, without sudo; it asks for your password when needed"
[[ -z "${SSH_CONNECTION:-}${SSH_CLIENT:-}${SSH_TTY:-}" ]] || refuse "run ./setup.sh at the PC itself, not over SSH (for scripts: ./scripts/setup.sh)"
[[ "${HOME:-}" == /* ]] || refuse "HOME is not set"
[[ -f "${ENGINE}" ]] || refuse "scripts/setup.sh is missing: run ./setup.sh from a complete checkout"
ESCALATE=()
if command -v sudo >/dev/null 2>&1; then
    ESCALATE=(sudo -n --)
elif command -v doas >/dev/null 2>&1; then
    ESCALATE=(doas -n --)
else
    refuse "neither sudo nor doas is installed: install sudo, allow this account to use it, then run ./setup.sh again"
fi

LOG_DIR="${XDG_STATE_HOME:-${HOME}/.local/state}/soos"
mkdir -p -- "${LOG_DIR}" || refuse "cannot create ${LOG_DIR}"
LOG="${LOG_DIR}/setup.log"
# A new file every time: never the target of a link, never an old mode.
rm -f -- "${LOG}"
(set -o noclobber; : > "${LOG}") 2>/dev/null || refuse "cannot write ${LOG}"
FAMILY=""

choose_style
trap close_screen EXIT
trap 'quit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
# Ctrl-Z would leave a silent terminal behind.
trap '' TSTP
open_screen
measure
while ((ROWS < MIN_ROWS || COLS < MIN_COLS)); do
    page "Make this window larger"
    line "${DIM}q  Quit"
    read_key 1
    [[ "${KEY}" != [qQ] ]] || exit 1
    measure
done

page "Welcome to soos"
paragraph "" "soos protects this PC: face unlock, alerts, and your phone as a companion. This sets up everything; it asks for your password once."
line ""
paragraph "${DIM}" "The first time takes several minutes. Your password always keeps working."
confirm "Start"

attempt required install_soos
STATES[LOCK_STEP]=skipped
if attempt optional prepare_lock_screen; then
    STATES[LOCK_STEP]="done"
fi
phone || true

if [[ "${READY}" == true ]]; then
    page "${GOOD}${TICK}${PLAIN}${BOLD}  soos is ready"
else
    page "soos is installed, but the lock screen is not prepared"
    paragraph "" "Run ./setup.sh again to finish."
    line ""
fi
paragraph "" "Open the soos app to choose what protects this PC and, if it has a camera, to add your face. Your password always keeps working."
if [[ "${TAILNET_ONLY}" == true ]]; then
    line ""
    paragraph "" "Your phone reaches this PC through Tailscale only: it could not be reached from the Internet yet."
fi
if ! in_group; then
    line ""
    paragraph "${DIM}" "To open it later from the applications menu, log out and back in once."
fi
line ""
if can_open; then
    choose "Open soos" "Close"
    ((CHOICE != 0)) || open_app
else
    confirm "Close"
fi
[[ "${READY}" == true ]]

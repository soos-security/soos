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
    "This takes several minutes. You can keep using this PC."
    "Your password keeps working as usual."
    "Your password keeps working as usual."
    "Preparing the link with your phone. A few minutes.")
readonly STARTS=(0 3 12 75 92 96)
readonly BUILD_STEP=2 LOCK_STEP=4 PHONE_STEP=5
# The wordmark and the star of soos (crates/brand-reveal/src/geometry.rs) as pixels: 0 is the blue
# of the band, 4 the full colour. The star has three frames, a quarter turn from first to last.
readonly MARK_COLS=48 STAR_COLS=10
readonly WORDMARK=(
    344444444444244444444442244444444442344444444444
    444444444444444444444444444444444444444444444444
    134441000024420000000024420000000000134441000024
    001344310024420000000024220000000000001344310024
    420013443100000000000022420000000024420013443100
    420000144431000000000024420000000024420000144431
    444444444444444444444444444444444444444444444444
    444444444443244444444442244444444442444444444443
)
readonly STAR=(
    0000000000 0000000000 0000010000 0000030000 0000042000 0000044310
    0134400000 0002400000 0000300000 0000100000 0000000000 0000000000
    0000000000 0000000000 0000110000 0000330000 0002442000 0134444310
    0134444310 0002442000 0000330000 0000110000 0000000000 0000000000
    0000000000 0000000000 0000100000 0000300000 0002400000 0134400000
    0000044310 0000042000 0000030000 0000010000 0000000000 0000000000
)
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
PHONE_ON=false
LOGO_ROWS=24                  # the smallest window that shows the logo
RESERVE=0                     # rows kept free below the page for its choices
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
    # Rows of the band: the logo, or one line of text.
    HEAD=6
    ((DEPTH > 0 && ROWS >= LOGO_ROWS && WIDTH >= 60)) || HEAD=1
}

# $1: a variable for a colour of the desktop app (crates/gui/src/theme.rs); $2: the nearest of the
# 256 colours; then red, green, blue.
tone() {
    if ((DEPTH == 24)); then
        printf -v "$1" '2;%s;%s;%s' "$3" "$4" "$5"
    else
        printf -v "$1" '5;%s' "$2"
    fi
}

# The look of the desktop app: blue band, pale page. Without UTF-8 or enough colours, plain text
# in the terminal's own colours.
choose_style() {
    local charset="${LC_ALL:-${LC_CTYPE:-${LANG:-}}}"
    DEPTH=0
    KEYS='Up/Down' BULLET='-' TICK='*' CROSS='x' DOT='.' FULL='#' EMPTY='-' POINT='>'
    SPIN=('|' '/' '-' "\\\\")
    if [[ "${charset,,}" =~ utf-?8 && "${TERM}" != linux ]]; then
        KEYS='↑↓' BULLET='•' TICK='✓' CROSS='✗' DOT='○' FULL='━' EMPTY='─' POINT='›'
        SPIN=(⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏)
        if [[ -n "${NO_COLOR:-}" ]]; then
            DEPTH=0
        elif [[ "${COLORTERM:-}" =~ ^(truecolor|24bit)$ ]]; then
            DEPTH=24
        elif [[ "${TERM}" == *256color* ]]; then
            DEPTH=8
        fi
    fi
    light_page
    ((DEPTH == 0)) || draw_pixels
}

# PICK and REST: the chosen row of a list and the others.
light_page() {
    BOLD='\e[1m' DIM='\e[2m' ACCENT='\e[36m' GOOD='\e[32m' BAD='\e[31m' PLAIN='\e[0m'
    [[ -z "${NO_COLOR:-}" ]] || ACCENT='' GOOD='' BAD=''
    BAND="${PLAIN}" PICK="${ACCENT}${BOLD}" REST=''
    ((DEPTH > 0)) || return 0
    local blue pale ink muted track soft good bad
    tone blue 25 0 71 187
    tone pale 255 237 241 255
    tone ink 234 16 24 32
    tone muted 241 90 98 112
    tone track 189 220 228 252
    tone soft 189 201 214 250
    tone good 22 20 108 42
    tone bad 88 138 20 38
    PLAIN="\e[0;38;${ink};48;${pale}m"
    DIM="\e[38;${muted}m" ACCENT="\e[38;${blue}m" GOOD="\e[38;${good}m" BAD="\e[38;${bad}m"
    BAND="\e[0;38;${pale};48;${blue}m" SOFT="\e[38;${soft}m"
    PICK="${BAND}${BOLD}" REST="\e[48;${track}m"
    CORNER="\e[0;38;${blue};48;${pale}m"
}

# The pairing code is drawn for a dark page: all blue.
blue_page() {
    ((DEPTH > 0)) || return 0
    PLAIN="${BAND}" DIM="${SOFT}" ACCENT="${BOLD}"
}

# Two rows of pixels are one row of half blocks. LOGO: one entry per cell; STARS: one per row.
draw_pixels() {
    local i k row
    local -a white=() pink=()
    local -a near_white=(25 68 110 153 255) near_pink=(25 61 97 140 176)
    for i in 0 1 2 3 4; do
        tone "white[i]" "${near_white[i]}" $((237 * i / 4)) $((71 + 170 * i / 4)) $((187 + 17 * i))
        tone "pink[i]" "${near_pink[i]}" $((229 * i / 4)) $((71 + 21 * i)) $((187 + 33 * i / 4))
    done
    LOGO=() STARS=()
    for ((i = 0; i < ${#WORDMARK[@]}; i += 2)); do
        for ((k = 0; k < MARK_COLS; k++)); do
            LOGO+=("\e[38;${white[${WORDMARK[i]:k:1}]};48;${white[${WORDMARK[i + 1]:k:1}]}m▀")
        done
    done
    for ((i = 0; i < ${#STAR[@]}; i += 2)); do
        row=""
        for ((k = 0; k < STAR_COLS; k++)); do
            row+="\e[38;${pink[${STAR[i]:k:1}]};48;${pink[${STAR[i + 1]:k:1}]}m▀"
        done
        STARS+=("${row}")
    done
}

# --- pages ------------------------------------------------------------------
# A page is a list of paragraphs, drawn by `show`, so that a new window size can draw it again.

at() { out "\e[$1;$2H"; }

line() {
    ((ROW <= ROWS - RESERVE)) || return 0
    at "${ROW}" 1
    out "${PAD}$1${PLAIN}\e[K"
    ROW=$((ROW + 1))
}

# Columns $1 to $1 + $2 of the wordmark.
logo() {
    local i cells
    for i in 0 1 2 3; do
        printf -v cells '%s' "${LOGO[@]:i * MARK_COLS + $1:$2}"
        at $((i + 2)) $((LEFT + 1 + $1))
        out "${cells}"
    done
}

star() {
    local i
    for i in 0 1 2 3 4 5; do
        at $((i + 1)) $((LEFT + WIDTH - STAR_COLS + 1))
        out "${STARS[$1 * 6 + i]}"
    done
}

# Clears the window and draws the band. CAN ends a sequence that a killed painter may have left
# unfinished.
band() {
    local i
    out "\030${PLAIN}\e[2J"
    ROW=$((HEAD + 2))
    if ((HEAD == 1)); then
        at 1 1
        out "${BAND}${PAD}${BOLD}soos\e[K${PLAIN}"
        return 0
    fi
    for ((i = 1; i <= HEAD; i++)); do
        at "${i}" 1
        out "${BAND}\e[K"
    done
    if [[ "${PLAIN}" != "${BAND}" ]]; then
        at $((HEAD + 1)) 1
        out "${CORNER}▛"
        at $((HEAD + 1)) "${COLS}"
        out "▜"
    fi
    ((${1:-0} == 1)) || logo 0 "${MARK_COLS}"
    ((${1:-0} == 1)) || star 0
    out "${PLAIN}"
}

page() {
    SCENE=("${2:-}" "${BOLD}" "$1" "" "" "")
}
say() { SCENE+=("" "" "$1"); }
hint() { SCENE+=("" "${DIM}" "$1"); }
item() { SCENE+=("$1" "" "$2"); }
gap() { SCENE+=("" "" ""); }

# Draws the page. Its last lines are left out when they would push its choices out of the window.
show() {
    local i
    measure
    DRAWN="${ROWS} ${COLS}"
    band "$@"
    for ((i = 0; i < ${#SCENE[@]}; i += 3)); do
        paragraph "${SCENE[i]}" "${SCENE[i + 1]}" "${SCENE[i + 2]}"
    done
    at "${ROW}" 1
}

# Prints text as lines of at most WIDTH characters, after its mark ($1) if it has one.
paragraph() {
    local mark="${1:+$1${PLAIN}  }" style="$2" word row="" room="${WIDTH}"
    local -a words
    [[ -z "$1" ]] || room=$((WIDTH - 3))
    read -r -a words <<< "$3" || true
    for word in "${words[@]}"; do
        if ((${#row} + ${#word} + 1 > room)) && [[ -n "${row}" ]]; then
            line "${mark}${style}${row}"
            row=""
            mark="${1:+   }"
        fi
        row+="${row:+ }${word}"
    done
    line "${mark}${style}${row}"
}

# Printable ASCII only: a log line can hold anything, terminal sequences included.
plain_text() {
    local LC_ALL=C text="$1"
    text="${text//[^ -~]/}"
    printf '%s' "${text//\\/\/}"
}

# The title of the window, put back at the end.
title() { ((DEPTH == 0)) || out "\e]2;$1\a"; }

open_screen() {
    SAVED_TTY="$(stty -g)"
    SCREEN_OPEN=true
    stty -echo
    # No line wrap: a long line is cut, and never moves the page.
    out '\e[?1049h\e[?25l\e[?7l'
    ((DEPTH == 0)) || out '\e[22;2t'
    title "soos setup"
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
        out '\030\e[0m\e[?7h\e[?25h\e[?1049l' 2>/dev/null || true
        ((DEPTH == 0)) || out '\e[23;2t' 2>/dev/null || true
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

# Draws the page and its options, and waits; the answer is the index in CHOICE. `q` quits.
choose() {
    local -a options=("$@")
    local at=0 i top keys text
    keys="${ACCENT}${KEYS}${DIM}  Choose    ${ACCENT}Enter${DIM}  Confirm    ${ACCENT}q${DIM}  Quit"
    ((${#options[@]} > 1)) || keys="${ACCENT}Enter${DIM}  $1    ${ACCENT}q${DIM}  Quit"
    RESERVE=$((${#options[@]} + 2))
    show
    RESERVE=0
    top="${ROW}"
    drop_keys
    while true; do
        ROW="${top}"
        for i in "${!options[@]}"; do
            printf -v text '%-*s' $((WIDTH - 3)) "${options[i]}"
            if ((i == at)); then
                line "${PICK} ${POINT} ${text}"
            else
                line "${REST}   ${text}"
            fi
        done
        line ""
        line "${keys}"
        while true; do
            read_key 1
            [[ "${KEY}" == none ]] || break
            measure
            [[ "${DRAWN}" == "${ROWS} ${COLS}" ]] || break
        done
        case "${KEY}" in
            up) at=$(((at + ${#options[@]} - 1) % ${#options[@]})) ;;
            down) at=$(((at + 1) % ${#options[@]})) ;;
            enter) CHOICE="${at}"; return 0 ;;
            q|Q) quit ;;
            none)
                RESERVE=$((${#options[@]} + 2))
                show
                RESERVE=0
                top="${ROW}"
                ;;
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

# The bar fills by eighths of a cell, and glides to its value.
draw_bar() {
    local goal="${STARTS[CURRENT]}" cells=$((WIDTH - 6)) full bar="" rest="" percent
    local -a parts=('' ▏ ▎ ▍ ▌ ▋ ▊ ▉)
    goal=$((goal * 10))
    if ((CURRENT == BUILD_STEP && BUILD_TOTAL > 0)); then
        goal=$((goal + (STARTS[BUILD_STEP + 1] * 10 - goal) * BUILD_DONE / BUILD_TOTAL))
    fi
    SHOWN=$((SHOWN + (goal - SHOWN + 5) / 6))
    percent=$((SHOWN / 10))
    if ((DEPTH > 0)); then
        full=$((cells * SHOWN * 8 / 1000))
        printf -v bar '%*s' $((full / 8)) ''
        bar="${bar// /█}${parts[full % 8]}"
        printf -v rest '%*s' $((cells - (full + 7) / 8)) ''
        line "${REST}${ACCENT}${bar}${rest}${PLAIN}  ${BOLD}${percent}%"
    else
        printf -v bar '%*s' $((cells * SHOWN / 1000)) ''
        printf -v rest '%*s' $((cells - ${#bar})) ''
        line "${ACCENT}${bar// /${FULL}}${PLAIN}${DIM}${rest// /${EMPTY}}${PLAIN} ${percent}%"
    fi
    if ((percent != TITLED)); then
        TITLED="${percent}"
        title "${percent}% - soos setup"
    fi
}

draw_progress() {
    local i note mark
    ROW=$((HEAD + 2))
    line "${BOLD}Setting up soos"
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
    line ""
    draw_bar
    line ""
    line "${NOTES[CURRENT]}"
    line "${DIM}$((SECONDS / 60)) min $((SECONDS % 60)) s"
    # Work turns the star, a quarter every 1.2 s, as in the app.
    ((HEAD > 1 && TICKS % 8 < 2)) || return 0
    if ((TICKS % 8 == 0)); then star 1; else star $((TICKS / 8 % 2 * 2)); fi
    out "${PLAIN}"
}

# Background process: draws while the engine runs and reads what it adds to the log on file
# descriptor 7. $1 fixes the step (the phone run installs and builds too, but stays one step).
paint() {
    local fixed="$1" chunk="" rest="" row
    trap - EXIT
    trap 'exit 0' TERM
    SECONDS=0
    TICKS=0
    TITLED=-1
    SHOWN=$((STARTS[CURRENT] * 10))
    measure
    DRAWN="${ROWS} ${COLS}"
    band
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
        if [[ "${DRAWN}" != "${ROWS} ${COLS}" ]]; then
            DRAWN="${ROWS} ${COLS}"
            band
        fi
        draw_progress
        TICKS=$((TICKS + 1))
    done
}

# Runs a command in the foreground (Ctrl-C reaches it) with its output in the log, while the
# painter draws. $1: the step, `-` to follow the log.
work() {
    local step="$1" fixed="" rc=0 began="${SECONDS}"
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
    title "soos setup"
    # A long step may have ended behind another window.
    ((SECONDS - began < 30)) || out '\a'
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
        page "Do not log out or restart yet" "${BAD}${CROSS}"
        say "The login settings of this PC could not be put back after a failed change. Your password may not be accepted at the next login. Quit, then repair them now, in this same terminal: it keeps its administrator rights for a few minutes."
        gap
        hint "${REASON:0:400}"
        gap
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
        hint "$(plain_text "${row:0:WIDTH}")"
    done < <(this_run | grep -v '^[[:space:]]*$' | tail -n "$((ROWS - HEAD - 10))")
    gap
    say "Everything is in"
    say "${LOG/#${HOME}/\~}"
    gap
    choose "Back"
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
            page "${PROBLEM}" "${BAD}${CROSS}"
            if [[ -n "${REASON}" ]]; then
                say "${REASON}"
                gap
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
    say "soos needs administrator rights to install itself. Type the password of this account, then Enter. It is not shown."
    gap
    show
    local rc=0 prompt="${PAD}Password: "
    # sudo writes "Sorry, try again." at the left edge, then this prompt again: the prompt moves
    # the line above it under the text, and draws its field. sudo-rs gets the plain one.
    if [[ "$(sudo --version 2>/dev/null)" == "Sudo version "* ]]; then
        printf -v prompt '\e[A\r\e[%s@\e[B%s%b%*s%b\e[%sG' "${LEFT}" "${prompt}" "${REST}" \
            $((WIDTH - 10)) '' "${PLAIN}" $((LEFT + 11))
    fi
    out '\e[?25h\e[?7h'
    stty "${SAVED_TTY}"
    if [[ "${ESCALATE[0]}" == sudo ]]; then
        # sudo reads the password itself; this script never sees it.
        LC_ALL=C sudo -v -p "${prompt}" 2>&1 || rc=$?
    else
        doas true || rc=$?
    fi
    stty "${SAVED_TTY}" -echo
    out '\e[?25l\e[?7l'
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
    local rc=0 link plain
    read_tailscale
    if [[ "${TS_STATE}" != Running && "${TS_STATE}" != NeedsLogin && "${TS_STATE}" != Stopped ]]; then
        engine "${PHONE_STEP}" --no-enroll || true
        read_tailscale
    fi
    case "${TS_STATE}" in
        Running) ;;
        NeedsLogin|NoState|Stopped)
            page "Sign in to Tailscale"
            say "Tailscale is the private link between this PC and your phone. You sign in, or create a free account, in a browser."
            gap
            choose "Sign in" "Skip"
            ((CHOICE == 0)) || return "${SKIPPED}"
            page "Sign in to Tailscale"
            say "Open the link below in a browser. This page continues by itself."
            hint "It waits up to 10 minutes. Ctrl-C stops."
            gap
            show
            out '\e[?7h'
            printf -v link '%b' "${ACCENT}${BOLD}"
            printf -v plain '%b' "${PLAIN}"
            trap ':' INT # back to the choices, not out of the screen
            # Straight to the terminal: the link is a one-time secret. Without the helper's own
            # status lines.
            as_root bash "${EXPOSURE}" prepare --action login --family "${FAMILY}" \
                --sysconfdir "${SYSCONFDIR}" --sign-in yes </dev/null 2>&1 \
                | sed -u -e '/^\[[A-Z]*\]/d' -e "s/^/${PAD}/" \
                    -e "s,https://[^[:space:]]*,${link}&${plain}," || true
            trap 'quit 130' INT
            out '\e[?7l'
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
    local rc=0
    measure
    while ((ROWS < PAIR_ROWS || COLS < MIN_COLS)); do
        page "Make this window taller"
        say "The code for your phone needs ${PAIR_ROWS} lines; this window has ${ROWS}."
        say "Enlarge it, or make its text smaller."
        gap
        hint "s  Skip    q  Quit"
        show
        read_key 1
        case "${KEY}" in
            s|S) return "${SKIPPED}" ;;
            q|Q) quit ;;
        esac
        measure
    done
    blue_page
    LOGO_ROWS=$((PAIR_ROWS + 6))
    pairing_code || rc=$?
    LOGO_ROWS=24
    light_page
    return "${rc}"
}

pairing_code() {
    local end
    page "Scan this code with your phone"
    say "First install Tailscale on the phone and sign in to the same account."
    gap
    show
    out '\e[?7h' # the link below the code may be longer than the window
    # Straight to the terminal: the code lets a phone register.
    if ! "${HOME}/.local/bin/soos-remote" phone 2>/dev/null | sed -u "s/^/${PAD}/"; then
        out '\e[?7l'
        PROBLEM="The code for your phone could not be shown"
        return 1
    fi
    out "\e[?7l${PAD}${DIM}Waiting for your phone...    s  Skip    q  Quit${PLAIN}"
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
        say "Your phone can watch over this PC:"
        gap
        item "${ACCENT}${BULLET}" "see whether it is locked, and lock it from anywhere"
        item "${ACCENT}${BULLET}" "get an alert when somebody tries a wrong password"
        gap
        hint "It uses a free Tailscale account. You can add it later."
        gap
        choose "Later" "Set up"
        ((CHOICE == 1)) || return 1
        page "Where will you use it?"
        say "The second choice makes the sign-in page of this PC reachable from the Internet; only your passkey opens it."
        gap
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
    hint "q  Quit"
    show
    read_key 1
    [[ "${KEY}" != [qQ] ]] || exit 1
    measure
done

page "Welcome to soos"
say "This sets up everything and asks for your password once."
gap
item "${ACCENT}${BULLET}" "Unlock this PC with your face"
item "${ACCENT}${BULLET}" "Know when somebody tries to get in"
item "${ACCENT}${BULLET}" "Keep an eye on it from your phone"
gap
hint "The first time takes several minutes. Your password always keeps working."
gap
if ((HEAD > 1)); then
    show 1 # the band without its logo, which then writes itself
    for ((column = 0; column < MARK_COLS; column += 4)); do
        logo "${column}" 4
        sleep 0.03
    done
fi
choose "Start"

attempt required install_soos
STATES[LOCK_STEP]=skipped
if attempt optional prepare_lock_screen; then
    STATES[LOCK_STEP]="done"
fi
! phone || PHONE_ON=true

if [[ "${READY}" == true ]]; then
    page "soos is ready" "${GOOD}${TICK}"
    item "${GOOD}${TICK}" "Installed and running"
    item "${GOOD}${TICK}" "Lock screen prepared"
else
    page "soos is installed, but the lock screen is not prepared" "${BAD}${CROSS}"
    item "${GOOD}${TICK}" "Installed and running"
    item "${DIM}${DOT}" "Lock screen not prepared: run ./setup.sh again to finish"
fi
if [[ "${PHONE_ON}" == true && "${TAILNET_ONLY}" == true ]]; then
    item "${GOOD}${TICK}" "Phone connected, through Tailscale only: it could not be reached from the Internet yet"
elif [[ "${PHONE_ON}" == true ]]; then
    item "${GOOD}${TICK}" "Phone connected"
else
    item "${DIM}${DOT}" "Phone not connected: run ./setup.sh again to add it"
fi
gap
say "Open the soos app to choose what protects this PC and, if it has a camera, to add your face. Your password always keeps working."
if ! in_group; then
    gap
    hint "The applications menu can open it after your next login."
fi
gap
if can_open; then
    choose "Open soos" "Close"
    ((CHOICE != 0)) || open_app
else
    choose "Close"
fi
[[ "${READY}" == true ]]

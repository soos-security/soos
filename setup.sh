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
readonly SLATS="${ROOT_DIR}/scripts/setup_slats.awk"

readonly MIN_ROWS=20
readonly MIN_COLS=60
readonly TEXT_ROWS=18          # a usual page
readonly PAIR_ROWS=36          # the pairing QR code and its lines
readonly PAIR_WAIT_S=300       # lifetime of a pairing code
readonly TICKET_REFRESH_S=50
readonly SKIPPED=3            # what an optional step returns when the user skips it
readonly RESIZED_CODE=4       # the window changed while the pairing code was shown
readonly MAX_REST=8192         # longest unfinished log line kept by the painter
# The first line of a remote.toml that setup wrote (the same as in scripts/setup.sh).
readonly REMOTE_CONFIG_MARKER="# Managed by scripts/setup.sh (soos-setup): re-running setup rewrites this file."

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
STATES=(todo todo todo todo todo todo)

# The characters made of quarters of a cell: upper left 1, upper right 2, lower left 4, lower right 8.
readonly QUARTERS=(" " ▘ ▝ ▀ ▖ ▌ ▞ ▛ ▗ ▚ ▐ ▜ ▄ ▙ ▟ █)

# The scenes of the padlock. A drawing is five signs: its shackle (c closed, q pressed, o open), its
# eyes (d at the user, u at the page, for which it stretches, l, r, s shut, b none: its back), its arms
# (= not seen, u up, w one up), its body (t tall, l low, as when it sits), and its height in half
# rows, below zero when it is still partly in the ground.
readonly COMES_OUT=(cd=t-5:6 cd=t-4:5 cl=t-2:7 cr=t-2:7 cd=t-2:5 qd=t-3:2 cdut2:2 cdut1:1 qd=l0:2 cd=t0:4
    cdwt0:2 cd=t0:2 cdwt0:2 cd=t0:2 cdwt0:3 cd=t0:10)
readonly JOY=(qd=l0:2 osut1:1 osut2:2 osut1:1 qd=l0:2 osut1:1 osut2:2 osut1:1 qd=l0:2 cdut0:4 cd=t0:6)
readonly ASLEEP=(cs=l0:9 qs=l0:9)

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
OPENING=false                 # the next page is shown by the slats, as they rise
MOOD=walk                     # of the padlock: walk, hide, worry, or empty (not there)
LOCK_X=0                      # its cell on the page, and the one it goes to
LOCK_GOAL=0
LOCK_PLAY=()                  # the scene that it plays: drawings, each with its number of steps
LOCK_HOLD=0                   # steps already spent on the first of them
LOCK_HOP=0                    # where it is in a hop
LOCK_NEW=true                 # it has not come out yet
LOCK_IDEA=0
LOCK_IDLE=0                   # steps since something happened: it falls asleep
LOCK_TICK=0
LOCK_SEEN=""                  # the step that ran when it was last drawn
LOCK_DRAWN=""                 # what is on the screen: nothing is written when it is the same
TAILNET_ONLY=false
SCREEN_OPEN=false
PAINTER=""
KEEPER=""
SAVED_TTY=""
PHONE_ON=false
PAGE_ROWS="${TEXT_ROWS}"
RESERVE=0                     # rows kept free below the page for its choices
RESIZED=false                 # set by the signal of a new window size
FILL_PAGE=""                  # builds a page whose text depends on the window
HOLD=false
FRAME=""
LOG=""
NAP=""
declare -A INKS=()
PAGE_LINES=()                 # the rows of the page that the opening shows
ART=()                        # what SLATS drew for the window DRAWN_FOR
DRAWN_FOR=""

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

# While HOLD is true, the drawing is kept in FRAME and `flush` writes it at once: no flicker.
out() {
    if [[ "${HOLD}" == true ]]; then FRAME+="$1"; else printf '%b' "$1"; fi
}

flush() {
    HOLD=false
    printf '%b' "${FRAME}"
    FRAME=""
}

# The layout for the window as it is now: the largest logo that leaves room for the page, the page
# as wide as the logo, and a third of the free rows above the page. SCALE: size of a pixel.
measure() {
    local size free
    RESIZED=false
    size="$(stty size 2>/dev/null)" || size=""
    ROWS="${size%% *}"
    COLS="${size##* }"
    # A terminal that does not know its size answers 0 0.
    [[ "${ROWS}" =~ ^[1-9][0-9]{0,3}$ ]] || ROWS=24
    [[ "${COLS}" =~ ^[1-9][0-9]{0,3}$ ]] || COLS=80
    WIDTH=$((COLS - 4 < 76 ? COLS - 4 : 76))
    HEAD=1
    for SCALE in 2 1; do
        if ((DEPTH > 0 && COLS >= 76 * SCALE + 4 && ROWS >= 20 * SCALE && ROWS >= PAGE_ROWS + 6 * SCALE)); then
            WIDTH=$((76 * SCALE))
            HEAD=$((6 * SCALE))
            break
        fi
    done
    LEFT=$(((COLS - WIDTH) / 2))
    ((HEAD == 1)) || load_art || HEAD=1
    PAD="$(printf '%*s' "${LEFT}" '')"
    free=$(((ROWS - HEAD - PAGE_ROWS) / 3))
    TOP=$((HEAD + 2 + (free < 0 ? 0 : free < 4 ? free : 4)))
}

fits() { ((ROWS >= MIN_ROWS && COLS >= MIN_COLS)); }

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
}

# PICK and REST: the chosen row of a list and the others.
light_page() {
    BOLD='\e[1m' DIM='\e[2m' ACCENT='\e[36m' GOOD='\e[32m' BAD='\e[31m' PLAIN='\e[0m'
    [[ -z "${NO_COLOR:-}" ]] || ACCENT='' GOOD='' BAD=''
    BAND="${PLAIN}" PICK="${ACCENT}${BOLD}" REST=''
    ((DEPTH > 0)) || return 0
    local ink muted soft good bad doze
    tone BLUE 25 0 71 187
    tone PALE 255 237 241 255
    tone PINK 176 229 155 220
    tone ink 234 16 24 32
    tone muted 241 90 98 112
    tone TRACK 189 220 228 252
    tone soft 189 201 214 250
    tone good 22 20 108 42
    tone bad 88 138 20 38
    tone doze 69 96 136 230
    INKS=([" "]="${PALE}" [P]="${PINK}" [B]="${BLUE}" [W]="5;231" [S]="${doze}")
    PLAIN="\e[0;38;${ink};48;${PALE}m"
    DIM="\e[38;${muted}m" ACCENT="\e[38;${BLUE}m" GOOD="\e[38;${good}m" BAD="\e[38;${bad}m"
    BAND="\e[0;38;${PALE};48;${BLUE}m" SOFT="\e[38;${soft}m"
    PICK="${BAND}${BOLD}" REST="\e[48;${TRACK}m"
}

# The pairing code is drawn for a dark page: all blue.
blue_page() {
    ((DEPTH > 0)) || return 0
    PLAIN="${BAND}" DIM="${SOFT}" ACCENT="${BOLD}"
}

# --- pages ------------------------------------------------------------------
# A page is a list of paragraphs, drawn by `show`, so that a new window size can draw it again.

at() { out "\e[$1;$2H"; }

line() {
    ((ROW <= ROWS - RESERVE)) || return 0
    if [[ "${OPENING}" == true ]]; then
        PAGE_LINES[ROW]="$1"
    else
        at "${ROW}" 1
        out "${PAD}$1${PLAIN}\e[K"
    fi
    ROW=$((ROW + 1))
}

# Runs SLATS for the window as it is, with more settings as arguments. It takes the place of the
# subshell that calls it, so that a signal reaches it.
slats() {
    LC_ALL=C exec awk -v rows="${ROWS}" -v cols="${COLS}" -v head="${HEAD}" -v left="${LEFT}" -v scale="${SCALE}" \
        -v depth="${DEPTH}" "$@" -f "${SLATS}" 2>/dev/null
}

# ART: the band, its corners, then the colours of the progress line. Without awk the band is a line
# of text.
load_art() {
    [[ "${DRAWN_FOR}" != "${ROWS} ${COLS} ${HEAD} ${LEFT}" ]] || return 0
    DRAWN_FOR=""
    mapfile -t ART < <(slats)
    ((${#ART[@]} == 34)) || return 1
    DRAWN_FOR="${ROWS} ${COLS} ${HEAD} ${LEFT}"
}

# The opening of the soos lock screen, on the page that PAGE_LINES holds. A key or a new window size ends
# it early: 1 is returned, and the page is still to be drawn.
open_slats() {
    local row rc=0
    for ((row = 1; row <= ROWS; row++)); do
        printf '%b\n' "${PLAIN}${PAD}${PAGE_LINES[row]:-}${PLAIN}\e[K"
    done | slats -v open=1 &
    PAINTER=$!
    while kill -0 "${PAINTER}" 2>/dev/null; do
        if [[ "${RESIZED}" == true ]] || read -t 0; then
            stop_painter
            return 1
        fi
        read -r -t 0.03 -u "${NAP}" _ || true
    done
    wait "${PAINTER}" || rc=1
    PAINTER=""
    return "${rc}"
}

# Draws quarters of cells at row $1 and column $2: rows of letters, two colours in a cell. Four times
# `z` is that character.
quarters() {
    local row="$1" col="$2" y x i bits back ink cells
    local -a art=("${@:3}") four
    for ((y = 0; y < ${#art[@]}; y += 2)); do
        cells=""
        for ((x = 0; x < ${#art[y]}; x += 2)); do
            four=("${art[y]:x:1}" "${art[y]:x+1:1}" "${art[y + 1]:x:1}" "${art[y + 1]:x+1:1}")
            back="${four[0]}" ink="${four[0]}" bits=0
            if [[ "${back}" == z ]]; then
                cells+="\e[38;${INKS[S]};48;${INKS[" "]}mz"
                continue
            fi
            for i in 1 2 3; do
                [[ "${four[i]}" != "${back}" ]] || continue
                ink="${four[i]}"
                bits=$((bits + (1 << i)))
            done
            cells+="\e[38;${INKS["${ink}"]};48;${INKS["${back}"]}m${QUARTERS[bits]}"
        done
        at $((row + y / 2)) "${col}"
        out "${cells}"
    done
}

# Draws the padlock with its foot on row $1: drawing $2 (see COMES_OUT). It is 5 cells wide and 3 high, in
# 8 x 4 cells that leave room for a jump and wipe where it was. A cell holds two colours only, so it
# moves by whole cells, and looks aside only at an even height.
draw_lock() {
    local row="$1" shape="$2" none="                " eyes nose="BBBBPPBBBB" left=" " right=" " i y
    local -a lock art=()
    [[ "${LOCK_DRAWN}" != "$* ${LOCK_X}" ]] || return 0
    LOCK_DRAWN="$* ${LOCK_X}"
    case "${shape:1:1}" in
        d|u) eyes="BWWBBWWB" ;;
        l) eyes="BWWBWWBB" nose="BBBPPBBBBB" ;;
        r) eyes="BBWWBWWB" nose="BBBBBPPBBB" ;;
        s) eyes="BSSBBSSB" ;;
        b) eyes="BBBPPBBB" ;; # the keyhole
    esac
    case "${shape:2:1}" in
        u) left=B right=B ;;
        w) right=B ;;
    esac
    lock=("  PPPPPP  ")
    case "${shape:0:1}" in
        c) lock+=("${left} PP  PP ${right}") ;;
        o) lock+=("${left} PP     ${right}") ;;
    esac
    lock+=("${left}BBBBBBBB${right}" "B${eyes}B")
    if [[ "${shape:3:1}" == t ]]; then lock+=("${nose}" " BBBBBBBB "); else lock+=("BBBBBBBBBB"); fi
    # It stretches to look up.
    [[ "${shape:1:1}" != u ]] || lock=("${lock[0]}" " BBBBBBBB " " ${eyes} " "${nose}" "BBBBBBBBBB" " BBBBBBBB ")
    for ((i = 0; i < 8; i++)); do
        y=$((i - 8 + ${#lock[@]} + ${shape:4}))
        if ((y >= 0 && y < ${#lock[@]})); then art+=("  ${lock[y]}    "); else art+=("${none}"); fi
    done
    if [[ "${shape}" == ?s?l* ]]; then
        # Its breath, higher with the shackle.
        [[ "${shape}" == c* ]] && i=2 || i=4
        art[i]="${art[i]:0:14}zz" art[i + 1]="${art[i + 1]:0:14}zz"
    fi
    quarters $((row - 3)) $((LEFT + 3 + LOCK_X)) "${art[@]}"
    out "${PLAIN}"
}

# Starts the scene $@.
act() { LOCK_PLAY=("$@") LOCK_HOLD=0; }

# It has nothing to do: no scene, and it is where it wanted to go.
resting() { ((${#LOCK_PLAY[@]} == 0 && LOCK_X == LOCK_GOAL)); }

# It wants to go to cell $1: it looks there first.
go() {
    local last=$((WIDTH - 9))
    LOCK_GOAL=$(($1 < 0 ? 0 : $1 > last ? last : $1))
    if ((LOCK_GOAL > LOCK_X)); then act cr=t0:3; elif ((LOCK_GOAL < LOCK_X)); then act cl=t0:3; fi
}

# One step of the padlock, its foot on row $1: its scene, then its way, by hops of $2 steps.
live() {
    local shape="cd=t0" side=r last=$((WIDTH - 9))
    LOCK_TICK=$((LOCK_TICK + 1))
    LOCK_IDLE=$((LOCK_IDLE + 1))
    # The window may be smaller than at the last step.
    ((LOCK_GOAL <= last)) || LOCK_GOAL="${last}"
    ((LOCK_X <= last)) || LOCK_X="${last}"
    if [[ "${MOOD}" == hide ]]; then
        act
        shape="cb=t0"
    elif ((${#LOCK_PLAY[@]} > 0)); then
        LOCK_HOP=0
        shape="${LOCK_PLAY[0]%:*}"
        LOCK_HOLD=$((LOCK_HOLD + 1))
        ((LOCK_HOLD < ${LOCK_PLAY[0]#*:})) || act "${LOCK_PLAY[@]:1}"
    elif ((LOCK_X != LOCK_GOAL)); then
        ((LOCK_X < LOCK_GOAL)) || side=l
        case $((LOCK_HOP % $2)) in
            0) shape="q${side}=t0" ;;
            1|2)
                shape="c${side}=t2"
                LOCK_X=$((LOCK_X + (LOCK_X < LOCK_GOAL ? 1 : -1)))
                ;;
            *) shape="c${side}=t0" ;;
        esac
        LOCK_HOP=$((LOCK_HOP + 1))
    fi
    # It blinks when it stands: it sleeps sitting.
    ((LOCK_TICK % 40 >= 2)) || [[ "${shape}" != ?[dlru]?t0 ]] || shape="${shape:0:1}s${shape:2}"
    draw_lock "$1" "${shape}"
}

# The padlock at a question: it lives right below the page, or $1 rows lower, when the window has the
# room. It comes out, looks at the page and at the user, takes a few steps, says hello, and falls
# asleep when nobody answers.
stroll() {
    local row=$((ROW + ${1:-0})) free steps
    [[ -n "${MOOD}" ]] && ((DEPTH > 0)) && fits || return 0
    free=$((ROWS - row + 1))
    ((free >= 4)) || return 0
    ((free <= 5)) || free=5
    if [[ "${LOCK_NEW}" == true ]]; then
        LOCK_NEW=false
        act "${COMES_OUT[@]}"
    elif resting; then
        LOCK_IDEA=$((LOCK_IDEA + 1))
        if [[ "${MOOD}" == worry ]]; then
            act cu=t0:12 qd=l0:12 cd=l0:1 qd=l0:1 cd=l0:1 qd=l0:1 cd=l0:1 qd=l0:8
        elif ((LOCK_IDLE > 300)); then
            act "${ASLEEP[@]}"
        elif ((LOCK_IDLE > 260)); then
            act cd=l0:8 cs=l0:5 qs=l0:7 cd=t0:2 cr=t0:3 cl=t0:3 cd=l0:8 # it nods off, and wakes up
        elif ((LOCK_IDEA % 2 == 0)); then
            # A walk, away from an edge that is near.
            steps=$((3 + RANDOM % 9))
            ((LOCK_X + steps <= WIDTH - 9 && (LOCK_X < steps || RANDOM % 2 == 0))) || steps=$((-steps))
            go $((LOCK_X + steps))
        else
            case $((RANDOM % 5)) in
                0) act cu=t0:9 cd=t0:12 ;;                                   # the page, then the user
                1) act cd=t0:6 cdwt0:2 cd=t0:2 cdwt0:2 cd=t0:12 ;;           # hello
                2) act cd=t0:8 qd=t0:1 cd=t2:2 qd=t0:1 cd=t2:2 cd=t0:12 ;;   # two hops
                3) act cl=t0:7 cr=t0:7 cd=t0:10 ;;
                4) act cd=l0:12 qd=l0:2 cd=l0:2 qd=l0:2 cd=l0:12 ;;          # it sits down
            esac
        fi
    fi
    live $((row + free - 1)) 4
}

# The padlock while something runs. It stands on the progress line, whose light ends at cell $1. $2:
# `count` when the line fills: it runs after the end of the line, then sits down and waits for it.
# Else the light only passes: it runs after it for a while, and goes back once it is at the end.
escort() {
    local head="$1" row last=$((WIDTH - 9))
    if [[ "${LOCK_SEEN}" != "${CURRENT}" ]]; then
        # The line went to another step.
        for ((row = LOCK_ROW - 3; row <= LOCK_ROW; row++)); do
            at "${row}" 1
            out "${PLAIN}\e[K"
        done
        LOCK_DRAWN=""
        [[ -z "${LOCK_SEEN}" ]] || act "${JOY[@]}"
        LOCK_SEEN="${CURRENT}"
        LOCK_IDLE=0
    fi
    if resting; then
        if [[ "$2" == count ]]; then
            head=$((head - 3 < last ? head - 3 : last))
            ((head >= 0)) || head=0
            if ((head - LOCK_X >= 4 || LOCK_X > head || (head > LOCK_X && head == last))); then
                go "${head}"
                LOCK_IDLE=0
            fi
        elif ((head >= LOCK_X + 3 && head < LOCK_X + 5)); then
            go $((LOCK_X < last ? LOCK_X + 14 : 0))
            LOCK_IDLE=0
        fi
    fi
    if resting; then
        # Short scenes: the line does not wait.
        if ((LOCK_IDLE > 300)); then
            act "${ASLEEP[@]}"
        elif [[ "$2" == count ]]; then
            LOCK_IDEA=$((LOCK_IDEA + 1))
            case $((LOCK_IDEA % 4)) in
                0) act cu=t0:9 ;;
                1) act cd=l0:8 ;;
                2) act cr=l0:9 ;;
                3) act qd=l0:1 cd=l0:1 qd=l0:1 cd=l0:1 ;;
            esac
        elif ((head >= LOCK_X)); then
            act cr=t0:1
        else
            act cl=t0:1
        fi
    fi
    live "${LOCK_ROW}" 3
}

# Clears the window and draws the band. CAN ends a sequence that a killed painter may have left
# unfinished.
band() {
    out "\030${PLAIN}\e[2J"
    LOCK_DRAWN=""
    ROW="${TOP}"
    if ((HEAD == 1)); then
        at 1 1
        out "${BAND}${PAD}${BOLD}soos\e[K${PLAIN}"
        return 0
    fi
    out "${ART[0]}"
    [[ "${PLAIN}" == "${BAND}" ]] || out "${ART[1]}"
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
    measure
    [[ -z "${FILL_PAGE}" ]] || "${FILL_PAGE}"
    if [[ "${OPENING}" == true ]] && ((HEAD > 1)); then
        PAGE_LINES=()
        ROW="${TOP}"
        paragraphs
        OPENING=false
        ! open_slats || return 0
    fi
    OPENING=false
    HOLD=true
    band
    if fits; then paragraphs; else too_small; fi
    at "${ROW}" 1
    flush
}

paragraphs() {
    local i
    for ((i = 0; i < ${#SCENE[@]}; i += 3)); do
        paragraph "${SCENE[i]}" "${SCENE[i + 1]}" "${SCENE[i + 2]}"
    done
}

too_small() {
    local RESERVE=0 PAD="" # no choices here: the whole window is for these lines
    [[ "${AT_RISK}" != true ]] || line "${BAD}${BOLD}Do not log out or restart yet"
    line "${BOLD}Make this window larger"
    line ""
    line "${DIM}The page comes back by itself."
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

# Keys come one by one and are not shown.
quiet_keys() { stty "${SAVED_TTY}" -echo -icanon min 1 time 0; }

open_screen() {
    SAVED_TTY="$(stty -g)"
    SCREEN_OPEN=true
    exec {NAP}<> <(:)
    quiet_keys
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
    HOLD=false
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
        # It also moves the cursor: only where a page can have set a region.
        ((DEPTH == 0)) || out '\030\e[r' 2>/dev/null || true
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

# Reads one key into KEY: enter, up, down, a character, resize (a new window size), or none
# (nothing within $1 pauses of 0.05 s). Without $1 it waits. bash can swallow a key that comes just
# when a timed `read` ends, so a key is read only once it is there, and the pause waits on NAP,
# where nothing ever comes. bash does not end `read` for a new size either.
read_key() {
    local key="" rest="" rc=0 left="${1:-0}"
    KEY=none
    until read -t 0; do
        if [[ "${RESIZED}" == true ]]; then
            KEY=resize
            return 0
        fi
        [[ -z "${1:-}" ]] || ((left-- > 0)) || return 0
        read -r -t 0.05 -u "${NAP}" rest || true
    done
    # -d '': else Ctrl-Space, which bash drops, would make it wait for another key.
    IFS= read -rsn1 -d '' key || rc=$?
    ((rc == 0)) || exit 129 # the terminal is gone
    case "${key}" in
        $'\n'|$'\r') KEY=enter ;;
        '') ;;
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
    while read -t 0 && IFS= read -rsn1 -d '' _; do :; done
}

# Draws the page and its options, and waits; the answer is the index in CHOICE. `q` quits.
choose() {
    local -a options=("$@")
    local at=0 i top="" keys text
    keys="${ACCENT}${KEYS}${DIM}  Choose    ${ACCENT}Enter${DIM}  Confirm    ${ACCENT}q${DIM}  Quit"
    ((${#options[@]} > 1)) || keys="${ACCENT}Enter${DIM}  $1    ${ACCENT}q${DIM}  Quit"
    KEY=resize LOCK_IDLE=0
    while true; do
        case "${KEY}" in
            resize)
                RESERVE=$((${#options[@]} + 2))
                show
                RESERVE=0
                [[ -n "${top}" ]] || drop_keys
                top="${ROW}"
                ;;
            q|Q) quit ;;
        esac
        if fits; then
            case "${KEY}" in
                up) at=$(((at + ${#options[@]} - 1) % ${#options[@]})) ;;
                down) at=$(((at + 1) % ${#options[@]})) ;;
                enter) CHOICE="${at}"; return 0 ;;
            esac
            if [[ "${KEY}" != resize ]]; then
                # It starts, and reads the choice.
                LOCK_GOAL="${LOCK_X}" LOCK_IDLE=0
                act qd=t0:1 cu=t2:1 cu=t0:14 cd=t0:6
            fi
            HOLD=true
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
            flush
        fi
        # Nothing but the padlock moves at a question.
        until read_key 2; [[ "${KEY}" != none ]]; do
            HOLD=true
            stroll
            flush
        done
    done
}

# While another program holds the keyboard, a background process runs $@ at every new window size.
follow_window() {
    trap - EXIT
    trap 'exit 0' TERM
    trap 'RESIZED=true' WINCH
    while kill -0 "$$" 2>/dev/null; do
        sleep 0.2
        [[ "${RESIZED}" == false ]] || "$@"
    done
}

# The Tailscale link is on the terminal only, so its page cannot be drawn again: this colours what
# a larger window adds, and leaves the rest where it is.
widen() {
    local head="${HEAD}" cols="${COLS}" rows="${ROWS}" i from
    measure
    HEAD="${head}"
    # At once, and short: the link may be written at the same time. So the band only gets its blue.
    HOLD=true
    out '\e7'
    for ((i = 1; i <= ROWS; i++)); do
        from=$((cols + 1))
        ((i <= rows)) || from=1
        ((i != head + 1)) || from=2 # the old corner
        ((from <= COLS)) || continue
        at "${i}" "${from}"
        if ((i <= head)); then out "${BAND}\e[K"; else out "${PLAIN}\e[K"; fi
    done
    out '\e8'
    flush
    # Never less than was drawn: most terminals still hold the link when the window grows again.
    ((COLS >= cols)) || COLS="${cols}"
    ((ROWS >= rows)) || ROWS="${rows}"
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

# The line under the step that runs. The build has a count, so its line fills, with light at its head;
# another step has none, so a light passes along its line.
draw_bar() {
    local cells=$((WIDTH - 3)) head tail=0 i bar blank before lit after kind=light percent="${STARTS[CURRENT]}"
    if ((CURRENT == BUILD_STEP && BUILD_TOTAL > 0)); then
        SHOWN=$((SHOWN + (1000 * BUILD_DONE / BUILD_TOTAL - SHOWN + 5) / 6))
        head=$((cells * SHOWN / 1000)) kind=count
        percent=$((percent + (STARTS[BUILD_STEP + 1] - percent) * BUILD_DONE / BUILD_TOTAL))
    else
        head=$((TICKS * 2 % (cells + 16)))
        tail=$((head > 16 ? head - 16 : 0))
    fi
    # Cut as spaces: bash counts bytes when the locale of the terminal is not installed.
    printf -v blank '%*s' "${cells}" ''
    before="${blank:0:tail}"
    i=$((head < cells ? head : cells))
    if ((DEPTH > 0)); then
        # One colour for each of the 16 cells at the head only: this runs ten times a second.
        i=$((head > 16 ? head - 16 : 0))
        bar="\e[38;${TRACK}m"
        if [[ "${kind}" == count ]]; then
            before="${blank:0:i}"
            bar="\e[38;${ART[17]:-${BLUE}}m"
        fi
        bar+="${before// /${FULL}}"
        for ((; i < head && i < cells; i++)); do
            if [[ "${kind}" == count ]]; then
                bar+="\e[38;${ART[1 + head - i]:-${BLUE}}m${FULL}"
            else
                bar+="\e[38;${ART[17 + head - i]:-${BLUE}}m${FULL}"
            fi
        done
        after="${blank:i}"
        bar+="\e[38;${TRACK}m${after// /${FULL}}"
    else
        lit="${blank:tail:i - tail}" after="${blank:i}"
        bar="${before// /${EMPTY}}${lit// /${FULL}}${after// /${EMPTY}}"
    fi
    ((DEPTH == 0)) || { LOCK_ROW=$((ROW + 3)) ROW=$((ROW + 4)); }
    line "   ${bar}"
    ((DEPTH == 0)) || escort "${head}" "${kind}"
    if ((percent != TITLED)); then
        TITLED="${percent}"
        title "${percent}% - soos setup"
    fi
}

draw_progress() {
    local i note mark clock
    fits || return 0
    ROW="${TOP}"
    printf -v clock '%*s' $((WIDTH - 15)) "$((SECONDS / 60)) min $((SECONDS % 60)) s"
    line "${BOLD}Setting up soos${PLAIN}${DIM}${clock}"
    line ""
    for i in "${!STEPS[@]}"; do
        if ((i == CURRENT)); then
            note=""
            if ((i == BUILD_STEP && BUILD_TOTAL > 0)); then
                printf -v note '%*s' $((WIDTH - 3 - ${#STEPS[i]})) "${BUILD_DONE} of ${BUILD_TOTAL}"
            fi
            mark="${SPIN[TICKS % ${#SPIN[@]}]}"
            line "${ACCENT}${mark}${PLAIN}  ${BOLD}${STEPS[i]}${PLAIN}${DIM}${note}"
            draw_bar
        elif [[ "${STATES[i]}" == "done" ]] || ((i < CURRENT && CURRENT <= LOCK_STEP)); then
            line "${GOOD}${TICK}${PLAIN}  ${STEPS[i]}"
        elif [[ "${STATES[i]}" == skipped ]]; then
            line "${DIM}-  ${STEPS[i]}"
        else
            line "${DIM}${DOT}  ${STEPS[i]}"
        fi
    done
    line ""
    line "${DIM}${NOTES[CURRENT]}"
}

# Background process: draws while the engine runs and reads what it adds to the log on file
# descriptor 7. $1 fixes the step (the phone run installs and builds too, but stays one step).
paint() {
    local fixed="$1" chunk="" rest="" row
    trap - EXIT
    trap 'exit 0' TERM
    trap 'RESIZED=true' WINCH
    SECONDS=0
    TICKS=0
    LOCK_SEEN=""
    TITLED=-1
    SHOWN=0
    RESIZED=true
    while kill -0 "$$" 2>/dev/null; do
        read -r -t 0.1 -u "${NAP}" _ || true # no process, unlike sleep
        # At the end of the file, read fails and keeps what it got.
        IFS= read -r -N 65536 -u 7 chunk || true
        rest+="${chunk//$'\r'/$'\n'}"
        while [[ "${rest}" == *$'\n'* ]]; do
            row="${rest%%$'\n'*}"
            rest="${rest#*$'\n'}"
            [[ -n "${fixed}" ]] || track "${row}"
        done
        ((${#rest} <= MAX_REST)) || rest="${rest: -MAX_REST}"
        HOLD=true
        if [[ "${RESIZED}" == true ]]; then
            measure
            band
            fits || too_small
        fi
        draw_progress
        flush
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
    MOOD=walk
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
    quiet_keys
    title "soos setup"
    # A long step may have ended behind another window.
    ((SECONDS - began < 30)) || out '\a'
    if [[ -z "${fixed}" ]]; then
        local row
        # Every line that `track` knows has a bracket; the log of a build is long.
        while IFS= read -r row; do track "${row}"; done < <(this_run | grep -aF '[')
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
    MOOD=""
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
    done < <(this_run | grep -aE '^\[(FAIL|ERROR|SKIP)\] ')
    REASON="${REASON#"$1: "}"
    REASON="$(plain_text "${REASON:0:400}")"
}

# Reads the whole log: grep -q would end tr early, a failure under pipefail.
marker() { this_run | grep -cF -- "$1" >/dev/null; }

# --- problems ---------------------------------------------------------------

details_page() {
    local row
    page "Details"
    while IFS= read -r row; do
        hint "$(plain_text "${row:0:WIDTH}")"
    done < <(this_run | grep -v '^[[:space:]]*$' | tail -n "$((ROWS > TOP + 8 ? ROWS - TOP - 8 : 1))")
    gap
    say "Everything is in"
    say "${LOG/#${HOME}/\~}"
    gap
}

show_details() {
    FILL_PAGE=details_page
    choose "Back"
    FILL_PAGE=""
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
        MOOD=walk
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
            MOOD=worry LOCK_GOAL="${LOCK_X}"
            choose "${options[@]}"
            pick="${options[CHOICE]}"
            case "${pick}" in
                "Try again") break ;;
                "Skip") MOOD=walk; return 1 ;;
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

# The place where another program asks for the password. All that it writes, like the lecture of `sudo`
# to a new user, scrolls between the band and the padlock, below the rows of three tries.
password_place() {
    stroll 5
    if fits && ((DEPTH > 0 && ROWS - ROW >= 8)); then out "\e[${TOP};$((ROW + 4))r"; else out '\e[r'; fi
    at "${ROW}" 1
}

password_page() {
    show
    password_place
    fits || return 0
    out "${PAD}Password: ${REST}$(printf '%*s' $((WIDTH - 10)) '')${PLAIN}\e[$((LEFT + 11))G"
}

get_password() {
    page "Your password"
    say "soos needs administrator rights to install itself. Type the password of this account, then Enter. It is not shown."
    gap
    MOOD=hide
    show
    password_place
    local rc=0 prompt="${PAD}Password: "
    # sudo writes "Sorry, try again." at the left edge, then this prompt again: the prompt moves
    # the line above it under the text, and draws its field. sudo-rs gets the plain one.
    if [[ "$(sudo --version 2>/dev/null)" == "Sudo version "* ]]; then
        # No wrap for the field: the window may be smaller by the second try.
        printf -v prompt '\e[A\r\e[%s@\e[B%s\e[?7l%b%*s%b\e[?7h\e[%sG' "${LEFT}" "${prompt}" "${REST}" \
            $((WIDTH - 10)) '' "${PLAIN}" $((LEFT + 11))
    fi
    out '\e[?25h\e[?7h'
    stty "${SAVED_TTY}"
    follow_window password_page < /dev/tty &
    PAINTER=$!
    if [[ "${ESCALATE[0]}" == sudo ]]; then
        # sudo reads the password itself; this script never sees it.
        LC_ALL=C sudo -v -p "${prompt}" 2>&1 || rc=$?
    else
        doas true || rc=$?
    fi
    stop_painter
    quiet_keys
    out '\e[r\e[?25l\e[?7l'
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
    if marker 'the PAM stack was restored to its content'; then
        REASON="Your login is as it was before: your password works. Show details says what happened."
    fi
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
    local -a first=("${FUNNEL_ARGS[@]}")
    # Without a file no account is known before the sign-in: nothing to apply the answer to yet,
    # and the engine keeps Funnel off as long as this screen has not given it.
    [[ -e "${REMOTE_FILE}" ]] || first=()
    read_tailscale
    if [[ "${TS_STATE}" != Running && "${TS_STATE}" != NeedsLogin && "${TS_STATE}" != Stopped ]]; then
        engine "${PHONE_STEP}" --no-enroll "${first[@]}" || true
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
            follow_window widen < /dev/tty &
            PAINTER=$!
            # Straight to the terminal: the link is a one-time secret. Without the helper's own
            # status lines.
            as_root bash "${EXPOSURE}" prepare --action login --family "${FAMILY}" \
                --sysconfdir "${SYSCONFDIR}" --sign-in yes </dev/null 2>&1 \
                | sed -u -e '/^\[[A-Z]*\]/d' -e "s/^/${PAD}/" \
                    -e "s,https://[^[:space:]]*,${link}&${plain}," || true
            trap 'quit 130' INT
            stop_painter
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
    local rc="${RESIZED_CODE}"
    drop_keys
    while ((rc == RESIZED_CODE)); do
        # One new code once the window is still, not one for each step of its edge.
        while [[ "${RESIZED}" == true ]]; do
            RESIZED=false
            sleep 0.4
        done
        measure
        if ((ROWS < PAIR_ROWS || COLS < MIN_COLS)); then
            page "Make this window taller"
            say "The code for your phone needs ${PAIR_ROWS} lines; this window has ${ROWS}."
            say "Enlarge it, or make its text smaller."
            gap
            hint "Press s to skip, q to quit."
            show
            read_key
            case "${KEY}" in
                s|S) return "${SKIPPED}" ;;
                q|Q) quit ;;
            esac
            continue
        fi
        blue_page
        PAGE_ROWS="${PAIR_ROWS}"
        rc=0
        pairing_code || rc=$?
        PAGE_ROWS="${TEXT_ROWS}"
        light_page
    done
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
        read_key 40
        case "${KEY}" in
            resize) return "${RESIZED_CODE}" ;;
            s|S) return "${SKIPPED}" ;;
            q|Q) quit ;;
        esac
    done
    PROBLEM="Your phone was not added"
    REASON="The code works for 5 minutes. Try again to get a new one."
    return 1
}

# True when the engine will not write remote.toml (resolve_companion in scripts/setup.sh), with the
# REASON: it would refuse any answer, so nothing is asked.
phone_file_refused() {
    local folder="${REMOTE_FILE%/*}" backup="${REMOTE_FILE}.soos-setup.bak" path perms
    REASON=""
    for path in "${folder%/*}" "${folder}" "${REMOTE_FILE}" "${backup}"; do
        if [[ -L "${path}" ]]; then
            REASON="${path} is a symbolic link."
        elif [[ ! -e "${path}" ]]; then
            continue
        elif [[ ! -O "${path}" ]]; then
            REASON="${path} belongs to another account."
        elif [[ "${path}" == "${REMOTE_FILE}" || "${path}" == "${backup}" ]]; then
            [[ -f "${path}" ]] || REASON="${path} is not a regular file."
        elif [[ ! -d "${path}" ]]; then
            REASON="${path} is not a folder."
        fi
        [[ -z "${REASON}" ]] || return 0
    done
    if [[ -e "${REMOTE_FILE}" && ! -r "${REMOTE_FILE}" ]]; then
        REASON="${REMOTE_FILE} cannot be read."
    elif [[ -d "${folder}" ]]; then
        perms="$(stat -c '%a' -- "${folder}")" || perms=777
        (((8#${perms} & 8#022) == 0)) || REASON="${folder} can be changed by other accounts."
    fi
    [[ -n "${REASON}" ]]
}

# True when setup wrote remote.toml, with the answer about the Internet in it: the engine turns
# Funnel on when nothing says otherwise.
phone_answered() {
    local first=""
    [[ -f "${REMOTE_FILE}" ]] || return 1
    IFS= read -r first < "${REMOTE_FILE}" || return 1
    [[ "${first}" == "${REMOTE_CONFIG_MARKER}" ]] || return 1
    grep -qE '^allow_funnel = (true|false)$' -- "${REMOTE_FILE}"
}

phone() {
    REMOTE_FILE="${XDG_CONFIG_HOME:-${HOME}/.config}/soos/remote.toml"
    FUNNEL_ARGS=()
    if phone_file_refused; then
        page "Your phone cannot be set up"
        say "$(plain_text "${REASON}")"
        gap
        say "soos only uses a file of your own there. Correct it, then run ./setup.sh again."
        gap
        choose "Continue"
        return 1
    fi
    if ! phone_answered; then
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
trap 'RESIZED=true' WINCH
open_screen

page "Welcome to soos"
say "This sets up everything and asks for your password once."
gap
item "${ACCENT}${BULLET}" "Unlock this PC with your face"
item "${ACCENT}${BULLET}" "Know when somebody tries to get in"
item "${ACCENT}${BULLET}" "Keep an eye on it from your phone"
gap
hint "The first time takes several minutes. Your password always keeps working."
gap
OPENING=true
choose "Start"

attempt required install_soos
STATES[LOCK_STEP]=skipped
if attempt optional prepare_lock_screen; then
    STATES[LOCK_STEP]="done"
fi
! phone || PHONE_ON=true

if [[ "${READY}" == true ]]; then
    act "${JOY[@]}"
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

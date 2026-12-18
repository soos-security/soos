#!/usr/bin/env bash
# scripts/setup_exposure.sh — Tailscale exposure helper of scripts/setup.sh (GitHub #362 and
# #707, PR B; spec AI/architect_spec_one_command_setup.md sections 7 and 19; ADR 2026-12-18
# "Setup Exposes the Phone Companion Through Tailscale").
#
# The only file of the setup chain that changes Tailscale (serve, funnel, down, up, the package
# install and the first sign-in) or reaches the network for Tailscale (dig, curl; the Android
# APK of the USB install is fetched by scripts/setup_android_app.sh). scripts/setup.sh itself
# still runs only the read-only version query. Every Tailscale command word sequence is one of
# an exact allow-list (invariant STX-S1), every call is bounded, the login is printed only by
# `detect` on its standard output (captured by setup.sh into memory), and the status JSON is
# never stored.
#
# Modes:
#   detect    --uid <N>
#       read-only (user or root): key=value lines state, host, login, tagged, caps_https,
#       caps_funnel, handler, funnel
#   fetch-key --id <ubuntu|debian|fedora> --codename <name> --out <dir>
#       user only: downloads Tailscale's repository key and checks its pinned fingerprint
#   prepare   --action <install|start|login> --family <arch|debian|fedora>
#             --sysconfdir <dir> --sign-in <yes|no> [--key <file>]
#       root only: installs Tailscale with the family's official method, starts tailscaled
#       and runs the first sign-in (the link is printed by Tailscale on the terminal)
#   expose    --uid <N> --user <name> --mode <funnel|serve> --recover <yes|no>
#       root only: serve or funnel unix:/run/user/<N>/soos-remote/remote.sock, checks the
#       Funnel ingress from outside (as the user) and reconnects a stuck Funnel at most once
#   probe     --host <name> --expect <any|200> --window <ingress|e2e>
#       user only: https://<host>/ through the public ingress (result=... line)
#   hint      <reason> [--socket <path>] [--host <name>]
#       prints the manual step for a reason (setup.sh never names these commands itself)
#
# Exit status: 2 on a usage error or a mode run by the wrong user; otherwise 0 (expose and
# prepare report their outcome on their output, never through the exit status), except
# fetch-key, which exits 1 when the key is not verified.

set -euo pipefail
export LC_ALL=C
umask 077

# Bounds (spec section 3; every value positive, pinned by STX-S3).
readonly MAX_TS_JSON_BYTES=262144
readonly TS_QUERY_TIMEOUT_S=10
readonly TS_CHANGE_TIMEOUT_S=30
readonly TS_UP_TIMEOUT_S=60
readonly TS_RUNNING_WAIT_S=60
readonly TS_LOGIN_WAIT_S=600
readonly TS_POLL_INTERVAL_S=2
readonly DNS_TIMEOUT_S=3
readonly DNS_TRIES=2
readonly DNS_CALL_TIMEOUT_S=10
readonly MAX_NAME_SERVERS=4
readonly MAX_INGRESS_IPS=4
readonly MAX_DNS_BYTES=4096
readonly PROBE_CONNECT_TIMEOUT_S=5
readonly PROBE_MAX_TIME_S=10
readonly PROBE_MAX_BYTES=65536
readonly FUNNEL_PROBE_WINDOW_S=90
readonly FUNNEL_PROBE_INTERVAL_S=5
readonly E2E_PROBE_WINDOW_S=30
readonly STUCK_SPAN_S=60
readonly MAX_TAILSCALE_RECOVERIES=1
readonly UNIT_START_TIMEOUT_S=60
readonly PKG_TIMEOUT_S=900
readonly KEY_MAX_BYTES=65536
readonly KEY_FETCH_MAX_TIME_S=60
readonly KEY_CONNECT_TIMEOUT_S=10
readonly MAX_HINT_STDERR_BYTES=2048

# Tailscale's package repository signing key (primary key; spike 6.f of
# AI/research_funnel.md: checked on 2026-12-18 against three sources). A key with any other
# primary fingerprint is never installed.
readonly TAILSCALE_REPO_KEY_FPR="2596A99EAAB33821893C0A79458CA832957F5868"
readonly TAILSCALE_PACKAGE="tailscale"
readonly TAILSCALE_UNIT="tailscaled.service"
readonly KEY_BASE_URL="https://pkgs.tailscale.com/stable"
readonly APT_KEYRING_NAME="tailscale-archive-keyring.gpg"
readonly APT_LIST_NAME="tailscale.list"
readonly FEDORA_REPO_NAME="tailscale.repo"
readonly FEDORA_REPO_ID="tailscale-stable"
readonly RPM_KEY_NAME="RPM-GPG-KEY-tailscale"
# The Fedora repository file, written verbatim (owner decision OD-Q1 of 2026-10-23).
readonly FEDORA_REPO_LINES=(
    '[tailscale-stable]'
    'name=Tailscale stable'
    'baseurl=https://pkgs.tailscale.com/stable/fedora/$basearch'
    'enabled=1'
    'type=rpm'
    'repo_gpgcheck=1'
    'gpgcheck=1'
    'gpgkey=https://pkgs.tailscale.com/stable/fedora/repo.gpg'
)

# The commands this helper runs that scripts/setup.sh's own table does not list (invariant
# SDP3 reads both tables for this file, migration M18).
declare -rA REQUIRED_TOOLS=(
    [tailscale]=optional [gpg]=optional
)

SELF="${BASH_SOURCE[0]}"

usage_error() {
    printf 'setup_exposure.sh: %s\n' "$*" >&2
    exit 2
}

# Every external call is bounded; coreutils timeout is required.
run_bounded() {
    local secs="$1"
    shift
    timeout --kill-after=5 "${secs}" "$@"
}

is_root() {
    [[ "$(id -u)" == 0 ]]
}

valid_host() {
    local host="$1" label prefix count=0
    [[ ${#host} -ge 1 && ${#host} -le 253 && "${host}" == *.ts.net ]] || return 1
    prefix="${host%.ts.net}"
    [[ -n "${prefix}" && "${prefix}" != .* && "${prefix}" != *. && "${prefix}" != *..* ]] || return 1
    local -a labels=()
    IFS=. read -r -a labels <<< "${prefix}"
    for label in "${labels[@]}"; do
        [[ "${label}" =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]] || return 1
        count=$((count + 1))
    done
    [[ ${count} -ge 2 ]]
}

valid_login() {
    [[ ${#1} -ge 1 && ${#1} -le 254 && "$1" =~ ^[A-Za-z0-9._%+@-]+$ ]]
}

valid_uid() {
    [[ "$1" =~ ^[0-9]{1,9}$ ]]
}

valid_user() {
    [[ "$1" =~ ^[a-z_][a-z0-9_-]{0,31}$ && "$1" != root ]]
}

# --- detection (read-only) ----------------------------------------------------------------

TS_STATE=""
TS_HOST=""
TS_LOGIN=""
TS_TAGGED="no"
TS_CAPS_HTTPS="unknown"
TS_CAPS_FUNNEL="unknown"
TS_HANDLER="unknown"
TS_FUNNEL="off"

# Reads `status --json --peers=false`. An empty, oversized or unparsable answer is
# "unavailable", never "running" (spec section 3 sentinel; F8).
read_status() {
    TS_STATE="unavailable"
    TS_HOST=""
    TS_LOGIN=""
    TS_TAGGED="no"
    TS_CAPS_HTTPS="unknown"
    TS_CAPS_FUNNEL="unknown"
    if ! command -v tailscale >/dev/null 2>&1; then
        TS_STATE="absent"
        return 0
    fi
    local json="" err="" rc=0
    json="$(run_bounded "${TS_QUERY_TIMEOUT_S}" tailscale status --json --peers=false 2>/dev/null </dev/null | head -c "$((MAX_TS_JSON_BYTES + 1))")" || rc=$?
    if [[ "${rc}" -ne 0 ]]; then
        # A query cut at its bound (124, or 137 after the kill) is not asked twice.
        [[ "${rc}" -eq 124 || "${rc}" -eq 137 ]] && return 0
        err="$(run_bounded "${TS_QUERY_TIMEOUT_S}" tailscale status --json --peers=false 2>&1 >/dev/null </dev/null | head -c 4096)" || true
        if [[ "${err}" == *"failed to connect to local tailscaled"* ]]; then
            TS_STATE="daemon-down"
        fi
        return 0
    fi
    [[ -n "${json}" && ${#json} -le ${MAX_TS_JSON_BYTES} ]] || return 0
    command -v jq >/dev/null 2>&1 || return 0
    local -a fields=()
    mapfile -t fields < <(jq -r '[(.BackendState // "" | tostring), ((.Self.DNSName // "") | tostring | rtrimstr(".") | ascii_downcase), (((.User // {})[((.Self.UserID // "") | tostring)] // {}).LoginName // "" | tostring), (if ((.Self.Tags // []) | length) > 0 then "yes" else "no" end), (if (.Self.CapMap | type) == "object" then (if (.Self.CapMap | has("https")) then "yes" else "no" end) else "unknown" end), (if (.Self.CapMap | type) == "object" then (if (.Self.CapMap | has("funnel")) then "yes" else "no" end) else "unknown" end)] | map(gsub("[\n\r\t]"; " ")) | .[]' <<< "${json}" 2>/dev/null)
    [[ ${#fields[@]} -eq 6 ]] || return 0
    [[ "${fields[0]}" =~ ^[A-Za-z]{1,32}$ ]] || return 0
    TS_STATE="${fields[0]}"
    if valid_host "${fields[1]}"; then
        TS_HOST="${fields[1]}"
    fi
    # A tagged node has no human owner: its login is never used (spec section 7.1).
    if [[ "${fields[3]}" == yes || "${fields[2]}" == tagged-devices ]]; then
        TS_TAGGED="yes"
    elif valid_login "${fields[2]}"; then
        TS_LOGIN="${fields[2]}"
    fi
    if [[ "${fields[4]}" =~ ^(yes|no|unknown)$ ]]; then
        TS_CAPS_HTTPS="${fields[4]}"
    fi
    if [[ "${fields[5]}" =~ ^(yes|no|unknown)$ ]]; then
        TS_CAPS_FUNNEL="${fields[5]}"
    fi
}

# Classifies the handler on HTTPS port 443 from `serve status --json`: none, ours (exactly
# `/` -> unix:/run/user/<uid>/soos-remote/remote.sock on <host>:443, with Funnel on or off),
# foreign (anything else on 443) or unknown (the configuration cannot be read; spike 6.c
# fallback: the root half decides).
read_handler() {
    local uid="$1" json="" rc=0 line tcp="" web="" key="" handlers=0 ours_line=false
    local target="unix:/run/user/${uid}/soos-remote/remote.sock"
    TS_HANDLER="unknown"
    TS_FUNNEL="off"
    json="$(run_bounded "${TS_QUERY_TIMEOUT_S}" tailscale serve status --json 2>/dev/null </dev/null | head -c "$((MAX_TS_JSON_BYTES + 1))")" || rc=$?
    [[ "${rc}" -eq 0 && -n "${json}" && ${#json} -le ${MAX_TS_JSON_BYTES} ]] || return 0
    command -v jq >/dev/null 2>&1 || return 0
    local -a lines=()
    mapfile -t lines < <(jq -r '((.TCP // {})["443"] // null) as $t | ((.Web // {}) | to_entries | map(select(.key | endswith(":443")))) as $web | ("tcp=" + (if $t == null then "none" elif ($t.HTTPS == true and (($t.TCPForward // "") == "")) then "https" else "other" end)), ("web=" + ($web | length | tostring)), ($web[] | ("key=" + .key), ((.value.Handlers // {}) | to_entries[] | ("handler=" + .key + " " + ((.value.Proxy // "other") | tostring)))), ((.AllowFunnel // {}) | to_entries[] | select(.value == true) | ("funnel=" + .key))' <<< "${json}" 2>/dev/null)
    [[ ${#lines[@]} -ge 2 ]] || return 0
    local -a funnel_keys=()
    for line in "${lines[@]}"; do
        case "${line}" in
            tcp=*) tcp="${line#tcp=}" ;;
            web=*) web="${line#web=}" ;;
            key=*) key="${line#key=}" ;;
            handler=*)
                handlers=$((handlers + 1))
                [[ "${line}" == "handler=/ ${target}" ]] && ours_line=true
                ;;
            funnel=*) funnel_keys+=("${line#funnel=}") ;;
            *) TS_HANDLER="foreign"; return 0 ;;
        esac
    done
    if [[ "${tcp}" == none && "${web}" == 0 ]]; then
        TS_HANDLER="none"
        return 0
    fi
    if [[ "${tcp}" != other && "${web}" == 1 && "${handlers}" -eq 1 && "${ours_line}" == true \
            && ( -z "${TS_HOST}" || "${key}" == "${TS_HOST}:443" ) ]]; then
        TS_HANDLER="ours"
        for line in "${funnel_keys[@]}"; do
            [[ "${line}" == "${key}" ]] && TS_FUNNEL="on"
        done
        return 0
    fi
    TS_HANDLER="foreign"
}

mode_detect() {
    local uid=""
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --uid) [[ $# -ge 2 ]] || usage_error "--uid needs a value"; uid="$2"; shift 2 ;;
            *) usage_error "detect: unknown argument" ;;
        esac
    done
    valid_uid "${uid}" || usage_error "detect needs --uid <N>"
    read_status
    TS_HANDLER="unknown"
    TS_FUNNEL="off"
    if [[ "${TS_STATE}" == Running ]]; then
        read_handler "${uid}"
    fi
    printf 'state=%s\nhost=%s\nlogin=%s\ntagged=%s\ncaps_https=%s\ncaps_funnel=%s\nhandler=%s\nfunnel=%s\n' \
        "${TS_STATE}" "${TS_HOST}" "${TS_LOGIN}" "${TS_TAGGED}" "${TS_CAPS_HTTPS}" \
        "${TS_CAPS_FUNNEL}" "${TS_HANDLER}" "${TS_FUNNEL}"
}

# --- outside reachability (user only; spec section 7.4) -----------------------------------

INGRESS=()

# A public IPv4 address (never 0/8, 10/8, 100.64/10, 127/8, 169.254/16, 172.16/12,
# 192.168/16, 224/4, 240/4).
public_ipv4() {
    local a b c d
    [[ "$1" =~ ^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})$ ]] || return 1
    a=$((10#${BASH_REMATCH[1]}))
    b=$((10#${BASH_REMATCH[2]}))
    c=$((10#${BASH_REMATCH[3]}))
    d=$((10#${BASH_REMATCH[4]}))
    (( a <= 255 && b <= 255 && c <= 255 && d <= 255 )) || return 1
    (( a == 0 || a == 10 || a == 127 || a >= 224 )) && return 1
    (( a == 100 && b >= 64 && b <= 127 )) && return 1
    (( a == 169 && b == 254 )) && return 1
    (( a == 172 && b >= 16 && b <= 31 )) && return 1
    (( a == 192 && b == 168 )) && return 1
    return 0
}

# Asks the ts.net zone's own servers (Tailscale's, already in the trust path of every Funnel
# request) for the public ingress addresses of <host>; no third-party resolver (spike 6.a:
# they answer authoritatively, no referral is followed).
resolve_ingress() {
    local host="$1" out="" line ns
    INGRESS=()
    local -a servers=()
    out="$(run_bounded "${DNS_CALL_TIMEOUT_S}" dig +short "+time=${DNS_TIMEOUT_S}" "+tries=${DNS_TRIES}" NS ts.net 2>/dev/null </dev/null | head -c "${MAX_DNS_BYTES}")" || out=""
    while IFS= read -r line; do
        [[ "${line}" =~ ^[a-z0-9.-]{1,253}\.$ ]] || continue
        servers+=("${line}")
        [[ ${#servers[@]} -ge ${MAX_NAME_SERVERS} ]] && break
    done <<< "${out}"
    for ns in "${servers[@]}"; do
        out="$(run_bounded "${DNS_CALL_TIMEOUT_S}" dig +short +norecurse "+time=${DNS_TIMEOUT_S}" "+tries=${DNS_TRIES}" "@${ns}" "${host}" A 2>/dev/null </dev/null | head -c "${MAX_DNS_BYTES}")" || out=""
        while IFS= read -r line; do
            public_ipv4 "${line}" || continue
            INGRESS+=("${line}")
            [[ ${#INGRESS[@]} -ge ${MAX_INGRESS_IPS} ]] && break
        done <<< "${out}"
        [[ ${#INGRESS[@]} -gt 0 ]] && return 0
    done
    return 0
}

# One probe window: every FUNNEL_PROBE_INTERVAL_S seconds, rotating over the ingress
# addresses, an HTTPS request with the node's name as SNI and full certificate validation.
# Prints result=answered:<code>, result=stuck (the last STUCK_SPAN_S seconds of results were
# all tls_eof and none answered), or result=unverified:<last class>.
run_probe() {
    local host="$1" expect="$2" window="$3"
    local rounds=$((window / FUNNEL_PROBE_INTERVAL_S)) span=$((STUCK_SPAN_S / FUNNEL_PROBE_INTERVAL_S))
    local i=0 code="" rc=0 cls="" last="pending" answered="" eof_run=0 eof_since=0 ip="" start
    [[ ${rounds} -ge 1 ]] || rounds=1
    # Bounded by elapsed time (the window), with the round count as a backstop.
    start="$(now_s)"
    while [[ ${i} -lt ${rounds} ]]; do
        [[ ${i} -gt 0 && $(( $(now_s) - start )) -ge "${window}" ]] && break
        [[ ${i} -gt 0 ]] && sleep "${FUNNEL_PROBE_INTERVAL_S}"
        i=$((i + 1))
        [[ ${#INGRESS[@]} -gt 0 ]] || resolve_ingress "${host}"
        if [[ ${#INGRESS[@]} -eq 0 ]]; then
            last="pending"
            eof_run=0
            continue
        fi
        ip="${INGRESS[$((i % ${#INGRESS[@]}))]}"
        rc=0
        code="$(curl -q --silent --show-error --output /dev/null --write-out '%{http_code}' \
            --resolve "${host}:443:${ip}" --noproxy '*' --proto '=https' --tlsv1.2 \
            --max-redirs 0 --connect-timeout "${PROBE_CONNECT_TIMEOUT_S}" \
            --max-time "${PROBE_MAX_TIME_S}" --max-filesize "${PROBE_MAX_BYTES}" \
            --user-agent soos-setup-probe "https://${host}/" 2>/dev/null </dev/null)" || rc=$?
        case "${rc}" in
            0)
                if [[ "${code}" =~ ^[0-9]{3}$ && "${code}" != 000 ]]; then
                    cls="answered:${code}"
                else
                    cls="error:0"
                fi
                ;;
            35|52|56) cls="tls_eof" ;;
            60) cls="pending" ;;
            6|7|28) cls="unreachable" ;;
            *) cls="error:${rc}" ;;
        esac
        last="${cls}"
        if [[ "${cls}" == answered:* ]]; then
            answered="${cls}"
            eof_run=0
            if [[ "${expect}" == any || "${cls}" == "answered:${expect}" ]]; then
                break
            fi
        elif [[ "${cls}" == tls_eof ]]; then
            [[ ${eof_run} -eq 0 ]] && eof_since="$(now_s)"
            eof_run=$((eof_run + 1))
        else
            eof_run=0
        fi
    done
    if [[ -n "${answered}" ]]; then
        printf 'result=%s\n' "${answered}"
    elif [[ ${eof_run} -ge ${span} || ( ${eof_run} -ge 2 && $(( $(now_s) - eof_since )) -ge ${STUCK_SPAN_S} ) ]]; then
        printf 'result=stuck\n'
    else
        printf 'result=unverified:%s\n' "${last}"
    fi
}

mode_probe() {
    local host="" expect="" window=""
    while [[ $# -gt 0 ]]; do
        [[ $# -ge 2 ]] || usage_error "probe: $1 needs a value"
        case "$1" in
            --host) host="$2" ;;
            --expect) expect="$2" ;;
            --window) window="$2" ;;
            *) usage_error "probe: unknown argument" ;;
        esac
        shift 2
    done
    is_root && usage_error "probe never runs as root (no network probe as root)"
    valid_host "${host}" || usage_error "probe needs --host <node>.<tailnet>.ts.net"
    case "${expect}" in any|200) ;; *) usage_error "probe --expect takes any or 200" ;; esac
    case "${window}" in
        ingress) window="${FUNNEL_PROBE_WINDOW_S}" ;;
        e2e) window="${E2E_PROBE_WINDOW_S}" ;;
        *) usage_error "probe --window takes ingress or e2e" ;;
    esac
    run_probe "${host}" "${expect}" "${window}"
}

# --- repository key (fetched as the user, checked again by root) --------------------------

key_url() {
    case "$1" in
        ubuntu|debian)
            [[ "$2" =~ ^[a-z]{1,32}$ ]] || return 1
            printf '%s/%s/%s.noarmor.gpg' "${KEY_BASE_URL}" "$1" "$2"
            ;;
        fedora) printf '%s/fedora/repo.gpg' "${KEY_BASE_URL}" ;;
        *) return 1 ;;
    esac
}

# True when <file> holds exactly one primary key whose fingerprint is the pinned one, read
# with gpg in a private home under <workdir> (never the caller's keyring).
key_fingerprint_ok() {
    local file="$1" work="$2" out="" line seen_pub=false pubs=0 fpr=""
    command -v gpg >/dev/null 2>&1 || return 1
    [[ -f "${file}" && ! -L "${file}" ]] || return 1
    local size
    size="$(wc -c < "${file}")" || return 1
    [[ "${size}" =~ ^[0-9]+$ && ${size} -ge 1 && ${size} -le ${KEY_MAX_BYTES} ]] || return 1
    mkdir -p -m 0700 -- "${work}/gnupg" || return 1
    out="$(GNUPGHOME="${work}/gnupg" run_bounded "${TS_QUERY_TIMEOUT_S}" gpg --batch --no-tty --with-colons --show-keys -- "${file}" 2>/dev/null </dev/null | head -c "${KEY_MAX_BYTES}")" || return 1
    local -a f=()
    while IFS= read -r line; do
        case "${line}" in
            pub:*)
                pubs=$((pubs + 1))
                seen_pub=true
                ;;
            fpr:*)
                if [[ "${seen_pub}" == true ]]; then
                    IFS=: read -r -a f <<< "${line}"
                    fpr="${f[9]:-}"
                    seen_pub=false
                fi
                ;;
            *) seen_pub=false ;;
        esac
    done <<< "${out}"
    [[ ${pubs} -eq 1 && "${fpr}" == "${TAILSCALE_REPO_KEY_FPR}" ]]
}

mode_fetch_key() {
    local id="" codename="" out="" url=""
    while [[ $# -gt 0 ]]; do
        [[ $# -ge 2 ]] || usage_error "fetch-key: $1 needs a value"
        case "$1" in
            --id) id="$2" ;;
            --codename) codename="$2" ;;
            --out) out="$2" ;;
            *) usage_error "fetch-key: unknown argument" ;;
        esac
        shift 2
    done
    is_root && usage_error "fetch-key never runs as root (no download as root)"
    url="$(key_url "${id}" "${codename}")" || usage_error "fetch-key: unsupported distribution"
    [[ "${out}" == /* && -d "${out}" && ! -L "${out}" && -O "${out}" ]] || usage_error "fetch-key needs --out <own directory>"
    local file="${out}/tailscale-repo.gpg"
    rm -f -- "${file}"
    curl -q --silent --show-error --fail --proto '=https' --proto-redir '=https' --tlsv1.2 --max-redirs 0 --connect-timeout "${KEY_CONNECT_TIMEOUT_S}" --max-time "${KEY_FETCH_MAX_TIME_S}" --max-filesize "${KEY_MAX_BYTES}" --output "${file}" "${url}" </dev/null || {
        rm -f -- "${file}"
        printf '[SKIP] tailscale: the repository key could not be downloaded from %s\n' "${url}"
        exit 1
    }
    if ! key_fingerprint_ok "${file}" "${out}"; then
        rm -f -- "${file}"
        printf '[SKIP] tailscale: the repository key does not match the pinned fingerprint %s; nothing was installed\n' "${TAILSCALE_REPO_KEY_FPR}"
        exit 1
    fi
    printf 'key=%s\n' "${file}"
}

# --- install, start and first sign-in (root only; owner decision OD-Q1) --------------------

OS_ID=""
OS_CODENAME=""
read_os_release() {
    local sysconfdir="$1" file="" candidate line
    for candidate in "${sysconfdir}/os-release" /usr/lib/os-release; do
        if [[ -f "${candidate}" ]]; then
            file="${candidate}"
            break
        fi
    done
    [[ -n "${file}" ]] || return 1
    while IFS= read -r line || [[ -n "${line}" ]]; do
        line="${line//[\"\']/}"
        case "${line}" in
            ID=*) OS_ID="${line#ID=}" ;;
            VERSION_CODENAME=*) OS_CODENAME="${line#VERSION_CODENAME=}" ;;
        esac
    done < "${file}"
}

# Refuses to write through a symbolic link.
write_file() {
    local src="$1" dest="$2"
    [[ ! -L "${dest}" ]] || return 1
    install -m 0644 -- "${src}" "${dest}"
}

install_package() {
    local family="$1" sysconfdir="$2" key="$3"
    if [[ "${family}" == arch ]]; then
        run_bounded "${PKG_TIMEOUT_S}" pacman -S --needed --noconfirm "${TAILSCALE_PACKAGE}" </dev/null || return 1
        return 0
    fi
    [[ "${family}" == debian || "${family}" == fedora ]] || return 1
    [[ "${key}" == /* && -f "${key}" && ! -L "${key}" ]] || return 1
    local work size=""
    work="$(mktemp -d)" || return 1
    # The key is copied first, at most KEY_MAX_BYTES + 1 bytes, and the copy is checked: what is
    # verified is what is installed; a larger file is refused before gpg reads it.
    if head -c "$((KEY_MAX_BYTES + 1))" -- "${key}" > "${work}/key.gpg" 2>/dev/null; then
        size="$(wc -c < "${work}/key.gpg")"
    fi
    if [[ ! "${size}" =~ ^[0-9]+$ || "${size}" -gt "${KEY_MAX_BYTES}" ]] \
            || ! key_fingerprint_ok "${work}/key.gpg" "${work}"; then
        rm -rf -- "${work}"
        printf '[FAIL] tailscale: the repository key does not match the pinned fingerprint %s; nothing was written\n' "${TAILSCALE_REPO_KEY_FPR}"
        return 1
    fi
    if [[ "${family}" == debian ]]; then
        if [[ ! "${OS_ID}" =~ ^(ubuntu|debian)$ || ! "${OS_CODENAME}" =~ ^[a-z]{1,32}$ ]]; then
            rm -rf -- "${work}"
            return 1
        fi
        local keyring="${sysconfdir}/apt/keyrings/${APT_KEYRING_NAME}"
        printf 'deb [signed-by=%s] %s/%s %s main\n' "${keyring}" "${KEY_BASE_URL}" "${OS_ID}" "${OS_CODENAME}" > "${work}/list"
        if ! install -d -m 0755 -- "${sysconfdir}/apt/keyrings" "${sysconfdir}/apt/sources.list.d" \
                || ! write_file "${work}/key.gpg" "${keyring}" \
                || ! write_file "${work}/list" "${sysconfdir}/apt/sources.list.d/${APT_LIST_NAME}"; then
            rm -rf -- "${work}"
            return 1
        fi
        rm -rf -- "${work}"
        DEBIAN_FRONTEND=noninteractive run_bounded "${PKG_TIMEOUT_S}" apt-get update </dev/null || return 1
        DEBIAN_FRONTEND=noninteractive run_bounded "${PKG_TIMEOUT_S}" apt-get install -y "${TAILSCALE_PACKAGE}" </dev/null || return 1
        return 0
    fi
    # dnf imports whatever key the repository's gpgkey URL serves; it is pointed at the
    # verified copy instead (the repository file stays verbatim).
    local rpm_key="${sysconfdir}/pki/rpm-gpg/${RPM_KEY_NAME}"
    printf '%s\n' "${FEDORA_REPO_LINES[@]}" > "${work}/repo"
    if ! install -d -m 0755 -- "${sysconfdir}/pki/rpm-gpg" "${sysconfdir}/yum.repos.d" \
            || ! write_file "${work}/key.gpg" "${rpm_key}" \
            || ! run_bounded "${PKG_TIMEOUT_S}" rpm --import "${rpm_key}" </dev/null \
            || ! write_file "${work}/repo" "${sysconfdir}/yum.repos.d/${FEDORA_REPO_NAME}"; then
        rm -rf -- "${work}"
        return 1
    fi
    rm -rf -- "${work}"
    run_bounded "${PKG_TIMEOUT_S}" dnf install -y "--setopt=${FEDORA_REPO_ID}.gpgkey=file://${rpm_key}" "${TAILSCALE_PACKAGE}" </dev/null || return 1
}

# Monotonic whole seconds since boot (/proc/uptime), for the elapsed-time bounds.
now_s() {
    local up="" rest=""
    read -r up rest < /proc/uptime || up=0
    printf '%s' "${up%%.*}"
}

# Polls the backend state every TS_POLL_INTERVAL_S seconds until Running or until $1 seconds
# have elapsed (a round count is a backstop); with an exit-code file, stops as soon as that
# `tailscale up` has exited with an error (WAIT_UP_RC holds its code).
wait_running() {
    local limit="$1" rc_file="${2:-}" rounds=$(($1 / TS_POLL_INTERVAL_S)) i=0 start rc=""
    start="$(now_s)"
    WAIT_UP_RC=0
    while [[ ${i} -lt ${rounds} && $(( $(now_s) - start )) -lt ${limit} ]]; do
        read_status
        [[ "${TS_STATE}" == Running ]] && return 0
        if [[ -n "${rc_file}" && -s "${rc_file}" ]]; then
            rc=""
            read -r rc < "${rc_file}" || rc=""
            rc_file=""
            if [[ "${rc}" =~ ^[0-9]{1,3}$ && "${rc}" -ne 0 ]]; then
                WAIT_UP_RC="${rc}"
                return 1
            fi
        fi
        sleep "${TS_POLL_INTERVAL_S}"
        i=$((i + 1))
    done
    return 1
}

sign_in() {
    local allowed="$1" pid=""
    read_status
    case "${TS_STATE}" in
        Running)
            printf '[OK] tailscale: connected\n'
            return 0
            ;;
        NeedsLogin|NoState|Stopped) ;;
        *)
            printf '[SKIP] tailscale: not connected (state %s); the steps stay printed\n' "${TS_STATE}"
            return 0
            ;;
    esac
    if [[ "${allowed}" != yes ]]; then
        printf '[SKIP] tailscale: not signed in (no terminal to show the sign-in link)\n'
        mode_hint logged_out
        return 0
    fi
    printf '[INFO]  Sign in to Tailscale: open the link Tailscale prints below in a browser (setup waits up to %s minutes).\n' "$((TS_LOGIN_WAIT_S / 60))"
    # Plain `up` (no argument) keeps the stored preferences; its output (the one-time sign-in
    # link) goes to the terminal only, never to a file, a variable or a log.
    # Only its exit code goes to a private file, so the polling stops when it fails.
    local rc_dir=""
    rc_dir="$(mktemp -d)" || rc_dir=""
    (
        up_rc=0
        run_bounded "${TS_LOGIN_WAIT_S}" tailscale up </dev/null || up_rc=$?
        [[ -n "${rc_dir}" ]] && printf '%s\n' "${up_rc}" > "${rc_dir}/rc"
    ) &
    pid=$!
    if wait_running "${TS_LOGIN_WAIT_S}" "${rc_dir:+${rc_dir}/rc}"; then
        printf '[OK] tailscale: connected\n'
    elif [[ "${WAIT_UP_RC}" -ne 0 ]]; then
        printf '[FAIL] tailscale: sign-in failed (tailscale up exit %s); the steps stay printed\n' "${WAIT_UP_RC}"
        mode_hint logged_out
    else
        printf '[SKIP] tailscale: not signed in within %s minutes; the steps stay printed\n' "$((TS_LOGIN_WAIT_S / 60))"
        mode_hint logged_out
    fi
    wait "${pid}" 2>/dev/null || true
    if [[ -n "${rc_dir}" ]]; then
        rm -rf -- "${rc_dir}"
    fi
}

mode_prepare() {
    local action="" family="" sysconfdir="" sign="" key=""
    while [[ $# -gt 0 ]]; do
        [[ $# -ge 2 ]] || usage_error "prepare: $1 needs a value"
        case "$1" in
            --action) action="$2" ;;
            --family) family="$2" ;;
            --sysconfdir) sysconfdir="$2" ;;
            --sign-in) sign="$2" ;;
            --key) key="$2" ;;
            *) usage_error "prepare: unknown argument" ;;
        esac
        shift 2
    done
    is_root || usage_error "prepare runs as root only"
    case "${action}" in install|start|login) ;; *) usage_error "prepare --action takes install, start or login" ;; esac
    case "${family}" in arch|debian|fedora) ;; *) usage_error "prepare --family takes arch, debian or fedora" ;; esac
    case "${sign}" in yes|no) ;; *) usage_error "prepare --sign-in takes yes or no" ;; esac
    [[ "${sysconfdir}" == /* && "/${sysconfdir}/" != */../* ]] || usage_error "prepare needs an absolute --sysconfdir"
    read_os_release "${sysconfdir}" || true
    if [[ "${action}" == install ]]; then
        if command -v tailscale >/dev/null 2>&1; then
            printf '[OK] tailscale: already installed\n'
        elif install_package "${family}" "${sysconfdir}" "${key}"; then
            printf '[DONE] tailscale: installed from the official %s repository\n' "${family}"
        else
            printf '[SKIP] tailscale: the install did not complete; the steps stay printed\n'
            mode_hint missing
            return 0
        fi
    fi
    if [[ "${action}" == install || "${action}" == start ]]; then
        if ! run_bounded "${UNIT_START_TIMEOUT_S}" systemctl enable --now "${TAILSCALE_UNIT}" </dev/null; then
            printf '[SKIP] tailscale: %s did not start; the steps stay printed\n' "${TAILSCALE_UNIT}"
            return 0
        fi
        printf '[DONE] tailscale: %s enabled and started\n' "${TAILSCALE_UNIT}"
    fi
    sign_in "${sign}"
}

# --- exposure (root only; spec sections 7.3 to 7.5) ---------------------------------------

RECOVERIES=0

apply_exposure() {
    local uid="$1" mode="$2"
    local socket="/run/user/${uid}/soos-remote/remote.sock"
    if [[ "${mode}" == funnel ]]; then
        run_bounded "${TS_CHANGE_TIMEOUT_S}" tailscale funnel --bg --yes "unix:${socket}" </dev/null >/dev/null || return 1
        return 0
    fi
    if [[ "${TS_HANDLER}" == ours ]]; then
        # Our handler with Funnel on: Funnel off, the tailnet handler kept (or put back once
        # when turning Funnel off removed it; spike 6.d.1 fallback).
        run_bounded "${TS_CHANGE_TIMEOUT_S}" tailscale funnel --https=443 off </dev/null >/dev/null || return 1
        read_handler "${uid}"
        [[ "${TS_HANDLER}" == ours ]] && return 0
    fi
    run_bounded "${TS_CHANGE_TIMEOUT_S}" tailscale serve --bg --yes "unix:${socket}" </dev/null >/dev/null || return 1
}

# The probe always runs as the user (no curl or dig as root, R1-6), environment cleared.
probe_as_user() {
    local user="$1" host="$2" out="" line
    out="$(runuser -u "${user}" -- env -i PATH="${PATH}" LC_ALL=C bash "${SELF}" probe --host "${host}" --expect any --window ingress 2>/dev/null)" || out=""
    while IFS= read -r line; do
        if [[ "${line}" == result=* ]]; then
            printf '%s' "${line#result=}"
            return 0
        fi
    done <<< "${out}"
    printf 'unverified:error'
}

recover_stuck() {
    local uid="$1" user="$2" host="$3" err="" rc=0 result=""
    RECOVERIES=$((RECOVERIES + 1))
    printf '[INFO]  funnel: the public address closes every connection: reconnecting Tailscale once (a few seconds offline for every tailnet connection of this PC)\n'
    run_bounded "${TS_CHANGE_TIMEOUT_S}" tailscale down </dev/null >/dev/null 2>&1 || true
    err="$(run_bounded "${TS_UP_TIMEOUT_S}" tailscale up 2>&1 >/dev/null </dev/null | head -c "${MAX_HINT_STDERR_BYTES}")" || rc=$?
    if [[ "${rc}" -ne 0 ]] || ! wait_running "${TS_RUNNING_WAIT_S}"; then
        mode_hint down
        err="${err//[^[:print:]]/ }"
        if [[ -n "${err// /}" ]]; then
            printf '        Tailscale said: %s\n' "${err}"
        fi
        return 0
    fi
    read_handler "${uid}"
    if [[ "${TS_HANDLER}" != ours || "${TS_FUNNEL}" != on ]]; then
        apply_exposure "${uid}" funnel || true
    fi
    result="$(probe_as_user "${user}" "${host}")"
    if [[ "${result}" == answered:* ]]; then
        printf '[OK] funnel: reachable after reconnecting Tailscale\n'
    else
        printf '[FAIL] funnel: still not reachable (%s)\n' "${result}"
        mode_hint stuck
    fi
}

mode_expose() {
    local uid="" user="" mode="" recover="" pw_uid="" entry="" result="" want="off"
    while [[ $# -gt 0 ]]; do
        [[ $# -ge 2 ]] || usage_error "expose: $1 needs a value"
        case "$1" in
            --uid) uid="$2" ;;
            --user) user="$2" ;;
            --mode) mode="$2" ;;
            --recover) recover="$2" ;;
            *) usage_error "expose: unknown argument" ;;
        esac
        shift 2
    done
    is_root || usage_error "expose runs as root only"
    valid_uid "${uid}" || usage_error "expose needs --uid <N>"
    valid_user "${user}" || usage_error "expose needs --user <name>"
    case "${mode}" in funnel|serve) ;; *) usage_error "expose --mode takes funnel or serve" ;; esac
    case "${recover}" in yes|no) ;; *) usage_error "expose --recover takes yes or no" ;; esac
    # Everything is checked again as root; the socket path is constructed, never received.
    entry="$(getent passwd "${user}")" || entry=""
    IFS=: read -r _ _ pw_uid _ <<< "${entry}"
    if [[ "${pw_uid}" != "${uid}" ]]; then
        printf '[SKIP] tailscale: the uid of %s is not %s\n' "${user}" "${uid}"
        return 0
    fi
    read_status
    if [[ "${TS_STATE}" != Running ]]; then
        printf '[SKIP] tailscale: not connected (state %s)\n' "${TS_STATE}"
        mode_hint down
        return 0
    fi
    if [[ -z "${TS_HOST}" ]]; then
        printf '[SKIP] tailscale: this node has no valid <node>.<tailnet>.ts.net name\n'
        return 0
    fi
    read_handler "${uid}"
    case "${TS_HANDLER}" in
        foreign)
            printf '[SKIP] tailscale: HTTPS port 443 of this node already serves something else; setup never replaces it\n'
            mode_hint foreign_handler
            return 0
            ;;
        unknown)
            printf '[SKIP] tailscale: the serve configuration cannot be read\n'
            return 0
            ;;
    esac
    [[ "${mode}" == funnel ]] && want="on"
    if [[ "${TS_HANDLER}" == ours && "${TS_FUNNEL}" == "${want}" ]]; then
        if [[ "${mode}" == funnel ]]; then
            printf '[OK] tailscale: already exposed through Funnel\n'
        else
            printf '[OK] tailscale: already exposed on the tailnet only\n'
        fi
    else
        apply_exposure "${uid}" "${mode}" || true
        read_handler "${uid}"
        if [[ "${TS_HANDLER}" != ours || "${TS_FUNNEL}" != "${want}" ]]; then
            printf '[FAIL] tailscale: configuration not applied\n'
            mode_hint manual --socket "/run/user/${uid}/soos-remote/remote.sock"
            return 0
        fi
        if [[ "${mode}" == funnel ]]; then
            printf '[OK] tailscale: exposed through Funnel at https://%s/\n' "${TS_HOST}"
        else
            printf '[OK] tailscale: exposed on the tailnet only at https://%s/\n' "${TS_HOST}"
        fi
    fi
    [[ "${mode}" == funnel ]] || return 0
    result="$(probe_as_user "${user}" "${TS_HOST}")"
    case "${result}" in
        answered:*)
            printf '[OK] funnel: reachable from the Internet\n'
            return 0
            ;;
        stuck) ;;
        *)
            printf '[WARN] funnel: not verified from the Internet (%s)\n' "${result}"
            mode_hint unverified --host "${TS_HOST}"
            return 0
            ;;
    esac
    if [[ "${recover}" != yes || ${RECOVERIES} -ge ${MAX_TAILSCALE_RECOVERIES} ]]; then
        printf '[FAIL] funnel: stuck: the public address closes every connection\n'
        mode_hint stuck
        return 0
    fi
    recover_stuck "${uid}" "${user}" "${TS_HOST}"
}

# --- manual steps (every message naming these Tailscale commands lives here, R1-2) --------

mode_hint() {
    local reason="${1:-}" socket="/run/user/<uid>/soos-remote/remote.sock" host="<node>.<tailnet>.ts.net"
    [[ $# -gt 0 ]] && shift
    while [[ $# -gt 0 ]]; do
        [[ $# -ge 2 ]] || usage_error "hint: $1 needs a value"
        case "$1" in
            --socket) [[ "$2" =~ ^/run/user/[0-9]{1,9}/soos-remote/remote\.sock$ ]] && socket="$2" ;;
            --host) valid_host "$2" && host="$2" ;;
            *) usage_error "hint: unknown argument" ;;
        esac
        shift 2
    done
    case "${reason}" in
        down) printf '[FAIL] tailscale: the connection is DOWN - run: sudo tailscale up\n' ;;
        logged_out) printf '[INFO]  Sign in to Tailscale with: sudo tailscale up, then re-run ./scripts/setup.sh\n' ;;
        missing) printf '[INFO]  Install Tailscale (https://tailscale.com/download/linux), sign in with: sudo tailscale up, then re-run ./scripts/setup.sh\n' ;;
        funnel_off) printf '[INFO]  To remove the public listener of the companion: sudo tailscale funnel --https=443 off\n' ;;
        no_https) printf '[INFO]  Turn HTTPS certificates on for the tailnet (admin console, DNS, HTTPS Certificates), then re-run ./scripts/setup.sh\n' ;;
        no_funnel_cap) printf '[INFO]  Grant this node the funnel attribute in the tailnet policy (admin console, Access controls, nodeAttrs), then re-run ./scripts/setup.sh\n' ;;
        foreign_handler) printf '[INFO]  Check: tailscale serve status; move the other port-443 handler away (or dedicate another node name), then re-run ./scripts/setup.sh\n' ;;
        stuck) printf '[INFO]  The Funnel ingress closes every connection: run sudo tailscale down, then sudo tailscale up, and re-run ./scripts/setup.sh (Docs/REMOTE_COMPANION.md section 2q)\n' ;;
        unverified) printf '[INFO]  Check from the phone with Wi-Fi and the Tailscale VPN off: open https://%s/ ; if it does not load, see Docs/REMOTE_COMPANION.md section 2q\n' "${host}" ;;
        manual) printf '[INFO]  Publish it yourself: tailscale serve --bg unix:%s (tailnet), or tailscale funnel --bg unix:%s (Internet)\n' "${socket}" "${socket}" ;;
        *) usage_error "hint: unknown reason" ;;
    esac
}

# --- main ---------------------------------------------------------------------------------

command -v timeout >/dev/null 2>&1 || usage_error "coreutils timeout is required"
[[ $# -ge 1 ]] || usage_error "a mode is required: detect, fetch-key, prepare, expose, probe or hint"
MODE="$1"
shift
case "${MODE}" in
    detect) mode_detect "$@" ;;
    fetch-key) mode_fetch_key "$@" ;;
    prepare) mode_prepare "$@" ;;
    expose) mode_expose "$@" ;;
    probe) mode_probe "$@" ;;
    hint) mode_hint "$@" ;;
    *) usage_error "unknown mode" ;;
esac

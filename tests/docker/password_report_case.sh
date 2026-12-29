#!/usr/bin/env bash
# =============================================================================
# tests/docker/password_report_case.sh — part 8 of systemd_unit_acceptance_test.sh
# (GitHub #925, #926; matrix FBO19)
# =============================================================================
# Sourced by the harness inside its systemd container, after its helpers (fail, warn,
# success, now_ms, has, journal_cursor, journal_since) and constants. It only defines
# functions: run by itself it does nothing, and the case refuses to run outside a container.
# =============================================================================

# Journal of the daemon after cursor $1, flushed and without colours.
plain_journal_since() {
    journalctl --sync
    journal_since "$1" | sed -e 's/\x1b\[[0-9;]*m//g'
}

# Part 8 — only a password of the same PAM transaction ends "password required" (GitHub #925,
# #926; FBO18, FBO19). ssh and cron come first: the reset by sudo then proves that the state
# was still there and that a report does reach the daemon.
part8_only_a_real_password_ends_password_required() {
    [[ -f /.dockerenv ]] || fail "Part 8 changes accounts and sudoers: it runs in the test container only."
    if [[ ! -f "${MANIFEST}" ]]; then
        warn "SKIPPED: part 8 (real ssh, cron and sudo) needs the real models (--models host|download)."
        return 0
    fi
    local service
    for service in sshd cron sudo; do
        grep -Eq '^@include[[:space:]]+common-auth' "/etc/pam.d/${service}" \
            || fail "Part 8: the packaged /etc/pam.d/${service} no longer includes common-auth"
    done
    local uid state="/var/lib/soos/state/face-backoff.state"
    local reset='Face back-off reset after a password success from a root peer'
    uid="$(id -u "${DOAS_USER}")"

    # 10 vetoes and a cool-down that never ends (u64::MAX): the terminal state.
    printf '%s\n' '# password report test: no camera and no logind in the container' \
        '[pipeline]' 'use_mock_camera = true' > /etc/soos/daemon.toml
    systemctl stop "${UNIT}"
    [[ -d "$(dirname "${state}")" ]] || fail "Part 8: the daemon did not create $(dirname "${state}")"
    (umask 077 && printf 'soos-face-backoff 1\n%s 10 %s000000000 18446744073709551615\n' \
        "${uid}" "$(date +%s)" > "${state}")
    systemctl reset-failed "${UNIT}"
    systemctl start "${UNIT}"
    bash /workspace/scripts/wait_daemon_ready.sh --socket "${SOCKET}" \
        --manifest "${MANIFEST}" --admin /usr/bin/soos-admin --timeout 10 >/dev/null \
        || fail "Part 8: the daemon is not ready"
    local cursor log
    cursor="$(journal_cursor)"

    # A key-based login: sshd calls pam_setcred and never pam_authenticate.
    local key="/root/soos-part8-key" home
    home="$(getent passwd "${DOAS_USER}" | cut -d: -f6)"
    rm -f "${key}" "${key}.pub"
    ssh-keygen -q -t ed25519 -N '' -f "${key}"
    install -d -m 0700 -o "${DOAS_USER}" -g "${DOAS_USER}" "${home}/.ssh"
    install -m 0600 -o "${DOAS_USER}" -g "${DOAS_USER}" "${key}.pub" "${home}/.ssh/authorized_keys"
    mkdir -p /run/sshd
    /usr/sbin/sshd -o ListenAddress=127.0.0.1 -o Port=2222 -o UsePAM=yes \
        -o PasswordAuthentication=no -o PidFile=/run/soos-part8-sshd.pid \
        || fail "Part 8: sshd did not start"
    local remote_uid
    remote_uid="$(timeout 30 ssh -i "${key}" -p 2222 -o BatchMode=yes \
        -o ConnectionAttempts=10 \
        -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR \
        "${DOAS_USER}@127.0.0.1" id -u </dev/null)" || fail "Part 8: the key-based ssh login failed"
    [[ "${remote_uid}" = "${uid}" ]] || fail "Part 8: ssh ran as '${remote_uid}', expected ${uid}"
    kill "$(cat /run/soos-part8-sshd.pid)"

    # A cron job: cron calls pam_setcred with both flags and never pam_authenticate.
    local ran="/tmp/soos-part8-cron-ran" deadline
    rm -f "${ran}"
    printf '* * * * * touch %s\n' "${ran}" | crontab -u "${DOAS_USER}" -
    /usr/sbin/cron || fail "Part 8: cron did not start"
    deadline=$(( $(now_ms) + 130000 ))
    until [[ -e "${ran}" ]]; do
        (( $(now_ms) < deadline )) || fail "Part 8: the cron job did not run within 130 s"
        sleep 1
    done
    kill "$(cat /run/crond.pid)"
    crontab -u "${DOAS_USER}" -r

    # Time for a wrong report to arrive before the state is read.
    sleep 2
    log="$(plain_journal_since "${cursor}")"
    if grep -qF "${reset}" <<< "${log}"; then
        fail "Part 8: a key-based ssh login or a cron job was reported as a password: ${log}"
    fi
    grep -q "^${uid} " "${state}" || fail "Part 8: ssh or cron ended the password-required state"

    # The real sudo with the password: one report, for the user who typed it.
    (umask 0337 && printf '%s ALL=(root) PASSWD: ALL\n' "${DOAS_USER}" > /etc/sudoers.d/soos-part8)
    visudo -cq || fail "Part 8: sudoers drop-in rejected"
    local sudo_uid
    sudo_uid="$(printf '%s\n' 'container-only' \
        | timeout 30 setsid -w runuser -u "${DOAS_USER}" -- sudo -S -k -p '' id -u)" \
        || fail "Part 8: sudo refused the password"
    [[ "${sudo_uid}" = "0" ]] || fail "Part 8: sudo ran as '${sudo_uid}', expected 0"
    deadline=$(( $(now_ms) + 10000 ))
    until log="$(plain_journal_since "${cursor}")" && grep -qF "${reset}" <<< "${log}"; do
        (( $(now_ms) < deadline )) || fail "Part 8: the password typed for sudo was not reported: ${log}"
        sleep 0.5
    done
    [[ "$(grep -cF "${reset}" <<< "${log}")" -eq 1 ]] || fail "Part 8: more than one reset: ${log}"
    grep -F "${reset}" <<< "${log}" | has -E "target_uid=${uid}( |\$)" \
        || fail "Part 8: the report does not name the user who typed the password: ${log}"
    if grep -q "^${uid} " "${state}"; then
        fail "Part 8: the password-required state is still on disk after sudo"
    fi
    success "Part 8: a real key-based ssh login and a real cron job reported no password; the real sudo with a password ended the password-required state of the invoking user, once."
}

#!/usr/bin/env bash
# Audit proof for F-124 (verifier V-low-install-ci-low): a model of the trap layout of
# scripts/install.sh lines 924-941 (on_exit clears only the EXIT trap, INT and TERM stay armed
# as `exit 130` / `exit 143`). It shows what a second INT does while the rollback loop runs.
# Nothing of soos is executed; the rollback here only prints lines.
#
# Usage: audit_trap_model.sh                    (the model; run by the driver below)
#        audit_trap_model.sh --drive [INT|TERM] (starts the model, sends the signal twice)
set -u

if [[ "${1:-}" == "--drive" ]]; then
    sig="${2:-INT}"
    out="$(mktemp "${TMPDIR:?TMPDIR must point to a scratch directory}/trap_model.XXXXXX")"
    # A background job of a non-interactive shell starts with SIGINT ignored, and an ignored
    # signal cannot be trapped: give the model the default disposition, as a foreground
    # installer started from a terminal has.
    env --default-signal=INT bash "$0" > "${out}" 2>&1 &
    pid=$!
    sleep 1
    kill "-${sig}" "${pid}"     # first signal: starts the rollback through on_exit
    sleep 1.2
    kill "-${sig}" "${pid}"     # second signal, in the middle of the rollback loop
    wait "${pid}"
    rc=$?
    echo "--- two ${sig} signals, 1.2 s apart"
    cat "${out}"
    echo "model exit code: ${rc}"
    if grep -q 'rollback complete' "${out}"; then
        echo "RESULT: the rollback ran to its end"
    else
        echo "RESULT: the rollback was cut short by the second ${sig}"
    fi
    rm -f -- "${out}"
    exit 0
fi

COMMITTED=false
rollback() {
    local i
    for i in 1 2 3 4 5 6; do
        echo "rollback: restoring file ${i} of 6"
        sleep 0.5
    done
    echo "rollback complete"
}

# Same shape as scripts/install.sh:924-941.
on_exit() {
    local rc=$?
    trap - EXIT
    if [[ "${COMMITTED}" != true ]]; then
        [[ "${rc}" -eq 0 ]] && rc=1
        rollback
        echo "Installation FAILED (exit ${rc}); all changes were rolled back."
    fi
    exit "${rc}"
}
trap on_exit EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

echo "installing (uncommitted)"
sleep 30 &
wait $!

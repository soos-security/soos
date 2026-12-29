//! One-command setup `scripts/setup.sh` core (GitHub #372, PR 1 of #362; ADR 2026-10-13
//! "One-Command Setup `scripts/setup.sh` and Default-On Installer Profile"; spec
//! `AI/architect_spec_one_command_install.md`; rows SET1-SET18).
//!
//! Static contracts read the script; behavioral contracts run it without root against a fake
//! root (`--prefix`, `--sysconfdir`, `--localstatedir`, `--runstatedir`, `--pam-dir` below a
//! scratch directory) in a fake checkout whose helper scripts are stubs, with a restricted
//! `PATH`: stub commands first, then symlinks to a fixed set of harmless tools. No real `sudo`,
//! package manager, `systemctl`, `loginctl`, `cargo` or `tailscale` is reachable.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests utilize direct assertions, panics, and indexing"
)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const SETUP: &str = "scripts/setup.sh";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read_repo(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// The script without comment-only lines (a `#` after code is kept: it never hides a command
/// in this script, and keeping it makes the checks stricter).
fn setup_code() -> String {
    read_repo(SETUP)
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------------------
// Static contracts
// ---------------------------------------------------------------------------

/// SET1: present, executable, strict bash, no `eval`, os-release parsed and never sourced.
#[test]
fn test_set_s1_script_is_strict_bash_without_eval() {
    let path = workspace_root().join(SETUP);
    let mode = fs::metadata(&path)
        .expect("scripts/setup.sh must exist")
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111, "scripts/setup.sh must be executable");
    let text = read_repo(SETUP);
    assert!(
        text.starts_with("#!/usr/bin/env bash\n"),
        "setup.sh must be a bash script"
    );
    assert!(
        text.lines().any(|l| l.trim() == "set -euo pipefail"),
        "setup.sh must run with set -euo pipefail"
    );
    let code = setup_code();
    for word in code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        assert_ne!(word, "eval", "setup.sh must never use eval");
    }
    for line in code.lines() {
        let t = line.trim_start();
        assert!(
            !(t.starts_with("source ") || t.starts_with(". ")) || !t.contains("os-release"),
            "os-release must be parsed, never sourced: {line}"
        );
        assert!(
            !t.contains("source ") || !t.contains("release"),
            "os-release must never be sourced: {line}"
        );
    }
    assert!(
        code.contains("while IFS= read -r"),
        "os-release must be parsed line by line"
    );
}

/// SET2: the package lists come only from `scripts/check_build_deps.sh --print-packages`;
/// no package name of those lists is repeated in setup.sh.
#[test]
fn test_set_s2_package_lists_come_only_from_check_build_deps() {
    let code = setup_code();
    assert!(
        code.contains("check_build_deps.sh") && code.contains("--print-packages"),
        "setup.sh must read the package lists from check_build_deps.sh --print-packages"
    );
    for group in ["build", "models", "gui"] {
        assert!(
            code.contains(group),
            "setup.sh must request the {group} group"
        );
    }
    let deps = read_repo("scripts/check_build_deps.sh");
    let mut tokens = Vec::new();
    for line in deps.lines() {
        let line = line.trim();
        let Some((name, rest)) = line.split_once("=(") else {
            continue;
        };
        if !(name.ends_with("_BUILD") || name.ends_with("_GUI") || name.ends_with("_MODELS")) {
            continue;
        }
        for token in rest.trim_end_matches(')').split_whitespace() {
            tokens.push(token.to_string());
        }
    }
    assert!(
        tokens.len() > 20,
        "parsed too few package names from check_build_deps.sh"
    );
    // Shell words (a path such as `packaging/pam/arch` is one word, not a package name).
    let words: Vec<&str> = code
        .split(|c: char| c.is_whitespace() || "\"'()=;|&".contains(c))
        .collect();
    // `pam` is also the name of the pam phase and its option (GitHub #707), never a package
    // install: setup installs only the groups above.
    for token in tokens.iter().filter(|t| t.as_str() != "pam") {
        assert!(
            !words.contains(&token.as_str()),
            "setup.sh names the package '{token}' of check_build_deps.sh"
        );
    }
    for token in tokens
        .iter()
        .filter(|t| t.contains('-') || t.chars().any(|c| c.is_ascii_digit()))
    {
        assert!(
            !code.contains(token.as_str()),
            "setup.sh duplicates the package name '{token}' of check_build_deps.sh"
        );
    }
}

/// SET3: setup.sh never names a PAM tool or stack path (its `pam` phase delegates every edit to
/// `scripts/pam_activate.sh`, GitHub #707, ADR 2026-12-18), never touches the network lock,
/// never runs a Tailscale command other than the read-only `tailscale version` (`serve` / `funnel` steps are only printed, inside a
/// quoted message), never downloads anything itself and never loosens a mode.
///
/// Contract migration approved by the owner on 2026-10-15 (GitHub #400, part 2 of #362): the
/// user phase may run `install_remote.sh`, write `remote.toml` and the daemon `[preview]`
/// section, so those three words are no longer banned; the Tailscale rule now allows the word
/// only as `tailscale version` or inside a quoted string. The executed-call check
/// (`assert_no_forbidden_calls`) is unchanged.
#[test]
fn test_set_s3_no_pam_tailscale_remote_or_network_lock_action() {
    let code = setup_code();
    for line in code.lines() {
        let line_without_probe = line.replace("command -v tailscale ", "");
        let mut search = 0;
        while let Some(found) = line_without_probe[search..].find("tailscale ") {
            let pos = search + found;
            let before = &line_without_probe[..pos];
            let quoted =
                before.matches('"').count() % 2 == 1 || before.matches('\'').count() % 2 == 1;
            assert!(
                quoted || line_without_probe[pos..].starts_with("tailscale version"),
                "only the read-only `tailscale version` may run; other Tailscale commands may \
                 only be printed inside a quoted message: {line}"
            );
            search = pos + "tailscale ".len();
        }
        for banned in ["$EUID", "${EUID", "$UID", "${UID"] {
            assert!(
                !line.contains(banned),
                "use `id -u`, never {banned}: {line}"
            );
        }
    }
    for forbidden in [
        "pam-auth-update",
        "authselect ",
        "gdm enable",
        "/pam.d",
        "network-lock install",
        "curl ",
        "wget ",
        "chmod 666",
        "chmod 777",
        "chmod a+w",
        "chmod o+w",
        "pkexec ",
        "-Sy",
    ] {
        assert!(
            !code.contains(forbidden),
            "setup.sh must not contain '{forbidden}'"
        );
    }
    assert!(
        code.contains("install_rustup.sh"),
        "the toolchain must come only from the verified scripts/install_rustup.sh"
    );
    assert!(
        code.contains("--release --locked --workspace"),
        "setup.sh must build with cargo build --release --locked --workspace"
    );
}

/// SET4: bounded state file and documented constants.
#[test]
fn test_set_s4_bounded_constants() {
    let text = read_repo(SETUP);
    for constant in [
        "readonly MAX_STATE_BYTES=4096",
        "readonly SETUP_STATE_FORMAT=1",
        "readonly READY_TIMEOUT_S=30",
        "readonly CAMERA_TIMEOUT_S=15",
        "readonly LOGINCTL_TIMEOUT_S=5",
        "readonly MAX_USER_LEN=32",
        "readonly EXIT_REFUSED=4",
    ] {
        assert!(
            text.lines().any(|l| l.trim() == constant),
            "setup.sh must declare `{constant}`"
        );
    }
}

/// SET17: documentation, ADR, matrix and walkthrough.
#[test]
fn test_set_s5_docs_adr_matrix_and_walkthrough() {
    let readme = read_repo("README.md");
    assert!(
        readme.contains("./scripts/setup.sh"),
        "README must lead its install section with ./scripts/setup.sh"
    );
    let setup_pos = readme.find("./scripts/setup.sh").expect("setup in README");
    let manual_pos = readme
        .find("sudo ./scripts/install.sh --build")
        .expect("manual procedure kept in README");
    assert!(
        setup_pos < manual_pos,
        "the one command must come before the manual procedure"
    );
    let pkg = read_repo("Docs/PACKAGING_AND_PROVISIONING.md");
    for needle in [
        "scripts/setup.sh",
        "--dry-run",
        "setup.json",
        "local seat",
        "soos-setup",
    ] {
        assert!(
            pkg.contains(needle),
            "Docs/PACKAGING_AND_PROVISIONING.md must mention {needle}"
        );
    }
    let adr = read_repo("AI/DECISIONS.md");
    assert!(
        adr.contains("One-Command Setup `scripts/setup.sh` and Default-On Installer Profile"),
        "AI/DECISIONS.md must carry the setup ADR"
    );
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    assert!(
        matrix.contains("| SET1 |") && matrix.contains("| SET18 |"),
        "the matrix must carry rows SET1-SET18"
    );
    assert!(
        workspace_root()
            .join("AI/walkthroughs/200_one_command_install.md")
            .is_file(),
        "walkthrough 200 must exist"
    );
}

// ---------------------------------------------------------------------------
// Behavioral harness
// ---------------------------------------------------------------------------

const SAFE_TOOLS: &[&str] = &[
    "bash",
    "env",
    "cat",
    "cp",
    "mv",
    "rm",
    "mkdir",
    "chmod",
    "sed",
    "grep",
    "head",
    "tail",
    "tr",
    "cut",
    "sort",
    "wc",
    "stat",
    "touch",
    "find",
    "mktemp",
    "dirname",
    "basename",
    "cmp",
    "install",
    "timeout",
    "ln",
    "readlink",
    "uname",
    "ls",
    "rmdir",
    "sleep",
    "tee",
    "date",
    "realpath",
    "printf",
    "true",
    "false",
    "od",
    // Harness wiring M3 (spec §12.2): `cksum` joins the base scope of REQUIRED_TOOLS.
    "cksum",
    // The pam phase (GitHub #707): scripts/pam_snapshot.sh hashes the stack, the helper flushes.
    "sha256sum",
    "sync",
    "chown",
];

/// Common prologue of every stub: logs `uid=<0|1000> <name> <args>`. `uid=1000` is a role label
/// ("the normal user"), not the numeric uid: the fake account `alice` has the real uid of the
/// test process (`STUB_UID`), because every file the harness and the stubs create belongs to
/// it and `setup.sh` checks file ownership against the resolved uid (GitHub runners use uid
/// 1001, a developer host often 1000).
const STUB_PROLOGUE: &str = r#"
__uid=1000
[[ "${STUB_AS_ROOT:-0}" == 1 ]] && __uid=0
printf 'uid=%s %s\n' "${__uid}" "$(basename "$0") $*" >> "${STUB_LOG}"
"#;

/// Emulates `env_reset`: only PATH, LC_ALL, the STUB_* variables and the sudo variables
/// reach the command (no HOME of the user, no TMPDIR, no SSH_*, no XDG_SESSION_ID).
const STUB_SUDO: &str = r#"
[[ "${1:-}" == "--" ]] && shift
keep=(PATH="${PATH}" LC_ALL=C HOME="${STUB_ROOT_HOME}" STUB_AS_ROOT=1 SUDO_USER="${STUB_USER:-alice}" SUDO_UID="${STUB_UID}")
while IFS= read -r name; do
    [[ "${name}" == STUB_* && "${name}" != STUB_AS_ROOT ]] && keep+=("${name}=${!name}")
done < <(compgen -e)
exec env -i "${keep[@]}" "$@"
"#;

const STUB_RUNUSER: &str = r#"
[[ "${1:-}" == "-u" ]] || exit 64
shift 2
[[ "${1:-}" == "--" ]] && shift
export STUB_AS_ROOT=0
exec "$@"
"#;

const STUB_ID: &str = r#"
args=()
for a in "$@"; do [[ "$a" == "--" ]] || args+=("$a"); done
root=0
[[ "${STUB_AS_ROOT:-0}" == 1 ]] && root=1
case "${args[*]}" in
    "-u") if (( root )); then echo 0; else echo "${STUB_UID}"; fi ;;
    "-un") if (( root )); then echo root; else echo alice; fi ;;
    "-u alice") echo "${STUB_UID}" ;;
    "-u bob") echo "$((STUB_UID + 1))" ;;
    "-u root") echo 0 ;;
    "-nG alice")
        if [[ -e "${STUB_STATE}/in_group" ]]; then echo "alice wheel soos"; else echo "alice wheel"; fi ;;
    *) exit 1 ;;
esac
"#;

const STUB_GETENT: &str = r#"
case "$*" in
    "group soos") [[ -e "${STUB_STATE}/group_soos" ]] && echo "soos:x:964:alice" || exit 2 ;;
    "passwd alice"|"passwd ${STUB_UID}") echo "alice:x:${STUB_UID}:${STUB_UID}:Alice:${STUB_HOME}:/bin/bash" ;;
    "passwd bob"|"passwd $((STUB_UID + 1))") echo "bob:x:$((STUB_UID + 1)):$((STUB_UID + 1)):Bob:/home/bob:/bin/bash" ;;
    "passwd root"|"passwd 0") echo "root:x:0:0:root:/root:/bin/bash" ;;
    *) exit 2 ;;
esac
"#;

/// Answers per session id: the user's desk session (`STUB_DISPLAY_SESSION`, default `c2`) is
/// described by `STUB_DESK_REMOTE` / `STUB_DESK_SEAT` (default local, `seat0`); any other id
/// (the shell's own session, `self` or `XDG_SESSION_ID`) by `STUB_REMOTE` / `STUB_SEAT`.
/// `STUB_SELF_FAIL=1` makes the own session unknown to logind (the call fails).
/// `STUB_NO_DISPLAY_USER` names an account without a graphical session (`Display=` is empty).
const STUB_LOGINCTL: &str = r#"
[[ "${STUB_LOGINCTL_FAIL:-0}" == 1 ]] && exit 1
desk="${STUB_DISPLAY_SESSION:-c2}"
case "${1:-}" in
    show-user)
        if [[ -n "${STUB_NO_DISPLAY_USER:-}" && "${2:-}" == "${STUB_NO_DISPLAY_USER}" ]]; then
            echo "Display="
        else
            echo "Display=${desk}"
        fi
        exit 0 ;;
    show-session)
        if [[ "${2:-}" == "${desk}" ]]; then
            echo "Remote=${STUB_DESK_REMOTE:-no}"
            echo "Seat=${STUB_DESK_SEAT-seat0}"
            exit 0
        fi
        [[ "${STUB_SELF_FAIL:-0}" == 1 ]] && exit 1
        echo "Remote=${STUB_REMOTE:-no}"
        echo "Seat=${STUB_SEAT-seat0}" ;;
    *) exit 1 ;;
esac
"#;

const STUB_SYSTEMCTL: &str = r#"
case "${1:-}" in
    is-enabled) [[ -e "${STUB_STATE}/unit_enabled" ]] ;;
    is-active) [[ -e "${STUB_STATE}/unit_active" ]] ;;
    stop) rm -f "${STUB_STATE}/unit_active" ;;
    start) [[ "${STUB_START_RC:-0}" == 0 ]] || exit "${STUB_START_RC}"; touch "${STUB_STATE}/unit_active" ;;
    daemon-reload) exit "${STUB_RELOAD_RC:-0}" ;;
    *) exit 0 ;;
esac
"#;

const STUB_PACMAN: &str = r#"
case "${1:-}" in
    -Q)
        shift
        rc=0
        for p in "$@"; do
            if [[ -e "${STUB_STATE}/pkg_${p}" ]]; then echo "${p} 1.0-1"; else echo "error: package '${p}' was not found" >&2; rc=1; fi
        done
        exit "${rc}" ;;
    -S)
        [[ "${STUB_PKG_RC:-0}" == 0 ]] || exit "${STUB_PKG_RC}"
        for p in "$@"; do [[ "$p" == -* ]] || touch "${STUB_STATE}/pkg_${p}"; done ;;
    *) exit 1 ;;
esac
"#;

const STUB_DPKG_QUERY: &str = r#"
p="${!#}"
if [[ -e "${STUB_STATE}/pkg_${p}" ]]; then printf 'installed'; else echo "dpkg-query: no packages found matching ${p}" >&2; exit 1; fi
"#;

const STUB_APT_GET: &str = r#"
[[ "${STUB_PKG_RC:-0}" == 0 ]] || exit "${STUB_PKG_RC}"
for p in "$@"; do [[ "$p" == -* || "$p" == install ]] || touch "${STUB_STATE}/pkg_${p}"; done
"#;

const STUB_RPM: &str = r#"
p="${!#}"
[[ -e "${STUB_STATE}/pkg_${p}" ]]
"#;

const STUB_DNF: &str = r#"
[[ "${STUB_PKG_RC:-0}" == 0 ]] || exit "${STUB_PKG_RC}"
for p in "$@"; do [[ "$p" == -* || "$p" == install ]] || touch "${STUB_STATE}/pkg_${p}"; done
"#;

const STUB_CARGO: &str = r#"
printf 'cargo-env SOOS_BINDIR=%s CARGO_TARGET_DIR=%s PWD=%s HOME=%s USER=%s CARGO_HOME=%s RUSTUP_HOME=%s RUSTFLAGS=%s\n' \
    "${SOOS_BINDIR:-}" "${CARGO_TARGET_DIR:-}" "$(pwd)" "${HOME:-}" "${USER:-}" "${CARGO_HOME:-}" \
    "${RUSTUP_HOME:-}" "${RUSTFLAGS:-}" >> "${STUB_LOG}"
[[ "${STUB_CARGO_RC:-0}" == 0 ]] || exit "${STUB_CARGO_RC}"
out="${CARGO_TARGET_DIR:?}/release"
mkdir -p "${out}"
cp "${STUB_FAKES}/soos-daemon" "${out}/soos-daemon"
cp "${STUB_FAKES}/soos-admin" "${out}/soos-admin"
cp "${STUB_FAKES}/soos-enroll" "${out}/soos-enroll"
printf 'gui\n' > "${out}/soos"
printf 'pam\n' > "${out}/libpam_soos.so"
chmod 0755 "${out}/soos-daemon" "${out}/soos-admin" "${out}/soos-enroll" "${out}/soos"
"#;

const STUB_GPASSWD: &str = r#"
rm -f "${STUB_STATE}/in_group"
"#;

const STUB_LOG_ONLY: &str = "\nexit 0\n";

const STUB_TAILSCALE: &str = r#"
[[ "${1:-}" == version ]] && printf '1.102.4\n  tailscale commit: stub\n'
exit 0
"#;

const FAKE_SOOS_ADMIN: &str = r#"
case "${1:-}" in
    add-user)
        [[ "${STUB_ADDUSER_RC:-0}" == 0 ]] || exit "${STUB_ADDUSER_RC}"
        touch "${STUB_STATE}/in_group" ;;
    absence-lock)
        # GitHub #811: emulates the managed block of `soos-admin absence-lock on|off`.
        [[ "${STUB_ABSENCE_RC:-0}" == 0 ]] || exit "${STUB_ABSENCE_RC}"
        action="${2:-}"
        shift 2
        delay="" cfg=""
        while [[ $# -gt 0 ]]; do
            case "$1" in
                --delay-s) delay="$2"; shift 2 ;;
                --config) cfg="$2"; shift 2 ;;
                *) exit 64 ;;
            esac
        done
        [[ -n "${cfg}" && ( "${action}" == on || "${action}" == off ) ]] || exit 64
        # STUB_DROP_BACKUPS: removes setup's daemon.toml backups, so its restore must fail.
        [[ -n "${STUB_DROP_BACKUPS:-}" ]] && rm -f -- "$(dirname -- "${cfg}")"/.daemon.toml.*
        [[ "${action}" == off && ! -e "${cfg}" ]] && exit 0
        tmp="${cfg}.fake"
        if [[ -e "${cfg}" ]]; then sed '/^# BEGIN fake$/,/^# END fake$/d' "${cfg}" > "${tmp}"; else : > "${tmp}"; fi
        if [[ "${action}" == on ]]; then
            printf '# BEGIN fake\n[presence]\nabsence_lock = "on"\n' >> "${tmp}"
            [[ -n "${delay}" ]] && printf 'absence_lock_delay_s = %s\n' "${delay}" >> "${tmp}"
            printf '# END fake\n' >> "${tmp}"
        fi
        if [[ -e "${cfg}" ]] && cmp -s "${tmp}" "${cfg}"; then rm -f "${tmp}"; else chmod 0644 "${tmp}"; mv -f "${tmp}" "${cfg}"; fi
        echo "absence lock: ${action}" ;;
    sonar)
        # GitHub #819 PR 4: emulates the managed block of `soos-admin sonar on|off`; on needs
        # the absence lock on, like the real command.
        [[ "${STUB_SONAR_RC:-0}" == 0 ]] || exit "${STUB_SONAR_RC}"
        action="${2:-}"
        shift 2
        cfg=""
        while [[ $# -gt 0 ]]; do
            case "$1" in
                --config) cfg="$2"; shift 2 ;;
                *) exit 64 ;;
            esac
        done
        [[ -n "${cfg}" && ( "${action}" == on || "${action}" == off ) ]] || exit 64
        [[ "${action}" == off && ! -e "${cfg}" ]] && exit 0
        if [[ "${action}" == on ]] && ! grep -qx 'absence_lock = "on"' "${cfg}" 2>/dev/null; then
            echo "sonar: the sonar acts only inside the absence lock"; exit 1
        fi
        tmp="${cfg}.fake"
        sed '/^# BEGIN soos-admin presence.sonar$/,/^# END soos-admin presence.sonar$/d' "${cfg}" > "${tmp}"
        if [[ "${action}" == on ]]; then
            printf '# BEGIN soos-admin presence.sonar\nsonar_enabled = true\n# END soos-admin presence.sonar\n' >> "${tmp}"
        fi
        if cmp -s "${tmp}" "${cfg}"; then rm -f "${tmp}"; else chmod 0644 "${tmp}"; mv -f "${tmp}" "${cfg}"; fi
        echo "sonar: ${action}" ;;
    key-unlock)
        # GitHub #817 PR 5: emulates the managed [hwkey] block of `soos-admin key-unlock`.
        mode="${2:-}"
        shift 2
        stick="" cfg=""
        while [[ $# -gt 0 ]]; do
            case "$1" in
                --plain-stick) stick="$2"; shift 2 ;;
                --config) cfg="$2"; shift 2 ;;
                *) exit 64 ;;
            esac
        done
        [[ -n "${cfg}" ]] || exit 64
        [[ -n "${STUB_DROP_BACKUPS:-}" ]] && rm -f -- "$(dirname -- "${cfg}")"/.daemon.toml.*
        [[ "${STUB_KEY_UNLOCK_RC:-0}" == 0 ]] || { echo "key unlock: refused"; exit "${STUB_KEY_UNLOCK_RC}"; }
        case "${mode}" in off|key_only|key_and_face|fallback) ;; *) echo "key unlock: the mode must be one of off, key_only, key_and_face, fallback"; exit 1 ;; esac
        if [[ -z "${stick}" ]]; then
            stick=off
            [[ -e "${cfg}" ]] && grep -qx 'plain_stick = true' "${cfg}" && stick=on
        fi
        [[ "${stick}" == on && "${mode}" != key_and_face ]] && { echo "key unlock: needs key_and_face"; exit 1; }
        tmp="${cfg}.fake"
        if [[ -e "${cfg}" ]]; then sed '/^# BEGIN fake hwkey$/,/^# END fake hwkey$/d' "${cfg}" > "${tmp}"; else : > "${tmp}"; fi
        if [[ "${mode}" != off || "${stick}" == on ]]; then
            printf '# BEGIN fake hwkey\n[hwkey]\n' >> "${tmp}"
            [[ "${mode}" != off ]] && printf 'mode = "%s"\n' "${mode}" >> "${tmp}"
            [[ "${stick}" == on ]] && printf 'plain_stick = true\n' >> "${tmp}"
            printf '# END fake hwkey\n' >> "${tmp}"
        fi
        if [[ -e "${cfg}" ]] && cmp -s "${tmp}" "${cfg}"; then rm -f "${tmp}";
        elif [[ ! -e "${cfg}" && ! -s "${tmp}" ]]; then rm -f "${tmp}";
        else chmod 0644 "${tmp}"; mv -f "${tmp}" "${cfg}"; fi
        fido2=off
        [[ "${mode}" != off ]] && fido2=on
        [[ -n "${STUB_KEY_UNLOCK_NO_STATE:-}" ]] && { echo "key unlock: mode ${mode}"; exit 0; }
        echo "key unlock: mode ${mode}, plain stick ${stick}, lock on removal off (${cfg} updated)"
        echo "drop-ins: fido2=${fido2} stick=${stick}" ;;
    camera) echo "selected: /dev/video0 (stub)"; exit "${STUB_CAMERA_RC:-0}" ;;
    *) exit 0 ;;
esac
"#;

/// The installed daemon: `--check-config` exits `STUB_CHECK_CONFIG_RC` (GitHub #811); with
/// `STUB_DROP_BACKUPS` it first removes setup's `daemon.toml` backups next to the checked file,
/// so the restore of a failed step cannot succeed (GitHub #817 review MINOR).
const FAKE_SOOS_DAEMON: &str = r#"
if [[ "${1:-}" == --check-config ]]; then
    [[ -n "${STUB_DROP_BACKUPS:-}" && -n "${3:-}" ]] && rm -f -- "$(dirname -- "$3")"/.daemon.toml.*
    exit "${STUB_CHECK_CONFIG_RC:-0}"
fi
exit 0
"#;

/// Like the real CLI, enrollment fails with "Camera is busy" while the daemon runs.
const FAKE_SOOS_ENROLL: &str = r#"
if [[ -e "${STUB_STATE}/unit_active" ]]; then
    echo "[ERROR] Camera is busy: another process holds the camera device" >&2
    exit 1
fi
[[ "${STUB_ENROLL_RC:-0}" == 0 ]] || exit "${STUB_ENROLL_RC}"
dir=""
while [[ $# -gt 0 ]]; do
    case "$1" in --biometrics-dir) dir="$2"; shift 2 ;; *) shift ;; esac
done
[[ -n "${dir}" ]] || exit 64
mkdir -p "${dir}"
touch "${dir}/${STUB_UID}.cbor.enc"
"#;

const STUB_INSTALL_SH: &str = r#"
[[ "${STUB_INSTALL_RC:-0}" == 0 || "${STUB_INSTALL_RC}" == 70 ]] || exit "${STUB_INSTALL_RC}"
artifacts="" prefix=/usr sysconfdir=/etc localstatedir=/var pamdir=/usr/lib/security
while [[ $# -gt 0 ]]; do
    case "$1" in
        --artifact-dir) artifacts="$2"; shift 2 ;;
        --prefix) prefix="$2"; shift 2 ;;
        --sysconfdir) sysconfdir="$2"; shift 2 ;;
        --localstatedir) localstatedir="$2"; shift 2 ;;
        --runstatedir) shift 2 ;;
        --pam-dir) pamdir="$2"; shift 2 ;;
        *) shift ;;
    esac
done
repo="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "${prefix}/bin" "${prefix}/libexec/soos" "${pamdir}" "${sysconfdir}/systemd/system" \
    "${localstatedir}/lib/soos/models" "${localstatedir}/lib/soos/biometrics" "${prefix}/share/soos/pam"
cp "${repo}/scripts/provision_master_key.sh" "${prefix}/libexec/soos/provision-master-key"
[[ -e "${localstatedir}/lib/soos/master.key" ]] || printf 'k' > "${localstatedir}/lib/soos/master.key"
cp "${repo}/packaging/pam/arch/system-auth.snippet" "${prefix}/share/soos/pam/system-auth.snippet"
touch "${STUB_STATE}/group_soos"
cp "${artifacts}/soos-daemon" "${prefix}/libexec/soos/soos-daemon"
for b in soos-admin soos-enroll soos; do cp "${artifacts}/${b}" "${prefix}/bin/${b}"; done
ln -sfn soos "${prefix}/bin/soos-gui"
cp "${artifacts}/libpam_soos.so" "${pamdir}/pam_soos.so"
cp "${repo}/packaging/soos-daemon.service" "${sysconfdir}/systemd/system/soos-daemon.service"
cp "${repo}/models/manifest.toml" "${localstatedir}/lib/soos/models/manifest.toml"
touch "${STUB_STATE}/unit_enabled" "${STUB_STATE}/unit_active"
exit "${STUB_INSTALL_RC:-0}"
"#;

const STUB_RUSTUP_SH: &str = r#"
mkdir -p "${HOME}/.cargo/bin"
cp "${STUB_FAKES}/cargo" "${HOME}/.cargo/bin/cargo"
chmod 0755 "${HOME}/.cargo/bin/cargo"
"#;

const STUB_READY_SH: &str = r#"
exit "${STUB_READY_RC:-0}"
"#;

/// The fake `download_models.sh`: `--check-only` exits `STUB_MODELS_RC`, and fails while the
/// checked manifest attests the opt-in eye-state model without its file (or with
/// `STUB_EYE_CHECK_RC`); `--optional-only <id>` (GitHub #881) stands for the download and its
/// SHA-256 check: it writes the fake bundle, or exits `STUB_EYE_DL_RC` with the mismatch error
/// and no file (as the real script discards a file that does not match its pin).
const STUB_MODELS_SH: &str = r#"
manifest="" target="" only=""
args=("$@")
for ((i = 0; i < ${#args[@]}; i++)); do
    case "${args[i]}" in
        --manifest) manifest="${args[i+1]}" ;;
        --target-dir) target="${args[i+1]}" ;;
        --optional-only) only="${args[i+1]}" ;;
    esac
done
eye="face_landmarker.task"
if [[ -n "${only}" ]]; then
    [[ "${only}" == mediapipe_face_landmarker_v2 && -d "${target}" ]] || exit 64
    if [[ " $* " == *" --check-only "* ]]; then
        [[ -f "${target}/${eye}" ]] && grep -qx 'fake bundle' "${target}/${eye}" || exit 1
        exit "${STUB_EYE_CHECK_RC:-0}"
    fi
    if [[ "${STUB_EYE_DL_RC:-0}" != 0 ]]; then
        echo "[ERROR] SECURITY VIOLATION: SHA-256 CHECKSUM MISMATCH! The downloaded file was discarded fail-closed." >&2
        exit "${STUB_EYE_DL_RC}"
    fi
    printf 'fake bundle\n' > "${target}/${eye}"
    chmod 0644 "${target}/${eye}"
    exit 0
fi
[[ " $* " == *" --check-only "* ]] || exit 64
if [[ -n "${manifest}" ]] && grep -qx '\[models.mediapipe_face_landmarker_v2\]' "${manifest}" 2>/dev/null; then
    [[ -f "${target}/${eye}" ]] || exit 1
    exit "${STUB_EYE_CHECK_RC:-${STUB_MODELS_RC:-0}}"
fi
exit "${STUB_MODELS_RC:-0}"
"#;

const ARCH_OS_RELEASE: &str =
    "NAME=\"Arch Linux\"\nPRETTY_NAME=\"Arch Linux\"\nID=arch\nBUILD_ID=rolling\n";

/// Arch packages of the three groups (copied from check_build_deps.sh by the harness at run
/// time, never hard-coded here except the two the tests leave missing).
const MISSING_ARCH_PACKAGES: [&str; 2] = ["clang", "libxi"];

struct Harness {
    dir: PathBuf,
    repo: PathBuf,
    stubs: PathBuf,
    root: PathBuf,
    home: PathBuf,
    state: PathBuf,
    log: PathBuf,
    env: Vec<(String, String)>,
}

/// A regular file with an execute bit (a PATH directory may hold a plain `env` file).
fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Numeric uid of the test process: the fake account `alice` owns everything the harness
/// creates, exactly like the real build user owns its checkout.
fn real_uid() -> String {
    let out = Command::new("id").arg("-u").output().expect("run id -u");
    let uid = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(
        !uid.is_empty() && uid.bytes().all(|b| b.is_ascii_digit()),
        "numeric uid expected: {uid:?}"
    );
    assert_ne!(
        uid, "0",
        "the setup contract runs as a normal user (setup.sh never builds as root)"
    );
    uid
}

fn bash_path() -> PathBuf {
    let path_var = std::env::var_os("PATH").expect("PATH");
    std::env::split_paths(&path_var)
        .map(|d| d.join("bash"))
        .find(|p| is_executable(p))
        .expect("bash on PATH")
}

fn write_exec(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, body).expect("write stub");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod stub");
}

impl Harness {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("soos_setup_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        let repo = dir.join("repo");
        let stubs = dir.join("stubs");
        let tools = dir.join("tools");
        let fakes = dir.join("fakes");
        let root = dir.join("root");
        let home = dir.join("home/alice");
        let state = dir.join("stub_state");
        let log = dir.join("stub.log");
        for d in [&repo, &stubs, &tools, &fakes, &root, &home, &state] {
            fs::create_dir_all(d).expect("mkdir");
        }
        fs::create_dir_all(dir.join("tmp")).expect("tmp");
        fs::write(&log, "").expect("log");

        // Fake checkout: the real setup.sh and check_build_deps.sh, stubs for the rest.
        let real = workspace_root();
        for rel in [
            "scripts/setup.sh",
            "scripts/check_build_deps.sh",
            "scripts/pam_stack_probe.sh",
            "scripts/pam_activate.sh",
            "scripts/pam_snapshot.sh",
            "scripts/provision_master_key.sh",
            "packaging/soos-daemon.service",
            "packaging/hwkey/hwkey-fido2.conf",
            "packaging/hwkey/hwkey-stick.conf",
            "packaging/pam/arch/system-auth.snippet",
            "models/manifest.toml",
            // GitHub #881: the opt-in table setup appends with --eye-model.
            "models/optional_models.toml",
        ] {
            let dst = repo.join(rel);
            fs::create_dir_all(dst.parent().expect("parent")).expect("mkdir");
            if real.join(rel).exists() {
                fs::copy(real.join(rel), &dst).expect("copy repo file");
            }
        }
        let bash = bash_path();
        let shebang = format!("#!{}\n", bash.display());
        // Harness paths are baked into every stub, so a stub still logs when the script runs
        // it under `env -i` (the root build allow-list).
        let uid = real_uid();
        let baked = format!(
            ": \"${{STUB_LOG:={}}}\" \"${{STUB_STATE:={}}}\" \"${{STUB_HOME:={}}}\" \"${{STUB_FAKES:={}}}\" \"${{STUB_UID:={uid}}}\"\nexport STUB_LOG STUB_STATE STUB_HOME STUB_FAKES STUB_UID\n",
            log.display(),
            state.display(),
            home.display(),
            fakes.display()
        );
        let stub = |body: &str| format!("{shebang}{baked}{STUB_PROLOGUE}{body}");
        write_exec(&repo.join("scripts/install.sh"), &stub(STUB_INSTALL_SH));
        write_exec(
            &repo.join("scripts/install_rustup.sh"),
            &stub(STUB_RUSTUP_SH),
        );
        write_exec(
            &repo.join("scripts/wait_daemon_ready.sh"),
            &stub(STUB_READY_SH),
        );
        write_exec(
            &repo.join("scripts/download_models.sh"),
            &stub(STUB_MODELS_SH),
        );

        // Stub commands.
        for (name, body) in [
            ("sudo", STUB_SUDO),
            ("runuser", STUB_RUNUSER),
            ("loginctl", STUB_LOGINCTL),
            ("systemctl", STUB_SYSTEMCTL),
            ("pacman", STUB_PACMAN),
            ("dpkg-query", STUB_DPKG_QUERY),
            ("apt-get", STUB_APT_GET),
            ("rpm", STUB_RPM),
            ("dnf", STUB_DNF),
            ("cargo", STUB_CARGO),
            ("gpasswd", STUB_GPASSWD),
            ("deluser", STUB_GPASSWD),
            ("tailscale", STUB_TAILSCALE),
            ("pam-auth-update", STUB_LOG_ONLY),
            ("authselect", STUB_LOG_ONLY),
            ("usermod", STUB_LOG_ONLY),
            ("curl", STUB_LOG_ONLY),
        ] {
            write_exec(&stubs.join(name), &stub(body));
        }
        // id and getent are queried often: no log line.
        write_exec(&stubs.join("id"), &format!("{shebang}{baked}{STUB_ID}"));
        write_exec(
            &stubs.join("getent"),
            &format!("{shebang}{baked}{STUB_GETENT}"),
        );
        write_exec(&fakes.join("soos-admin"), &stub(FAKE_SOOS_ADMIN));
        write_exec(&fakes.join("soos-daemon"), &stub(FAKE_SOOS_DAEMON));
        write_exec(&fakes.join("soos-enroll"), &stub(FAKE_SOOS_ENROLL));
        write_exec(&fakes.join("cargo"), &stub(STUB_CARGO));

        // Harmless real tools only.
        let path_var = std::env::var_os("PATH").expect("PATH");
        for tool in SAFE_TOOLS {
            if let Some(found) = std::env::split_paths(&path_var)
                .map(|d| d.join(tool))
                .find(|p| is_executable(p))
            {
                std::os::unix::fs::symlink(&found, tools.join(tool)).expect("symlink tool");
            }
        }

        // Fake root: systemd present, GDM display manager, Arch os-release.
        fs::create_dir_all(root.join("run/systemd/system")).expect("systemd dir");
        fs::create_dir_all(root.join("etc/systemd/system")).expect("unit dir");
        std::os::unix::fs::symlink(
            "/usr/lib/systemd/system/gdm.service",
            root.join("etc/systemd/system/display-manager.service"),
        )
        .expect("display-manager link");
        fs::create_dir_all(dir.join("roothome")).expect("root home");
        fs::write(root.join("etc/os-release"), ARCH_OS_RELEASE).expect("os-release");

        let path = format!("{}:{}", stubs.display(), tools.display());
        let env = vec![
            ("PATH".to_string(), path),
            ("HOME".to_string(), home.display().to_string()),
            ("LC_ALL".to_string(), "C".to_string()),
            ("TMPDIR".to_string(), dir.join("tmp").display().to_string()),
            ("STUB_LOG".to_string(), log.display().to_string()),
            ("STUB_STATE".to_string(), state.display().to_string()),
            ("STUB_HOME".to_string(), home.display().to_string()),
            ("STUB_FAKES".to_string(), fakes.display().to_string()),
            ("STUB_UID".to_string(), uid.clone()),
            (
                "STUB_ROOT_HOME".to_string(),
                dir.join("roothome").display().to_string(),
            ),
            (
                "STUB_BIOMETRICS".to_string(),
                root.join("var/lib/soos/biometrics").display().to_string(),
            ),
        ];
        let h = Self {
            dir,
            repo,
            stubs,
            root,
            home,
            state,
            log,
            env,
        };
        h.mark_arch_packages_installed_except(&MISSING_ARCH_PACKAGES);
        h
    }

    fn set_env(&mut self, key: &str, value: &str) {
        self.env.retain(|(k, _)| k != key);
        self.env.push((key.to_string(), value.to_string()));
    }

    fn os_release(&self, content: &str) {
        fs::write(self.root.join("etc/os-release"), content).expect("os-release");
    }

    fn mark_arch_packages_installed_except(&self, missing: &[&str]) {
        for group in ["build", "models", "gui"] {
            for p in print_packages("arch", group) {
                if !missing.contains(&p.as_str()) {
                    fs::write(self.state.join(format!("pkg_{p}")), "").expect("pkg");
                }
            }
        }
    }

    fn fake_root_args(&self) -> Vec<String> {
        vec![
            "--prefix".into(),
            self.root.join("usr").display().to_string(),
            "--sysconfdir".into(),
            self.root.join("etc").display().to_string(),
            "--localstatedir".into(),
            self.root.join("var").display().to_string(),
            "--runstatedir".into(),
            self.root.join("run").display().to_string(),
            "--pam-dir".into(),
            self.root.join("usr/lib/security").display().to_string(),
        ]
    }

    fn run(&self, args: &[&str]) -> Output {
        fs::write(&self.log, "").expect("reset log");
        let mut cmd = Command::new(bash_path());
        cmd.arg(self.repo.join(SETUP))
            .args(self.fake_root_args())
            .args(args)
            .current_dir(&self.dir)
            .env_clear()
            .stdin(Stdio::null());
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        cmd.output().expect("run setup.sh")
    }

    /// An attended run: `script` (util-linux) gives setup.sh a terminal on stdin, as when an
    /// operator types the command; stdout and stderr go to a file, so the output stays plain.
    fn run_attended(&self, args: &[&str]) -> Output {
        fs::write(&self.log, "").expect("reset log");
        let script = ["/usr/bin/script", "/bin/script"]
            .iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
            .expect("script (util-linux) is required for the attended-run tests");
        let out_file = self.dir.join("attended.out");
        let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
        let mut line = vec![
            quote(&bash_path().display().to_string()),
            quote(&self.repo.join(SETUP).display().to_string()),
        ];
        line.extend(self.fake_root_args().iter().map(|a| quote(a)));
        line.extend(args.iter().map(|a| quote(a)));
        let command = format!(
            "{} > {} 2>&1",
            line.join(" "),
            quote(&out_file.display().to_string())
        );
        let mut cmd = Command::new(script);
        cmd.args(["-q", "-e", "-c", &command, "/dev/null"])
            .current_dir(&self.dir)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        let status = cmd.status().expect("run setup.sh under script");
        Output {
            status,
            stdout: fs::read(&out_file).unwrap_or_default(),
            stderr: Vec::new(),
        }
    }

    fn log_lines(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .expect("read log")
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn state_file(&self) -> PathBuf {
        self.root.join("var/lib/soos/state/setup.json")
    }

    /// Whole-tree snapshot (type, mode, content) of the fake root, the fake home, the checkout
    /// and the temporary directory.
    fn snapshot(&self) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        for base in [&self.root, &self.home, &self.repo, &self.dir.join("tmp")] {
            snapshot_into(base, base, &mut map);
        }
        map
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn snapshot_into(base: &Path, dir: &Path, map: &mut BTreeMap<String, String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).expect("metadata");
        let key = format!("{}:{}", base.display(), path.display());
        let mode = meta.permissions().mode() & 0o7777;
        if meta.file_type().is_symlink() {
            map.insert(
                key,
                format!("link {:?}", fs::read_link(&path).expect("link")),
            );
        } else if meta.is_dir() {
            map.insert(key, format!("dir {mode:o}"));
            snapshot_into(base, &path, map);
        } else {
            let content = fs::read(&path).expect("read");
            map.insert(key, format!("file {mode:o} {content:?}"));
        }
    }
}

fn print_packages(distro: &str, group: &str) -> Vec<String> {
    let out = Command::new("bash")
        .arg(workspace_root().join("scripts/check_build_deps.sh"))
        .args(["--distro", distro, "--print-packages", group])
        .output()
        .expect("run check_build_deps.sh");
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

/// Index of the first log line containing every needle, or panics with the log.
fn find_line(lines: &[String], needles: &[&str]) -> usize {
    lines
        .iter()
        .position(|l| needles.iter().all(|n| l.contains(n)))
        .unwrap_or_else(|| panic!("no log line with {needles:?} in:\n{}", lines.join("\n")))
}

fn has_line(lines: &[String], needles: &[&str]) -> bool {
    lines.iter().any(|l| needles.iter().all(|n| l.contains(n)))
}

/// Log lines a run that must change nothing may produce (read-only queries).
fn is_read_only_call(line: &str) -> bool {
    let cmd = line.split_whitespace().nth(1).unwrap_or("");
    let arg = line.split_whitespace().nth(2).unwrap_or("");
    match cmd {
        "loginctl" => arg == "show-session" || arg == "show-user",
        "pacman" => arg == "-Q",
        "dpkg-query" | "rpm" => true,
        "systemctl" => arg == "is-enabled" || arg == "is-active",
        "tailscale" => arg == "version",
        "download_models.sh" => line.contains(" --check-only"),
        _ => false,
    }
}

fn assert_no_forbidden_calls(lines: &[String]) {
    for line in lines {
        let mut words = line.split_whitespace().skip(1);
        if words.next() == Some("tailscale") {
            assert_eq!(
                words.next(),
                Some("version"),
                "only `tailscale version`: {line}"
            );
        }
    }
    for forbidden in ["pam-auth-update", "authselect", "curl", "usermod"] {
        assert!(
            !lines
                .iter()
                .any(|l| l.split_whitespace().nth(1) == Some(forbidden)),
            "setup.sh must never run {forbidden}: {lines:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Behavioral contracts
// ---------------------------------------------------------------------------

/// SET5: `--help` exits 0 and documents every option the parser accepts.
#[test]
fn test_set_help_documents_every_parsed_option() {
    let h = Harness::new("help");
    let out = h.run(&["--help"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let help = text(&out);
    let script = read_repo(SETUP);
    let mut options = Vec::new();
    for line in script.lines() {
        let t = line.trim();
        // Case patterns only: `-y|--yes)`, `--dry-run)`, ...
        if !t.ends_with(')') || !t.starts_with('-') || t.contains(' ') {
            continue;
        }
        for opt in t.trim_end_matches(')').split('|') {
            if opt.starts_with("--") {
                options.push(opt.to_string());
            }
        }
    }
    for expected in [
        "--yes",
        "--dry-run",
        "--user",
        "--no-enroll",
        "--presence",
        "--skip-packages",
        "--distro",
        "--prefix",
        "--sysconfdir",
        "--localstatedir",
        "--runstatedir",
        "--pam-dir",
        "--help",
        "--reinstall",
        "--system-phase",
        "--artifact-dir",
        "--local-seat",
    ] {
        assert!(
            options.iter().any(|o| o == expected),
            "parser must accept {expected}"
        );
    }
    for opt in &options {
        assert!(help.contains(opt.as_str()), "--help must document {opt}");
    }
    for code in ["0 ", "1 ", "2 ", "3 ", "4 ", "40 ", "70 ", "130 ", "143 "] {
        assert!(
            help.contains(&format!("  {code}")),
            "--help must list exit code {code}"
        );
    }
    assert!(h.log_lines().is_empty(), "--help must run nothing");
}

/// SET6: invalid arguments exit 2 before anything runs.
#[test]
fn test_set_invalid_arguments_exit_2_without_change() {
    let h = Harness::new("badargs");
    let before = h.snapshot();
    for args in [
        vec!["--bogus"],
        vec!["--user"],
        vec!["--presence", "maybe"],
        vec!["--user", "Bad;Name"],
        vec!["--user", "root"],
        vec!["--user", "a234567890123456789012345678901234"],
        vec!["--distro", "gentoo"],
        vec!["--prefix", "relative/path"],
        vec!["--system-phase", "--user", "alice"],
        vec!["--local-seat", "yes"],
        vec!["--artifact-dir", "/tmp"],
    ] {
        let mut full = args.clone();
        full.push("--yes");
        let out = h.run(&full);
        assert_eq!(code(&out), 2, "{args:?} must exit 2: {}", text(&out));
        let lines = h.log_lines();
        assert!(
            lines.iter().all(|l| is_read_only_call(l)),
            "{args:?} must change nothing: {lines:?}"
        );
    }
    assert_eq!(before, h.snapshot(), "invalid arguments must write nothing");
}

/// SET7: `--dry-run` prints the detection and the full plan and changes nothing, as a user
/// and as root (no escalation, no build, no package install, no temp file).
#[test]
fn test_set_dry_run_changes_nothing_and_prints_plan() {
    let mut h = Harness::new("dryrun");
    let before = h.snapshot();
    let out = h.run(&["--dry-run"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    for needle in [
        "[DETECT] distribution: Arch Linux (family: arch)",
        "[DETECT] package manager: pacman",
        "[DETECT] init: systemd",
        "[DETECT] session: local seat",
        "[DETECT] display manager: gdm",
        "[DETECT] tailscale: 1.102.4",
        "[DETECT] camera:",
        "[DETECT] user: alice",
        "[PLAN] packages: will run",
        "pacman -S --needed --noconfirm clang libxi",
        "[PLAN] toolchain: already done",
        "[PLAN] build: will run",
        "[PLAN] system: will run",
        "[PLAN] access: will run",
        "[PLAN] presence: already done",
        "[PLAN] verify: will run",
        "[PLAN] enrollment: will run",
        "Dry run",
    ] {
        assert!(
            t.contains(needle),
            "dry-run output must contain {needle}:\n{t}"
        );
    }
    let lines = h.log_lines();
    assert!(
        lines.iter().all(|l| is_read_only_call(l)),
        "dry-run must only query: {lines:?}"
    );
    assert_eq!(before, h.snapshot(), "dry-run must write nothing");

    h.set_env("STUB_AS_ROOT", "1");
    h.set_env("SUDO_USER", "alice");
    let out = h.run(&["--dry-run"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("[DETECT] user: alice"));
    let lines = h.log_lines();
    assert!(
        lines.iter().all(|l| is_read_only_call(l)),
        "dry-run as root must only query: {lines:?}"
    );
    assert_eq!(before, h.snapshot(), "dry-run as root must write nothing");
}

/// SET8: os-release is parsed (never executed) and maps to the package family.
#[test]
fn test_set_detection_parses_os_release_without_sourcing() {
    let h = Harness::new("osrel");
    let pwned = h.dir.join("pwned");
    h.os_release(&format!(
        "PRETTY_NAME=\"$(touch {p})Evil\"\nID=arch\ntouch {p}\nID_LIKE=`touch {p}`\n",
        p = pwned.display()
    ));
    let out = h.run(&["--dry-run"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(!pwned.exists(), "os-release content must never be executed");
    assert!(text(&out).contains("(family: arch)"));

    for (content, manager) in [
        (
            "PRETTY_NAME=\"Ubuntu 24.04 LTS\"\nID=ubuntu\nID_LIKE=debian\n",
            "apt-get",
        ),
        (
            "PRETTY_NAME=\"Rocky Linux 9\"\nID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n",
            "dnf",
        ),
        (
            "PRETTY_NAME=\"EndeavourOS\"\nID=endeavouros\nID_LIKE=arch\n",
            "pacman",
        ),
    ] {
        h.os_release(content);
        let out = h.run(&["--dry-run"]);
        assert_eq!(code(&out), 0, "{}", text(&out));
        assert!(
            text(&out).contains(&format!("[DETECT] package manager: {manager}")),
            "{content} must map to {manager}:\n{}",
            text(&out)
        );
    }
}

/// SET8: an unsupported distribution or a host without systemd is refused before any change.
#[test]
fn test_set_unsupported_host_refused_before_change() {
    let h = Harness::new("unsupported");
    h.os_release("PRETTY_NAME=\"Gentoo\"\nID=gentoo\n");
    let before = h.snapshot();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("--distro"), "must hint --distro");
    assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    assert_eq!(before, h.snapshot());

    h.os_release(ARCH_OS_RELEASE);
    fs::remove_dir_all(h.root.join("run/systemd")).expect("rm systemd");
    let before = h.snapshot();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("systemd"));
    assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    assert_eq!(before, h.snapshot());
}

/// SET9: without a TTY, `--yes` is required; as root, an invoking user is required; a normal
/// user needs sudo or doas. All refused with exit 2 before any change.
#[test]
fn test_set_preconditions_refused_before_change() {
    let mut h = Harness::new("precond");
    let before = h.snapshot();
    let out = h.run(&[]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("--yes"));
    assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));

    h.set_env("STUB_AS_ROOT", "1");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 2, "root without invoking user: {}", text(&out));
    assert!(text(&out).contains("--user"));
    assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));

    h.set_env("STUB_AS_ROOT", "0");
    fs::remove_file(h.stubs.join("sudo")).expect("rm sudo stub");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 2, "no sudo/doas: {}", text(&out));
    assert!(text(&out).contains("sudo"));
    assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    assert_eq!(before, h.snapshot());
}

/// SET10: a full run as the session owner installs the face profile in order: missing packages
/// only, build as the user (never root), one escalation, install.sh --start, add-user, verify
/// gate, camera report, local-seat enrollment, state file; nothing touches PAM or Tailscale.
#[test]
fn test_set_full_run_as_user_installs_face_profile() {
    let h = Harness::new("full");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    assert_no_forbidden_calls(&lines);

    let pkg = find_line(&lines, &["uid=0 pacman -S"]);
    let pkg_line = &lines[pkg];
    let installed: Vec<&str> = pkg_line
        .split_whitespace()
        .skip(2)
        .filter(|t| !t.starts_with('-'))
        .collect();
    assert_eq!(installed, MISSING_ARCH_PACKAGES, "only missing packages");
    assert!(pkg_line.contains("--needed") && pkg_line.contains("--noconfirm"));

    let build = find_line(
        &lines,
        &["uid=1000 cargo build --release --locked --workspace"],
    );
    assert!(
        !has_line(&lines, &["uid=0 cargo"]),
        "the build must never run as root"
    );
    let env_line = &lines[find_line(&lines, &["cargo-env"])];
    let usr = h.root.join("usr");
    assert!(
        env_line.contains(&format!("SOOS_BINDIR={}/bin", usr.display())),
        "{env_line}"
    );
    assert!(
        env_line.contains(&format!(
            "CARGO_TARGET_DIR={}",
            h.repo.join("target").display()
        )),
        "{env_line}"
    );

    let escalate = find_line(&lines, &["uid=1000 sudo", "--system-phase"]);
    assert_eq!(
        lines.iter().filter(|l| l.contains("uid=1000 sudo")).count(),
        2,
        "exactly two escalations (packages, system phase): {lines:?}"
    );
    let install = find_line(&lines, &["uid=0 install.sh", "--start"]);
    assert!(lines[install].contains(&format!(
        "--artifact-dir {}",
        h.repo.join("target/release").display()
    )));
    let add_user = find_line(&lines, &["uid=0 soos-admin add-user alice"]);
    let ready = find_line(&lines, &["uid=0 wait_daemon_ready.sh", "--timeout 30"]);
    let camera = find_line(&lines, &["uid=0 soos-admin camera list"]);
    let stop = find_line(&lines, &["uid=0 systemctl stop soos-daemon.service"]);
    let enroll = find_line(&lines, &["uid=0 soos-enroll", "enroll --username alice"]);
    let bio = h.root.join("var/lib/soos/biometrics");
    assert!(
        lines[enroll].contains(&format!("--biometrics-dir {}", bio.display()))
            && lines[enroll].contains("--key-file")
            && lines[enroll].contains("--models-dir"),
        "enrollment paths derive from --localstatedir: {}",
        lines[enroll]
    );
    let start = find_line(&lines, &["uid=0 systemctl start soos-daemon.service"]);
    let ready_again = lines
        .iter()
        .rposition(|l| l.contains("uid=0 wait_daemon_ready.sh"))
        .expect("readiness after enrollment");
    assert!(pkg < build && build < escalate && escalate < install);
    assert!(install < add_user && add_user < ready && ready < camera && camera < stop);
    assert!(stop < enroll && enroll < start && start < ready_again);
    assert!(
        lines[install].contains("--distro arch"),
        "{}",
        lines[install]
    );
    assert!(
        lines[escalate].contains("--local-seat yes"),
        "seat verdict passed as an argument: {}",
        lines[escalate]
    );
    assert!(
        h.state.join("unit_active").exists(),
        "the daemon runs again after enrollment"
    );

    let state = h.state_file();
    let meta = fs::symlink_metadata(&state).expect("state file written");
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    let dir_mode = fs::metadata(state.parent().unwrap())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(dir_mode & 0o777, 0o700);
    let content = fs::read_to_string(&state).unwrap();
    assert_eq!(
        content,
        "{\n  \"format\": 1,\n  \"tool\": \"soos-setup\",\n  \"profile\": \"face\",\n  \"user\": \"alice\",\n  \"group_added_by_setup\": true,\n  \"presence_flag_created_by_setup\": false,\n  \"presence\": \"on\",\n  \"enrolled\": true\n}\n"
    );
    let t = text(&out);
    assert!(t.contains("log out and back in"), "re-login notice:\n{t}");
    assert!(t.contains("/etc/soos/disabled"), "rescue command:\n{t}");
    assert!(
        t.contains("uninstall.sh --keep-data"),
        "uninstall command:\n{t}"
    );
}

/// SET11: a second run with the same flags changes nothing and reports every phase done.
#[test]
fn test_set_second_run_is_idempotent() {
    let h = Harness::new("idem");
    let first = h.run(&["--yes"]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    let before = h.snapshot();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    for absent in [
        &["pacman -S"][..],
        &["install.sh"],
        &["add-user"],
        &["soos-enroll"],
        &["gpasswd"],
    ] {
        assert!(
            !has_line(&lines, absent),
            "second run must not run {absent:?}: {lines:?}"
        );
    }
    let t = text(&out);
    for phase in [
        "packages",
        "toolchain",
        "system",
        "access",
        "presence",
        "enrollment",
    ] {
        assert!(
            t.contains(&format!("[PLAN] {phase}: already done")),
            "{phase} must be already done:\n{t}"
        );
    }
    assert_eq!(before, h.snapshot(), "second run must change nothing");

    let dry = h.run(&["--dry-run"]);
    assert_eq!(code(&dry), 0);
    assert!(text(&dry).contains("[PLAN] system: already done"));
}

/// SET12: started as root through sudo, setup builds as the invoking user (runuser), never as
/// root, and runs the system phase inline without another escalation.
#[test]
fn test_set_full_run_as_root_builds_as_invoking_user() {
    let mut h = Harness::new("asroot");
    h.set_env("STUB_AS_ROOT", "1");
    h.set_env("SUDO_USER", "alice");
    // Root's toolchain environment must not reach the user build (env -i allow-list).
    h.set_env("CARGO_HOME", "/root/.cargo");
    h.set_env("RUSTUP_HOME", "/root/.rustup");
    h.set_env("RUSTFLAGS", "-Cinjected-by-root");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    find_line(&lines, &["uid=0 runuser -u alice"]);
    find_line(
        &lines,
        &["uid=1000 cargo build --release --locked --workspace"],
    );
    assert!(!has_line(&lines, &["uid=0 cargo"]));
    let env_line = &lines[find_line(&lines, &["cargo-env"])];
    assert!(
        env_line.contains(" CARGO_HOME= RUSTUP_HOME= RUSTFLAGS=")
            && env_line.ends_with("RUSTFLAGS="),
        "root's toolchain variables must not leak into the user build: {env_line}"
    );
    assert!(
        env_line.contains(&format!("HOME={} USER=alice", h.home.display())),
        "the build runs with the build user's HOME and USER: {env_line}"
    );
    assert!(!has_line(&lines, &["sudo"]), "no escalation as root");
    find_line(&lines, &["uid=0 install.sh", "--start"]);
    find_line(&lines, &["uid=0 soos-enroll", "enroll --username alice"]);
}

/// SET13: enrollment only from a local seat; otherwise skipped with the exact command.
#[test]
fn test_set_remote_session_skips_enrollment_with_command() {
    for (key, value) in [
        ("STUB_REMOTE", "yes"),
        ("STUB_SEAT", ""),
        ("STUB_LOGINCTL_FAIL", "1"),
        // Set for the user half only: the sudo stub resets the environment, so only the
        // `--local-seat no` argument can carry the verdict to the root half.
        ("SSH_CONNECTION", "192.0.2.1 50000 192.0.2.2 22"),
    ] {
        let mut h = Harness::new(&format!("remote_{}", key.to_lowercase()));
        h.set_env(key, value);
        let out = h.run(&["--yes"]);
        assert_eq!(code(&out), 0, "{key}={value}: {}", text(&out));
        let t = text(&out);
        assert!(
            t.contains("[DETECT] session: remote or no local seat"),
            "{key}: {t}"
        );
        assert!(
            t.contains("sudo soos-enroll enroll --username alice"),
            "{key}: exact command must be printed:\n{t}"
        );
        assert!(
            !has_line(&h.log_lines(), &["soos-enroll"]),
            "{key}: enrollment must not run"
        );
        let state = fs::read_to_string(h.state_file()).expect("state");
        assert!(state.contains("\"enrolled\": false"));
    }

    let h = Harness::new("noenroll");
    let out = h.run(&["--yes", "--no-enroll"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("sudo soos-enroll enroll --username alice"));
    assert!(!has_line(&h.log_lines(), &["soos-enroll"]));
}

/// GitHub #620 (SETA-02): setup never captures the face of whoever sits at this PC for
/// another account unless `--enroll-other-user` asks for it; the skip names the option and
/// prints the exact command.
#[test]
fn test_seta02_enrollment_of_another_account_needs_the_explicit_option() {
    let h = Harness::new("otheruser");
    let out = h.run(&["--yes", "--user", "bob"]);
    let t = text(&out);
    assert!(
        t.contains("[SKIP] enrollment: bob is not the user of this session"),
        "the skip names the account:\n{t}"
    );
    assert!(
        t.contains("--enroll-other-user"),
        "the option is named:\n{t}"
    );
    assert!(
        t.contains("sudo soos-enroll enroll --username bob"),
        "the exact command is printed:\n{t}"
    );
    assert!(
        !has_line(&h.log_lines(), &["soos-enroll", "enroll"]),
        "no capture for another account without the option"
    );

    let out = h.run(&["--dry-run", "--user", "bob"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        text(&out).contains("[PLAN] enrollment: skipped (bob is not the user of this session"),
        "the plan says it too:\n{}",
        text(&out)
    );

    let out = h.run(&["--yes", "--user", "bob", "--enroll-other-user"]);
    let t = text(&out);
    find_line(
        &h.log_lines(),
        &["uid=0 soos-enroll", "enroll --username bob"],
    );
    assert!(
        t.contains("bob must be in front of the camera"),
        "the run names who must face the camera:\n{t}"
    );
}

/// GitHub #620 (SETA-02): the session user enrolling their own account needs no option, in
/// the user half and in a root start through sudo.
#[test]
fn test_seta02_own_account_enrolls_without_the_option() {
    let h = Harness::new("ownuser");
    let out = h.run(&["--yes", "--user", "alice"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    find_line(
        &h.log_lines(),
        &["uid=0 soos-enroll", "enroll --username alice"],
    );

    let mut h = Harness::new("ownuser_root");
    h.set_env("STUB_AS_ROOT", "1");
    h.set_env("SUDO_USER", "alice");
    let out = h.run(&["--yes", "--user", "bob"]);
    assert!(
        text(&out).contains("[SKIP] enrollment: bob is not the user of this session"),
        "a root start compares with the invoking user:\n{}",
        text(&out)
    );
    assert!(!has_line(&h.log_lines(), &["soos-enroll", "enroll"]));
}

/// SET14: a missing toolchain is installed only through the verified install_rustup.sh, as
/// the user, and the build then uses ~/.cargo/bin/cargo.
#[test]
fn test_set_missing_toolchain_uses_verified_rustup() {
    let h = Harness::new("rustup");
    fs::remove_file(h.stubs.join("cargo")).expect("rm cargo stub");
    let dry = h.run(&["--dry-run"]);
    assert!(text(&dry).contains("[PLAN] toolchain: will run"));
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    let rustup = find_line(&lines, &["uid=1000 install_rustup.sh"]);
    let build = find_line(&lines, &["uid=1000 cargo build"]);
    assert!(rustup < build);
    assert!(h.home.join(".cargo/bin/cargo").is_file());
}

/// SET15: failures before the commit point: a build failure exits 40 with nothing installed;
/// an install.sh failure exits 1 and stops before access; exit 70 is kept, nothing rolled back.
#[test]
fn test_set_build_and_install_failures_stop_cleanly() {
    let mut h = Harness::new("buildfail");
    h.set_env("STUB_CARGO_RC", "101");
    let root_before = {
        let mut m = BTreeMap::new();
        snapshot_into(&h.root, &h.root, &mut m);
        m
    };
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 40, "{}", text(&out));
    let lines = h.log_lines();
    assert!(!has_line(&lines, &["--system-phase"]));
    assert!(!has_line(&lines, &["install.sh"]));
    let mut root_after = BTreeMap::new();
    snapshot_into(&h.root, &h.root, &mut root_after);
    assert_eq!(
        root_before, root_after,
        "nothing installed after a build failure"
    );

    let mut h = Harness::new("installfail");
    h.set_env("STUB_INSTALL_RC", "60");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert!(text(&out).contains("install.sh"));
    let lines = h.log_lines();
    for absent in ["add-user", "soos-enroll", "wait_daemon_ready", "gpasswd"] {
        assert!(
            !has_line(&lines, &[absent]),
            "{absent} after install failure"
        );
    }
    assert!(!h.state_file().exists());

    let mut h = Harness::new("notready");
    h.set_env("STUB_INSTALL_RC", "70");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 70, "{}", text(&out));
    let lines = h.log_lines();
    assert!(!has_line(&lines, &["soos-enroll"]));
    assert!(!has_line(&lines, &["gpasswd"]));
    assert!(
        h.root.join("usr/bin/soos-admin").exists(),
        "a committed install is kept"
    );
}

/// SET16: a runtime failure after access rolls back setup's own changes of this run.
#[test]
fn test_set_runtime_failure_rolls_back_setup_changes() {
    let h = Harness::new("rollback");
    // /etc/soos is a regular file: the presence flag cannot be written.
    fs::write(h.root.join("etc/soos"), "not a directory").expect("blocker");
    let out = h.run(&["--yes", "--presence", "off"]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    let lines = h.log_lines();
    let add = find_line(&lines, &["uid=0 soos-admin add-user alice"]);
    let undo = find_line(&lines, &["uid=0 gpasswd -d alice soos"]);
    assert!(add < undo);
    assert!(!has_line(&lines, &["soos-enroll"]));
    assert!(!h.state_file().exists(), "no state after a rollback");
    let t = text(&out);
    assert!(t.contains("rolled back"), "{t}");
    assert!(t.contains("uninstall.sh --keep-data"), "{t}");
}

/// SET16: an enrollment failure keeps the install (exit 3, retry command), a verify gate
/// failure exits 70 without enrollment, a missing camera skips enrollment (exit 0).
#[test]
fn test_set_late_failures_keep_the_install() {
    let mut h = Harness::new("enrollfail");
    h.set_env("STUB_ENROLL_RC", "1");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 3, "{}", text(&out));
    let lines = h.log_lines();
    let stop = find_line(&lines, &["uid=0 systemctl stop soos-daemon.service"]);
    let start = find_line(&lines, &["uid=0 systemctl start soos-daemon.service"]);
    assert!(
        stop < start,
        "the daemon is restarted after a failed enrollment"
    );
    assert!(h.state.join("unit_active").exists());
    assert!(text(&out).contains("sudo soos-enroll enroll --username alice"));
    assert!(!has_line(&h.log_lines(), &["gpasswd"]));
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert!(
        state.contains("\"enrolled\": false") && state.contains("\"group_added_by_setup\": true")
    );

    let mut h = Harness::new("verifyfail");
    h.set_env("STUB_READY_RC", "1");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 70, "{}", text(&out));
    let lines = h.log_lines();
    assert!(!has_line(&lines, &["soos-enroll"]));
    assert!(!has_line(&lines, &["gpasswd"]));
    assert!(h.state_file().exists());

    let mut h = Harness::new("nocamera");
    h.set_env("STUB_CAMERA_RC", "1");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("no camera"));
    assert!(!has_line(&h.log_lines(), &["soos-enroll"]));
}

/// SET44 (GitHub #707 third slice): `--only-phase enrollment` retries a failed enrollment alone.
/// It runs the daemon check and the enrollment only (no package, toolchain, build, install,
/// access, lock-screen or companion step), escalates once, keeps every value of the state file
/// but `enrolled`, is idempotent, refuses an unknown phase or an option of another phase, needs
/// an installed soos, and exits 70 without enrolling when the daemon is not ready.
#[test]
fn test_set44_only_phase_enrollment_retries_enrollment_alone() {
    let mut h = Harness::new("onlyphase");
    h.set_env("STUB_ENROLL_RC", "1");
    let first = h.run(&["--yes"]);
    assert_eq!(code(&first), 3, "{}", text(&first));
    let state_before = fs::read_to_string(h.state_file()).expect("state after exit 3");
    assert!(
        state_before.contains("\"enrolled\": false"),
        "{state_before}"
    );
    h.set_env("STUB_ENROLL_RC", "0");
    let out = h.run(&["--yes", "--only-phase", "enrollment"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    assert_no_forbidden_calls(&lines);
    for absent in [
        &["pacman -S"][..],
        &["cargo"],
        &["install_rustup.sh"],
        &["install.sh"],
        &["add-user"],
        &["gpasswd"],
        &["gnome-extensions"],
        &["install_remote.sh"],
    ] {
        assert!(
            !has_line(&lines, absent),
            "the enrollment-only run must not run {absent:?}: {lines:?}"
        );
    }
    let escalate = find_line(
        &lines,
        &["uid=1000 sudo", "--system-phase", "--only-phase enrollment"],
    );
    assert_eq!(
        lines.iter().filter(|l| l.contains("uid=1000 sudo")).count(),
        1,
        "exactly one escalation: {lines:?}"
    );
    let ready = find_line(&lines, &["uid=0 wait_daemon_ready.sh"]);
    let stop = find_line(&lines, &["uid=0 systemctl stop soos-daemon.service"]);
    let enroll = find_line(&lines, &["uid=0 soos-enroll", "enroll --username alice"]);
    let start = find_line(&lines, &["uid=0 systemctl start soos-daemon.service"]);
    assert!(escalate < ready && ready < stop && stop < enroll && enroll < start);
    assert!(
        h.state.join("unit_active").exists(),
        "the daemon runs again"
    );
    let t = text(&out);
    assert!(t.contains("[DONE] enrollment: alice enrolled"), "{t}");
    assert!(
        t.contains("[PLAN] other phases: not run (--only-phase enrollment)"),
        "{t}"
    );
    for phase in ["packages", "build", "system", "access", "companion"] {
        assert!(
            !t.contains(&format!("[DONE] {phase}")) && !t.contains(&format!("[FAIL] {phase}")),
            "{phase} must not run:\n{t}"
        );
    }
    // The whole state file is compared: `enrolled` changes; the keys recomputed from the live
    // system (presence, lock widget, PAM stack) are stable in the harness.
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert_eq!(
        state,
        state_before.replace("\"enrolled\": false", "\"enrolled\": true"),
        "only `enrolled` changes"
    );
    assert!(state.contains("\"group_added_by_setup\": true"), "{state}");
    assert!(
        !lines.iter().any(|l| l.contains("--artifact-dir")),
        "the enrollment-only root half takes no --artifact-dir: {lines:?}"
    );

    // Idempotent: a template exists, so nothing is captured again and nothing changes.
    let before = h.snapshot();
    let again = h.run(&["--yes", "--only-phase", "enrollment"]);
    assert_eq!(code(&again), 0, "{}", text(&again));
    assert!(text(&again).contains("[DONE] enrollment: already done"));
    assert!(!has_line(&h.log_lines(), &["soos-enroll"]));
    assert_eq!(
        before,
        h.snapshot(),
        "a second enrollment-only run changes nothing"
    );

    // Allow-list and incompatible options: exit 2, read-only calls only, nothing written.
    for args in [
        vec!["--only-phase", "build"],
        vec!["--only-phase", "Enrollment"],
        vec!["--only-phase", "enrollment;id"],
        vec!["--only-phase"],
        vec!["--only-phase", "enrollment", "--no-enroll"],
        vec!["--only-phase", "enrollment", "--reinstall"],
        vec!["--only-phase", "enrollment", "--skip-packages"],
        vec!["--only-phase", "enrollment", "--presence", "off"],
        vec!["--only-phase", "enrollment", "--lock-widget", "on"],
        vec!["--only-phase", "enrollment", "--no-remote"],
        vec!["--only-phase", "enrollment", "--funnel", "on"],
        vec![
            "--only-phase",
            "enrollment",
            "--rp-id",
            "pc.tail1234.ts.net",
        ],
    ] {
        let mut full = args.clone();
        full.push("--yes");
        let out = h.run(&full);
        assert_eq!(code(&out), 2, "{args:?} must exit 2: {}", text(&out));
        let lines = h.log_lines();
        assert!(
            lines.iter().all(|l| is_read_only_call(l)),
            "{args:?} must change nothing: {lines:?}"
        );
    }
    assert_eq!(before, h.snapshot(), "refused runs write nothing");
    let help = text(&h.run(&["--help"]));
    assert!(help.contains("--only-phase <PHASE>"), "{help}");

    // Not installed yet: refused before any change.
    let h = Harness::new("onlyphase_fresh");
    let before = h.snapshot();
    let out = h.run(&["--yes", "--only-phase", "enrollment"]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("run setup without --only-phase first"));
    assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    assert_eq!(before, h.snapshot());

    // A cargo target directory with a `..` component (resolved by the full run after its build)
    // never reaches the enrollment-only run, which builds nothing and passes no --artifact-dir.
    let mut h = Harness::new("onlyphase_dotdot");
    h.set_env("CARGO_TARGET_DIR", "../repo/target");
    h.set_env("STUB_ENROLL_RC", "1");
    let first = h.run(&["--yes"]);
    assert_eq!(code(&first), 3, "{}", text(&first));
    h.set_env("STUB_ENROLL_RC", "0");
    let out = h.run(&["--yes", "--only-phase", "enrollment"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("[DONE] enrollment: alice enrolled"));
    assert!(!h.log_lines().iter().any(|l| l.contains("--artifact-dir")));

    // Daemon not ready: exit 70, no enrollment attempted.
    let mut h = Harness::new("onlyphase_notready");
    h.set_env("STUB_ENROLL_RC", "1");
    assert_eq!(code(&h.run(&["--yes"])), 3);
    h.set_env("STUB_ENROLL_RC", "0");
    h.set_env("STUB_READY_RC", "1");
    let out = h.run(&["--yes", "--only-phase", "enrollment"]);
    assert_eq!(code(&out), 70, "{}", text(&out));
    assert!(!has_line(&h.log_lines(), &["soos-enroll"]));
}

/// SET47 (GitHub #707.8, spec `AI/architect_spec_setup_phase_model.md`; second PR
/// `AI/architect_spec_setup_root_phase_retry.md` section 1; `pam` added by GitHub #707, ADR
/// 2026-12-18 "Setup Activates the Distribution PAM Profile by Default"): the `--only-phase`
/// allow-list is exactly `enrollment|companion|lockscreen|access|presence|lock-widget|pam`,
/// documented by
/// `--help`; packages, toolchain, build, system, verify, state, push sender and camera view stay
/// refused; the user phases have no root half (`--system-phase --only-phase
/// companion|lockscreen` exits 2); the full-run escalation is unchanged.
#[test]
fn test_set47_only_phase_allow_list_is_enumerated() {
    let script = read_repo(SETUP);
    let block = script
        .split("        --only-phase)\n")
        .nth(1)
        .and_then(|s| s.split("            shift 2\n").next())
        .expect("the --only-phase case block");
    let labels: Vec<&str> = block
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') && l.contains(") "))
        .map(|l| l.split(')').next().unwrap_or(""))
        .collect();
    assert_eq!(
        labels,
        [
            "enrollment|companion|lockscreen|access|presence|lock-widget|pam",
            "*"
        ],
        "the allow-list is one enumerated case label: {block}"
    );
    assert!(
        script.contains(
            "SYSTEM_ARGS=(--system-phase --yes --user \"${TARGET_USER}\" --artifact-dir \"${ARTIFACT_DIR}\""
        ),
        "the full-run escalation keeps its arguments"
    );

    let mut h = Harness::new("onlyphase_list");
    let help = text(&h.run(&["--help"]));
    let option = help
        .split("--only-phase <PHASE>")
        .nth(1)
        .and_then(|s| s.split("  --distro").next())
        .expect("--only-phase help paragraph");
    for phase in [
        "enrollment",
        "companion",
        "lockscreen",
        "access",
        "presence",
        "lock-widget",
        "pam",
    ] {
        assert!(option.contains(phase), "--help documents {phase}: {option}");
    }
    let before = h.snapshot();
    for phase in [
        "packages",
        "toolchain",
        "build",
        "system",
        "verify",
        "state",
        "push-sender",
        "camera-view",
        "lockwidget",
        "Access",
    ] {
        let out = h.run(&["--yes", "--only-phase", phase]);
        assert_eq!(code(&out), 2, "{phase} must stay refused: {}", text(&out));
        assert!(
            text(&out).contains(
                "--only-phase takes enrollment, companion, lockscreen, access, presence, lock-widget or pam"
            ),
            "{}",
            text(&out)
        );
        assert!(h.log_lines().is_empty(), "{phase}: nothing runs");
    }
    h.set_env("STUB_AS_ROOT", "1");
    for phase in ["companion", "lockscreen"] {
        let out = h.run(&[
            "--system-phase",
            "--yes",
            "--user",
            "alice",
            "--local-seat",
            "yes",
            "--only-phase",
            phase,
        ]);
        assert_eq!(code(&out), 2, "{phase}: {}", text(&out));
        assert!(h.log_lines().is_empty(), "{phase}: nothing runs");
    }
    assert_eq!(before, h.snapshot(), "refused runs write nothing");
}

// ---------------------------------------------------------------------------
// SET48–SET51: the root flag phases run alone (GitHub #707.8 second PR, spec
// `AI/architect_spec_setup_root_phase_retry.md`, ADR 2026-12-12 "Setup Root Flag Phases Retried
// Alone With a Phase-Scoped Journal").
// ---------------------------------------------------------------------------

/// The log lines a root-flag-only run must never produce: no other phase runs.
fn assert_only_the_root_flag_phase(lines: &[String], phase: &str) {
    assert_no_forbidden_calls(lines);
    for absent in [
        &["pacman -S"][..],
        &["cargo"],
        &["install_rustup.sh"],
        &["install.sh"],
        &["soos-enroll"],
        &["wait_daemon_ready.sh"],
        &["systemctl stop"],
        &["systemctl start"],
        &["systemctl restart"],
        &["systemctl enable"],
        &["gnome-extensions"],
        &["install_remote.sh"],
        &["--artifact-dir"],
    ] {
        assert!(
            !has_line(lines, absent),
            "--only-phase {phase} must not run {absent:?}: {lines:?}"
        );
    }
    let escalations: Vec<&String> = lines
        .iter()
        .filter(|l| l.contains("uid=1000 sudo"))
        .collect();
    assert_eq!(escalations.len(), 1, "exactly one escalation: {lines:?}");
    assert!(
        escalations[0].contains("--system-phase")
            && escalations[0].contains(&format!("--only-phase {phase}")),
        "{escalations:?}"
    );
}

/// Replaces `chmod` (first on `PATH`) by a wrapper that fails for one file name and runs the
/// real tool otherwise: a phase then fails after it created its file, so its own journal
/// entries are rolled back.
fn fail_chmod_of(h: &Harness, file_name: &str) {
    let real = h.dir.join("tools/chmod");
    assert!(is_executable(&real), "chmod in the harness tools");
    write_exec(
        &h.stubs.join("chmod"),
        &format!(
            "#!{}\nfor a in \"$@\"; do case \"$a\" in */{file_name}) exit 1 ;; esac; done\nexec {} \"$@\"\n",
            bash_path().display(),
            real.display()
        ),
    );
}

/// SET48: after a full run that failed in the access phase (`soos-admin add-user` refused, exit
/// 1, nothing kept of setup's own changes), `--only-phase access` adds the user to the soos group
/// alone: one escalation, no other phase, the state file records the group; a second run is
/// `already done` and changes nothing; a root start runs it without escalation; the full run
/// afterwards (what the wizard chains) finishes the setup.
#[test]
fn test_set48_only_phase_access_retries_access_alone() {
    let mut h = Harness::new("onlyaccess");
    h.set_env("STUB_ADDUSER_RC", "1");
    let first = h.run(&["--yes"]);
    assert_eq!(code(&first), 1, "{}", text(&first));
    assert!(text(&first).contains("[FAIL] access"), "{}", text(&first));
    assert!(!h.state.join("in_group").exists());
    assert!(!h.state_file().exists(), "no state after a rollback");

    h.set_env("STUB_ADDUSER_RC", "0");
    let out = h.run(&["--yes", "--only-phase", "access"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    assert_only_the_root_flag_phase(&lines, "access");
    let escalate = find_line(&lines, &["uid=1000 sudo", "--only-phase access"]);
    let add = find_line(&lines, &["uid=0 soos-admin add-user alice"]);
    assert!(escalate < add);
    assert!(h.state.join("in_group").exists());
    let t = text(&out);
    assert!(
        t.contains("[PLAN] other phases: not run (--only-phase access)"),
        "{t}"
    );
    assert!(t.contains("[PLAN] access: will run"), "{t}");
    assert!(
        t.contains("[DONE] access: alice added to the soos group"),
        "{t}"
    );
    for phase in [
        "system",
        "presence",
        "lock widget",
        "verify",
        "enrollment",
        "companion",
    ] {
        assert!(
            !t.contains(&format!("[DONE] {phase}")) && !t.contains(&format!("[FAIL] {phase}")),
            "{phase} must not run:\n{t}"
        );
    }
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert!(state.contains("\"group_added_by_setup\": true"), "{state}");
    assert!(state.contains("\"enrolled\": false"), "{state}");

    // Idempotent.
    let before = h.snapshot();
    let again = h.run(&["--yes", "--only-phase", "access"]);
    assert_eq!(code(&again), 0, "{}", text(&again));
    assert!(text(&again).contains("[DONE] access: already done"));
    assert!(!has_line(&h.log_lines(), &["add-user"]));
    assert_eq!(
        before,
        h.snapshot(),
        "a second access-only run changes nothing"
    );

    // Root start: the root half runs directly, without escalation.
    let mut root = Harness::new("onlyaccess_root");
    root.set_env("STUB_ADDUSER_RC", "1");
    assert_eq!(code(&root.run(&["--yes"])), 1);
    root.set_env("STUB_ADDUSER_RC", "0");
    root.set_env("STUB_AS_ROOT", "1");
    root.set_env("SUDO_USER", "alice");
    let out = root.run(&["--yes", "--only-phase", "access", "--user", "alice"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = root.log_lines();
    assert!(
        !has_line(&lines, &["sudo"]),
        "no escalation as root: {lines:?}"
    );
    assert!(has_line(&lines, &["uid=0 soos-admin add-user alice"]));
    assert!(!has_line(&lines, &["install.sh"]) && !has_line(&lines, &["soos-enroll"]));

    // The full run the wizard chains after the retry finishes the setup.
    let rest = h.run(&["--yes"]);
    assert_eq!(code(&rest), 0, "{}", text(&rest));
    let t = text(&rest);
    assert!(t.contains("[DONE] access: already done"), "{t}");
    assert!(t.contains("[DONE] enrollment: alice enrolled"), "{t}");
}

/// SET49: after a full run that failed in the presence phase (exit 1; its access change rolled
/// back), `--only-phase presence --presence off` creates the flag alone (one escalation, no
/// other phase; the state file records the flag); idempotent; the full run afterwards
/// finishes. A failure of the presence-only run undoes only what that run did (the flag and the
/// `/etc/soos` directory it created) and never the group an earlier run added: the whole tree
/// equals the one before the run.
#[test]
fn test_set49_only_phase_presence_retries_presence_alone() {
    let h = Harness::new("onlypresence");
    let etc_soos = h.root.join("etc/soos");
    fs::write(&etc_soos, "not a directory").expect("blocker");
    let first = h.run(&["--yes", "--presence", "off"]);
    assert_eq!(code(&first), 1, "{}", text(&first));
    assert!(text(&first).contains("[FAIL] presence"), "{}", text(&first));
    fs::remove_file(&etc_soos).expect("remove blocker");

    let out = h.run(&["--yes", "--only-phase", "presence", "--presence", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    assert_only_the_root_flag_phase(&lines, "presence");
    assert!(
        has_line(
            &lines,
            &["uid=1000 sudo", "--only-phase presence", "--presence off"]
        ),
        "{lines:?}"
    );
    for absent in ["add-user", "gpasswd"] {
        assert!(!has_line(&lines, &[absent]), "{absent}: {lines:?}");
    }
    assert!(h.root.join("etc/soos/presence.disable").is_file());
    let t = text(&out);
    assert!(t.contains("[PLAN] presence: will run"), "{t}");
    // The fake root is not /etc: the flag is recorded and reported "not applied" (GitHub #453).
    assert!(
        t.contains("[SKIP] presence: ") && t.contains("presence.disable created"),
        "{t}"
    );
    for other in ["access", "lock widget", "verify", "enrollment"] {
        assert!(
            !t.contains(&format!("[DONE] {other}")) && !t.contains(&format!("[SKIP] {other}")),
            "{other} must not run:\n{t}"
        );
    }
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert!(state.contains("\"presence\": \"off\""), "{state}");
    assert!(
        state.contains("\"presence_flag_created_by_setup\": true"),
        "{state}"
    );

    let before = h.snapshot();
    let again = h.run(&["--yes", "--only-phase", "presence", "--presence", "off"]);
    assert_eq!(code(&again), 0, "{}", text(&again));
    assert!(
        text(&again).contains("[SKIP] presence: off in "),
        "{}",
        text(&again)
    );
    assert_eq!(
        before,
        h.snapshot(),
        "a second presence-only run changes nothing"
    );

    let rest = h.run(&["--yes", "--presence", "off"]);
    assert_eq!(code(&rest), 0, "{}", text(&rest));
    assert!(has_line(
        &h.log_lines(),
        &["uid=0 soos-admin add-user alice"]
    ));

    // Per-phase rollback: an earlier full run added the group; the presence-only run fails after
    // it created /etc/soos and the flag.
    let h = Harness::new("onlypresence_rollback");
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    assert!(h.state.join("in_group").exists());
    assert!(
        !h.root.join("etc/soos").exists(),
        "the default run creates no /etc/soos"
    );
    fail_chmod_of(&h, "presence.disable");
    let before = h.snapshot();
    let out = h.run(&["--yes", "--only-phase", "presence", "--presence", "off"]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    let t = text(&out);
    assert!(t.contains("[FAIL] presence"), "{t}");
    assert!(
        t.contains("Only the presence phase ran (--only-phase presence)"),
        "{t}"
    );
    let lines = h.log_lines();
    assert!(
        !has_line(&lines, &["gpasswd"]),
        "the earlier group is never undone: {lines:?}"
    );
    assert!(h.state.join("in_group").exists());
    assert!(!h.root.join("etc/soos/presence.disable").exists());
    assert!(
        !h.root.join("etc/soos").exists(),
        "the directory this run created is removed"
    );
    assert_eq!(
        before,
        h.snapshot(),
        "only the presence changes of this run are undone"
    );
}

/// SET50: `--only-phase lock-widget --lock-widget off` retries the lock widget alone after a
/// full run that failed there: one escalation, no other phase (no lock-screen step either),
/// the flag created and recorded; idempotent. A failure of the lock-widget-only run undoes only
/// its own changes and never the presence flag of an earlier run.
#[test]
fn test_set50_only_phase_lock_widget_retries_the_lock_widget_alone() {
    let h = Harness::new("onlylw");
    let etc_soos = h.root.join("etc/soos");
    fs::write(&etc_soos, "not a directory").expect("blocker");
    let first = h.run(&["--yes", "--lock-widget", "off"]);
    assert_eq!(code(&first), 1, "{}", text(&first));
    assert!(
        text(&first).contains("[FAIL] lock widget"),
        "{}",
        text(&first)
    );
    fs::remove_file(&etc_soos).expect("remove blocker");

    let out = h.run(&[
        "--yes",
        "--only-phase",
        "lock-widget",
        "--lock-widget",
        "off",
    ]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    assert_only_the_root_flag_phase(&lines, "lock-widget");
    assert!(
        has_line(&lines, &["uid=1000 sudo", "--lock-widget off"]),
        "{lines:?}"
    );
    assert!(!has_line(&lines, &["add-user"]));
    assert!(h.root.join("etc/soos/lockwidget.disable").is_file());
    let t = text(&out);
    assert!(t.contains("[PLAN] lock widget: will run"), "{t}");
    assert!(
        t.contains("[SKIP] lock widget: ") && t.contains("lockwidget.disable created"),
        "{t}"
    );
    assert!(
        !t.contains("[DONE] presence") && !t.contains("[SKIP] presence"),
        "{t}"
    );
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert!(state.contains("\"lock_widget\": \"off\""), "{state}");
    assert!(
        state.contains("\"lock_widget_flag_created_by_setup\": true"),
        "{state}"
    );

    let before = h.snapshot();
    let again = h.run(&[
        "--yes",
        "--only-phase",
        "lock-widget",
        "--lock-widget",
        "off",
    ]);
    assert_eq!(code(&again), 0, "{}", text(&again));
    assert!(
        text(&again).contains("[SKIP] lock widget: off in "),
        "{}",
        text(&again)
    );
    assert_eq!(
        before,
        h.snapshot(),
        "a second lock-widget-only run changes nothing"
    );

    // Per-phase rollback: the presence flag of an earlier full run is kept.
    let h = Harness::new("onlylw_rollback");
    let ok = h.run(&["--yes", "--presence", "off"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    assert!(h.root.join("etc/soos/presence.disable").is_file());
    fail_chmod_of(&h, "lockwidget.disable");
    let before = h.snapshot();
    let out = h.run(&[
        "--yes",
        "--only-phase",
        "lock-widget",
        "--lock-widget",
        "off",
    ]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert!(text(&out).contains("[FAIL] lock widget"), "{}", text(&out));
    assert!(!has_line(&h.log_lines(), &["gpasswd"]));
    assert!(
        h.root.join("etc/soos/presence.disable").is_file(),
        "earlier flag kept"
    );
    assert!(!h.root.join("etc/soos/lockwidget.disable").exists());
    assert_eq!(
        before,
        h.snapshot(),
        "only the lock widget changes of this run are undone"
    );
}

/// SET51: refusals of the root flag phases, before any change: an option of another phase, an
/// internal option, and the preconditions of an installed and verified system (binaries, soos
/// group, models, enabled unit), checked in the user half (exit 2) and again as root in the
/// root half (exit 4). The full run keeps its phases, journal and escalation.
#[test]
fn test_set51_root_flag_phases_refusals_and_preconditions() {
    let mut h = Harness::new("onlyroot_refused");
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    let before = h.snapshot();
    let refused = |h: &Harness, args: &[&str], needle: &str| {
        let out = h.run(args);
        assert_eq!(code(&out), 2, "{args:?} must exit 2: {}", text(&out));
        assert!(
            text(&out).contains(needle),
            "{args:?}: {needle}\n{}",
            text(&out)
        );
        let lines = h.log_lines();
        assert!(
            lines.iter().all(|l| is_read_only_call(l)),
            "{args:?} must change nothing: {lines:?}"
        );
    };
    for (phase, extra) in [
        ("access", &["--presence", "off"][..]),
        ("access", &["--lock-widget", "off"]),
        ("access", &["--enroll-other-user"]),
        ("access", &["--no-enroll"]),
        ("access", &["--reinstall"]),
        ("access", &["--skip-packages"]),
        ("access", &["--no-remote"]),
        ("access", &["--funnel", "on"]),
        ("presence", &["--lock-widget", "on"]),
        ("presence", &["--push", "on"]),
        ("presence", &["--rp-id", "pc.tail1234.ts.net"]),
        ("lock-widget", &["--presence", "off"]),
        ("lock-widget", &["--enroll-other-user"]),
        ("lock-widget", &["--camera-view", "on"]),
    ] {
        let mut args = vec!["--yes", "--only-phase", phase];
        args.extend_from_slice(extra);
        refused(&h, &args, &format!("--only-phase {phase} only takes"));
    }
    assert_eq!(before, h.snapshot(), "refused runs write nothing");

    // Preconditions in the user half.
    let fix = "(the system phase has not finished): run setup without --only-phase first";
    h.set_env("STUB_MODELS_RC", "1");
    refused(
        &h,
        &["--yes", "--only-phase", "presence"],
        "the installed models do not verify",
    );
    h.set_env("STUB_MODELS_RC", "0");
    fs::remove_file(h.state.join("unit_enabled")).unwrap();
    refused(
        &h,
        &["--yes", "--only-phase", "access"],
        "soos-daemon.service is not enabled",
    );
    refused(&h, &["--yes", "--only-phase", "access"], fix);
    fs::write(h.state.join("unit_enabled"), "").unwrap();
    fs::remove_file(h.state.join("group_soos")).unwrap();
    refused(
        &h,
        &["--yes", "--only-phase", "lock-widget"],
        "the soos group does not exist",
    );
    fs::write(h.state.join("group_soos"), "").unwrap();
    let daemon = h.root.join("usr/libexec/soos/soos-daemon");
    fs::rename(&daemon, daemon.with_extension("off")).unwrap();
    refused(
        &h,
        &["--yes", "--only-phase", "access"],
        "soos is not installed yet",
    );
    fs::rename(daemon.with_extension("off"), &daemon).unwrap();
    assert_eq!(before, h.snapshot(), "refused runs write nothing");

    // Preconditions again in the root half, as root (the internal option, exit 4).
    fs::remove_file(h.state.join("unit_enabled")).unwrap();
    h.set_env("STUB_AS_ROOT", "1");
    let root_args = [
        "--system-phase",
        "--yes",
        "--user",
        "alice",
        "--local-seat",
        "yes",
    ];
    let mut args = root_args.to_vec();
    args.extend_from_slice(&["--only-phase", "access"]);
    let out = h.run(&args);
    assert_eq!(code(&out), 4, "{}", text(&out));
    assert!(
        text(&out).contains("soos-daemon.service is not enabled"),
        "{}",
        text(&out)
    );
    assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    // The root half of a phase run alone takes no --artifact-dir.
    let mut args = root_args.to_vec();
    args.extend_from_slice(&["--only-phase", "presence", "--artifact-dir", "/tmp"]);
    let out = h.run(&args);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(h.log_lines().is_empty());
    assert_eq!(before, h.snapshot(), "refused runs write nothing");

    // Not installed at all.
    let fresh = Harness::new("onlyroot_fresh");
    let before = fresh.snapshot();
    for phase in ["access", "presence", "lock-widget"] {
        refused(
            &fresh,
            &["--yes", "--only-phase", phase],
            "run setup without --only-phase first",
        );
    }
    assert_eq!(before, fresh.snapshot());

    // The full run keeps one journal over its root phases, in order, and its escalation.
    let script = read_repo(SETUP);
    let body = script
        .split("\nrun_system_phase() {\n")
        .nth(1)
        .and_then(|s| s.split("\n}\n").next())
        .expect("run_system_phase");
    let order = [
        "    ROLLBACK_ARMED=true\n    phase_access || fail_and_rollback \"access\"\n",
        "    phase_presence || fail_and_rollback \"presence\"\n",
        "    phase_lock_widget || fail_and_rollback \"lock widget\"\n",
        "    phase_push_sender || fail_and_rollback \"push sender\"\n",
    ];
    let mut at = 0;
    for line in order {
        let pos = body[at..].find(line).map(|p| p + at);
        assert!(pos.is_some(), "full-run order kept: {line}\n{body}");
        at = pos.unwrap_or(at);
    }
}

/// SET18: presence auto-unlock stays on by default; `--presence off|on` toggles the flag and is
/// idempotent; an existing flag is never removed without `--presence on`.
#[test]
fn test_set_presence_flag_toggles() {
    let h = Harness::new("presence");
    let flag = h.root.join("etc/soos/presence.disable");
    let out = h.run(&["--yes", "--presence", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let meta = fs::symlink_metadata(&flag).expect("flag created");
    assert!(meta.is_file());
    assert_eq!(meta.permissions().mode() & 0o777, 0o644);
    let state = fs::read_to_string(h.state_file()).unwrap();
    assert!(state.contains("\"presence\": \"off\""));
    assert!(state.contains("\"presence_flag_created_by_setup\": true"));

    let before = h.snapshot();
    let out = h.run(&["--yes", "--presence", "off"]);
    assert_eq!(code(&out), 0);
    assert!(text(&out).contains("[PLAN] presence: already done"));
    assert_eq!(before, h.snapshot());

    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0);
    assert!(
        flag.exists(),
        "an existing flag is kept without --presence on"
    );
    assert!(text(&out).contains("--presence on"));

    let out = h.run(&["--yes", "--presence", "on"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(!flag.exists());
    let state = fs::read_to_string(h.state_file()).unwrap();
    assert!(state.contains("\"presence\": \"on\""));
    assert!(
        state.contains("\"presence_flag_created_by_setup\": true"),
        "sticky record"
    );
}

/// Writes an untrusted `setup.json` (state path, scratch directory).
type StatePrep = fn(&Path, &Path);

/// SET18: an untrusted state file (symlink, oversize, bad grammar, loose mode) is refused
/// before the system install.
#[test]
fn test_set_state_file_untrusted_content_refused() {
    let cases: [(&str, StatePrep); 5] = [
        ("symlink", |state, dir| {
            std::os::unix::fs::symlink(dir.join("elsewhere"), state).unwrap();
        }),
        ("oversize", |state, _| {
            fs::write(state, "x".repeat(4097)).unwrap();
            fs::set_permissions(state, fs::Permissions::from_mode(0o600)).unwrap();
        }),
        ("grammar", |state, _| {
            fs::write(state, "{\n  \"format\": 1,\n  \"user\": \"$(reboot)\"\n}\n").unwrap();
            fs::set_permissions(state, fs::Permissions::from_mode(0o600)).unwrap();
        }),
        ("mode", |state, _| {
            fs::write(state, "{\n  \"format\": 1\n}\n").unwrap();
            fs::set_permissions(state, fs::Permissions::from_mode(0o666)).unwrap();
        }),
        ("otheruser", |state, _| {
            fs::write(state, "{\n  \"format\": 1,\n  \"user\": \"bob\"\n}\n").unwrap();
            fs::set_permissions(state, fs::Permissions::from_mode(0o600)).unwrap();
        }),
    ];
    for (tag, prepare) in cases {
        let h = Harness::new(&format!("state_{tag}"));
        let dir = h.root.join("var/lib/soos/state");
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        prepare(&h.state_file(), &h.dir);
        // Through the user half: the root half refuses before any system change (exit 4).
        let out = h.run(&["--yes"]);
        assert_eq!(code(&out), 4, "{tag}: {}", text(&out));
        assert!(text(&out).contains("setup.json"), "{tag}: {}", text(&out));
        assert!(
            !has_line(&h.log_lines(), &["install.sh"]),
            "{tag}: refused before the system install"
        );
        // Started as root: refused in the preflight, before packages and build (exit 2).
        let mut h = h;
        h.set_env("STUB_AS_ROOT", "1");
        h.set_env("SUDO_USER", "alice");
        let out = h.run(&["--yes"]);
        assert_eq!(code(&out), 2, "{tag} as root: {}", text(&out));
        let lines = h.log_lines();
        assert!(
            lines.iter().all(|l| is_read_only_call(l)),
            "{tag} as root: nothing may change: {lines:?}"
        );
    }
}

/// SET10: a user already in the soos group is not added again and not recorded as added.
#[test]
fn test_set_user_in_group_skips_add_user() {
    let h = Harness::new("ingroup");
    fs::write(h.state.join("in_group"), "").unwrap();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(!has_line(&h.log_lines(), &["add-user"]));
    let state = fs::read_to_string(h.state_file()).unwrap();
    assert!(state.contains("\"group_added_by_setup\": false"));
}

/// SET10: Debian family: apt-get installs only the missing packages, queried with dpkg-query.
#[test]
fn test_set_debian_uses_apt_for_missing_packages() {
    let h = Harness::new("debian");
    h.os_release("PRETTY_NAME=\"Debian GNU/Linux 12\"\nID=debian\n");
    for group in ["build", "models", "gui"] {
        for p in print_packages("debian", group) {
            if p != "libclang-dev" {
                fs::write(h.state.join(format!("pkg_{p}")), "").unwrap();
            }
        }
    }
    let out = h.run(&["--yes", "--no-enroll"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    let line = &lines[find_line(&lines, &["uid=0 apt-get install"])];
    assert!(line.contains("-y") && line.contains("--no-install-recommends"));
    let pkgs: Vec<&str> = line
        .split_whitespace()
        .skip(3)
        .filter(|t| !t.starts_with('-'))
        .collect();
    assert_eq!(pkgs, ["libclang-dev"]);
}

/// SET10: `--skip-packages` installs nothing and prints the command.
#[test]
fn test_set_skip_packages_prints_command_only() {
    let h = Harness::new("skippkg");
    let out = h.run(&["--yes", "--skip-packages", "--no-enroll"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(!has_line(&h.log_lines(), &["pacman -S"]));
    assert!(text(&out).contains("pacman -S --needed --noconfirm clang libxi"));
}

/// SET13 (amended by GitHub #624, owner decision of 2026-12-10): when `loginctl show-session
/// self` fails in the user half (a terminal under the user service manager), the operator's
/// own graphical session decides, but only for an attended run (a terminal on stdin, so
/// soos-enroll asks [y/N]); an unattended run (`--yes` without a terminal) never borrows the
/// desk session and prints the enrollment command; started as root there is no such
/// fallback.
#[test]
fn test_set_seat_falls_back_to_the_display_session_in_the_user_half() {
    let mut h = Harness::new("seatfallback");
    h.set_env("STUB_SELF_FAIL", "1");
    let out = h.run_attended(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        text(&out).contains("[DETECT] session: local seat"),
        "{}",
        text(&out)
    );
    let lines = h.log_lines();
    find_line(&lines, &["uid=1000 loginctl show-user alice"]);
    find_line(&lines, &["uid=0 soos-enroll", "enroll --username alice"]);

    let mut h = Harness::new("seatfallback_unattended");
    h.set_env("STUB_SELF_FAIL", "1");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains("[DETECT] session: remote or no local seat"),
        "{t}"
    );
    assert!(
        t.contains("unattended run"),
        "the detection says why the desk session is not used:\n{t}"
    );
    assert!(
        t.contains("sudo soos-enroll enroll --username alice"),
        "the exact command is printed:\n{t}"
    );
    let lines = h.log_lines();
    assert!(
        !has_line(&lines, &["loginctl show-user"]),
        "no desk-session lookup in an unattended run: {lines:?}"
    );
    assert!(!has_line(&lines, &["soos-enroll"]), "no enrollment");

    let mut h = Harness::new("seatfallback_root");
    h.set_env("STUB_SELF_FAIL", "1");
    h.set_env("STUB_AS_ROOT", "1");
    h.set_env("SUDO_USER", "alice");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("[DETECT] session: remote or no local seat"));
    assert!(!has_line(&h.log_lines(), &["soos-enroll"]));
}

/// SDF1 (GitHub #624, SETAC-01): the user-half fallback reads the operator's own graphical
/// session (`id -un`), never the `--user` target's: with `--enroll-other-user`, a sessionless
/// shell relies only on the operator's own `Display` session (owner decision Q4).
#[test]
fn test_sdf1_fallback_reads_the_operator_session_not_the_target() {
    let mut h = Harness::new("sdf1_operator");
    h.set_env("STUB_SELF_FAIL", "1");
    let out = h.run_attended(&["--yes", "--user", "bob", "--enroll-other-user"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        text(&out).contains("[DETECT] session: local seat"),
        "{}",
        text(&out)
    );
    let lines = h.log_lines();
    find_line(&lines, &["uid=1000 loginctl show-user alice"]);
    assert!(
        !has_line(&lines, &["loginctl show-user bob"]),
        "the target's desk session is never queried: {lines:?}"
    );
    find_line(&lines, &["uid=0 soos-enroll", "enroll --username bob"]);

    // Bob sits at his desk, the operator has no graphical session: not a local seat.
    let mut h = Harness::new("sdf1_target_desk");
    h.set_env("STUB_SELF_FAIL", "1");
    h.set_env("STUB_NO_DISPLAY_USER", "alice");
    let out = h.run_attended(&["--yes", "--user", "bob", "--enroll-other-user"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains("[DETECT] session: remote or no local seat"),
        "{t}"
    );
    assert!(
        t.contains("sudo soos-enroll enroll --username bob"),
        "the exact command is printed:\n{t}"
    );
    let lines = h.log_lines();
    assert!(
        !has_line(&lines, &["loginctl show-user bob"]),
        "the target's desk session is never queried: {lines:?}"
    );
    assert!(!has_line(&lines, &["soos-enroll"]), "no enrollment");
}

/// SDF2 (GitHub #624, owner decision Q2 option 2): an unattended run (`--yes` without a
/// terminal) never borrows a desk session, for its own account or with
/// `--enroll-other-user`; the plan and the run print the enrollment command instead.
#[test]
fn test_sdf2_unattended_run_never_borrows_a_desk_session() {
    for args in [
        &["--yes"][..],
        &["--yes", "--user", "bob", "--enroll-other-user"][..],
    ] {
        let mut h = Harness::new("sdf2_unattended");
        h.set_env("STUB_SELF_FAIL", "1");
        let target = if args.len() > 1 { "bob" } else { "alice" };
        let mut dry: Vec<&str> = vec!["--dry-run"];
        dry.extend_from_slice(&args[1..]);
        let plan = h.run(&dry);
        assert_eq!(code(&plan), 0, "{args:?}: {}", text(&plan));
        assert!(
            text(&plan).contains("[PLAN] enrollment: skipped (remote session or no local seat)"),
            "{args:?}: {}",
            text(&plan)
        );
        let out = h.run(args);
        assert_eq!(code(&out), 0, "{args:?}: {}", text(&out));
        let t = text(&out);
        assert!(
            t.contains(&format!("sudo soos-enroll enroll --username {target}")),
            "{args:?}: the exact command is printed:\n{t}"
        );
        let lines = h.log_lines();
        assert!(
            !has_line(&lines, &["loginctl show-user"]),
            "{args:?}: {lines:?}"
        );
        assert!(
            !has_line(&lines, &["soos-enroll"]),
            "{args:?}: no enrollment"
        );
    }
}

/// SET11: a damaged install is not "already done"; `--reinstall` forces the system phase; a
/// verify failure after a skipped system phase points to `--reinstall`.
#[test]
fn test_set_damaged_install_and_reinstall() {
    let mut h = Harness::new("damaged");
    let first = h.run(&["--yes"]);
    assert_eq!(code(&first), 0, "{}", text(&first));

    let out = h.run(&["--dry-run"]);
    assert!(text(&out).contains("[PLAN] system: already done"));
    h.set_env("STUB_MODELS_RC", "1");
    let out = h.run(&["--dry-run"]);
    assert!(
        text(&out).contains("[PLAN] system: will run"),
        "a failed model check means not installed:\n{}",
        text(&out)
    );
    h.set_env("STUB_MODELS_RC", "0");
    fs::remove_file(h.root.join("var/lib/soos/master.key")).unwrap();
    let out = h.run(&["--dry-run"]);
    assert!(text(&out).contains("[PLAN] system: will run"));
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    find_line(&h.log_lines(), &["uid=0 install.sh", "--start"]);

    let out = h.run(&["--yes", "--reinstall"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    find_line(&h.log_lines(), &["uid=0 install.sh", "--start"]);

    h.set_env("STUB_READY_RC", "1");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 70, "{}", text(&out));
    assert!(!has_line(&h.log_lines(), &["install.sh"]));
    assert!(text(&out).contains("--reinstall"), "{}", text(&out));
}

/// KSL25 (GitHub #933): the sealed form of the store key is a key, so a sealed host does not run
/// the system phase again; a staged credential alone is not one.
#[test]
fn test_ksl25_a_sealed_store_key_is_up_to_date() {
    let h = Harness::new("sealedkey");
    let first = h.run(&["--yes"]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    let key = h.root.join("var/lib/soos/master.key");
    let sealed = h.root.join("var/lib/soos/master.key.cred");
    fs::rename(&key, &sealed).unwrap();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        text(&out).contains("[DONE] system: already done"),
        "{}",
        text(&out)
    );
    assert!(!has_line(&h.log_lines(), &["uid=0 install.sh"]));
    fs::rename(&sealed, h.root.join("var/lib/soos/master.key.cred.next")).unwrap();
    let out = h.run(&["--dry-run"]);
    assert!(
        text(&out).contains("[PLAN] system: will run"),
        "{}",
        text(&out)
    );
}

/// SET13 (candid review of #372, finding 1): a shell session that logind positively reports
/// as remote (or seatless) is never replaced by the user's desk session, e.g. an operator
/// over SSH running `su - alice` while Alice is logged in at the desk.
#[test]
fn test_set_remote_own_session_never_borrows_the_desk_session() {
    for (key, value) in [("STUB_REMOTE", "yes"), ("STUB_SEAT", "")] {
        let mut h = Harness::new(&format!("borrow_{}", key.to_lowercase()));
        h.set_env("XDG_SESSION_ID", "c7");
        h.set_env(key, value);
        let out = h.run(&["--yes"]);
        assert_eq!(code(&out), 0, "{key}: {}", text(&out));
        let t = text(&out);
        assert!(
            t.contains("[DETECT] session: remote or no local seat"),
            "{key}: {t}"
        );
        let lines = h.log_lines();
        assert!(
            !has_line(&lines, &["loginctl show-user"]),
            "{key}: no desk-session fallback after a positive answer: {lines:?}"
        );
        assert!(!has_line(&lines, &["soos-enroll"]), "{key}: no enrollment");
        assert!(
            t.contains("sudo soos-enroll enroll --username alice"),
            "{key}: command printed:\n{t}"
        );
    }
}

/// SET13 (candid review of #372, finding 2): the stop marker of the enrollment hand-off is
/// cleared only after `systemctl start` succeeded, so a signal in between still restarts.
#[test]
fn test_set_daemon_stop_marker_cleared_only_after_restart() {
    let text = read_repo(SETUP);
    let start = text.find("phase_enrollment() {").expect("phase_enrollment");
    let body = &text[start..];
    let body = &body[..body.find("\n}\n").expect("end of phase_enrollment")];
    let restart = body
        .find("systemctl start \"${UNIT}\"")
        .expect("restart in phase_enrollment");
    let cleared: Vec<usize> = body
        .match_indices("DAEMON_STOPPED=false")
        .map(|(i, _)| i)
        .collect();
    assert!(!cleared.is_empty(), "the marker must be cleared");
    for pos in cleared {
        assert!(
            pos > restart,
            "DAEMON_STOPPED=false must come after the successful systemctl start"
        );
    }
}

// ---------------------------------------------------------------------------
// Daemon start bounds, Tailscale substitution rule, target-directory owner (GitHub #437,
// part of #362; walkthrough 237; rows SET40-SET43)
// ---------------------------------------------------------------------------

/// Integer value of `<key>=<n>` in the `[Service]` section of the shipped daemon unit.
fn daemon_unit_seconds(key: &str) -> u64 {
    let unit = read_repo("packaging/soos-daemon.service");
    let mut in_service = false;
    let mut found = Vec::new();
    for line in unit.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_service = t == "[Service]";
            continue;
        }
        if let Some(value) = t.strip_prefix(&format!("{key}=")) {
            if in_service {
                found.push(value.parse::<u64>().unwrap_or_else(|e| {
                    panic!("{key}={value} must be a plain number of seconds: {e}")
                }));
            }
        }
    }
    assert_eq!(
        found.len(),
        1,
        "{key}= must be set exactly once in [Service]"
    );
    found[0]
}

/// Integer value of `readonly <name>=<n>` in setup.sh.
fn setup_readonly_seconds(name: &str) -> u64 {
    let prefix = format!("readonly {name}=");
    let values: Vec<u64> = read_repo(SETUP)
        .lines()
        .filter_map(|l| l.trim().strip_prefix(prefix.as_str()).map(str::to_string))
        .map(|v| {
            v.parse::<u64>()
                .unwrap_or_else(|e| panic!("{name}={v} must be a plain number of seconds: {e}"))
        })
        .collect();
    assert_eq!(
        values.len(),
        1,
        "setup.sh must declare `readonly {name}=<seconds>` exactly once"
    );
    values[0]
}

/// SET40: every `systemctl start|restart|stop|try-restart` of `soos-daemon.service` in setup.sh
/// is bounded by `UNIT_START_TIMEOUT_S`, which covers the unit's `TimeoutStartSec` plus a
/// margin of 10 to 60 s; `QUERY_TIMEOUT_S` (10 s) never bounds such a call and stays the
/// bound of the read-only `is-enabled` / `is-active` queries.
#[test]
fn test_set_s6_daemon_unit_calls_bounded_by_unit_start_timeout() {
    let start_timeout = daemon_unit_seconds("TimeoutStartSec");
    let bound = setup_readonly_seconds("UNIT_START_TIMEOUT_S");
    let query = setup_readonly_seconds("QUERY_TIMEOUT_S");
    assert!(
        bound >= start_timeout + 10 && bound <= start_timeout + 60,
        "UNIT_START_TIMEOUT_S={bound} must be TimeoutStartSec={start_timeout} plus a margin \
         of 10 to 60 s"
    );
    assert!(
        query < start_timeout,
        "QUERY_TIMEOUT_S={query} is a read-only query bound, below TimeoutStartSec"
    );
    let code = setup_code();
    let mut bounded = 0;
    for line in code.lines() {
        let t = line.trim();
        for verb in ["start", "restart", "stop", "try-restart"] {
            if !t.contains(&format!("systemctl {verb} \"${{UNIT}}\"")) {
                continue;
            }
            assert!(
                t.contains(&format!(
                    "run_bounded \"${{UNIT_START_TIMEOUT_S}}\" systemctl {verb} \"${{UNIT}}\""
                )),
                "a systemctl {verb} of the daemon unit must be bounded by UNIT_START_TIMEOUT_S: \
                 {line}"
            );
            bounded += 1;
        }
        if t.contains("systemctl") && !t.contains("systemctl --user") {
            for verb in ["start", "restart", "stop", "try-restart"] {
                assert!(
                    !(t.contains("${QUERY_TIMEOUT_S}")
                        && t.contains(&format!("systemctl {verb} "))),
                    "QUERY_TIMEOUT_S must never bound a systemctl {verb} of the daemon: {line}"
                );
            }
        }
        assert!(
            !(t.contains("${UNIT_START_TIMEOUT_S}") && t.contains("systemctl --user")),
            "UNIT_START_TIMEOUT_S is the bound of soos-daemon.service only: {line}"
        );
    }
    assert!(
        bounded >= 6,
        "expected at least 6 bounded start/restart/stop/try-restart calls of the daemon unit, \
         found {bounded}"
    );
    assert!(
        code.contains("run_bounded \"${QUERY_TIMEOUT_S}\" systemctl \"$1\" --quiet \"${UNIT}\""),
        "the read-only unit queries stay bounded by QUERY_TIMEOUT_S"
    );
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ShellCtx {
    /// `"..."`
    Double,
    /// `'...'`
    Single,
    /// `$( ... )`
    Subst,
    /// `` `...` ``
    Backtick,
    /// `( ... )` inside code (subshell, arithmetic, array)
    Paren,
    /// `${ ... }`
    Brace,
    /// Body of an unquoted here-document (expansions active, `"` literal).
    Heredoc,
}

/// Scans `chars` starting in `stack` and returns the Tailscale violations (`line N: tailscale
/// <word>`) with the final context stack. A `tailscale <word>` is a violation when any
/// enclosing context is a command substitution (`$(...)` or backticks) and `<word>` is not
/// `version`: quotes inside or around the substitution do not make it a printed message.
fn scan_shell(
    chars: &[char],
    mut stack: Vec<ShellCtx>,
    first_line: usize,
) -> (Vec<String>, Vec<ShellCtx>) {
    let is_word_char = |c: char| c.is_ascii_alphanumeric() || "_-./".contains(c);
    let mut found = Vec::new();
    let mut pending_heredocs: Vec<(String, bool)> = Vec::new();
    let mut line_no = first_line;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let top = stack.last().copied();
        let next = chars.get(i + 1).copied();
        if c == '\n' {
            line_no += 1;
            i += 1;
            // Here-document bodies start on the line after the one that opened them.
            for (delim, expand) in std::mem::take(&mut pending_heredocs) {
                loop {
                    assert!(
                        i < chars.len(),
                        "unterminated here-document {delim} (line {line_no})"
                    );
                    let start = i;
                    while i < chars.len() && chars[i] != '\n' {
                        i += 1;
                    }
                    let body = &chars[start..i];
                    let body_line = line_no;
                    if i < chars.len() {
                        i += 1;
                    }
                    line_no += 1;
                    let text: String = body.iter().collect();
                    if text.trim_start_matches('\t') == delim {
                        break;
                    }
                    if expand {
                        let (inner, rest) = scan_shell(body, vec![ShellCtx::Heredoc], body_line);
                        assert_eq!(
                            rest,
                            vec![ShellCtx::Heredoc],
                            "here-document line {body_line} must be balanced: {text}"
                        );
                        found.extend(inner);
                    }
                }
            }
            continue;
        }
        let prev = if i == 0 { '\n' } else { chars[i - 1] };
        if c == 't' && !is_word_char(prev) {
            let rest: String = chars[i..chars.len().min(i + 64)].iter().collect();
            if let Some(after) = rest.strip_prefix("tailscale") {
                if after.starts_with([' ', '\t']) {
                    let inside = stack
                        .iter()
                        .any(|s| matches!(s, ShellCtx::Subst | ShellCtx::Backtick));
                    let word: String = after
                        .trim_start()
                        .chars()
                        .take_while(|ch| ch.is_ascii_alphanumeric() || "-_".contains(*ch))
                        .collect();
                    if inside && word != "version" {
                        found.push(format!("line {line_no}: tailscale {word}"));
                    }
                }
            }
        }
        match top {
            Some(ShellCtx::Single) => {
                if c == '\'' {
                    stack.pop();
                }
                i += 1;
                continue;
            }
            Some(ShellCtx::Double | ShellCtx::Heredoc) => {
                match c {
                    '\\' => i += 1,
                    '"' if top == Some(ShellCtx::Double) => {
                        stack.pop();
                    }
                    '$' if next == Some('(') => {
                        stack.push(ShellCtx::Subst);
                        i += 1;
                    }
                    '$' if next == Some('{') => {
                        stack.push(ShellCtx::Brace);
                        i += 1;
                    }
                    '`' => stack.push(ShellCtx::Backtick),
                    _ => {}
                }
                i += 1;
                continue;
            }
            _ => {}
        }
        // Code context: top level, `$( )`, backticks, `( )`, `${ }`.
        if c == '#'
            && top != Some(ShellCtx::Brace)
            && (prev.is_whitespace() || ";|&(".contains(prev))
        {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        match c {
            '\\' => i += 1,
            '\'' => stack.push(ShellCtx::Single),
            '"' => stack.push(ShellCtx::Double),
            '`' => {
                if top == Some(ShellCtx::Backtick) {
                    stack.pop();
                } else {
                    stack.push(ShellCtx::Backtick);
                }
            }
            '$' if next == Some('(') => {
                stack.push(ShellCtx::Subst);
                i += 1;
            }
            '$' if next == Some('{') => {
                stack.push(ShellCtx::Brace);
                i += 1;
            }
            '(' => stack.push(ShellCtx::Paren),
            ')' if matches!(top, Some(ShellCtx::Subst | ShellCtx::Paren)) => {
                stack.pop();
            }
            '}' if top == Some(ShellCtx::Brace) => {
                stack.pop();
            }
            // A here-string `<<<` has no body.
            '<' if next == Some('<') && chars.get(i + 2) == Some(&'<') => i += 2,
            '<' if next == Some('<') => {
                let mut j = i + 2;
                if chars.get(j) == Some(&'-') {
                    j += 1;
                }
                while chars.get(j) == Some(&' ') {
                    j += 1;
                }
                let quoted = matches!(chars.get(j), Some('\'' | '"'));
                let start = if quoted { j + 1 } else { j };
                let mut end = start;
                while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_')
                {
                    end += 1;
                }
                let delim: String = chars[start..end].iter().collect();
                assert!(
                    !delim.is_empty(),
                    "here-document without a delimiter (line {line_no})"
                );
                pending_heredocs.push((delim, !quoted));
                i = if quoted { end + 1 } else { end };
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    assert!(
        pending_heredocs.is_empty(),
        "here-document never started: {pending_heredocs:?}"
    );
    (found, stack)
}

/// Every Tailscale command other than `tailscale version` inside a command substitution of a
/// whole script; panics when the scanner does not end balanced, so a script it cannot follow
/// fails loudly instead of passing.
fn tailscale_in_substitution(script: &str) -> Vec<String> {
    let chars: Vec<char> = script.chars().collect();
    let (found, rest) = scan_shell(&chars, Vec::new(), 1);
    assert!(
        rest.is_empty(),
        "the shell scanner did not end balanced: {rest:?}"
    );
    found
}

/// SET41: a Tailscale command other than the read-only `tailscale version` never runs inside a
/// command substitution, even when the substitution sits in a quoted string (SET3 counts quote
/// characters, so `"$(tailscale serve ...)"` would pass it as a printed message). The scanner
/// itself is checked first on known-good and known-bad snippets.
#[test]
fn test_set_s7_no_tailscale_command_inside_command_substitution() {
    for (snippet, bad) in [
        ("x=\"$(tailscale serve --bg unix:/run/x)\"\n", true),
        ("info \"done: $(tailscale funnel --bg unix:/x)\"\n", true),
        ("x=`tailscale up`\n", true),
        ("x=\"`tailscale status`\"\n", true),
        (
            "x=\"$(printf '%s' \"$(tailscale status --json)\")\"\n",
            true,
        ),
        ("x=\"$(bash -c 'tailscale serve reset')\"\n", true),
        (
            "x=\"$(\n    run_bounded 5 tailscale funnel reset\n)\"\n",
            true,
        ),
        ("cat <<EOF\nnode: $(tailscale status)\nEOF\n", true),
        (
            "out=\"$(run_bounded 10 tailscale version 2>/dev/null)\"\n",
            false,
        ),
        (
            "info \"       tailscale funnel --bg unix:${REMOTE_SOCKET}\"\n",
            false,
        ),
        (
            "plan tailscale \"printed only\" \"no tailscale serve or funnel\"\n",
            false,
        ),
        ("command -v tailscale >/dev/null 2>&1\n", false),
        ("# x=\"$(tailscale serve)\"\n", false),
        ("cat <<'EOF'\nprinted: $(tailscale serve)\nEOF\n", false),
        ("n=${#JOURNAL[@]}; v=${x#tailscale }\n", false),
        ("read -r -a w <<< \"${x}\"\ny=\"$(tailscale ip)\"\n", true),
        ("read -r -a w <<< \"$(tailscale version)\"\n", false),
    ] {
        let found = tailscale_in_substitution(snippet);
        assert_eq!(
            !found.is_empty(),
            bad,
            "scanner verdict for {snippet:?} must be {}: {found:?}",
            if bad { "rejected" } else { "accepted" }
        );
    }
    let found = tailscale_in_substitution(&read_repo(SETUP));
    assert!(
        found.is_empty(),
        "setup.sh runs a Tailscale command other than `tailscale version` inside a command \
         substitution: {found:?}"
    );
}

/// SET42: the cargo target directory holds a file that the resolved build user does not own
/// (the fake account resolves to another uid than the real owner of the harness files, so no
/// root is needed): preflight refuses with exit 2, prints the exact `sudo chown -R` fix and
/// the first foreign entry, never escalates, never builds and changes nothing.
#[test]
fn test_set_target_dir_foreign_owner_refused_before_build() {
    let mut h = Harness::new("foreigntarget");
    let target = h.repo.join("target");
    fs::create_dir_all(target.join("release")).expect("target dir");
    fs::write(target.join("release/stale"), "stale").expect("stale file");
    let other_uid = real_uid().parse::<u64>().expect("numeric uid") + 1;
    h.set_env("STUB_UID", &other_uid.to_string());
    let before = h.snapshot();
    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 2, "{t}");
    assert!(
        t.contains("holds files not owned by the build user 'alice'"),
        "the refusal must name the build user:\n{t}"
    );
    assert!(
        t.contains(&format!("sudo chown -R alice: {}", target.display())),
        "the refusal must print the exact fix:\n{t}"
    );
    assert!(
        t.contains("nothing was changed"),
        "the preflight summary must say nothing changed:\n{t}"
    );
    let lines = h.log_lines();
    for absent in [
        "cargo",
        "sudo",
        "runuser",
        "install.sh",
        "install_rustup.sh",
    ] {
        assert!(
            !lines
                .iter()
                .any(|l| l.split_whitespace().nth(1) == Some(absent)),
            "{absent} must not run after a refused preflight: {lines:?}"
        );
    }
    assert!(
        lines.iter().all(|l| is_read_only_call(l)),
        "a refused preflight only queries: {lines:?}"
    );
    assert!(
        !target.join("release/soos-daemon").exists(),
        "nothing may be built"
    );
    assert_eq!(before, h.snapshot(), "a refused preflight writes nothing");
}

// ---------------------------------------------------------------------------
// Presence flag read path (GitHub #453, part of #362; ADR 2026-10-15 "Setup User Phase" item
// (7); rows PFP1-PFP4)
// ---------------------------------------------------------------------------

/// The one presence kill switch soos-daemon reads (`DEFAULT_KILL_SWITCH_DIR` joined with
/// `PRESENCE_DISABLE_FLAG`), also the file soos-gui reads and toggles.
const PRESENCE_READ_FLAG_PATH: &str = "/etc/soos/presence.disable";

/// Value of `pub const <name>: &str = "<value>";` in a Rust source.
fn str_const(source: &str, name: &str) -> String {
    let needle = format!("pub const {name}: &str = \"");
    let start = source
        .find(&needle)
        .unwrap_or_else(|| panic!("{name} not declared"))
        + needle.len();
    let end = source[start..].find('"').expect("closing quote");
    source[start..start + end].to_string()
}

fn output_lines(out: &Output) -> Vec<String> {
    text(out).lines().map(str::to_string).collect()
}

/// A non-/etc `--sysconfdir` run never reports the presence step as applied: no
/// `[DONE] presence` line, exactly one `[SKIP] presence` line and one `[PLAN] presence` line
/// saying "not applied" with the path the daemon reads and the exact administrator command,
/// the summary repeating it, and no line claiming auto-unlock was turned off or on.
fn assert_presence_not_applied(out: &Output, command: &str) {
    let lines = output_lines(out);
    let t = text(out);
    assert!(
        !lines.iter().any(|l| l.starts_with("[DONE] presence")),
        "a flag the daemon never reads is never reported done:\n{t}"
    );
    for prefix in ["[SKIP] presence: ", "[PLAN] presence: "] {
        let found: Vec<&String> = lines.iter().filter(|l| l.starts_with(prefix)).collect();
        assert_eq!(found.len(), 1, "one `{prefix}` line:\n{t}");
        for needle in ["not applied", PRESENCE_READ_FLAG_PATH, command] {
            assert!(found[0].contains(needle), "missing {needle}: {}", found[0]);
        }
    }
    assert!(
        lines
            .iter()
            .any(|l| l.contains("Presence: ") && l.contains("not applied") && l.contains(command)),
        "the summary prints the manual step:\n{t}"
    );
    for claim in ["auto-unlock turned off", "auto-unlock turned on"] {
        assert!(!t.contains(claim), "no line claims `{claim}`:\n{t}");
    }
}

/// PFP1: the read path is pinned on every side: `setup.sh` names the file soos-daemon reads
/// (its `DEFAULT_KILL_SWITCH_DIR` and `PRESENCE_DISABLE_FLAG`, with no path option in
/// `main.rs`) and soos-gui toggles; the applied/not-applied decision compares the written
/// flag with it; and no other shipped source reads `presence.disable`.
#[test]
fn test_pfp1_presence_read_path_matches_the_daemon() {
    let script = read_repo(SETUP);
    assert!(
        script
            .lines()
            .any(|l| l == format!("readonly PRESENCE_READ_FLAG=\"{PRESENCE_READ_FLAG_PATH}\"")),
        "setup.sh pins the presence read path"
    );
    assert!(
        setup_code().contains("\"${PRESENCE_FLAG}\" != \"${PRESENCE_READ_FLAG}\""),
        "the decision is a comparison with the read path"
    );

    let presence = read_repo("crates/presence-core/src/lib.rs");
    let daemon_path = format!(
        "{}/{}",
        str_const(&presence, "DEFAULT_KILL_SWITCH_DIR"),
        str_const(&presence, "PRESENCE_DISABLE_FLAG")
    );
    assert_eq!(
        daemon_path, PRESENCE_READ_FLAG_PATH,
        "setup.sh and soos-daemon agree"
    );
    let main = read_repo("crates/daemon/src/main.rs");
    assert!(
        main.contains("PresenceSwitch::new(PathBuf::from(DEFAULT_KILL_SWITCH_DIR))"),
        "soos-daemon watches the constant directory, never a configurable one"
    );

    let gui = read_repo("crates/gui-onboarding/src/feature_control.rs");
    let gui_path = format!(
        "{}/{}",
        str_const(&gui, "SOOS_ETC_DIR"),
        str_const(&gui, "PRESENCE_DISABLE_FLAG")
    );
    assert_eq!(
        gui_path, PRESENCE_READ_FLAG_PATH,
        "setup.sh and soos-gui agree"
    );

    // GitHub #758: `soos-admin presence enable|disable` writes the same fixed path.
    let admin = read_repo("crates/admin-cli/src/feature_switch.rs");
    let admin_path = format!(
        "{}/{}",
        str_const(&admin, "SOOS_ETC_DIR"),
        str_const(&admin, "PRESENCE_DISABLE_FLAG")
    );
    assert_eq!(
        admin_path, PRESENCE_READ_FLAG_PATH,
        "setup.sh and soos-admin agree"
    );

    // GitHub #920: the Settings page of the desktop app names the same file.
    let page = read_repo("crates/settings/src/sections/unlocking.rs");
    assert!(
        page.contains(&format!(
            "const ARRIVAL_FLAG_FILE: &str = \"{PRESENCE_READ_FLAG_PATH}\";"
        )),
        "setup.sh and soos-settings agree"
    );

    // Every shipped source naming the flag is a known reader (daemon, GUI) or the installer
    // scripts; a new reader must make setup.sh learn its read path.
    let known = [
        "crates/admin-cli/src/feature_switch.rs",
        "crates/daemon/src/presence/mod.rs",
        "crates/presence-core/src/switch.rs",
        "crates/presence-core/src/lib.rs",
        "crates/presence-core/src/skip_reason.rs",
        "crates/daemon/src/presence/worker.rs",
        "crates/gui-onboarding/src/feature_control.rs",
        "crates/gui-onboarding/src/onboarding.rs",
        "crates/settings/src/sections/unlocking.rs",
        "scripts/setup.sh",
        "scripts/uninstall.sh",
    ];
    let root = workspace_root();
    let mut stack: Vec<PathBuf> = vec![root.join("packaging"), root.join("scripts")];
    for entry in fs::read_dir(root.join("crates")).unwrap().flatten() {
        stack.push(entry.path().join("src"));
    }
    let mut readers = Vec::new();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if fs::read_to_string(&path).is_ok_and(|b| b.contains("presence.disable")) {
                let rel = path.strip_prefix(&root).unwrap().display().to_string();
                readers.push(rel);
            }
        }
    }
    readers.sort();
    for rel in &readers {
        assert!(
            known.contains(&rel.as_str()),
            "{rel} names presence.disable: setup.sh must learn its read path"
        );
    }
    assert!(
        readers
            .iter()
            .any(|r| r == "crates/presence-core/src/lib.rs"),
        "the scan sees the daemon's presence constants (soos-presence-core): {readers:?}"
    );
}

/// PFP2: with a `--sysconfdir` other than `/etc` (the harness's fake root), a dry run,
/// `--presence off` (twice), a plain run, `--presence on` and a plain run never report the
/// presence step as applied and print the exact command for `/etc/soos/presence.disable`.
#[test]
fn test_pfp2_non_etc_sysconfdir_never_reports_the_presence_flag_applied() {
    let h = Harness::new("pfp_elsewhere");
    let touch = format!("sudo touch {PRESENCE_READ_FLAG_PATH}");
    let remove = format!("sudo rm -f {PRESENCE_READ_FLAG_PATH}");

    let out = h.run(&["--dry-run", "--presence", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let plans: Vec<String> = output_lines(&out)
        .into_iter()
        .filter(|l| l.starts_with("[PLAN] presence: "))
        .collect();
    assert_eq!(plans.len(), 1, "{}", text(&out));
    for needle in ["not applied", PRESENCE_READ_FLAG_PATH, touch.as_str()] {
        assert!(plans[0].contains(needle), "missing {needle}: {}", plans[0]);
    }

    for args in [
        &["--yes", "--presence", "off"][..],
        &["--yes", "--presence", "off"][..],
        &["--yes"][..],
    ] {
        let out = h.run(args);
        assert_eq!(code(&out), 0, "{args:?}: {}", text(&out));
        assert_presence_not_applied(&out, &touch);
    }
    for args in [&["--yes", "--presence", "on"][..], &["--yes"][..]] {
        let out = h.run(args);
        assert_eq!(code(&out), 0, "{args:?}: {}", text(&out));
        assert_presence_not_applied(&out, &remove);
    }
}

/// PFP3: when `<sysconfdir>/soos/presence.disable` is the file the daemon reads (the read path
/// pointed at the fake root in the harness copy of the script), `--presence off` and `on` are
/// reported done and never "not applied".
#[test]
fn test_pfp3_read_path_presence_flag_is_reported_done() {
    let h = Harness::new("pfp_applied");
    let flag = h.root.join("etc/soos/presence.disable");
    let path = h.repo.join(SETUP);
    let original = format!("readonly PRESENCE_READ_FLAG=\"{PRESENCE_READ_FLAG_PATH}\"");
    let script = fs::read_to_string(&path).unwrap();
    assert!(script.contains(&original), "read path line present");
    fs::write(
        &path,
        script.replace(
            &original,
            &format!("readonly PRESENCE_READ_FLAG=\"{}\"", flag.display()),
        ),
    )
    .unwrap();

    let out = h.run(&["--yes", "--presence", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains(&format!(
            "[DONE] presence: auto-unlock turned off ({})",
            flag.display()
        )),
        "{t}"
    );
    assert!(!t.contains("not applied: soos-daemon reads"), "{t}");
    assert!(flag.is_file());

    let out = h.run(&["--yes", "--presence", "on"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains("[DONE] presence: auto-unlock turned on ("),
        "{t}"
    );
    assert!(!t.contains("not applied: soos-daemon reads"), "{t}");
    assert!(!flag.exists());
}

/// PFP4: the documentation and the traceability agree with the code: the presence row of
/// `Docs/PACKAGING_AND_PROVISIONING.md` names the read path and "not applied", the ADR records
/// the fix, the matrix carries PFP1-PFP4 and walkthrough 243 exists.
#[test]
fn test_pfp4_documentation_and_traceability() {
    let pkg = read_repo("Docs/PACKAGING_AND_PROVISIONING.md");
    let row = pkg
        .lines()
        .find(|l| l.starts_with("| presence | root |"))
        .expect("presence row");
    for needle in ["not applied", PRESENCE_READ_FLAG_PATH, "GitHub #453"] {
        assert!(row.contains(needle), "presence row: {needle}");
    }
    let adr = read_repo("AI/DECISIONS.md");
    assert!(adr.contains("GitHub #453"), "the ADR records the fix");
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    for row in 1..=4 {
        assert!(
            matrix.contains(&format!("| PFP{row} |")),
            "matrix row PFP{row}"
        );
    }
    assert!(workspace_root()
        .join("AI/walkthroughs/243_presence_flag_path.md")
        .is_file());
}

// ---------------------------------------------------------------------------
// Clean cargo environment for the build that root installs (GitHub #621, SETAB-01; security
// review 2026-11-10 batch 16; spec AI/architect_spec_repo_hygiene.md §(3); rows RH8, RH9)
// ---------------------------------------------------------------------------

/// RH8: a cargo configuration file in the checkout (or any ancestor) would be loaded by the
/// build: the preflight refuses with exit 2 and names it, before any package, toolchain, build
/// or escalation, and changes nothing.
#[test]
fn test_rh8_cargo_config_above_or_in_the_checkout_is_refused_before_build() {
    for (index, name) in ["config.toml", "config"].iter().enumerate() {
        let h = Harness::new(&format!("cargocfg{index}"));
        let config = h.repo.join(".cargo").join(name);
        fs::create_dir_all(config.parent().expect("parent")).expect(".cargo");
        fs::write(&config, "[build]\nrustc-wrapper = \"/bin/false\"\n").expect("config");
        let before = h.snapshot();
        let out = h.run(&["--yes"]);
        let t = text(&out);
        assert_eq!(code(&out), 2, "{t}");
        assert!(
            t.contains(&config.display().to_string()),
            "the refusal must name {}:\n{t}",
            config.display()
        );
        assert!(
            t.contains("nothing was changed"),
            "the preflight summary must say nothing changed:\n{t}"
        );
        let lines = h.log_lines();
        for absent in [
            "cargo",
            "sudo",
            "runuser",
            "install.sh",
            "install_rustup.sh",
        ] {
            assert!(
                !lines
                    .iter()
                    .any(|l| l.split_whitespace().nth(1) == Some(absent)),
                "{absent} must not run after a refused preflight: {lines:?}"
            );
        }
        assert_eq!(before, h.snapshot(), "a refused preflight writes nothing");
    }

    // A configuration in a parent directory of the checkout is refused the same way.
    let h = Harness::new("cargocfgparent");
    let parent = h.dir.join(".cargo/config.toml");
    fs::create_dir_all(parent.parent().expect("parent")).expect(".cargo");
    fs::write(&parent, "[build]\nrustc-wrapper = \"/bin/false\"\n").expect("config");
    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 2, "{t}");
    assert!(t.contains(&parent.display().to_string()), "{t}");
    assert!(
        !has_line(&h.log_lines(), &["cargo build"]),
        "no build after a refusal"
    );

    // The build user's own ~/.cargo configuration is accepted while it is not group- or
    // other-writable, and refused when it is.
    let h = Harness::new("cargocfgown");
    let own = h.home.join(".cargo/config.toml");
    let own_dir = own.parent().expect("parent");
    fs::create_dir_all(own_dir).expect(".cargo");
    fs::set_permissions(own_dir, fs::Permissions::from_mode(0o755)).expect("dir mode");
    fs::write(&own, "[net]\nretry = 3\n").expect("config");
    fs::set_permissions(&own, fs::Permissions::from_mode(0o644)).expect("mode");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "own config accepted: {}", text(&out));
    let h = Harness::new("cargocfgownw");
    let own = h.home.join(".cargo/config.toml");
    let own_dir = own.parent().expect("parent");
    fs::create_dir_all(own_dir).expect(".cargo");
    fs::set_permissions(own_dir, fs::Permissions::from_mode(0o755)).expect("dir mode");
    fs::write(&own, "[net]\nretry = 3\n").expect("config");
    fs::set_permissions(&own, fs::Permissions::from_mode(0o664)).expect("mode");
    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 2, "group-writable own config refused: {t}");
    assert!(t.contains(&own.display().to_string()), "{t}");
    assert!(
        !has_line(&h.log_lines(), &["cargo build"]),
        "no build after a refusal"
    );
}

/// RH9: started as the user, setup still keeps the operator's cargo and rustup variables out
/// of the build (RUSTFLAGS, CARGO_HOME, RUSTUP_HOME, CARGO_BUILD_TARGET), builds with
/// `--locked`, and both flows pin the rustc wrappers empty.
#[test]
fn test_rh9_user_flow_build_gets_a_clean_cargo_environment() {
    let mut h = Harness::new("cleanenv");
    h.set_env("CARGO_HOME", "/elsewhere/.cargo");
    h.set_env("RUSTUP_HOME", "/elsewhere/.rustup");
    h.set_env("RUSTFLAGS", "-Cinjected-by-env");
    h.set_env("CARGO_BUILD_TARGET", "x86_64-unknown-linux-musl");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    find_line(
        &lines,
        &["uid=1000 cargo build --release --locked --workspace"],
    );
    let env_line = &lines[find_line(&lines, &["cargo-env"])];
    assert!(
        env_line.contains(" CARGO_HOME= RUSTUP_HOME= RUSTFLAGS=")
            && env_line.ends_with("RUSTFLAGS="),
        "no inherited cargo or rustup variable may reach the build: {env_line}"
    );

    let src = read_repo(SETUP);
    let start = src.find("as_build_user() {").expect("as_build_user");
    let body = &src[start..start + src[start..].find("\n}\n").expect("end of as_build_user")];
    assert_eq!(
        body.matches("RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER=")
            .count(),
        2,
        "both flows pin the rustc wrappers empty:\n{body}"
    );
    assert!(
        body.contains("CARGO_*|RUST*"),
        "the user flow strips every CARGO_* and RUST* variable:\n{body}"
    );
    let check = src
        .find("\ncheck_cargo_config_ancestors\n")
        .expect("check_cargo_config_ancestors is called");
    let build = src
        .find("cargo build --release --locked --workspace); then")
        .expect("build line");
    assert!(check < build, "the ancestor check runs before the build");
}

// ---------------------------------------------------------------------------
// PAM stack probe (GitHub #623, review finding SETAB-03; matrix SPS1-SPS5)
// ---------------------------------------------------------------------------

const PAM_PROBE: &str = "scripts/pam_stack_probe.sh";

/// The stock Arch `system-auth` with the soos face rule and the notification rule
/// (packaging/pam/arch/system-auth, shortened).
const ARCH_STACK_ACTIVE: &str = "#%PAM-1.0\n\
auth       required                    pam_faillock.so      preauth\n\
auth       [success=4 default=ignore]  pam_soos.so\n\
-auth      [success=3 default=ignore]  pam_systemd_home.so\n\
auth       [success=2 default=bad]     pam_unix.so          try_first_pass nullok\n\
auth       optional                    pam_soos.so event=password-failed timeout_ms=20\n\
auth       [default=die]               pam_faillock.so      authfail\n\
auth       optional                    pam_permit.so\n";

/// The stock stack without soos, a commented-out face rule and a soos path given only as the
/// argument of another module or in another management group.
const ARCH_STACK_INACTIVE: &str = "#%PAM-1.0\n\
auth       required                    pam_faillock.so      preauth\n\
# auth     [success=4 default=ignore]  pam_soos.so\n\
   #auth   sufficient                  pam_soos.so\n\
auth       optional                    pam_exec.so /usr/lib/security/pam_soos.so\n\
account    sufficient                  pam_soos.so\n\
auth       [success=1 default=bad]     pam_unix.so          try_first_pass nullok # pam_soos.so\n\
auth       optional                    pam_permit.so\n";

/// Scratch directory for direct probe runs.
struct ProbeDir {
    dir: PathBuf,
}

impl ProbeDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("soos_pam_probe_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("etc/pam.d")).expect("pam.d");
        fs::create_dir_all(dir.join("etc/authselect")).expect("authselect");
        Self { dir }
    }

    fn etc(&self) -> PathBuf {
        self.dir.join("etc")
    }

    fn write(&self, rel: &str, content: &str) -> PathBuf {
        let path = self.etc().join(rel);
        fs::write(&path, content).expect("write stack file");
        path
    }

    fn probe(&self, family: &str) -> Output {
        probe_with(&[
            "--sysconfdir",
            &self.etc().display().to_string(),
            "--family",
            family,
        ])
    }
}

impl Drop for ProbeDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn probe_with(args: &[&str]) -> Output {
    Command::new(bash_path())
        .arg(workspace_root().join(PAM_PROBE))
        .args(args)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").expect("PATH"))
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .expect("run pam_stack_probe.sh")
}

/// The single stdout line of a successful probe run.
fn probe_verdict(out: &Output) -> String {
    assert_eq!(code(out), 0, "{}", text(out));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert_eq!(stdout.matches('\n').count(), 1, "one line: {stdout:?}");
    stdout.trim_end_matches('\n').to_string()
}

/// The probe's code without comment-only lines.
fn probe_code() -> String {
    read_repo(PAM_PROBE)
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// SPS1: the probe is a strict, read-only parser. It runs no PAM tool, never writes (no
/// redirection into a file, no file-changing command), reads each stack file only through
/// `head -c MAX_STACK_BYTES` (64 KiB), and setup.sh calls it bounded with its own
/// `--sysconfdir` and family, while setup.sh itself still never names a stack path (SET3).
#[test]
fn test_sps1_probe_is_bounded_read_only_and_never_runs_pam_tools() {
    let path = workspace_root().join(PAM_PROBE);
    let mode = fs::metadata(&path)
        .expect("scripts/pam_stack_probe.sh must exist")
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111, "the probe must be executable");
    let text = read_repo(PAM_PROBE);
    assert!(text.starts_with("#!/usr/bin/env bash\n"));
    assert!(text.lines().any(|l| l.trim() == "set -euo pipefail"));
    assert!(text
        .lines()
        .any(|l| l.trim() == "readonly MAX_STACK_BYTES=65536"));
    let code = probe_code();
    // Shell words: a path component such as `${SYSCONFDIR}/authselect/system-auth` stays inside
    // its word, a command name stands alone.
    for word in code.split(|c: char| c.is_whitespace() || ";|&()\"'`".contains(c)) {
        for banned in [
            "eval",
            "source",
            "authselect",
            "pam-auth-update",
            "pamtester",
            "rm",
            "mv",
            "cp",
            "ln",
            "touch",
            "chmod",
            "chown",
            "install",
            "tee",
            "mkdir",
            "truncate",
            "dd",
        ] {
            assert_ne!(word, banned, "the probe must never run `{banned}`");
        }
    }
    assert!(!code.contains("sed -i"), "the probe must never edit a file");
    for line in code.lines() {
        // Single-quoted text (the usage message) is data, not a redirection.
        let unquoted: String = line.split('\'').step_by(2).collect();
        let without_fd_dup = unquoted.replace(">&2", "");
        assert!(
            !without_fd_dup.contains('>'),
            "the probe writes only to stdout and stderr: {line}"
        );
    }
    let reads: Vec<&str> = code.lines().filter(|l| l.contains("head ")).collect();
    assert_eq!(reads.len(), 1, "one bounded read: {reads:?}");
    assert!(
        reads[0].contains("head -c \"${MAX_STACK_BYTES}\" -- \"${file}\""),
        "{}",
        reads[0]
    );
    for read_cmd in ["cat ", "grep ", "awk ", "< \"${file}\"", "<\"${file}\""] {
        assert!(
            !code.contains(read_cmd),
            "every stack read goes through the bounded head: {read_cmd}"
        );
    }

    let setup = setup_code();
    assert!(
        setup.contains("readonly PAM_PROBE_TIMEOUT_S=5"),
        "setup.sh bounds the probe"
    );
    assert!(
        setup.contains(
            "run_bounded \"${PAM_PROBE_TIMEOUT_S}\" bash \"${PAM_PROBE}\" --sysconfdir \"${SYSCONFDIR}\" --family \"${FAMILY}\""
        ),
        "setup.sh runs the probe bounded, with its own --sysconfdir and family"
    );
    assert!(
        !setup.contains("/pam.d"),
        "setup.sh itself never names a PAM stack path (SET3)"
    );
}

/// SPS2: the probe parses like Linux-PAM: only an uncommented `auth` rule whose module is
/// pam_soos.so counts (any control, `-` prefix, upper-case type, a bracketed control split over
/// words or over a continuation line, a full module path); comments (whole-line or trailing),
/// another management group and a pam_soos.so argument of another module never count; a rule
/// with `event=` alone is the notification hook.
#[test]
fn test_sps2_probe_parses_the_family_stack_like_linux_pam() {
    let d = ProbeDir::new("parse");
    let etc = d.etc().display().to_string();

    // No stack file at all.
    assert_eq!(probe_verdict(&d.probe("arch")), "inactive");

    let arch = d.write("pam.d/system-auth", ARCH_STACK_ACTIVE);
    assert_eq!(
        probe_verdict(&d.probe("arch")),
        format!("active\t{}", arch.display())
    );
    // Arch reads system-auth only, Debian common-auth only.
    assert_eq!(probe_verdict(&d.probe("debian")), "inactive");

    d.write("pam.d/system-auth", ARCH_STACK_INACTIVE);
    assert_eq!(probe_verdict(&d.probe("arch")), "inactive");

    let notify = d.write(
        "pam.d/system-auth",
        &format!(
            "{ARCH_STACK_INACTIVE}auth optional pam_soos.so event=password-failed timeout_ms=20\n"
        ),
    );
    assert_eq!(
        probe_verdict(&d.probe("arch")),
        format!("notify-only\t{}", notify.display())
    );

    for rule in [
        "auth sufficient pam_soos.so",
        "-auth [success=4 default=ignore] pam_soos.so",
        "AUTH [default=ignore] /usr/lib/security/pam_soos.so timeout_ms=900",
        "\tauth\t[success=end\tdefault=ignore]\tpam_soos.so",
        "auth [success=4 \\\n    default=ignore] pam_soos.so",
    ] {
        let file = d.write(
            "pam.d/system-auth",
            &format!("{ARCH_STACK_INACTIVE}{rule}\nauth optional pam_permit.so\n"),
        );
        assert_eq!(
            probe_verdict(&d.probe("arch")),
            format!("active\t{}", file.display()),
            "{rule:?}"
        );
    }
    // A last line without a newline still counts.
    let file = d.write("pam.d/system-auth", "auth sufficient pam_soos.so");
    assert_eq!(
        probe_verdict(&d.probe("arch")),
        format!("active\t{}", file.display())
    );
    fs::remove_file(d.etc().join("pam.d/system-auth")).expect("rm");

    // Debian: common-auth as written by pam-auth-update with both soos profiles.
    let common = d.write(
        "pam.d/common-auth",
        "auth\t[success=3 default=ignore]\tpam_soos.so\n\
         auth\t[success=2 default=ignore]\tpam_unix.so nullok\n\
         auth\t[default=ignore]\tpam_soos.so event=password-failed timeout_ms=20\n\
         auth\trequisite\t\t\tpam_deny.so\n\
         auth\trequired\t\t\tpam_permit.so\n",
    );
    assert_eq!(
        probe_verdict(&d.probe("debian")),
        format!("active\t{}", common.display())
    );
    assert_eq!(probe_verdict(&d.probe("arch")), "inactive");

    // Fedora: the authselect-managed files are read too.
    assert_eq!(probe_verdict(&d.probe("fedora")), "inactive");
    let managed = d.write(
        "authselect/password-auth",
        &read_repo("packaging/pam/fedora/soos/password-auth")
            .lines()
            .filter(|l| !l.contains('{'))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    assert_eq!(
        probe_verdict(&d.probe("fedora")),
        format!("active\t{}", managed.display())
    );
    let system = d.write("pam.d/system-auth", ARCH_STACK_ACTIVE);
    assert_eq!(
        probe_verdict(&d.probe("fedora")),
        format!("active\t{}", system.display()),
        "the pam.d file is reported first"
    );

    // Usage errors.
    for args in [
        vec!["--sysconfdir", "etc", "--family", "arch"],
        vec!["--sysconfdir", etc.as_str(), "--family", "suse"],
        vec!["--sysconfdir", etc.as_str()],
        vec!["--family", "arch"],
        vec!["--sysconfdir", etc.as_str(), "--family", "arch", "--extra"],
    ] {
        let out = probe_with(&args);
        assert_eq!(code(&out), 2, "{args:?}: {}", text(&out));
        assert!(out.stdout.is_empty(), "{args:?}");
    }
}

/// SPS3: the probe is bounded and never follows a non-regular file: a rule past the first
/// 64 KiB is not read, a directory or FIFO in place of a stack file is skipped, and a stack
/// file it cannot read gives no verdict (`unreadable`), never "inactive".
#[test]
fn test_sps3_probe_bounds_reads_and_skips_non_regular_files() {
    let d = ProbeDir::new("bounds");
    let padding = format!("# {}\n", "x".repeat(1021)).repeat(64);
    assert_eq!(padding.len(), 65536);
    d.write(
        "pam.d/system-auth",
        &format!("{padding}auth sufficient pam_soos.so\n"),
    );
    assert_eq!(
        probe_verdict(&d.probe("arch")),
        "inactive",
        "only the first 64 KiB are read"
    );
    fs::remove_file(d.etc().join("pam.d/system-auth")).expect("rm");

    fs::create_dir(d.etc().join("pam.d/system-auth")).expect("dir");
    assert_eq!(probe_verdict(&d.probe("arch")), "inactive");
    fs::remove_dir(d.etc().join("pam.d/system-auth")).expect("rmdir");

    let fifo = d.etc().join("pam.d/common-auth");
    let made = Command::new("mkfifo").arg(&fifo).status();
    if made.is_ok_and(|s| s.success()) {
        assert_eq!(
            probe_verdict(&d.probe("debian")),
            "inactive",
            "a FIFO is never opened"
        );
        fs::remove_file(&fifo).expect("rm fifo");
    }

    let locked = d.write("pam.d/system-auth", ARCH_STACK_ACTIVE);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
    // Mode 0o000 does not stop root (CAP_DAC_OVERRIDE): assert only when the file really is
    // unreadable, like setup_user_phase_contract.rs.
    if fs::read(&locked).is_err() {
        assert_eq!(
            probe_verdict(&d.probe("arch")),
            format!("unreadable\t{}", locked.display())
        );
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).expect("chmod");
}

/// The fake root's Arch stack (`<sysconfdir>/pam.d/system-auth`).
fn write_fake_stack(h: &Harness, content: &str) -> PathBuf {
    let dir = h.root.join("etc").join("pam.d");
    fs::create_dir_all(&dir).expect("pam.d");
    let path = dir.join("system-auth");
    fs::write(&path, content).expect("stack");
    path
}

/// SPS4: with pam_soos.so active in the stack of the fake `--sysconfdir`, setup reports it in
/// the detection block, the enrollment plan line (the template takes effect at once), the plan
/// line that replaces "not in this version", the enrollment result and the summary, records
/// `"pam_stack": "active"` in the state file, and never prints "PAM is not activated". The dry run
/// still writes nothing.
#[test]
fn test_sps4_active_stack_is_reported_and_never_called_not_activated() {
    let h = Harness::new("pamactive");
    let stack = write_fake_stack(&h, ARCH_STACK_ACTIVE);
    let shown = stack.display().to_string();

    let before = h.snapshot();
    let out = h.run(&["--dry-run"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert_eq!(before, h.snapshot(), "the dry run writes nothing");
    assert!(
        t.contains(&format!("[DETECT] PAM: active in {shown}")),
        "detection line:\n{t}"
    );
    let lines = output_lines(&out);
    let enroll: Vec<&String> = lines
        .iter()
        .filter(|l| l.starts_with("[PLAN] enrollment: will run"))
        .collect();
    assert_eq!(enroll.len(), 1, "{t}");
    assert!(
        enroll[0].contains("takes effect immediately") && enroll[0].contains(&shown),
        "{}",
        enroll[0]
    );
    assert!(
        t.contains(&format!(
            "[PLAN] PAM: already active - pam_soos.so in {shown}"
        )),
        "{t}"
    );
    assert!(!t.contains("not in this version"), "{t}");
    assert!(!t.contains("PAM is not activated"), "{t}");

    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(!t.contains("PAM is not activated"), "{t}");
    assert!(!t.contains("not in this version"), "{t}");
    let summary = t.find("Summary:").expect("summary");
    assert!(
        t[summary..].contains(&format!("PAM: active in {shown}")),
        "summary line:\n{t}"
    );
    assert!(
        t.contains("[DONE] enrollment: alice enrolled")
            && t.contains(&format!(
                "PAM is active in {shown}: the new template of alice is accepted now"
            )),
        "{t}"
    );
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert_eq!(
        state,
        "{\n  \"format\": 1,\n  \"tool\": \"soos-setup\",\n  \"profile\": \"face\",\n  \"user\": \"alice\",\n  \"group_added_by_setup\": true,\n  \"presence_flag_created_by_setup\": false,\n  \"presence\": \"on\",\n  \"pam_stack\": \"active\",\n  \"enrolled\": true\n}\n"
    );

    // A second run reads its own state file back and changes nothing.
    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains("[DONE] state: already up to date"), "{t}");

    // Once the owner removes the rule, the key goes away and the not-activated wording is back
    // (this stack is not the stock pambase shape, so the pam phase skips it, GitHub #707).
    write_fake_stack(&h, ARCH_STACK_INACTIVE);
    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("PAM is not activated: no pam_soos.so rule in the shared arch stack"),
        "{t}"
    );
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert!(!state.contains("\"pam_stack\""), "{state}");
}

/// SPS5: without a pam_soos.so face rule (no stack, only commented-out or notification rules),
/// setup keeps the current wording everywhere, and a state file with an invalid `pam_stack` value is
/// refused like any other unexpected content.
#[test]
fn test_sps5_inactive_stack_keeps_the_not_activated_wording() {
    let h = Harness::new("pamoff");
    let out = h.run(&["--dry-run"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains("[DETECT] PAM: not activated"), "{t}");
    assert!(
        t.contains("[PLAN] pam: will run - scripts/pam_activate.sh: add the two pam_soos.so rules"),
        "{t}"
    );
    assert!(!t.contains("takes effect immediately"), "{t}");

    let stack = write_fake_stack(
        &h,
        &format!("{ARCH_STACK_INACTIVE}auth optional pam_soos.so event=password-failed\n"),
    );
    let out = h.run(&["--dry-run"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains(&format!(
            "[DETECT] PAM: not activated (only the password-failure notification of soos is in {})",
            stack.display()
        )),
        "{t}"
    );
    assert!(t.contains("[PLAN] pam: will run"), "{t}");

    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let summary = t.find("Summary:").expect("summary");
    assert!(t[summary..].contains("PAM is not activated: "), "{t}");
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert!(!state.contains("\"pam_stack\""), "{state}");

    let tampered = state.replace(
        "  \"enrolled\"",
        "  \"pam_stack\": \"inactive\",\n  \"enrolled\"",
    );
    fs::write(h.state_file(), tampered).expect("tamper");
    let out = h.run(&["--yes"]);
    assert_ne!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("invalid pam_stack"), "{}", text(&out));
}

/// SPS7: continuation and comment handling never under-reports against Linux-PAM 1.5 to 1.7
/// (where it joins more lines than Linux-PAM, see ADR item (4)), and the notification hook
/// follows pam_soos.so exactly: a backslash followed by trailing blanks still continues the line, a
/// backslash at the end of a comment (whole-line or trailing) never does, a blank or
/// comment-only line inside a continuation is skipped, and only `event=password-failed` is the
/// notification hook (any other `event=` value runs as the face rule, so it is `active`).
#[test]
fn test_sps7_probe_continuations_comments_and_event_value_follow_linux_pam() {
    let d = ProbeDir::new("lines");
    for stack in [
        // Backslash followed by trailing blanks.
        "auth [success=4 \\  \t\n    default=ignore] pam_soos.so\n",
        // Backslash at the end of a trailing comment.
        "auth required pam_env.so # see below \\\nauth sufficient pam_soos.so\n",
        // Backslash at the end of a whole-line comment.
        "# disabled for now \\\nauth sufficient pam_soos.so\n",
        // Comment-only line inside a continuation.
        "auth [success=4 \\\n# explanation\n    default=ignore] pam_soos.so\n",
        // Indented comment-only line ending in a backslash inside a continuation.
        "auth [success=4 \\\n   # explanation \\\n    default=ignore] pam_soos.so\n",
        // Blank line inside a continuation.
        "auth [success=4 \\\n\n    default=ignore] pam_soos.so\n",
        // Unknown `event=` values run as the face rule.
        "auth sufficient pam_soos.so event=bogus\n",
        "auth sufficient pam_soos.so event=\n",
        "auth sufficient pam_soos.so event=Password-Failed\n",
    ] {
        let file = d.write(
            "pam.d/system-auth",
            &format!("{ARCH_STACK_INACTIVE}{stack}auth optional pam_permit.so\n"),
        );
        assert_eq!(
            probe_verdict(&d.probe("arch")),
            format!("active\t{}", file.display()),
            "{stack:?}"
        );
    }
    for stack in [
        "auth optional pam_soos.so event=password-failed\n",
        "auth optional pam_soos.so timeout_ms=20 \\  \n    event=password-failed\n",
    ] {
        let file = d.write(
            "pam.d/system-auth",
            &format!("{ARCH_STACK_INACTIVE}{stack}"),
        );
        assert_eq!(
            probe_verdict(&d.probe("arch")),
            format!("notify-only\t{}", file.display()),
            "{stack:?}"
        );
    }
    // A comment line still never carries a rule, even inside a continuation.
    d.write(
        "pam.d/system-auth",
        &format!(
            "{ARCH_STACK_INACTIVE}auth optional pam_permit.so \\\n# auth sufficient pam_soos.so\n"
        ),
    );
    assert_eq!(probe_verdict(&d.probe("arch")), "inactive");
}

/// SPS8: when the probe gives no answer (`unchecked`), the summary says the stack was not
/// checked, with the same caution as `unknown`, never "PAM is not activated by this version".
#[test]
fn test_sps8_unchecked_probe_has_its_own_summary_wording() {
    let h = Harness::new("pamunchecked");
    fs::remove_file(h.repo.join(PAM_PROBE)).expect("remove the probe copy");
    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[DETECT] PAM: not checked (scripts/pam_stack_probe.sh did not answer)"),
        "{t}"
    );
    let summary = t.find("Summary:").expect("summary");
    assert!(
        t[summary..].contains(
            "PAM: not checked (scripts/pam_stack_probe.sh did not answer): if the stack calls pam_soos.so, an enrolled face is accepted now by every service that includes it."
        ),
        "summary line:\n{t}"
    );
    assert!(!t[summary..].contains("PAM is not activated"), "{t}");
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    for id in ["SPS7", "SPS8"] {
        assert!(
            matrix.contains(&format!("| {id} |")),
            "matrix row {id} missing"
        );
    }
}

/// The managed rule `soos-admin gdm enable` puts into `pam.d/gdm-password`
/// (`crates/admin-cli/src/gdm.rs` `GDM_PAM_LINE`).
const GDM_STACK_ACTIVE: &str = "#%PAM-1.0\n\
auth     requisite  pam_nologin.so\n\
auth  [success=done default=ignore]  pam_soos.so timeout_ms=2500\n\
auth     include    system-local-login\n";

/// SPS9: the probe also reads `pam.d/gdm-password`, the service file `soos-admin gdm enable`
/// edits, for every family. A face rule there with none in the shared stack is `gdm-active`;
/// a face rule in the shared stack is still reported first; a commented-out or notification
/// rule in the GDM file is never `gdm-active`.
#[test]
fn test_sps9_probe_reports_a_gdm_only_face_rule() {
    let d = ProbeDir::new("gdm");
    let gdm = d.write("pam.d/gdm-password", GDM_STACK_ACTIVE);
    for family in ["arch", "debian", "fedora"] {
        assert_eq!(
            probe_verdict(&d.probe(family)),
            format!("gdm-active\t{}", gdm.display()),
            "{family}"
        );
    }
    let shared = d.write("pam.d/system-auth", ARCH_STACK_ACTIVE);
    assert_eq!(
        probe_verdict(&d.probe("arch")),
        format!("active\t{}", shared.display()),
        "the shared stack is reported first"
    );
    d.write("pam.d/system-auth", ARCH_STACK_INACTIVE);
    d.write(
        "pam.d/gdm-password",
        "auth requisite pam_nologin.so\n# auth sufficient pam_soos.so\n",
    );
    assert_eq!(probe_verdict(&d.probe("arch")), "inactive");
}

/// SPS10: with the face rule only in the GDM stack (`soos-admin gdm enable`), setup says so in
/// the detection block, the plan, the enrollment result and the summary, records
/// `"pam_stack": "gdm"`, and never prints "PAM is not activated" or "not in this version";
/// without any face rule, the detection and summary lines name both the shared and the GDM
/// stack, so they never claim more than the probe read.
#[test]
fn test_sps10_gdm_only_stack_is_reported_and_never_called_not_activated() {
    let h = Harness::new("pamgdm");
    let dir = h.root.join("etc").join("pam.d");
    fs::create_dir_all(&dir).expect("pam.d");
    let gdm = dir.join("gdm-password");
    fs::write(&gdm, GDM_STACK_ACTIVE).expect("gdm stack");
    let shown = gdm.display().to_string();

    let out = h.run(&["--dry-run"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains(&format!(
            "[DETECT] PAM: active for the GDM login only in {shown}"
        )),
        "detection line:\n{t}"
    );
    assert!(
        t.contains(&format!(
            "[PLAN] PAM: active for the GDM login only - pam_soos.so in {shown}"
        )),
        "{t}"
    );
    let lines = output_lines(&out);
    let enroll: Vec<&String> = lines
        .iter()
        .filter(|l| l.starts_with("[PLAN] enrollment: will run"))
        .collect();
    assert_eq!(enroll.len(), 1, "{t}");
    assert!(
        enroll[0].contains("takes effect immediately at the GDM password prompt")
            && enroll[0].contains(&shown),
        "{}",
        enroll[0]
    );
    assert!(!t.contains("not in this version"), "{t}");
    assert!(!t.contains("PAM is not activated"), "{t}");

    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(!t.contains("PAM is not activated"), "{t}");
    let summary = t.find("Summary:").expect("summary");
    assert!(
        t[summary..].contains(&format!("PAM: active for the GDM login only in {shown}")),
        "summary line:\n{t}"
    );
    assert!(
        t.contains(&format!(
            "PAM is active for the GDM login in {shown}: the new template of alice is accepted now at the GDM password prompt"
        )),
        "{t}"
    );
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert!(
        state.contains("  \"pam_stack\": \"gdm\",\n  \"enrolled\""),
        "{state}"
    );
    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains("[DONE] state: already up to date"), "{t}");

    // Neither stack calls pam_soos.so: both are named, the old summary wording stays.
    fs::write(&gdm, "auth requisite pam_nologin.so\n").expect("gdm stack");
    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains(
            "[DETECT] PAM: not activated (no pam_soos.so rule in the shared arch stack or in the GDM stack)"
        ),
        "{t}"
    );
    let summary = t.find("Summary:").expect("summary");
    assert!(
        t[summary..].contains("PAM is not activated: no pam_soos.so rule in the shared arch stack or in the GDM stack"),
        "{t}"
    );
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert!(!state.contains("\"pam_stack\""), "{state}");
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    for id in ["SPS9", "SPS10"] {
        assert!(
            matrix.contains(&format!("| {id} |")),
            "matrix row {id} missing"
        );
    }
}

/// SPS6: documentation and traceability.
#[test]
fn test_sps6_documentation_and_traceability() {
    let deploy = read_repo("Docs/DISTRIBUTION_DEPLOYMENT.md");
    assert!(deploy.contains("scripts/pam_stack_probe.sh"));
    let provisioning = read_repo("Docs/PACKAGING_AND_PROVISIONING.md");
    assert!(provisioning.contains("\"pam_stack\": \"active\""));
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    for id in ["SPS1", "SPS2", "SPS3", "SPS4", "SPS5", "SPS6"] {
        assert!(
            matrix.contains(&format!("| {id} |")),
            "matrix row {id} missing"
        );
    }
    assert!(workspace_root()
        .join("AI/walkthroughs/323_setup_pam_stack_probe.md")
        .exists());
}

// ---------------------------------------------------------------------------
// pam phase: the distribution's PAM profile activated by default (GitHub #707, owner decision
// of 2026-12-13; ADR 2026-12-18 "Setup Activates the Distribution PAM Profile by Default";
// rows SPA1-SPA9)
// ---------------------------------------------------------------------------

const PAM_ACTIVATE: &str = "scripts/pam_activate.sh";
const ARCH_EDITED: &str = "packaging/pam/arch/system-auth";

/// The stock pambase `system-auth`, derived from the documented result by undoing the edit
/// (the two pam_soos.so rules removed, the two widened jumps put back).
fn arch_stock_stack() -> String {
    read_repo(ARCH_EDITED)
        .lines()
        .filter(|l| !l.contains("pam_soos.so"))
        .map(|l| {
            if l.contains("pam_systemd_home.so") && l.starts_with("-auth") {
                l.replacen("success=3", "success=2", 1)
            } else if l.contains("pam_unix.so") && l.starts_with("auth") {
                l.replacen("success=2", "success=1", 1)
            } else {
                l.to_string()
            }
        })
        .map(|l| l + "\n")
        .collect()
}

/// The documented result with only the notification rule (both jumps already widened).
fn arch_notify_only_stack() -> String {
    read_repo(ARCH_EDITED)
        .lines()
        .filter(|l| !(l.contains("pam_soos.so") && !l.contains("event=")))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// Scratch root for direct helper runs: `<dir>/etc`, `<dir>/var`, and a `scripts` copy of the
/// helper, the probe and the snapshot script (the probe may be replaced by a stub).
struct ActivateDir {
    dir: PathBuf,
}

impl ActivateDir {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("soos_pam_activate_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for sub in ["etc/pam.d", "var", "scripts", "stubs"] {
            fs::create_dir_all(dir.join(sub)).expect("mkdir");
        }
        for rel in [PAM_ACTIVATE, PAM_PROBE, "scripts/pam_snapshot.sh"] {
            fs::copy(
                workspace_root().join(rel),
                dir.join("scripts")
                    .join(Path::new(rel).file_name().expect("name")),
            )
            .expect("copy script");
        }
        Self { dir }
    }

    fn etc(&self) -> PathBuf {
        self.dir.join("etc")
    }

    fn stack(&self) -> PathBuf {
        self.etc().join("pam.d/system-auth")
    }

    fn run(&self, family: &str) -> Output {
        self.run_with(family, &[])
    }

    /// Runs the helper with `stubs/` first on `PATH` and the extra variables (`STUB_DIR` and
    /// `STUB_ETC` always set).
    fn run_with(&self, family: &str, vars: &[(&str, &str)]) -> Output {
        let mut path = std::ffi::OsString::from(self.dir.join("stubs"));
        path.push(":");
        path.push(std::env::var_os("PATH").expect("PATH"));
        let mut cmd = Command::new(bash_path());
        cmd.arg(self.dir.join("scripts/pam_activate.sh"))
            .args(["--family", family, "--sysconfdir"])
            .arg(self.etc())
            .arg("--localstatedir")
            .arg(self.dir.join("var"))
            .env_clear()
            .env("PATH", path)
            .env("LC_ALL", "C")
            .env("STUB_DIR", &self.dir)
            .env("STUB_ETC", self.etc())
            .stdin(Stdio::null());
        for (k, v) in vars {
            cmd.env(k, v);
        }
        cmd.output().expect("run pam_activate.sh")
    }

    /// Lets the Debian and Fedora tools "manage" this scratch `--sysconfdir` in the helper
    /// copy (the real helper pins /etc), and installs `tool` as a stub.
    fn stub_tool(&self, tool: &str, body: &str) {
        let helper = self.dir.join("scripts/pam_activate.sh");
        let text = fs::read_to_string(&helper).expect("helper");
        let pinned = "readonly PAM_TOOL_SYSCONFDIR=\"/etc\"";
        assert!(text.contains(pinned), "the helper pins the tool directory");
        let etc = self.etc().display().to_string();
        fs::write(
            &helper,
            text.replace(pinned, &format!("readonly PAM_TOOL_SYSCONFDIR=\"{etc}\"")),
        )
        .expect("rewrite helper");
        write_exec(
            &self.dir.join("stubs").join(tool),
            &format!("#!{}\n{body}", bash_path().display()),
        );
    }

    fn tool_log(&self) -> String {
        fs::read_to_string(self.dir.join("tool.log")).unwrap_or_default()
    }

    fn tree(&self) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        snapshot_into(&self.etc(), &self.etc(), &mut map);
        snapshot_into(&self.dir.join("var"), &self.dir.join("var"), &mut map);
        map
    }
}

impl Drop for ActivateDir {
    fn drop(&mut self) {
        let _ = fs::set_permissions(self.etc().join("pam.d"), fs::Permissions::from_mode(0o755));
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn stdout_line(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).trim_end().to_string()
}

/// SPA1: on the stock pambase stack (and on that stack with only the notification rule), the
/// helper writes exactly `packaging/pam/arch/system-auth`, keeps the file mode, leaves the
/// pre-edit bytes in `system-auth.soos-backup` for `scripts/uninstall.sh`, records the
/// pre-install snapshot `scripts/pam_snapshot.sh` keeps, removes its private copy, and a second
/// run reports `active` and changes nothing.
#[test]
fn test_spa1_arch_edit_writes_the_documented_stack_with_backup_and_snapshot() {
    for (tag, before) in [
        ("stock", arch_stock_stack()),
        ("notify", arch_notify_only_stack()),
    ] {
        let d = ActivateDir::new(tag);
        fs::write(d.stack(), &before).expect("stack");
        fs::set_permissions(d.stack(), fs::Permissions::from_mode(0o644)).expect("mode");
        let out = d.run("arch");
        assert_eq!(code(&out), 0, "{tag}: {}", text(&out));
        assert!(
            stdout_line(&out).starts_with("done\tpam_soos.so added to "),
            "{}",
            text(&out)
        );
        assert_eq!(
            fs::read_to_string(d.stack()).expect("stack"),
            read_repo(ARCH_EDITED),
            "{tag}"
        );
        let mode = fs::metadata(d.stack()).expect("meta").permissions().mode() & 0o7777;
        assert_eq!(mode, 0o644, "{tag}: the mode is kept");
        let backup = d.etc().join("pam.d/system-auth.soos-backup");
        assert_eq!(
            fs::read_to_string(&backup).expect("backup"),
            before,
            "{tag}"
        );
        let state = d.dir.join("var/lib/soos/state");
        assert_eq!(
            fs::read_to_string(state.join("pam-backup/pam.d/system-auth")).expect("snapshot"),
            before,
            "{tag}: the pre-install snapshot holds the stack before the edit"
        );
        let leftovers: Vec<_> = fs::read_dir(&state)
            .expect("state")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n != "pam-backup")
            .collect();
        assert!(
            leftovers.is_empty(),
            "{tag}: no private copy left: {leftovers:?}"
        );
        let tree = d.tree();
        let again = d.run("arch");
        assert_eq!(code(&again), 0, "{}", text(&again));
        assert!(
            stdout_line(&again).starts_with("active\t"),
            "{}",
            text(&again)
        );
        assert_eq!(tree, d.tree(), "{tag}: a second run changes nothing");
    }
}

/// SPA2: the helper's two rules are the lines of `packaging/pam/arch/system-auth.snippet`, its
/// Debian and Fedora commands are the documented ones (the current authselect features carried
/// over, `local` only, `authselect.previous` recorded first), it never names the GDM stack, and
/// setup.sh still never names a PAM tool or a stack path itself (SET3): it calls the helper.
#[test]
fn test_spa2_helper_commands_match_the_documented_profile() {
    let helper = read_repo(PAM_ACTIVATE);
    assert!(helper.starts_with("#!/usr/bin/env bash\n"));
    assert!(helper.lines().any(|l| l.trim() == "set -euo pipefail"));
    let mode = fs::metadata(workspace_root().join(PAM_ACTIVATE))
        .expect("helper")
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111, "the helper is executable");
    let snippet = read_repo("packaging/pam/arch/system-auth.snippet");
    for constant in ["ARCH_FACE_RULE", "ARCH_EVENT_RULE"] {
        let line = helper
            .lines()
            .find(|l| l.starts_with(&format!("readonly {constant}='")))
            .unwrap_or_else(|| panic!("{constant} declared"));
        let rule = line.split('\'').nth(1).expect("quoted rule");
        assert!(
            snippet.lines().any(|l| l == rule),
            "{constant} is a snippet line: {rule}"
        );
    }
    for needle in [
        "pam-auth-update --package --enable soos soos-notify",
        "authselect current --raw",
        "authselect select custom/soos \"${FEATURES[@]}\" --force",
        "[[ \"${SELECTION[0]}\" == local ]]",
        "AUTHSELECT_PREVIOUS_FILE=\"${SYSCONFDIR}/soos/authselect.previous\"",
        "bash \"${SNAPSHOT}\" snapshot --sysconfdir",
        "readonly PAM_TOOL_SYSCONFDIR=\"/etc\"",
        "[[ \"${SYSCONFDIR}\" == \"${PAM_TOOL_SYSCONFDIR}\" ]] || skip \"pam-auth-update only manages /etc",
        "[[ \"${SYSCONFDIR}\" == \"${PAM_TOOL_SYSCONFDIR}\" ]] || skip \"authselect only manages /etc",
    ] {
        assert!(
            helper.contains(needle),
            "pam_activate.sh must contain {needle}"
        );
    }
    let code: String = helper
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !code.contains("gdm-password"),
        "the helper never touches the GDM stack"
    );
    assert!(!code.contains("eval"), "no eval");
    let setup = setup_code();
    assert!(setup.contains(
        "bash \"${PAM_HELPER}\" --family \"${FAMILY}\" --sysconfdir \"${SYSCONFDIR}\" --localstatedir \"${LOCALSTATEDIR}\""
    ));
    assert!(setup.contains("PAM_HELPER=\"${SCRIPT_DIR}/pam_activate.sh\""));
}

/// SPA3: every unmet condition is a `skip` (exit 3) that changes nothing: no stack, a stack
/// that is not the stock pambase shape, a symbolic link, an existing `.soos-backup`, a stack
/// without the password rule, and Debian or Fedora with a `--sysconfdir` other than /etc.
#[test]
fn test_spa3_unmet_conditions_skip_and_change_nothing() {
    let d = ActivateDir::new("skip");
    let check = |family: &str, why: &str| {
        let before = d.tree();
        let out = d.run(family);
        assert_eq!(code(&out), 3, "{why}: {}", text(&out));
        assert!(
            stdout_line(&out).starts_with("skip\t"),
            "{why}: {}",
            text(&out)
        );
        assert_eq!(before, d.tree(), "{why}: nothing changed");
    };
    check("arch", "no stack");
    fs::write(d.stack(), ARCH_STACK_INACTIVE).expect("stack");
    check("arch", "not the stock shape");
    fs::write(
        d.stack(),
        "auth required pam_faillock.so preauth\nauth optional pam_permit.so\n",
    )
    .expect("stack");
    check("arch", "no password rule");
    fs::write(d.stack(), arch_stock_stack()).expect("stack");
    fs::write(d.etc().join("pam.d/system-auth.soos-backup"), "old").expect("backup");
    check("arch", "existing backup");
    fs::remove_file(d.etc().join("pam.d/system-auth.soos-backup")).expect("rm");
    fs::write(d.dir.join("real-stack"), arch_stock_stack()).expect("real");
    fs::remove_file(d.stack()).expect("rm");
    std::os::unix::fs::symlink(d.dir.join("real-stack"), d.stack()).expect("link");
    check("arch", "symbolic link");
    fs::remove_file(d.stack()).expect("rm");
    fs::write(
        d.etc().join("pam.d/common-auth"),
        "auth [success=1 default=ignore] pam_unix.so nullok\n",
    )
    .expect("common-auth");
    check("debian", "debian outside /etc");
    check("fedora", "fedora outside /etc");
}

/// SPA4: a failure after the edit restores the exact pre-step bytes and removes the backup it
/// wrote (exit 1, `fail` line saying so): a probe that never reports `active` after the edit, and
/// a PAM directory where the backup cannot be written.
#[test]
fn test_spa4_failures_restore_the_stack() {
    let d = ActivateDir::new("rollback");
    fs::write(d.stack(), arch_stock_stack()).expect("stack");
    // The probe answers `inactive` whatever the stack holds: the post-check fails.
    fs::write(
        d.dir.join("scripts/pam_stack_probe.sh"),
        "printf 'inactive\\n'\n",
    )
    .expect("probe");
    let out = d.run("arch");
    assert_eq!(code(&out), 1, "{}", text(&out));
    let line = stdout_line(&out);
    assert!(
        line.starts_with("fail\t")
            && line.ends_with("the PAM stack was restored to its content before this step"),
        "{line}"
    );
    assert_eq!(
        fs::read_to_string(d.stack()).expect("stack"),
        arch_stock_stack()
    );
    assert!(
        !d.etc().join("pam.d/system-auth.soos-backup").exists(),
        "the backup it wrote is removed"
    );

    let d = ActivateDir::new("readonly");
    fs::write(d.stack(), arch_stock_stack()).expect("stack");
    fs::set_permissions(d.etc().join("pam.d"), fs::Permissions::from_mode(0o555)).expect("chmod");
    let out = d.run("arch");
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert!(
        stdout_line(&out).contains("the PAM stack was restored"),
        "{}",
        text(&out)
    );
    assert_eq!(
        fs::read_to_string(d.stack()).expect("stack"),
        arch_stock_stack()
    );
}

/// SPA5: a default run activates PAM after the enrollment, with no question: the dry run plans it
/// (`[PLAN] pam: will run`) and writes nothing, `--yes` writes the documented stack, prints
/// `[DONE] pam`, the summary says setup activated it and the password prompt stays, the state
/// records `"pam_stack": "active"`, and a second run is `already done`.
#[test]
fn test_spa5_default_run_activates_pam_after_enrollment() {
    let h = Harness::new("pamdefault");
    let stack = write_fake_stack(&h, &arch_stock_stack());
    let before = h.snapshot();
    let out = h.run(&["--dry-run"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert_eq!(before, h.snapshot(), "the dry run writes nothing");
    assert!(
        t.contains("[PLAN] pam: will run - scripts/pam_activate.sh"),
        "{t}"
    );

    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let enrolled = t
        .find("[DONE] enrollment: alice enrolled")
        .expect("enrollment");
    let done = t
        .find("[DONE] pam: pam_soos.so added to")
        .expect("pam done");
    assert!(
        enrolled < done,
        "the pam phase runs after the enrollment:\n{t}"
    );
    assert_eq!(
        fs::read_to_string(&stack).expect("stack"),
        read_repo(ARCH_EDITED)
    );
    let summary = t.find("Summary:").expect("summary");
    assert!(
        t[summary..].contains(&format!("PAM: activated by setup in {}", stack.display()))
            && t[summary..].contains("the password prompt stays"),
        "{t}"
    );
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert!(state.contains("  \"pam_stack\": \"active\",\n"), "{state}");
    assert!(
        !state.contains("\"pam\":"),
        "on is the default, not written: {state}"
    );
    // On Arch nothing runs a PAM tool; scripts/pam_snapshot.sh may only read the authselect
    // selection when the command exists (here a stub).
    for line in h.log_lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        assert_ne!(words.get(1), Some(&"pam-auth-update"), "{line}");
        if words.get(1) == Some(&"authselect") {
            assert_eq!(words.get(2..), Some(&["current", "--raw"][..]), "{line}");
        }
    }

    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains("[DONE] pam: already done"), "{t}");
    assert_eq!(
        fs::read_to_string(&stack).expect("stack"),
        read_repo(ARCH_EDITED)
    );
}

/// SPA6: `--pam off` skips the step, leaves the stack unchanged and is recorded (`"pam": "off"`);
/// a later run without `--pam` keeps it off; `--pam on` activates and drops the key. Without a
/// face template (`--no-enroll`) the step is a skip with the reason, never a failure.
#[test]
fn test_spa6_pam_off_is_recorded_and_no_template_is_a_skip() {
    let h = Harness::new("pamoffopt");
    let stack = write_fake_stack(&h, &arch_stock_stack());
    let out = h.run(&["--dry-run", "--pam", "off"]);
    assert!(
        text(&out).contains("[PLAN] pam: skipped (--pam off)"),
        "{}",
        text(&out)
    );
    let out = h.run(&["--yes", "--pam", "off"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains("[SKIP] pam: --pam off"), "{t}");
    assert_eq!(
        fs::read_to_string(&stack).expect("stack"),
        arch_stock_stack()
    );
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert!(state.contains("  \"pam\": \"off\",\n"), "{state}");
    let out = h.run(&["--yes"]);
    assert!(
        text(&out).contains("[SKIP] pam: --pam off"),
        "sticky: {}",
        text(&out)
    );
    assert_eq!(
        fs::read_to_string(&stack).expect("stack"),
        arch_stock_stack()
    );
    let out = h.run(&["--yes", "--pam", "on"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        text(&out).contains("[DONE] pam: pam_soos.so added to"),
        "{}",
        text(&out)
    );
    let state = fs::read_to_string(h.state_file()).expect("state");
    assert!(!state.contains("\"pam\":"), "{state}");
    let out = h.run(&["--yes", "--pam", "maybe"]);
    assert_eq!(code(&out), 2, "{}", text(&out));

    let h = Harness::new("pamnotemplate");
    let stack = write_fake_stack(&h, &arch_stock_stack());
    let out = h.run(&["--yes", "--no-enroll"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[SKIP] pam: alice has no face template yet"),
        "{t}"
    );
    assert_eq!(
        fs::read_to_string(&stack).expect("stack"),
        arch_stock_stack()
    );
}

/// SPA7: `--only-phase pam` runs the pam phase alone on an installed soos (one escalation, no
/// enrollment), takes `--pam`, and refuses another phase's option.
#[test]
fn test_spa7_only_phase_pam_runs_the_step_alone() {
    let h = Harness::new("onlypam");
    let stack = write_fake_stack(&h, &arch_stock_stack());
    let first = h.run(&["--yes", "--pam", "off"]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    let out = h.run(&["--yes", "--only-phase", "pam", "--presence", "off"]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("--only-phase pam only takes --yes, --dry-run, --user, --pam"));
    let out = h.run(&["--yes", "--only-phase", "pam", "--pam", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains("[DONE] pam: pam_soos.so added to"), "{t}");
    assert!(
        !t.contains("[DONE] enrollment") && !t.contains("[DONE] build"),
        "{t}"
    );
    let lines = h.log_lines();
    find_line(&lines, &["uid=1000 sudo", "--only-phase pam", "--pam on"]);
    assert!(!has_line(&lines, &["soos-enroll"]), "{lines:?}");
    assert_eq!(
        fs::read_to_string(&stack).expect("stack"),
        read_repo(ARCH_EDITED)
    );
}

/// SPA8: a failed activation restores the stack and ends setup with exit 6 and the fixed error;
/// the state file is still written and nothing else is rolled back (the user stays in the group).
#[test]
fn test_spa8_failed_activation_restores_and_exits_6() {
    let h = Harness::new("pamfail");
    let stack = write_fake_stack(&h, &arch_stock_stack());
    let pam_d = h.root.join("etc/pam.d");
    fs::set_permissions(&pam_d, fs::Permissions::from_mode(0o555)).expect("chmod");
    let out = h.run(&["--yes"]);
    fs::set_permissions(&pam_d, fs::Permissions::from_mode(0o755)).expect("chmod");
    let t = text(&out);
    assert_eq!(code(&out), 6, "{t}");
    assert!(t.contains("[FAIL] pam: "), "{t}");
    assert!(
        t.contains(
            "PAM activation FAILED; the PAM stack was restored to its content before the step"
        ),
        "{t}"
    );
    assert_eq!(
        fs::read_to_string(&stack).expect("stack"),
        arch_stock_stack()
    );
    assert!(h.state_file().exists(), "the state file is written");
    assert!(
        h.state.join("in_group").exists(),
        "nothing else is rolled back"
    );
    let help = text(&h.run(&["--help"]));
    assert!(
        help.contains("  6   installed, but the PAM activation failed"),
        "{help}"
    );
}

/// SPA9: documentation and traceability.
#[test]
fn test_spa9_documentation_and_traceability() {
    let adr = read_repo("AI/DECISIONS.md");
    assert!(adr.contains("Setup Activates the Distribution PAM Profile by Default"));
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    for id in [
        "SPA1", "SPA2", "SPA3", "SPA4", "SPA5", "SPA6", "SPA7", "SPA8", "SPA9", "SPA10", "SPA11",
        "SPA12",
    ] {
        assert!(
            matrix.contains(&format!("| {id} |")),
            "matrix row {id} missing"
        );
    }
    let readme = read_repo("README.md");
    assert!(readme.contains("--pam off"), "README documents --pam off");
    let provisioning = read_repo("Docs/PACKAGING_AND_PROVISIONING.md");
    assert!(provisioning.contains("scripts/pam_activate.sh") && provisioning.contains("--pam off"));
    let deploy = read_repo("Docs/DISTRIBUTION_DEPLOYMENT.md");
    assert!(deploy.contains("scripts/pam_activate.sh"));
    assert!(workspace_root()
        .join("AI/walkthroughs/431_setup_pam_activation.md")
        .exists());
}

/// A stub `pam-auth-update`: logs its arguments; `--enable` writes a `common-auth` with both soos
/// rules and creates `common-session-noninteractive` (PAU_MODE=ok), the same with a changed
/// pam_unix argument (badunix), with the arguments of STUB_UNIX_ARGS, as the real tool changes a
/// rule that is no longer the first one (real), or writes nothing like on a locally modified stack (refuse);
/// `--remove` fails with PAU_MODE=badunix_removefail.
const STUB_PAM_AUTH_UPDATE: &str = r#"printf '%s\n' "$*" >> "${STUB_DIR}/tool.log"
case "$*" in
    *--enable*)
        [[ "${PAU_MODE:-ok}" == refuse ]] && exit 0
        unix="auth [success=1 default=ignore] pam_unix.so nullok"
        [[ "${PAU_MODE:-ok}" == badunix* ]] && unix="auth [success=1 default=ignore] pam_unix.so"
        [[ "${PAU_MODE:-ok}" == badunix_usefirst ]] && unix+=" nullok use_first_pass"
        [[ "${PAU_MODE:-ok}" == real ]] && unix="auth [success=1 default=ignore] pam_unix.so ${STUB_UNIX_ARGS}"
        printf 'auth [success=2 default=ignore] pam_soos.so\n%s\nauth [default=ignore] pam_soos.so event=password-failed timeout_ms=20\nauth requisite pam_deny.so\n' "${unix}" > "${STUB_ETC}/pam.d/common-auth"
        printf 'session required pam_unix.so\n' > "${STUB_ETC}/pam.d/common-session-noninteractive"
        ;;
    *--remove*) [[ "${PAU_MODE:-ok}" == badunix_removefail ]] && exit 1 ;;
esac
exit 0
"#;

const DEBIAN_COMMON_AUTH: &str =
    "auth [success=1 default=ignore] pam_unix.so nullok\nauth requisite pam_deny.so\n";

/// SPA10 (candid review): on Debian the helper enables both profiles; a rollback runs
/// `pam-auth-update --package --remove soos soos-notify` before the byte restore and deletes a
/// `common-*` file the tool created; a failed `--remove` is an incomplete restore (exit 4); a
/// tool that leaves a locally modified stack unchanged ends as a skip (exit 3, never a failure),
/// after `--remove` undid its recorded selection.
#[test]
fn test_spa10_debian_enable_rollback_and_refusal() {
    let setup = |tag: &str| {
        let d = ActivateDir::new(tag);
        d.stub_tool("pam-auth-update", STUB_PAM_AUTH_UPDATE);
        fs::write(d.etc().join("pam.d/common-auth"), DEBIAN_COMMON_AUTH).expect("common-auth");
        fs::write(
            d.etc().join("pam.d/common-account"),
            "account required pam_unix.so\n",
        )
        .expect("common-account");
        d
    };
    let created = |d: &ActivateDir| d.etc().join("pam.d/common-session-noninteractive");

    let d = setup("deb_ok");
    let out = d.run_with("debian", &[("PAU_MODE", "ok")]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(stdout_line(&out).starts_with("done\t"), "{}", text(&out));
    assert_eq!(d.tool_log(), "--package --enable soos soos-notify\n");

    // What the real tool writes: `Auth:` of the unix profile instead of its `Auth-Initial:`.
    // Local arguments are kept after it.
    for (n, (before, after, expected)) in [
        ("nullok", "nullok try_first_pass", 0),
        ("", "try_first_pass", 0),
        ("nullok debug", "nullok try_first_pass debug", 0),
        ("nullok", "try_first_pass", 1),
        ("nullok", "nullok try_first_pass use_first_pass", 1),
        ("nullok", "nullok try_first_pass try_first_pass", 1),
    ]
    .into_iter()
    .enumerate()
    {
        let d = setup(&format!("deb_real{n}"));
        fs::write(
            d.etc().join("pam.d/common-auth"),
            DEBIAN_COMMON_AUTH.replace("nullok", before),
        )
        .expect("common-auth");
        let out = d.run_with("debian", &[("PAU_MODE", "real"), ("STUB_UNIX_ARGS", after)]);
        assert_eq!(code(&out), expected, "{before} -> {after}: {}", text(&out));
        let done = stdout_line(&out).starts_with("done\t");
        assert_eq!(done, expected == 0, "{}", text(&out));
    }
    // `use_first_pass` would never ask for the password: still refused.
    let d = setup("deb_usefirst");
    let out = d.run_with("debian", &[("PAU_MODE", "badunix_usefirst")]);
    assert_eq!(code(&out), 1, "{}", text(&out));

    let d = setup("deb_rollback");
    let out = d.run_with("debian", &[("PAU_MODE", "badunix")]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert!(
        stdout_line(&out).contains("the PAM stack was restored"),
        "{}",
        text(&out)
    );
    assert_eq!(
        d.tool_log(),
        "--package --enable soos soos-notify\n--package --remove soos soos-notify\n"
    );
    assert_eq!(
        fs::read_to_string(d.etc().join("pam.d/common-auth")).expect("common-auth"),
        DEBIAN_COMMON_AUTH
    );
    assert!(!created(&d).exists(), "a file the tool created is removed");

    let d = setup("deb_removefail");
    let out = d.run_with("debian", &[("PAU_MODE", "badunix_removefail")]);
    assert_eq!(code(&out), 4, "{}", text(&out));
    assert!(stdout_line(&out).contains("INCOMPLETE"), "{}", text(&out));

    let d = setup("deb_refuse");
    let before: BTreeMap<String, String> = {
        let mut m = BTreeMap::new();
        snapshot_into(&d.etc(), &d.etc(), &mut m);
        m
    };
    let out = d.run_with("debian", &[("PAU_MODE", "refuse")]);
    assert_eq!(code(&out), 3, "a refusal is a skip: {}", text(&out));
    assert!(
        stdout_line(&out).starts_with("skip\tpam-auth-update left"),
        "{}",
        text(&out)
    );
    assert_eq!(
        d.tool_log(),
        "--package --enable soos soos-notify\n--package --remove soos soos-notify\n"
    );
    let mut after = BTreeMap::new();
    snapshot_into(&d.etc(), &d.etc(), &mut after);
    assert_eq!(before, after, "the refusal changes no stack file");

    // The notification rule was already enabled: the rollback removes only soos.
    let d = setup("deb_notify");
    fs::write(
        d.etc().join("pam.d/common-auth"),
        format!("{DEBIAN_COMMON_AUTH}auth optional pam_soos.so event=password-failed\n"),
    )
    .expect("common-auth");
    let out = d.run_with("debian", &[("PAU_MODE", "badunix")]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert!(
        d.tool_log().ends_with("--package --remove soos\n"),
        "{}",
        d.tool_log()
    );
}

/// A stub `authselect`: `current --raw` prints `<STUB_DIR>/current`; `select <profile> <features>
/// --force` records the selection and writes `pam.d/system-auth` (custom/soos: a face rule and
/// the password rule, changed with AS_MODE=badunix; any other profile: the original stack).
const STUB_AUTHSELECT: &str = r#"printf '%s\n' "$*" >> "${STUB_DIR}/tool.log"
case "${1:-}" in
    current) cat "${STUB_DIR}/current" ;;
    select)
        shift
        args=()
        for a in "$@"; do [[ "${a}" == --force ]] || args+=("${a}"); done
        printf '%s\n' "${args[*]}" > "${STUB_DIR}/current"
        if [[ "${args[0]}" == custom/soos ]]; then
            unix="auth sufficient pam_unix.so nullok"
            [[ "${AS_MODE:-ok}" == badunix ]] && unix="auth sufficient pam_unix.so"
            printf 'auth required pam_env.so\nauth [success=done default=ignore] pam_soos.so\n%s\nauth required pam_deny.so\n' "${unix}" > "${STUB_ETC}/pam.d/system-auth"
        else
            cp "${STUB_DIR}/orig-system-auth" "${STUB_ETC}/pam.d/system-auth"
        fi
        ;;
esac
exit 0
"#;

const FEDORA_SYSTEM_AUTH: &str =
    "auth required pam_env.so\nauth sufficient pam_unix.so nullok\nauth required pam_deny.so\n";

/// SPA11 (candid review): on Fedora the helper records the current selection, selects
/// `custom/soos` with the current features; a failed post-check reselects the recorded selection
/// and puts `authselect.previous` back as it was (removed when it did not exist, restored when it
/// did); a profile other than `local` is a skip that changes nothing.
#[test]
fn test_spa11_fedora_select_and_rollback() {
    let setup = |tag: &str, current: &str| {
        let d = ActivateDir::new(tag);
        d.stub_tool("authselect", STUB_AUTHSELECT);
        fs::create_dir_all(d.etc().join("authselect/custom/soos")).expect("profile");
        fs::write(d.stack(), FEDORA_SYSTEM_AUTH).expect("stack");
        fs::write(d.dir.join("orig-system-auth"), FEDORA_SYSTEM_AUTH).expect("orig");
        fs::write(d.dir.join("current"), format!("{current}\n")).expect("current");
        d
    };
    let record = |d: &ActivateDir| d.etc().join("soos/authselect.previous");
    let current = |d: &ActivateDir| fs::read_to_string(d.dir.join("current")).expect("current");

    let d = setup("fed_ok", "local with-silent-lastlog");
    let out = d.run_with("fedora", &[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        d.tool_log()
            .contains("select custom/soos with-silent-lastlog --force\n"),
        "{}",
        d.tool_log()
    );
    assert_eq!(current(&d), "custom/soos with-silent-lastlog\n");
    assert_eq!(
        fs::read_to_string(record(&d)).expect("record"),
        "local with-silent-lastlog\n"
    );

    let d = setup("fed_rollback", "local with-silent-lastlog");
    let out = d.run_with("fedora", &[("AS_MODE", "badunix")]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert!(
        stdout_line(&out).contains("the PAM stack was restored"),
        "{}",
        text(&out)
    );
    assert_eq!(current(&d), "local with-silent-lastlog\n");
    assert!(!record(&d).exists(), "a record this step wrote is removed");
    assert_eq!(
        fs::read_to_string(d.stack()).expect("stack"),
        FEDORA_SYSTEM_AUTH
    );

    let d = setup("fed_rollback_kept", "local");
    fs::create_dir_all(d.etc().join("soos")).expect("soos dir");
    fs::write(record(&d), "local with-faillock\n").expect("record");
    let out = d.run_with("fedora", &[("AS_MODE", "badunix")]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(record(&d)).expect("record"),
        "local with-faillock\n"
    );

    let d = setup("fed_sssd", "sssd with-mkhomedir");
    let before = d.tree();
    let out = d.run_with("fedora", &[]);
    assert_eq!(code(&out), 3, "{}", text(&out));
    assert!(stdout_line(&out).contains("not local"), "{}", text(&out));
    assert_eq!(before, d.tree());
    assert!(!d.tool_log().contains("select"), "{}", d.tool_log());
}

/// SPA12 (candid review): the backup flag is set before the backup is written (a signal during
/// the write still lets the restore remove it, and the restore removes only a backup holding the
/// private copy or a prefix of it), and a failed PAM activation never hides a failed enrollment
/// of the same run: exit 3 wins over exit 6.
#[test]
fn test_spa12_backup_flag_before_write_and_enrollment_exit_wins() {
    let helper = read_repo(PAM_ACTIVATE);
    let flag = helper
        .find("        BACKUP_CREATED=true\n")
        .expect("flag set");
    let write = helper
        .find("(set -C; cat -- \"${WORK}/system-auth\" > \"${TARGET}.soos-backup\")")
        .expect("backup write");
    assert!(
        flag < write,
        "BACKUP_CREATED is set before the backup is written"
    );
    assert!(helper.contains(
        "<(head -c \"$(stat -c '%s' -- \"${TARGET}.soos-backup\")\" -- \"${WORK}/system-auth\")"
    ));
    let setup = read_repo(SETUP);
    let body = setup
        .split("finish_pam_failed() {\n")
        .nth(1)
        .and_then(|s| s.split("\n}\n").next())
        .expect("finish_pam_failed");
    assert!(body.contains("local rc=\"${EXIT_PAM}\""), "{body}");
    assert!(
        body.contains("[[ \"${ENROLL_FAILED}\" == true ]] && rc=\"${EXIT_INCOMPLETE}\""),
        "{body}"
    );
    assert!(body.contains("finish_with_state \"${rc}\""), "{body}");
}

// =============================================================================
// GitHub #811: the presence absence lock in setup (ADR 2026-12-12 "Presence Absence Lock
// (Maximum Security Mode)", amendment of 2026-12-18; matrix ABL12)
// =============================================================================

/// Points the copied setup.sh at the fake root's `daemon.toml` as the file soos-daemon reads,
/// as `test_pfp3_read_path_presence_flag_is_reported_done` does for the presence flag.
fn read_daemon_toml_in_fake_root(h: &Harness) -> PathBuf {
    let toml = h.root.join("etc/soos/daemon.toml");
    let path = h.repo.join(SETUP);
    let original = "readonly DAEMON_READ_CONFIG=\"/etc/soos/daemon.toml\"";
    let script = fs::read_to_string(&path).unwrap();
    assert!(script.contains(original), "read path line present");
    fs::write(
        &path,
        script.replace(
            original,
            &format!("readonly DAEMON_READ_CONFIG=\"{}\"", toml.display()),
        ),
    )
    .unwrap();
    toml
}

/// Leftover backup copies of `daemon.toml` in the fake `/etc/soos`.
fn daemon_toml_backups(h: &Harness) -> Vec<String> {
    fs::read_dir(h.root.join("etc/soos"))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with(".daemon.toml"))
                .collect()
        })
        .unwrap_or_default()
}

/// ABL12: `--absence-lock on|off` and `--absence-lock-delay` write the mode through
/// `soos-admin absence-lock` (never by setup itself), check the file with
/// `soos-daemon --check-config`, restart the daemon, and are idempotent; without the option
/// nothing is read or changed; the costs and the per-account opt-in are printed.
#[test]
fn test_abl12_setup_applies_the_absence_lock_through_soos_admin() {
    let h = Harness::new("absence_on");
    let toml = read_daemon_toml_in_fake_root(&h);

    let plain = h.run(&["--yes"]);
    assert_eq!(code(&plain), 0, "{}", text(&plain));
    assert!(!has_line(&h.log_lines(), &["absence-lock"]));
    assert!(!text(&plain).contains("absence lock"), "{}", text(&plain));
    assert!(!toml.exists());

    let out = h.run(&["--yes", "--absence-lock", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let lines = h.log_lines();
    let write = find_line(
        &lines,
        &[
            "uid=0 soos-admin absence-lock on --config",
            &toml.display().to_string(),
        ],
    );
    let check = find_line(&lines, &["uid=0 soos-daemon --check-config --config"]);
    let restart = find_line(&lines, &["uid=0 systemctl restart soos-daemon"]);
    assert!(write < check && check < restart, "{lines:?}");
    assert!(
        !has_line(&lines, &["absence-lock on --delay-s"]),
        "{lines:?}"
    );
    let written = fs::read_to_string(&toml).unwrap();
    assert!(written.contains("absence_lock = \"on\""), "{written}");
    assert!(t.contains("[PLAN] absence lock: will run"), "{t}");
    assert!(t.contains("[DONE] absence lock: on"), "{t}");
    for needle in [
        "soos-enroll presence on --username alice",
        "LED",
        "poor light",
    ] {
        assert!(t.contains(needle), "{needle}: {t}");
    }
    assert!(
        daemon_toml_backups(&h).is_empty(),
        "{:?}",
        daemon_toml_backups(&h)
    );

    let again = h.run(&["--yes", "--absence-lock", "on"]);
    let t = text(&again);
    assert_eq!(code(&again), 0, "{t}");
    assert!(t.contains("[DONE] absence lock: already done (on)"), "{t}");
    let lines = h.log_lines();
    assert!(!has_line(&lines, &["--check-config"]), "{lines:?}");
    assert!(
        !has_line(&lines, &["systemctl restart soos-daemon"]),
        "{lines:?}"
    );
    assert_eq!(fs::read_to_string(&toml).unwrap(), written);

    let delay = h.run(&[
        "--yes",
        "--absence-lock",
        "on",
        "--absence-lock-delay",
        "30",
    ]);
    assert_eq!(code(&delay), 0, "{}", text(&delay));
    assert!(has_line(
        &h.log_lines(),
        &["uid=0 soos-admin absence-lock on --delay-s 30 --config"]
    ));
    assert!(fs::read_to_string(&toml)
        .unwrap()
        .contains("absence_lock_delay_s = 30"));

    let off = h.run(&["--yes", "--absence-lock", "off"]);
    let t = text(&off);
    assert_eq!(code(&off), 0, "{t}");
    assert!(t.contains("[DONE] absence lock: off"), "{t}");
    assert!(!fs::read_to_string(&toml).unwrap().contains("absence_lock"));
    assert!(has_line(
        &h.log_lines(),
        &["uid=0 systemctl restart soos-daemon"]
    ));
    assert!(daemon_toml_backups(&h).is_empty());
}

/// ABL12: a refusal of `soos-admin`, or of `soos-daemon --check-config`, restores the file byte
/// for byte (or removes the file the step created), rolls the run back and leaves no backup.
#[test]
fn test_abl12_setup_failures_restore_daemon_toml() {
    let mut h = Harness::new("absence_fail");
    let toml = read_daemon_toml_in_fake_root(&h);
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    fs::create_dir_all(toml.parent().unwrap()).unwrap();
    let mine = "# administrator file\n[pipeline]\ncamera_device = \"/dev/video2\"\n";
    fs::write(&toml, mine).unwrap();

    h.set_env("STUB_CHECK_CONFIG_RC", "1");
    let out = h.run(&["--yes", "--absence-lock", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(t.contains("[FAIL] absence lock"), "{t}");
    assert_eq!(fs::read_to_string(&toml).unwrap(), mine);
    assert!(
        daemon_toml_backups(&h).is_empty(),
        "{:?}",
        daemon_toml_backups(&h)
    );

    fs::remove_file(&toml).unwrap();
    let out = h.run(&["--yes", "--absence-lock", "on"]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert!(
        !toml.exists(),
        "the file this step created is removed again"
    );
    assert!(daemon_toml_backups(&h).is_empty());

    // The check passes but the daemon does not become ready with the new file: restored too.
    h.set_env("STUB_CHECK_CONFIG_RC", "0");
    fs::write(&toml, mine).unwrap();
    h.set_env("STUB_READY_RC", "1");
    let out = h.run(&["--yes", "--only-phase", "presence", "--absence-lock", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(t.contains("did not become ready"), "{t}");
    assert_eq!(fs::read_to_string(&toml).unwrap(), mine);
    assert!(
        daemon_toml_backups(&h).is_empty(),
        "{:?}",
        daemon_toml_backups(&h)
    );
    h.set_env("STUB_READY_RC", "0");

    h.set_env("STUB_ABSENCE_RC", "1");
    fs::write(&toml, mine).unwrap();
    let out = h.run(&["--yes", "--only-phase", "presence", "--absence-lock", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(t.contains("[FAIL] absence lock"), "{t}");
    assert_eq!(fs::read_to_string(&toml).unwrap(), mine);
    assert!(daemon_toml_backups(&h).is_empty());
}

/// ABL12: `--only-phase presence` runs the absence lock step after the presence step; the
/// options are refused elsewhere and with bad values; a non-`/etc` `--sysconfdir` or a
/// symbolic link is reported "not applied" with the exact command, and nothing is written.
#[test]
fn test_abl12_options_only_phase_and_not_applied() {
    let h = Harness::new("absence_opts");
    let before = h.snapshot();
    for args in [
        vec!["--absence-lock", "maybe"],
        vec!["--absence-lock"],
        vec!["--absence-lock-delay", "30"],
        vec!["--absence-lock", "off", "--absence-lock-delay", "30"],
        vec!["--absence-lock", "on", "--absence-lock-delay", "1234"],
        vec!["--absence-lock", "on", "--absence-lock-delay", "x"],
        vec!["--absence-lock", "on", "--absence-lock-delay", "-5"],
        vec!["--only-phase", "access", "--absence-lock", "on"],
        vec!["--only-phase", "lock-widget", "--absence-lock", "off"],
    ] {
        let mut full = args.clone();
        full.push("--yes");
        let out = h.run(&full);
        assert_eq!(code(&out), 2, "{args:?} must exit 2: {}", text(&out));
        assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    }
    assert_eq!(before, h.snapshot(), "refused options write nothing");

    // The fake root is not /etc: not applied, the exact command printed, nothing written.
    let out = h.run(&[
        "--yes",
        "--absence-lock",
        "on",
        "--absence-lock-delay",
        "15",
    ]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[SKIP] absence lock: not applied")
            && t.contains("sudo soos-admin absence-lock on --delay-s 15"),
        "{t}"
    );
    assert!(!has_line(&h.log_lines(), &["soos-admin absence-lock"]));
    assert!(!h.root.join("etc/soos/daemon.toml").exists());

    let h = Harness::new("absence_only");
    let toml = read_daemon_toml_in_fake_root(&h);
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    let out = h.run(&[
        "--yes",
        "--only-phase",
        "presence",
        "--presence",
        "on",
        "--absence-lock",
        "on",
    ]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let lines = h.log_lines();
    // The presence phase alone, plus the daemon restart the new mode needs.
    assert_no_forbidden_calls(&lines);
    for absent in [
        "cargo",
        "install.sh",
        "soos-enroll",
        "add-user",
        "gnome-extensions",
    ] {
        assert!(!has_line(&lines, &[absent]), "{absent}: {lines:?}");
    }
    assert_eq!(
        lines.iter().filter(|l| l.contains("uid=1000 sudo")).count(),
        1,
        "one escalation: {lines:?}"
    );
    assert!(has_line(
        &lines,
        &[
            "uid=1000 sudo",
            "--only-phase presence",
            "--absence-lock on"
        ]
    ));
    assert!(has_line(&lines, &["uid=0 systemctl restart soos-daemon"]));
    assert!(
        t.find("] presence: ").unwrap() < t.find("] absence lock: ").unwrap(),
        "{t}"
    );
    assert!(fs::read_to_string(&toml)
        .unwrap()
        .contains("absence_lock = \"on\""));

    // A symbolic link is never followed.
    let target = h.dir.join("elsewhere.toml");
    fs::write(&target, "").unwrap();
    fs::remove_file(&toml).unwrap();
    std::os::unix::fs::symlink(&target, &toml).unwrap();
    let out = h.run(&["--yes", "--only-phase", "presence", "--absence-lock", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[SKIP] absence lock: ") && t.contains("symbolic link"),
        "{t}"
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), "");
}

// =============================================================================
// GitHub #819 PR 4: the experimental sonar in setup (ADR 2026-12-19 "Experimental Ultrasonic
// Sonar Presence Sensing", amendment "PR 4"; matrix SSW9)
// =============================================================================

/// SSW9: `--sonar on|off` writes the mode through `soos-admin sonar` after the absence lock
/// (never by setup itself), checks the file with `soos-daemon --check-config`, restarts the
/// daemon, is idempotent, prints the consent warning and the owner's steps, and never starts the
/// user helper nor plays anything; `--absence-lock off` turns a sonar that soos-admin turned on
/// off first.
#[test]
fn test_ssw9_setup_applies_the_sonar_through_soos_admin() {
    let h = Harness::new("sonar_on");
    let toml = read_daemon_toml_in_fake_root(&h);

    let plain = h.run(&["--yes"]);
    assert_eq!(code(&plain), 0, "{}", text(&plain));
    assert!(!has_line(&h.log_lines(), &["soos-admin sonar"]));
    assert!(!text(&plain).contains("] sonar: "), "{}", text(&plain));

    let out = h.run(&["--yes", "--absence-lock", "on", "--sonar", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let lines = h.log_lines();
    let absence = find_line(&lines, &["uid=0 soos-admin absence-lock on --config"]);
    let sonar = find_line(
        &lines,
        &[
            "uid=0 soos-admin sonar on --config",
            &toml.display().to_string(),
        ],
    );
    assert!(absence < sonar, "{lines:?}");
    assert!(
        lines
            .iter()
            .skip(sonar)
            .any(|l| l.contains("--check-config"))
            && lines
                .iter()
                .skip(sonar)
                .any(|l| l.contains("uid=0 systemctl restart soos-daemon")),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.contains("soos-sonar-helper")),
        "setup never runs the helper nor its unit: {lines:?}"
    );
    assert!(fs::read_to_string(&toml)
        .unwrap()
        .contains("sonar_enabled = true"));
    for needle in [
        "[PLAN] sonar: will run",
        "cannot change while the sonar is on",
        "[DONE] sonar: on",
        "pets",
        "young people",
        "soos-sonar-helper --calibrate",
        "systemctl --user enable --now soos-sonar-helper.service",
        "never as root",
    ] {
        assert!(t.contains(needle), "{needle}: {t}");
    }
    assert!(
        daemon_toml_backups(&h).is_empty(),
        "{:?}",
        daemon_toml_backups(&h)
    );

    let again = h.run(&["--yes", "--sonar", "on"]);
    let t = text(&again);
    assert_eq!(code(&again), 0, "{t}");
    assert!(t.contains("[DONE] sonar: already done (on)"), "{t}");
    assert!(!has_line(&h.log_lines(), &["--check-config"]));

    // The absence lock off turns the sonar off first (soos-daemon refuses the sonar alone).
    let off = h.run(&["--yes", "--absence-lock", "off"]);
    let t = text(&off);
    assert_eq!(code(&off), 0, "{t}");
    let lines = h.log_lines();
    let sonar_off = find_line(&lines, &["uid=0 soos-admin sonar off --config"]);
    let absence_off = find_line(&lines, &["uid=0 soos-admin absence-lock off --config"]);
    assert!(sonar_off < absence_off, "{lines:?}");
    assert!(t.contains("[DONE] sonar: off"), "{t}");
    assert!(
        t.contains("systemctl --user disable --now soos-sonar-helper.service"),
        "{t}"
    );
    let written = fs::read_to_string(&toml).unwrap();
    assert!(
        !written.contains("sonar") && !written.contains("absence_lock"),
        "{written}"
    );
    assert!(daemon_toml_backups(&h).is_empty());
}

/// SSW9: a refusal of `soos-admin sonar` (no absence lock) or of `soos-daemon --check-config`
/// restores the file byte for byte and rolls the run back; bad options are refused before any
/// change; a non-`/etc` `--sysconfdir` is reported "not applied" with the exact command.
#[test]
fn test_ssw9_setup_sonar_failures_and_options() {
    let mut h = Harness::new("sonar_fail");
    let toml = read_daemon_toml_in_fake_root(&h);
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    fs::create_dir_all(toml.parent().unwrap()).unwrap();
    let mine = "# administrator file\n[pipeline]\ncamera_device = \"/dev/video2\"\n";
    fs::write(&toml, mine).unwrap();

    let out = h.run(&["--yes", "--only-phase", "presence", "--sonar", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(t.contains("[FAIL] sonar: soos-admin sonar refused"), "{t}");
    assert_eq!(fs::read_to_string(&toml).unwrap(), mine);
    assert!(daemon_toml_backups(&h).is_empty());

    let ok = h.run(&["--yes", "--absence-lock", "on"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    let with_lock = fs::read_to_string(&toml).unwrap();
    h.set_env("STUB_CHECK_CONFIG_RC", "1");
    let out = h.run(&["--yes", "--only-phase", "presence", "--sonar", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(
        t.contains("[FAIL] sonar: soos-daemon --check-config refused"),
        "{t}"
    );
    assert_eq!(fs::read_to_string(&toml).unwrap(), with_lock);
    assert!(daemon_toml_backups(&h).is_empty());
    h.set_env("STUB_CHECK_CONFIG_RC", "0");

    let h = Harness::new("sonar_opts");
    let before = h.snapshot();
    for args in [
        vec!["--sonar", "maybe"],
        vec!["--sonar"],
        vec!["--sonar", "on", "--absence-lock", "off"],
        vec!["--only-phase", "access", "--sonar", "on"],
        vec!["--only-phase", "lock-widget", "--sonar", "off"],
    ] {
        let mut full = args.clone();
        full.push("--yes");
        let out = h.run(&full);
        assert_eq!(code(&out), 2, "{args:?} must exit 2: {}", text(&out));
        assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    }
    assert_eq!(before, h.snapshot(), "refused options write nothing");
    let out = h.run(&["--yes", "--sonar", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[SKIP] sonar: not applied") && t.contains("sudo soos-admin sonar on"),
        "{t}"
    );
    assert!(!has_line(&h.log_lines(), &["soos-admin sonar"]));
}

// =============================================================================
// GitHub #817 PR 5: the physical security key unlock in setup (ADR 2026-12-18 "Physical Security
// Key Sandbox Drop-ins and Review Follow-ups", amendment of the second part; matrix HWU4)
// =============================================================================

/// The systemd drop-in directory of soos-daemon in the fake root.
fn hwkey_dropin_dir(h: &Harness) -> PathBuf {
    h.root.join("etc/systemd/system/soos-daemon.service.d")
}

/// Leftover backups of the key unlock step (daemon.toml copies and drop-in copies).
fn key_unlock_backups(h: &Harness) -> Vec<String> {
    fs::read_dir(h.root.join("etc/soos"))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with(".daemon.toml") || n.starts_with(".hwkey-dropins"))
                .collect()
        })
        .unwrap_or_default()
}

/// The installed drop-in `name`, if any.
fn dropin(h: &Harness, name: &str) -> Option<String> {
    fs::read_to_string(hwkey_dropin_dir(h).join(name)).ok()
}

/// HWU4: `--key-unlock <mode>` and `--key-plain-stick on|off` write the settings through
/// `soos-admin key-unlock` (never by setup itself), check the file with
/// `soos-daemon --check-config`, install the matching sandbox drop-ins byte for byte (and remove
/// the others), reload systemd, restart the daemon, and are idempotent; without the option
/// nothing is read or changed; the enrolment commands and the plain-stick warning are printed,
/// and setup never asks for a PIN.
#[test]
fn test_hwu4_setup_applies_the_key_unlock_and_drop_ins() {
    let h = Harness::new("hwkey_on");
    let toml = read_daemon_toml_in_fake_root(&h);
    let fido2 = read_repo("packaging/hwkey/hwkey-fido2.conf");
    let stick = read_repo("packaging/hwkey/hwkey-stick.conf");

    let plain = h.run(&["--yes"]);
    assert_eq!(code(&plain), 0, "{}", text(&plain));
    assert!(!has_line(&h.log_lines(), &["key-unlock"]));
    assert!(!has_line(&h.log_lines(), &["daemon-reload"]));
    assert!(!text(&plain).contains("key unlock"), "{}", text(&plain));
    assert!(!hwkey_dropin_dir(&h).exists());

    let out = h.run(&["--yes", "--key-unlock", "key_only"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let lines = h.log_lines();
    let write = find_line(
        &lines,
        &[
            "uid=0 soos-admin key-unlock key_only --config",
            &toml.display().to_string(),
        ],
    );
    let check = find_line(&lines, &["uid=0 soos-daemon --check-config --config"]);
    let reload = find_line(&lines, &["uid=0 systemctl daemon-reload"]);
    let restart = find_line(&lines, &["uid=0 systemctl restart soos-daemon"]);
    assert!(
        write < check && check < reload && reload < restart,
        "{lines:?}"
    );
    assert!(!has_line(&lines, &["--plain-stick"]), "{lines:?}");
    assert_eq!(
        dropin(&h, "50-soos-hwkey-fido2.conf").as_deref(),
        Some(fido2.as_str())
    );
    assert_eq!(dropin(&h, "50-soos-hwkey-stick.conf"), None);
    assert!(fs::read_to_string(&toml)
        .unwrap()
        .contains("mode = \"key_only\""));
    assert!(t.contains("[PLAN] key unlock: will run"), "{t}");
    assert!(t.contains("[DONE] key unlock: key_only"), "{t}");
    for needle in [
        "sudo soos-admin key enroll --user alice --label",
        "setup never asks for a PIN",
        "connection_timeout_ms",
    ] {
        assert!(t.contains(needle), "{needle}: {t}");
    }
    assert!(!t.contains("enroll-stick"), "{t}");
    assert!(
        key_unlock_backups(&h).is_empty(),
        "{:?}",
        key_unlock_backups(&h)
    );

    let again = h.run(&["--yes", "--key-unlock", "key_only"]);
    let t = text(&again);
    assert_eq!(code(&again), 0, "{t}");
    assert!(
        t.contains("[DONE] key unlock: already done (key_only)"),
        "{t}"
    );
    let lines = h.log_lines();
    for absent in [
        "--check-config",
        "daemon-reload",
        "systemctl restart soos-daemon",
    ] {
        assert!(!has_line(&lines, &[absent]), "{absent}: {lines:?}");
    }

    let both = h.run(&[
        "--yes",
        "--key-unlock",
        "key_and_face",
        "--key-plain-stick",
        "on",
    ]);
    let t = text(&both);
    assert_eq!(code(&both), 0, "{t}");
    assert!(has_line(
        &h.log_lines(),
        &["uid=0 soos-admin key-unlock key_and_face --plain-stick on --config"]
    ));
    assert_eq!(
        dropin(&h, "50-soos-hwkey-fido2.conf").as_deref(),
        Some(fido2.as_str())
    );
    assert_eq!(
        dropin(&h, "50-soos-hwkey-stick.conf").as_deref(),
        Some(stick.as_str())
    );
    for needle in [
        "sudo soos-admin key enroll-stick --user alice",
        "--accept-copy-risk",
        "can always be copied",
        "only together with the face",
        "no stronger than the face alone",
    ] {
        assert!(t.contains(needle), "{needle}: {t}");
    }
    let mode = fs::metadata(hwkey_dropin_dir(&h).join("50-soos-hwkey-stick.conf"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o644);

    let off = h.run(&["--yes", "--key-unlock", "off", "--key-plain-stick", "off"]);
    let t = text(&off);
    assert_eq!(code(&off), 0, "{t}");
    assert!(t.contains("[DONE] key unlock: off"), "{t}");
    assert_eq!(dropin(&h, "50-soos-hwkey-fido2.conf"), None);
    assert_eq!(dropin(&h, "50-soos-hwkey-stick.conf"), None);
    assert!(!fs::read_to_string(&toml).unwrap().contains("[hwkey]"));
    let lines = h.log_lines();
    assert!(
        has_line(&lines, &["uid=0 systemctl daemon-reload"]),
        "{lines:?}"
    );
    assert!(
        has_line(&lines, &["uid=0 systemctl restart soos-daemon"]),
        "{lines:?}"
    );
    assert!(key_unlock_backups(&h).is_empty());
}

/// HWU4: a refusal of `soos-admin`, of `soos-daemon --check-config`, of the reload, a daemon
/// that does not become ready, or a `soos-admin` that reports no drop-in state restores
/// daemon.toml and both drop-ins byte for byte, rolls the run back and leaves no backup.
#[test]
fn test_hwu4_setup_failures_restore_the_config_and_the_drop_ins() {
    let mut h = Harness::new("hwkey_fail");
    let toml = read_daemon_toml_in_fake_root(&h);
    let fido2 = read_repo("packaging/hwkey/hwkey-fido2.conf");
    let ok = h.run(&["--yes", "--key-unlock", "fallback"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    let before = fs::read_to_string(&toml).unwrap();
    assert_eq!(
        dropin(&h, "50-soos-hwkey-fido2.conf").as_deref(),
        Some(fido2.as_str())
    );
    let check = |h: &Harness, t: &str| {
        assert_eq!(fs::read_to_string(&toml).unwrap(), before, "{t}");
        assert_eq!(
            dropin(h, "50-soos-hwkey-fido2.conf").as_deref(),
            Some(fido2.as_str()),
            "{t}"
        );
        assert_eq!(dropin(h, "50-soos-hwkey-stick.conf"), None, "{t}");
        assert!(
            key_unlock_backups(h).is_empty(),
            "{:?}",
            key_unlock_backups(h)
        );
    };
    let stick_on = [
        "--yes",
        "--key-unlock",
        "key_and_face",
        "--key-plain-stick",
        "on",
    ];

    h.set_env("STUB_CHECK_CONFIG_RC", "1");
    let out = h.run(&stick_on);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(
        t.contains("[FAIL] key unlock: soos-daemon --check-config refused"),
        "{t}"
    );
    check(&h, &t);
    h.set_env("STUB_CHECK_CONFIG_RC", "0");

    h.set_env("STUB_RELOAD_RC", "1");
    let out = h.run(&stick_on);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(
        t.contains("[FAIL] key unlock: systemctl daemon-reload failed"),
        "{t}"
    );
    check(&h, &t);
    h.set_env("STUB_RELOAD_RC", "0");

    h.set_env("STUB_READY_RC", "1");
    let mut only: Vec<&str> = vec!["--only-phase", "presence"];
    only.extend_from_slice(&stick_on);
    let out = h.run(&only);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(t.contains("did not become ready"), "{t}");
    check(&h, &t);
    h.set_env("STUB_READY_RC", "0");

    h.set_env("STUB_KEY_UNLOCK_RC", "1");
    let out = h.run(&only);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(
        t.contains("[FAIL] key unlock: soos-admin key-unlock refused"),
        "{t}"
    );
    check(&h, &t);
    h.set_env("STUB_KEY_UNLOCK_RC", "0");

    h.set_env("STUB_KEY_UNLOCK_NO_STATE", "1");
    let out = h.run(&only);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(t.contains("reported no drop-in state"), "{t}");
    check(&h, &t);
}

/// HWU4: `--only-phase presence` runs the key unlock step after the presence and absence lock
/// steps; the options are refused elsewhere and with bad values (the mode list itself is
/// soos-admin's); a non-`/etc` `--sysconfdir` or a symbolic link is reported "not applied" with
/// the exact commands, and nothing is written.
#[test]
fn test_hwu4_options_only_phase_and_not_applied() {
    let h = Harness::new("hwkey_opts");
    let before = h.snapshot();
    for args in [
        vec!["--key-unlock"],
        vec!["--key-unlock", "Key-Only"],
        vec!["--key-unlock", "key only"],
        vec!["--key-plain-stick", "on"],
        vec!["--key-unlock", "key_and_face", "--key-plain-stick", "maybe"],
        vec!["--only-phase", "access", "--key-unlock", "key_only"],
        vec!["--only-phase", "lock-widget", "--key-unlock", "off"],
    ] {
        let mut full = args.clone();
        full.push("--yes");
        let out = h.run(&full);
        assert_eq!(code(&out), 2, "{args:?} must exit 2: {}", text(&out));
        assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    }
    assert_eq!(before, h.snapshot(), "refused options write nothing");

    // The fake root is not /etc: not applied, the exact commands printed, nothing written.
    let out = h.run(&["--yes", "--key-unlock", "key_only"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[SKIP] key unlock: not applied")
            && t.contains("sudo soos-admin key-unlock key_only --config /etc/soos/daemon.toml")
            && t.contains("daemon-reload"),
        "{t}"
    );
    assert!(!has_line(&h.log_lines(), &["soos-admin key-unlock"]));
    assert!(!hwkey_dropin_dir(&h).exists());

    let h = Harness::new("hwkey_only");
    let toml = read_daemon_toml_in_fake_root(&h);
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    let out = h.run(&[
        "--yes",
        "--only-phase",
        "presence",
        "--absence-lock",
        "on",
        "--key-unlock",
        "key_only",
    ]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let lines = h.log_lines();
    assert_no_forbidden_calls(&lines);
    for absent in ["cargo", "install.sh", "soos-enroll", "add-user"] {
        assert!(!has_line(&lines, &[absent]), "{absent}: {lines:?}");
    }
    assert!(has_line(
        &lines,
        &[
            "uid=1000 sudo",
            "--only-phase presence",
            "--key-unlock key_only"
        ]
    ));
    assert!(
        t.find("] absence lock: ").unwrap() < t.find("] key unlock: ").unwrap(),
        "{t}"
    );
    assert!(fs::read_to_string(&toml)
        .unwrap()
        .contains("mode = \"key_only\""));
    assert!(dropin(&h, "50-soos-hwkey-fido2.conf").is_some());

    // A symbolic link among the drop-ins is never followed.
    let target = h.dir.join("elsewhere.conf");
    fs::write(&target, "").unwrap();
    let link = hwkey_dropin_dir(&h).join("50-soos-hwkey-stick.conf");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let out = h.run(&[
        "--yes",
        "--only-phase",
        "presence",
        "--key-unlock",
        "key_and_face",
        "--key-plain-stick",
        "on",
    ]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[SKIP] key unlock: ") && t.contains("symbolic link"),
        "{t}"
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), "");
    assert!(!has_line(&h.log_lines(), &["soos-admin key-unlock"]));
}

/// HWU4 (static): setup never writes the `[hwkey]` keys itself and never copies the mode list
/// or the plain-stick rule (soos-admin's and soos-daemon's), journals the step before
/// soos-admin runs, installs the drop-ins only from `packaging/hwkey`, and never runs the
/// enrolment commands it prints (they need the PIN, a touch or the stick's pad).
#[test]
fn test_hwu4_setup_writes_only_through_soos_admin() {
    let setup: String = read_repo(SETUP)
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    for forbidden in ["mode = \"", "plain_stick = true", "plain_stick=true"] {
        assert!(
            !setup.contains(forbidden),
            "setup never writes `{forbidden}`"
        );
    }
    assert!(
        !setup.contains("key_only|key_and_face"),
        "no copy of the mode list"
    );
    let body = setup
        .split("phase_key_unlock() {")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("phase_key_unlock");
    let journal = body
        .find("JOURNAL+=(key_unlock_written)")
        .expect("journaled");
    let write = body
        .find("key-unlock \"${KEY_UNLOCK}\"")
        .expect("soos-admin");
    let check = body.find("--check-config").expect("checked");
    let dropins = body.find("key_dropin_apply").expect("drop-ins");
    let reload = body.find("systemctl daemon-reload").expect("reload");
    let restart = body.find("systemctl restart \"${UNIT}\"").expect("restart");
    assert!(
        journal < write && write < check && check < dropins && dropins < reload && reload < restart
    );
    assert!(setup.contains("${WORKSPACE_ROOT}/packaging/hwkey/hwkey-fido2.conf"));
    assert!(setup.contains("${WORKSPACE_ROOT}/packaging/hwkey/hwkey-stick.conf"));
    assert!(
        setup.contains("key_unlock_written)"),
        "the rollback restores the step"
    );
    for line in setup.lines() {
        let t = line.trim_start();
        assert!(
            !(t.starts_with("run_bounded") || t.starts_with("\"${ADMIN_BIN}\""))
                || !(t.contains(" key enroll") || t.contains("enroll-stick")),
            "setup never runs an enrolment: {line}"
        );
    }
    assert!(!setup.contains("read -rs"), "setup never reads a PIN");
}

// =============================================================================
// GitHub #817: review MINORs of the setup key unlock and absence lock steps (matrix HWU7–HWU9,
// ABL14)
// =============================================================================

/// HWU7: an existing drop-in without the packaged marker line (an administrator's own file) is
/// never overwritten (option on) or removed (option off): the step reports "not applied" with
/// the reason and changes nothing; a marked drop-in is still replaced.
#[test]
fn test_hwu7_foreign_drop_in_is_left_untouched() {
    let h = Harness::new("hwkey_foreign");
    let toml = read_daemon_toml_in_fake_root(&h);
    let fido2 = read_repo("packaging/hwkey/hwkey-fido2.conf");
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    let dir = hwkey_dropin_dir(&h);
    fs::create_dir_all(&dir).unwrap();
    let mine = "# my own drop-in\n[Service]\nDeviceAllow=char-hidraw rw\n";

    fs::write(dir.join("50-soos-hwkey-fido2.conf"), mine).unwrap();
    let out = h.run(&["--yes", "--key-unlock", "key_only"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[SKIP] key unlock: not applied")
            && t.contains("50-soos-hwkey-fido2.conf is not a soos drop-in"),
        "{t}"
    );
    assert_eq!(
        dropin(&h, "50-soos-hwkey-fido2.conf").as_deref(),
        Some(mine)
    );
    assert!(!has_line(&h.log_lines(), &["soos-admin key-unlock"]));
    assert!(!has_line(&h.log_lines(), &["daemon-reload"]));
    assert!(!toml.exists(), "nothing written");

    // Option off: the administrator's file is not removed either.
    fs::remove_file(dir.join("50-soos-hwkey-fido2.conf")).unwrap();
    fs::write(dir.join("50-soos-hwkey-stick.conf"), mine).unwrap();
    let out = h.run(&["--yes", "--key-unlock", "off"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[SKIP] key unlock: not applied")
            && t.contains("50-soos-hwkey-stick.conf is not a soos drop-in"),
        "{t}"
    );
    assert_eq!(
        dropin(&h, "50-soos-hwkey-stick.conf").as_deref(),
        Some(mine)
    );
    assert!(
        key_unlock_backups(&h).is_empty(),
        "{:?}",
        key_unlock_backups(&h)
    );

    // A drop-in carrying the marker is setup's own: replaced by the packaged bytes.
    fs::remove_file(dir.join("50-soos-hwkey-stick.conf")).unwrap();
    fs::write(
        dir.join("50-soos-hwkey-fido2.conf"),
        "# soos-daemon drop-in: an older copy\n",
    )
    .unwrap();
    let out = h.run(&["--yes", "--key-unlock", "key_only"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains("[DONE] key unlock: key_only"), "{t}");
    assert_eq!(
        dropin(&h, "50-soos-hwkey-fido2.conf").as_deref(),
        Some(fido2.as_str())
    );
}

/// HWU8: when the restore of a failed key unlock step itself fails, the FAIL line never claims
/// "restored" or "nothing changed", and the journal entry is kept so the rollback retries it
/// (its `daemon-reload` shows in the log; without the restore failure it does not).
#[test]
fn test_hwu8_failed_restore_is_reported_and_retried() {
    let mut h = Harness::new("hwkey_restore_fail");
    let toml = read_daemon_toml_in_fake_root(&h);
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    fs::create_dir_all(toml.parent().unwrap()).unwrap();
    fs::write(&toml, "# administrator file\n").unwrap();
    let args = [
        "--yes",
        "--only-phase",
        "presence",
        "--key-unlock",
        "key_only",
    ];

    h.set_env("STUB_CHECK_CONFIG_RC", "1");
    let out = h.run(&args);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(
        t.contains("[FAIL] key unlock: soos-daemon --check-config refused")
            && t.contains("(restored; "),
        "{t}"
    );
    assert!(
        !has_line(&h.log_lines(), &["daemon-reload"]),
        "a restored step leaves the journal: {:?}",
        h.log_lines()
    );

    h.set_env("STUB_DROP_BACKUPS", "1");
    let out = h.run(&args);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    let fail = t
        .lines()
        .find(|l| l.contains("[FAIL] key unlock: soos-daemon --check-config refused"))
        .expect("the FAIL line");
    assert!(fail.contains("NOT restored"), "{fail}");
    assert!(!fail.contains("(restored"), "{fail}");
    assert!(
        has_line(&h.log_lines(), &["uid=0 systemctl daemon-reload"]),
        "the rollback retries the restore: {:?}",
        h.log_lines()
    );
    h.set_env("STUB_CHECK_CONFIG_RC", "0");

    h.set_env("STUB_KEY_UNLOCK_RC", "1");
    let out = h.run(&args);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    let fail = t
        .lines()
        .find(|l| l.contains("[FAIL] key unlock: soos-admin key-unlock refused"))
        .expect("the FAIL line");
    assert!(fail.contains("NOT restored"), "{fail}");
    assert!(!fail.contains("nothing changed"), "{fail}");
}

/// HWU9: `key_only` and `key_and_face` tell the owner that the face alone no longer unlocks, that
/// presence auto-unlock is off in the mode, that only the password unlocks until a key is
/// enrolled, and that the password keeps working; `fallback` does not.
#[test]
fn test_hwu9_key_modes_warn_that_the_face_alone_stops() {
    let h = Harness::new("hwkey_notes");
    read_daemon_toml_in_fake_root(&h);
    for (mode, warned) in [
        ("key_only", true),
        ("key_and_face", true),
        ("fallback", false),
    ] {
        let out = h.run(&["--yes", "--key-unlock", mode]);
        let t = text(&out);
        assert_eq!(code(&out), 0, "{t}");
        let note = t.contains(
            "the face alone no longer unlocks and presence auto-unlock is off in this mode",
        ) && t.contains("until a key is enrolled for alice only the password unlocks")
            && t.contains("the password keeps working");
        assert_eq!(note, warned, "{mode}: {t}");
    }
}

/// ABL14: when the restore of a failed absence lock step itself fails, the FAIL line never
/// claims "restored", and the journal entry is kept so the rollback retries it (its
/// `try-restart` shows in the log; without the restore failure it does not).
#[test]
fn test_abl14_failed_restore_is_reported_and_retried() {
    let mut h = Harness::new("absence_restore_fail");
    let toml = read_daemon_toml_in_fake_root(&h);
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    fs::create_dir_all(toml.parent().unwrap()).unwrap();
    fs::write(&toml, "# administrator file\n").unwrap();
    let args = ["--yes", "--only-phase", "presence", "--absence-lock", "on"];

    h.set_env("STUB_CHECK_CONFIG_RC", "1");
    let out = h.run(&args);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(t.contains("(restored; "), "{t}");
    assert!(
        !has_line(&h.log_lines(), &["systemctl try-restart"]),
        "{:?}",
        h.log_lines()
    );

    h.set_env("STUB_DROP_BACKUPS", "1");
    let out = h.run(&args);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    let fail = t
        .lines()
        .find(|l| l.contains("[FAIL] absence lock: soos-daemon --check-config refused"))
        .expect("the FAIL line");
    assert!(fail.contains("NOT restored"), "{fail}");
    assert!(!fail.contains("(restored"), "{fail}");
    assert!(
        has_line(&h.log_lines(), &["uid=0 systemctl try-restart soos-daemon"]),
        "the rollback retries the restore: {:?}",
        h.log_lines()
    );
}

// =============================================================================
// GitHub #881: the opt-in eye-state model of the double blink in setup (ADR 2026-12-19
// "Eye-State Model for the Double-Blink Intent Signal", amendment "Setup download"; matrix
// EMD2-EMD6)
// =============================================================================

/// The deployed models directory of the fake root.
fn eye_models_dir(h: &Harness) -> PathBuf {
    h.root.join("var/lib/soos/models")
}

/// Leftover backups and temporary files of the eye model step in the models directory.
fn eye_model_leftovers(h: &Harness) -> Vec<String> {
    fs::read_dir(eye_models_dir(h))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default()
}

const EYE_BEGIN: &str =
    "# BEGIN soos-setup optional model mediapipe_face_landmarker_v2 (scripts/setup.sh --eye-model)";
const EYE_END: &str = "# END soos-setup optional model mediapipe_face_landmarker_v2";

/// The opt-in table of `models/optional_models.toml`, as setup appends it.
fn eye_table() -> String {
    let optional = read_repo("models/optional_models.toml");
    let start = optional
        .find("[models.mediapipe_face_landmarker_v2]")
        .expect("eye-state table");
    let rest = &optional[start..];
    let end = rest[1..].find("\n[").map_or(rest.len(), |i| i + 1);
    rest[..end].trim_end().to_string()
}

/// EMD2: `--eye-model on` downloads only the opt-in model through
/// `download_models.sh --optional-only` (never curl from setup itself), verifies the candidate
/// manifest with `--check-only` before it replaces the deployed one, appends the managed block
/// (repository manifest, then the exact opt-in table), restarts soos-daemon and is idempotent;
/// the system phase stays "already done" with the block; without the option nothing is read
/// for the model; the plan names the source, the size and the pin.
#[test]
fn test_emd2_setup_downloads_and_attests_the_eye_model() {
    let h = Harness::new("eye_on");
    let toml = read_daemon_toml_in_fake_root(&h);
    let plain = h.run(&["--yes"]);
    assert_eq!(code(&plain), 0, "{}", text(&plain));
    assert!(!has_line(&h.log_lines(), &["--optional-only"]));
    assert!(!text(&plain).contains("eye model"), "{}", text(&plain));
    let manifest = eye_models_dir(&h).join("manifest.toml");
    let repo_manifest = read_repo("models/manifest.toml");
    assert_eq!(fs::read_to_string(&manifest).unwrap(), repo_manifest);

    let out = h.run(&["--yes", "--eye-model", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let lines = h.log_lines();
    let fetch = find_line(
        &lines,
        &[
            "uid=0 download_models.sh --optional-only mediapipe_face_landmarker_v2 --optional-manifest",
            "models/optional_models.toml --require-url-prefix https://storage.googleapis.com/mediapipe-models/ --target-dir",
        ],
    );
    assert!(!lines[fetch].contains("--check-only"), "{lines:?}");
    let check = lines
        .iter()
        .enumerate()
        .skip(fetch)
        .find(|(_, l)| {
            l.contains("download_models.sh --check-only --manifest")
                && l.contains(".manifest.toml.new.")
        })
        .map(|(i, _)| i)
        .expect("the candidate manifest is verified");
    let restart = lines
        .iter()
        .enumerate()
        .skip(check)
        .find(|(_, l)| l.contains("uid=0 systemctl restart soos-daemon"))
        .map(|(i, _)| i)
        .expect("soos-daemon restarts after the attestation");
    assert!(fetch < check && check < restart, "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains(" curl ")), "{lines:?}");
    let expected = format!("{repo_manifest}{EYE_BEGIN}\n{}\n{EYE_END}\n", eye_table());
    assert_eq!(fs::read_to_string(&manifest).unwrap(), expected);
    let bundle = eye_models_dir(&h).join("face_landmarker.task");
    assert_eq!(fs::read_to_string(&bundle).unwrap(), "fake bundle\n");
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        fs::metadata(&manifest).unwrap().permissions().mode() & 0o777,
        0o644
    );
    assert!(
        eye_model_leftovers(&h).is_empty(),
        "{:?}",
        eye_model_leftovers(&h)
    );
    for needle in [
        "[PLAN] eye model: will run",
        "https://storage.googleapis.com/mediapipe-models/",
        "3.8 MB",
        "pinned SHA-256",
        "any other file refused",
        "the double blink stays refused",
        "[DONE] eye model: on",
        "unused until [presence] presence_intent = \"double_blink\"",
    ] {
        assert!(t.contains(needle), "the run prints `{needle}`: {t}");
    }

    // Idempotent: attested and verified, nothing is downloaded or restarted for the model; the
    // block keeps the system phase "already done".
    fs::create_dir_all(toml.parent().unwrap()).unwrap();
    fs::write(&toml, "[presence]\npresence_intent = \"double_blink\"\n").unwrap();
    let again = h.run(&["--yes", "--eye-model", "on"]);
    let t = text(&again);
    assert_eq!(code(&again), 0, "{t}");
    assert!(t.contains("[DONE] eye model: already done (on)"), "{t}");
    assert!(t.contains("the double blink of"), "{t}");
    assert!(t.contains("[PLAN] system: already done"), "{t}");
    let lines = h.log_lines();
    assert!(!lines
        .iter()
        .any(|l| l.contains("--optional-only") && !l.contains("--check-only")));
    assert!(!has_line(&lines, &["install.sh"]), "{lines:?}");
    assert_eq!(fs::read_to_string(&manifest).unwrap(), expected);

    // Without the option the model is kept as it is.
    let plain = h.run(&["--yes"]);
    assert_eq!(code(&plain), 0, "{}", text(&plain));
    assert!(!text(&plain).contains("eye model"), "{}", text(&plain));
    assert_eq!(fs::read_to_string(&manifest).unwrap(), expected);
    assert!(bundle.is_file());
}

/// EMD3: a refused download (pin mismatch), a candidate manifest that does not verify or a
/// daemon that does not come back leaves the manifest byte for byte and no file behind, rolls
/// the run back (exit 1) and says the double blink stays refused; no backup is left.
#[test]
fn test_emd3_setup_eye_model_failures_attest_nothing() {
    let mut h = Harness::new("eye_fail");
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    let manifest = eye_models_dir(&h).join("manifest.toml");
    let bundle = eye_models_dir(&h).join("face_landmarker.task");
    let before = fs::read_to_string(&manifest).unwrap();

    for (key, needle) in [
        (
            "STUB_EYE_DL_RC",
            "[FAIL] eye model: download or verification refused",
        ),
        (
            "STUB_EYE_CHECK_RC",
            "[FAIL] eye model: the candidate manifest does not verify",
        ),
        (
            "STUB_READY_RC",
            "[FAIL] eye model: soos-daemon.service did not become ready",
        ),
    ] {
        h.set_env(key, "1");
        let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "on"]);
        let t = text(&out);
        assert_eq!(code(&out), 1, "{key}: {t}");
        assert!(t.contains(needle), "{key}: {t}");
        assert!(t.contains("the double blink stays refused"), "{key}: {t}");
        assert_eq!(fs::read_to_string(&manifest).unwrap(), before, "{key}");
        assert!(!bundle.exists(), "{key}: no file is left");
        assert!(
            eye_model_leftovers(&h).is_empty(),
            "{key}: {:?}",
            eye_model_leftovers(&h)
        );
        h.set_env(key, "0");
    }
    let healthy = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "on"]);
    assert_eq!(code(&healthy), 0, "{}", text(&healthy));
    assert!(bundle.is_file());

    // A source outside the official HTTPS prefix is refused before any download.
    let h = Harness::new("eye_prefix");
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    let optional = h.repo.join("models/optional_models.toml");
    let text_in = fs::read_to_string(&optional).unwrap();
    fs::write(
        &optional,
        text_in.replace(
            "https://storage.googleapis.com/mediapipe-models/",
            "http://storage.googleapis.com/mediapipe-models/",
        ),
    )
    .unwrap();
    let before = h.snapshot();
    let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(t.contains("[PLAN] eye model: refused"), "{t}");
    assert!(
        t.contains("[FAIL] eye model: ") && t.contains("HTTPS source under"),
        "{t}"
    );
    assert!(!has_line(&h.log_lines(), &["--optional-only"]));
    assert_eq!(before, h.snapshot(), "nothing is changed");
}

/// EMD4: `--eye-model off` removes setup's block and the file and restarts soos-daemon; off
/// again is already done; a table an administrator appended by hand is never changed, by on or
/// off; with the double blink configured, off warns that presence never unlocks.
#[test]
fn test_emd4_setup_eye_model_off_and_foreign_table() {
    let h = Harness::new("eye_off");
    let toml = read_daemon_toml_in_fake_root(&h);
    let on = h.run(&["--yes", "--eye-model", "on"]);
    assert_eq!(code(&on), 0, "{}", text(&on));
    fs::create_dir_all(toml.parent().unwrap()).unwrap();
    fs::write(
        &toml,
        "[presence]\npresence_intent = \"double_blink\" # gesture\n",
    )
    .unwrap();
    let manifest = eye_models_dir(&h).join("manifest.toml");
    let bundle = eye_models_dir(&h).join("face_landmarker.task");
    let repo_manifest = read_repo("models/manifest.toml");

    let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "off"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains("[DONE] eye model: off"), "{t}");
    assert!(
        t.contains("presence never unlocks without the model"),
        "{t}"
    );
    assert!(has_line(
        &h.log_lines(),
        &["uid=0 systemctl restart soos-daemon"]
    ));
    assert_eq!(fs::read_to_string(&manifest).unwrap(), repo_manifest);
    assert!(!bundle.exists());
    assert!(
        eye_model_leftovers(&h).is_empty(),
        "{:?}",
        eye_model_leftovers(&h)
    );
    let again = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "off"]);
    assert!(text(&again).contains("[DONE] eye model: already done (off)"));

    // An administrator's own table: never changed.
    let foreign = format!("{repo_manifest}\n{}\n", eye_table());
    fs::write(&manifest, &foreign).unwrap();
    fs::write(&bundle, "fake bundle\n").unwrap();
    for mode in ["on", "off"] {
        let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", mode]);
        let t = text(&out);
        assert_eq!(code(&out), 0, "{mode}: {t}");
        assert!(
            t.contains("[SKIP] eye model: ") && t.contains("an administrator appended it"),
            "{t}"
        );
        assert_eq!(fs::read_to_string(&manifest).unwrap(), foreign);
        assert!(bundle.is_file());
        assert!(!has_line(&h.log_lines(), &["--optional-only"]));
    }
}

/// EMD5: a reinstall replaces the deployed manifest with the repository one; a model setup
/// attested is attested again from the file already there (`--check-only`, never a download)
/// without the option; a missing file is reported and nothing is attested.
#[test]
fn test_emd5_setup_keeps_the_eye_model_across_a_reinstall() {
    let h = Harness::new("eye_keep");
    let on = h.run(&["--yes", "--eye-model", "on"]);
    assert_eq!(code(&on), 0, "{}", text(&on));
    let manifest = eye_models_dir(&h).join("manifest.toml");
    let bundle = eye_models_dir(&h).join("face_landmarker.task");
    let attested = fs::read_to_string(&manifest).unwrap();

    let out = h.run(&["--yes", "--reinstall"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[PLAN] eye model: will run") && t.contains("kept"),
        "{t}"
    );
    let lines = h.log_lines();
    assert!(has_line(&lines, &["install.sh"]), "{lines:?}");
    assert!(has_line(
        &lines,
        &["download_models.sh --check-only --optional-only mediapipe_face_landmarker_v2"]
    ));
    assert!(!lines
        .iter()
        .any(|l| l.contains("--optional-only") && !l.contains("--check-only")));
    assert!(t.contains("[DONE] eye model: on"), "{t}");
    assert_eq!(fs::read_to_string(&manifest).unwrap(), attested);

    fs::remove_file(&bundle).unwrap();
    let out = h.run(&["--yes", "--reinstall"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains("[SKIP] eye model: not attested again"), "{t}");
    assert!(t.contains("--eye-model on"), "{t}");
    assert_eq!(
        fs::read_to_string(&manifest).unwrap(),
        read_repo("models/manifest.toml")
    );
    assert!(
        eye_model_leftovers(&h).is_empty(),
        "{:?}",
        eye_model_leftovers(&h)
    );
}

/// EMD6: bad values and the option with another single phase are refused before any change;
/// the option reaches the root half of a full run and of `--only-phase presence`; `--help`
/// documents it.
#[test]
fn test_emd6_setup_eye_model_options() {
    let h = Harness::new("eye_opts");
    let help = text(&h.run(&["--help"]));
    assert!(help.contains("--eye-model <on|off>"), "{help}");
    let before = h.snapshot();
    for args in [
        vec!["--eye-model", "yes"],
        vec!["--eye-model"],
        vec!["--only-phase", "access", "--eye-model", "on"],
        vec!["--only-phase", "lock-widget", "--eye-model", "off"],
        vec!["--only-phase", "pam", "--eye-model", "on"],
    ] {
        let mut full = args.clone();
        full.push("--yes");
        let out = h.run(&full);
        assert_eq!(code(&out), 2, "{args:?} must exit 2: {}", text(&out));
        assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    }
    assert_eq!(before, h.snapshot(), "refused options write nothing");
    let out = h.run(&["--yes", "--eye-model", "on"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(has_line(
        &h.log_lines(),
        &["uid=1000 sudo", "--system-phase", "--eye-model on"]
    ));
    let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(has_line(
        &h.log_lines(),
        &["uid=1000 sudo", "--only-phase presence", "--eye-model off"]
    ));
}

/// EMD11 (review of GitHub #881): a setup BEGIN line without its END line is refused by on and
/// off with nothing changed (no content dropped); a candidate manifest over 64 KiB is refused
/// before any download; an existing file of the same name gets its bytes back when the step is
/// undone; a literal TOML string for the double blink is recognised like a basic one.
#[test]
fn test_emd11_setup_eye_model_review_follow_ups() {
    let mut h = Harness::new("eye_review");
    let toml = read_daemon_toml_in_fake_root(&h);
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    let manifest = eye_models_dir(&h).join("manifest.toml");
    let bundle = eye_models_dir(&h).join("face_landmarker.task");
    let repo_manifest = read_repo("models/manifest.toml");

    // 1. An unterminated block: refused, the administrator's lines after it are kept.
    let broken = format!("{repo_manifest}{EYE_BEGIN}\n[models.mine]\nid = \"mine\"\n");
    fs::write(&manifest, &broken).unwrap();
    for mode in ["on", "off"] {
        let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", mode]);
        let t = text(&out);
        assert_eq!(code(&out), 1, "{mode}: {t}");
        assert!(t.contains("without its END line"), "{mode}: {t}");
        assert_eq!(fs::read_to_string(&manifest).unwrap(), broken, "{mode}");
        assert!(!has_line(&h.log_lines(), &["--optional-only"]));
        assert!(eye_model_leftovers(&h).is_empty());
    }

    // 2. The candidate would pass the 64 KiB bound of soos-daemon: refused before any change.
    let padded = format!(
        "{repo_manifest}#{}\n",
        "x".repeat(65_536 - repo_manifest.len() - 2 - 100)
    );
    assert!(padded.len() <= 65_536);
    fs::write(&manifest, &padded).unwrap();
    let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(t.contains("would be larger than 65536 bytes"), "{t}");
    assert_eq!(fs::read_to_string(&manifest).unwrap(), padded);
    assert!(!has_line(&h.log_lines(), &["--optional-only"]));
    assert!(!bundle.exists());

    // 3. A file of the same name with other bytes: an undo puts them back.
    fs::write(&manifest, &repo_manifest).unwrap();
    fs::write(&bundle, "older bytes\n").unwrap();
    h.set_env("STUB_READY_RC", "1");
    let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "on"]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert_eq!(fs::read_to_string(&bundle).unwrap(), "older bytes\n");
    assert_eq!(fs::read_to_string(&manifest).unwrap(), repo_manifest);
    assert!(
        eye_model_leftovers(&h).is_empty(),
        "{:?}",
        eye_model_leftovers(&h)
    );
    h.set_env("STUB_READY_RC", "0");
    let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "on"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(fs::read_to_string(&bundle).unwrap(), "fake bundle\n");
    assert!(
        eye_model_leftovers(&h).is_empty(),
        "{:?}",
        eye_model_leftovers(&h)
    );

    // 4. A literal string asks for the double blink too.
    fs::create_dir_all(toml.parent().unwrap()).unwrap();
    fs::write(&toml, "[presence]\npresence_intent = 'double_blink'\n").unwrap();
    let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains("the double blink of"), "{t}");
}

/// EMD12 (second review of GitHub #881): a copy of the same-name file that fails partway is
/// deleted and never restored over the intact file; a hand-appended table is skipped before
/// the candidate size check, so a large administrator manifest is a `[SKIP]`, not a failure.
#[test]
fn test_emd12_partial_backup_and_foreign_table_before_size_check() {
    let h = Harness::new("eye_review2");
    let ok = h.run(&["--yes"]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    let manifest = eye_models_dir(&h).join("manifest.toml");
    let bundle = eye_models_dir(&h).join("face_landmarker.task");
    let repo_manifest = read_repo("models/manifest.toml");

    // A `cp` that writes part of the backup copy, then fails.
    let real_cp = h.dir.join("tools/cp");
    write_exec(
        &h.stubs.join("cp"),
        &format!(
            "#!{}\nlast=\"${{!#}}\"\nif [[ \"${{last}}\" == */.face_landmarker.task.eye.* ]]; then\n    printf 'par' > \"${{last}}\"\n    exit 1\nfi\nexec {} \"$@\"\n",
            bash_path().display(),
            real_cp.display()
        ),
    );
    fs::write(&bundle, "older bytes\n").unwrap();
    let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 1, "{t}");
    assert!(t.contains("could not be kept aside"), "{t}");
    assert_eq!(fs::read_to_string(&bundle).unwrap(), "older bytes\n");
    assert_eq!(fs::read_to_string(&manifest).unwrap(), repo_manifest);
    assert!(
        eye_model_leftovers(&h).is_empty(),
        "{:?}",
        eye_model_leftovers(&h)
    );
    assert!(!has_line(&h.log_lines(), &["--optional-only"]));
    fs::remove_file(h.stubs.join("cp")).unwrap();

    // A hand-appended table in a manifest too large for the candidate: skipped, untouched.
    let mut foreign = format!("{repo_manifest}\n{}\n", eye_table());
    foreign.push_str(&format!("#{}\n", "x".repeat(65_000 - foreign.len())));
    fs::write(&manifest, &foreign).unwrap();
    let out = h.run(&["--yes", "--only-phase", "presence", "--eye-model", "on"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[SKIP] eye model: ") && !t.contains("would be larger"),
        "{t}"
    );
    assert_eq!(fs::read_to_string(&manifest).unwrap(), foreign);
}

// One command, one screen (GitHub #901): a child module, to reuse the fake checkout above.
#[path = "setup_screen_contract.rs"]
mod setup_screen_contract;

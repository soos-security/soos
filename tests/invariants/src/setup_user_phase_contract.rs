//! One-command setup `scripts/setup.sh`, user phase: the phone companion profile (GitHub #400,
//! PR 2 of #362; ADR 2026-10-15 "Setup User Phase: Phone Companion Profile With Default-On
//! Features"; spec `AI/architect_spec_setup_user_phase.md`; rows SET20-SET39).
//!
//! Like `setup_contract.rs` (PR 1, not edited here), the behavioral contracts run the real
//! script without root against a fake root and a fake HOME, in a fake checkout whose helper
//! scripts are stubs, with a restricted `PATH`: stub commands first, then symlinks to a fixed
//! set of harmless tools. No real `sudo`, package manager, `systemctl`, `loginctl`, `cargo`,
//! `soos-remote` or `tailscale` is reachable. This file has its own harness so the PR 1
//! contract file stays byte-identical.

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
const INSTALL_REMOTE: &str = "scripts/install_remote.sh";
const LOGIN: &str = "owner.login@example.com";
const RP_ID: &str = "pc.tail1234.ts.net";
const REMOTE_MARKER: &str =
    "# Managed by scripts/setup.sh (soos-setup): re-running setup rewrites this file.";

/// The eight boolean keys, in the order setup writes them.
const BOOL_KEYS: [&str; 8] = [
    "allow_funnel",
    "allow_unlock",
    "password_alerts",
    "push_notifications",
    "offline_alerts",
    "camera_view",
    "camera_view_funnel",
    "ring",
];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read_repo(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// The script without comment-only lines.
fn code_of(rel: &str) -> String {
    read_repo(rel)
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// True when byte offset `pos` of `line` is inside a quoted string (odd number of `"` or `'`
/// before it), the rule of the migrated SET3 contract.
fn quoted_at(line: &str, pos: usize) -> bool {
    let before = &line[..pos];
    before.matches('"').count() % 2 == 1 || before.matches('\'').count() % 2 == 1
}

// ---------------------------------------------------------------------------
// Static contracts
// ---------------------------------------------------------------------------

/// SET20: the user-phase constants, the commands setup may only print (never run), and the
/// prompts that never appear with `--yes`.
#[test]
fn test_set_u1_static_rules_of_the_user_phase() {
    let text = read_repo(SETUP);
    for constant in [
        "readonly EXIT_COMPANION=5",
        "readonly MIN_TAILSCALE_VERSION=\"1.102.4\"",
        "readonly MAX_REMOTE_CONFIG_BYTES=16384",
        "readonly MAX_DAEMON_TOML_SCAN_BYTES=65536",
        "readonly MAX_LOGIN_LEN=254",
        "readonly MAX_HOST_LEN=253",
        "readonly COMPANION_SETTLE_S=2",
    ] {
        assert!(
            text.lines().any(|l| l.trim() == constant),
            "setup.sh must declare `{constant}`"
        );
    }
    assert!(
        text.contains(REMOTE_MARKER),
        "setup.sh must write the managed remote.toml marker"
    );
    let code = code_of(SETUP);
    // Printed only, never executed: every occurrence sits inside a quoted message.
    // Migration M16 (owner decision OD-Q3 of 2026-10-23, approved): `enroll-code` left this
    // list; its one executed call is checked below.
    for needle in [
        "usermod",
        "enable-linger",
        "tailscale serve",
        "tailscale funnel",
    ] {
        for line in code.lines() {
            let mut from = 0;
            while let Some(found) = line[from..].find(needle) {
                let pos = from + found;
                assert!(
                    quoted_at(line, pos),
                    "`{needle}` may only be printed inside a quoted message: {line}"
                );
                from = pos + needle.len();
            }
        }
    }
    for forbidden in [
        "tailscale status",
        "tailscale up",
        "tailscale set",
        "--http",
    ] {
        assert!(
            !code.contains(forbidden),
            "setup.sh must never contain `{forbidden}`"
        );
    }
    // M16, amended by the owner decision of 2026-12-13 (GitHub #707/#735): old "exactly one
    // executed `enroll-code` call, in show_enroll_code" -> new "`enroll-code` is only printed;
    // exactly one executed `soos-remote phone` call (the pairing QR code), in
    // show_phone_pairing", guarded by the interactive, local-seat, companion-ok and
    // serve-active checks, with no redirection, pipe or substitution on its line.
    for line in code.lines() {
        let mut from = 0;
        while let Some(found) = line[from..].find("enroll-code") {
            let pos = from + found;
            assert!(
                quoted_at(line, pos),
                "`enroll-code` may only be printed inside a quoted message: {line}"
            );
            from = pos + "enroll-code".len();
        }
    }
    let executed: Vec<&str> = code
        .lines()
        .filter(|line| line.contains("/soos-remote\" phone"))
        .collect();
    assert_eq!(executed.len(), 1, "one executed phone call: {executed:?}");
    let call = executed[0];
    assert_eq!(call.trim(), "if ! \"${BIN_DIR}/soos-remote\" phone; then");
    for bad in ["|", ">", "<", "$(", "`"] {
        assert!(
            !call.contains(bad),
            "the QR code reaches the terminal directly: {call}"
        );
    }
    assert!(
        !text.contains("show_enroll_code"),
        "replaced by show_phone_pairing"
    );
    let start = text
        .find("\nshow_phone_pairing() {")
        .expect("show_phone_pairing");
    let end = text[start + 1..].find("\n}\n").unwrap() + start + 1;
    let body = &text[start..end];
    assert!(
        body.contains(call.trim()),
        "the call is inside show_phone_pairing"
    );
    for guard in [
        "\"${INTERACTIVE}\" == true",
        "\"${LOCAL_SEAT}\" == true",
        "\"${COMPANION_OK}\" == true",
        "\"${TSD_HANDLER}\" == ours",
    ] {
        assert!(body.contains(guard), "show_phone_pairing checks {guard}");
    }
    // Prompts only in an interactive run (never with --yes or --dry-run).
    let prompts: Vec<&str> = code.lines().filter(|l| l.contains("read -r -p")).collect();
    assert!(
        prompts.len() >= 3,
        "plan confirmation, login and node name prompts"
    );
    assert!(
        code.contains("INTERACTIVE=true"),
        "the companion prompts are guarded by an INTERACTIVE decision"
    );
}

/// SET35 (static half): `install_remote.sh` copies the binaries from the cargo target directory
/// cargo really used (`CARGO_TARGET_DIR`, relative values against the checkout).
#[test]
fn test_set_u2_install_remote_honours_cargo_target_dir_statically() {
    let code = code_of(INSTALL_REMOTE);
    assert!(
        code.contains("CARGO_TARGET_DIR"),
        "install_remote.sh must resolve CARGO_TARGET_DIR"
    );
    assert!(
        !code.contains("\"${REPO_ROOT}/target/release/soos-remote\""),
        "install_remote.sh must not hard-code <repo>/target/release"
    );
}

// ---------------------------------------------------------------------------
// Behavioral harness
// ---------------------------------------------------------------------------

const SAFE_TOOLS: &[&str] = &[
    "bash", "env", "cat", "cp", "mv", "rm", "mkdir", "chmod", "sed", "grep", "head", "tail", "tr",
    "cut", "sort", "wc", "stat", "touch", "find", "mktemp", "dirname", "basename", "cmp",
    "install", "timeout", "ln", "readlink", "uname", "ls", "rmdir", "sleep", "tee", "date",
    "realpath", "printf", "true", "false", "od", "cksum",
];

/// Logs `uid=<0|1000> <name> <args>` (role label, see `setup_contract.rs`).
const STUB_PROLOGUE: &str = r#"
__uid=1000
[[ "${STUB_AS_ROOT:-0}" == 1 ]] && __uid=0
printf 'uid=%s %s\n' "${__uid}" "$(basename "$0") $*" >> "${STUB_LOG}"
"#;

/// `env_reset`: only PATH, LC_ALL, root's HOME, the STUB_* and sudo variables reach the command.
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
    "-u root") echo 0 ;;
    "-nG alice")
        g="alice ${STUB_EXTRA_GROUPS:-}"
        [[ -e "${STUB_STATE}/in_group" ]] && g="${g} soos"
        echo "${g}" ;;
    *) exit 1 ;;
esac
"#;

const STUB_GETENT: &str = r#"
case "$*" in
    "group soos") [[ -e "${STUB_STATE}/group_soos" ]] && echo "soos:x:964:alice" || exit 2 ;;
    "passwd alice"|"passwd ${STUB_UID}") echo "alice:x:${STUB_UID}:${STUB_UID}:Alice:${STUB_HOME}:/bin/bash" ;;
    "passwd root"|"passwd 0") echo "root:x:0:0:root:/root:/bin/bash" ;;
    *) exit 2 ;;
esac
"#;

const STUB_LOGINCTL: &str = r#"
case "${1:-}" in
    show-user) echo "Display=c2"; exit 0 ;;
    show-session) echo "Remote=no"; echo "Seat=seat0" ;;
    *) exit 1 ;;
esac
"#;

/// System units keep the PR 1 behaviour; `--user` units have their own state files
/// (`user_<unit>_enabled`, `user_<unit>_active`). `STUB_USER_START_RC` fails every user start.
/// `STUB_USER_DIE_UNIT` names a user unit that stops right after this run starts or restarts it
/// (`is-active` then answers 3); `STUB_SYSTEM_OFF_UNIT` names a system unit the owner disabled
/// and stopped (`is-active` 3, `is-enabled` 1), for the push sender socket (ADR 2026-10-23).
const STUB_SYSTEMCTL: &str = r#"
if [[ "${1:-}" == "--user" ]]; then
    shift
    verb="${1:-}"
    shift || true
    # The user manager's environment (GitHub #533): by default the caller's HOME and
    # XDG_CONFIG_HOME; STUB_MANAGER_ENV replaces the output, STUB_MANAGER_ENV_RC fails it.
    if [[ "${verb}" == show-environment ]]; then
        [[ "${STUB_MANAGER_ENV_RC:-0}" == 0 ]] || exit "${STUB_MANAGER_ENV_RC}"
        if [[ -n "${STUB_MANAGER_ENV+x}" ]]; then
            printf '%b' "${STUB_MANAGER_ENV}"
        else
            printf 'HOME=%s\n' "${HOME}"
            [[ -z "${XDG_CONFIG_HOME:-}" ]] || printf 'XDG_CONFIG_HOME=%s\n' "${XDG_CONFIG_HOME}"
        fi
        exit 0
    fi
    units=()
    now=0
    for a in "$@"; do
        case "$a" in
            --now) now=1 ;;
            --quiet|-q) ;;
            *) units+=("$a") ;;
        esac
    done
    rc=0
    for u in "${units[@]}"; do
        if [[ "${u}" == "${STUB_USER_FAIL_UNIT:-}" ]]; then
            case "${verb}" in enable|start|restart) exit 1 ;; esac
        fi
        if [[ "${u}" == "${STUB_USER_DIE_UNIT:-}" ]]; then
            case "${verb}" in
                start|restart) touch "${STUB_STATE}/user_${u}_died" ;;
                enable) (( now )) && touch "${STUB_STATE}/user_${u}_died" ;;
            esac
        fi
        case "${verb}" in
            is-enabled) [[ -e "${STUB_STATE}/user_${u}_enabled" ]] || rc=1 ;;
            is-active)
                if [[ -e "${STUB_STATE}/user_${u}_died" ]]; then
                    rc=3
                else
                    [[ -e "${STUB_STATE}/user_${u}_active" ]] || rc=3
                fi ;;
            enable)
                touch "${STUB_STATE}/user_${u}_enabled"
                if (( now )); then
                    [[ "${STUB_USER_START_RC:-0}" == 0 ]] || exit "${STUB_USER_START_RC}"
                    touch "${STUB_STATE}/user_${u}_active"
                fi ;;
            disable)
                rm -f "${STUB_STATE}/user_${u}_enabled"
                (( now )) && rm -f "${STUB_STATE}/user_${u}_active" ;;
            start|restart)
                [[ "${STUB_USER_START_RC:-0}" == 0 ]] || exit "${STUB_USER_START_RC}"
                touch "${STUB_STATE}/user_${u}_active" ;;
            try-restart) ;;
            stop) rm -f "${STUB_STATE}/user_${u}_active" ;;
        esac
    done
    exit "${rc}"
fi
if [[ -n "${STUB_SYSTEM_OFF_UNIT:-}" && " $* " == *" ${STUB_SYSTEM_OFF_UNIT} "* ]]; then
    case "${1:-}" in
        is-active) exit 3 ;;
        is-enabled) exit 1 ;;
    esac
fi
case "${1:-}" in
    is-enabled) [[ -e "${STUB_STATE}/unit_enabled" ]] ;;
    is-active) [[ -e "${STUB_STATE}/unit_active" ]] ;;
    stop) rm -f "${STUB_STATE}/unit_active" ;;
    start|restart) touch "${STUB_STATE}/unit_active" ;;
    *) exit 0 ;;
esac
"#;

const STUB_PACMAN: &str = r#"
case "${1:-}" in
    -Q)
        shift
        rc=0
        for p in "$@"; do
            if [[ -e "${STUB_STATE}/pkg_${p}" ]]; then echo "${p} 1.0-1"; else rc=1; fi
        done
        exit "${rc}" ;;
    -S) for p in "$@"; do [[ "$p" == -* ]] || touch "${STUB_STATE}/pkg_${p}"; done ;;
    *) exit 1 ;;
esac
"#;

/// The build writes the face binaries and the two companion binaries (fake programs copied from
/// the fakes directory) into `$CARGO_TARGET_DIR/release`.
const STUB_CARGO: &str = r#"
printf 'cargo-env CARGO_TARGET_DIR=%s\n' "${CARGO_TARGET_DIR:-}" >> "${STUB_LOG}"
out="${CARGO_TARGET_DIR:?}/release"
mkdir -p "${out}"
printf 'daemon\n' > "${out}/soos-daemon"
cp "${STUB_FAKES}/soos-admin" "${out}/soos-admin"
cp "${STUB_FAKES}/soos-enroll" "${out}/soos-enroll"
cp "${STUB_FAKES}/soos-remote" "${out}/soos-remote"
cp "${STUB_FAKES}/soos-push-sender" "${out}/soos-push-sender"
printf 'gui\n' > "${out}/soos"
printf 'pam\n' > "${out}/libpam_soos.so"
chmod 0755 "${out}/soos-daemon" "${out}/soos-admin" "${out}/soos-enroll" "${out}/soos" \
    "${out}/soos-remote" "${out}/soos-push-sender"
"#;

const STUB_GPASSWD: &str = r#"
rm -f "${STUB_STATE}/in_group"
"#;

const STUB_LOG_ONLY: &str = "\nexit 0\n";

const STUB_TAILSCALE: &str = r#"
[[ "${1:-}" == version ]] && printf '%s\n  tailscale commit: stub\n' "${STUB_TS_VERSION:-1.102.4}"
exit 0
"#;

const FAKE_SOOS_ADMIN: &str = r#"
case "${1:-}" in
    add-user) touch "${STUB_STATE}/in_group" ;;
    camera) echo "selected: /dev/video0 (stub)" ;;
    *) exit 0 ;;
esac
"#;

const FAKE_SOOS_ENROLL: &str = r#"
if [[ -e "${STUB_STATE}/unit_active" ]]; then exit 1; fi
dir=""
while [[ $# -gt 0 ]]; do
    case "$1" in --biometrics-dir) dir="$2"; shift 2 ;; *) shift ;; esac
done
[[ -n "${dir}" ]] || exit 64
mkdir -p "${dir}"
touch "${dir}/${STUB_UID}.cbor.enc"
"#;

/// Fake `soos-remote`: `--config <path> passkeys list` validates the prerequisites the real
/// service enforces (exit 78) and prints no identity; `STUB_REMOTE_RC` forces a status.
const FAKE_SOOS_REMOTE: &str = r#"
cfg=""
[[ "${1:-}" == "--config" ]] && cfg="${2:-}"
[[ "${STUB_REMOTE_RC:-0}" == 0 ]] || exit "${STUB_REMOTE_RC}"
[[ -f "${cfg}" ]] || exit 78
mode="$(stat -c '%a' "${cfg}")"
[[ "${mode}" == 600 ]] || exit 78
has() { grep -qx "$1" "${cfg}"; }
grep -q '^allowed_logins = \["[^"]' "${cfg}" || exit 78
grep -q '^rp_id = "' "${cfg}" || exit 78
if has 'offline_alerts = true'; then has 'push_notifications = true' || exit 78; fi
if has 'push_notifications = true'; then has 'password_alerts = true' || exit 78; fi
if has 'camera_view_funnel = true'; then
    has 'camera_view = true' || exit 78
    has 'allow_funnel = true' || exit 78
fi
echo "No passkey registered."
"#;

const FAKE_PUSH_SENDER: &str = "\nexit 0\n";

const STUB_INSTALL_SH: &str = r#"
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
"#;

/// Stub of `scripts/install_remote.sh` with the real contract: refuses root, installs the
/// `soos-remote` binary from `$CARGO_TARGET_DIR/release` and its unit (the legacy push sender
/// user unit is retired, GitHub #752), writes the template only when the configuration is
/// absent, never enables a unit. `STUB_INSTALL_REMOTE_RC` fails it.
const STUB_INSTALL_REMOTE: &str = r#"
[[ "${STUB_AS_ROOT:-0}" == 1 ]] && exit 1
[[ "${STUB_INSTALL_REMOTE_RC:-0}" == 0 ]] || exit "${STUB_INSTALL_REMOTE_RC}"
printf 'install-remote-env CARGO_TARGET_DIR=%s HOME=%s\n' "${CARGO_TARGET_DIR:-}" "${HOME:-}" >> "${STUB_LOG}"
repo="$(cd "$(dirname "$0")/.." && pwd)"
conf="${XDG_CONFIG_HOME:-$HOME/.config}"
install -Dm755 "${CARGO_TARGET_DIR:?}/release/soos-remote" "${HOME}/.local/bin/soos-remote"
install -Dm644 "${repo}/packaging/soos-remote.service" "${conf}/systemd/user/soos-remote.service"
# The drop-in that pins the binary and the configuration (GitHub #533); STUB_DROPIN_CONFIG
# writes another configuration path into it.
dropin="${conf}/systemd/user/soos-remote.service.d/soos-config-path.conf"
mkdir -p "${dropin%/*}"
printf '# Managed by scripts/install_remote.sh and scripts/setup.sh (GitHub #533): pins the binary and\n# the configuration this unit runs to the paths the installer resolved and setup validated.\n[Service]\nExecStart=\nExecStart=%s --config %s\n' \
    "${HOME}/.local/bin/soos-remote" "${STUB_DROPIN_CONFIG:-${conf}/soos/remote.toml}" > "${dropin}"
if [[ ! -e "${conf}/soos/remote.toml" ]]; then
    umask 077
    mkdir -p "${conf}/soos"
    printf '# template\nallowed_logins = []\n' > "${conf}/soos/remote.toml"
fi
"#;

const STUB_RUSTUP_SH: &str = "\nexit 0\n";

/// `STUB_READY_FAIL_ONCE=1` fails only the first readiness check of a run.
const STUB_READY_SH: &str = r#"
if [[ "${STUB_READY_FAIL_ONCE:-0}" == 1 && ! -e "${STUB_STATE}/ready_failed_once" ]]; then
    touch "${STUB_STATE}/ready_failed_once"
    exit 1
fi
exit "${STUB_READY_RC:-0}"
"#;

const STUB_MODELS_SH: &str = r#"
[[ " $* " == *" --check-only "* ]] || exit 64
exit 0
"#;

const ARCH_OS_RELEASE: &str =
    "NAME=\"Arch Linux\"\nPRETTY_NAME=\"Arch Linux\"\nID=arch\nBUILD_ID=rolling\n";

struct Harness {
    dir: PathBuf,
    repo: PathBuf,
    root: PathBuf,
    home: PathBuf,
    runtime: PathBuf,
    state: PathBuf,
    log: PathBuf,
    env: Vec<(String, String)>,
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn real_uid() -> String {
    let out = Command::new("id").arg("-u").output().expect("run id -u");
    let uid = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(
        !uid.is_empty() && uid.bytes().all(|b| b.is_ascii_digit()),
        "numeric uid expected: {uid:?}"
    );
    assert_ne!(uid, "0", "the setup contract runs as a normal user");
    uid
}

fn bash_path() -> PathBuf {
    ["/usr/bin/bash", "/bin/bash"]
        .iter()
        .map(PathBuf::from)
        .find(|p| is_executable(p))
        .expect("bash available")
}

fn write_exec(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, body).expect("write stub");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod stub");
}

/// Creates `dir` with mode 0755 whatever the umask: setup.sh refuses a group-writable
/// configuration directory.
fn create_config_dir(dir: &Path) {
    fs::create_dir_all(dir).expect("config dir");
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).expect("config dir mode");
}

fn mode_of(path: &Path) -> u32 {
    fs::symlink_metadata(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .permissions()
        .mode()
        & 0o7777
}

/// Packages of the three groups, from the real `check_build_deps.sh`.
fn print_packages(group: &str) -> Vec<String> {
    let out = Command::new("bash")
        .arg(workspace_root().join("scripts/check_build_deps.sh"))
        .args(["--distro", "arch", "--print-packages", group])
        .output()
        .expect("run check_build_deps.sh");
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

impl Harness {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("soos_setup_user_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        let stubs = dir.join("stubs");
        let tools = dir.join("tools");
        let fakes = dir.join("fakes");
        let root = dir.join("root");
        let home = dir.join("home/alice");
        let runtime = dir.join("runtime");
        let state = dir.join("stub_state");
        let log = dir.join("stub.log");
        for d in [
            &repo, &stubs, &tools, &fakes, &root, &home, &runtime, &state,
        ] {
            fs::create_dir_all(d).expect("mkdir");
        }
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).expect("runtime");
        fs::create_dir_all(dir.join("tmp")).expect("tmp");
        fs::write(&log, "").expect("log");

        let real = workspace_root();
        for rel in [
            "scripts/setup.sh",
            "scripts/check_build_deps.sh",
            "scripts/pam_stack_probe.sh",
            "scripts/provision_master_key.sh",
            // Harness wiring M3 (spec section 12.2, category S): the exposure helper.
            "scripts/setup_exposure.sh",
            "packaging/soos-daemon.service",
            "packaging/soos-remote.service",
            "packaging/pam/arch/system-auth.snippet",
            "models/manifest.toml",
        ] {
            let dst = repo.join(rel);
            fs::create_dir_all(dst.parent().expect("parent")).expect("mkdir");
            fs::copy(real.join(rel), &dst).expect("copy repo file");
        }
        let bash = bash_path();
        let shebang = format!("#!{}\n", bash.display());
        let uid = real_uid();
        let baked = format!(
            ": \"${{STUB_LOG:={}}}\" \"${{STUB_STATE:={}}}\" \"${{STUB_HOME:={}}}\" \"${{STUB_FAKES:={}}}\" \"${{STUB_UID:={uid}}}\"\nexport STUB_LOG STUB_STATE STUB_HOME STUB_FAKES STUB_UID\n",
            log.display(),
            state.display(),
            home.display(),
            fakes.display()
        );
        let stub = |body: &str| format!("{shebang}{baked}{STUB_PROLOGUE}{body}");
        for (rel, body) in [
            ("scripts/install.sh", STUB_INSTALL_SH),
            ("scripts/install_rustup.sh", STUB_RUSTUP_SH),
            ("scripts/wait_daemon_ready.sh", STUB_READY_SH),
            ("scripts/download_models.sh", STUB_MODELS_SH),
            ("scripts/install_remote.sh", STUB_INSTALL_REMOTE),
        ] {
            write_exec(&repo.join(rel), &stub(body));
        }
        for (name, body) in [
            ("sudo", STUB_SUDO),
            ("runuser", STUB_RUNUSER),
            ("loginctl", STUB_LOGINCTL),
            ("systemctl", STUB_SYSTEMCTL),
            ("pacman", STUB_PACMAN),
            ("cargo", STUB_CARGO),
            ("gpasswd", STUB_GPASSWD),
            ("tailscale", STUB_TAILSCALE),
            ("usermod", STUB_LOG_ONLY),
            ("pam-auth-update", STUB_LOG_ONLY),
            ("authselect", STUB_LOG_ONLY),
            ("curl", STUB_LOG_ONLY),
            // Harness wiring M3 (spec §12.2): the companion package group's tools are present
            // and inert (setup.sh never runs them in PR A).
            ("jq", STUB_LOG_ONLY),
            ("dig", STUB_LOG_ONLY),
        ] {
            write_exec(&stubs.join(name), &stub(body));
        }
        write_exec(&stubs.join("id"), &format!("{shebang}{baked}{STUB_ID}"));
        write_exec(
            &stubs.join("getent"),
            &format!("{shebang}{baked}{STUB_GETENT}"),
        );
        write_exec(&fakes.join("soos-admin"), &stub(FAKE_SOOS_ADMIN));
        write_exec(&fakes.join("soos-enroll"), &stub(FAKE_SOOS_ENROLL));
        write_exec(&fakes.join("soos-remote"), &stub(FAKE_SOOS_REMOTE));
        write_exec(&fakes.join("soos-push-sender"), &stub(FAKE_PUSH_SENDER));

        let path_var = std::env::var_os("PATH").expect("PATH");
        for tool in SAFE_TOOLS {
            if let Some(found) = std::env::split_paths(&path_var)
                .map(|d| d.join(tool))
                .find(|p| is_executable(p))
            {
                std::os::unix::fs::symlink(&found, tools.join(tool)).expect("symlink tool");
            }
        }

        fs::create_dir_all(root.join("run/systemd/system")).expect("systemd dir");
        fs::create_dir_all(root.join("etc/systemd/system")).expect("unit dir");
        fs::create_dir_all(dir.join("roothome")).expect("root home");
        fs::write(root.join("etc/os-release"), ARCH_OS_RELEASE).expect("os-release");
        // Harness wiring M3: the companion group is installed like the other groups.
        for group in ["build", "models", "gui", "companion"] {
            for p in print_packages(group) {
                fs::write(state.join(format!("pkg_{p}")), "").expect("pkg");
            }
        }

        let path = format!("{}:{}", stubs.display(), tools.display());
        let env = vec![
            ("PATH".to_string(), path),
            ("HOME".to_string(), home.display().to_string()),
            ("LC_ALL".to_string(), "C".to_string()),
            ("TMPDIR".to_string(), dir.join("tmp").display().to_string()),
            ("XDG_RUNTIME_DIR".to_string(), runtime.display().to_string()),
            ("STUB_LOG".to_string(), log.display().to_string()),
            ("STUB_STATE".to_string(), state.display().to_string()),
            ("STUB_HOME".to_string(), home.display().to_string()),
            ("STUB_FAKES".to_string(), fakes.display().to_string()),
            ("STUB_UID".to_string(), uid),
            (
                "STUB_ROOT_HOME".to_string(),
                dir.join("roothome").display().to_string(),
            ),
        ];
        Self {
            dir,
            repo,
            root,
            home,
            runtime,
            state,
            log,
            env,
        }
    }

    fn set_env(&mut self, key: &str, value: &str) {
        self.env.retain(|(k, _)| k != key);
        self.env.push((key.to_string(), value.to_string()));
    }

    fn unset_env(&mut self, key: &str) {
        self.env.retain(|(k, _)| k != key);
    }

    fn run(&self, args: &[&str]) -> Output {
        fs::write(&self.log, "").expect("reset log");
        let root = |rel: &str| self.root.join(rel).display().to_string();
        let mut cmd = Command::new(bash_path());
        cmd.arg(self.repo.join(SETUP))
            .args([
                "--prefix".to_string(),
                root("usr"),
                "--sysconfdir".to_string(),
                root("etc"),
                "--localstatedir".to_string(),
                root("var"),
                "--runstatedir".to_string(),
                root("run"),
                "--pam-dir".to_string(),
                root("usr/lib/security"),
            ])
            .args(args)
            .current_dir(&self.dir)
            .env_clear()
            .stdin(Stdio::null());
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        cmd.output().expect("run setup.sh")
    }

    /// `--yes` plus the Tailscale login and node name.
    fn run_companion(&self, extra: &[&str]) -> Output {
        let mut args = vec!["--yes", "--tailscale-login", LOGIN, "--rp-id", RP_ID];
        args.extend_from_slice(extra);
        self.run(&args)
    }

    fn log_lines(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .expect("read log")
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn remote_toml(&self) -> PathBuf {
        self.home.join(".config/soos/remote.toml")
    }

    fn daemon_toml(&self) -> PathBuf {
        self.root.join("etc/soos/daemon.toml")
    }

    fn user_unit(&self, unit: &str, what: &str) -> bool {
        self.state.join(format!("user_{unit}_{what}")).exists()
    }

    /// Whole-tree snapshot (type, mode, content) of the fake root, HOME, runtime directory,
    /// checkout and temporary directory.
    fn snapshot(&self) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        for base in [
            &self.root,
            &self.home,
            &self.runtime,
            &self.repo,
            &self.dir.join("tmp"),
        ] {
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

fn find_line(lines: &[String], needles: &[&str]) -> usize {
    lines
        .iter()
        .position(|l| needles.iter().all(|n| l.contains(n)))
        .unwrap_or_else(|| panic!("no log line with {needles:?} in:\n{}", lines.join("\n")))
}

fn has_line(lines: &[String], needles: &[&str]) -> bool {
    lines.iter().any(|l| needles.iter().all(|n| l.contains(n)))
}

/// Read-only log lines (a run that must change nothing may produce only these).
fn is_read_only_call(line: &str) -> bool {
    let words: Vec<&str> = line.split_whitespace().collect();
    let cmd = words.get(1).copied().unwrap_or("");
    let arg = words.get(2).copied().unwrap_or("");
    let arg2 = words.get(3).copied().unwrap_or("");
    match cmd {
        "loginctl" => arg == "show-session" || arg == "show-user",
        "pacman" => arg == "-Q",
        "systemctl" => {
            arg == "is-enabled"
                || arg == "is-active"
                || (arg == "--user"
                    && (arg2 == "is-enabled" || arg2 == "is-active" || arg2 == "show-environment"))
        }
        // Migration M6 (approved 2026-10-23): the helper's read-only detection queries.
        "tailscale" => {
            let rest = words.get(3..).map(|w| w.join(" ")).unwrap_or_default();
            arg == "version"
                || (arg == "status" && rest == "--json --peers=false")
                || (arg == "serve" && rest == "status --json")
        }
        "download_models.sh" => line.contains(" --check-only"),
        _ => false,
    }
}

/// Migration M7 (approved 2026-10-23) and M15: Tailscale calls only from the STX-S1
/// allow-list; `curl` only as a uid-1000 probe of the node or the pinned repository key
/// download; no PAM tool, `usermod` or linger change.
fn assert_no_forbidden_calls(lines: &[String]) {
    for line in lines {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.get(1) == Some(&"tailscale") {
            assert!(
                crate::setup_exposure_contract::tailscale_sequence_allowed(&words[2..]),
                "a Tailscale call outside the STX-S1 allow-list: {line}"
            );
        }
        if words.get(1) == Some(&"curl") {
            let user = words.first() == Some(&"uid=1000");
            let probe = line.contains("--resolve") && line.contains(&format!("https://{RP_ID}/"));
            let key = line.contains("--proto =https --proto-redir =https")
                && ((line.contains(" https://pkgs.tailscale.com/stable/ubuntu/")
                    || line.contains(" https://pkgs.tailscale.com/stable/debian/"))
                    && line.ends_with(".noarmor.gpg")
                    || line.ends_with(" https://pkgs.tailscale.com/stable/fedora/repo.gpg"));
            assert!(
                user && (probe || key),
                "curl only as the user's probe or key download: {line}"
            );
        }
        for forbidden in ["pam-auth-update", "authselect", "usermod"] {
            assert_ne!(
                words.get(1),
                Some(&forbidden),
                "setup.sh must never run {forbidden}: {line}"
            );
        }
        assert!(
            !line.contains("enable-linger"),
            "setup.sh must never enable linger: {line}"
        );
    }
}

/// The managed `remote.toml` setup renders for these boolean values (in `BOOL_KEYS` order).
fn managed_remote(values: [bool; 8]) -> String {
    let mut s = String::new();
    s.push_str(REMOTE_MARKER);
    s.push('\n');
    s.push_str(
        "# A feature turned off later (for example in the soos desktop app feature tour) stays off until\n",
    );
    s.push_str("# setup runs with its --<feature> on flag. Reference: Docs/REMOTE_COMPANION.md section 5.\n");
    s.push_str(&format!("allowed_logins = [\"{LOGIN}\"]\n"));
    s.push_str(&format!("rp_id = \"{RP_ID}\"\n"));
    for (key, value) in BOOL_KEYS.iter().zip(values) {
        s.push_str(&format!("{key} = {value}\n"));
    }
    s
}

/// Rewrites `key = true` to `key = false` like the soos-gui feature tour does.
fn gui_turn_off(path: &Path, key: &str) {
    let text = fs::read_to_string(path).expect("read remote.toml");
    let from = format!("{key} = true\n");
    assert!(text.contains(&from), "{key} must be on before the GUI edit");
    fs::write(path, text.replace(&from, &format!("{key} = false\n"))).expect("write");
}

// ---------------------------------------------------------------------------
// Behavioral contracts
// ---------------------------------------------------------------------------

/// SET21: `--help` documents every companion option and exit code 5.
#[test]
fn test_set_u3_help_documents_the_companion_options() {
    let h = Harness::new("help");
    let out = h.run(&["--help"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let help = text(&out);
    for opt in [
        "--no-remote",
        "--tailscale-login",
        "--rp-id",
        "--funnel",
        "--remote-unlock",
        "--password-alerts",
        "--push",
        "--offline-alerts",
        "--camera-view",
        "--camera-view-funnel",
    ] {
        assert!(help.contains(opt), "--help must document {opt}");
    }
    assert!(help.contains("  5 "), "--help must list exit code 5");
    assert!(h.log_lines().is_empty(), "--help must run nothing");
}

/// SET22: inconsistent or invalid companion options exit 2 before any change.
#[test]
fn test_set_u4_inconsistent_options_exit_2_without_change() {
    let mut h = Harness::new("badopts");
    let before = h.snapshot();
    for args in [
        vec!["--push", "on", "--password-alerts", "off"],
        vec!["--offline-alerts", "on", "--push", "off"],
        vec!["--offline-alerts", "on", "--password-alerts", "off"],
        vec!["--camera-view-funnel", "on", "--camera-view", "off"],
        vec!["--camera-view-funnel", "on", "--funnel", "off"],
        vec!["--no-remote", "--funnel", "on"],
        vec!["--no-remote", "--tailscale-login", LOGIN],
        vec!["--funnel", "maybe"],
        vec!["--push"],
        vec!["--tailscale-login", "bad login"],
        vec!["--tailscale-login", "a\"b@example.com"],
        vec!["--rp-id", "pc.ts.net"],
        vec!["--rp-id", "pc.example.com"],
        vec!["--rp-id", "pc..tail.ts.net"],
        vec!["--rp-id", "pc.tail1234.ts.net:443"],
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
    // A feature flag without the login and node name cannot be applied with --yes.
    for args in [
        vec!["--yes", "--funnel", "on"],
        vec!["--yes", "--tailscale-login", LOGIN],
        vec!["--yes", "--rp-id", RP_ID],
    ] {
        let out = h.run(&args);
        assert_eq!(code(&out), 2, "{args:?} must exit 2: {}", text(&out));
        assert!(text(&out).contains("--rp-id") || text(&out).contains("--tailscale-login"));
    }
    // Started as root, the companion cannot be set up: its options are refused.
    h.set_env("STUB_AS_ROOT", "1");
    h.set_env("SUDO_USER", "alice");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("without sudo"), "{}", text(&out));
    assert_eq!(before, h.snapshot(), "refused runs must write nothing");
}

/// SET23: `--dry-run` with the login and node name prints the companion plan, never the login,
/// and changes nothing.
#[test]
fn test_set_u5_dry_run_prints_the_companion_plan_without_change() {
    let h = Harness::new("dry");
    let before = h.snapshot();
    let out = h.run(&["--dry-run", "--tailscale-login", LOGIN, "--rp-id", RP_ID]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    for needle in [
        "[PLAN] companion: will run",
        "[PLAN] companion config: will run",
        "Funnel on",
        "remote unlock off",
        "camera view on",
        "push on",
        "offline alerts on",
        "[PLAN] camera view (daemon): manual (not applied)",
        "soos-daemon reads /etc/soos/daemon.toml",
        "[PLAN] companion units: will run",
        "[PLAN] tailscale: printed only",
        "Dry run",
    ] {
        assert!(t.contains(needle), "dry-run must print {needle}:\n{t}");
    }
    assert!(
        !t.contains(LOGIN),
        "the Tailscale login is never printed:\n{t}"
    );
    let lines = h.log_lines();
    assert!(
        lines.iter().all(|l| is_read_only_call(l)),
        "dry-run must only query: {lines:?}"
    );
    assert_eq!(before, h.snapshot(), "dry-run must write nothing");

    // Without the login and node name the plan says how to provide them.
    let out = h.run(&["--dry-run"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains("[PLAN] companion: skipped") && t.contains("--tailscale-login"),
        "{t}"
    );
    assert_eq!(before, h.snapshot());
}

/// SET24: a full run with the login and node name writes the default-on configuration, creates
/// the daemon `[preview]` section, installs and starts the companion as the user, and only
/// prints the Tailscale, passkey, journal and linger steps.
#[test]
fn test_set_u6_full_run_sets_up_the_default_on_companion() {
    let h = Harness::new("full");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    assert_no_forbidden_calls(&lines);
    assert_eq!(
        lines.iter().filter(|l| l.contains("uid=1000 sudo")).count(),
        1,
        "one escalation (the packages are installed): {lines:?}"
    );
    let escalate = find_line(&lines, &["uid=1000 sudo", "--system-phase"]);
    assert!(
        !lines[escalate].contains("--camera-view"),
        "the daemon side is not requested outside /etc: {}",
        lines[escalate]
    );
    assert!(
        !lines[escalate].contains(LOGIN) && !lines[escalate].contains("--rp-id"),
        "the root half never receives the companion identity: {}",
        lines[escalate]
    );

    // Daemon side: soos-daemon reads only /etc/soos/daemon.toml, so with the fake
    // --sysconfdir nothing is written, nothing restarted, and the exact change is printed.
    let uid = real_uid();
    assert!(
        !h.daemon_toml().exists(),
        "never written where the daemon does not read"
    );
    assert!(!has_line(&lines, &["systemctl restart soos-daemon"]));
    let t = text(&out);
    assert!(
        t.contains("/etc/soos/daemon.toml") && t.contains(&format!("allowed_uids = [{uid}]")),
        "the administrator change for the file the daemon reads is printed:\n{t}"
    );

    // User side: configuration, install, validation, units — all as the user.
    let remote = h.remote_toml();
    assert_eq!(
        fs::read_to_string(&remote).expect("remote.toml"),
        managed_remote([true, false, true, true, true, true, false, true])
    );
    assert_eq!(mode_of(&remote), 0o600);
    assert_eq!(mode_of(remote.parent().unwrap()), 0o700);
    let install = find_line(&lines, &["uid=1000 install_remote.sh"]);
    let env_line = &lines[find_line(&lines, &["install-remote-env"])];
    assert!(
        env_line.contains(&format!(
            "CARGO_TARGET_DIR={}",
            h.repo.join("target").display()
        )),
        "{env_line}"
    );
    let validate = find_line(&lines, &["uid=1000 soos-remote --config", "passkeys list"]);
    let enable = find_line(
        &lines,
        &["uid=1000 systemctl --user enable --now soos-remote.service"],
    );
    let sender = find_line(
        &lines,
        &[&format!(
            "uid=0 systemctl enable --now soos-push-sender@{}.socket",
            real_uid()
        )],
    );
    let system = find_line(&lines, &["uid=0 install.sh"]);
    assert!(system < install && install < validate && validate < enable);
    assert!(
        system < sender && sender < install,
        "the root half enables the sender socket between install.sh and install_remote.sh"
    );
    assert!(!has_line(&lines, &["uid=0 install_remote.sh"]));
    assert!(!has_line(&lines, &["uid=0 soos-remote"]));
    assert!(h.user_unit("soos-remote.service", "active"));
    assert!(!h.user_unit("soos-push-sender.service", "enabled"));

    let t = text(&out);
    assert!(
        !t.contains(LOGIN),
        "the Tailscale login is never printed:\n{t}"
    );
    for needle in [
        "tailscale funnel --bg unix:",
        "remote.sock",
        &format!("https://{RP_ID}"),
        "soos-remote enroll-code",
        "usermod -aG systemd-journal alice",
        "loginctl enable-linger alice",
        "[DONE] companion",
    ] {
        assert!(t.contains(needle), "output must contain {needle}:\n{t}");
    }
    assert!(h.root.join("var/lib/soos/state/setup.json").exists());
}

/// SET25: a second run (with or without the identity flags) changes nothing and reports every
/// companion step as already done; the journal group is reported when present.
#[test]
fn test_set_u7_second_run_is_idempotent() {
    let mut h = Harness::new("idem");
    let first = h.run_companion(&[]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    h.set_env("STUB_EXTRA_GROUPS", "systemd-journal");
    let before = h.snapshot();
    for args in [
        vec!["--yes", "--tailscale-login", LOGIN, "--rp-id", RP_ID],
        vec!["--yes"],
    ] {
        let out = h.run(&args);
        assert_eq!(code(&out), 0, "{args:?}: {}", text(&out));
        let lines = h.log_lines();
        for absent in [
            &["systemctl --user enable"][..],
            &["systemctl --user start"],
            &["systemctl --user restart"],
            &["systemctl --user try-restart"],
            &["systemctl restart soos-daemon"],
        ] {
            assert!(
                !has_line(&lines, absent),
                "{args:?}: second run must not run {absent:?}: {lines:?}"
            );
        }
        let t = text(&out);
        assert!(
            t.contains("[DONE] companion: already up to date"),
            "{args:?}: unchanged installed files are reported:\n{t}"
        );
        assert!(
            t.contains("[PLAN] camera view (daemon): manual (not applied)"),
            "{args:?}: the daemon side outside /etc is never reported done:\n{t}"
        );
        for phase in ["companion config", "companion units"] {
            assert!(
                t.contains(&format!("[PLAN] {phase}: already done")),
                "{args:?}: {phase} must be already done:\n{t}"
            );
        }
        assert!(
            !t.contains("usermod -aG"),
            "a member of systemd-journal gets no group hint:\n{t}"
        );
        assert_eq!(
            before,
            h.snapshot(),
            "{args:?}: second run must change nothing"
        );
    }
}

/// SET26: an explicit `false` written later (the GUI tour) is kept, with its dependents;
/// a matching `--<feature> on` turns it back on; an `on` whose prerequisite is kept off is
/// refused before any change.
#[test]
fn test_set_u8_explicit_false_is_kept_unless_its_flag_says_on() {
    let h = Harness::new("keepoff");
    let first = h.run_companion(&["--remote-unlock", "on", "--camera-view-funnel", "on"]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    gui_turn_off(&h.remote_toml(), "allow_funnel");
    gui_turn_off(&h.remote_toml(), "camera_view_funnel");
    gui_turn_off(&h.remote_toml(), "push_notifications");
    gui_turn_off(&h.remote_toml(), "offline_alerts");

    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed_remote([false, true, true, false, false, true, false, true]),
        "keys turned off later stay off"
    );
    assert!(text(&out).contains("kept off"), "{}", text(&out));

    let before = h.snapshot();
    let out = h.run(&["--yes", "--offline-alerts", "on"]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("--push on"), "{}", text(&out));
    assert_eq!(before, h.snapshot(), "a refused run writes nothing");
    let out = h.run(&["--yes", "--camera-view-funnel", "on"]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("--funnel on"), "{}", text(&out));
    assert_eq!(before, h.snapshot());

    let out = h.run(&["--yes", "--funnel", "on", "--push", "on"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed_remote([true, true, true, true, false, true, false, true]),
        "only the keys named by an on flag come back; their dependents stay as they were"
    );
    let lines = h.log_lines();
    find_line(
        &lines,
        &["uid=1000 systemctl --user restart soos-remote.service"],
    );
    let backup = h.home.join(".config/soos/remote.toml.soos-setup.bak");
    assert_eq!(
        mode_of(&backup),
        0o600,
        "the replaced file is kept as a 0600 backup"
    );
}

/// SET27: switching push or password alerts off also switches its dependents off; offline
/// alerts are never written without push; the sender unit is not enabled without push.
#[test]
fn test_set_u9_prerequisites_cascade_and_offline_needs_push() {
    let h = Harness::new("cascade");
    let out = h.run_companion(&["--push", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed_remote([true, false, true, false, false, true, false, true])
    );
    assert!(!h.user_unit("soos-push-sender.service", "enabled"));

    let h = Harness::new("cascade2");
    let out = h.run_companion(&["--password-alerts", "off", "--funnel", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed_remote([false, false, false, false, false, true, false, true])
    );
    let t = text(&out);
    assert!(
        t.contains("tailscale serve --bg unix:") && !t.contains("tailscale funnel --bg"),
        "without Funnel the tailnet command is printed:\n{t}"
    );

    let h = Harness::new("cascade3");
    let out = h.run_companion(&["--camera-view", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed_remote([true, false, true, true, true, false, false, true])
    );
    assert!(
        !h.daemon_toml().exists(),
        "no daemon side without the camera view"
    );
    assert!(!has_line(&h.log_lines(), &["--camera-view on"]));
}

/// SET28: without the login and node name a `--yes` run skips the companion with the exact
/// steps and touches nothing of it; `--no-remote` skips it silently.
#[test]
fn test_set_u10_without_identity_the_companion_is_skipped() {
    let h = Harness::new("noid");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains("--tailscale-login") && t.contains("--rp-id"),
        "the re-run command is printed:\n{t}"
    );
    assert!(
        t.contains("Phone companion: skipped ("),
        "the skip reason is repeated after the run:\n{t}"
    );
    let lines = h.log_lines();
    assert!(!has_line(&lines, &["install_remote.sh"]));
    assert!(!has_line(&lines, &["systemctl --user"]));
    assert!(!has_line(&lines, &["--camera-view"]));
    assert!(!h.home.join(".config").exists());
    assert!(!h.daemon_toml().exists());

    let h = Harness::new("noremote");
    let out = h.run_companion(&["--no-remote"]);
    assert_eq!(
        code(&out),
        2,
        "--no-remote with companion options: {}",
        text(&out)
    );
    let out = h.run(&["--yes", "--no-remote"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("[PLAN] companion: skipped (--no-remote)"));
    assert!(!h.home.join(".config").exists());
}

/// SET29: started as root, the companion is skipped with the command to run as the user; the
/// root start never writes under the user's HOME.
#[test]
fn test_set_u11_root_start_skips_the_companion() {
    let mut h = Harness::new("root");
    h.set_env("STUB_AS_ROOT", "1");
    h.set_env("SUDO_USER", "alice");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains("[PLAN] companion: skipped") && t.contains("without sudo"),
        "{t}"
    );
    assert!(!h.home.join(".config").exists());
    assert!(!h.home.join(".local").exists());
    assert!(!h.daemon_toml().exists());
    assert!(!has_line(&h.log_lines(), &["install_remote.sh"]));
}

/// SET30: the untouched `install_remote.sh` template is replaced (backup kept); a user-managed
/// file is never edited and the companion options are then refused.
#[test]
fn test_set_u12_template_replaced_user_file_untouched() {
    let h = Harness::new("template");
    let dir = h.home.join(".config/soos");
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let template = "# soos-remote configuration\n#\n# comment\nallowed_logins = []\n\n# allow_funnel = false\n";
    fs::write(h.remote_toml(), template).unwrap();
    fs::set_permissions(h.remote_toml(), fs::Permissions::from_mode(0o600)).unwrap();
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed_remote([true, false, true, true, true, true, false, true])
    );
    let backup = dir.join("remote.toml.soos-setup.bak");
    assert_eq!(fs::read_to_string(&backup).unwrap(), template);
    assert_eq!(mode_of(&backup), 0o600);

    // M1 (owner-approved 2026-10-23, spec §12.2): with the identity options a user file is
    // saved as exactly one remote.toml.bak-<UTC> (0600, byte-equal) and replaced by the managed
    // file; its explicit `allow_funnel = false` is kept and forces camera_view_funnel off.
    let backups_of = |dir: &Path| -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("remote.toml.bak-"))
            })
            .collect()
    };
    let h = Harness::new("userfile");
    let dir = h.home.join(".config/soos");
    create_config_dir(&dir);
    let mine = "allowed_logins = [\"me@example.com\"]\nrp_id = \"pc.tail1234.ts.net\"\nallow_funnel = false\n";
    fs::write(h.remote_toml(), mine).unwrap();
    fs::set_permissions(h.remote_toml(), fs::Permissions::from_mode(0o600)).unwrap();
    let out = h.run_companion(&[]);
    assert_eq!(
        code(&out),
        0,
        "options with a user-managed file: {}",
        text(&out)
    );
    let backups = backups_of(&dir);
    assert_eq!(backups.len(), 1, "exactly one backup: {backups:?}");
    let name = backups[0]
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let stamp = name.trim_start_matches("remote.toml.bak-");
    assert!(
        stamp.len() == 16
            && stamp.as_bytes()[8] == b'T'
            && stamp.ends_with('Z')
            && stamp[..8].bytes().all(|b| b.is_ascii_digit())
            && stamp[9..15].bytes().all(|b| b.is_ascii_digit()),
        "remote.toml.bak-<YYYYmmddTHHMMSSZ>: {name}"
    );
    assert_eq!(fs::read_to_string(&backups[0]).unwrap(), mine);
    assert_eq!(mode_of(&backups[0]), 0o600);
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed_remote([false, false, true, true, true, true, false, true])
    );
    assert!(!has_line(&h.log_lines(), &["funnel --bg"]));

    // M2: without options the identity comes from the file itself: backed up and managed with
    // the same vector, units enabled, no Tailscale change command.
    let h = Harness::new("userfile2");
    let dir = h.home.join(".config/soos");
    create_config_dir(&dir);
    fs::write(h.remote_toml(), mine).unwrap();
    fs::set_permissions(h.remote_toml(), fs::Permissions::from_mode(0o600)).unwrap();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed_remote([false, false, true, true, true, true, false, true])
            .replace(LOGIN, "me@example.com")
    );
    assert_eq!(backups_of(&dir).len(), 1);
    let t = text(&out);
    assert!(t.contains("[PLAN] companion config: back up"), "{t}");
    let lines = h.log_lines();
    assert!(has_line(&lines, &["systemctl --user enable"]));
    assert!(
        lines.iter().all(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            // Migration M7: the detection's read-only status queries are no change command.
            w.get(1) != Some(&"tailscale") || is_read_only_call(l)
        }),
        "no Tailscale change command: {lines:?}"
    );

    // The former M2 assertions, on a user file without a usable identity: kept untouched.
    let h = Harness::new("userfile3");
    let dir = h.home.join(".config/soos");
    create_config_dir(&dir);
    let mine = "allowed_logins = [\"a@example.com\", \"b@example.com\"]\nallow_funnel = false\n";
    fs::write(h.remote_toml(), mine).unwrap();
    fs::set_permissions(h.remote_toml(), fs::Permissions::from_mode(0o600)).unwrap();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(fs::read_to_string(h.remote_toml()).unwrap(), mine);
    assert!(backups_of(&dir).is_empty());
    let t = text(&out);
    assert!(t.contains("[PLAN] companion config: kept"), "{t}");
    let lines = h.log_lines();
    assert!(!has_line(&lines, &["systemctl --user enable"]));
    assert!(!has_line(&lines, &["--camera-view on"]));
}

/// SET31: a symbolic link (configuration file or directory) or a relative `XDG_CONFIG_HOME`
/// refuses the companion options before any change; a missing `XDG_RUNTIME_DIR` skips it.
#[test]
fn test_set_u13_unsafe_paths_refused_before_change() {
    let mut h = Harness::new("links");
    let dir = h.home.join(".config/soos");
    fs::create_dir_all(&dir).unwrap();
    let target = h.dir.join("elsewhere.toml");
    fs::write(&target, "x = 1\n").unwrap();
    std::os::unix::fs::symlink(&target, h.remote_toml()).unwrap();
    let before = h.snapshot();
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("symbolic link"), "{}", text(&out));
    assert_eq!(before, h.snapshot());
    assert_eq!(fs::read_to_string(&target).unwrap(), "x = 1\n");
    fs::remove_file(h.remote_toml()).unwrap();

    h.set_env("XDG_CONFIG_HOME", "relative/config");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    h.unset_env("XDG_CONFIG_HOME");

    h.unset_env("XDG_RUNTIME_DIR");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("XDG_RUNTIME_DIR"), "{}", text(&out));
    assert!(!h.remote_toml().exists());
}

/// SET32: an existing `daemon.toml` is never edited: the exact `[preview]` lines are printed,
/// or it is reported already done when it allows the view.
#[test]
fn test_set_u14_existing_daemon_toml_is_never_edited() {
    let h = Harness::new("daemontoml");
    fs::create_dir_all(h.root.join("etc/soos")).unwrap();
    let mine = "[pipeline]\ncamera_device = \"/dev/video2\"\n";
    fs::write(h.daemon_toml(), mine).unwrap();
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(fs::read_to_string(h.daemon_toml()).unwrap(), mine);
    let t = text(&out);
    assert!(
        t.contains("remote_view = true") && t.contains(&format!("allowed_uids = [{}]", real_uid())),
        "the administrator change is printed:\n{t}"
    );
    assert!(!has_line(
        &h.log_lines(),
        &["systemctl restart soos-daemon"]
    ));

    let h = Harness::new("daemontoml2");
    fs::create_dir_all(h.root.join("etc/soos")).unwrap();
    let allows = format!(
        "[pipeline]\ncamera_device = \"/dev/video2\"\n\n[preview]\nenabled = true\nallowed_uids = [4242, {}]\nremote_view = true\n",
        real_uid()
    );
    fs::write(h.daemon_toml(), &allows).unwrap();
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        text(&out).contains("[PLAN] camera view (daemon): manual (not applied)"),
        "{}",
        text(&out)
    );
    assert_eq!(fs::read_to_string(h.daemon_toml()).unwrap(), allows);
}

/// SET33: a companion failure exits 5, rolls back the companion changes of the run (created
/// file removed, replaced file restored, units enabled by setup disabled) and keeps the face
/// install.
#[test]
fn test_set_u15_companion_failures_roll_back_and_exit_5() {
    let mut h = Harness::new("cfail");
    h.set_env("STUB_REMOTE_RC", "78");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert!(
        !h.remote_toml().exists(),
        "a created configuration is removed"
    );
    assert!(!h.user_unit("soos-remote.service", "enabled"));
    assert!(h.root.join("var/lib/soos/state/setup.json").exists());
    assert!(text(&out).contains("[FAIL] companion"), "{}", text(&out));

    h.unset_env("STUB_REMOTE_RC");
    let ok = h.run_companion(&[]);
    assert_eq!(code(&ok), 0, "{}", text(&ok));
    let good = fs::read_to_string(h.remote_toml()).unwrap();
    h.set_env("STUB_REMOTE_RC", "78");
    let out = h.run_companion(&["--remote-unlock", "off"]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        good,
        "a replaced configuration is restored"
    );
    assert_eq!(mode_of(&h.remote_toml()), 0o600);

    let mut h = Harness::new("ufail");
    h.set_env("STUB_USER_START_RC", "1");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert!(!h.user_unit("soos-remote.service", "enabled"));
    assert!(!h.user_unit("soos-push-sender.service", "enabled"));
    assert!(!h.remote_toml().exists());

    let mut h = Harness::new("ifail");
    h.set_env("STUB_INSTALL_REMOTE_RC", "1");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert!(!h.remote_toml().exists());
    assert!(text(&out).contains("install_remote.sh"), "{}", text(&out));
}

/// SET33 (candid review round 2): a unit this run started (inactive before) is stopped again by
/// the companion rollback; its enablement is left as it was.
#[test]
fn test_set_u22_rollback_stops_a_unit_started_by_the_run() {
    let mut h = Harness::new("ustart");
    let first = h.run_companion(&[]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    fs::remove_file(h.state.join("user_soos-remote.service_active")).unwrap();
    h.set_env("STUB_USER_DIE_UNIT", "soos-remote.service");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    let lines = h.log_lines();
    find_line(
        &lines,
        &["uid=1000 systemctl --user start soos-remote.service"],
    );
    find_line(
        &lines,
        &["uid=1000 systemctl --user stop soos-remote.service"],
    );
    assert!(!h.user_unit("soos-remote.service", "active"));
    assert!(h.user_unit("soos-remote.service", "enabled"));

    // Active before the run and restarted by it: the rollback restarts it on the restored file.
    let mut h = Harness::new("urestart");
    let first = h.run_companion(&["--remote-unlock", "on"]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    let good = fs::read_to_string(h.remote_toml()).unwrap();
    h.set_env("STUB_USER_DIE_UNIT", "soos-remote.service");
    let out = h.run(&["--yes", "--remote-unlock", "off"]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert_eq!(fs::read_to_string(h.remote_toml()).unwrap(), good);
    let lines = h.log_lines();
    let restarts: Vec<_> = lines
        .iter()
        .filter(|l| l.contains("uid=1000 systemctl --user restart soos-remote.service"))
        .collect();
    assert_eq!(
        restarts.len(),
        2,
        "restarted by the run, then by the rollback: {lines:?}"
    );
    assert!(h.user_unit("soos-remote.service", "active"));

    // A directory created by the failed run is removed again.
    let mut h = Harness::new("udir");
    h.set_env("STUB_REMOTE_RC", "78");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert!(!h.home.join(".config/soos").exists());

    // An unreadable remote.toml is refused cleanly before any change.
    let h = Harness::new("unread");
    let dir = h.home.join(".config/soos");
    create_config_dir(&dir);
    fs::write(h.remote_toml(), "x = 1\n").unwrap();
    fs::set_permissions(h.remote_toml(), fs::Permissions::from_mode(0o000)).unwrap();
    let readable = fs::read(h.remote_toml()).is_ok();
    let out = h.run_companion(&[]);
    if !readable {
        assert_eq!(code(&out), 2, "{}", text(&out));
        assert!(text(&out).contains("readable"), "{}", text(&out));
    }
    fs::set_permissions(h.remote_toml(), fs::Permissions::from_mode(0o600)).unwrap();
}

/// SET34 (lead review of PR #402): soos-daemon reads only `/etc/soos/daemon.toml`, so the
/// root half never writes the `[preview]` section under another `--sysconfdir`, even when asked
/// with `--camera-view on`; it reports the step as not applied with the exact change, restarts
/// nothing, and the run still succeeds.
#[test]
fn test_set_u16_daemon_side_never_written_outside_etc() {
    let mut h = Harness::new("dside");
    let first = h.run(&["--yes", "--no-remote"]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    h.set_env("STUB_AS_ROOT", "1");
    let artifacts = h.repo.join("target/release").display().to_string();
    let out = h.run(&[
        "--system-phase",
        "--yes",
        "--user",
        "alice",
        "--artifact-dir",
        &artifacts,
        "--local-seat",
        "no",
        "--distro",
        "arch",
        "--camera-view",
        "on",
    ]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains("[SKIP] camera view (daemon): not applied")
            && t.contains("/etc/soos/daemon.toml")
            && t.contains(&format!("allowed_uids = [{}]", real_uid())),
        "{t}"
    );
    assert!(!h.daemon_toml().exists());
    assert!(!h.root.join("etc/soos").read_dir().is_ok_and(|mut d| d
        .any(|e| e.is_ok_and(|e| e.file_name().to_string_lossy().starts_with(".daemon.toml")))));
    assert!(!has_line(
        &h.log_lines(),
        &["systemctl restart soos-daemon"]
    ));
}

/// SET30 (lead review of PR #402): a `remote.toml.soos-setup.bak` that is not a regular file is
/// refused before any change (a backup could not be written or restored through it).
#[test]
fn test_set_u23_backup_path_must_be_a_regular_file() {
    let h = Harness::new("bakdir");
    let dir = h.home.join(".config/soos");
    create_config_dir(&dir);
    fs::create_dir(dir.join("remote.toml.soos-setup.bak")).unwrap();
    let before = h.snapshot();
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("soos-setup.bak"), "{}", text(&out));
    assert_eq!(before, h.snapshot());
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        text(&out).contains("[PLAN] companion: skipped (unsafe path)"),
        "{}",
        text(&out)
    );
    assert!(!h.remote_toml().exists());
}

/// SET37 (plan evaluation F2): a companion unit the owner disabled later stays disabled on a
/// re-run; the command to enable it is printed.
#[test]
fn test_set_u19_disabled_unit_stays_disabled() {
    let h = Harness::new("keepunit");
    let first = h.run_companion(&[]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    for what in ["enabled", "active"] {
        fs::remove_file(h.state.join(format!("user_soos-remote.service_{what}"))).unwrap();
    }
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(!h.user_unit("soos-remote.service", "enabled"));
    assert!(!h.user_unit("soos-remote.service", "active"));
    let t = text(&out);
    assert!(t.contains("[PLAN] companion units: kept off"), "{t}");
    assert!(
        t.contains("systemctl --user enable --now soos-remote.service"),
        "{t}"
    );
    assert!(!has_line(&h.log_lines(), &["systemctl --user enable"]));
}

/// SET37 (plan evaluation round 2, R2-F1): switching push on later enables and starts the
/// sender like a first write.
#[test]
fn test_set_u21_push_switched_on_later_enables_the_sender() {
    let mut h = Harness::new("pushon");
    let socket = format!("soos-push-sender@{}.socket", real_uid());
    let enable_line = format!("uid=0 systemctl enable --now {socket}");
    let first = h.run_companion(&["--push", "off"]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    assert!(!has_line(&h.log_lines(), &[&enable_line]));
    let out = h.run(&["--yes", "--push", "on"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    find_line(&h.log_lines(), &[&enable_line]);
    assert!(!h.user_unit("soos-push-sender.service", "enabled"));
    assert!(
        !text(&out).contains(&format!("{socket} is not enabled")),
        "{}",
        text(&out)
    );
    // Push already on and the sender disabled later: it stays disabled.
    h.set_env("STUB_SYSTEM_OFF_UNIT", &socket);
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        !has_line(&h.log_lines(), &[&enable_line]),
        "{:?}",
        h.log_lines()
    );
    assert!(
        text(&out).contains(&format!("{socket} is not enabled")),
        "{}",
        text(&out)
    );
}

/// SET38 (plan evaluation F-m10, F-m11): a group- or world-writable configuration directory is
/// refused; the managed render is byte-equal to the fixture that `soos-remote`'s own parser
/// accepts (`crates/remote/tests/setup_render_tests.rs`).
#[test]
fn test_set_u20_writable_config_dir_refused_and_render_matches_fixture() {
    let h = Harness::new("wdir");
    let dir = h.home.join(".config/soos");
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o775)).unwrap();
    let before = h.snapshot();
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(
        text(&out).contains("group- or world-writable"),
        "{}",
        text(&out)
    );
    assert_eq!(before, h.snapshot());

    assert_eq!(
        managed_remote([true, false, true, true, true, true, false, true]),
        read_repo("tests/fixtures/setup/remote.toml"),
        "the contract render and the parser fixture are the same bytes"
    );
}

/// SET35: the real `install_remote.sh` installs the binaries cargo built into
/// `CARGO_TARGET_DIR` (absolute or relative to the checkout).
#[test]
fn test_set_u17_install_remote_uses_cargo_target_dir() {
    for (tag, target_arg) in [("abs", None), ("rel", Some("custom-target"))] {
        let dir =
            std::env::temp_dir().join(format!("soos_install_remote_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        let home = dir.join("home");
        let stubs = dir.join("stubs");
        let log = dir.join("log");
        for d in [&repo, &home, &stubs] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(&log, "").unwrap();
        for rel in [INSTALL_REMOTE, "packaging/soos-remote.service"] {
            let dst = repo.join(rel);
            fs::create_dir_all(dst.parent().unwrap()).unwrap();
            fs::copy(workspace_root().join(rel), &dst).unwrap();
        }
        let target = match target_arg {
            None => dir.join("abs-target"),
            Some(rel) => repo.join(rel),
        };
        let shebang = format!("#!{}\n", bash_path().display());
        write_exec(
            &stubs.join("cargo"),
            &format!(
                "{shebang}out=\"${{CARGO_TARGET_DIR:-$PWD/target}}\"\n[[ \"$out\" == /* ]] || out=\"$PWD/$out\"\nmkdir -p \"$out/release\"\nprintf 'remote\\n' > \"$out/release/soos-remote\"\nprintf 'sender\\n' > \"$out/release/soos-push-sender\"\n"
            ),
        );
        write_exec(
            &stubs.join("systemctl"),
            &format!("{shebang}printf '%s\\n' \"$*\" >> {}\n", log.display()),
        );
        let path = format!(
            "{}:{}",
            stubs.display(),
            std::env::var("PATH").expect("PATH")
        );
        let value = match target_arg {
            None => target.display().to_string(),
            Some(rel) => rel.to_string(),
        };
        let out = Command::new(bash_path())
            .arg(repo.join(INSTALL_REMOTE))
            .current_dir(&dir)
            .env_clear()
            .env("PATH", path)
            .env("HOME", &home)
            .env("XDG_RUNTIME_DIR", dir.join("run"))
            .env("CARGO_TARGET_DIR", value)
            .stdin(Stdio::null())
            .output()
            .expect("run install_remote.sh");
        assert!(out.status.success(), "{tag}: {}", text(&out));
        assert_eq!(
            fs::read_to_string(home.join(".local/bin/soos-remote")).unwrap(),
            "remote\n",
            "{tag}: binary copied from the cargo target directory"
        );
        assert!(
            !home.join(".local/bin/soos-push-sender").exists(),
            "{tag}: the retired push sender binary is no longer installed (GitHub #752)"
        );
        assert!(target.join("release/soos-remote").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}

/// SET36: documentation, ADR, matrix rows and walkthrough 213.
#[test]
fn test_set_u18_docs_adr_matrix_and_walkthrough() {
    let pkg = read_repo("Docs/PACKAGING_AND_PROVISIONING.md");
    for needle in [
        "--tailscale-login",
        "--rp-id",
        "--no-remote",
        "camera_view_funnel",
    ] {
        assert!(
            pkg.contains(needle),
            "Docs/PACKAGING_AND_PROVISIONING.md must mention {needle}"
        );
    }
    let remote = read_repo("Docs/REMOTE_COMPANION.md");
    assert!(
        remote.contains("scripts/setup.sh"),
        "Docs/REMOTE_COMPANION.md must point to scripts/setup.sh"
    );
    let adr = read_repo("AI/DECISIONS.md");
    assert!(
        adr.contains("Setup User Phase: Phone Companion Profile With Default-On Features"),
        "AI/DECISIONS.md must carry the user-phase ADR"
    );
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    assert!(
        matrix.contains("| SET20 |")
            && matrix.contains("| SET38 |")
            && matrix.contains("| SET39 |"),
        "the matrix must carry rows SET20-SET39"
    );
    assert!(
        workspace_root()
            .join("AI/walkthroughs/213_setup_user_phase.md")
            .is_file(),
        "walkthrough 213 must exist"
    );
}

/// SET34 (root path, owner decision of 2026-10-17): the `/etc/soos/daemon.toml` creation path,
/// which the fake-`--sysconfdir` harness above cannot reach, runs as real root in Docker:
/// `tests/docker/setup_root_preview_test.sh` drives the unmodified `setup.sh` through the real
/// `sudo` under a real systemd, and its CI job is required (part of `CI Success`).
#[test]
fn test_set_u24_root_preview_docker_job_wired_into_ci() {
    const DOCKER_TEST: &str = "tests/docker/setup_root_preview_test.sh";
    assert!(
        is_executable(&workspace_root().join(DOCKER_TEST)),
        "{DOCKER_TEST} must be executable"
    );
    let script = read_repo(DOCKER_TEST);
    for needle in [
        // Pinned systemd image of the systemd-unit job, read-only workspace.
        "tests/docker/Dockerfile.systemd",
        "\"${repo}:/workspace:ro\"",
        "--privileged --cgroupns=private",
        "host_sysctl_snapshot",
        "assert_host_state_units_masked",
        // The setup.sh under test is the repository's, byte for byte, escalating with sudo.
        "cmp -s /workspace/scripts/setup.sh \"${CHECKOUT}/scripts/setup.sh\"",
        "NOPASSWD",
        "runuser -u \"${TEST_USER}\"",
        "/workspace/packaging/soos-daemon.service",
        "/workspace/scripts/wait_daemon_ready.sh",
        "readonly DAEMON_TOML=\"/etc/soos/daemon.toml\"",
        // The cases of the owner decision.
        "case_a1",
        "case_a2",
        "case_b",
        "case_c1",
        "case_c2",
        "case_d",
        "case_e1",
        "case_e2",
        "644 root:root 1",
        "expect_rc 1",
        "expect_rc 70",
        "companion_not_run",
        "is a symbolic link; setup never follows it",
        "exists and setup never edits it",
    ] {
        assert!(
            script.contains(needle),
            "{DOCKER_TEST} must contain `{needle}`"
        );
    }
    assert!(
        !code_of(DOCKER_TEST).contains("--sysconfdir"),
        "the root path runs with the default /etc, never a --sysconfdir"
    );
    assert!(
        !script.contains(":/workspace\"") && !script.contains(":/workspace "),
        "the workspace is mounted read-only"
    );
    // No test hook in setup.sh: the path soos-daemon reads is a literal constant.
    let setup = read_repo(SETUP);
    assert!(
        setup
            .lines()
            .any(|l| l.trim() == "readonly DAEMON_READ_CONFIG=\"/etc/soos/daemon.toml\""),
        "setup.sh must keep /etc/soos/daemon.toml as a literal constant"
    );
    let ci = read_repo(".github/workflows/ci.yml");
    let start = ci
        .find("\n  setup-root-preview:")
        .expect("CI job setup-root-preview");
    let job = &ci[start + 1..];
    let job = &job[..job.find("\n  # ----").unwrap_or(job.len())];
    let checkout_pin = crate::action_pin::action_pin("actions/checkout");
    for needle in [
        "needs: lint",
        "timeout-minutes:",
        "persist-credentials: false",
        checkout_pin.as_str(),
        "run: ./tests/docker/setup_root_preview_test.sh",
    ] {
        assert!(job.contains(needle), "setup-root-preview: `{needle}`");
    }
    assert!(
        !job.contains("permissions:"),
        "no job-level permissions (workflow default contents: read)"
    );
    let needs = ci
        .lines()
        .find(|l| l.trim_start().starts_with("needs: [lint, clippy"))
        .expect("ci-success needs");
    assert!(needs.contains("setup-root-preview"), "required: {needs}");
    assert!(
        !read_repo("scripts/pr_checks_gate.sh").contains("setup.sh root camera view"),
        "the job is required, never advisory"
    );
}

// ---------------------------------------------------------------------------
// Read paths: the rescue kill switch and the normalised `--sysconfdir` (GitHub #455, part of
// #362; follow-up of #402, #452 and #454; ADR 2026-10-18 "Setup Read Paths: the Rescue Kill
// Switch and One Lexical Normalisation of the Path Options"; rows SRP1-SRP10)
// ---------------------------------------------------------------------------

/// The one global kill switch `pam_soos.so` and soos-daemon read.
const KILL_SWITCH_READ_PATH: &str = "/etc/soos/disabled";

/// Value of `pub const <name>: &str = "<value>";` in a Rust source.
fn srp_str_const(source: &str, name: &str) -> String {
    let needle = format!("pub const {name}: &str = \"");
    let start = source
        .find(&needle)
        .unwrap_or_else(|| panic!("{name} not declared"))
        + needle.len();
    let end = source[start..].find('"').expect("closing quote");
    source[start..start + end].to_string()
}

/// The lexical form `setup.sh` gives an absolute path: repeated and trailing slashes collapsed,
/// `.` components dropped (the harness paths never hold `..`).
fn srp_lexical(path: &Path) -> String {
    let raw = path.display().to_string();
    assert!(raw.starts_with('/'), "absolute harness path: {raw}");
    let parts: Vec<&str> = raw
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    assert!(!parts.contains(&".."), "harness path without ..: {raw}");
    format!("/{}", parts.join("/"))
}

/// The read-path constants of the harness copy of `setup.sh` pointed at the fake root (as LWF3
/// does for the lock-widget flag), so that `<root>/etc` plays the role of `/etc`.
fn srp_point_read_paths_at_fake_root(h: &Harness) -> String {
    let etc = srp_lexical(&h.root.join("etc"));
    let path = h.repo.join(SETUP);
    let mut script = fs::read_to_string(&path).unwrap();
    for (name, rel) in [
        ("DAEMON_READ_CONFIG", "daemon.toml"),
        ("LOCK_WIDGET_READ_FLAG", "lockwidget.disable"),
    ] {
        let original = format!("readonly {name}=\"/etc/soos/{rel}\"");
        assert!(script.contains(&original), "{name} line present");
        script = script.replace(&original, &format!("readonly {name}=\"{etc}/soos/{rel}\""));
    }
    // The presence read path of GitHub #453 (PR #454, merged before this section).
    let presence = "readonly PRESENCE_READ_FLAG=\"/etc/soos/presence.disable\"";
    script = script.replace(
        presence,
        &format!("readonly PRESENCE_READ_FLAG=\"{etc}/soos/presence.disable\""),
    );
    fs::write(&path, script).unwrap();
    etc
}

fn srp_line<'a>(t: &'a str, prefix: &str) -> &'a str {
    let found: Vec<&str> = t.lines().filter(|l| l.starts_with(prefix)).collect();
    assert_eq!(found.len(), 1, "one `{prefix}` line:\n{t}");
    found[0]
}

/// SRP1: the rescue command is pinned on every side: `setup.sh` names
/// `KILL_SWITCH_READ_FLAG="/etc/soos/disabled"`, equal to the global flag `pam_soos.so` reads
/// (`DEFAULT_FLAG_DIR` joined with `disabled`, `flag_dir` never set from a module argument) and
/// to the one soos-daemon reads (`DEFAULT_KILL_SWITCH_DIR` joined with `GLOBAL_DISABLE_FLAG`,
/// watched by `main.rs` with no path option); the only `Rescue:` line of `setup.sh` prints it.
#[test]
fn test_srp1_rescue_kill_switch_matches_pam_and_daemon() {
    let script = read_repo(SETUP);
    assert!(
        script
            .lines()
            .any(|l| l == format!("readonly KILL_SWITCH_READ_FLAG=\"{KILL_SWITCH_READ_PATH}\"")),
        "setup.sh pins the kill-switch read path"
    );
    let rescue: Vec<&str> = script.lines().filter(|l| l.contains("Rescue:")).collect();
    assert_eq!(rescue.len(), 1, "one rescue line: {rescue:?}");
    assert!(
        rescue[0].contains("Rescue: sudo touch ${KILL_SWITCH_READ_FLAG} "),
        "the rescue command names the read path: {}",
        rescue[0]
    );
    assert!(
        !rescue[0].contains("${KILL_SWITCH}") && !rescue[0].contains("${SYSCONFDIR}"),
        "the rescue command never names <sysconfdir>: {}",
        rescue[0]
    );

    let pam = read_repo("crates/pam/src/config.rs");
    assert_eq!(
        format!("{}/disabled", srp_str_const(&pam, "DEFAULT_FLAG_DIR")),
        KILL_SWITCH_READ_PATH,
        "setup.sh and pam_soos.so agree"
    );
    // Security review 2026-11-10, PAM-02 / GitHub #559: the probe is fail closed
    // (`flag_present`, `symlink_metadata` + `ErrorKind::NotFound`), not `Path::exists()`.
    // `"disabled"` is still the first flag name `service_flag_names` returns for every
    // service, and `is_disabled` still probes every name it returns under `flag_dir`.
    assert!(
        pam.contains("vec![\"disabled\".to_string()]"),
        "pam_soos.so's service_flag_names must still start from the global \"disabled\" flag"
    );
    assert!(
        pam.contains("service_flag_names(&self.service)")
            && pam.contains(".any(|name| flag_present(&self.flag_dir.join(name)))"),
        "pam_soos.so's is_disabled must probe every name of service_flag_names (which \
         includes \"disabled\") under flag_dir, fail closed through flag_present"
    );
    let mut assignments = Vec::new();
    for entry in fs::read_dir(workspace_root().join("crates/pam/src"))
        .unwrap()
        .flatten()
    {
        let body = fs::read_to_string(entry.path()).unwrap_or_default();
        for line in body.lines() {
            let t = line.trim();
            if t.contains("flag_dir =") || t.starts_with("flag_dir:") {
                assignments.push(t.to_string());
            }
        }
    }
    assert_eq!(
        assignments,
        vec!["flag_dir: PathBuf::from(DEFAULT_FLAG_DIR),".to_string()],
        "pam_soos.so sets flag_dir only from DEFAULT_FLAG_DIR"
    );

    let presence = read_repo("crates/presence-core/src/lib.rs");
    assert_eq!(
        format!(
            "{}/{}",
            srp_str_const(&presence, "DEFAULT_KILL_SWITCH_DIR"),
            srp_str_const(&presence, "GLOBAL_DISABLE_FLAG")
        ),
        KILL_SWITCH_READ_PATH,
        "setup.sh and soos-daemon agree"
    );
    assert!(
        read_repo("crates/daemon/src/main.rs")
            .contains("PresenceSwitch::new(PathBuf::from(DEFAULT_KILL_SWITCH_DIR))"),
        "soos-daemon watches the constant directory, never a configurable one"
    );
}

/// SRP2: with a `--sysconfdir` other than `/etc` (the harness's fake root), the summary's rescue
/// command names `/etc/soos/disabled`, never `<sysconfdir>/soos/disabled`, and setup still
/// never creates a kill switch.
#[test]
fn test_srp2_summary_rescue_names_the_read_kill_switch() {
    let h = Harness::new("srp_rescue");
    let out = h.run(&["--yes", "--no-remote"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    let rescue: Vec<&str> = t.lines().filter(|l| l.contains("Rescue: ")).collect();
    assert_eq!(rescue.len(), 1, "one rescue line:\n{t}");
    assert!(
        rescue[0].contains(&format!("Rescue: sudo touch {KILL_SWITCH_READ_PATH} ")),
        "{}",
        rescue[0]
    );
    let elsewhere = h.root.join("etc/soos/disabled").display().to_string();
    assert!(
        !t.contains(&format!("sudo touch {elsewhere}")),
        "no rescue command names <sysconfdir>:\n{t}"
    );
    assert!(!h.root.join("etc/soos/disabled").exists());
}

/// SRP3: `--sysconfdir` spelt `<etc>/`, `<etc>//` or `<etc-parent>//etc/./` is the read
/// directory for every read-path comparison: with the read paths pointed at the fake root, the
/// dry-run plan creates `daemon.toml` and `lockwidget.disable` there and never says
/// "not applied", and every printed path is the normalised one.
#[test]
fn test_srp3_slash_spellings_of_the_read_directory_are_applied() {
    let h = Harness::new("srp_spellings");
    let etc = srp_point_read_paths_at_fake_root(&h);
    let parent = srp_lexical(&h.root);
    let before = h.snapshot();
    for spelling in [
        format!("{etc}/"),
        format!("{etc}//"),
        format!("{parent}//etc/./"),
    ] {
        let out = h.run(&[
            "--dry-run",
            "--tailscale-login",
            LOGIN,
            "--rp-id",
            RP_ID,
            "--lock-widget",
            "off",
            "--sysconfdir",
            &spelling,
        ]);
        assert_eq!(code(&out), 0, "{spelling}: {}", text(&out));
        let t = text(&out);
        let daemon = srp_line(&t, "[PLAN] camera view (daemon): ");
        assert!(
            daemon.contains(&format!("will run - create {etc}/soos/daemon.toml ")),
            "{spelling}: {daemon}"
        );
        let widget = srp_line(&t, "[PLAN] lock widget: ");
        assert!(
            widget.contains(&format!("{etc}/soos/lockwidget.disable")),
            "{spelling}: {widget}"
        );
        assert!(
            !t.contains("not applied"),
            "{spelling}: the read directory is never reported elsewhere:\n{t}"
        );
        for raw in [
            format!("{etc}//"),
            format!("{etc}/./"),
            format!("{parent}//"),
        ] {
            assert!(
                !t.contains(&raw),
                "{spelling}: no unnormalised path `{raw}`:\n{t}"
            );
        }
    }
    assert_eq!(before, h.snapshot(), "dry runs write nothing");
}

/// SRP4: a real run with `--sysconfdir <etc>//` and the read paths pointed at the fake root
/// reports the lock-widget flag `[DONE]` at the normalised path, never "not applied".
#[test]
fn test_srp4_double_slash_sysconfdir_run_reports_the_flag_done() {
    let h = Harness::new("srp_run");
    let etc = srp_point_read_paths_at_fake_root(&h);
    let spelling = format!("{etc}//");
    let out = h.run(&[
        "--yes",
        "--no-remote",
        "--lock-widget",
        "off",
        "--sysconfdir",
        &spelling,
    ]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains(&format!(
            "[DONE] lock widget: turned off ({etc}/soos/lockwidget.disable)"
        )),
        "{t}"
    );
    assert!(!t.contains("not applied: the GNOME extension reads"), "{t}");
    assert!(h.root.join("etc/soos/lockwidget.disable").is_file());
}

/// SRP5: the comparison is lexical and never follows a symbolic link: a `--sysconfdir` that is a
/// link to the read directory is still reported "not applied"; a `..` component is refused
/// with exit 2 before any change, for `--sysconfdir` and the other path options.
#[test]
fn test_srp5_links_are_not_followed_and_dot_dot_is_refused() {
    let h = Harness::new("srp_link");
    let etc = srp_point_read_paths_at_fake_root(&h);
    let link = h.dir.join("etc-link");
    std::os::unix::fs::symlink(h.root.join("etc"), &link).unwrap();
    let link = srp_lexical(&link);
    let out = h.run(&[
        "--dry-run",
        "--tailscale-login",
        LOGIN,
        "--rp-id",
        RP_ID,
        "--sysconfdir",
        &link,
    ]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        srp_line(&t, "[PLAN] camera view (daemon): ").contains("manual (not applied)"),
        "a link to the read directory is not the read directory:\n{t}"
    );

    let before = h.snapshot();
    for args in [
        vec!["--sysconfdir".to_string(), format!("{etc}/../etc")],
        vec!["--sysconfdir".to_string(), format!("{etc}/..")],
        vec!["--sysconfdir".to_string(), "/../etc".to_string()],
        vec![
            "--prefix".to_string(),
            format!("{}/../usr", srp_lexical(&h.root.join("usr"))),
        ],
    ] {
        let mut full: Vec<&str> = args.iter().map(String::as_str).collect();
        full.push("--yes");
        let out = h.run(&full);
        assert_eq!(code(&out), 2, "{args:?} must exit 2: {}", text(&out));
        assert!(text(&out).contains(".."), "{args:?}: {}", text(&out));
        let lines = h.log_lines();
        assert!(
            lines.iter().all(|l| is_read_only_call(l)),
            "{args:?} must change nothing: {lines:?}"
        );
    }
    assert_eq!(before, h.snapshot(), "refused runs write nothing");
}

/// SRP6: the documentation and the traceability agree with the code: the setup section of
/// `Docs/PACKAGING_AND_PROVISIONING.md` names the rescue read path and the normalisation, the
/// ADR records the fix, the matrix carries SRP1-SRP6 and walkthrough 244 exists.
#[test]
fn test_srp6_documentation_and_traceability() {
    let pkg = read_repo("Docs/PACKAGING_AND_PROVISIONING.md");
    let flat: String = pkg.split_whitespace().collect::<Vec<_>>().join(" ");
    let para = flat
        .split("**Read paths (GitHub #455).**")
        .nth(1)
        .expect("read-paths paragraph");
    let para = &para[..para.find(" | ").unwrap_or(para.len())];
    for needle in [
        KILL_SWITCH_READ_PATH,
        "Rescue:",
        "`..`",
        "symbolic link",
        "`/etc/`",
        "`/etc//`",
    ] {
        assert!(para.contains(needle), "read-paths paragraph: {needle}");
    }
    assert!(
        read_repo("AI/DECISIONS.md").contains("GitHub #455"),
        "the ADR records the fix"
    );
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    for row in 1..=6 {
        assert!(
            matrix.contains(&format!("| SRP{row} |")),
            "matrix row SRP{row}"
        );
    }
    assert!(workspace_root()
        .join("AI/walkthroughs/244_setup_read_paths.md")
        .is_file());
}

/// Runs a real `--yes --no-remote` setup with `CARGO_TARGET_DIR=<value>` and checks that the
/// root half received, and `install.sh` installed from, `<expected>` (a path without `..`),
/// the directory the fake cargo really wrote.
fn srp_run_with_target_dir(h: &mut Harness, value: &str, expected: &Path) {
    h.set_env("CARGO_TARGET_DIR", value);
    let out = h.run(&["--yes", "--no-remote"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "CARGO_TARGET_DIR={value}: {t}");
    let expected = expected.display().to_string();
    assert!(!expected.contains("/../"), "{expected}");
    assert!(
        Path::new(&expected).join("soos-daemon").is_file(),
        "the fake cargo wrote {expected}"
    );
    assert!(
        t.contains(&format!("[DONE] build: {expected}\n")),
        "CARGO_TARGET_DIR={value}: the build reports {expected}:\n{t}"
    );
    let lines = h.log_lines();
    let escalate = &lines[find_line(&lines, &["uid=1000 sudo", "--system-phase"])];
    assert!(
        escalate.contains(&format!(" --artifact-dir {expected} ")),
        "CARGO_TARGET_DIR={value}: the root half gets {expected}: {escalate}"
    );
    assert!(
        !escalate.contains("/../"),
        "CARGO_TARGET_DIR={value}: no `..` reaches the root half: {escalate}"
    );
    let install = &lines[find_line(&lines, &["uid=0 install.sh", "--artifact-dir"])];
    assert!(
        install.contains(&format!(" --artifact-dir {expected} ")),
        "CARGO_TARGET_DIR={value}: install.sh installs from {expected}: {install}"
    );
    assert!(
        !t.contains("must not contain a '..' component"),
        "CARGO_TARGET_DIR={value}: {t}"
    );
}

/// SRP7: a relative `CARGO_TARGET_DIR` with a `..` component (`../shared-target`, documented as
/// resolved against the checkout) still installs: after the build the user half passes the root
/// half a `..`-free `--artifact-dir`, the directory cargo wrote.
#[test]
fn test_srp7_relative_target_dir_with_dot_dot_reaches_the_system_phase() {
    let mut h = Harness::new("srp_rel_target");
    let expected = fs::canonicalize(&h.dir)
        .unwrap()
        .join("shared-target/release");
    srp_run_with_target_dir(&mut h, "../shared-target", &expected);
}

/// SRP8: an absolute `CARGO_TARGET_DIR` with a `..` component still installs, and the `..` is
/// taken as the kernel takes it for cargo (through a symbolic link, never by text): the root half
/// gets the directory cargo really wrote, never the lexical one.
#[test]
fn test_srp8_absolute_target_dir_with_dot_dot_reaches_the_system_phase() {
    let mut h = Harness::new("srp_abs_target");
    let base = fs::canonicalize(&h.dir).unwrap();
    let value = format!("{}/repo/../plain-target", base.display());
    srp_run_with_target_dir(&mut h, &value, &base.join("plain-target/release"));

    let mut h = Harness::new("srp_link_target");
    let base = fs::canonicalize(&h.dir).unwrap();
    fs::create_dir_all(base.join("deep/sub")).unwrap();
    std::os::unix::fs::symlink(base.join("deep/sub"), base.join("link")).unwrap();
    let value = format!("{}/link/../linked-target", base.display());
    srp_run_with_target_dir(&mut h, &value, &base.join("deep/linked-target/release"));
    assert!(
        !base.join("linked-target").exists(),
        "the lexical resolution of the `..` is never used"
    );
}

/// SRP9: the root half invoked directly still refuses an `--artifact-dir` with a `..`
/// component, with exit 2 and before any change.
#[test]
fn test_srp9_system_phase_refuses_a_dot_dot_artifact_dir() {
    let mut h = Harness::new("srp_root_dot_dot");
    h.set_env("STUB_AS_ROOT", "1");
    let raw = format!("{}/target/../target/release", srp_lexical(&h.repo));
    let before = h.snapshot();
    let out = h.run(&[
        "--system-phase",
        "--yes",
        "--user",
        "alice",
        "--artifact-dir",
        &raw,
        "--local-seat",
        "no",
        "--distro",
        "arch",
    ]);
    let t = text(&out);
    assert_eq!(code(&out), 2, "{t}");
    assert!(
        t.contains("--artifact-dir must not contain a '..' component"),
        "{t}"
    );
    let lines = h.log_lines();
    assert!(
        lines.iter().all(|l| is_read_only_call(l)),
        "a refused root half changes nothing: {lines:?}"
    );
    assert_eq!(before, h.snapshot(), "a refused root half writes nothing");
}

/// SRP10: the documentation and the traceability record the resolution of a `CARGO_TARGET_DIR`
/// with `..` and the refusal kept for a direct `--artifact-dir`.
#[test]
fn test_srp10_artifact_dir_resolution_documented() {
    let pkg = read_repo("Docs/PACKAGING_AND_PROVISIONING.md");
    let flat: String = pkg.split_whitespace().collect::<Vec<_>>().join(" ");
    let para = flat
        .split("**Read paths (GitHub #455).**")
        .nth(1)
        .expect("read-paths paragraph");
    let para = &para[..para.find(" | ").unwrap_or(para.len())];
    for needle in ["`CARGO_TARGET_DIR`", "`pwd -P`", "`--artifact-dir`"] {
        assert!(para.contains(needle), "read-paths paragraph: {needle}");
    }
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    for row in 7..=10 {
        assert!(
            matrix.contains(&format!("| SRP{row} |")),
            "matrix row SRP{row}"
        );
    }
    let walkthrough = read_repo("AI/walkthroughs/244_setup_read_paths.md");
    assert!(walkthrough.contains("CARGO_TARGET_DIR"), "walkthrough 244");
}

// ---------------------------------------------------------------------------
// PSS12 — the push sender as a system service (ADR 2026-10-23 "Push Sender as a Sandboxed
// System Service"; spec AI/architect_spec_push_sender_system_service.md §7). New functions
// only: the SET contracts above are unchanged.
// ---------------------------------------------------------------------------

/// PSS12: with push on, the root half enables `soos-push-sender@<uid>.socket` (system manager)
/// after install.sh; the companion verifies that socket as the user and never enables or starts
/// the user unit `soos-push-sender.service`.
#[test]
fn test_pss12_setup_enables_the_system_sender_not_the_user_unit() {
    let h = Harness::new("pss_sys");
    let uid = real_uid();
    let socket = format!("soos-push-sender@{uid}.socket");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    let install = find_line(&lines, &["uid=0 install.sh"]);
    let enable = find_line(&lines, &["uid=0 systemctl enable --now", &socket]);
    let remote_install = find_line(&lines, &["uid=1000 install_remote.sh"]);
    assert!(
        install < enable && enable < remote_install,
        "the root half enables the socket after install.sh and before the companion"
    );
    find_line(&lines, &["uid=1000 systemctl is-active", &socket]);
    assert!(
        !has_line(&lines, &["systemctl --user enable", "soos-push-sender"]),
        "the user unit is never enabled: {lines:?}"
    );
    assert!(
        !has_line(&lines, &["systemctl --user start", "soos-push-sender"]),
        "the user unit is never started: {lines:?}"
    );
    assert!(!h.user_unit("soos-push-sender.service", "enabled"));
    assert!(!h.user_unit("soos-push-sender.service", "active"));
    assert!(h.user_unit("soos-remote.service", "active"));
    let t = text(&out);
    assert!(
        t.contains(&format!("[DONE] push sender: {socket} enabled")),
        "{t}"
    );
}

/// PSS12: push off: no instance is enabled.
#[test]
fn test_pss12_push_off_enables_no_system_sender() {
    let h = Harness::new("pss_off");
    let out = h.run_companion(&["--push", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    assert!(
        !has_line(&lines, &["systemctl enable", "soos-push-sender@"]),
        "{lines:?}"
    );
    assert!(!has_line(&lines, &["--push-sender"]), "{lines:?}");
}

/// PSS12: a legacy user unit enabled by an earlier setup is disabled and stopped (migration);
/// the companion succeeds.
#[test]
fn test_pss12_setup_disables_a_legacy_user_unit() {
    let h = Harness::new("pss_legacy");
    for what in ["enabled", "active"] {
        fs::write(
            h.state
                .join(format!("user_soos-push-sender.service_{what}")),
            "",
        )
        .unwrap();
    }
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    find_line(
        &lines,
        &["uid=1000 systemctl --user disable --now soos-push-sender.service"],
    );
    assert!(!h.user_unit("soos-push-sender.service", "enabled"));
    assert!(!h.user_unit("soos-push-sender.service", "active"));
    assert!(
        text(&out).contains("soos-push-sender.service disabled"),
        "{}",
        text(&out)
    );
}

/// PSS12: a companion failure after the migration re-enables the legacy user unit (the rollback
/// restores the state before the run).
#[test]
fn test_pss12_rollback_restores_the_legacy_user_unit() {
    let mut h = Harness::new("pss_legacy_rb");
    for what in ["enabled", "active"] {
        fs::write(
            h.state
                .join(format!("user_soos-push-sender.service_{what}")),
            "",
        )
        .unwrap();
    }
    h.set_env("STUB_USER_FAIL_UNIT", "soos-remote.service");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert!(h.user_unit("soos-push-sender.service", "enabled"));
    assert!(h.user_unit("soos-push-sender.service", "active"));
}

/// PSS12: the dry run plans the system sender and writes nothing.
#[test]
fn test_pss12_dry_run_plans_the_system_sender_without_change() {
    let h = Harness::new("pss_dry");
    let uid = real_uid();
    let before = h.snapshot();
    let out = h.run(&["--dry-run", "--tailscale-login", LOGIN, "--rp-id", RP_ID]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains(&format!(
            "[PLAN] push sender: will run - enable soos-push-sender@{uid}.socket"
        )),
        "{t}"
    );
    let lines = h.log_lines();
    assert!(
        lines.iter().all(|l| is_read_only_call(l)),
        "dry-run must only query: {lines:?}"
    );
    assert_eq!(before, h.snapshot(), "dry-run must write nothing");
}

/// PSS16 (candid review of 2026-10-23): the "system: already done" check covers the push
/// sender when this checkout and build have it: the installed binary must equal the artifact
/// and both template units must equal `packaging/`, so a sender-only change or an install
/// made before the units existed runs install.sh again. The fake checkout of the harness gets
/// the two units here (additive setup; the stub install.sh never installs them).
#[test]
fn test_pss16_system_up_to_date_includes_the_push_sender() {
    let h = Harness::new("pss_uptodate");
    for unit in ["soos-push-sender@.socket", "soos-push-sender@.service"] {
        fs::copy(
            workspace_root().join("packaging").join(unit),
            h.repo.join("packaging").join(unit),
        )
        .unwrap();
    }
    let first = h.run_companion(&[]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    let artifact = h.repo.join("target/release/soos-push-sender");
    assert!(
        artifact.is_file(),
        "the stub build wrote the sender artifact"
    );

    // Nothing of the sender installed (an install from before the units existed).
    let dry = h.run(&["--dry-run"]);
    assert!(
        text(&dry).contains("[PLAN] system: will run"),
        "a missing sender makes the system phase run:\n{}",
        text(&dry)
    );

    // Everything installed and equal: already done.
    let binary = h.root.join("usr/libexec/soos/soos-push-sender");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    fs::copy(&artifact, &binary).unwrap();
    let unit_dir = h.root.join("etc/systemd/system");
    for unit in ["soos-push-sender@.socket", "soos-push-sender@.service"] {
        fs::copy(h.repo.join("packaging").join(unit), unit_dir.join(unit)).unwrap();
    }
    // M17 (setup only): the fake prefix is not /usr, so install.sh also leaves its drop-in.
    let prefix = h.root.join("usr").display().to_string();
    let drop_in = unit_dir.join("soos-push-sender@.service.d");
    fs::create_dir_all(&drop_in).unwrap();
    fs::write(
        drop_in.join("prefix.conf"),
        format!("# Written by scripts/install.sh for --prefix {prefix} (ADR 2026-10-23 \"Push Sender as a Sandboxed System Service\").\n[Service]\nExecStart=\nExecStart={prefix}/libexec/soos/soos-push-sender --system-instance %i\n"),
    )
    .unwrap();
    let dry = h.run(&["--dry-run"]);
    assert!(
        text(&dry).contains("[PLAN] system: already done"),
        "{}",
        text(&dry)
    );

    // A sender-only change: will run.
    fs::write(&binary, "older sender\n").unwrap();
    let dry = h.run(&["--dry-run"]);
    assert!(
        text(&dry).contains("[PLAN] system: will run"),
        "a changed sender binary makes the system phase run:\n{}",
        text(&dry)
    );
    fs::copy(&artifact, &binary).unwrap();

    // A missing or different template unit: will run.
    for unit in ["soos-push-sender@.socket", "soos-push-sender@.service"] {
        let installed = unit_dir.join(unit);
        fs::remove_file(&installed).unwrap();
        let dry = h.run(&["--dry-run"]);
        assert!(
            text(&dry).contains("[PLAN] system: will run"),
            "missing {unit}:\n{}",
            text(&dry)
        );
        fs::write(&installed, "[Unit]\n").unwrap();
        let dry = h.run(&["--dry-run"]);
        assert!(
            text(&dry).contains("[PLAN] system: will run"),
            "different {unit}:\n{}",
            text(&dry)
        );
        fs::copy(h.repo.join("packaging").join(unit), &installed).unwrap();
    }
    let dry = h.run(&["--dry-run"]);
    assert!(
        text(&dry).contains("[PLAN] system: already done"),
        "{}",
        text(&dry)
    );
}

/// PSS17 (candid review of 2026-10-23): a companion rollback keeps the push sender socket the
/// root half enabled (idle without soos-remote) and says how to disable it.
#[test]
fn test_pss17_companion_failure_names_the_kept_socket() {
    let mut h = Harness::new("pss_kept_socket");
    let uid = real_uid();
    h.set_env("STUB_USER_FAIL_UNIT", "soos-remote.service");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains(&format!(
            "soos-push-sender@{uid}.socket enabled by the system phase is kept"
        )) && t.contains(&format!(
            "sudo systemctl disable --now soos-push-sender@{uid}.socket"
        )),
        "{t}"
    );
    assert!(
        !has_line(
            &h.log_lines(),
            &[
                "systemctl disable",
                &format!("soos-push-sender@{uid}.socket")
            ]
        ),
        "the companion never touches the system socket"
    );
    // Push off: nothing about the socket.
    let mut h = Harness::new("pss_kept_socket_off");
    h.set_env("STUB_USER_FAIL_UNIT", "soos-remote.service");
    let out = h.run_companion(&["--push", "off"]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert!(
        !text(&out).contains("enabled by the system phase is kept"),
        "{}",
        text(&out)
    );
}

/// GitHub #628 (SETB-04): behind an installed `tailscaled` older than the 1.102.4 floor (or one
/// whose version cannot be read), a new companion config gets `allow_funnel = false` and the
/// plan says why; `--funnel on` still forces it on; a file that already has
/// `allow_funnel = true` keeps it (owner decision of 2026-12-04).
#[test]
fn test_set_u_setb04_old_tailscaled_keeps_funnel_off_by_default() {
    let mut h = Harness::new("tsfloor");
    h.set_env("STUB_TS_VERSION", "1.98.0");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let toml = fs::read_to_string(h.remote_toml()).unwrap();
    assert!(toml.contains("allow_funnel = false\n"), "{toml}");
    assert!(toml.contains("camera_view_funnel = false\n"), "{toml}");
    assert!(
        text(&out).contains("older than 1.102.4 or unknown"),
        "{}",
        text(&out)
    );

    let forced = Harness::new("tsfloorforce");
    let mut forced = forced;
    forced.set_env("STUB_TS_VERSION", "1.98.0");
    let out = forced.run_companion(&["--funnel", "on"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let toml = fs::read_to_string(forced.remote_toml()).unwrap();
    assert!(toml.contains("allow_funnel = true\n"), "{toml}");
}

/// GitHub #628: an existing setup-managed file with `allow_funnel = true` keeps Funnel on when
/// the daemon later reports an old version; a current daemon keeps the default on.
#[test]
fn test_set_u_setb04_existing_funnel_is_kept_and_current_daemon_is_not_gated() {
    let mut h = Harness::new("tsfloorkeep");
    let first = h.run_companion(&[]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    assert!(fs::read_to_string(h.remote_toml())
        .unwrap()
        .contains("allow_funnel = true\n"));
    h.set_env("STUB_TS_VERSION", "1.90.1");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        fs::read_to_string(h.remote_toml())
            .unwrap()
            .contains("allow_funnel = true\n"),
        "an existing Funnel is never turned off by the floor"
    );
}

// ---------------------------------------------------------------------------------------
// GitHub #533 (G204-01): the configuration path of the running unit (matrix CPP4-CPP5;
// ADR 2026-12-11 "Remote Companion Configuration Path Pinned in the User Unit")
// ---------------------------------------------------------------------------------------

/// CPP4: when the user manager resolves another configuration directory than setup (its
/// `XDG_CONFIG_HOME` or `HOME` differs, or its environment cannot be read), the companion
/// phase alone is skipped before any change of it, even with companion options (owner
/// decision #533 Q2 a): the reason is printed, no companion file is written, the rest of setup
/// runs and exits 0; without options a user file without identity is kept and nothing runs.
#[test]
fn test_cpp4_manager_environment_mismatch_skips_the_companion() {
    // The companion skipped by a manager mismatch: reason printed, nothing of the companion
    // written or started, the system phase still ran.
    fn assert_companion_only_skipped(h: &Harness, out: &Output) {
        assert_eq!(code(out), 0, "{}", text(out));
        let t = text(out);
        assert!(t.contains("[WARN]"), "{t}");
        assert!(t.contains("user manager"), "{t}");
        assert!(t.contains("Phone companion: skipped ("), "{t}");
        assert!(!h.remote_toml().exists());
        assert!(!h.home.join("cfg/soos/remote.toml").exists());
        let lines = h.log_lines();
        find_line(&lines, &["uid=0 install.sh"]);
        assert!(!has_line(&lines, &["install_remote.sh"]), "{lines:?}");
        assert!(!has_line(&lines, &["systemctl --user enable"]), "{lines:?}");
        assert!(
            !has_line(&lines, &["systemctl --user restart"]),
            "{lines:?}"
        );
    }

    // The shell exports XDG_CONFIG_HOME, the manager does not.
    let mut h = Harness::new("cppxdg");
    let xdg = h.home.join("cfg");
    h.set_env("XDG_CONFIG_HOME", &xdg.display().to_string());
    h.set_env("STUB_MANAGER_ENV", &format!("HOME={}\\n", h.home.display()));
    let out = h.run_companion(&[]);
    assert_companion_only_skipped(&h, &out);
    assert!(
        text(&out).contains(&xdg.display().to_string()),
        "{}",
        text(&out)
    );

    // The reverse: the manager has XDG_CONFIG_HOME, the shell does not.
    let mut h = Harness::new("cppxdgrev");
    h.set_env(
        "STUB_MANAGER_ENV",
        &format!(
            "HOME={}\\nXDG_CONFIG_HOME={}/cfg\\n",
            h.home.display(),
            h.home.display()
        ),
    );
    let out = h.run_companion(&[]);
    assert_companion_only_skipped(&h, &out);

    // Another HOME in the manager.
    let mut h = Harness::new("cpphome");
    h.set_env("STUB_MANAGER_ENV", "HOME=/home/someone-else\\n");
    let out = h.run_companion(&[]);
    assert_companion_only_skipped(&h, &out);

    // Without companion options: a user file without identity is kept, the companion is
    // skipped with the reason and install_remote.sh never runs.
    let mut h = Harness::new("cppkept");
    create_config_dir(h.remote_toml().parent().unwrap());
    fs::write(
        h.remote_toml(),
        "allowed_logins = []\nallow_unlock = true\n",
    )
    .unwrap();
    fs::set_permissions(h.remote_toml(), fs::Permissions::from_mode(0o600)).unwrap();
    h.set_env("STUB_MANAGER_ENV", "HOME=/home/someone-else\\n");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(t.contains("Phone companion: skipped ("), "{t}");
    assert!(t.contains("user manager"), "{t}");
    assert!(!has_line(&h.log_lines(), &["install_remote.sh"]));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        "allowed_logins = []\nallow_unlock = true\n"
    );
}

/// CPP4 (owner decision #533 Q2 a): a user manager whose environment cannot be read (the query
/// fails, or it reports no absolute HOME) skips only the companion phase, even with companion
/// options and `--camera-view on`: a [WARN] line gives the reason, no companion file and no
/// camera view section is written, the system phase runs and setup exits 0. A run that asks for
/// no companion work never queries the user manager.
#[test]
fn test_cpp4_unreadable_manager_environment_skips_only_the_companion() {
    for (name, key, value) in [
        ("cppenvfail", "STUB_MANAGER_ENV_RC", "1"),
        ("cppenvnohome", "STUB_MANAGER_ENV", "PATH=/usr/bin\\n"),
    ] {
        let mut h = Harness::new(name);
        h.set_env(key, value);
        let out = h.run_companion(&["--camera-view", "on"]);
        assert_eq!(code(&out), 0, "{name}: {}", text(&out));
        let t = text(&out);
        assert!(
            t.lines()
                .any(|l| l.contains("[WARN]") && l.contains("user manager")),
            "{name}: {t}"
        );
        assert!(t.contains("Phone companion: skipped ("), "{name}: {t}");
        assert!(!t.contains("Preflight failed"), "{name}: {t}");
        assert!(!h.remote_toml().exists(), "{name}");
        assert!(!h.daemon_toml().exists(), "{name}");
        let lines = h.log_lines();
        find_line(&lines, &["systemctl --user show-environment"]);
        find_line(&lines, &["uid=0 install.sh"]);
        assert!(
            !has_line(&lines, &["install_remote.sh"]),
            "{name}: {lines:?}"
        );
        assert!(
            !has_line(&lines, &["systemctl --user enable"]),
            "{name}: {lines:?}"
        );
    }

    // No companion work requested: the user manager is never asked.
    let mut h = Harness::new("cppenvnone");
    h.set_env("STUB_MANAGER_ENV_RC", "1");
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    assert!(
        !has_line(&lines, &["systemctl --user show-environment"]),
        "{lines:?}"
    );
    assert!(!text(&out).contains("user manager"), "{}", text(&out));
}

/// CPP4: matching environments (the default, or the same XDG_CONFIG_HOME in both) run the
/// companion after asking the manager for its environment.
#[test]
fn test_cpp4_matching_environments_run_the_companion() {
    let mut h = Harness::new("cppsame");
    let xdg = h.home.join("cfg");
    h.set_env("XDG_CONFIG_HOME", &xdg.display().to_string());
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(xdg.join("soos/remote.toml").is_file());
    assert!(h.user_unit("soos-remote.service", "enabled"));
    find_line(&h.log_lines(), &["systemctl --user show-environment"]);
}

/// CPP5: setup starts the unit only when the drop-in installed next to it pins the binary and
/// the exact configuration setup validated; a drop-in naming another file fails the companion
/// (exit 5, the created configuration rolled back, the unit not enabled).
#[test]
fn test_cpp5_unit_started_only_with_a_matching_dropin() {
    let h = Harness::new("cppdropin");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let dropin = h
        .home
        .join(".config/systemd/user/soos-remote.service.d/soos-config-path.conf");
    assert_eq!(
        fs::read_to_string(&dropin).unwrap(),
        crate::remote_config_path_pinning_contract::expected_dropin(
            &h.home.join(".local/bin/soos-remote").display().to_string(),
            &h.remote_toml().display().to_string()
        )
    );

    let mut h = Harness::new("cppdropinbad");
    h.set_env("STUB_DROPIN_CONFIG", "/elsewhere/remote.toml");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert!(
        text(&out).contains("soos-config-path.conf"),
        "{}",
        text(&out)
    );
    assert!(!h.user_unit("soos-remote.service", "enabled"));
    assert!(!h.user_unit("soos-remote.service", "active"));
    assert!(!h.remote_toml().exists(), "the created file is rolled back");
}

// ---------------------------------------------------------------------------
// GitHub #707.8: `--only-phase companion` (spec AI/architect_spec_setup_phase_model.md; ADR
// 2026-12-12 "Setup Phase Model: Explicit Phase Inputs and an Enumerated `--only-phase`
// Allow-List"; rows SET45, SET47)
// ---------------------------------------------------------------------------

/// The fake root alone (type, mode, content): what only a root process may change.
fn root_tree(h: &Harness) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    snapshot_into(&h.root, &h.root, &mut map);
    map
}

/// `--yes --only-phase companion` plus the Tailscale login and node name.
fn run_companion_only(h: &Harness, extra: &[&str]) -> Output {
    let mut args = vec![
        "--yes",
        "--only-phase",
        "companion",
        "--tailscale-login",
        LOGIN,
        "--rp-id",
        RP_ID,
    ];
    args.extend_from_slice(extra);
    h.run(&args)
}

/// SET45: after exit 5 (every other phase finished, the companion rolled back),
/// `--only-phase companion` sets the companion up alone, as the user: no escalation, no root
/// call, no package, toolchain, build, install, access, enrollment or lock-screen step, the fake
/// root untouched; the same configuration and units as a full run. A second run is `already
/// done` and changes nothing; a dry run changes nothing.
#[test]
fn test_set45_only_phase_companion_retries_the_companion_alone() {
    let mut h = Harness::new("onlycomp");
    h.set_env("STUB_REMOTE_RC", "78");
    let first = h.run_companion(&[]);
    assert_eq!(code(&first), 5, "{}", text(&first));
    assert!(
        !h.remote_toml().exists(),
        "the failed companion is rolled back"
    );
    h.unset_env("STUB_REMOTE_RC");

    let root_before = root_tree(&h);
    let dry = run_companion_only(&h, &["--dry-run"]);
    assert_eq!(code(&dry), 0, "{}", text(&dry));
    assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    assert!(!h.remote_toml().exists(), "a dry run writes nothing");

    let out = run_companion_only(&h, &[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    assert_no_forbidden_calls(&lines);
    assert!(
        !lines.iter().any(|l| l.starts_with("uid=0 ")),
        "nothing runs as root: {lines:?}"
    );
    for absent in [
        &["sudo"][..],
        &["pacman -S"],
        &["cargo-env"],
        &["install_rustup.sh"],
        &["uid=1000 install.sh"],
        &["add-user"],
        &["soos-enroll"],
        &["wait_daemon_ready.sh"],
        &["gnome-extensions"],
        &["--system-phase"],
    ] {
        assert!(
            !has_line(&lines, absent),
            "the companion-only run must not run {absent:?}: {lines:?}"
        );
    }
    let install = find_line(&lines, &["uid=1000 install_remote.sh"]);
    let validate = find_line(&lines, &["uid=1000 soos-remote --config", "passkeys list"]);
    let enable = find_line(
        &lines,
        &["uid=1000 systemctl --user enable --now soos-remote.service"],
    );
    assert!(install < validate && validate < enable, "{lines:?}");
    assert_eq!(
        fs::read_to_string(h.remote_toml()).expect("remote.toml"),
        managed_remote([true, false, true, true, true, true, false, true])
    );
    assert_eq!(mode_of(&h.remote_toml()), 0o600);
    assert!(h.user_unit("soos-remote.service", "enabled"));
    assert!(h.user_unit("soos-remote.service", "active"));
    let t = text(&out);
    assert!(
        t.contains("[PLAN] other phases: not run (--only-phase companion)"),
        "{t}"
    );
    assert!(
        t.contains("[DONE] companion: soos-remote.service running"),
        "{t}"
    );
    for phase in [
        "packages",
        "build",
        "system",
        "access",
        "verify",
        "enrollment",
        "state",
    ] {
        assert!(
            !t.contains(&format!("[PLAN] {phase}:"))
                && !t.contains(&format!("[DONE] {phase}"))
                && !t.contains(&format!("[FAIL] {phase}")),
            "{phase} must not run:\n{t}"
        );
    }
    assert_eq!(root_before, root_tree(&h), "the fake root is never written");

    // Idempotent: everything is already done, nothing changes.
    let before = h.snapshot();
    let again = run_companion_only(&h, &[]);
    assert_eq!(code(&again), 0, "{}", text(&again));
    let t = text(&again);
    assert!(t.contains("[PLAN] companion config: already done"), "{t}");
    assert!(t.contains("[DONE] companion: already up to date"), "{t}");
    for absent in [
        &["systemctl --user enable"][..],
        &["systemctl --user start"],
        &["systemctl --user restart"],
    ] {
        assert!(!has_line(&h.log_lines(), absent), "{absent:?}");
    }
    assert_eq!(
        before,
        h.snapshot(),
        "a second companion-only run changes nothing"
    );

    // A new failure rolls back as in a full run and exits 5.
    let good = fs::read_to_string(h.remote_toml()).unwrap();
    h.set_env("STUB_REMOTE_RC", "78");
    let out = run_companion_only(&h, &["--remote-unlock", "on"]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert!(text(&out).contains("[FAIL] companion"), "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        good,
        "the failed companion-only run restores the configuration"
    );
    assert_eq!(mode_of(&h.remote_toml()), 0o600);
    assert!(!h.log_lines().iter().any(|l| l.starts_with("uid=0 ")));
}

/// SET45: refused combinations and preconditions: exit 2 before any change, read-only calls
/// only. An option of another phase, a root start, no installed soos, a companion that would be
/// skipped, the access phase not done, and the push sender socket not listening.
#[test]
fn test_set45_only_phase_companion_refusals_and_preconditions() {
    let mut h = Harness::new("onlycomp_refused");
    h.set_env("STUB_REMOTE_RC", "78");
    assert_eq!(code(&h.run_companion(&["--push", "off"])), 5);
    h.unset_env("STUB_REMOTE_RC");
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
    for extra in [
        &["--no-enroll"][..],
        &["--enroll-other-user"],
        &["--reinstall"],
        &["--skip-packages"],
        &["--presence", "off"],
        &["--lock-widget", "on"],
        &["--no-remote"],
    ] {
        let mut args = vec!["--yes", "--only-phase", "companion"];
        args.extend_from_slice(extra);
        refused(&h, &args, "--only-phase companion only takes");
    }
    // Nothing to retry: no login and node name, and no remote.toml that names them.
    refused(
        &h,
        &["--yes", "--only-phase", "companion"],
        "nothing to retry",
    );
    // The access phase has not run.
    fs::rename(h.state.join("in_group"), h.state.join("in_group.off")).unwrap();
    refused(
        &h,
        &[
            "--yes",
            "--only-phase",
            "companion",
            "--tailscale-login",
            LOGIN,
            "--rp-id",
            RP_ID,
        ],
        "the access phase has not run",
    );
    fs::rename(h.state.join("in_group.off"), h.state.join("in_group")).unwrap();
    // Push on, but the system socket is not listening (only the system phase enables it).
    let socket = format!("soos-push-sender@{}.socket", real_uid());
    h.set_env("STUB_SYSTEM_OFF_UNIT", &socket);
    refused(
        &h,
        &[
            "--yes",
            "--only-phase",
            "companion",
            "--tailscale-login",
            LOGIN,
            "--rp-id",
            RP_ID,
            "--push",
            "on",
        ],
        &format!("{socket} is not enabled and listening"),
    );
    h.unset_env("STUB_SYSTEM_OFF_UNIT");
    assert_eq!(before, h.snapshot(), "refused runs write nothing");

    // Started as root: refused (the companion runs as the session owner, never as root).
    let mut root = Harness::new("onlycomp_root");
    root.set_env("STUB_AS_ROOT", "1");
    root.set_env("SUDO_USER", "alice");
    let before = root.snapshot();
    let out = root.run(&["--yes", "--only-phase", "companion"]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("never as root"), "{}", text(&out));
    assert!(root.log_lines().iter().all(|l| is_read_only_call(l)));
    assert_eq!(before, root.snapshot());

    // Not installed yet.
    let fresh = Harness::new("onlycomp_fresh");
    let before = fresh.snapshot();
    let out = run_companion_only(&fresh, &[]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(
        text(&out).contains("run setup without --only-phase first"),
        "{}",
        text(&out)
    );
    assert!(fresh.log_lines().iter().all(|l| is_read_only_call(l)));
    assert_eq!(before, fresh.snapshot());
}

/// SET45: the camera view needs the daemon `[preview]` section only the system phase creates:
/// with the read path pointed at the fake root and no `daemon.toml`, the companion-only run is
/// refused before any change.
#[test]
fn test_set45_only_phase_companion_needs_the_daemon_preview_section() {
    let h = Harness::new("onlycomp_preview");
    let first = h.run_companion(&["--camera-view", "off"]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    srp_point_read_paths_at_fake_root(&h);
    assert!(!h.daemon_toml().exists());
    let before = h.snapshot();
    let out = run_companion_only(&h, &["--camera-view", "on"]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(
        text(&out).contains("which only the system phase creates or reads"),
        "{}",
        text(&out)
    );
    assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    assert_eq!(before, h.snapshot());
}

/// SET52 (GitHub #707.8 second PR, review findings of the first PR): the companion-only run
/// without cargo is refused before any change and names the toolchain phase; with the camera
/// view on and a `daemon.toml` that exists but the user cannot read, it is refused with its own
/// message, which sends the user to the whole setup (the system phase reads the file as root)
/// instead of back to `--only-phase companion`; both never escalate (owner decision of
/// 2026-12-12: the companion retry never escalates).
#[test]
fn test_set52_companion_only_refusals_without_cargo_or_with_unreadable_daemon_toml() {
    let mut h = Harness::new("onlycomp_nocargo");
    h.set_env("STUB_REMOTE_RC", "78");
    assert_eq!(code(&h.run_companion(&["--push", "off"])), 5);
    h.unset_env("STUB_REMOTE_RC");
    for cargo in [h.dir.join("stubs/cargo"), h.home.join(".cargo/bin/cargo")] {
        if cargo.exists() {
            fs::remove_file(&cargo).unwrap();
        }
    }
    let before = h.snapshot();
    let out = run_companion_only(&h, &["--push", "off"]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    let t = text(&out);
    assert!(t.contains("No cargo for"), "{t}");
    assert!(t.contains("the toolchain phase has not run"), "{t}");
    assert!(t.contains("run the whole setup instead"), "{t}");
    let lines = h.log_lines();
    assert!(lines.iter().all(|l| is_read_only_call(l)), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("sudo")), "{lines:?}");
    assert_eq!(before, h.snapshot());

    let h = Harness::new("onlycomp_unreadable");
    let first = h.run_companion(&["--camera-view", "off"]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    srp_point_read_paths_at_fake_root(&h);
    fs::create_dir_all(h.daemon_toml().parent().unwrap()).unwrap();
    fs::write(h.daemon_toml(), "[preview]\nenabled = true\n").unwrap();
    fs::set_permissions(h.daemon_toml(), fs::Permissions::from_mode(0o644)).unwrap();
    // The snapshot reads every file: it is taken while the file is readable, then the file is
    // made unreadable for the run and readable again for the second snapshot.
    let before = h.snapshot();
    fs::set_permissions(h.daemon_toml(), fs::Permissions::from_mode(0o000)).unwrap();
    let out = run_companion_only(&h, &["--camera-view", "on"]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    let t = text(&out);
    assert!(t.contains("alice cannot read it"), "{t}");
    assert!(
        t.contains("Retry the whole setup instead (./scripts/setup.sh without --only-phase)"),
        "{t}"
    );
    assert!(
        !t.contains("which only the system phase creates or reads"),
        "the absent-file message would send the user round in a loop: {t}"
    );
    let lines = h.log_lines();
    assert!(lines.iter().all(|l| is_read_only_call(l)), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("sudo")), "{lines:?}");
    assert_eq!(mode_of(&h.daemon_toml()), 0, "the file is left as it was");
    fs::set_permissions(h.daemon_toml(), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(before, h.snapshot());
}

// ---------------------------------------------------------------------------
// PR B of the owner decisions of 2026-10-23: Tailscale exposure through
// scripts/setup_exposure.sh (spec AI/architect_spec_one_command_setup.md sections 7 and 19;
// rows STX17-STX24; the helper's own contracts are in setup_exposure_contract.rs)
// ---------------------------------------------------------------------------

/// A running, signed-in node: version, status and an empty serve configuration.
const STUB_TS_RUNNING: &str = r#"
case "$*" in
    version*) printf '1.106.4\n  tailscale commit: stub\n' ;;
    "status --json --peers=false")
        printf '{"BackendState":"Running","Self":{"DNSName":"%s.","UserID":7,"Tags":[],"CapMap":{"https":null,"funnel":null}},"User":{"7":{"LoginName":"%s"}}}\n' "${STUB_TS_HOST:-pc.tail1234.ts.net}" "${STUB_TS_LOGIN:-owner.login@example.com}"
        ;;
    "serve status --json") echo '{}' ;;
    *) exit 64 ;;
esac
"#;

impl Harness {
    /// The default stub becomes a running node and `jq` the real one (the detection parses).
    fn running_tailscale(&self) {
        let stubs = self.dir.join("stubs");
        let bash = bash_path();
        let baked = format!(
            "#!{}\n: \"${{STUB_LOG:={}}}\"\n",
            bash.display(),
            self.log.display()
        );
        write_exec(
            &stubs.join("tailscale"),
            &format!("{baked}{STUB_PROLOGUE}{STUB_TS_RUNNING}"),
        );
        let path_var = std::env::var_os("PATH").expect("PATH");
        let jq = std::env::split_paths(&path_var)
            .map(|d| d.join("jq"))
            .find(|p| is_executable(p) && !p.starts_with(&self.dir))
            .expect("the real jq");
        fs::remove_file(stubs.join("jq")).expect("jq stub");
        std::os::unix::fs::symlink(jq, stubs.join("jq")).expect("jq");
    }
}

fn tailscale_calls(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter(|l| l.split_whitespace().nth(1) == Some("tailscale"))
        .map(|l| l.split_whitespace().skip(2).collect::<Vec<_>>().join(" "))
        .collect()
}

/// STX17 (STX-B1): a dry run on a running node reads the node (version, status, serve status)
/// and nothing else: no change, no probe, nothing written, the login never printed.
#[test]
fn test_stx_b1_dry_run_with_running_tailscale_only_reads() {
    let h = Harness::new("stx_dry");
    h.running_tailscale();
    let before = h.snapshot();
    let out = h.run(&["--dry-run"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains(&format!("node {RP_ID}"))
            && t.contains("login from this PC's Tailscale account"),
        "{t}"
    );
    assert!(t.contains("[PLAN] tailscale:"), "{t}");
    assert!(!t.contains(LOGIN), "the login is never printed:\n{t}");
    let lines = h.log_lines();
    assert!(lines.iter().all(|l| is_read_only_call(l)), "{lines:?}");
    let ts = tailscale_calls(&lines);
    assert!(
        ts.contains(&"status --json --peers=false".to_string())
            && ts.contains(&"serve status --json".to_string()),
        "{ts:?}"
    );
    assert!(
        lines
            .iter()
            .all(|l| !matches!(l.split_whitespace().nth(1), Some("dig" | "curl"))),
        "no probe in a dry run: {lines:?}"
    );
    assert_eq!(before, h.snapshot(), "a dry run writes nothing");
}

/// STX18 (STX-B2, spec 7.1): `--yes` without identity options takes the login and node name
/// of this PC's Tailscale node; the login is written only into remote.toml.
#[test]
fn test_stx_b2_yes_without_identity_uses_the_detected_identity() {
    let h = Harness::new("stx_ident");
    h.running_tailscale();
    let out = h.run(&["--yes"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert_eq!(
        fs::read_to_string(h.remote_toml()).expect("remote.toml"),
        managed_remote([true, false, true, true, true, true, false, true])
    );
    assert!(!t.contains(LOGIN), "the login is never printed:\n{t}");
    let lines = h.log_lines();
    assert_no_forbidden_calls(&lines);
    assert!(
        lines.iter().all(|l| !l.contains(LOGIN)),
        "never in a command line: {lines:?}"
    );
    let escalate = &lines[find_line(&lines, &["uid=1000 sudo", "--system-phase"])];
    assert!(
        !escalate.contains(LOGIN) && !escalate.contains(RP_ID) && !escalate.contains("--rp-id"),
        "{escalate}"
    );
    // The harness runtime directory is not /run/user/<uid>: the exposure stays printed.
    assert!(
        t.contains("[PLAN] tailscale: printed only - the companion socket is outside /run/user/"),
        "{t}"
    );
    assert!(!escalate.contains("--tailscale-expose"), "{escalate}");
}

/// STX19 (STX-B12, R1-8): a configured identity wins over the node's; a differing login is
/// reported without naming either login.
#[test]
fn test_stx_b12_configured_identity_wins_over_detection() {
    let mut h = Harness::new("stx_prec");
    h.running_tailscale();
    h.set_env("STUB_TS_LOGIN", "other.login@example.com");
    h.set_env("STUB_TS_HOST", "other.tail1234.ts.net");
    let out = h.run_companion(&[]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert_eq!(
        fs::read_to_string(h.remote_toml()).expect("remote.toml"),
        managed_remote([true, false, true, true, true, true, false, true])
    );
    assert!(
        t.contains("[WARN]")
            && t.contains("The configured login differs from this PC's Tailscale account"),
        "{t}"
    );
    assert!(
        t.contains("differs from this PC's Tailscale name other.tail1234.ts.net"),
        "{t}"
    );
    assert!(
        !t.contains("other.login@example.com") && !t.contains(LOGIN),
        "{t}"
    );
}

/// STX20 (STX-B9, STX-B16): `--no-tailscale` reads only the version and prints the old plan
/// line; the default stub (state unreadable) installs, starts and signs in nothing.
#[test]
fn test_stx_b9_no_tailscale_and_unreadable_state_change_nothing() {
    let h = Harness::new("stx_nots");
    let out = h.run_companion(&["--no-tailscale"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains("[PLAN] tailscale: printed only - setup runs no tailscale serve or funnel command; the steps are printed at the end"), "{t}");
    assert!(
        tailscale_calls(&h.log_lines())
            .iter()
            .all(|c| c.starts_with("version")),
        "{:?}",
        h.log_lines()
    );

    let h = Harness::new("stx_unread");
    let out = h.run_companion(&[]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let lines = h.log_lines();
    assert_no_forbidden_calls(&lines);
    let escalate = &lines[find_line(&lines, &["uid=1000 sudo", "--system-phase"])];
    assert!(!escalate.contains("--tailscale-"), "{escalate}");
    assert!(
        !has_line(&lines, &["pacman -S", "tailscale"])
            && !tailscale_calls(&lines).contains(&"up".to_string())
    );
    assert!(t.contains("the Tailscale state cannot be read"), "{t}");
    assert!(
        t.contains("tailscale funnel --bg unix:"),
        "the printed steps stay:\n{t}"
    );
}

/// Runs `call` in bash with the named setup.sh functions loaded (no other part of setup.sh
/// runs) after `prelude`.
fn run_functions(names: &[&str], prelude: &str, call: &str, stdin: &str) -> Output {
    let setup = workspace_root().join(SETUP);
    let mut script = String::from("set -euo pipefail\n");
    for name in names {
        script.push_str(&format!(
            "source <(sed -n '/^{name}() {{/,/^}}/p' '{}')\n",
            setup.display()
        ));
    }
    script.push_str(
        "info() { printf '[INFO]  %s\\n' \"$*\"; }\nwarn() { printf '[WARN]  %s\\n' \"$*\"; }\n",
    );
    script.push_str("plan() { printf '[PLAN] %s: %s - %s\\n' \"$1\" \"$2\" \"$3\"; }\n");
    script.push_str(prelude);
    script.push('\n');
    script.push_str(call);
    let mut child = Command::new(bash_path())
        .arg("-c")
        .arg(script)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("bash");
    use std::io::Write as _;
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(stdin.as_bytes())
        .expect("write");
    child.wait_with_output().expect("wait")
}

/// STX21 (spec 7.2, STX-B13, OD-Q1 triggers): the exposure decision table.
#[test]
fn test_stx_decide_exposure_table() {
    const NAMES: [&str; 3] = [
        "decide_exposure",
        "tailscale_install_supported",
        "decide_recovery",
    ];
    let base = "NO_TAILSCALE=false; EXPOSURE_HELPER_OK=true; ONLY_PHASE=''; TSD_STATE=Running; \
                TSD_HANDLER=none; TSD_HTTPS=yes; TSD_FUNNEL_CAP=yes; COMPANION_RUN=true; \
                CONFIG_ACTION=create; REMOTE_CONFIG=/x/remote.toml; TARGET_UID=1000; \
                XDG_RUNTIME_DIR=/run/user/1000; DRY_RUN=false; COMPANION_DECLINED=false; SKIP_PACKAGES=false; FAMILY=arch; \
                OS_ID=arch; OS_CODENAME=''; NO_TS_RECOVER=false; LOCAL_SEAT=true; \
                declare -A FEATURE_VALUE=([allow_funnel]=true)";
    let decide = |extra: &str| {
        let out = run_functions(
            &NAMES,
            &format!("{base}; {extra}"),
            "decide_exposure; printf '%s|%s|%s|%s' \"$EXPOSE\" \"$TS_SETUP\" \"$FUNNEL_UNAVAILABLE\" \"$EXPOSE_REASON\"",
            "",
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    for (extra, want) in [
        ("", "funnel||false|"),
        ("FEATURE_VALUE[allow_funnel]=false", "serve||false|"),
        ("TSD_FUNNEL_CAP=no", "serve||true|"),
        ("TSD_HANDLER=ours", "funnel||false|"),
        ("TSD_HANDLER=foreign", "printed||false|HTTPS port 443 of this node already serves something else; setup never replaces it"),
        ("TSD_HTTPS=no", "printed||false|HTTPS certificates are off"),
        ("XDG_RUNTIME_DIR=/tmp/x", "printed||false|the companion socket is outside /run/user/1000"),
        ("NO_TAILSCALE=true", "printed||false|--no-tailscale"),
        ("EXPOSURE_HELPER_OK=false", "printed||false|scripts/setup_exposure.sh is missing"),
        ("TSD_STATE=unavailable", "printed||false|the Tailscale state cannot be read"),
        ("TSD_STATE=absent", "funnel|install|false|"),
        ("TSD_STATE=absent; SKIP_PACKAGES=true", "printed||false|Tailscale is not installed"),
        ("TSD_STATE=absent; FAMILY=debian; OS_ID=linuxmint; OS_CODENAME=wilma", "printed||false|Tailscale is not installed"),
        ("TSD_STATE=daemon-down", "funnel|start|false|"),
        ("TSD_STATE=NeedsLogin", "printed||false|this PC is not signed in"),
        ("TSD_STATE=absent; COMPANION_RUN=false", "printed|install|false|the phone companion is not set up in this run"),
        // Review fix: an empty login (the companion declined) installs and signs in nothing.
        ("TSD_STATE=absent; COMPANION_RUN=false; COMPANION_DECLINED=true", "printed||false|the phone companion was skipped"),
        ("TSD_STATE=NeedsLogin; COMPANION_RUN=false; COMPANION_DECLINED=true", "printed||false|the phone companion was skipped"),
        ("TSD_STATE=daemon-down; COMPANION_RUN=false; COMPANION_DECLINED=true", "printed||false|the phone companion was skipped"),
        ("TSD_STATE=absent; ONLY_PHASE=companion", "printed||false|Tailscale is not installed"),
        ("ONLY_PHASE=companion", "printed||false|--only-phase companion has no system phase"),
        ("CONFIG_ACTION=kept", "printed||false|/x/remote.toml is not managed by setup"),
    ] {
        let got = decide(extra);
        assert!(got.starts_with(want), "{extra:?}: {got:?} must start with {want:?}");
    }
    let recover = |extra: &str| {
        let out = run_functions(
            &NAMES,
            &format!("{base}; {extra}"),
            "decide_recovery; printf '%s|%s' \"$TS_RECOVER\" \"$TS_RECOVER_NOTE\"",
            "",
        );
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    assert_eq!(recover(""), "yes|");
    assert_eq!(
        recover("SSH_CONNECTION='192.168.1.20 50000 192.168.1.2 22'"),
        "yes|"
    );
    assert_eq!(
        recover("SSH_CONNECTION='100.101.102.103 50000 100.64.0.2 22'"),
        "no|SSH over the tailnet"
    );
    assert_eq!(
        recover("SSH_CONNECTION='fd7a:115c:a1e0::5 50000 fd7a:115c:a1e0::2 22'"),
        "no|SSH over the tailnet"
    );
    assert_eq!(
        recover("SSH_CONNECTION='?? 1 2 3'"),
        "no|SSH session of unknown origin"
    );
    assert_eq!(recover("NO_TS_RECOVER=true"), "no|--no-tailscale-recover");
    // Both empty answers of the identity prompts mark the companion as declined.
    let text = read_repo(SETUP);
    let start = text
        .find("\nresolve_companion() {")
        .expect("resolve_companion");
    let end = text[start + 1..].find("\n}\n").unwrap() + start + 1;
    assert_eq!(
        text[start..end].matches("COMPANION_DECLINED=true").count(),
        2
    );
}

/// STX22 (OD-Q2, STX-B17): the first Funnel exposure asks y/N; `N` or empty keeps the tailnet
/// only; `y` exposes and asks the reconnection consent; an existing Funnel is not asked again.
#[test]
fn test_stx_b17_first_funnel_exposure_asks_y_n() {
    let ask = |extra: &str, answers: &str| {
        let out = run_functions(
            &["ask_exposure_questions"],
            &format!("INTERACTIVE=true; EXPOSE=funnel; TSD_HANDLER=none; TSD_FUNNEL=off; TS_RECOVER=yes; TS_RECOVER_NOTE=''; COMPANION_RP_ID={RP_ID}; declare -A FEATURE_VALUE=() FEATURE_NOTE=(); {extra}"),
            "ask_exposure_questions; printf '\\n%s|%s' \"$EXPOSE\" \"$TS_RECOVER\"",
            answers,
        );
        let t = String::from_utf8_lossy(&out.stdout).to_string();
        t.lines().last().unwrap_or_default().to_string()
    };
    assert_eq!(ask("", "N\n"), "serve|yes");
    assert_eq!(ask("", "\n"), "serve|yes");
    assert_eq!(ask("", "y\n\n"), "funnel|yes");
    assert_eq!(ask("", "y\nn\n"), "funnel|no");
    assert_eq!(
        ask("TSD_HANDLER=ours; TSD_FUNNEL=on", "n\n"),
        "funnel|no",
        "only the consent is asked"
    );
    assert_eq!(
        ask("INTERACTIVE=false", "n\nn\n"),
        "funnel|yes",
        "--yes asks nothing"
    );
    // Review fix: an N is remembered (allow_funnel = false, and the camera view over Funnel
    // that needs it), so a later --yes or wizard run never turns Funnel on without asking.
    let features = |answers: &str| {
        let out = run_functions(
            &["ask_exposure_questions"],
            &format!("INTERACTIVE=true; EXPOSE=funnel; TSD_HANDLER=none; TSD_FUNNEL=off; TS_RECOVER=yes; TS_RECOVER_NOTE=''; COMPANION_RP_ID={RP_ID}; \
                      declare -A FEATURE_VALUE=([allow_funnel]=true [camera_view_funnel]=true [camera_view]=true); declare -A FEATURE_NOTE=()"),
            "ask_exposure_questions >/dev/null; printf '%s|%s|%s' \"${FEATURE_VALUE[allow_funnel]}\" \"${FEATURE_VALUE[camera_view_funnel]}\" \"${FEATURE_VALUE[camera_view]}\"",
            answers,
        );
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    assert_eq!(features("N\n"), "false|false|true");
    assert_eq!(features("y\n\n"), "true|true|true");
    // Review follow-up of #855 (MINOR, GitHub #707): an N on a managed remote.toml that already
    // matched (allow_funnel = true from an earlier --no-tailscale run) must still be saved: the
    // planned action becomes a rewrite and the units are no longer reported as current.
    let action = |config_action: &str, answers: &str| {
        let out = run_functions(
            &["ask_exposure_questions"],
            &format!("INTERACTIVE=true; EXPOSE=funnel; TSD_HANDLER=none; TSD_FUNNEL=off; TS_RECOVER=no; TS_RECOVER_NOTE=''; COMPANION_RP_ID={RP_ID}; \
                      CONFIG_ACTION='{config_action}'; UNITS_CURRENT=true; \
                      declare -A FEATURE_VALUE=([allow_funnel]=true); declare -A FEATURE_NOTE=()"),
            "ask_exposure_questions >/dev/null; printf '%s|%s' \"$CONFIG_ACTION\" \"$UNITS_CURRENT\"",
            answers,
        );
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    assert_eq!(action("already done", "N\n"), "rewrite|false");
    assert_eq!(action("already done", "y\n"), "already done|true");
    for kept in ["create", "replace", "backup", "rewrite"] {
        assert_eq!(
            action(kept, "N\n"),
            format!("{kept}|true"),
            "a write already planned stays as it is"
        );
    }
}

/// STX23 (spec 7.6, 7.7, 4.1, STX-B10): the outcome after the companion phase comes from the
/// live state; a Funnel that does not answer 200 from outside, a down node or a missing
/// handler is exit 8, and earlier codes win.
#[test]
fn test_stx_b10_outcome_and_exit_precedence() {
    let dir = std::env::temp_dir().join(format!("soos_stx_outcome_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let helper = dir.join("helper.sh");
    fs::write(
        &helper,
        "case \"$1\" in\n  detect) printf 'state=%s\\nhandler=%s\\nfunnel=%s\\n' \"$H_STATE\" \"$H_HANDLER\" \"$H_FUNNEL\" ;;\n  probe) printf 'result=%s\\n' \"$H_RESULT\" ;;\n  hint) echo \"hint $2\" ;;\nesac\n",
    )
    .unwrap();
    const NAMES: [&str; 5] = [
        "exposure_outcome",
        "exposure_detect",
        "final_exit_code",
        "valid_rp_id",
        "valid_login",
    ];
    let run = |extra: &str| {
        let out = run_functions(
            &NAMES,
            &format!(
                "EXPOSURE_HELPER_OK=true; EXPOSURE_HELPER='{}'; TARGET_UID=1000; COMPANION_RP_ID={RP_ID}; \
                 FUNNEL_UNAVAILABLE=false; EXIT_FUNNEL=8; MAX_HOST_LEN=253; MAX_LOGIN_LEN=254; EXPOSE=funnel; \
                 export H_STATE=Running H_HANDLER=ours H_FUNNEL=on H_RESULT=answered:200; {extra}",
                helper.display()
            ),
            "exposure_outcome; printf '\\nexit=%s %s %s' \"$(final_exit_code 0 0)\" \"$(final_exit_code 0 5)\" \"$(final_exit_code 3 0)\"",
            "",
        );
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    let t = run("");
    assert!(
        t.contains(&format!(
            "[OK] companion: https://{RP_ID}/ answers from the Internet"
        )) && t.ends_with("exit=0 5 3"),
        "{t}"
    );
    let t = run("H_RESULT=answered:502");
    assert!(
        t.contains("[WARN]")
            && t.contains("journalctl --user -u soos-remote")
            && t.contains("hint unverified")
            && t.ends_with("exit=8 5 3"),
        "{t}"
    );
    let t = run("H_STATE=Stopped");
    assert!(t.contains("hint down") && t.ends_with("exit=8 5 3"), "{t}");
    let t = run("H_FUNNEL=off");
    assert!(
        t.contains("[FAIL] funnel: not configured") && t.ends_with("exit=8 5 3"),
        "{t}"
    );
    let t = run("H_HANDLER=unknown");
    assert!(
        t.contains("answers from the Internet") && t.ends_with("exit=0 5 3"),
        "a handler the user cannot read is judged by the probe: {t}"
    );
    let t = run("EXPOSE=serve; H_FUNNEL=off");
    assert!(
        t.contains("is published on the tailnet") && t.ends_with("exit=0 5 3"),
        "{t}"
    );
    let t = run("EXPOSE=serve; FUNNEL_UNAVAILABLE=true");
    assert!(
        t.ends_with("exit=8 5 3"),
        "Funnel requested without the attribute: {t}"
    );
    let t = run("EXPOSE=printed; H_STATE=Stopped");
    assert!(
        t.ends_with("exit=0 5 3") && !t.contains("hint"),
        "a printed run never changes the exit code: {t}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Writes `prelude` and `call` with the named setup.sh functions loaded into `dir/run.sh`
/// (the script of [`run_functions`]) and runs it under util-linux `script`, so its stdout is a
/// pseudo-terminal; returns the transcript (`\r\n` folded to `\n`).
fn run_functions_on_pty(dir: &Path, names: &[&str], prelude: &str, call: &str) -> String {
    let setup = workspace_root().join(SETUP);
    let mut script = String::from("set -euo pipefail\n");
    for name in names {
        script.push_str(&format!(
            "source <(sed -n '/^{name}() {{/,/^}}/p' '{}')\n",
            setup.display()
        ));
    }
    script.push_str(
        "info() { printf '[INFO]  %s\\n' \"$*\"; }\nwarn() { printf '[WARN]  %s\\n' \"$*\"; }\n",
    );
    script.push_str(prelude);
    script.push('\n');
    script.push_str(call);
    let file = dir.join("run.sh");
    fs::write(&file, script).expect("write run.sh");
    let out = Command::new("script")
        .args(["-qec"])
        .arg(format!("{} {}", bash_path().display(), file.display()))
        .arg("/dev/null")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .expect("util-linux script");
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}

/// STX24 (OD-Q3, STX-B18), amended by the owner decision of 2026-12-13 (GitHub #707/#735,
/// SPP1): the pairing QR code of `soos-remote phone` is shown only at the end of an interactive
/// local-seat run with the companion running and our handler published, on the terminal
/// itself (the stub draws its sentinel only when its stdout is a terminal); the USB install
/// step runs before it; every other run never calls it.
/// Old -> new: the stub answered `enroll-code` with `CODE-424242` on any stdout and the steps
/// said "Type the code shown below"; now it answers `phone` with a QR sentinel on a pty only,
/// and the steps say "Scan the QR code below".
#[test]
fn test_stx_b18_pairing_qr_only_when_guarded() {
    let dir = std::env::temp_dir().join(format!("soos_stx_enroll_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    write_exec(
        &dir.join("soos-remote"),
        &format!(
            "#!{}\ntouch '{}/called'\n[[ \"$1\" == phone && -t 1 ]] || exit 1\necho 'QR-SENTINEL-7731'\n",
            bash_path().display(),
            dir.display()
        ),
    );
    let prelude = |extra: &str| {
        format!(
            "BIN_DIR='{}'; COMPANION_RP_ID={RP_ID}; INTERACTIVE=true; LOCAL_SEAT=true; COMPANION_OK=true; \
             TSD_STATE=Running; TSD_HANDLER=ours; install_android_app_usb() {{ echo USB-STEP; }}; {extra}",
            dir.display()
        )
    };
    let run = |extra: &str| {
        let _ = fs::remove_file(dir.join("called"));
        let t = run_functions_on_pty(
            &dir,
            &["show_phone_pairing"],
            &prelude(extra),
            "show_phone_pairing",
        );
        (t, dir.join("called").exists())
    };
    let (t, called) = run("");
    assert!(
        called
            && t.contains("QR-SENTINEL-7731")
            && t.contains("turn the Tailscale VPN ON")
            && t.contains("Scan the QR code below")
            && t.contains("Open in the soos app")
            && t.contains(&format!("https://{RP_ID}/")),
        "{t}"
    );
    let usb = t.find("USB-STEP").expect("the USB step runs");
    assert!(
        usb < t.find("QR-SENTINEL-7731").unwrap(),
        "USB install first: {t}"
    );
    for extra in [
        "INTERACTIVE=false",
        "LOCAL_SEAT=false",
        "COMPANION_OK=false",
        "TSD_HANDLER=none",
        "TSD_STATE=Stopped",
    ] {
        let (t, called) = run(extra);
        assert!(!called && !t.contains("QR-SENTINEL"), "{extra}: {t}");
    }
    // The USB step needs the companion and an interactive local seat, not the serve handler.
    for (extra, usb) in [
        ("TSD_HANDLER=none", true),
        ("TSD_STATE=Stopped", true),
        ("INTERACTIVE=false", false),
        ("LOCAL_SEAT=false", false),
        ("COMPANION_OK=false", false),
    ] {
        assert_eq!(run(extra).0.contains("USB-STEP"), usb, "{extra}");
    }
    // Off a terminal (a pipe), the sentinel never appears: the code is drawn only for a pty.
    let out = run_functions(
        &["show_phone_pairing"],
        &prelude(""),
        "show_phone_pairing",
        "",
    );
    let piped = String::from_utf8_lossy(&out.stdout);
    assert!(
        !piped.contains("QR-SENTINEL") && piped.contains("soos-remote phone at this PC"),
        "{piped}"
    );
    let _ = fs::remove_dir_all(&dir);
    // A --yes run (u6 and the runs above) never calls it.
    let h = Harness::new("stx_noenroll");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(!has_line(&h.log_lines(), &["enroll-code"]));
    assert!(!has_line(&h.log_lines(), &["soos-remote phone"]));
}

/// SPP1 (owner decision of 2026-12-13, GitHub #735/#707): setup.sh's own part of the USB
/// install only starts `scripts/setup_android_app.sh install`, as the user, when an `adb` is
/// already on PATH, and never fails; the download and the checks live in the helper, so
/// setup.sh itself still downloads nothing (SET3).
#[test]
fn test_spp1_setup_starts_the_helper_only_with_adb() {
    let dir = std::env::temp_dir().join(format!("soos_spp1_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let (with_adb, without) = (dir.join("with_adb"), dir.join("without"));
    fs::create_dir_all(&with_adb).unwrap();
    fs::create_dir_all(&without).unwrap();
    let shebang = format!("#!{}\n", bash_path().display());
    write_exec(&with_adb.join("adb"), &format!("{shebang}echo ADB-RAN\n"));
    let helper = dir.join("helper.sh");
    fs::write(&helper, "echo \"HELPER $*\"\nexit 9\n").unwrap();
    let run = |extra: &str| {
        let out = run_functions(
            &["install_android_app_usb"],
            &format!(
                "IS_ROOT=false; ANDROID_HELPER='{}'; PATH='{}:/usr/bin:/bin'; {extra}",
                helper.display(),
                with_adb.display()
            ),
            "install_android_app_usb; echo \"rc=$?\"",
            "",
        );
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    assert_eq!(
        run(""),
        "HELPER install\nrc=0\n",
        "a failing helper never fails setup"
    );
    assert_eq!(run("IS_ROOT=true"), "rc=0\n");
    assert_eq!(run(&format!("PATH='{}'", without.display())), "rc=0\n");
    assert_eq!(run("ANDROID_HELPER=/nonexistent"), "rc=0\n");
    let _ = fs::remove_dir_all(&dir);
    let text = read_repo(SETUP);
    assert!(text.contains("ANDROID_HELPER=\"${SCRIPT_DIR}/setup_android_app.sh\""));
    assert!(is_executable(
        &workspace_root().join("scripts/setup_android_app.sh")
    ));
}

/// SPP2-SPP4 (owner decision of 2026-12-13, GitHub #735/#707): `scripts/setup_android_app.sh`.
/// Only for exactly one authorized USB phone; the APK of the latest release is fetched over
/// HTTPS only, bounded, checked against its `.sha256` and against the pinned signer certificate
/// by apksigner before `adb install -r`; every other case is one `[SKIP] android app:` line (or
/// nothing when no phone is there) and the helper always exits 0.
#[test]
fn test_spp_usb_install_only_of_a_verified_apk() {
    let dir = std::env::temp_dir().join(format!("soos_spp_usb_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let (full, no_apksigner, tools, release, repo, tmp) = (
        dir.join("stubs_full"),
        dir.join("stubs_no_apksigner"),
        dir.join("tools"),
        dir.join("release"),
        dir.join("repo"),
        dir.join("tmp"),
    );
    for d in [&full, &no_apksigner, &tools, &release, &tmp] {
        fs::create_dir_all(d).unwrap();
    }
    let calls = dir.join("calls");
    let shebang = format!("#!{}\n", bash_path().display());
    let adb = format!(
        "{shebang}printf 'adb %s\\n' \"$*\" >> '{}'\ncase \"$1\" in\n  devices) [[ -z \"${{FAKE_ADB_SLEEP:-}}\" ]] || sleep \"$FAKE_ADB_SLEEP\"; printf '%b' \"$FAKE_ADB_DEVICES\" ;;\n  -s) exit \"${{FAKE_INSTALL_RC:-0}}\" ;;\nesac\n",
        calls.display()
    );
    let curl = format!(
        "{shebang}printf 'curl %s\\n' \"$*\" >> '{rel}/../calls'\nout=''; url=''; prev=''\nfor a in \"$@\"; do [[ \"$prev\" == --output ]] && out=\"$a\"; prev=\"$a\"; url=\"$a\"; done\n[[ -f '{rel}'/\"${{url##*/}}\" ]] || exit 22\ncp '{rel}'/\"${{url##*/}}\" \"$out\"\n[[ -z \"${{FAKE_GROW:-}}\" || \"$url\" != *.apk ]] || truncate -s \"$FAKE_GROW\" \"$out\"\n",
        rel = release.display()
    );
    let apksigner = format!(
        "{shebang}printf 'apksigner %s\\n' \"$*\" >> '{}'\n[[ \"${{FAKE_APKSIGNER_RC:-0}}\" == 0 ]] || exit 1\nprintf '%b' \"$FAKE_SIGNERS\"\n",
        calls.display()
    );
    for (d, names) in [
        (&full, &["adb", "curl", "apksigner"][..]),
        (&no_apksigner, &["adb", "curl"][..]),
    ] {
        for name in names {
            let body = match *name {
                "adb" => &adb,
                "curl" => &curl,
                _ => &apksigner,
            };
            write_exec(&d.join(name), body);
        }
    }
    let path_var = std::env::var_os("PATH").expect("PATH");
    for tool in [
        "timeout",
        "stat",
        "sha256sum",
        "mktemp",
        "rm",
        "sleep",
        "cp",
        "id",
        "dirname",
        "truncate",
    ] {
        let found = std::env::split_paths(&path_var)
            .map(|d| d.join(tool))
            .find(|p| is_executable(p))
            .unwrap_or_else(|| panic!("{tool} on PATH"));
        std::os::unix::fs::symlink(&found, tools.join(tool)).unwrap();
    }
    // The helper runs from a checkout whose pinned certificate is spread over several lines, as
    // rustfmt writes it.
    fs::create_dir_all(repo.join("scripts")).unwrap();
    fs::create_dir_all(repo.join("crates/remote/src")).unwrap();
    fs::copy(
        workspace_root().join("scripts/setup_android_app.sh"),
        repo.join("scripts/setup_android_app.sh"),
    )
    .unwrap();
    let bytes: Vec<String> = (0u8..32).map(|b| format!("0x{b:02x}")).collect();
    let want: String = (0u8..32).map(|b| format!("{b:02x}")).collect();
    let pinned = format!(
        "pub const BUILT_IN_ANDROID_CERT_FINGERPRINT: [u8; 32] = [\n    {},\n    {},\n];\n",
        bytes[..16].join(", "),
        bytes[16..].join(", ")
    );
    let lib = repo.join("crates/remote/src/lib.rs");
    fs::write(&lib, &pinned).unwrap();
    fs::write(release.join("soos-android.apk"), b"fake apk bytes").unwrap();
    let sum = Command::new(tools.join("sha256sum"))
        .arg(release.join("soos-android.apk"))
        .output()
        .unwrap();
    let digest = String::from_utf8_lossy(&sum.stdout)[..64].to_string();
    fs::write(
        release.join("soos-android.apk.sha256"),
        format!("{digest}  soos-android.apk\n"),
    )
    .unwrap();

    let phone = "List of devices attached\\nR58M12345 device usb:1-2 product:p model:Pixel device:d transport_id:1\\n";
    let run = |path: &Path, envs: &[(&str, &str)]| -> (String, String) {
        let _ = fs::remove_file(&calls);
        let mut cmd = Command::new(bash_path());
        cmd.arg(repo.join("scripts/setup_android_app.sh"))
            .arg("install")
            .env_clear()
            .env("PATH", format!("{}:{}", path.display(), tools.display()))
            .env("LC_ALL", "C")
            .env("TMPDIR", &tmp)
            .env("FAKE_ADB_DEVICES", phone)
            .env(
                "FAKE_SIGNERS",
                format!("Signer #1 certificate SHA-256 digest: {want}\\n"),
            )
            .stdin(Stdio::null());
        for (k, v) in envs {
            cmd.env(k, v);
        }
        let out = cmd.output().expect("helper");
        let t = String::from_utf8_lossy(&out.stdout).to_string();
        assert_eq!(out.status.code(), Some(0), "{envs:?}: never fails: {t}");
        assert_eq!(
            fs::read_dir(&tmp).unwrap().count(),
            0,
            "{envs:?}: the private directory is removed"
        );
        (t, fs::read_to_string(&calls).unwrap_or_default())
    };
    let installed = |c: &str| c.contains("adb -s R58M12345 install -r ");

    // SPP2: a verified APK is installed, fetched over HTTPS only with bounds, no ~/.curlrc.
    let (t, c) = run(&full, &[]);
    assert!(
        t == "[DONE] android app: installed on the phone connected over USB (signature verified)\n"
            && installed(&c),
        "{t}\n{c}"
    );
    for flag in [
        "curl -q --proto =https --proto-redir =https --tlsv1.2 --fail",
        "--max-filesize 33554432",
        "--max-filesize 4096",
        "--max-time 120",
        "https://github.com/soos-security/soos/releases/latest/download/soos-android.apk.sha256",
        "https://github.com/soos-security/soos/releases/latest/download/soos-android.apk\n",
        "apksigner verify --print-certs ",
        "adb devices -l",
    ] {
        assert!(c.contains(flag), "{flag}: {c}");
    }

    // SPP3: nothing to say, nothing run beyond the bounded listing.
    for (envs, expect_calls) in [
        (
            vec![("FAKE_ADB_DEVICES", "List of devices attached\\n")],
            true,
        ),
        (
            vec![(
                "FAKE_ADB_DEVICES",
                "List of devices attached\\nemulator-5554 device product:sdk transport_id:2\\n",
            )],
            true,
        ),
    ] {
        let (t, c) = run(&full, &envs);
        assert_eq!(t, "", "{envs:?}: silent");
        assert_eq!(!c.is_empty(), expect_calls, "{envs:?}: {c}");
        assert!(!c.contains("curl") && !installed(&c), "{envs:?}: {c}");
    }
    let (t, c) = run(&tools, &[]);
    assert!(t.is_empty() && c.is_empty(), "no adb: {t}{c}");

    // SPP4: every other case is one skip line with its reason and installs nothing.
    let two = format!("Signer #1 certificate SHA-256 digest: {want}\\nSigner #2 certificate SHA-256 digest: {want}\\n");
    type SkipCase<'a> = (Vec<(&'a str, &'a str)>, &'a str, bool);
    let cases: Vec<SkipCase<'_>> = vec![
        (vec![("FAKE_ADB_DEVICES", "List of devices attached\\nR58M12345 unauthorized usb:1-2 transport_id:1\\n")], "has not allowed USB debugging", false),
        (vec![("FAKE_ADB_DEVICES", "List of devices attached\\nA1 device usb:1-1 transport_id:1\\nB2 device usb:1-2 transport_id:2\\n")], "2 phones are connected", false),
        (vec![("FAKE_ADB_DEVICES", "List of devices attached\\nbad$serial device usb:1-1 transport_id:1\\n")], "serial setup does not accept", false),
        (vec![("FAKE_ADB_SLEEP", "30")], "did not answer within 10 s", false),
        (vec![("FAKE_SIGNERS", "Signer #1 certificate SHA-256 digest: 00ff\\n")], "not signed by the pinned release certificate", true),
        (vec![("FAKE_SIGNERS", two.as_str())], "not signed by the pinned release certificate", true),
        (vec![("FAKE_APKSIGNER_RC", "1")], "apksigner rejects the APK signature", true),
        (vec![("FAKE_GROW", "33554433")], "failed or was refused", true),
        (vec![("FAKE_INSTALL_RC", "1")], "adb install failed", true),
    ];
    let check = |t: &str, c: &str, what: &str, reason: &str, fetched: bool| {
        assert!(
            t.starts_with("[SKIP] android app: ") && t.contains(reason) && t.lines().count() == 1,
            "{what}: {t}"
        );
        assert_eq!(c.contains("curl"), fetched, "{what}: {c}");
        if !what.contains("FAKE_INSTALL_RC") {
            assert!(!installed(c), "{what}: {c}");
        }
    };
    for (envs, reason, fetched) in &cases {
        let (t, c) = run(&full, envs);
        check(&t, &c, &format!("{envs:?}"), reason, *fetched);
    }
    let (t, c) = run(&no_apksigner, &[]);
    check(&t, &c, "no apksigner", "apksigner is not installed", false);
    // The all-zero placeholder: always skipped, nothing fetched. Migrated (owner authorization of
    // 2026-12-22 on #735) from the real checkout, which now pins the owner's release key.
    for (source, reason) in [
        (
            "pub const BUILT_IN_ANDROID_CERT_FINGERPRINT: [u8; 32] = [0; 32];\n",
            "is the placeholder",
        ),
        (
            "pub const BUILT_IN_ANDROID_CERT_FINGERPRINT: [u8; 32] = [0x01, 0x02];\n",
            "cannot be read",
        ),
        (&*format!("{pinned}{pinned}"), "cannot be read"),
        ("", "cannot be read"),
    ] {
        fs::write(&lib, source).unwrap();
        let (t, c) = run(&full, &[]);
        check(&t, &c, reason, reason, false);
    }
    // The real checkout reads as pinned (exit 0) to the owner's release key: an APK whose one
    // signer is that certificate is installed.
    let real = fs::read_to_string(workspace_root().join("crates/remote/src/lib.rs")).unwrap();
    fs::write(&lib, &real).unwrap();
    let owner = "c6f055c6fb07ae6c043d19ea5396d5e7a3898b4a59a32b1cc2226ee254e80f1d";
    let signer = format!("Signer #1 certificate SHA-256 digest: {owner}\\n");
    let (t, c) = run(&full, &[("FAKE_SIGNERS", signer.as_str())]);
    assert!(
        t == "[DONE] android app: installed on the phone connected over USB (signature verified)\n"
            && installed(&c),
        "the real checkout is pinned to the owner's release key: {t}\n{c}"
    );
    fs::write(&lib, &pinned).unwrap();
    // A release without the APK, a checksum that does not match, a checksum file without one.
    fs::remove_file(release.join("soos-android.apk.sha256")).unwrap();
    let (t, c) = run(&full, &[]);
    check(
        &t,
        &c,
        "no release",
        "no GitHub release of soos publishes soos-android.apk yet",
        true,
    );
    fs::write(
        release.join("soos-android.apk.sha256"),
        format!("{}  soos-android.apk\n", "0".repeat(64)),
    )
    .unwrap();
    let (t, c) = run(&full, &[]);
    check(
        &t,
        &c,
        "mismatch",
        "does not match soos-android.apk.sha256",
        true,
    );
    assert!(!c.contains("apksigner"), "{c}");
    fs::write(release.join("soos-android.apk.sha256"), "not a digest\n").unwrap();
    let (t, c) = run(&full, &[]);
    check(&t, &c, "no digest", "holds no SHA-256", true);
    // Usage.
    let out = Command::new(bash_path())
        .arg(repo.join("scripts/setup_android_app.sh"))
        .env_clear()
        .env("PATH", tools.display().to_string())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let _ = fs::remove_dir_all(&dir);
}

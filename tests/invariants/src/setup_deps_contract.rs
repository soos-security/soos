//! One-command setup, PR A of the owner decisions of 2026-10-23 (GitHub #362; spec
//! `AI/architect_spec_one_command_setup.md` §5, §6, §19; ADR 2026-10-23 "One Command Without
//! Manual Steps", part 1; rows SDP1-SDP26): the preflight dependency matrix (the `companion`
//! package group, the scoped `REQUIRED_TOOLS` table and its static coverage check, so that no
//! command is discovered missing in the middle of a run), the backup of a `remote.toml` that
//! setup did not write (`remote.toml.bak-<UTC>`, then setup continues), and the follow-ups of
//! the review of PR #473 (the push sender `--prefix` drop-in). The `android` package group and
//! the `[android]` table handling were removed by PR 4 of GitHub #735 (ADR 2026-12-11 "Android
//! App as a Trusted Web Activity Shell With a One-QR Install", item 10): SDP1, SDP2, SDP4, SDP5
//! and SDP15-SDP18, SDP22-SDP24 were migrated with it.
//!
//! The behavioral contracts run the real `scripts/setup.sh` without root against a fake root and
//! a fake HOME (harness cloned from `setup_user_phase_contract.rs`, which stays untouched apart
//! from the acknowledged wiring M3): stub commands first on a restricted `PATH`, then symlinks to
//! a fixed set of harmless tools. No real `sudo`, package manager, `systemctl`, `tailscale`,
//! `jq`, `dig` or `curl` is reachable, and nothing touches the network.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests utilize direct assertions, panics, and indexing"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::setup_scanner_contract::{
    command_word_index, lex, names_fixed_program, script_assignments, unquote, variable_refs,
    Origin, VarRef,
};

const SETUP: &str = "scripts/setup.sh";
const DEPS: &str = "scripts/check_build_deps.sh";
const DOCKER_TEST: &str = "tests/docker/setup_packages_test.sh";
const LOGIN: &str = "owner.login@example.com";
const RP_ID: &str = "pc.tail1234.ts.net";
const USER_LOGIN: &str = "me@example.com";
const REMOTE_MARKER: &str =
    "# Managed by scripts/setup.sh (soos-setup): re-running setup rewrites this file.";
const FP_A: &str = "AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99";
/// A value of a key setup does not manage: it must never be printed.
const SENTINEL: &str = "mailto:sentinel-7f3a@example.org";
/// The fixed UTC stamp of the `date` stub (`STUB_DATE_FIXED=1`).
const FIXED_STAMP: &str = "20261023T120000Z";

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

/// The scopes of `REQUIRED_TOOLS` (spec R1-4, R2-5; `android` removed by GitHub #735 PR 4).
const SCOPES: [&str; 9] = [
    "base",
    "family:debian",
    "family:fedora",
    "family:arch",
    "escalate",
    "root-start",
    "toolchain",
    "optional",
    "companion",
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

fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn print_packages(distro: &str, group: &str) -> Output {
    Command::new("bash")
        .arg(workspace_root().join(DEPS))
        .args(["--distro", distro, "--print-packages", group])
        .output()
        .expect("run check_build_deps.sh")
}

fn packages(distro: &str, group: &str) -> Vec<String> {
    let out = print_packages(distro, group);
    assert!(
        out.status.success(),
        "{distro}/{group}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// `tool -> scope` of the `declare -rA REQUIRED_TOOLS=(...)` table of setup.sh.
fn required_tools() -> BTreeMap<String, String> {
    required_tools_of(SETUP)
}

/// Migration M18 (spec section 20 F11, plan evaluation round 4 G1): the exposure helper is
/// outside SCN3 and declares its own `REQUIRED_TOOLS` entries (`tailscale`, `gpg`), which
/// setup.sh's table cannot hold; the helper is checked against both tables.
fn tools_for(rel: &str) -> BTreeMap<String, String> {
    let mut tools = required_tools();
    if rel != SETUP {
        tools.extend(required_tools_of(rel));
    }
    tools
}

fn required_tools_of(rel: &str) -> BTreeMap<String, String> {
    let text = read_repo(rel);
    let start = text
        .find("declare -rA REQUIRED_TOOLS=(")
        .expect("the script must declare `declare -rA REQUIRED_TOOLS=(`");
    let body = &text[start + "declare -rA REQUIRED_TOOLS=(".len()..];
    let body = &body[..body
        .find("\n)")
        .expect("REQUIRED_TOOLS closes with `)` on its own line")];
    let mut map = BTreeMap::new();
    for item in body.split_whitespace() {
        if item.starts_with('#') {
            panic!("no comment inside REQUIRED_TOOLS: {item}");
        }
        let (key, scope) = item
            .split_once("]=")
            .unwrap_or_else(|| panic!("`[tool]=scope` expected: {item}"));
        let key = key
            .strip_prefix('[')
            .unwrap_or_else(|| panic!("`[tool]=scope` expected: {item}"));
        assert!(
            map.insert(key.to_string(), scope.to_string()).is_none(),
            "duplicate REQUIRED_TOOLS key {key}"
        );
    }
    map
}

// ---------------------------------------------------------------------------
// SDP-S: static contracts
// ---------------------------------------------------------------------------

/// SDP1 (SDP-S1): `check_build_deps.sh --print-packages companion` prints the §5.1 lists for
/// every family, the existing groups are unchanged, and an unknown group (the removed `android`
/// group included, GitHub #735 PR 4) still exits 2.
#[test]
fn test_sdp1_companion_group_and_no_android_group() {
    for (distro, group, expected) in [
        (
            "debian",
            "companion",
            "jq bind9-dnsutils curl ca-certificates",
        ),
        ("fedora", "companion", "jq bind-utils curl ca-certificates"),
        ("arch", "companion", "jq bind curl ca-certificates"),
        (
            "debian",
            "build",
            "build-essential pkg-config libpam0g-dev libclang-dev clang libssl-dev",
        ),
        (
            "fedora",
            "build",
            "gcc gcc-c++ make pkgconf-pkg-config pam-devel clang-devel openssl-devel",
        ),
        ("arch", "build", "base-devel clang openssl pkgconf pam"),
        ("debian", "models", "curl ca-certificates coreutils"),
        (
            "arch",
            "gui",
            "libxkbcommon wayland libglvnd libx11 libxcursor libxi libxrandr",
        ),
    ] {
        assert_eq!(
            packages(distro, group).join(" "),
            expected,
            "{distro}/{group}"
        );
    }
    for group in ["tailscale-nope", "android"] {
        let out = print_packages("arch", group);
        assert_eq!(out.status.code(), Some(2), "unknown group {group} exits 2");
    }
    let deps = read_repo(DEPS);
    for name in [
        "DEBIAN_COMPANION=(",
        "FEDORA_COMPANION=(",
        "ARCH_COMPANION=(",
    ] {
        assert!(
            deps.contains(name),
            "check_build_deps.sh must declare {name}"
        );
    }
    assert!(
        !deps.contains("_ANDROID=("),
        "check_build_deps.sh declares no android group"
    );
    assert!(
        deps.contains("<build|gui|models|companion>"),
        "the usage names the groups"
    );
}

/// Every package token of the `_COMPANION` arrays.
fn new_group_tokens() -> Vec<String> {
    let deps = read_repo(DEPS);
    let mut tokens = Vec::new();
    for line in deps.lines() {
        let line = line.trim();
        let Some((name, rest)) = line.split_once("=(") else {
            continue;
        };
        if !name.ends_with("_COMPANION") {
            continue;
        }
        for token in rest.trim_end_matches(')').split_whitespace() {
            tokens.push(token.to_string());
        }
    }
    tokens
}

/// SDP2 (SDP-S2, R1-5): no package token of the `_COMPANION` arrays appears in the
/// setup scripts, except as a `REQUIRED_TOOLS` key (`[curl]=`) or as a command word that is
/// itself a `REQUIRED_TOOLS` key.
#[test]
fn test_sdp2_new_package_names_only_in_check_build_deps() {
    let tokens = new_group_tokens();
    assert!(tokens.len() >= 12, "parsed too few tokens: {tokens:?}");
    for rel in [
        SETUP,
        "scripts/setup_exposure.sh",
        "scripts/setup_android_app.sh",
    ] {
        if !workspace_root().join(rel).exists() {
            continue;
        }
        let tools = tools_for(rel);
        let code = code_of(rel);
        let words: Vec<&str> = code
            .split(|c: char| c.is_whitespace() || "\"'()=;|&".contains(c))
            .collect();
        for token in &tokens {
            let allowed_as_tool = tools.contains_key(token.as_str());
            for word in &words {
                if word == token && !allowed_as_tool {
                    panic!("{rel} names the package '{token}' of check_build_deps.sh");
                }
            }
            if allowed_as_tool {
                // Only as a table key or a command word: never inside a package list.
                for line in code.lines() {
                    let bare = line.split_whitespace().any(|w| w == token);
                    if bare {
                        let as_command = line.trim_start().starts_with(&format!("{token} "))
                            || line.contains(&format!("command -v {token}"));
                        assert!(
                            as_command,
                            "{rel}: '{token}' is a package name; it may appear only as a REQUIRED_TOOLS key or a command word: {line}"
                        );
                    }
                }
            }
        }
    }
}

/// Shell builtins and keywords: never an external command.
const BUILTINS: &[&str] = &[
    ":",
    "[",
    "[[",
    "]]",
    "test",
    "echo",
    "printf",
    "read",
    "local",
    "declare",
    "readonly",
    "typeset",
    "export",
    "unset",
    "set",
    "shift",
    "return",
    "exit",
    "trap",
    "cd",
    "pwd",
    "true",
    "false",
    "wait",
    "break",
    "continue",
    "compgen",
    "mapfile",
    "readarray",
    "umask",
    "case",
    "esac",
    "for",
    "in",
    "do",
    "done",
    "if",
    "fi",
    "then",
    "else",
    "elif",
    "while",
    "until",
    "{",
    "}",
    "(",
    ")",
    "!",
    "let",
    "type",
    "hash",
    "shopt",
    ";;",
    "function",
];

/// The command a variable command word runs, from each of its script-assigned values (`(sudo --)`
/// is `sudo`; an installed soos binary or a repository script by absolute path is exempt).
fn resolve_variable_word(
    word: &str,
    assigned: &std::collections::HashMap<String, Vec<Origin>>,
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for r in variable_refs(word) {
        match r {
            VarRef::Special('@') => {}
            VarRef::Special(c) => return Err(format!("${c} as a command word")),
            VarRef::Indirect(n) => return Err(format!("${{!{n}}} as a command word")),
            VarRef::Named(name) => {
                let Some(origins) = assigned.get(&name) else {
                    return Err(format!("{name} is never assigned"));
                };
                for origin in origins {
                    let Origin::Value(value) = origin else {
                        return Err(format!("{name} is read from input"));
                    };
                    if value.is_empty() {
                        continue;
                    }
                    if names_fixed_program(value) {
                        out.push(format!("path:{}", unquote(value)));
                        continue;
                    }
                    let plain = unquote(value);
                    let plain = plain.trim_start_matches('(').trim_end_matches(')');
                    if let Some(first) = plain.split_whitespace().next() {
                        out.push(first.to_string());
                    }
                }
            }
        }
    }
    Ok(out)
}

/// SDP-S3 scanner: every external command word of `script` that is neither a builtin, a
/// function of the script, an installed soos binary (`soos-*`) or repository script (`*.sh`)
/// by path, nor a key of `keys`.
fn uncovered_commands(script: &str, keys: &BTreeSet<String>) -> Vec<String> {
    let cmds = lex(script);
    let assigned = script_assignments(&cmds);
    let functions: BTreeSet<String> = cmds
        .iter()
        .filter_map(|c| c.words.first())
        .filter_map(|w| w.strip_suffix("()"))
        .map(str::to_string)
        .collect();
    let check = |name: &str, line: usize, text: &str| -> Option<String> {
        let base = name.rsplit('/').next().unwrap_or(name);
        if name.contains('/') && (base.starts_with("soos-") || base.ends_with(".sh")) {
            return None;
        }
        if name.contains('/') {
            return Some(format!("line {line}: absolute path {name}: {text}"));
        }
        if BUILTINS.contains(&name) || functions.contains(name) || keys.contains(name) {
            return None;
        }
        Some(format!(
            "line {line}: `{name}` has no REQUIRED_TOOLS entry: {text}"
        ))
    };
    // A `case` pattern list is read as a "command" ending with an unbalanced `)`; its
    // alternatives before each `|` are single-word "commands" on the same line. They run
    // nothing.
    let unbalanced_close =
        |w: &String| w.ends_with(')') && w.matches('(').count() < w.matches(')').count();
    let mut skip = vec![false; cmds.len()];
    for i in 0..cmds.len() {
        let is_pattern =
            cmds[i].words.len() == 1 && cmds[i].words.last().is_some_and(unbalanced_close);
        if !is_pattern {
            continue;
        }
        skip[i] = true;
        let mut j = i;
        while j > 0
            && cmds[j - 1].line == cmds[i].line
            && cmds[j - 1].words.len() == 1
            && !skip[j - 1]
        {
            j -= 1;
            skip[j] = true;
        }
    }
    let mut found = Vec::new();
    for (i, cmd) in cmds.iter().enumerate() {
        if skip[i] {
            continue;
        }
        let Some(k) = command_word_index(&cmd.words) else {
            continue;
        };
        let raw = &cmd.words[k];
        let text = cmd.words.join(" ");
        if raw.contains('$') {
            if names_fixed_program(raw) {
                found.extend(check(&unquote(raw), cmd.line, &text));
                continue;
            }
            match resolve_variable_word(raw, &assigned) {
                Ok(names) => {
                    for name in names {
                        let name = name.strip_prefix("path:").unwrap_or(&name);
                        found.extend(check(name, cmd.line, &text));
                    }
                }
                Err(e) => found.push(format!("line {}: {e}: {text}", cmd.line)),
            }
            continue;
        }
        let plain = unquote(raw);
        if plain.starts_with('(') || plain.ends_with("()") {
            continue;
        }
        // Only redirections after a subshell (`( ... ) 2>/dev/null`): nothing runs.
        let redirection = plain
            .trim_start_matches(|c: char| c.is_ascii_digit() || c == '&')
            .starts_with(['>', '<']);
        if redirection {
            continue;
        }
        // The one exemption: the bounded read-only `tailscale version` (guarded by
        // `command -v`), which SCN3 forbids naming in any variable, the table included.
        if plain == "tailscale"
            && cmd.words.get(k + 1).map(|w| unquote(w)).as_deref() == Some("version")
        {
            continue;
        }
        found.extend(check(&plain, cmd.line, &text));
    }
    found
}

/// SDP3 (SDP-S3): the tool coverage invariant. Every external command word of setup.sh (SCN
/// lexer: continuation lines, substitutions, variable command words resolved through their
/// script-assigned values) has a `REQUIRED_TOOLS` entry, so a new external command without an
/// entry fails CI. The check is first run on synthetic input (it must reject and accept).
#[test]
fn test_sdp3_every_external_command_has_a_required_tools_entry() {
    let keys: BTreeSet<String> = ["sudo", "grep", "systemctl"]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    for (snippet, bad) in [
        ("foo --x\n", true),
        ("x=\"$(frobnicate -q)\"\n", true),
        ("run_bounded 5 systemctl \\\n  frob\nfoo2 a\n", true),
        ("T=(wget -q)\n\"${T[@]}\" x\n", true),
        ("/usr/bin/evil x\n", true),
        ("tailscale serve --bg x\n", true),
        ("out=\"$(run_bounded 5 tailscale version)\"\n", false),
        ("grep -q x f\n", false),
        ("f() { :; }\nf a\n", false),
        ("E=(sudo --)\n\"${E[@]}\" ls\n", false),
        ("A=\"${P}/bin/soos-admin\"\n\"${A}\" add-user x\n", false),
        ("bash_x=1\nrun_bounded 5 systemctl is-active x\n", false),
        ("if grep -q x f; then echo y; fi\n", false),
    ] {
        let found = uncovered_commands(snippet, &keys);
        assert_eq!(
            !found.is_empty(),
            bad,
            "SDP-S3 verdict for {snippet:?} must be {}: {found:?}",
            if bad { "rejected" } else { "accepted" }
        );
    }
    for rel in [
        SETUP,
        "scripts/setup_exposure.sh",
        "scripts/setup_android_app.sh",
    ] {
        if !workspace_root().join(rel).exists() {
            continue;
        }
        let keys: BTreeSet<String> = tools_for(rel).keys().cloned().collect();
        let found = uncovered_commands(&read_repo(rel), &keys);
        assert!(
            found.is_empty(),
            "{rel} runs commands without a REQUIRED_TOOLS entry:\n{}",
            found.join("\n")
        );
    }
}

/// SDP4: the `REQUIRED_TOOLS` table: scopes from the fixed set, the tools of every scope the
/// spec names, the group tools mapped to their group, and the preflight code that checks the
/// active scopes.
#[test]
fn test_sdp4_required_tools_table_is_scoped() {
    let tools = required_tools();
    for (tool, scope) in &tools {
        assert!(
            SCOPES.contains(&scope.as_str()),
            "{tool}: unknown scope {scope}"
        );
        assert!(
            tool.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)),
            "{tool}: a command name"
        );
    }
    for (tool, scope) in [
        ("jq", "companion"),
        ("dig", "companion"),
        ("curl", "companion"),
        ("pacman", "family:arch"),
        ("apt-get", "family:debian"),
        ("dpkg-query", "family:debian"),
        ("dnf", "family:fedora"),
        ("rpm", "family:fedora"),
        ("sudo", "escalate"),
        ("doas", "escalate"),
        ("runuser", "root-start"),
        ("cargo", "toolchain"),
        ("gnome-extensions", "optional"),
        ("systemctl", "base"),
        ("bash", "base"),
        ("date", "base"),
    ] {
        assert_eq!(
            tools.get(tool).map(String::as_str),
            Some(scope),
            "REQUIRED_TOOLS[{tool}]"
        );
    }
    for removed in ["java", "unzip"] {
        assert!(
            !tools.contains_key(removed),
            "{removed}: the android scope is gone (GitHub #735 PR 4)"
        );
    }
    // SCN3 forbids the word `tailscale` in any variable of setup.sh, the table included: the
    // bounded `tailscale version` is the one exempted command (SDP-S3, spec §20 F11).
    assert!(!tools.contains_key("tailscale"), "SCN3: no tailscale key");
    let code = code_of(SETUP);
    for needle in [
        "check_scope_tools base",
        "check_scope_tools \"family:${FAMILY}\"",
        "check_group_tools",
        "[FAIL] preflight: %s (package group %s) not found after installing %s",
        "[FAIL] preflight: cargo (toolchain) not found after scripts/install_rustup.sh",
    ] {
        assert!(code.contains(needle), "setup.sh must contain `{needle}`");
    }
}

/// SDP5: the constants of PR A, tied to their sources of truth.
#[test]
fn test_sdp5_constants() {
    let text = read_repo(SETUP);
    for constant in [
        "readonly REMOTE_BACKUP_PREFIX=\"remote.toml.bak-\"",
        "readonly MAX_BACKUP_SUFFIX=9",
    ] {
        assert!(
            text.lines().any(|l| l.trim() == constant),
            "setup.sh must declare `{constant}`"
        );
    }
    for removed in ["ANDROID_PACKAGE", "MAX_ANDROID_CERT_FINGERPRINTS"] {
        assert!(
            !text.contains(removed),
            "setup.sh no longer declares {removed} (GitHub #735 PR 4)"
        );
    }
    // The backup is created exclusively (noclobber, O_EXCL) under umask 077, never through a
    // link, and compared byte for byte before the managed file replaces it.
    let code = code_of(SETUP);
    let start = code
        .find("backup_user_config() {")
        .expect("setup.sh must define backup_user_config");
    let body = &code[start..];
    let body = &body[..body.find("\n}\n").expect("end of backup_user_config")];
    for needle in [
        "set -C",
        "umask 077",
        "-L",
        "cmp -s --",
        "MAX_BACKUP_SUFFIX",
        "chmod 0600",
    ] {
        assert!(
            body.contains(needle),
            "backup_user_config must use `{needle}`"
        );
    }
    assert!(
        !body.contains("cp ") && !body.contains("rm "),
        "the backup is never copied through cp (links) nor removed"
    );
}

// ---------------------------------------------------------------------------
// Behavioral harness (cloned from setup_user_phase_contract.rs)
// ---------------------------------------------------------------------------

const SAFE_TOOLS: &[&str] = &[
    "bash", "env", "cat", "cp", "mv", "rm", "mkdir", "chmod", "sed", "grep", "head", "tail", "tr",
    "cut", "sort", "wc", "stat", "touch", "find", "mktemp", "dirname", "basename", "cmp",
    "install", "timeout", "ln", "readlink", "uname", "ls", "rmdir", "sleep", "tee", "date",
    "realpath", "printf", "true", "false", "od", "cksum",
];

const STUB_PROLOGUE: &str = r#"
__uid=1000
[[ "${STUB_AS_ROOT:-0}" == 1 ]] && __uid=0
printf 'uid=%s %s\n' "${__uid}" "$(basename "$0") $*" >> "${STUB_LOG}"
"#;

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

/// System units: one state pair; `--user` units: their own state files.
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
        case "${verb}" in
            is-enabled) [[ -e "${STUB_STATE}/user_${u}_enabled" ]] || rc=1 ;;
            is-active) [[ -e "${STUB_STATE}/user_${u}_active" ]] || rc=3 ;;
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
case "${1:-}" in
    is-enabled) [[ -e "${STUB_STATE}/unit_enabled" ]] ;;
    is-active) [[ -e "${STUB_STATE}/unit_active" ]] ;;
    stop) rm -f "${STUB_STATE}/unit_active" ;;
    start|restart) touch "${STUB_STATE}/unit_active" ;;
    *) exit 0 ;;
esac
"#;

/// `-S` marks the packages installed unless `STUB_PACMAN_NOOP=1` (a package that installs
/// nothing, SDP-B2).
const STUB_PACMAN: &str = r#"
case "${1:-}" in
    -Q)
        shift
        rc=0
        for p in "$@"; do
            if [[ -e "${STUB_STATE}/pkg_${p}" ]]; then echo "${p} 1.0-1"; else rc=1; fi
        done
        exit "${rc}" ;;
    -S)
        [[ "${STUB_PACMAN_NOOP:-0}" == 1 ]] && exit 0
        for p in "$@"; do [[ "$p" == -* ]] || touch "${STUB_STATE}/pkg_${p}"; done ;;
    *) exit 1 ;;
esac
"#;

const STUB_CARGO: &str = r#"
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

const STUB_LOG_ONLY: &str = "\nexit 0\n";

const STUB_TAILSCALE: &str = r#"
[[ "${1:-}" == version ]] && printf '%s\n  tailscale commit: stub\n' "${STUB_TS_VERSION:-1.102.4}"
exit 0
"#;

/// `date -u +%Y%m%dT%H%M%SZ` prints a fixed stamp with `STUB_DATE_FIXED=1`; anything else runs
/// the real `date` of the tools directory.
const STUB_DATE: &str = r#"
if [[ "${STUB_DATE_FIXED:-0}" == 1 && "$*" == "-u +%Y%m%dT%H%M%SZ" ]]; then
    echo "20261023T120000Z"
    exit 0
fi
exec "${STUB_TOOLS}/date" "$@"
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

/// Fake `soos-remote`: validates the prerequisites the real service enforces (exit 78; an
/// `[android]` table needs no Funnel since ADR 2026-12-11); `STUB_REMOTE_RC` forces a status.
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

const STUB_INSTALL_SH: &str = r##"
printf 'install-sh-args %s\n' "$*" >> "${STUB_LOG}"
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
if [[ -f "${artifacts}/soos-push-sender" ]]; then
    cp "${artifacts}/soos-push-sender" "${prefix}/libexec/soos/soos-push-sender"
    for u in soos-push-sender@.socket soos-push-sender@.service; do
        cp "${repo}/packaging/${u}" "${sysconfdir}/systemd/system/${u}"
    done
    if [[ "${prefix}" != /usr ]]; then
        d="${sysconfdir}/systemd/system/soos-push-sender@.service.d"
        mkdir -p "${d}"
        printf '%s\n' "# Written by scripts/install.sh for --prefix ${prefix} (ADR 2026-10-23 \"Push Sender as a Sandboxed System Service\")." \
            "[Service]" "ExecStart=" "ExecStart=${prefix}/libexec/soos/soos-push-sender --system-instance %i" > "${d}/prefix.conf"
    fi
fi
touch "${STUB_STATE}/unit_enabled" "${STUB_STATE}/unit_active"
"##;

const STUB_INSTALL_REMOTE: &str = r#"
[[ "${STUB_AS_ROOT:-0}" == 1 ]] && exit 1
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

/// `STUB_RUSTUP_NOOP=1`: installs nothing (SDP-B2); otherwise a cargo in ~/.cargo/bin.
const STUB_RUSTUP_SH: &str = r#"
[[ "${STUB_RUSTUP_NOOP:-0}" == 1 ]] && exit 0
mkdir -p "${HOME}/.cargo/bin"
cp "${STUB_FAKES}/cargo" "${HOME}/.cargo/bin/cargo"
chmod 0755 "${HOME}/.cargo/bin/cargo"
"#;

const STUB_READY_SH: &str = "\nexit 0\n";

const STUB_MODELS_SH: &str = r#"
[[ " $* " == *" --check-only "* ]] || exit 64
exit 0
"#;

const ARCH_OS_RELEASE: &str =
    "NAME=\"Arch Linux\"\nPRETTY_NAME=\"Arch Linux\"\nID=arch\nBUILD_ID=rolling\n";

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

fn real_uid() -> String {
    let out = Command::new("id").arg("-u").output().expect("run id -u");
    let uid = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(!uid.is_empty() && uid.bytes().all(|b| b.is_ascii_digit()));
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

fn mode_of(path: &Path) -> u32 {
    fs::symlink_metadata(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .permissions()
        .mode()
        & 0o7777
}

impl Harness {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("soos_setup_deps_{tag}_{}", std::process::id()));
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
            SETUP,
            DEPS,
            "scripts/pam_stack_probe.sh",
            "scripts/provision_master_key.sh",
            "packaging/soos-daemon.service",
            "packaging/soos-remote.service",
            "packaging/soos-push-sender@.socket",
            "packaging/soos-push-sender@.service",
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
            ": \"${{STUB_LOG:={}}}\" \"${{STUB_STATE:={}}}\" \"${{STUB_HOME:={}}}\" \"${{STUB_FAKES:={}}}\" \"${{STUB_TOOLS:={}}}\" \"${{STUB_UID:={uid}}}\"\nexport STUB_LOG STUB_STATE STUB_HOME STUB_FAKES STUB_TOOLS STUB_UID\n",
            log.display(),
            state.display(),
            home.display(),
            fakes.display(),
            tools.display()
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
            ("gpasswd", STUB_LOG_ONLY),
            ("tailscale", STUB_TAILSCALE),
            ("curl", STUB_LOG_ONLY),
            ("jq", STUB_LOG_ONLY),
            ("dig", STUB_LOG_ONLY),
        ] {
            write_exec(&stubs.join(name), &stub(body));
        }
        write_exec(&fakes.join("cargo"), &stub(STUB_CARGO));
        write_exec(&stubs.join("date"), &format!("{shebang}{baked}{STUB_DATE}"));
        write_exec(&stubs.join("id"), &format!("{shebang}{baked}{STUB_ID}"));
        write_exec(
            &stubs.join("getent"),
            &format!("{shebang}{baked}{STUB_GETENT}"),
        );
        write_exec(&fakes.join("soos-admin"), &stub(FAKE_SOOS_ADMIN));
        write_exec(&fakes.join("soos-enroll"), &stub(FAKE_SOOS_ENROLL));
        write_exec(&fakes.join("soos-remote"), &stub(FAKE_SOOS_REMOTE));
        write_exec(&fakes.join("soos-push-sender"), &stub("\nexit 0\n"));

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
        for group in ["build", "models", "gui", "companion"] {
            for p in packages("arch", group) {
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
            ("STUB_TOOLS".to_string(), tools.display().to_string()),
            ("STUB_UID".to_string(), uid),
            (
                "STUB_ROOT_HOME".to_string(),
                dir.join("roothome").display().to_string(),
            ),
        ];
        Self {
            dir,
            repo,
            stubs,
            root,
            home,
            state,
            log,
            env,
        }
    }

    fn set_env(&mut self, key: &str, value: &str) {
        self.env.retain(|(k, _)| k != key);
        self.env.push((key.to_string(), value.to_string()));
    }

    fn run_with_root_args(&self, root_args: &[String], args: &[&str]) -> Output {
        fs::write(&self.log, "").expect("reset log");
        let mut cmd = Command::new(bash_path());
        cmd.arg(self.repo.join(SETUP))
            .args(root_args)
            .args(args)
            .current_dir(&self.dir)
            .env_clear()
            .stdin(Stdio::null());
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        cmd.output().expect("run setup.sh")
    }

    fn root_args(&self, prefix: &str) -> Vec<String> {
        let root = |rel: &str| self.root.join(rel).display().to_string();
        vec![
            "--prefix".to_string(),
            prefix.to_string(),
            "--sysconfdir".to_string(),
            root("etc"),
            "--localstatedir".to_string(),
            root("var"),
            "--runstatedir".to_string(),
            root("run"),
            "--pam-dir".to_string(),
            root("usr/lib/security"),
        ]
    }

    fn run(&self, args: &[&str]) -> Output {
        let prefix = self.root.join("usr").display().to_string();
        self.run_with_root_args(&self.root_args(&prefix), args)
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

    fn config_dir(&self) -> PathBuf {
        self.home.join(".config/soos")
    }

    fn remote_toml(&self) -> PathBuf {
        self.config_dir().join("remote.toml")
    }

    /// Writes a user file (0600 in a 0700 directory).
    fn user_file(&self, content: &str) {
        let dir = self.config_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(self.remote_toml(), content).unwrap();
        fs::set_permissions(self.remote_toml(), fs::Permissions::from_mode(0o600)).unwrap();
    }

    /// The `remote.toml.bak-*` files of the configuration directory.
    fn backups(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = fs::read_dir(self.config_dir())
            .map(|d| {
                d.flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with("remote.toml.bak-"))
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }

    fn user_unit(&self, unit: &str, what: &str) -> bool {
        self.state.join(format!("user_{unit}_{what}")).exists()
    }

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

/// The managed `remote.toml` for this login and these booleans (setup never renders a table).
fn managed(login: &str, values: [bool; 8]) -> String {
    let mut s = String::new();
    s.push_str(REMOTE_MARKER);
    s.push('\n');
    s.push_str(
        "# A feature turned off later (for example in the soos desktop app feature tour) stays off until\n",
    );
    s.push_str("# setup runs with its --<feature> on flag. Reference: Docs/REMOTE_COMPANION.md section 5.\n");
    s.push_str(&format!("allowed_logins = [\"{login}\"]\n"));
    s.push_str(&format!("rp_id = \"{RP_ID}\"\n"));
    for (key, value) in BOOL_KEYS.iter().zip(values) {
        s.push_str(&format!("{key} = {value}\n"));
    }
    s
}

/// True when `name` is `remote.toml.bak-<YYYYmmddTHHMMSSZ>` (optionally `-<1..9>`).
fn is_backup_name(name: &str, suffix: Option<u8>) -> bool {
    let Some(stamp) = name.strip_prefix("remote.toml.bak-") else {
        return false;
    };
    let (stamp, tail) = stamp.split_at(stamp.len().min(16));
    let b = stamp.as_bytes();
    let stamp_ok = b.len() == 16
        && b[..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'T'
        && b[9..15].iter().all(u8::is_ascii_digit)
        && b[15] == b'Z';
    stamp_ok
        && match suffix {
            None => tail.is_empty(),
            Some(n) => tail == format!("-{n}"),
        }
}

// ---------------------------------------------------------------------------
// SDP-B: preflight dependency matrix
// ---------------------------------------------------------------------------

/// SDP6 (SDP-B1): a missing package of the `companion` group is installed in the package step,
/// before the build, when the companion runs; with `--no-remote` the group is never queried.
#[test]
fn test_sdp6_companion_group_installed_before_the_build() {
    let h = Harness::new("b1");
    fs::remove_file(h.state.join("pkg_jq")).unwrap();
    let dry = h.run(&["--dry-run", "--tailscale-login", LOGIN, "--rp-id", RP_ID]);
    assert_eq!(code(&dry), 0, "{}", text(&dry));
    assert!(
        text(&dry).contains("[PLAN] packages: will run") && text(&dry).contains("companion"),
        "{}",
        text(&dry)
    );
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    let install = find_line(&lines, &["uid=0 pacman -S --needed --noconfirm", "jq"]);
    let build = find_line(&lines, &["uid=1000 cargo build"]);
    assert!(install < build, "packages before the build: {lines:?}");
    assert!(
        !lines[install].contains(" bind ") && !lines[install].contains(" curl"),
        "only the missing package: {}",
        lines[install]
    );

    let h = Harness::new("b1noremote");
    fs::remove_file(h.state.join("pkg_jq")).unwrap();
    let out = h.run(&["--yes", "--no-remote"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    assert!(
        !has_line(&lines, &["pacman -Q jq"]) && !has_line(&lines, &["pacman -S"]),
        "without the companion the companion group is never queried: {lines:?}"
    );
}

/// SDP7 (SDP-B2): the tools of the requested groups are checked after the package step and
/// before the build. A missing `companion` tool never fails the run (the Tailscale steps stay
/// printed); a toolchain still missing after `install_rustup.sh` fails with exit 1 before any
/// build or escalation of the system phase.
#[test]
fn test_sdp7_tools_checked_after_the_package_step() {
    let mut h = Harness::new("b2");
    fs::remove_file(h.state.join("pkg_jq")).unwrap();
    fs::remove_file(h.stubs.join("jq")).unwrap();
    h.set_env("STUB_PACMAN_NOOP", "1");
    let out = h.run_companion(&[]);
    assert_eq!(
        code(&out),
        0,
        "a companion tool never fails: {}",
        text(&out)
    );
    let t = text(&out);
    let note = t
        .find("preflight: jq (package group companion) not found")
        .unwrap_or_else(|| panic!("the missing tool is named:\n{t}"));
    let build = t.find("Building: cargo build").expect("build line");
    assert!(note < build, "named before the build:\n{t}");

    let mut h = Harness::new("b2cargo");
    fs::remove_file(h.stubs.join("cargo")).unwrap();
    h.set_env("STUB_RUSTUP_NOOP", "1");
    let out = h.run(&["--yes", "--no-remote"]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert!(
        text(&out).contains(
            "[FAIL] preflight: cargo (toolchain) not found after scripts/install_rustup.sh"
        ),
        "{}",
        text(&out)
    );
    let lines = h.log_lines();
    assert!(has_line(&lines, &["uid=1000 install_rustup.sh"]));
    assert!(!has_line(&lines, &["--system-phase"]), "{lines:?}");
}

/// SDP8: a required base command missing from `PATH` is refused in preflight (exit 2, nothing
/// changed), before any escalation.
#[test]
fn test_sdp8_missing_base_command_refused_in_preflight() {
    let h = Harness::new("base");
    let tools = h.dir.join("tools");
    fs::remove_file(tools.join("cksum")).unwrap();
    let before = h.snapshot();
    let out = h.run(&["--yes", "--no-remote"]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(
        text(&out).contains("cksum"),
        "the missing command is named:\n{}",
        text(&out)
    );
    assert!(!has_line(&h.log_lines(), &["sudo"]));
    assert_eq!(before, h.snapshot());
}

// ---------------------------------------------------------------------------
// SDP-B: an existing remote.toml not written by setup (OD-T3)
// ---------------------------------------------------------------------------

/// SDP9 (SDP-B4): with the identity flags, a user file is backed up to exactly one
/// `remote.toml.bak-<UTC>` (0600, byte-equal) and setup writes the managed file, keeps the
/// explicit `false`, enables the units, names the backup and never prints a value of the file;
/// the names of the keys it no longer sets are listed.
#[test]
fn test_sdp9_user_file_backed_up_and_replaced() {
    let h = Harness::new("b4");
    // Both values are outside the grammar setup carries over (GitHub #597 SRD10: a space in
    // the subject, an interval below 250), so they stay dropped and named.
    let mine = format!(
        "# my own file\nallowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\nallow_funnel = false\nvapid_subject = \"{SENTINEL} x\"\npoll_interval_ms = 50\n"
    );
    h.user_file(&mine);
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let backups = h.backups();
    assert_eq!(backups.len(), 1, "exactly one backup: {backups:?}");
    let name = backups[0]
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    assert!(is_backup_name(&name, None), "{name}");
    assert_eq!(fs::read_to_string(&backups[0]).unwrap(), mine);
    assert_eq!(mode_of(&backups[0]), 0o600);
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(LOGIN, [false, false, true, true, true, true, false, true])
    );
    assert_eq!(mode_of(&h.remote_toml()), 0o600);
    assert!(
        !h.config_dir().join("remote.toml.soos-setup.bak").exists(),
        "the timestamped backup is the only copy"
    );
    assert!(h.user_unit("soos-remote.service", "enabled"));
    assert!(h.user_unit("soos-remote.service", "active"));
    let t = text(&out);
    assert!(t.contains("[PLAN] companion config: back up"), "{t}");
    assert!(
        t.contains(&format!(
            "[DONE] companion config: your previous remote.toml was saved as {}",
            backups[0].display()
        )) && t.contains("setup now manages remote.toml"),
        "{t}"
    );
    for value in [SENTINEL, USER_LOGIN, LOGIN] {
        assert!(
            !t.contains(value),
            "no value of the file is printed ({value}):\n{t}"
        );
    }
    assert!(
        t.contains("vapid_subject") && t.contains("poll_interval_ms"),
        "the names of the keys no longer set are listed:\n{t}"
    );
    // R2-10: keys absent from the file and turned on by the default profile are named.
    assert!(
        t.contains("turned on by setup's default profile: password_alerts, push_notifications, offline_alerts, camera_view"),
        "{t}"
    );
}

/// SDP10 (SDP-B5, R2-9): without identity flags the identity comes from the user file itself;
/// without any identity the file is untouched and kept, as before.
#[test]
fn test_sdp10_identity_from_the_user_file_else_kept() {
    let h = Harness::new("b5");
    let mine = format!("allowed_logins = [ \"{USER_LOGIN}\" ]   # me\nrp_id=\"{RP_ID}\"\n");
    h.user_file(&mine);
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(
            USER_LOGIN,
            [true, false, true, true, true, true, false, true]
        )
    );
    assert_eq!(h.backups().len(), 1);
    assert!(!text(&out).contains(USER_LOGIN), "{}", text(&out));
    assert!(h.user_unit("soos-remote.service", "enabled"));

    let h = Harness::new("b5none");
    let mine =
        "allowed_logins = [\"a@example.com\", \"b@example.com\"]\nrp_id = \"pc.tail1234.ts.net\"\n";
    h.user_file(mine);
    let before = h.snapshot();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(fs::read_to_string(h.remote_toml()).unwrap(), mine);
    assert!(h.backups().is_empty());
    assert!(
        text(&out).contains("[PLAN] companion config: kept"),
        "{}",
        text(&out)
    );
    assert!(!has_line(&h.log_lines(), &["systemctl --user enable"]));
    let after = h.snapshot();
    let config_key = |m: &BTreeMap<String, String>| {
        m.iter()
            .filter(|(k, _)| k.contains(".config/soos/remote.toml"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(config_key(&before), config_key(&after));
}

/// SDP11 (SDP-B6): a name that exists is never overwritten or followed: suffixes `-1`..`-9`,
/// then exit 5 with the user file untouched; a symbolic link in place of the name counts as
/// taken and is never written through.
#[test]
fn test_sdp11_backup_name_collisions_and_links() {
    let mut h = Harness::new("b6");
    h.set_env("STUB_DATE_FIXED", "1");
    let mine = format!("allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n");
    h.user_file(&mine);
    let taken = h
        .config_dir()
        .join(format!("remote.toml.bak-{FIXED_STAMP}"));
    fs::write(&taken, "older backup\n").unwrap();
    let target = h.dir.join("link-target");
    std::os::unix::fs::symlink(
        &target,
        h.config_dir()
            .join(format!("remote.toml.bak-{FIXED_STAMP}-1")),
    )
    .unwrap();
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(fs::read_to_string(&taken).unwrap(), "older backup\n");
    assert!(!target.exists(), "a link is never written through");
    let second = h
        .config_dir()
        .join(format!("remote.toml.bak-{FIXED_STAMP}-2"));
    assert_eq!(fs::read_to_string(&second).unwrap(), mine);
    assert!(is_backup_name(
        &format!("remote.toml.bak-{FIXED_STAMP}-2"),
        Some(2)
    ));

    let mut h = Harness::new("b6full");
    h.set_env("STUB_DATE_FIXED", "1");
    h.user_file(&mine);
    fs::write(
        h.config_dir()
            .join(format!("remote.toml.bak-{FIXED_STAMP}")),
        "x",
    )
    .unwrap();
    for n in 1..=9 {
        fs::write(
            h.config_dir()
                .join(format!("remote.toml.bak-{FIXED_STAMP}-{n}")),
            "x",
        )
        .unwrap();
    }
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert_eq!(fs::read_to_string(h.remote_toml()).unwrap(), mine);
    assert!(!h.user_unit("soos-remote.service", "enabled"));
}

/// SDP12 (SDP-B7, SDP-B8): a symbolic link in place of `remote.toml` is still refused (exit 2,
/// target untouched); a companion failure after the backup restores the user file (0600),
/// keeps the backup and exits 5.
#[test]
fn test_sdp12_link_refused_and_failure_restores_the_user_file() {
    let h = Harness::new("b7");
    fs::create_dir_all(h.config_dir()).unwrap();
    let target = h.dir.join("elsewhere.toml");
    fs::write(&target, "allowed_logins = [\"me@example.com\"]\n").unwrap();
    std::os::unix::fs::symlink(&target, h.remote_toml()).unwrap();
    let before = h.snapshot();
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert_eq!(before, h.snapshot());
    assert!(h.backups().is_empty());

    let mut h = Harness::new("b8");
    h.set_env("STUB_REMOTE_RC", "78");
    let mine =
        format!("allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\nallow_unlock = false\n");
    h.user_file(&mine);
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 5, "{}", text(&out));
    assert_eq!(fs::read_to_string(h.remote_toml()).unwrap(), mine);
    assert_eq!(mode_of(&h.remote_toml()), 0o600);
    let backups = h.backups();
    assert_eq!(backups.len(), 1, "the backup is kept: {backups:?}");
    assert_eq!(fs::read_to_string(&backups[0]).unwrap(), mine);
    assert!(!h.user_unit("soos-remote.service", "enabled"));
}

/// SDP13: a user file larger than the read bound is never backed up partially: with the
/// identity flags the run is refused in preflight (exit 2, nothing changed); without them the
/// file is kept.
#[test]
fn test_sdp13_oversized_user_file_refused_before_change() {
    let h = Harness::new("big");
    let mut big = format!("allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n");
    while big.len() <= 16384 {
        big.push_str("# padding padding padding padding padding padding padding padding\n");
    }
    h.user_file(&big);
    let before = h.snapshot();
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 2, "{}", text(&out));
    assert!(text(&out).contains("16384"), "{}", text(&out));
    assert_eq!(before, h.snapshot());
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(fs::read_to_string(h.remote_toml()).unwrap(), big);
    assert!(h.backups().is_empty());
}

/// SDP14 (SDP-B11, R2-1): the eight booleans of a user file are read at top level with a
/// tolerant, fail-safe rule: `key=false` and `key = false # c` are `false`, a value the rule does
/// not recognize is `false` (named in the plan, never printed), and the same key below a table
/// header (`[ android ]` included) is ignored.
#[test]
fn test_sdp14_tolerant_fail_safe_booleans_of_a_user_file() {
    for (tag, body, expected, unrecognized) in [
        (
            "nospace",
            "allow_funnel=false\n",
            [false, false, true, true, true, true, false, true],
            false,
        ),
        (
            "comment",
            "allow_funnel = false # tailnet only\n",
            [false, false, true, true, true, true, false, true],
            false,
        ),
        (
            "quoted",
            "allow_funnel = \"false\"\n",
            [false, false, true, true, true, true, false, true],
            true,
        ),
        (
            "yes",
            "camera_view = yes\n",
            [true, false, true, true, true, false, false, true],
            true,
        ),
        (
            "below",
            "[ android ]\nallow_funnel = false\n",
            [true, false, true, true, true, true, false, true],
            false,
        ),
        (
            "belowother",
            "[camera]\npush_notifications = false\n",
            [true, false, true, true, true, true, false, true],
            false,
        ),
    ] {
        let h = Harness::new(&format!("b11{tag}"));
        h.user_file(&format!(
            "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n{body}"
        ));
        let out = h.run_companion(&[]);
        assert_eq!(code(&out), 0, "{tag}: {}", text(&out));
        assert_eq!(
            fs::read_to_string(h.remote_toml()).unwrap(),
            managed(LOGIN, expected),
            "{tag}"
        );
        let t = text(&out);
        assert!(!has_line(&h.log_lines(), &["tailscale funnel"]), "{tag}");
        if unrecognized {
            assert!(t.contains("value not recognized"), "{tag}: {t}");
            assert!(
                !t.contains("= \"false\"") && !t.contains("= yes"),
                "{tag}: the value is never printed: {t}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// SDP-B: the [android] table is never rendered nor carried over (GitHub #735 PR 4)
// ---------------------------------------------------------------------------
// Migrated by PR 4 of GitHub #735 (ADR 2026-12-11 "Android App as a Trusted Web Activity Shell
// With a One-QR Install", item 10, owner-approved in item 6 and spec §4): `[android]` is now an
// optional override of the built-in app that needs no Funnel, and setup never renders it. The
// former SDP15-SDP18 pinned the retired carry-over and Funnel refusal; they now pin the removal.

/// A trailing `[android]` table as an owner wrote it from the old native-app guide.
fn android_block(fps: &[&str]) -> String {
    let list: Vec<String> = fps.iter().map(|f| format!("\"{f}\"")).collect();
    format!(
        "\n[android]\npackage = \"org.soos.remote\"\nsha256_cert_fingerprints = [{}]\n",
        list.join(", ")
    )
}

/// SDP15 (migrated, GitHub #735 PR 4): a setup-managed file with a trailing `[android]` table
/// no longer matches the managed grammar: it is backed up byte for byte and replaced by the
/// managed file without the table, the run names `[android]` among the tables not carried over,
/// and the next run changes nothing.
#[test]
fn test_sdp15_managed_file_with_android_table_is_backed_up_without_it() {
    let h = Harness::new("b10");
    let first = h.run_companion(&[]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    let content = format!("{}{}", managed(LOGIN, [true; 8]), android_block(&[FP_A]));
    fs::write(h.remote_toml(), &content).unwrap();
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let backups = h.backups();
    assert_eq!(backups.len(), 1, "the file is saved");
    assert_eq!(fs::read_to_string(&backups[0]).unwrap(), content);
    let written = fs::read_to_string(h.remote_toml()).unwrap();
    assert_eq!(written, managed(LOGIN, [true; 8]));
    assert!(
        !written.contains("[android]"),
        "setup never renders the table"
    );
    assert!(
        text(&out).contains("not carried over (names only, see the backup): [android]"),
        "{}",
        text(&out)
    );
    assert!(!text(&out).contains(FP_A), "no fingerprint is printed");
    let before = h.snapshot();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("[PLAN] companion config: already done"));
    assert_eq!(before, h.snapshot(), "nothing changed");
}

/// SDP16 (migrated, GitHub #735 PR 4): a user file with an `[android]` table (strict or not,
/// with the documented trailing comments) is backed up and replaced without it; its top-level
/// keys are read as before and the old "cannot sign in" note is gone.
#[test]
fn test_sdp16_user_android_table_is_not_carried_over() {
    for (tag, table) in [
        ("strict", android_block(&[FP_A, FP_A.replace("AA", "BB").as_str()])),
        (
            "doc",
            format!("\n[android]   # the app\npackage = \"org.soos.remote\"\nsha256_cert_fingerprints = [\"{FP_A}\"]   # 1 or 2 entries\n"),
        ),
        (
            "loose",
            format!("\n[ android ]\npackage = \"org.soos.remote\"\nsha256_cert_fingerprints = [\"{}\"]\n", FP_A.to_ascii_lowercase()),
        ),
    ] {
        let h = Harness::new(&format!("b12{tag}"));
        let mine = format!(
            "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\nallow_funnel = true\n{table}"
        );
        h.user_file(&mine);
        let out = h.run_companion(&[]);
        assert_eq!(code(&out), 0, "{tag}: {}", text(&out));
        assert_eq!(
            fs::read_to_string(h.remote_toml()).unwrap(),
            managed(LOGIN, [true, false, true, true, true, true, false, true]),
            "{tag}"
        );
        assert_eq!(fs::read_to_string(&h.backups()[0]).unwrap(), mine, "{tag}");
        assert!(
            text(&out).contains("not carried over (names only, see the backup): [android]"),
            "{tag}: the table is named among those not carried over: {}",
            text(&out)
        );
        assert!(
            !text(&out).contains("cannot sign in"),
            "{tag}: {}",
            text(&out)
        );
    }
}

/// SDP17 (migrated, GitHub #735 PR 4): an `[android]` table never refuses a run, whatever
/// Funnel resolves to (`--funnel off`, or the file's own `allow_funnel = false`).
#[test]
fn test_sdp17_android_table_never_needs_funnel() {
    let h = Harness::new("b13");
    h.user_file(&format!(
        "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n{}",
        android_block(&[FP_A])
    ));
    let out = h.run_companion(&["--funnel", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(!text(&out).contains("needs Funnel"), "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(LOGIN, [false, false, true, true, true, true, false, true])
    );

    let h = Harness::new("b13file");
    h.user_file(&format!(
        "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\nallow_funnel = false\n{}",
        android_block(&[FP_A])
    ));
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(!fs::read_to_string(h.remote_toml())
        .unwrap()
        .contains("[android]"));
}

/// SDP18 (migrated, GitHub #735 PR 4): every remote.toml setup writes is the top-level keys
/// only, so a file it rendered never holds a table header.
#[test]
fn test_sdp18_setup_renders_no_table() {
    let h = Harness::new("r211");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let written = fs::read_to_string(h.remote_toml()).unwrap();
    assert!(
        !written.lines().any(|l| l.trim_start().starts_with('[')),
        "{written}"
    );
    let render = code_of(SETUP);
    let start = render
        .find("render_remote_config() {")
        .expect("render_remote_config");
    let body = &render[start..];
    let body = &body[..body.find("\n}\n").expect("end of render_remote_config")];
    assert!(
        !body.contains("\\n["),
        "the render prints no table header: {body}"
    );
}

// ---------------------------------------------------------------------------
// SDP-F: follow-ups of the review of PR #473 (push sender --prefix drop-in)
// ---------------------------------------------------------------------------

const DROP_IN_REL: &str = "etc/systemd/system/soos-push-sender@.service.d/prefix.conf";

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("soos_setup_deps_f_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn artifacts(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    for name in [
        "soos-daemon",
        "soos-admin",
        "soos-enroll",
        "libpam_soos.so",
        "soos",
        "soos-push-sender",
    ] {
        let path = dir.join(name);
        fs::write(&path, format!("fixture:{name}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn run_install(stage: &Path, art: &Path, extra: &[&str]) -> Output {
    Command::new("bash")
        .arg(workspace_root().join("scripts/install.sh"))
        .args([
            OsStr::new("--destdir"),
            stage.as_os_str(),
            OsStr::new("--artifact-dir"),
            art.as_os_str(),
            OsStr::new("--pam-dir"),
            OsStr::new("/usr/lib/security"),
            OsStr::new("--skip-systemd"),
            OsStr::new("--skip-models"),
        ])
        .args(extra)
        .output()
        .expect("run install.sh")
}

fn run_uninstall(stage: &Path, prefix: &str) -> Output {
    Command::new("bash")
        .arg(workspace_root().join("scripts/uninstall.sh"))
        .args([
            OsStr::new("--destdir"),
            stage.as_os_str(),
            OsStr::new("--prefix"),
            OsStr::new(prefix),
            OsStr::new("--keep-data"),
            OsStr::new("--skip-systemd"),
        ])
        .output()
        .expect("run uninstall.sh")
}

const ADMIN_DROP_IN: &str = "# An administrator's own override.\n[Service]\nEnvironment=X=1\n";

/// SDP19 (follow-up 1): `install.sh --prefix /usr` and `uninstall.sh` remove
/// `soos-push-sender@.service.d/prefix.conf` only when it carries the install.sh marker line,
/// like the package hooks; an administrator's file of that name is kept.
#[test]
fn test_sdp19_drop_in_removed_only_with_the_marker() {
    let dir = scratch("install_keep");
    let (stage, art) = (dir.join("stage"), dir.join("art"));
    artifacts(&art);
    let drop_in = stage.join(DROP_IN_REL);
    fs::create_dir_all(drop_in.parent().unwrap()).unwrap();
    fs::write(&drop_in, ADMIN_DROP_IN).unwrap();
    let out = run_install(&stage, &art, &[]);
    assert!(out.status.success(), "install.sh failed:\n{}", text(&out));
    assert_eq!(
        fs::read_to_string(&drop_in).unwrap(),
        ADMIN_DROP_IN,
        "install.sh --prefix /usr keeps an unmarked prefix.conf"
    );
    let out = run_uninstall(&stage, "/usr");
    assert!(out.status.success(), "uninstall.sh failed:\n{}", text(&out));
    assert_eq!(
        fs::read_to_string(&drop_in).unwrap(),
        ADMIN_DROP_IN,
        "uninstall.sh keeps an unmarked prefix.conf"
    );
    let _ = fs::remove_dir_all(&dir);

    // The marked file of an earlier --prefix install is still removed by both.
    let dir = scratch("install_marked");
    let (stage, art) = (dir.join("stage"), dir.join("art"));
    artifacts(&art);
    let out = run_install(&stage, &art, &["--prefix", "/opt/soos"]);
    assert!(out.status.success(), "install.sh failed:\n{}", text(&out));
    let drop_in = stage.join(DROP_IN_REL);
    assert!(drop_in.is_file());
    let out = run_uninstall(&stage, "/opt/soos");
    assert!(out.status.success(), "uninstall.sh failed:\n{}", text(&out));
    assert!(!drop_in.exists(), "a marked drop-in is removed");
    let _ = fs::remove_dir_all(&dir);
}

/// SDP20 (follow-up 2): for a `--prefix` other than `/usr`, "system: already done" also needs
/// the install.sh drop-in for that prefix: a deleted drop-in makes setup run install.sh again.
#[test]
fn test_sdp20_system_up_to_date_compares_the_prefix_drop_in() {
    let h = Harness::new("f2");
    let prefix = h.root.join("opt/soos").display().to_string();
    let args = h.root_args(&prefix);
    let first = h.run_with_root_args(&args, &["--yes", "--no-remote"]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    let drop_in = h.root.join(DROP_IN_REL);
    assert!(drop_in.is_file(), "the stub install.sh wrote the drop-in");
    let again = h.run_with_root_args(&args, &["--yes", "--no-remote"]);
    assert_eq!(code(&again), 0, "{}", text(&again));
    assert!(
        text(&again).contains("[DONE] system: already done"),
        "{}",
        text(&again)
    );
    fs::remove_file(&drop_in).unwrap();
    let out = h.run_with_root_args(&args, &["--yes", "--no-remote"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        has_line(&h.log_lines(), &["uid=0 install.sh"]),
        "a missing drop-in re-runs install.sh: {}",
        text(&out)
    );
}

/// SDP21 (follow-up 3): a trailing slash (and the other text normalisations) of `--prefix` is
/// removed before install.sh, which refuses non-normalised prefixes.
#[test]
fn test_sdp21_prefix_normalised_before_install_sh() {
    let h = Harness::new("f3");
    let prefix = format!("{}//opt/./soos/", h.root.display());
    let args = h.root_args(&prefix);
    let out = h.run_with_root_args(&args, &["--yes", "--no-remote"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let lines = h.log_lines();
    let line = &lines[find_line(&lines, &["install-sh-args"])];
    assert!(
        line.contains(&format!("--prefix {}/opt/soos ", h.root.display())),
        "{line}"
    );
}

// ---------------------------------------------------------------------------
// SDP-D and traceability
// ---------------------------------------------------------------------------

/// SDP22 (SDP-D1): the Docker package matrix exists, checks every group of check_build_deps.sh
/// in the pinned images (ubuntu:24.04, fedora:40, a current Fedora, Arch) and the
/// `REQUIRED_TOOLS` of each installed group, and is a required CI job.
#[test]
fn test_sdp22_docker_package_matrix_wired_into_ci() {
    assert!(
        is_executable(&workspace_root().join(DOCKER_TEST)),
        "{DOCKER_TEST} must be executable"
    );
    let script = read_repo(DOCKER_TEST);
    for needle in [
        "ubuntu:24.04@sha256:008173c23f95b170204355c12626cb5a965d779a7e1283b09e9cffbb1bf33ca3",
        "fedora:40@sha256:3c86d25fef9d2001712bc3d9b091fc40cf04be4767e48f1aa3b785bf58d300ed",
        "fedora:44@sha256:",
        "archlinux:latest@sha256:b21322c663be387c0ed9cbc7bbbfe18e41633ad4e7b7c77cfad45f128be20040",
        "--print-packages",
        "apt-cache show",
        "repoquery",
        "pacman -Si",
        "REQUIRED_TOOLS",
        "command -v",
        "build gui models companion\"",
        ":/workspace:ro",
    ] {
        assert!(
            script.contains(needle),
            "{DOCKER_TEST} must contain `{needle}`"
        );
    }
    let ci = read_repo(".github/workflows/ci.yml");
    let start = ci
        .find("\n  setup-packages:")
        .expect("CI job setup-packages");
    let job = &ci[start + 1..];
    let job = &job[..job.find("\n  # ----").unwrap_or(job.len())];
    for needle in [
        "needs: lint",
        "timeout-minutes:",
        "persist-credentials: false",
        "run: ./tests/docker/setup_packages_test.sh",
    ] {
        assert!(job.contains(needle), "setup-packages: `{needle}`");
    }
    let needs = ci
        .lines()
        .find(|l| l.trim_start().starts_with("needs: [lint, clippy"))
        .expect("ci-success needs");
    assert!(needs.contains("setup-packages"), "required: {needs}");
}

/// SDP23 (migrated, GitHub #735 PR 4): setup no longer renders `[android]`, so the
/// hand-written override fixture `soos-remote` parses (`crates/remote/tests/it/setup_render_tests.rs`
/// SDP25) is not a setup render: setup backs it up and writes the same file without the table.
#[test]
fn test_sdp23_android_fixture_is_not_a_setup_render() {
    let fixture = read_repo("tests/fixtures/setup/remote_android.toml");
    let h = Harness::new("fixture");
    let first = h.run_companion(&[]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    fs::write(h.remote_toml(), &fixture).unwrap();
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let written = fs::read_to_string(h.remote_toml()).unwrap();
    assert_ne!(written, fixture);
    let table = fixture
        .find("\n[android]")
        .expect("the fixture ends with [android]");
    assert_eq!(written, &fixture[..table]);
}

/// SDP24: documentation, ADR, matrix rows and walkthrough 256.
#[test]
fn test_sdp24_docs_adr_matrix_walkthrough() {
    let pkg = read_repo("Docs/PACKAGING_AND_PROVISIONING.md");
    for needle in [
        "remote.toml.bak-",
        "REQUIRED_TOOLS",
        "--print-packages <build|gui|models|companion>",
        "setup_packages_test.sh",
        "bind9-dnsutils",
    ] {
        assert!(
            pkg.contains(needle),
            "PACKAGING_AND_PROVISIONING.md: {needle}"
        );
    }
    let remote = read_repo("Docs/REMOTE_COMPANION.md");
    assert!(
        remote.contains("remote.toml.bak-"),
        "REMOTE_COMPANION.md names the backup"
    );
    let adr = read_repo("AI/DECISIONS.md");
    assert!(
        adr.contains("One Command Without Manual Steps")
            && adr.contains("part 1")
            && adr.contains("java-25"),
        "AI/DECISIONS.md must carry part 1 of the ADR with the Fedora JDK record"
    );
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    for row in ["| SDP1 |", "| SDP24 |", "| SDP25 |", "| SDP26 |"] {
        assert!(matrix.contains(row), "matrix row {row}");
    }
    assert!(
        workspace_root()
            .join("AI/walkthroughs/256_setup_preflight_deps.md")
            .is_file(),
        "walkthrough 256 must exist"
    );
}

// ---------------------------------------------------------------------------
// Candid review of PR A (2026-10-23): B1, N1, N2, N4 (rows SDP27-SDP29)
// ---------------------------------------------------------------------------

/// SDP27 (review B1, N4): quoted keys (`"allow_funnel" = false`, `'allow_unlock' = false`,
/// valid TOML that soos-remote accepts) are read like bare keys, so a written `false` is never
/// turned on; a top-level line that is not parsed but names a feature key (a quoted key with an
/// unrecognized value, a line inside a multi-line string or array, whose `[` lines are not
/// table headers) turns that key off and names it once ("value not recognized"), never the
/// value.
#[test]
fn test_sdp27_quoted_keys_and_unparsed_lines_fail_safe() {
    for (tag, body, expected, unrecognized) in [
        (
            "dquote",
            "\"allow_funnel\" = false\n",
            [false, false, true, true, true, true, false, true],
            None,
        ),
        (
            "squote",
            "'allow_unlock' = false # mine\n",
            [true, false, true, true, true, true, false, true],
            None,
        ),
        (
            "quotedbad",
            "\"camera_view\"=maybe\n",
            [true, false, true, true, true, false, false, true],
            Some("camera_view"),
        ),
        (
            "mlstring",
            "note = \"\"\"\n[not a table]\nallow_funnel = false\n\"\"\"\nallow_unlock = false\n",
            [false, false, true, true, true, true, false, true],
            Some("allow_funnel"),
        ),
        (
            "mlarray",
            "lock_screen_programs = [\n  [\"swaylock\"],\n]\npush_notifications = false\n",
            [true, false, true, false, false, true, false, true],
            None,
        ),
        (
            "twice",
            "allow_funnel = nope\nallow_funnel = also-nope\n",
            [false, false, true, true, true, true, false, true],
            Some("allow_funnel"),
        ),
        // Lead review round 2: a key spelled with a TOML escape is the same key for soos-remote;
        // setup cannot tell which, so every feature key is turned off.
        (
            "escapedkey",
            "\"allow\\u005ffunnel\" = false\n",
            [false; 8],
            Some("allow_funnel, allow_unlock, password_alerts, push_notifications, offline_alerts, camera_view, camera_view_funnel, ring"),
        ),
        // Lead review round 2: `\"""` inside a multi-line basic string does not end it, so its
        // `[x]` line is no header and the later top-level key is still read.
        (
            "escapedquotes",
            "note = \"\"\"\ntext \\\"\"\"\n[x]\n\"\"\"\nallow_funnel = false\n",
            [false, false, true, true, true, true, false, true],
            None,
        ),
    ] {
        let h = Harness::new(&format!("b1{tag}"));
        h.user_file(&format!(
            "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n{body}"
        ));
        let out = h.run_companion(&[]);
        assert_eq!(code(&out), 0, "{tag}: {}", text(&out));
        assert_eq!(
            fs::read_to_string(h.remote_toml()).unwrap(),
            managed(LOGIN, expected),
            "{tag}"
        );
        let t = text(&out);
        if let Some(key) = unrecognized {
            let needle = format!("kept off (value not recognized): {key}");
            assert_eq!(
                t.matches(&needle).count(),
                2,
                "{tag}: named once in the plan and once in the result: {t}"
            );
            let line = t
                .lines()
                .find(|l| l.contains("[PLAN] companion config:"))
                .expect("plan line");
            let list = &line[line.find("value not recognized").expect("list")..];
            let list = list.split(';').next().unwrap_or(list);
            assert_eq!(list.matches(key).count(), 1, "{tag}: deduplicated: {line}");
        }
        for value in ["maybe", "nope", "not a table"] {
            assert!(!t.contains(value), "{tag}: no value printed ({value}): {t}");
        }
    }
}

/// Function bodies of a script written as `name() {` ... `}` at column 0.
fn function_bodies(script: &str) -> Vec<(String, usize, usize, String)> {
    let lines: Vec<&str> = script.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if let Some(name) = lines[i].strip_suffix("() {") {
            if !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            {
                let start = i;
                while i < lines.len() && lines[i] != "}" {
                    i += 1;
                }
                let body = lines[start..i.min(lines.len())].join("\n");
                out.push((name.to_string(), start + 1, i + 1, body));
            }
        }
        i += 1;
    }
    out
}

fn has_word(text: &str, w: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .any(|x| x == w)
}

/// Whether function `name` is guarded for a tool: it holds `guard` or calls a function that
/// does, or every one of its callers (at least one) is guarded, `depth` levels up.
fn guarded(
    name: &str,
    depth: usize,
    bodies: &[(String, usize, usize, String)],
    guard: &str,
) -> bool {
    let Some((_, _, _, body)) = bodies.iter().find(|(n, _, _, _)| n == name) else {
        return false;
    };
    let guard_fns: Vec<&String> = bodies
        .iter()
        .filter(|(_, _, _, b)| b.contains(guard))
        .map(|(n, _, _, _)| n)
        .collect();
    if body.contains(guard) || guard_fns.iter().any(|g| has_word(body, g)) {
        return true;
    }
    if depth == 0 {
        return false;
    }
    let callers: Vec<&String> = bodies
        .iter()
        .filter(|(n, _, _, b)| n != name && has_word(b, name))
        .map(|(n, _, _, _)| n)
        .collect();
    !callers.is_empty() && callers.iter().all(|c| guarded(c, depth - 1, bodies, guard))
}

/// SDP28 (review N2) scanner: every call of an `optional` tool is guarded by `command -v`:
/// see [`guarded`]; a top-level call needs the guard on the same line.
fn unguarded_optional_calls(script: &str, optional: &[&str]) -> Vec<String> {
    let bodies = function_bodies(script);
    let mut found = Vec::new();
    for cmd in lex(script) {
        let Some(k) = command_word_index(&cmd.words) else {
            continue;
        };
        let tool = unquote(&cmd.words[k]);
        if !optional.contains(&tool.as_str()) {
            continue;
        }
        let guard = format!("command -v {tool}");
        match bodies
            .iter()
            .find(|(_, s, e, _)| *s <= cmd.line && cmd.line <= *e)
        {
            None => {
                let line = script.lines().nth(cmd.line - 1).unwrap_or("");
                if !line.contains(&guard) {
                    found.push(format!(
                        "line {}: top-level {tool} without a guard",
                        cmd.line
                    ));
                }
            }
            Some((name, _, _, _)) => {
                if !guarded(name, 3, &bodies, &guard) {
                    found.push(format!(
                        "line {}: {tool} in {name}() is not guarded by `{guard}`",
                        cmd.line
                    ));
                }
            }
        }
    }
    found
}

/// SDP28 (review N2): every call of an `optional` tool of `REQUIRED_TOOLS` is guarded by
/// `command -v` (synthetic rejects and accepts first, then setup.sh).
#[test]
fn test_sdp28_optional_tools_are_guarded() {
    for (snippet, bad) in [
        ("f() {\n    loginctl x\n}\nf\n", true),
        ("loginctl x\n", true),
        ("g() {\n    f\n}\nf() {\n    loginctl x\n}\n", true),
        (
            "f() {\n    command -v loginctl >/dev/null || return 0\n    loginctl x\n}\n",
            false,
        ),
        (
            "p() {\n    command -v loginctl >/dev/null\n}\nf() {\n    p || return 0\n    loginctl x\n}\n",
            false,
        ),
        (
            "g() {\n    command -v loginctl >/dev/null || return 0\n    f\n}\nf() {\n    loginctl x\n}\n",
            false,
        ),
    ] {
        let found = unguarded_optional_calls(snippet, &["loginctl"]);
        assert_eq!(!found.is_empty(), bad, "{snippet:?}: {found:?}");
    }
    let tools = required_tools();
    let optional: Vec<&str> = tools
        .iter()
        .filter(|(_, s)| s.as_str() == "optional")
        .map(|(t, _)| t.as_str())
        .collect();
    assert!(optional.len() >= 5, "{optional:?}");
    let found = unguarded_optional_calls(&read_repo(SETUP), &optional);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// SDP29 (review N1): install.sh and uninstall.sh read install.sh's marker on the FIRST line
/// only (like setup.sh): a file that names it on a later line is the administrator's and kept;
/// install.sh checks a regular file that is not a link before its journaled copy and removal.
#[test]
fn test_sdp29_drop_in_marker_on_the_first_line_only() {
    let later = "# An administrator's override.\n# Written by scripts/install.sh for --prefix /x (copied)\n[Service]\nEnvironment=X=1\n";
    let dir = scratch("marker_first");
    let (stage, art) = (dir.join("stage"), dir.join("art"));
    artifacts(&art);
    let drop_in = stage.join(DROP_IN_REL);
    fs::create_dir_all(drop_in.parent().unwrap()).unwrap();
    fs::write(&drop_in, later).unwrap();
    let out = run_install(&stage, &art, &[]);
    assert!(out.status.success(), "install.sh failed:\n{}", text(&out));
    assert_eq!(
        fs::read_to_string(&drop_in).unwrap(),
        later,
        "install.sh keeps it"
    );
    let out = run_uninstall(&stage, "/usr");
    assert!(out.status.success(), "uninstall.sh failed:\n{}", text(&out));
    assert_eq!(
        fs::read_to_string(&drop_in).unwrap(),
        later,
        "uninstall.sh keeps it"
    );
    let _ = fs::remove_dir_all(&dir);
    let install = code_of("scripts/install.sh");
    assert!(
        install.contains("-f \"${PUSH_SENDER_DROP_IN_DIR}/prefix.conf\" && ! -L \"${PUSH_SENDER_DROP_IN_DIR}/prefix.conf\""),
        "install.sh checks a regular file, not a link, before the journaled copy and removal"
    );
}

/// SDP30 (GitHub #477 CI unblock): the Arch image of the package matrix is digest-pinned but
/// Arch is rolling, so the index refresh is a full `pacman -Syu`, never a refresh alone
/// (`-Sy`, `-yS`, `--sync --refresh`). A refresh without the upgrade followed by `pacman -S` is
/// a partial upgrade: once the live repositories bump a soname (OpenSSL 3 to 4), the group
/// install fails with "could not satisfy dependencies" against the stale libraries of the
/// pinned image.
#[test]
fn test_sdp30_arch_matrix_never_partially_upgrades() {
    /// (refreshes, upgrades) of the pacman options on one line.
    fn pacman_refresh_upgrade(line: &str) -> Option<(bool, bool)> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let at = words.iter().position(|w| *w == "pacman")?;
        let (mut refresh, mut upgrade) = (false, false);
        for word in &words[at + 1..] {
            if let Some(long) = word.strip_prefix("--") {
                refresh |= long == "refresh";
                upgrade |= long == "sysupgrade";
            } else if let Some(short) = word.strip_prefix('-') {
                refresh |= short.contains('S') && short.contains('y');
                upgrade |= short.contains('S') && short.contains('u');
            }
        }
        Some((refresh, upgrade))
    }
    assert_eq!(
        pacman_refresh_upgrade("pacman -Sy --noconfirm"),
        Some((true, false))
    );
    assert_eq!(pacman_refresh_upgrade("pacman -yS x"), Some((true, false)));
    assert_eq!(
        pacman_refresh_upgrade("pacman --sync --refresh x"),
        Some((true, false))
    );
    assert_eq!(
        pacman_refresh_upgrade("pacman --sync --refresh --sysupgrade"),
        Some((true, true))
    );
    assert_eq!(
        pacman_refresh_upgrade("pacman -Syu --noconfirm"),
        Some((true, true))
    );

    let script = read_repo(DOCKER_TEST);
    assert!(
        script.contains("arch) pacman -Syu --noconfirm"),
        "{DOCKER_TEST} must refresh Arch with a full `pacman -Syu --noconfirm`"
    );
    for line in script.lines() {
        if let Some((refresh, upgrade)) = pacman_refresh_upgrade(line) {
            assert!(
                !refresh || upgrade,
                "{DOCKER_TEST} refreshes the Arch index without upgrading: {line}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Security review 2026-11-10, batch 3 (GitHub #480): safe companion defaults and a fail-safe
// remote.toml reader (rows SRD1-SRD9)
// ---------------------------------------------------------------------------

/// The feature values of the `--yes` default profile: remote unlock and the camera view over
/// Funnel off, every other feature on.
const SRD_DEFAULT: [bool; 8] = [true, false, true, true, true, true, false, true];

/// `managed` followed by the carried hardening lines (rendered after the feature keys).
fn managed_carried(values: [bool; 8], carried: &str) -> String {
    format!("{}{carried}", managed(LOGIN, values))
}

/// The plan line of the companion configuration.
fn config_plan_line(t: &str) -> String {
    t.lines()
        .find(|l| l.contains("[PLAN] companion config:"))
        .unwrap_or_else(|| panic!("no companion config plan line:\n{t}"))
        .to_string()
}

/// Runs setup under a pseudo-terminal (`script`), so the run is interactive, feeding `input`
/// line by line.
fn run_tty(h: &Harness, args: &[&str], input: &str) -> Output {
    fs::write(&h.log, "").expect("reset log");
    let prefix = h.root.join("usr").display().to_string();
    let mut words: Vec<String> = vec![
        bash_path().display().to_string(),
        h.repo.join(SETUP).display().to_string(),
    ];
    words.extend(h.root_args(&prefix));
    words.extend(args.iter().map(|a| (*a).to_string()));
    let command = words
        .iter()
        .map(|w| format!("'{}'", w.replace('\'', "'\\''")))
        .collect::<Vec<_>>()
        .join(" ");
    let script = ["/usr/bin/script", "/bin/script"]
        .iter()
        .map(PathBuf::from)
        .find(|p| is_executable(p))
        .expect("util-linux script is needed to drive an interactive run");
    let mut cmd = Command::new(script);
    cmd.args(["-q", "-e", "-c", &command, "/dev/null"])
        .current_dir(&h.dir)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in &h.env {
        cmd.env(k, v);
    }
    cmd.env("SHELL", bash_path());
    cmd.env("TERM", "dumb");
    let mut child = cmd.spawn().expect("spawn script");
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().expect("stdin");
        stdin.write_all(input.as_bytes()).expect("write answers");
    }
    child.wait_with_output().expect("wait script")
}

/// SRD1 (SETB-01): a `--yes` run writes remote unlock and the camera view over Funnel off and
/// says how to turn each on; their options turn them on.
#[test]
fn test_srd1_yes_run_leaves_unlock_and_camera_view_funnel_off() {
    let h = Harness::new("srd1");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(LOGIN, SRD_DEFAULT)
    );
    let line = config_plan_line(&text(&out));
    for needle in [
        "remote unlock off (--remote-unlock on to turn it on)",
        "camera view over Funnel off (--camera-view-funnel on to turn it on)",
        "Funnel on",
        "camera view on",
    ] {
        assert!(line.contains(needle), "{needle}: {line}");
    }

    let h = Harness::new("srd1on");
    let out = h.run_companion(&["--remote-unlock", "on", "--camera-view-funnel", "on"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(LOGIN, [true; 8])
    );
}

/// SRD2 (SETB-01): an absent key is never turned on by a re-run (managed file with a deleted
/// line, user file); an explicit `true` already written stays on; the default-profile note
/// never names the two keys.
#[test]
fn test_srd2_an_absent_key_is_never_turned_on_by_a_rerun() {
    // Managed file, both keys on through their options, then re-run without them: kept on.
    let h = Harness::new("srd2keep");
    let first = h.run_companion(&["--remote-unlock", "on", "--camera-view-funnel", "on"]);
    assert_eq!(code(&first), 0, "{}", text(&first));
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(LOGIN, [true; 8]),
        "an explicit true is kept"
    );
    assert!(text(&out).contains("[PLAN] companion config: already done"));

    // Managed file whose two lines were deleted by hand: the rewrite writes them off.
    let content = managed(LOGIN, [true; 8])
        .replace("allow_unlock = true\n", "")
        .replace("camera_view_funnel = true\n", "");
    fs::write(h.remote_toml(), &content).unwrap();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(LOGIN, SRD_DEFAULT)
    );

    // User file: an explicit true is kept, an absent key is off and never named as turned on.
    for (tag, body, expected) in [
        ("srd2user", "", SRD_DEFAULT),
        (
            "srd2usertrue",
            "allow_unlock = true\n",
            [true, true, true, true, true, true, false, true],
        ),
    ] {
        let h = Harness::new(tag);
        h.user_file(&format!(
            "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n{body}"
        ));
        let out = h.run_companion(&[]);
        assert_eq!(code(&out), 0, "{tag}: {}", text(&out));
        assert_eq!(
            fs::read_to_string(h.remote_toml()).unwrap(),
            managed(LOGIN, expected),
            "{tag}"
        );
        let line = config_plan_line(&text(&out));
        let on = line
            .split("turned on by setup's default profile:")
            .nth(1)
            .unwrap_or("");
        let on = on.split(';').next().unwrap_or("");
        assert!(
            !on.contains("allow_unlock") && !on.contains("camera_view_funnel"),
            "{tag}: {line}"
        );
    }
}

/// SRD3 (SETB-01): an interactive run asks one question for each of the two features, after
/// the identity and before the plan; only a yes turns it on (default no).
#[test]
fn test_srd3_interactive_run_asks_each_question_default_no() {
    for (tag, input, expected) in [
        (
            "srd3yn",
            "y\n\ny\n",
            [true, true, true, true, true, true, false, true],
        ),
        (
            "srd3ny",
            "n\nyes\ny\n",
            [true, false, true, true, true, true, true, true],
        ),
        ("srd3nn", "\n\ny\n", SRD_DEFAULT),
    ] {
        let h = Harness::new(tag);
        let out = run_tty(
            &h,
            &["--no-enroll", "--tailscale-login", LOGIN, "--rp-id", RP_ID],
            input,
        );
        let t = text(&out);
        assert_eq!(code(&out), 0, "{tag}: {t}");
        let unlock = t
            .find("Allow unlocking this PC from the phone?")
            .unwrap_or_else(|| panic!("{tag}: the unlock question is asked: {t}"));
        let camera = t
            .find("Allow the live camera view of this PC from the Internet through Funnel?")
            .unwrap_or_else(|| panic!("{tag}: the camera question is asked: {t}"));
        let proceed = t
            .find("Proceed with this plan?")
            .expect("plan confirmation");
        assert!(unlock < camera && camera < proceed, "{tag}: order: {t}");
        assert_eq!(
            fs::read_to_string(h.remote_toml()).unwrap(),
            managed(LOGIN, expected),
            "{tag}"
        );
    }
    // No question for a key its option or the managed file already decides.
    let h = Harness::new("srd3decided");
    let out = run_tty(
        &h,
        &[
            "--no-enroll",
            "--tailscale-login",
            LOGIN,
            "--rp-id",
            RP_ID,
            "--remote-unlock",
            "off",
            "--camera-view-funnel",
            "on",
        ],
        "y\n",
    );
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(!t.contains("Allow unlocking this PC"), "{t}");
    assert!(!t.contains("Allow the live camera view"), "{t}");
}

/// SRD4 (SETB-02, SETBB-01): the reader tracks multi-line literal strings opened with `'''`
/// whatever they contain, comments, single-line strings, dotted keys and escapes, so a `[` line
/// inside a string or array is never a table header and an explicit `false` after it is kept; a
/// `true` inside a string is never read.
#[test]
fn test_srd4_reader_tracks_strings_comments_dotted_keys_and_escapes() {
    let pinned = format!("allowed_hosts = [\"{RP_ID}\"]\n");
    for (tag, body, expected, carried) in [
        (
            "literal",
            "socket_path = '''/tmp/a\"\"\"\n\"\"\"\n[x]\n'''\nallow_funnel = false\ncamera_view = false\n",
            [false, false, true, true, true, false, false, true],
            String::new(),
        ),
        (
            "comment",
            "push_previews = \"generic\" # quote style: \"\"\"\nsocket_path = \"\"\"\n[x]\n\"\"\"\nallow_funnel = false\n",
            [false, false, true, true, true, true, false, true],
            "push_previews = \"generic\"\n".to_string(),
        ),
        (
            "instring",
            "lock_screen_programs = [\"swaylock'''\"]\nsocket_path = '''\n[x]\n'''\ncamera_view = false\n",
            [true, false, true, true, true, false, false, true],
            String::new(),
        ),
        (
            "dotted",
            "notes.text = \"\"\"\n[x]\nallow_unlock = true\n\"\"\"\ncamera_view = false\n",
            [true, false, true, true, true, false, false, true],
            String::new(),
        ),
        (
            "arrayescape",
            "allowed_hosts = [\"\\\"]\",\n  [\"x\"],\n]\ncamera_view = false\n",
            [true, false, true, true, true, false, false, true],
            pinned.clone(),
        ),
    ] {
        let h = Harness::new(&format!("srd4{tag}"));
        h.user_file(&format!(
            "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n{body}"
        ));
        let out = h.run_companion(&[]);
        let t = text(&out);
        assert_eq!(code(&out), 0, "{tag}: {t}");
        assert_eq!(
            fs::read_to_string(h.remote_toml()).unwrap(),
            managed_carried(expected, &carried),
            "{tag}"
        );
        assert!(
            !config_plan_line(&t).contains("[x]"),
            "{tag}: a [ line inside a string or array is no table: {t}"
        );
    }
}

/// SRD5 (SETBB-01): a construct the reader cannot model (a string or array still open at the
/// end of the file, a one-line string never closed, a closing bracket without an opening one, a
/// backslash outside a string) turns every feature off and says so, never naming a value.
#[test]
fn test_srd5_unreadable_construct_turns_every_feature_off() {
    for (tag, body) in [
        ("openml", "note = \"\"\"\nallow_funnel = true\n"),
        (
            "openarray",
            "lock_screen_programs = [\n  \"/usr/bin/swaylock\",\n",
        ),
        ("openstring", "note = \"unclosed\npassword_alerts = true\n"),
        ("stray", "note = 1]\nallow_funnel = true\n"),
        ("backslash", "note = \\x\nallow_funnel = true\n"),
    ] {
        let h = Harness::new(&format!("srd5{tag}"));
        h.user_file(&format!(
            "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n{body}"
        ));
        let out = h.run_companion(&[]);
        let t = text(&out);
        assert_eq!(code(&out), 0, "{tag}: {t}");
        assert_eq!(
            fs::read_to_string(h.remote_toml()).unwrap(),
            managed(LOGIN, [false; 8]),
            "{tag}"
        );
        assert!(
            config_plan_line(&t)
                .contains("every feature kept off: the file has a construct setup cannot read"),
            "{tag}: {t}"
        );
        assert!(!t.contains("unclosed"), "{tag}: no value printed: {t}");
    }
}

/// SRD6 (RCFG-02): the hardening and privacy keys of a rewritten file are carried over after
/// strict validation, `allowed_hosts` is pinned to the node name, the result stays managed on
/// the next run and equals the fixture `soos-remote` parses; a `credentials_path` setup cannot
/// carry over refuses the run before any change.
#[test]
fn test_srd6_hardening_keys_carried_over_and_allowed_hosts_pinned() {
    let h = Harness::new("srd6");
    h.user_file(&format!(
        "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n\
         allowed_hosts = [\"{RP_ID}\", \"lan-box.example\"]\n\
         push_previews = 'generic'   # privacy\n\
         battery_status = false\n\
         lock_screen_programs = [ \"/usr/bin/swaylock\", \"/opt/locker/bin/lock\" ]\n\
         credentials_path = \"/srv/soos-passkeys/remote-passkeys.json\"\n\
         vapid_subject = \"{SENTINEL} x\"\n"
    ));
    let out = h.run_companion(&[]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let written = fs::read_to_string(h.remote_toml()).unwrap();
    assert_eq!(
        written,
        managed_carried(
            SRD_DEFAULT,
            &format!(
                "allowed_hosts = [\"{RP_ID}\"]\n\
                 push_previews = \"generic\"\n\
                 battery_status = false\n\
                 lock_screen_programs = [\"/usr/bin/swaylock\", \"/opt/locker/bin/lock\"]\n\
                 credentials_path = \"/srv/soos-passkeys/remote-passkeys.json\"\n"
            )
        )
    );
    assert_eq!(
        written.replace(&format!("\"{LOGIN}\""), "\"owner.login@example.com\""),
        read_repo("tests/fixtures/setup/remote_carried.toml"),
        "the carried render equals the fixture soos-remote parses"
    );
    let line = config_plan_line(&t);
    assert!(
        line.contains("carried over: allowed_hosts (pinned to the node name), push_previews, battery_status, lock_screen_programs, credentials_path"),
        "{line}"
    );
    assert!(
        line.contains("not carried over (names only, see the backup): vapid_subject"),
        "{line}"
    );
    assert!(!t.contains(SENTINEL) && !t.contains("soos-passkeys"), "{t}");

    let before = h.snapshot();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        text(&out).contains("[PLAN] companion config: already done"),
        "the carried keys keep the file managed: {}",
        text(&out)
    );
    assert_eq!(before, h.snapshot());

    // allowed_hosts of any value is pinned; a value outside the strict grammar is dropped.
    let h = Harness::new("srd6pin");
    h.user_file(&format!(
        "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\nallowed_hosts = []\npush_previews = \"loud\"\n"
    ));
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed_carried(SRD_DEFAULT, &format!("allowed_hosts = [\"{RP_ID}\"]\n"))
    );
    assert!(
        config_plan_line(&text(&out))
            .contains("not carried over (names only, see the backup): push_previews"),
        "{}",
        text(&out)
    );

    for value in [
        "\"relative/passkeys.json\"",
        "\"/a/../b.json\"",
        "\"/x/\"",
        "[\"/x.json\"]",
    ] {
        let h = Harness::new("srd6cred");
        h.user_file(&format!(
            "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\ncredentials_path = {value}\n"
        ));
        let before = h.snapshot();
        let out = h.run_companion(&[]);
        assert_eq!(code(&out), 2, "{value}: {}", text(&out));
        assert!(
            text(&out).contains("credentials_path") && text(&out).contains("cannot carry it over"),
            "{value}: {}",
            text(&out)
        );
        assert!(!text(&out).contains("relative/passkeys"), "{}", text(&out));
        assert_eq!(before, h.snapshot(), "{value}: refused before any change");
    }
}

// ---------------------------------------------------------------------------
// Intruder alarm part 1c F-1 (GitHub #743, spec AI/architect_spec_intruder_alarm.md §1c.6, R4b-5;
// matrix ITA24): setup carries `intruder_alarm` and `intruder_alarm_threshold`, writes
// `intruder_alarm = true` only when ring and password alerts resolve on, and never turns the
// alarm on itself. The behavioral tests need /bin/bash and run in CI.
// ---------------------------------------------------------------------------

/// The user file of the SRD-IA tests: ring and password alerts on, the alarm `armed` with
/// threshold 4.
fn srd_ia_user_file(alarm: &str) -> String {
    format!(
        "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n\
         ring = true\npassword_alerts = true\n\
         intruder_alarm = {alarm}\nintruder_alarm_threshold = 4\n"
    )
}

/// The plan note of a carried `true` turned off (R4b-5).
const SRD_IA_NOTE: &str = "intruder_alarm: off (needs ring and password_alerts)";

/// SRD-IA (static, runs everywhere): `CARRIED_KEYS` gains `intruder_alarm` and
/// `intruder_alarm_threshold`, after the existing keys, in that order.
#[test]
fn test_srd_ia_carried_keys_list_the_alarm_keys_last() {
    let setup = read_repo(SETUP);
    let line = setup
        .lines()
        .find(|l| l.starts_with("readonly CARRIED_KEYS=("))
        .expect("CARRIED_KEYS");
    assert_eq!(
        line,
        "readonly CARRIED_KEYS=(allowed_hosts push_previews battery_status lock_screen_programs credentials_path intruder_alarm intruder_alarm_threshold)",
        "the alarm keys are carried after the existing ones"
    );
    assert!(
        setup.contains(SRD_IA_NOTE),
        "{SETUP} prints the plan note `{SRD_IA_NOTE}`"
    );
}

/// SRD-IA1: a user file with ring, password alerts, `intruder_alarm = true` and threshold 4
/// renders byte-equal to `tests/fixtures/setup/remote_carried_intruder.toml`, names the two keys
/// as carried, prints no off note, and stays managed on the next run.
#[test]
fn test_srd_ia1_alarm_keys_carried_with_their_prerequisites() {
    let h = Harness::new("srdia1");
    h.user_file(&srd_ia_user_file("true"));
    let out = h.run_companion(&[]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let written = fs::read_to_string(h.remote_toml()).unwrap();
    assert_eq!(
        written,
        managed_carried(
            SRD_DEFAULT,
            "intruder_alarm = true\nintruder_alarm_threshold = 4\n"
        )
    );
    assert_eq!(
        written,
        read_repo("tests/fixtures/setup/remote_carried_intruder.toml"),
        "the carried render equals the fixture soos-remote parses"
    );
    let line = config_plan_line(&t);
    assert!(
        line.contains("carried over: intruder_alarm, intruder_alarm_threshold"),
        "{line}"
    );
    assert!(!line.contains("not carried over"), "{line}");
    assert!(!t.contains(SRD_IA_NOTE), "{t}");

    let before = h.snapshot();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        text(&out).contains("[PLAN] companion config: already done"),
        "the carried alarm keys keep the file managed: {}",
        text(&out)
    );
    assert_eq!(before, h.snapshot());
}

/// SRD-IA2 (`--ring off`) and SRD-IA3 (`--password-alerts off`): a carried `true` is written
/// `intruder_alarm = false` with the plan note (`--ring off` byte-equal to
/// `remote_carried_intruder_off.toml`); the threshold is carried as is. With a carried `false`
/// the render is the same and the note is absent (R4b-5).
#[test]
fn test_srd_ia2_ia3_alarm_turned_off_without_its_prerequisites() {
    let off_lines = "intruder_alarm = false\nintruder_alarm_threshold = 4\n";
    for (tag, option, values) in [
        (
            "srdia2",
            "--ring",
            [true, false, true, true, true, true, false, false],
        ),
        (
            "srdia3",
            "--password-alerts",
            [true, false, false, false, false, true, false, true],
        ),
    ] {
        for (carried, note) in [("true", true), ("false", false)] {
            let h = Harness::new(&format!("{tag}{carried}"));
            h.user_file(&srd_ia_user_file(carried));
            let out = h.run_companion(&[option, "off"]);
            let t = text(&out);
            assert_eq!(code(&out), 0, "{tag} {carried}: {t}");
            let written = fs::read_to_string(h.remote_toml()).unwrap();
            assert_eq!(
                written,
                managed_carried(values, off_lines),
                "{tag} {carried}: intruder_alarm = false, threshold kept"
            );
            if tag == "srdia2" {
                assert_eq!(
                    written,
                    read_repo("tests/fixtures/setup/remote_carried_intruder_off.toml"),
                    "{tag} {carried}: the off render equals the fixture"
                );
            }
            assert_eq!(
                t.contains(SRD_IA_NOTE),
                note,
                "{tag} {carried}: the note only when a carried true is turned off: {t}"
            );
        }
    }
}

/// SRD-IA4: a value outside the strict grammar (`intruder_alarm` other than `true`/`false`,
/// `intruder_alarm_threshold` other than 1 to 10) is dropped with the "not carried over" note;
/// the edge values 1 and 10 are carried; absent keys stay absent (setup never adds them).
#[test]
fn test_srd_ia4_alarm_values_outside_the_grammar_are_dropped() {
    let h = Harness::new("srdia4");
    h.user_file(&format!(
        "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n\
         intruder_alarm = \"yes\"\nintruder_alarm_threshold = 11\n"
    ));
    let out = h.run_companion(&[]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(LOGIN, SRD_DEFAULT)
    );
    let line = config_plan_line(&t);
    let dropped = line
        .split("not carried over (names only, see the backup): ")
        .nth(1)
        .unwrap_or_else(|| panic!("dropped note: {line}"));
    let dropped = dropped.split(';').next().unwrap_or("");
    for key in ["intruder_alarm", "intruder_alarm_threshold"] {
        assert!(
            dropped.split(", ").any(|k| k == key),
            "{key} dropped: {line}"
        );
    }
    assert!(!t.contains("\"yes\""), "no value printed: {t}");

    for (tag, threshold, carried) in [
        ("srdia4zero", "0", false),
        ("srdia4one", "1", true),
        ("srdia4ten", "10", true),
        ("srdia4str", "\"3\"", false),
    ] {
        let h = Harness::new(tag);
        h.user_file(&format!(
            "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n\
             intruder_alarm_threshold = {threshold}\n"
        ));
        let out = h.run_companion(&[]);
        assert_eq!(code(&out), 0, "{tag}: {}", text(&out));
        let expected = if carried {
            managed_carried(
                SRD_DEFAULT,
                &format!("intruder_alarm_threshold = {threshold}\n"),
            )
        } else {
            managed(LOGIN, SRD_DEFAULT)
        };
        assert_eq!(
            fs::read_to_string(h.remote_toml()).unwrap(),
            expected,
            "{tag}"
        );
    }

    // Absent stays absent: setup never adds either key and never turns the alarm on.
    let h = Harness::new("srdia4absent");
    h.user_file(&format!(
        "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\nring = true\npassword_alerts = true\n"
    ));
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let written = fs::read_to_string(h.remote_toml()).unwrap();
    assert!(!written.contains("intruder_alarm"), "{written}");
    let h = Harness::new("srdia4fresh");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        !fs::read_to_string(h.remote_toml())
            .unwrap()
            .contains("intruder_alarm"),
        "a fresh render never names the alarm"
    );
}

/// SRD12 (GitHub #920): the choices that the desktop app writes are carried in their rendered
/// spelling (`tests/fixtures/setup/remote_carried_app.toml`, which `soos-remote` parses), the file
/// stays managed, and a managed file that the app changed is kept too. The position over the
/// Internet goes off with what it needs. A value outside the grammar is dropped, a restriction
/// outside it stops setup.
#[test]
fn test_srd12_the_choices_of_the_app_are_kept() {
    let fixture = read_repo("tests/fixtures/setup/remote_carried_app.toml");
    let (_, lines) = fixture.split_once("ring = true\n").unwrap();
    let head = format!("allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n");
    let h = Harness::new("srd12");
    // The same values as a person writes them.
    let by_hand = lines
        .replace("\"on_request\"", "'on_request'  # mine")
        .replace("[\"unlock\", \"camera\"]", "[ 'unlock',\"camera\", ]");
    h.user_file(&format!("{head}{by_hand}"));
    let out = h.run_companion(&[]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let written = fs::read_to_string(h.remote_toml()).unwrap();
    assert_eq!(written, managed_carried(SRD_DEFAULT, lines));
    let login = format!("\"{LOGIN}\"");
    assert_eq!(
        written.replace(&login, "\"owner.login@example.com\""),
        fixture
    );
    assert!(dropped_names(&config_plan_line(&t)).is_empty(), "{t}");

    let before = h.snapshot();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("[PLAN] companion config: already done"));
    assert_eq!(before, h.snapshot());

    let out = h.run_companion(&["--funnel", "off"]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let written = fs::read_to_string(h.remote_toml()).unwrap();
    assert!(written.contains("\nlocate_funnel = false\n"), "{written}");
    assert!(written.contains("\nlocate = \"on_request\"\n"), "{written}");
    assert!(t.contains("locate_funnel: off (needs locate and allow_funnel)"));

    // Outside the grammar: dropped and named, the value never printed.
    for (tag, key, value) in [
        ("srd12fps", "camera_fps", "11"),
        ("srd12size", "camera_width", "480"),
        ("srd12low", "camera_quality", "49"),
        ("srd12high", "camera_quality", "86"),
        ("srd12where", "locate", "\"always\""),
    ] {
        let h = Harness::new(tag);
        h.user_file(&format!("{head}{key} = {value}\n"));
        let out = h.run_companion(&[]);
        let t = text(&out);
        assert_eq!(code(&out), 0, "{tag}: {t}");
        assert_eq!(
            fs::read_to_string(h.remote_toml()).unwrap(),
            managed(LOGIN, SRD_DEFAULT),
            "{tag}"
        );
        assert_eq!(dropped_names(&config_plan_line(&t)), [key], "{tag}");
    }

    // A restriction outside the grammar stops setup instead (GitHub #935; owner agreement of
    // 2026-12-29): the file untouched, no backup, the key named, the value never printed.
    for (tag, key, value) in [
        ("srd12lock", "allow_lock", "\"true\""),
        ("srd12view", "camera_max_view_s", "9"),
        ("srd12long", "camera_max_view_s", "301"),
        (
            "srd12twice",
            "device_bound_actions",
            "[\"unlock\", \"unlock\"]",
        ),
        ("srd12other", "device_bound_actions", "[\"lock\"]"),
    ] {
        let h = Harness::new(tag);
        let file = format!("{head}{key} = {value}\n");
        h.user_file(&file);
        let before = h.snapshot();
        let out = h.run_companion(&[]);
        // The path of the checkout holds a process id, whose digits are not the value.
        let t = text(&out).replace(&h.dir.display().to_string(), "");
        assert_eq!(code(&out), 2, "{tag}: {t}");
        assert_eq!(fs::read_to_string(h.remote_toml()).unwrap(), file, "{tag}");
        assert!(h.backups().is_empty(), "{tag}");
        assert_eq!(before, h.snapshot(), "{tag}: nothing changed");
        let refusal = t
            .lines()
            .find(|l| l.contains(&format!("sets {key} in a form setup cannot carry it over")))
            .unwrap_or_else(|| panic!("{tag}: {t}"));
        assert!(!refusal.contains(value), "{tag}: {refusal}");
        assert!(!t.contains(&format!("= {value}")), "{tag}: {t}");
    }
}

/// SRD13 (GitHub #935): a restriction of the owner survives a run with `--yes`, from a file that
/// setup manages; one that setup cannot carry stops the preflight before any change, named and
/// without its value. The defaults written out are kept too.
#[test]
fn test_srd13_a_restriction_is_kept_or_stops_setup() {
    for (n, line) in [
        "device_bound_actions = [\"unlock\", \"camera\"]",
        "allow_lock = false",
        "allow_lock_funnel = false",
        "allow_lock = true",
        "allow_lock_funnel = true",
        "camera_max_view_s = 30",
        "camera_view_unlocked = false",
        "locate_funnel = false",
    ]
    .iter()
    .enumerate()
    {
        let h = Harness::new(&format!("srd13keep{n}"));
        let file = managed_carried(SRD_DEFAULT, &format!("{line}\n"));
        h.user_file(&file);
        let out = h.run(&["--yes"]);
        assert_eq!(code(&out), 0, "{line}: {}", text(&out));
        assert_eq!(fs::read_to_string(h.remote_toml()).unwrap(), file, "{line}");
        assert!(h.backups().is_empty(), "{line}: still a managed file");
    }

    for (n, (key, lines, value)) in [
        (
            "device_bound_actions",
            "device_bound_actions = [\n  \"unlock\",\n]",
            "\"unlock\",\n",
        ),
        (
            "device_bound_actions",
            "device_bound_actions = [\"\\u0075nlock\"]",
            "u0075",
        ),
        (
            "device_bound_actions",
            "device_bound_actions = \"unlock-only\"",
            "unlock-only",
        ),
        ("allow_lock", "allow_lock = \"false\"", "\"false\""),
        ("allow_lock", "allow_lock = nope", "nope"),
        (
            "allow_lock",
            "allow_lock = false\nallow_lock = true",
            "allow_lock = ",
        ),
        ("allow_lock", "\"allow\\u005flock\" = false", "u005f"),
        ("allow_lock_funnel", "allow_lock_funnel = 0", "= 0"),
        (
            "allow_lock_funnel",
            "\"allow_lock\\U0000005Ffunnel\" = false",
            "U0000005F",
        ),
        ("camera_max_view_s", "camera_max_view_s = 0x1E", "0x1E"),
        ("camera_max_view_s", "camera_max_view_s = +3_1", "3_1"),
        (
            "credentials_path",
            "\"credentials\\u005fpath\" = \"/srv/p.json\"",
            "/srv/p.json",
        ),
    ]
    .iter()
    .enumerate()
    {
        let h = Harness::new(&format!("srd13stop{n}"));
        h.user_file(&managed_carried(SRD_DEFAULT, &format!("{lines}\n")));
        let before = h.snapshot();
        let out = h.run(&["--yes"]);
        let t = text(&out);
        assert_eq!(code(&out), 2, "{lines}: {t}");
        assert!(
            t.contains(&format!("sets {key} in a form setup cannot carry it over")),
            "{lines}: {t}"
        );
        assert!(!t.contains(value), "{lines}: no value printed: {t}");
        assert_eq!(before, h.snapshot(), "{lines}: refused before any change");
    }
}

/// SRD18 (GitHub #935): every spelling of a restriction that `soos-remote` reads is carried over or
/// stops setup, whatever `soos-remote` itself would do with it.
#[test]
fn test_srd18_no_spelling_of_a_restriction_is_lost() {
    let head =
        format!("allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\nallow_unlock = true\n");
    let both = "device_bound_actions = [\"unlock\", \"camera\"]\n";
    let unlock = "device_bound_actions = [\"unlock\"]\n";
    for (n, (line, kept)) in [
        (
            "device_bound_actions = [\"unlock\", \"camera\"] # see section [2r]",
            both,
        ),
        (
            "device_bound_actions = [\"unlock\", \"camera\"] # [\"lock\"]",
            both,
        ),
        ("device_bound_actions=['unlock','camera',]#]", both),
        ("device_bound_actions   =\t[ \"unlock\" , 'camera' ]", both),
        ("\"device_bound_actions\" = [\"unlock\"] # a, [b]", unlock),
        ("'device_bound_actions' = [\"unlock\"]\r", unlock),
        ("  device_bound_actions = [\"unlock\"] # ] ]\r", unlock),
        (
            "device_bound_actions = [] # none [yet]",
            "device_bound_actions = []\n",
        ),
        ("allow_lock = false # [2r]\r", "allow_lock = false\n"),
        (
            "\"allow_lock_funnel\"=false#\"true\"",
            "allow_lock_funnel = false\n",
        ),
        (
            "camera_max_view_s = 30 # not 301",
            "camera_max_view_s = 30\n",
        ),
        (
            "lock_screen_programs = [\"/usr/bin/swaylock\"] # [mine]",
            "lock_screen_programs = [\"/usr/bin/swaylock\"]\n",
        ),
    ]
    .iter()
    .enumerate()
    {
        let h = Harness::new(&format!("srd18keep{n}"));
        h.user_file(&format!("{head}{line}\n"));
        let out = h.run_companion(&[]);
        assert_eq!(code(&out), 0, "{line}: {}", text(&out));
        let written = fs::read_to_string(h.remote_toml()).unwrap();
        assert!(written.ends_with(&format!("\n{kept}")), "{line}: {written}");
        assert!(written.contains("\nallow_unlock = true\n"), "{written}");
    }
    for (n, line) in [
        "device_bound_actions = [\"unlock\", \"camra\"]",
        "device_bound_actions = [\"camra\", \"unlock\"]",
        "device_bound_actions = [\"camra\"]",
        "device_bound_actions = [\"unlock\", \"camera\", \"unlock\"]",
        "device_bound_actions = [\"lock\"] # [2r]",
        "device_bound_actions = [\"unlock\", # ]\n]",
        "device_bound_actions = [\n  'unlock', # [a]\n  \"camera\",\n]",
        "device_bound_actions = [\"unlock\"]\ndevice_bound_actions = [\"unlock\"]",
        "device_bound_actions = [\"\"\"unlock\"\"\"]",
        "device_bound_actions = { unlock = true }",
        "device_bound_actions = \"unlock\"",
        "device_bound_actions.unlock = true",
        "allow_lock = \"True\"",
        "allow_lock_funnel = \"true\"",
        "allow_lock = false false",
        "camera_max_view_s = 5",
        "camera_max_view_s = 30.0",
        "camera_max_view_s = 1000",
    ]
    .iter()
    .enumerate()
    {
        let h = Harness::new(&format!("srd18stop{n}"));
        h.user_file(&format!("{head}{line}\n"));
        let before = h.snapshot();
        let out = h.run_companion(&[]);
        let t = text(&out);
        assert_eq!(code(&out), 2, "{line}: {t}");
        assert!(
            t.contains("in a form setup cannot carry it over"),
            "{line}: {t}"
        );
        assert!(!t.contains("camra"), "{t}");
        assert_eq!(before, h.snapshot(), "{line}");
    }
}

/// Puts `remote.toml` in a state that setup never writes through.
fn spoil_remote_toml(h: &Harness, state: &str) {
    let (file, dir) = (h.remote_toml(), h.config_dir());
    let aside = h.home.join("aside");
    let mode = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    match state {
        "link" => {
            fs::rename(&file, &aside).unwrap();
            std::os::unix::fs::symlink(&aside, &file).unwrap();
        }
        "linkeddir" => {
            fs::rename(&dir, &aside).unwrap();
            std::os::unix::fs::symlink(&aside, &dir).unwrap();
        }
        "unreadable" => mode(&file, 0o000),
        "shareddir" => mode(&dir, 0o770),
        "directory" => {
            fs::remove_file(&file).unwrap();
            fs::create_dir(&file).unwrap();
        }
        "backuplink" => {
            std::os::unix::fs::symlink(&aside, dir.join("remote.toml.soos-setup.bak")).unwrap();
        }
        other => panic!("{other}"),
    }
}

/// SRD19 (GitHub #934): the engine refuses an answer about the Internet for a `remote.toml` that it
/// cannot write, so the screen must not ask (SSC41 has the same states).
#[test]
fn test_srd19_an_unusable_file_refuses_the_answer() {
    for state in [
        "link",
        "linkeddir",
        "unreadable",
        "shareddir",
        "directory",
        "backuplink",
    ] {
        let h = Harness::new(&format!("srd19{state}"));
        h.user_file(&managed(LOGIN, SRD_DEFAULT));
        spoil_remote_toml(&h, state);
        let out = h.run(&["--yes", "--dry-run", "--progress", "--funnel", "off"]);
        let t = text(&out);
        assert_eq!(code(&out), 2, "{state}: {t}");
        assert!(
            t.contains("The phone companion options cannot be applied"),
            "{state}: {t}"
        );
    }
}

/// The words of the array `name` of `scripts/setup.sh`, written on one line.
fn setup_list(script: &str, name: &str) -> Vec<String> {
    script
        .lines()
        .find_map(|l| {
            l.strip_prefix(&format!("readonly {name}=("))?
                .strip_suffix(')')
        })
        .unwrap_or_else(|| panic!("no list {name}"))
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// SRD14 (GitHub #935): every key that `soos-remote` reads is classified for setup: identity,
/// feature, carried, or dropped because dropping it narrows the exposure or changes no access. A
/// new key of `FileConfig` fails here until somebody decides, and a carried key must be known to
/// both readers of the file.
#[test]
fn test_srd14_every_key_of_the_companion_is_classified() {
    // socket_path and push_socket_path go back to the private runtime paths; without the [android]
    // table no Android application is accepted.
    const DROPPED: [&str; 3] = ["socket_path", "push_socket_path", "android"];
    let config = read_repo("crates/remote/src/config.rs");
    let body = config
        .split_once("\nstruct FileConfig {\n")
        .and_then(|(_, rest)| rest.split_once("\n}\n"))
        .expect("struct FileConfig")
        .0;
    let keys: BTreeSet<String> = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("//") && !l.starts_with('#'))
        .map(|l| {
            let (name, kind) = l.split_once(": ").unwrap_or_else(|| panic!("field: {l}"));
            assert!(kind.starts_with("Option<"), "{l}");
            name.trim_start_matches("pub ").to_string()
        })
        .collect();
    assert!(
        !config.contains("serde(rename"),
        "a renamed key is not read here"
    );

    let script = read_repo(SETUP);
    let carried: Vec<String> = ["CARRIED_KEYS", "CARRIED_SETTING_KEYS", "CARRIED_APP_KEYS"]
        .iter()
        .flat_map(|name| setup_list(&script, name))
        .collect();
    let mut classified = vec!["allowed_logins".to_string(), "rp_id".to_string()];
    classified.extend(setup_list(&script, "COMPANION_KEYS"));
    classified.extend(carried.iter().cloned());
    classified.extend(DROPPED.map(str::to_string));
    let known: BTreeSet<String> = classified.iter().cloned().collect();
    assert_eq!(known.len(), classified.len(), "one class for each key");
    assert_eq!(keys, known, "classify the key in scripts/setup.sh or here");

    for reader in ["parse_user_remote_config", "classify_remote_config"] {
        let body = script
            .split_once(&format!("\n{reader}() {{\n"))
            .and_then(|(_, rest)| rest.split_once("\n}\n"))
            .expect(reader)
            .0;
        let read: BTreeSet<&str> = body
            .lines()
            .filter_map(|l| l.trim().strip_suffix(')'))
            .flat_map(|l| l.split('|'))
            .collect();
        for key in &carried {
            assert!(read.contains(key.as_str()), "{reader} does not read {key}");
        }
    }
    for key in setup_list(&script, "KEPT_OR_STOP_KEYS") {
        assert!(carried.contains(&key), "{key} is not carried");
    }
}

/// SRD15 (GitHub #934): the answer about the Internet that `./setup.sh` gives before Tailscale is
/// there does not stop the run that installs it; without the screen it is still refused.
#[test]
fn test_srd15_the_screen_answers_before_tailscale_is_there() {
    for (tag, answer) in [("srd15off", "off"), ("srd15on", "on")] {
        let h = Harness::new(tag);
        let helper = "scripts/setup_exposure.sh";
        fs::copy(workspace_root().join(helper), h.repo.join(helper)).unwrap();
        fs::remove_file(h.stubs.join("tailscale")).unwrap();
        let args = ["--yes", "--no-enroll", "--dry-run", "--funnel", answer];
        let out = h.run(&args);
        assert_eq!(code(&out), 2, "{answer}: {}", text(&out));
        let out = h.run(&[&args[..], &["--progress"]].concat());
        let t = text(&out);
        assert_eq!(code(&out), 0, "{answer}: {t}");
        assert!(t.contains("[PLAN] tailscale install: will run"), "{t}");
        assert!(!h.remote_toml().exists());
    }
}

/// SRD17 (GitHub #934): under the screen (`--progress`) Funnel is never on without an answer, on
/// the command line or in the file; the default of the engine alone is unchanged.
#[test]
fn test_srd17_the_screen_never_turns_funnel_on_unasked() {
    let head = format!("allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n");
    for (n, (file, args, on)) in [
        ("", &["--progress"][..], false),
        (head.as_str(), &["--progress"], false),
        (
            &format!("{head}allow_funnel = true\n"),
            &["--progress"],
            true,
        ),
        (&head, &["--progress", "--funnel", "on"], true),
        ("", &[], true),
    ]
    .into_iter()
    .enumerate()
    {
        let h = Harness::new(&format!("srd17n{n}"));
        if !file.is_empty() {
            h.user_file(file);
        }
        // A dry run: the harness has no `sudo -n`, which `--progress` asks for.
        let out = h.run_companion(&[args, &["--dry-run"]].concat());
        let t = text(&out);
        assert_eq!(code(&out), 0, "{file:?} {args:?}: {t}");
        let line = config_plan_line(&t);
        // "camera view over Funnel off" is on the line too.
        let off = line.contains("Funnel off (not asked yet)");
        assert_eq!(off, !on, "{file:?} {args:?}: {line}");
        assert_eq!(line.contains("Funnel on, "), on, "{file:?}: {line}");
    }
}

/// SRD16 (GitHub #934): a file that setup cannot take over (two accounts) is kept when it already
/// says what the screen was answered, and refused otherwise: an answer is never ignored.
#[test]
fn test_srd16_a_kept_file_agrees_with_the_answer() {
    let head =
        format!("allowed_logins = [\"{USER_LOGIN}\", \"b@example.com\"]\nrp_id = \"{RP_ID}\"\n");
    for (n, (line, answer, kept)) in [
        ("", "off", true),
        ("allow_funnel = false\n", "off", true),
        ("allow_funnel = true\n", "on", true),
        ("", "on", false),
        ("allow_funnel = true\n", "off", false),
        (
            "allow_funnel = true # a\nallow_funnel = nope\n",
            "off",
            false,
        ),
        ("\"allow\\u005ffunnel\" = true\n", "off", false),
        ("vapid_subject = \"open\n", "off", false),
    ]
    .iter()
    .enumerate()
    {
        let h = Harness::new(&format!("srd16n{n}"));
        let file = format!("{head}{line}");
        h.user_file(&file);
        let out = h.run(&["--yes", "--funnel", answer]);
        let want = if *kept { 0 } else { 2 };
        assert_eq!(code(&out), want, "{line:?} {answer}: {}", text(&out));
        assert_eq!(fs::read_to_string(h.remote_toml()).unwrap(), file);
    }
}

/// The keys named by the "not carried over" note of the config plan line.
fn dropped_names(line: &str) -> Vec<String> {
    line.split("not carried over (names only, see the backup): ")
        .nth(1)
        .and_then(|rest| rest.split(';').next())
        .map(|list| list.split(", ").map(str::to_string).collect())
        .unwrap_or_default()
}

/// ACT19 (GitHub #921): a rewritten `remote.toml` keeps the choice of the owner for
/// `unlock_history`, `true` or `false`, stays managed on the next run, and setup never adds the
/// key nor turns it on. Anything but a boolean is dropped and named. The template of the
/// installer names the key, commented and off.
#[test]
fn test_act19_setup_keeps_the_choice() {
    for (name, value, kept) in [
        (
            "act19on",
            Some("true   # mine"),
            Some("unlock_history = true\n"),
        ),
        ("act19off", Some("false"), Some("unlock_history = false\n")),
        ("act19bad", Some("\"true\""), None),
        ("act19none", None, None),
    ] {
        let h = Harness::new(name);
        let line = value.map_or_else(String::new, |v| format!("unlock_history = {v}\n"));
        h.user_file(&format!(
            "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n{line}"
        ));
        let out = h.run_companion(&[]);
        let t = text(&out);
        assert_eq!(code(&out), 0, "{t}");
        assert_eq!(
            fs::read_to_string(h.remote_toml()).unwrap(),
            managed_carried(SRD_DEFAULT, kept.unwrap_or_default()),
            "{name}"
        );
        let plan = config_plan_line(&t);
        assert_eq!(
            plan.contains("carried over: unlock_history"),
            kept.is_some(),
            "{plan}"
        );
        assert_eq!(
            dropped_names(&plan),
            if value.is_some() && kept.is_none() {
                vec!["unlock_history".to_string()]
            } else {
                Vec::new()
            }
        );
        let before = h.snapshot();
        let out = h.run(&["--yes"]);
        assert_eq!(code(&out), 0, "{}", text(&out));
        assert_eq!(before, h.snapshot(), "{name}: still managed");
    }
    assert!(!read_repo("scripts/setup.sh").contains("unlock_history = true"));
    let template = read_repo("scripts/install_remote.sh");
    assert!(template.contains("\n# unlock_history = false\n"));
    assert!(!template.contains("unlock_history = true"));
}

/// SRD10 (GitHub #597 RCFG-02, owner decision Q3 a): `vapid_subject` and `poll_interval_ms` of
/// a rewritten file are carried over after strict validation, after the other carried keys;
/// the render equals `tests/fixtures/setup/remote_carried_push.toml` (which `soos-remote`
/// parses), stays managed on the next run, and no value is printed. A value outside the
/// grammar (a subject that is not `mailto:<local>@<domain>` or `https://<host>[/<path>]`
/// without space or quote, an interval outside 250 to 10000 or not a bare integer) is dropped
/// and named; setup never adds either key.
#[test]
fn test_srd10_vapid_subject_and_poll_interval_carried_over() {
    let h = Harness::new("srd10");
    h.user_file(&format!(
        "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n\
         poll_interval_ms = 500   # slower polling\n\
         vapid_subject = 'mailto:owner@example.org'\n"
    ));
    let out = h.run_companion(&[]);
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let written = fs::read_to_string(h.remote_toml()).unwrap();
    assert_eq!(
        written,
        managed_carried(
            SRD_DEFAULT,
            "vapid_subject = \"mailto:owner@example.org\"\npoll_interval_ms = 500\n"
        )
    );
    assert_eq!(
        written.replace(&format!("\"{LOGIN}\""), "\"owner.login@example.com\""),
        read_repo("tests/fixtures/setup/remote_carried_push.toml"),
        "the carried render equals the fixture soos-remote parses"
    );
    let line = config_plan_line(&t);
    assert!(
        line.contains("carried over: vapid_subject, poll_interval_ms"),
        "{line}"
    );
    assert!(dropped_names(&line).is_empty(), "nothing dropped: {line}");
    assert!(
        !t.contains("owner@example.org") && !t.contains("slower polling") && !line.contains("500"),
        "no value printed: {t}"
    );

    let before = h.snapshot();
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(
        text(&out).contains("[PLAN] companion config: already done"),
        "the carried keys keep the file managed: {}",
        text(&out)
    );
    assert_eq!(before, h.snapshot());

    // Edge values are carried; values outside the grammar are dropped and named.
    for (tag, key, value, carried) in [
        ("srd10min", "poll_interval_ms", "250", Some("250")),
        ("srd10max", "poll_interval_ms", "10000", Some("10000")),
        ("srd10low", "poll_interval_ms", "249", None),
        ("srd10high", "poll_interval_ms", "10001", None),
        ("srd10zero", "poll_interval_ms", "0500", None),
        ("srd10str", "poll_interval_ms", "\"500\"", None),
        ("srd10neg", "poll_interval_ms", "-500", None),
        (
            "srd10https",
            "vapid_subject",
            "\"https://push.example.org/contact\"",
            Some("\"https://push.example.org/contact\""),
        ),
        ("srd10http", "vapid_subject", "\"http://example.org\"", None),
        ("srd10nomail", "vapid_subject", "\"mailto:owner\"", None),
        (
            "srd10space",
            "vapid_subject",
            "\"mailto:a b@example.org\"",
            None,
        ),
        (
            "srd10quote",
            "vapid_subject",
            "\"mailto:a\\\"b@example.org\"",
            None,
        ),
        ("srd10bare", "vapid_subject", "\"example.org\"", None),
        ("srd10empty", "vapid_subject", "\"\"", None),
        (
            "srd10query",
            "vapid_subject",
            "\"https://example.org/?q\"",
            None,
        ),
    ] {
        let h = Harness::new(tag);
        h.user_file(&format!(
            "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\n{key} = {value}\n"
        ));
        let out = h.run_companion(&[]);
        let t = text(&out);
        assert_eq!(code(&out), 0, "{tag}: {t}");
        let expected = match carried {
            Some(v) => managed_carried(SRD_DEFAULT, &format!("{key} = {v}\n")),
            None => managed(LOGIN, SRD_DEFAULT),
        };
        assert_eq!(
            fs::read_to_string(h.remote_toml()).unwrap(),
            expected,
            "{tag}"
        );
        let dropped = dropped_names(&config_plan_line(&t));
        assert_eq!(
            dropped.iter().any(|k| k == key),
            carried.is_none(),
            "{tag}: {t}"
        );
    }

    // Absent stays absent: a fresh render never names either key.
    let h = Harness::new("srd10fresh");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let written = fs::read_to_string(h.remote_toml()).unwrap();
    assert!(
        !written.contains("vapid_subject") && !written.contains("poll_interval_ms"),
        "{written}"
    );
}

/// SRD7 (SETB-03, SETB-01, GUI-03): with Funnel on, the guide checks `tailscale serve status`
/// before the Funnel command, says Funnel publishes every handler on port 443 of the node,
/// states what becomes reachable from the Internet behind a passkey, and says that turning Funnel
/// off keeps the public listener until the Tailscale command of the operator guide removes it
/// (setup.sh never contains that command's `--https` spelling, SET3); the manual installer and
/// the operator guide say the same.
#[test]
fn test_srd7_funnel_guide_checks_serve_status_and_states_the_exposure() {
    let h = Harness::new("srd7");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    let status = t
        .find("tailscale serve status")
        .expect("serve status check");
    let funnel = t
        .find("tailscale funnel --bg unix:")
        .expect("funnel command");
    assert!(status < funnel, "the check comes first:\n{t}");
    for needle in [
        "Funnel publishes every handler on port 443 of this node",
        "From the Internet, whoever holds a passkey of this PC",
        "keeps the public listener published",
        "Docs/REMOTE_COMPANION.md section 2b",
    ] {
        assert!(t.contains(needle), "{needle}:\n{t}");
    }
    let risk = t
        .lines()
        .find(|l| l.contains("From the Internet, whoever holds a passkey"))
        .expect("risk line");
    assert!(
        !risk.contains("unlock this PC") && !risk.contains("live camera"),
        "{risk}"
    );

    let h = Harness::new("srd7on");
    let out = h.run_companion(&["--remote-unlock", "on", "--camera-view-funnel", "on"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    let risk = t
        .lines()
        .find(|l| l.contains("From the Internet, whoever holds a passkey"))
        .expect("risk line");
    assert!(
        risk.contains("unlock this PC") && risk.contains("live camera"),
        "{risk}"
    );

    let manual = read_repo("scripts/install_remote.sh");
    let status = manual
        .find("tailscale serve status")
        .expect("install_remote.sh check");
    let funnel = manual
        .find("tailscale funnel --bg")
        .expect("install_remote.sh funnel");
    assert!(status < funnel);
    assert!(manual.contains("every handler on port 443"));
    let doc = read_repo("Docs/REMOTE_COMPANION.md");
    assert!(doc.contains("Funnel publishes every handler on port 443 of this node"));
    assert!(doc.contains("must list only `/` proxy unix:"));
}

/// SRD8 (SETB-01): the help says which two features stay off unless asked, and the kept-file
/// summary lists them off.
#[test]
fn test_srd8_help_and_kept_summary_name_the_asked_features() {
    let h = Harness::new("srd8");
    let out = h.run(&["--help"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let help = text(&out).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        help.contains(
            "Remote unlock and the camera view over Funnel stay off unless their option says on"
        ),
        "{help}"
    );
    let setup = read_repo(SETUP);
    assert!(setup.contains("allow_unlock = false (asked), password_alerts = true"));
    assert!(setup.contains("camera_view_funnel = false (asked)"));
}

/// SRD9: the ADR, the matrix rows and the walkthrough record the change.
#[test]
fn test_srd9_adr_matrix_and_walkthrough() {
    let decisions = read_repo("AI/DECISIONS.md");
    assert!(
        decisions.contains("Setup Leaves Remote Unlock and the Camera View Over Funnel Off"),
        "AI/DECISIONS.md must carry the batch 3 ADR"
    );
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    for row in 1..=9 {
        assert!(
            matrix.contains(&format!("| SRD{row} |")),
            "matrix row SRD{row}"
        );
    }
    assert!(workspace_root()
        .join("AI/walkthroughs/259_setup_remote_defaults.md")
        .is_file());
}

// ---------------------------------------------------------------------------
// RNG14: the `ring` key of the find-my-PC ring (GitHub #678, spec
// `AI/architect_spec_remote_ring.md` section 8.8, owner answer Q1). New tests; the
// migrations of the existing tests are listed in section 20 of the spec.
// ---------------------------------------------------------------------------

/// A setup-managed `remote.toml` written before the `ring` key existed.
fn managed_without_ring() -> String {
    managed(LOGIN, SRD_DEFAULT).replace("ring = true\n", "")
}

/// RNG14: setup writes `ring = true` wherever it writes `remote.toml` (passkeys are then
/// configured: `rp_id` is written beside it) and says so in the summary.
#[test]
fn test_rng_installer_setup_writes_ring_true_with_rp_id() {
    let h = Harness::new("rng_on");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let written = fs::read_to_string(h.remote_toml()).unwrap();
    assert_eq!(written, managed(LOGIN, SRD_DEFAULT));
    assert!(written.contains("ring = true\n"), "{written}");
    assert!(
        written.contains(&format!("rp_id = \"{RP_ID}\"")),
        "ring is never written without rp_id"
    );
    let t = text(&out);
    assert!(
        !t.contains("new in this version"),
        "a first install prints no upgrade note: {t}"
    );
}

/// RNG14: `--ring off` writes `false`, an explicit `false` is kept by a re-run, and
/// `--ring on` turns it on again.
#[test]
fn test_rng_installer_ring_off_option_and_kept_false() {
    let h = Harness::new("rng_off");
    let out = h.run_companion(&["--ring", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let mut off = SRD_DEFAULT;
    off[7] = false;
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(LOGIN, off)
    );
    assert!(
        text(&out).contains("--ring on"),
        "the way back is named, like every other feature that is off: {}",
        text(&out)
    );
    // A re-run without the option keeps the explicit false.
    let out = h.run(&["--yes"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(LOGIN, off)
    );
    // Its own flag turns it on again.
    let out = h.run_companion(&["--ring", "on"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(LOGIN, SRD_DEFAULT)
    );
}

/// RNG14: `ring` is a `COMPANION_KEYS` member (last), has its option, label and the usage
/// line, and is not an asked key (no question, no prerequisite entry).
#[test]
fn test_rng_installer_ring_not_an_asked_key() {
    let setup = read_repo(SETUP);
    let keys = setup
        .lines()
        .find(|l| l.contains("readonly COMPANION_KEYS=("))
        .expect("COMPANION_KEYS");
    let block = &setup[setup.find(keys).unwrap()..];
    let list: String = block.chars().take_while(|c| *c != ')').collect();
    let names: Vec<&str> = list.split('(').nth(1).unwrap().split_whitespace().collect();
    assert_eq!(
        names.last(),
        Some(&"ring"),
        "ring is the last companion key: {names:?}"
    );
    let asked = setup
        .lines()
        .find(|l| l.contains("ASKED_KEYS=("))
        .expect("ASKED_KEYS");
    assert!(
        !asked.contains("ring"),
        "ring is not asked (owner Q1): {asked}"
    );
    assert!(
        setup.contains("FEATURE_OPTION[ring]=--ring"),
        "FEATURE_OPTION[ring]"
    );
    assert!(
        setup.contains("FEATURE_LABEL[ring]="),
        "FEATURE_LABEL[ring]"
    );
    assert!(
        setup.contains("--ring <on|off>"),
        "the usage line names --ring <on|off>"
    );
    assert!(
        !setup.contains("FEATURE_PREREQS[ring]"),
        "no prerequisite entry: rp_id is always written beside it"
    );
}

/// RNG14: the root-free installer only ships a commented template and never enables the ring.
#[test]
fn test_rng_installer_template_leaves_ring_commented() {
    let script = read_repo("scripts/install_remote.sh");
    assert!(
        script.contains("# Optional: ring the PC from the phone at the chosen volume (section 2m). Needs rp_id and a fresh passkey check per ring."),
        "the comment line of the template"
    );
    assert!(
        script.lines().any(|l| l.trim() == "# ring = false"),
        "the commented key"
    );
    assert!(
        !script.lines().any(|l| l.trim_start().starts_with("ring =")),
        "install_remote.sh never enables the feature"
    );
}

/// RNG14: the companion summary says what the ring is and that every ring asks a passkey.
#[test]
fn test_rng_installer_summary_sentence() {
    let h = Harness::new("rng_sum");
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(
        t.contains("ring: on (the phone can ring this PC with an alarm; a passkey check is asked every time)"),
        "{t}"
    );
    let line = config_plan_line(&t);
    assert!(line.contains("ring on"), "the plan line names ring: {line}");
    let h = Harness::new("rng_sum_off");
    let out = h.run_companion(&["--ring", "off"]);
    let t = text(&out);
    assert!(
        !t.contains("ring: on ("),
        "an off ring is not described as on: {t}"
    );
}

/// RNG14 (revision 3 E): re-running setup on a setup-managed file without a `ring` key turns it
/// on, never silently; a first install prints no such note.
#[test]
fn test_rng_installer_upgrade_adds_ring_and_says_so() {
    let h = Harness::new("rng_upgrade");
    h.user_file(&managed_without_ring());
    let out = h.run_companion(&[]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(h.remote_toml()).unwrap(),
        managed(LOGIN, SRD_DEFAULT),
        "ring = true is written on the upgrade"
    );
    let t = text(&out);
    assert!(
        t.contains(
            "new in this version, on after this run (--ring off to disable, or ring = false)"
        ),
        "the upgrade is never silent: {t}"
    );
    assert!(
        config_plan_line(&t).contains("ring on (new)"),
        "{}",
        config_plan_line(&t)
    );

    // A hand-written file (no managed marker) is never edited, so no note.
    let h = Harness::new("rng_upgrade_hand");
    h.user_file(&format!(
        "allowed_logins = [\"{USER_LOGIN}\"]\nrp_id = \"{RP_ID}\"\nallow_funnel = false\n"
    ));
    let out = h.run_companion(&[]);
    assert!(
        !text(&out).contains("new in this version"),
        "{}",
        text(&out)
    );
}

/// RNG14: the soos-remote side is documented where the installer is (section 5 row, option).
#[test]
fn test_rng_installer_docs_name_the_ring_option() {
    let doc = read_repo("Docs/PACKAGING_AND_PROVISIONING.md");
    assert!(
        doc.contains("--ring"),
        "Docs/PACKAGING_AND_PROVISIONING.md lists --ring"
    );
    let remote = read_repo("Docs/REMOTE_COMPANION.md");
    assert!(
        remote.contains("`ring`"),
        "Docs/REMOTE_COMPANION.md section 5 has the ring row"
    );
}

/// T-11 (audit constraint 29): `ring = true` never appears without `rp_id` in the same file,
/// because `ring = true` without `rp_id` makes the whole companion exit 78. Static part: the
/// rendered fixtures and the order inside `render_remote_config`; behavioural part: the files
/// the setup scenarios write.
#[test]
fn test_rng_installer_ring_true_always_comes_with_rp_id() {
    let setup = read_repo(SETUP);
    let render = setup
        .split("render_remote_config() {")
        .nth(1)
        .expect("render_remote_config")
        .split("\n}\n")
        .next()
        .unwrap();
    let rp = render.find("rp_id = ").expect("render writes rp_id");
    let keys = render
        .find("COMPANION_KEYS")
        .expect("render writes the companion keys");
    assert!(rp < keys, "rp_id is written before the feature keys");
    let list = setup
        .lines()
        .find(|l| l.contains("readonly COMPANION_KEYS=("))
        .expect("COMPANION_KEYS");
    assert!(
        list.contains("ring"),
        "ring is written by the same render as rp_id: {list}"
    );
    for name in [
        "remote.toml",
        "remote_carried.toml",
        "remote_android.toml",
        "remote_carried_intruder.toml",
        "remote_carried_intruder_off.toml",
    ] {
        let fixture = read_repo(&format!("tests/fixtures/setup/{name}"));
        if fixture.lines().any(|l| l.trim() == "ring = true") {
            assert!(fixture.lines().any(|l| l.starts_with("rp_id = ")), "{name}");
        }
    }
    for (tag, extra) in [
        ("rng_rp_default", vec![]),
        ("rng_rp_on", vec!["--ring", "on"]),
    ] {
        let h = Harness::new(tag);
        let out = h.run_companion(&extra);
        assert_eq!(code(&out), 0, "{tag}: {}", text(&out));
        let written = fs::read_to_string(h.remote_toml()).unwrap();
        if written.lines().any(|l| l.trim() == "ring = true") {
            assert!(
                written.lines().any(|l| l.starts_with("rp_id = ")),
                "{tag}: {written}"
            );
        }
    }
}

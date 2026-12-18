//! One-command setup, PR B of the owner decisions of 2026-10-23 (GitHub #362 and #707; spec
//! `AI/architect_spec_one_command_setup.md` sections 7 and 19; ADR 2026-12-18 "Setup Exposes the
//! Phone Companion Through Tailscale"; rows STX1-STX24): `scripts/setup_exposure.sh`, the only
//! file of the setup chain that changes Tailscale or reaches the network.
//!
//! The static contracts read the helper with the SCN lexer of `setup_scanner_contract.rs`. The
//! behavioral contracts run the real helper against stubs only (`tailscale`, `curl`, `dig`,
//! `gpg`, the package managers, `systemctl`, `id`, `runuser`, `sleep`) and the real `jq`: no
//! real Tailscale command, no network, no package, no root (ADR 2026-10-06 agent rule).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests utilize direct assertions, panics, and indexing"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::setup_scanner_contract::{command_word_index, lex, unquote};

pub(crate) const HELPER: &str = "scripts/setup_exposure.sh";
const HOST: &str = "pc.tail1234.ts.net";
const LOGIN: &str = "owner.login@example.com";
const FPR: &str = "2596A99EAAB33821893C0A79458CA832957F5868";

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

/// The helper without comment-only lines.
fn code_of_helper() -> String {
    read_repo(HELPER)
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The words after the command word up to the end of the command, unquoted, without
/// redirections and without a trailing `&`.
fn tailscale_args(words: &[String], k: usize) -> Vec<String> {
    words[k + 1..]
        .iter()
        .map(|w| unquote(w))
        .filter(|w| {
            let bare = w.trim_start_matches(|c: char| c.is_ascii_digit() || c == '&');
            !(bare.starts_with('>') || bare.starts_with('<') || w == "&")
        })
        .collect()
}

/// STX-S1 allow-list: the only Tailscale command word sequences of the setup chain (spec
/// section 12.1, owner decision OD-T1). Shared with the harness migration M7 of
/// `setup_user_phase_contract.rs` through the same sequences.
pub(crate) fn tailscale_sequence_allowed(args: &[&str]) -> bool {
    let socket_ok = |w: &str| {
        w == "unix:${socket}"
            || w.strip_prefix("unix:/run/user/")
                .and_then(|r| r.split_once('/'))
                .is_some_and(|(uid, rest)| {
                    !uid.is_empty()
                        && uid.chars().all(|c| c.is_ascii_digit())
                        && rest == "soos-remote/remote.sock"
                })
    };
    match args {
        ["version"] | ["version", "--daemon"] => true,
        ["status", "--json", "--peers=false"] => true,
        ["serve", "status", "--json"] => true,
        ["serve" | "funnel", "--bg", "--yes", target] => socket_ok(target),
        ["funnel", "--https=443", "off"] => true,
        ["down"] | ["up"] => true,
        _ => false,
    }
}

/// Every `tailscale` command of a script that is not in the allow-list.
fn disallowed_tailscale_calls(script: &str) -> Vec<String> {
    let mut bad = Vec::new();
    for cmd in lex(script) {
        let Some(k) = command_word_index(&cmd.words) else {
            continue;
        };
        if unquote(&cmd.words[k]) != "tailscale" {
            continue;
        }
        let args = tailscale_args(&cmd.words, k);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        if !tailscale_sequence_allowed(&refs) {
            bad.push(format!("line {}: {}", cmd.line, cmd.words.join(" ")));
        }
    }
    bad
}

// ---------------------------------------------------------------------------
// Static contracts
// ---------------------------------------------------------------------------

/// STX1 (STX-S1): every Tailscale command of the helper is one of the allow-list; synthetic
/// forbidden sequences are rejected first.
#[test]
fn test_stx_s1_tailscale_call_allowlist() {
    for (snippet, bad) in [
        ("tailscale serve reset\n", true),
        ("run_bounded 30 tailscale up --reset\n", true),
        ("tailscale set --operator=x\n", true),
        ("tailscale serve --http 80 unix:${socket}\n", true),
        ("tailscale funnel --bg 8080\n", true),
        ("tailscale funnel --bg --yes localhost:8080\n", true),
        ("tailscale logout\n", true),
        ("tailscale cert x\n", true),
        (
            "run_bounded 30 tailscale funnel --bg --yes \"unix:${socket}\" </dev/null >/dev/null\n",
            false,
        ),
        ("run_bounded 30 tailscale up </dev/null &\n", false),
        (
            "x=\"$(run_bounded 10 tailscale serve status --json 2>/dev/null)\"\n",
            false,
        ),
        ("command -v tailscale >/dev/null 2>&1\n", false),
    ] {
        assert_eq!(
            !disallowed_tailscale_calls(snippet).is_empty(),
            bad,
            "STX-S1 verdict for {snippet:?}"
        );
    }
    let helper = read_repo(HELPER);
    let bad = disallowed_tailscale_calls(&helper);
    assert!(
        bad.is_empty(),
        "{HELPER} runs Tailscale commands outside the allow-list:\n{}",
        bad.join("\n")
    );
    for word in [
        "serve reset",
        "funnel reset",
        "--tcp",
        "--tls-terminated-tcp",
        "--operator",
        "--reset",
        "logout",
        "localhost:",
    ] {
        assert!(
            !code_of_helper().contains(word),
            "{HELPER} never contains `{word}`"
        );
    }
    // setup.sh itself still runs only the version query (SET3, SET41 and SCN2/3/6 unchanged).
    let setup = read_repo("scripts/setup.sh");
    for cmd in lex(&setup) {
        let Some(k) = command_word_index(&cmd.words) else {
            continue;
        };
        if unquote(&cmd.words[k]) == "tailscale" {
            assert_eq!(
                cmd.words.get(k + 1).map(|w| unquote(w)).as_deref(),
                Some("version"),
                "setup.sh runs only the version query: {}",
                cmd.words.join(" ")
            );
        }
    }
}

/// STX2 (STX-S2): `curl` only in the probe form or the key form (HTTPS only, bounded, no
/// redirect, `-q` first, never `-k`/`--insecure`/`-L`); `dig` only the `NS ts.net` and the
/// non-recursive `@<ns> <host> A` forms; every `jq` filter is a single-quoted literal.
#[test]
fn test_stx_s2_curl_dig_and_jq_forms() {
    let helper = read_repo(HELPER);
    let mut curls = 0;
    let mut digs = 0;
    let mut jqs = 0;
    for cmd in lex(&helper) {
        let Some(k) = command_word_index(&cmd.words) else {
            continue;
        };
        let name = unquote(&cmd.words[k]);
        let rest = tailscale_args(&cmd.words, k);
        let text = rest.join(" ");
        match name.as_str() {
            "curl" => {
                curls += 1;
                assert_eq!(
                    rest.first().map(String::as_str),
                    Some("-q"),
                    "-q first: {text}"
                );
                for forbidden in ["-k", "--insecure", "-L", "--location", "-x", "--proxy"] {
                    assert!(!rest.iter().any(|w| w == forbidden), "{forbidden}: {text}");
                }
                for needed in [
                    "--proto",
                    "=https",
                    "--tlsv1.2",
                    "--max-redirs",
                    "--max-time",
                    "--max-filesize",
                    "--connect-timeout",
                ] {
                    assert!(rest.iter().any(|w| w == needed), "{needed}: {text}");
                }
                let probe = text.contains("--resolve")
                    && text.contains("--noproxy")
                    && text.contains("--user-agent soos-setup-probe")
                    && text.contains("--output /dev/null")
                    && text.contains("https://${host}/");
                let key = text.contains("--proto-redir =https")
                    && text.contains("--fail")
                    && text.contains("--output ${file}")
                    && text.ends_with("${url}");
                assert!(
                    probe ^ key,
                    "curl is the probe form or the key form: {text}"
                );
            }
            "dig" => {
                digs += 1;
                assert!(
                    text.contains("+short") && text.contains("+time=") && text.contains("+tries="),
                    "{text}"
                );
                let ns = text.ends_with("NS ts.net");
                let a = text.contains("+norecurse") && text.contains("@${ns} ${host} A");
                assert!(
                    ns ^ a,
                    "dig is the NS ts.net or the @<ns> <host> A form: {text}"
                );
            }
            "jq" => {
                jqs += 1;
                let raw = &cmd.words[k + 1..];
                assert_eq!(raw.first().map(String::as_str), Some("-r"), "{text}");
                let filter = &raw[1];
                assert!(
                    filter.starts_with('\'') && filter.ends_with('\''),
                    "the jq filter is one single-quoted literal: {text}"
                );
                for word in &raw[2..] {
                    assert!(
                        ["<<<", "\"${json}\"", "2>/dev/null"].contains(&word.as_str()),
                        "jq reads only the here-string of the bounded answer: {text}"
                    );
                }
            }
            _ => {}
        }
    }
    assert_eq!(curls, 2, "the probe and the key download");
    assert_eq!(digs, 2, "NS ts.net and @<ns> <host> A");
    assert_eq!(jqs, 2, "status and serve status");
    assert!(
        !helper.contains("| sh") && !helper.contains("|sh"),
        "never curl | sh"
    );
    assert!(
        !helper.contains("install.sh"),
        "never Tailscale's install.sh"
    );
}

/// STX3 (STX-S3): pinned bounds, strict mode, no `eval`/`source`; root-only and user-only
/// modes refuse the wrong caller.
#[test]
fn test_stx_s3_constants_strict_mode_and_callers() {
    let helper = read_repo(HELPER);
    for constant in [
        "readonly MAX_TS_JSON_BYTES=262144",
        "readonly TS_QUERY_TIMEOUT_S=10",
        "readonly TS_CHANGE_TIMEOUT_S=30",
        "readonly TS_UP_TIMEOUT_S=60",
        "readonly TS_RUNNING_WAIT_S=60",
        "readonly TS_LOGIN_WAIT_S=600",
        "readonly DNS_TIMEOUT_S=3",
        "readonly DNS_TRIES=2",
        "readonly MAX_INGRESS_IPS=4",
        "readonly PROBE_CONNECT_TIMEOUT_S=5",
        "readonly PROBE_MAX_TIME_S=10",
        "readonly PROBE_MAX_BYTES=65536",
        "readonly FUNNEL_PROBE_WINDOW_S=90",
        "readonly FUNNEL_PROBE_INTERVAL_S=5",
        "readonly E2E_PROBE_WINDOW_S=30",
        "readonly STUCK_SPAN_S=60",
        "readonly MAX_TAILSCALE_RECOVERIES=1",
        "readonly KEY_MAX_BYTES=65536",
        &format!("readonly TAILSCALE_REPO_KEY_FPR=\"{FPR}\""),
    ] {
        assert!(
            helper.lines().any(|l| l.trim() == constant),
            "{HELPER} must declare `{constant}`"
        );
    }
    for line in helper
        .lines()
        .filter(|l| l.trim_start().starts_with("readonly "))
    {
        if let Some((_, value)) = line.split_once('=') {
            assert_ne!(value.trim(), "0", "no zero bound: {line}");
        }
    }
    let helper_code = code_of_helper();
    assert!(helper_code.contains("set -euo pipefail") && helper_code.contains("export LC_ALL=C"));
    for forbidden in ["eval ", "source ", "set -x", ". /", "--arg "] {
        assert!(
            !helper_code.contains(forbidden),
            "{HELPER} never uses `{forbidden}`"
        );
    }
    assert!(helper.starts_with("#!/usr/bin/env bash\n"));
    let mode = fs::metadata(workspace_root().join(HELPER))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111, "{HELPER} is executable");

    let h = Hx::new("callers");
    for args in [
        &[
            "expose",
            "--uid",
            "1000",
            "--user",
            "alice",
            "--mode",
            "funnel",
            "--recover",
            "yes",
        ][..],
        &[
            "prepare",
            "--action",
            "start",
            "--family",
            "arch",
            "--sysconfdir",
            "/etc",
            "--sign-in",
            "no",
        ][..],
    ] {
        let out = h.run(args, false);
        assert_eq!(code(&out), 2, "{args:?} as a user: {}", text(&out));
    }
    for args in [
        &[
            "probe", "--host", HOST, "--expect", "any", "--window", "ingress",
        ][..],
        &[
            "fetch-key",
            "--id",
            "ubuntu",
            "--codename",
            "noble",
            "--out",
            "/tmp",
        ][..],
    ] {
        let out = h.run(args, true);
        assert_eq!(code(&out), 2, "{args:?} as root: {}", text(&out));
    }
    assert!(h
        .log_lines()
        .iter()
        .all(|l| !l.contains(" curl ") && !l.contains(" tailscale ")));
}

/// STX4 (STX-S4, OD-Q1): the repository install uses the family's official method: fixed
/// source line and `.repo` content, `signed-by`, `gpgcheck=1`, `repo_gpgcheck=1`, the
/// fingerprint compared before any write, no `curl` in the root modes.
#[test]
fn test_stx_s4_repository_install_is_pinned() {
    let helper = read_repo(HELPER);
    for needle in [
        "deb [signed-by=%s] %s/%s %s main",
        "readonly KEY_BASE_URL=\"https://pkgs.tailscale.com/stable\"",
        "'baseurl=https://pkgs.tailscale.com/stable/fedora/$basearch'",
        "'gpgcheck=1'",
        "'repo_gpgcheck=1'",
        "'gpgkey=https://pkgs.tailscale.com/stable/fedora/repo.gpg'",
        "%s/%s/%s.noarmor.gpg",
        "--with-colons --show-keys",
    ] {
        assert!(helper.contains(needle), "{HELPER} must contain {needle}");
    }
    let body = |name: &str| {
        let start = helper
            .find(&format!("\n{name}() {{"))
            .unwrap_or_else(|| panic!("{name}"));
        let end = helper[start + 1..].find("\n}\n").unwrap() + start + 1;
        helper[start..end].to_string()
    };
    let install = body("install_package");
    let check = install
        .find("key_fingerprint_ok")
        .expect("fingerprint check");
    for write in ["write_file", "rpm --import", "apt-get", "install -d"] {
        let at = install.find(write).unwrap_or_else(|| panic!("{write}"));
        assert!(check < at, "the fingerprint is compared before `{write}`");
    }
    for root_mode in [
        "install_package",
        "mode_prepare",
        "mode_expose",
        "recover_stuck",
        "sign_in",
    ] {
        assert!(
            !body(root_mode).contains("curl "),
            "{root_mode} never runs curl (root)"
        );
    }
    assert!(body("mode_fetch_key").contains("is_root && usage_error"));
}

// ---------------------------------------------------------------------------
// Behavioral harness: the helper alone, against stubs
// ---------------------------------------------------------------------------

/// Logs `uid=<0|1000> <name> <args>`.
const PROLOGUE: &str = r#"
__uid=1000
[[ "${STUB_AS_ROOT:-0}" == 1 ]] && __uid=0
printf 'uid=%s %s\n' "${__uid}" "$(basename "$0") $*" >> "${STUB_LOG}"
"#;

/// Scripted Tailscale: the backend state, tags, capabilities and serve configuration live in
/// files of the stub state directory; `funnel`/`serve`/`down`/`up` change them.
const STUB_TAILSCALE: &str = r#"
s="${STUB_STATE}"
host="pc.tail1234.ts.net"
ours() {
    printf '{"TCP":{"443":{"HTTPS":true}},"Web":{"%s:443":{"Handlers":{"/":{"Proxy":"%s"}}}},"AllowFunnel":{"%s:443":%s}}\n' "${host}" "$1" "${host}" "$2" > "$s/serve.json"
}
case "$*" in
    "status --json --peers=false")
        [[ -e "$s/ts_hang" ]] && exec "$(cat "$s/real_sleep")" 60
        if [[ -e "$s/ts_daemon_down" ]]; then
            echo "failed to connect to local tailscaled; it doesn't appear to be running" >&2
            exit 1
        fi
        [[ -e "$s/ts_empty" ]] && exit 0
        st="$(cat "$s/ts_state" 2>/dev/null || echo Running)"
        tags="$(cat "$s/ts_tags" 2>/dev/null || echo '[]')"
        fcap='"funnel":null,'
        [[ -e "$s/ts_no_funnel_cap" ]] && fcap=''
        printf '{"BackendState":"%s","Self":{"DNSName":"%s.","UserID":7,"Tags":%s,"CapMap":{"https":null,%s"other":null}},"User":{"7":{"LoginName":"owner.login@example.com"}}}\n' "$st" "$host" "$tags" "$fcap"
        ;;
    "serve status --json") cat "$s/serve.json" 2>/dev/null || echo '{}' ;;
    "funnel --bg --yes unix:"*) [[ -e "$s/ts_no_apply" ]] || ours "${4}" true ;;
    "serve --bg --yes unix:"*) [[ -e "$s/ts_no_apply" ]] || ours "${4}" false ;;
    "funnel --https=443 off")
        t="$(grep -o 'unix:[^"]*' "$s/serve.json" | head -n1)"
        ours "$t" false
        ;;
    down) echo Stopped > "$s/ts_state" ;;
    up)
        if [[ -e "$s/ts_up_fail" ]]; then
            echo "Error: changing settings via 'tailscale up' requires mentioning all non-default flags" >&2
            exit 1
        fi
        printf 'To authenticate, visit:\n\n\thttps://login.tailscale.com/a/abc123\n' >&2
        [[ -e "$s/ts_login_never" ]] && exit 0
        echo Running > "$s/ts_state"
        [[ -e "$s/stuck_forever" ]] || rm -f "$s/stuck"
        ;;
    *) exit 64 ;;
esac
"#;

/// `curl`: the key download writes the stub key; a probe consumes one `<rc> <code>` line of
/// `curl_seq` (the last line repeats; default `0 502`); `stuck` forces 35.
const STUB_CURL: &str = r#"
out=""
prev=""
for a in "$@"; do
    [[ "${prev}" == --output ]] && out="$a"
    prev="$a"
done
if [[ -n "${out}" && "${out}" != /dev/null ]]; then
    [[ -e "${STUB_STATE}/curl_key_fail" ]] && exit 22
    printf 'stub-key' > "${out}"
    exit 0
fi
seq="${STUB_STATE}/curl_seq"
line="0 502"
if [[ -s "${seq}" ]]; then
    line="$(head -n1 "${seq}")"
    if [[ "$(wc -l < "${seq}")" -gt 1 ]]; then
        tail -n +2 "${seq}" > "${seq}.t" && mv "${seq}.t" "${seq}"
    fi
fi
[[ -e "${STUB_STATE}/stuck" ]] && line="35 000"
rc="${line%% *}"
[[ "${rc}" == 0 ]] && printf '%s' "${line#* }"
exit "${rc}"
"#;

const STUB_DIG: &str = r#"
case "$*" in
    *" NS ts.net") printf 'ns1.dnsimple.com.\nns2.dnsimple-edge.net.\n' ;;
    *" A") if [[ -e "${STUB_STATE}/dig_a" ]]; then cat "${STUB_STATE}/dig_a"; else printf '176.58.90.46\n176.58.90.63\n'; fi ;;
esac
"#;

const STUB_GPG: &str = r#"
fpr="$(cat "${STUB_STATE}/gpg_fpr" 2>/dev/null || echo 2596A99EAAB33821893C0A79458CA832957F5868)"
printf 'pub:-:255:22:458CA832957F5868:1:::-:::scESC::::::23::0:\nfpr:::::::::%s:\nuid:-::::1::x::Tailscale Inc.::::::::::0:\nsub:-:255:18:B1547A3DDAAF03C6:1::::::e::::::23:\nfpr:::::::::2F625B3A774B946822EDDBEEB1547A3DDAAF03C6:\n' "${fpr}"
"#;

const STUB_ID: &str = r#"
if [[ "$*" == "-u" ]]; then
    if [[ "${STUB_AS_ROOT:-0}" == 1 ]]; then echo 0; else echo 1000; fi
fi
"#;

const STUB_GETENT: &str = r#"
[[ "$*" == "passwd alice" ]] && echo "alice:x:1000:1000:Alice:/home/alice:/bin/bash"
"#;

const STUB_RUNUSER: &str = r#"
[[ "${1:-}" == "-u" ]] || exit 64
shift 2
[[ "${1:-}" == "--" ]] && shift
export STUB_AS_ROOT=0
exec "$@"
"#;

const SAFE: &[&str] = &[
    "bash", "env", "cat", "mkdir", "rm", "chmod", "mktemp", "head", "tail", "grep", "install",
    "timeout", "readlink", "cut", "date", "sort", "wc", "cp", "mv", "basename", "printf", "true",
];

struct Hx {
    dir: PathBuf,
    stubs: PathBuf,
    state: PathBuf,
    log: PathBuf,
    etc: PathBuf,
    out: PathBuf,
}

impl Hx {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("soos_stx_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let stubs = dir.join("stubs");
        let tools = dir.join("tools");
        let state = dir.join("state");
        let etc = dir.join("etc");
        let out = dir.join("out");
        for d in [&stubs, &tools, &state, &etc, &out] {
            fs::create_dir_all(d).unwrap();
        }
        fs::set_permissions(&out, fs::Permissions::from_mode(0o700)).unwrap();
        let log = dir.join("stub.log");
        fs::write(&log, "").unwrap();
        let path_var = std::env::var_os("PATH").unwrap();
        let find = |tool: &str| {
            std::env::split_paths(&path_var)
                .map(|d| d.join(tool))
                .find(|p| {
                    fs::metadata(p)
                        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                })
        };
        for tool in SAFE.iter().chain(["jq"].iter()) {
            let found = find(tool).unwrap_or_else(|| panic!("{tool} is needed by the harness"));
            std::os::unix::fs::symlink(found, tools.join(tool)).unwrap();
        }
        fs::write(
            state.join("real_sleep"),
            find("sleep").unwrap().display().to_string(),
        )
        .unwrap();
        let bash = find("bash").unwrap();
        let baked = format!(
            "#!{}\nSTUB_LOG='{}'\nSTUB_STATE='{}'\n",
            bash.display(),
            log.display(),
            state.display()
        );
        for (name, body, logged) in [
            ("tailscale", STUB_TAILSCALE, true),
            ("curl", STUB_CURL, true),
            ("dig", STUB_DIG, true),
            ("gpg", STUB_GPG, true),
            ("id", STUB_ID, false),
            ("getent", STUB_GETENT, false),
            ("runuser", STUB_RUNUSER, true),
            ("systemctl", "", true),
            ("pacman", "", true),
            ("apt-get", "", true),
            ("dnf", "", true),
            ("rpm", "", true),
            ("sleep", "", false),
        ] {
            let path = stubs.join(name);
            let prologue = if logged { PROLOGUE } else { "" };
            fs::write(&path, format!("{baked}{prologue}{body}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        fs::write(
            etc.join("os-release"),
            "ID=ubuntu\nVERSION_CODENAME=noble\nPRETTY_NAME=\"Ubuntu 24.04\"\n",
        )
        .unwrap();
        Self {
            dir,
            stubs,
            state,
            log,
            etc,
            out,
        }
    }

    fn touch(&self, name: &str, content: &str) {
        fs::write(self.state.join(name), content).unwrap();
    }

    fn run(&self, args: &[&str], root: bool) -> Output {
        fs::write(&self.log, "").unwrap();
        let path = format!(
            "{}:{}",
            self.stubs.display(),
            self.dir.join("tools").display()
        );
        Command::new(self.dir.join("tools/bash"))
            .arg(workspace_root().join(HELPER))
            .args(args)
            .env_clear()
            .env("PATH", path)
            .env("LC_ALL", "C")
            .env("TMPDIR", &self.dir)
            .env("STUB_AS_ROOT", if root { "1" } else { "0" })
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn log_lines(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn expose(&self, mode: &str, recover: &str) -> Output {
        self.run(
            &[
                "expose",
                "--uid",
                "1000",
                "--user",
                "alice",
                "--mode",
                mode,
                "--recover",
                recover,
            ],
            true,
        )
    }

    fn ours(&self, funnel: bool) {
        self.touch(
            "serve.json",
            &format!(
                "{{\"TCP\":{{\"443\":{{\"HTTPS\":true}}}},\"Web\":{{\"{HOST}:443\":{{\"Handlers\":{{\"/\":{{\"Proxy\":\"unix:/run/user/1000/soos-remote/remote.sock\"}}}}}}}},\"AllowFunnel\":{{\"{HOST}:443\":{funnel}}}}}\n"
            ),
        );
    }
}

impl Drop for Hx {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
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

fn calls(lines: &[String], needle: &str) -> usize {
    lines.iter().filter(|l| l.contains(needle)).count()
}

fn change_calls(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter(|l| {
            l.contains(" tailscale ")
                && !l.ends_with("tailscale status --json --peers=false")
                && !l.ends_with("tailscale serve status --json")
        })
        .cloned()
        .collect()
}

// ---------------------------------------------------------------------------
// Behavioral contracts
// ---------------------------------------------------------------------------

/// STX5 (spec 7.1, STX-B3, F8): detection reads the state, the node name, the login, the
/// capabilities and our handler; a tagged node has no login; an empty answer is unavailable
/// and a stopped daemon is recognized.
#[test]
fn test_stx_b3_detect_reads_identity_handler_and_tagged_node() {
    let h = Hx::new("detect");
    let out = h.run(&["detect", "--uid", "1000"], false);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = String::from_utf8_lossy(&out.stdout).to_string();
    for line in [
        "state=Running",
        &format!("host={HOST}"),
        &format!("login={LOGIN}"),
        "tagged=no",
        "caps_https=yes",
        "caps_funnel=yes",
        "handler=none",
        "funnel=off",
    ] {
        assert!(t.lines().any(|l| l == line), "{line}:\n{t}");
    }
    assert!(h
        .log_lines()
        .iter()
        .all(|l| l.ends_with("status --json --peers=false") || l.ends_with("serve status --json")));

    h.ours(true);
    let t = text(&h.run(&["detect", "--uid", "1000"], false));
    assert!(
        t.contains("handler=ours\n") && t.contains("funnel=on\n"),
        "{t}"
    );
    let t = text(&h.run(&["detect", "--uid", "1001"], false));
    assert!(
        t.contains("handler=foreign\n"),
        "another uid's socket is foreign:\n{t}"
    );

    h.touch("ts_tags", "[\"tag:server\"]");
    let t = text(&h.run(&["detect", "--uid", "1000"], false));
    assert!(
        t.contains("tagged=yes\n") && t.contains("login=\n") && !t.contains(LOGIN),
        "{t}"
    );
    fs::remove_file(h.state.join("ts_tags")).unwrap();

    h.touch("ts_no_funnel_cap", "");
    assert!(text(&h.run(&["detect", "--uid", "1000"], false)).contains("caps_funnel=no\n"));

    h.touch("ts_state", "NeedsLogin");
    let t = text(&h.run(&["detect", "--uid", "1000"], false));
    assert!(
        t.contains("state=NeedsLogin\n") && t.contains("handler=unknown\n"),
        "{t}"
    );
    assert_eq!(
        calls(&h.log_lines(), "serve status"),
        0,
        "serve status only when Running"
    );

    h.touch("ts_empty", "");
    assert!(text(&h.run(&["detect", "--uid", "1000"], false)).contains("state=unavailable\n"));
    h.touch("ts_daemon_down", "");
    assert!(text(&h.run(&["detect", "--uid", "1000"], false)).contains("state=daemon-down\n"));
    fs::remove_file(h.stubs.join("tailscale")).unwrap();
    assert!(text(&h.run(&["detect", "--uid", "1000"], false)).contains("state=absent\n"));
}

/// STX6 (spec 7.3, STX-B4): `ours` with the requested state runs no change; `none` runs
/// exactly one `funnel --bg` on the constructed socket as root; `foreign` changes nothing;
/// serve mode turns our Funnel off; a configuration that is not applied is reported.
#[test]
fn test_stx_b4_expose_changes_only_what_is_needed() {
    let h = Hx::new("expose");
    h.ours(true);
    let out = h.expose("funnel", "yes");
    assert!(
        text(&out).contains("[OK] tailscale: already exposed through Funnel"),
        "{}",
        text(&out)
    );
    assert!(
        change_calls(&h.log_lines()).is_empty(),
        "{:?}",
        h.log_lines()
    );

    let h = Hx::new("expose_none");
    let out = h.expose("funnel", "yes");
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    let changes = change_calls(&h.log_lines());
    assert_eq!(
        changes,
        vec![
            "uid=0 tailscale funnel --bg --yes unix:/run/user/1000/soos-remote/remote.sock"
                .to_string()
        ],
        "{t}"
    );
    assert!(
        t.contains("[OK] tailscale: exposed through Funnel at https://pc.tail1234.ts.net/"),
        "{t}"
    );
    assert!(
        t.contains("[OK] funnel: reachable from the Internet"),
        "{t}"
    );
    let lines = h.log_lines();
    for l in lines
        .iter()
        .filter(|l| l.contains(" curl ") || l.contains(" dig "))
    {
        assert!(l.starts_with("uid=1000 "), "probes run as the user: {l}");
    }
    let probe = lines.iter().find(|l| l.contains(" curl ")).expect("probe");
    assert!(
        probe.contains("--resolve pc.tail1234.ts.net:443:176.58.90.")
            && probe.contains("https://pc.tail1234.ts.net/"),
        "{probe}"
    );

    let h = Hx::new("expose_foreign");
    h.touch("serve.json", "{\"TCP\":{\"443\":{\"HTTPS\":true}},\"Web\":{\"pc.tail1234.ts.net:443\":{\"Handlers\":{\"/\":{\"Proxy\":\"http://127.0.0.1:8080\"}}}}}");
    let t = text(&h.expose("funnel", "yes"));
    assert!(
        t.contains("already serves something else; setup never replaces it"),
        "{t}"
    );
    assert!(change_calls(&h.log_lines()).is_empty());

    let h = Hx::new("expose_off");
    h.ours(true);
    let t = text(&h.expose("serve", "yes"));
    assert_eq!(
        change_calls(&h.log_lines()),
        vec!["uid=0 tailscale funnel --https=443 off".to_string()],
        "{t}"
    );
    assert!(
        t.contains("[OK] tailscale: exposed on the tailnet only"),
        "{t}"
    );
    assert!(
        !h.log_lines().iter().any(|l| l.contains(" curl ")),
        "no probe without Funnel"
    );

    let h = Hx::new("expose_noapply");
    h.touch("ts_no_apply", "");
    let t = text(&h.expose("serve", "yes"));
    assert!(
        t.contains("[FAIL] tailscale: configuration not applied")
            && t.contains("tailscale serve --bg unix:/run/user/1000/soos-remote/remote.sock"),
        "{t}"
    );

    let h = Hx::new("expose_down");
    h.touch("ts_state", "Stopped");
    let t = text(&h.expose("funnel", "yes"));
    assert!(
        t.contains("connection is DOWN") && change_calls(&h.log_lines()).is_empty(),
        "{t}"
    );
}

/// STX7 (spec 7.4, STX-B5): the probe classifies each curl outcome; tailnet (100.x) and
/// private answers are never probed; no public address is pending.
#[test]
fn test_stx_b5_probe_classification() {
    let probe = |h: &Hx, window: &str, expect: &str| {
        let out = h.run(
            &[
                "probe", "--host", HOST, "--expect", expect, "--window", window,
            ],
            false,
        );
        assert_eq!(code(&out), 0, "{}", text(&out));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let h = Hx::new("probe");
    for (seq, expect, want) in [
        ("0 502\n", "any", "result=answered:502"),
        ("0 200\n", "200", "result=answered:200"),
        ("0 502\n", "200", "result=answered:502"),
        ("60 000\n", "any", "result=unverified:pending"),
        ("7 000\n", "any", "result=unverified:unreachable"),
        ("28 000\n", "any", "result=unverified:unreachable"),
        ("99 000\n", "any", "result=unverified:error:99"),
        ("35 000\n", "any", "result=stuck"),
        ("56 000\n", "any", "result=stuck"),
        ("35 000\n0 502\n", "any", "result=answered:502"),
    ] {
        h.touch("curl_seq", seq);
        assert_eq!(probe(&h, "ingress", expect), want, "{seq:?}");
    }
    // The end-to-end window (30 s, 6 probes) is shorter than the stuck span (60 s).
    h.touch("curl_seq", "35 000\n");
    assert_eq!(probe(&h, "e2e", "200"), "result=unverified:tls_eof");

    h.touch("dig_a", "100.101.102.103\n10.0.0.1\n192.168.1.4\n");
    h.touch("curl_seq", "0 200\n");
    assert_eq!(probe(&h, "e2e", "200"), "result=unverified:pending");
    assert!(
        !h.log_lines().iter().any(|l| l.contains(" curl ")),
        "a private address is never probed"
    );
    for l in h.log_lines().iter().filter(|l| l.contains(" dig ")) {
        assert!(
            l.ends_with("NS ts.net")
                || (l.contains("+norecurse") && l.ends_with("pc.tail1234.ts.net A")),
            "{l}"
        );
    }
}

/// STX8 (spec 7.5, STX-B6): a stuck Funnel with consent is reconnected exactly once (down,
/// plain up), then reported reachable; stuck again ends with a failure and no second down.
#[test]
fn test_stx_b6_stuck_funnel_reconnected_once() {
    let h = Hx::new("stuck");
    h.ours(true);
    h.touch("stuck", "");
    let t = text(&h.expose("funnel", "yes"));
    let lines = h.log_lines();
    assert_eq!(calls(&lines, "uid=0 tailscale down"), 1, "{t}");
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.ends_with("uid=0 tailscale up"))
            .count(),
        1,
        "{t}"
    );
    let down = lines
        .iter()
        .position(|l| l.ends_with("tailscale down"))
        .unwrap();
    let up = lines
        .iter()
        .position(|l| l.ends_with("tailscale up"))
        .unwrap();
    assert!(down < up);
    assert!(
        t.contains("[OK] funnel: reachable after reconnecting Tailscale"),
        "{t}"
    );

    let h = Hx::new("stuck_forever");
    h.ours(true);
    h.touch("stuck", "");
    h.touch("stuck_forever", "");
    let t = text(&h.expose("funnel", "yes"));
    assert_eq!(calls(&h.log_lines(), "tailscale down"), 1, "{t}");
    assert!(t.contains("[FAIL] funnel: still not reachable"), "{t}");
}

/// STX9 (STX-B7): a failing `up` leaves the node down: loud "connection is DOWN" with the
/// command and Tailscale's own message, no retry.
#[test]
fn test_stx_b7_failed_up_reports_connection_down() {
    let h = Hx::new("upfail");
    h.ours(true);
    h.touch("stuck", "");
    h.touch("ts_up_fail", "");
    let t = text(&h.expose("funnel", "yes"));
    assert!(
        t.contains("[FAIL] tailscale: the connection is DOWN - run: sudo tailscale up"),
        "{t}"
    );
    assert!(
        t.contains("requires mentioning all non-default flags"),
        "{t}"
    );
    let lines = h.log_lines();
    assert_eq!(
        lines.iter().filter(|l| l.ends_with("tailscale up")).count(),
        1
    );
    assert_eq!(calls(&lines, "tailscale down"), 1);
}

/// STX10 (STX-B8): without consent a stuck Funnel is reported with the manual steps and no
/// down/up.
#[test]
fn test_stx_b8_no_recovery_without_consent() {
    let h = Hx::new("norecover");
    h.ours(true);
    h.touch("stuck", "");
    let t = text(&h.expose("funnel", "no"));
    assert!(
        t.contains("[FAIL] funnel: stuck") && t.contains("sudo tailscale down"),
        "{t}"
    );
    let lines = h.log_lines();
    assert_eq!(calls(&lines, "tailscale down"), 0);
    assert!(!lines.iter().any(|l| l.ends_with("tailscale up")));
}

/// STX11 (STX-B11): a hung Tailscale client is cut at the query bound; detection then reports
/// unavailable and nothing else runs.
#[test]
fn test_stx_b11_hung_tailscale_is_bounded() {
    let h = Hx::new("hang");
    h.touch("ts_hang", "");
    let start = std::time::Instant::now();
    let out = h.run(&["detect", "--uid", "1000"], false);
    let took = start.elapsed().as_secs();
    assert!(text(&out).contains("state=unavailable\n"), "{}", text(&out));
    assert!(
        (9..=30).contains(&took),
        "cut at TS_QUERY_TIMEOUT_S, took {took} s"
    );
}

/// STX12 (OD-Q1, STX-B14): the install per family: arch from its own repository; debian and
/// fedora write the pinned repository only when the copied key has the pinned fingerprint;
/// tailscaled is then enabled; a wrong fingerprint writes nothing.
#[test]
fn test_stx_b14_install_per_family() {
    let etc = |h: &Hx| h.etc.display().to_string();
    let h = Hx::new("inst_arch");
    fs::remove_file(h.stubs.join("tailscale")).unwrap();
    let out = h.run(
        &[
            "prepare",
            "--action",
            "install",
            "--family",
            "arch",
            "--sysconfdir",
            &etc(&h),
            "--sign-in",
            "no",
        ],
        true,
    );
    let t = text(&out);
    let lines = h.log_lines();
    let pkg = lines
        .iter()
        .position(|l| l == "uid=0 pacman -S --needed --noconfirm tailscale")
        .expect(&t);
    let unit = lines
        .iter()
        .position(|l| l == "uid=0 systemctl enable --now tailscaled.service")
        .expect(&t);
    assert!(pkg < unit, "{t}");
    assert!(
        !lines.iter().any(|l| l.contains(" curl ")),
        "no download as root"
    );

    let h = Hx::new("inst_deb");
    fs::remove_file(h.stubs.join("tailscale")).unwrap();
    let key = h.out.join("tailscale-repo.gpg");
    fs::write(&key, "stub-key").unwrap();
    let k = key.display().to_string();
    let out = h.run(
        &[
            "prepare",
            "--action",
            "install",
            "--family",
            "debian",
            "--sysconfdir",
            &etc(&h),
            "--sign-in",
            "no",
            "--key",
            &k,
        ],
        true,
    );
    let t = text(&out);
    let list = fs::read_to_string(h.etc.join("apt/sources.list.d/tailscale.list")).expect(&t);
    assert_eq!(
        list,
        format!(
            "deb [signed-by={}/apt/keyrings/tailscale-archive-keyring.gpg] https://pkgs.tailscale.com/stable/ubuntu noble main\n",
            etc(&h)
        )
    );
    assert_eq!(
        fs::read_to_string(h.etc.join("apt/keyrings/tailscale-archive-keyring.gpg")).unwrap(),
        "stub-key"
    );
    let lines = h.log_lines();
    let update = lines
        .iter()
        .position(|l| l == "uid=0 apt-get update")
        .expect(&t);
    let install = lines
        .iter()
        .position(|l| l == "uid=0 apt-get install -y tailscale")
        .expect(&t);
    let unit = lines
        .iter()
        .position(|l| l.ends_with("systemctl enable --now tailscaled.service"))
        .expect(&t);
    assert!(update < install && install < unit);

    let h = Hx::new("inst_bad");
    fs::remove_file(h.stubs.join("tailscale")).unwrap();
    h.touch("gpg_fpr", "0000000000000000000000000000000000000000");
    let key = h.out.join("tailscale-repo.gpg");
    fs::write(&key, "stub-key").unwrap();
    let k = key.display().to_string();
    let out = h.run(
        &[
            "prepare",
            "--action",
            "install",
            "--family",
            "debian",
            "--sysconfdir",
            &etc(&h),
            "--sign-in",
            "no",
            "--key",
            &k,
        ],
        true,
    );
    let t = text(&out);
    assert!(
        t.contains("does not match the pinned fingerprint") && t.contains("nothing was written"),
        "{t}"
    );
    assert!(!h.etc.join("apt").exists(), "nothing written");
    assert!(
        !h.log_lines()
            .iter()
            .any(|l| l.contains("apt-get") || l.contains("systemctl")),
        "{t}"
    );

    let h = Hx::new("inst_fed");
    fs::remove_file(h.stubs.join("tailscale")).unwrap();
    let key = h.out.join("tailscale-repo.gpg");
    fs::write(&key, "stub-key").unwrap();
    let k = key.display().to_string();
    let out = h.run(
        &[
            "prepare",
            "--action",
            "install",
            "--family",
            "fedora",
            "--sysconfdir",
            &etc(&h),
            "--sign-in",
            "no",
            "--key",
            &k,
        ],
        true,
    );
    let t = text(&out);
    let repo = fs::read_to_string(h.etc.join("yum.repos.d/tailscale.repo")).expect(&t);
    assert!(
        repo.contains("gpgcheck=1\n")
            && repo.contains("repo_gpgcheck=1\n")
            && repo.contains("baseurl=https://pkgs.tailscale.com/stable/fedora/$basearch\n"),
        "{repo}"
    );
    let lines = h.log_lines();
    assert!(
        lines.iter().any(|l| l.starts_with("uid=0 rpm --import ")),
        "{t}"
    );
    // Review fix (MAJOR): dnf would import whatever key the repository's `gpgkey` URL serves;
    // it is pointed at the verified copy instead, and the repository file stays verbatim.
    assert!(
        repo.contains("gpgkey=https://pkgs.tailscale.com/stable/fedora/repo.gpg\n"),
        "{repo}"
    );
    let pinned = h.etc.join("pki/rpm-gpg/RPM-GPG-KEY-tailscale");
    assert_eq!(fs::read_to_string(&pinned).expect(&t), "stub-key");
    assert_eq!(
        fs::metadata(&pinned).unwrap().permissions().mode() & 0o7777,
        0o644
    );
    let want = format!(
        "uid=0 dnf install -y --setopt=tailscale-stable.gpgkey=file://{} tailscale",
        pinned.display()
    );
    assert!(lines.contains(&want), "{want}\n{t}");
    assert!(
        !lines.iter().any(|l| l == "uid=0 dnf install -y tailscale"),
        "never a dnf install that trusts the gpgkey URL: {t}"
    );

    // Suggestion: a key file larger than KEY_MAX_BYTES is refused before anything is written.
    let h = Hx::new("inst_big");
    fs::remove_file(h.stubs.join("tailscale")).unwrap();
    let key = h.out.join("tailscale-repo.gpg");
    fs::write(&key, vec![b'k'; 65_537]).unwrap();
    let k = key.display().to_string();
    let out = h.run(
        &[
            "prepare",
            "--action",
            "install",
            "--family",
            "debian",
            "--sysconfdir",
            &etc(&h),
            "--sign-in",
            "no",
            "--key",
            &k,
        ],
        true,
    );
    let t = text(&out);
    assert!(t.contains("nothing was written"), "{t}");
    assert!(!h.etc.join("apt").exists(), "nothing written: {t}");
    assert!(
        !h.log_lines()
            .iter()
            .any(|l| l.contains("gpg") || l.contains("apt-get")),
        "the oversized key is never parsed: {t}"
    );
}

/// STX13 (OD-Q1, STX-B15): the first sign-in runs plain `up` and polls the state until
/// Running; never Running ends bounded and printed; without a terminal no `up` runs.
#[test]
fn test_stx_b15_sign_in_is_polled_and_bounded() {
    let etc = |h: &Hx| h.etc.display().to_string();
    let h = Hx::new("login");
    h.touch("ts_state", "NeedsLogin");
    let out = h.run(
        &[
            "prepare",
            "--action",
            "login",
            "--family",
            "arch",
            "--sysconfdir",
            &etc(&h),
            "--sign-in",
            "yes",
        ],
        true,
    );
    let t = text(&out);
    assert!(
        t.contains("https://login.tailscale.com/a/abc123")
            && t.contains("[OK] tailscale: connected"),
        "{t}"
    );
    assert_eq!(
        h.log_lines()
            .iter()
            .filter(|l| l.as_str() == "uid=0 tailscale up")
            .count(),
        1
    );

    let h = Hx::new("login_never");
    h.touch("ts_state", "NeedsLogin");
    h.touch("ts_login_never", "");
    let out = h.run(
        &[
            "prepare",
            "--action",
            "login",
            "--family",
            "arch",
            "--sysconfdir",
            &etc(&h),
            "--sign-in",
            "yes",
        ],
        true,
    );
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[SKIP] tailscale: not signed in within 10 minutes"),
        "{t}"
    );
    assert_eq!(
        calls(&h.log_lines(), "status --json"),
        301,
        "one read, then polled every 2 s for 600 s at most"
    );

    // Review fix: a `tailscale up` that exits with an error ends the polling at once.
    let h = Hx::new("login_fail");
    h.touch("ts_state", "NeedsLogin");
    h.touch("ts_up_fail", "");
    let out = h.run(
        &[
            "prepare",
            "--action",
            "login",
            "--family",
            "arch",
            "--sysconfdir",
            &etc(&h),
            "--sign-in",
            "yes",
        ],
        true,
    );
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(
        t.contains("[FAIL] tailscale: sign-in failed (tailscale up exit 1)"),
        "{t}"
    );
    assert!(!t.contains("not signed in within"), "{t}");
    assert!(
        calls(&h.log_lines(), "status --json") < 100,
        "stops polling once up has failed: {}",
        calls(&h.log_lines(), "status --json")
    );

    let h = Hx::new("login_notty");
    h.touch("ts_state", "NeedsLogin");
    let t = text(&h.run(
        &[
            "prepare",
            "--action",
            "login",
            "--family",
            "arch",
            "--sysconfdir",
            &etc(&h),
            "--sign-in",
            "no",
        ],
        true,
    ));
    assert!(
        t.contains("sudo tailscale up")
            && !h.log_lines().iter().any(|l| l.ends_with("tailscale up")),
        "{t}"
    );
}

/// STX14 (OD-Q1, migration M15): the repository key is downloaded as the user from the exact
/// pinned URL with the HTTPS rules, and accepted only with the pinned fingerprint.
#[test]
fn test_stx_m15_key_fetched_as_user_from_pinned_url() {
    let h = Hx::new("fetch");
    let o = h.out.display().to_string();
    let out = h.run(
        &[
            "fetch-key",
            "--id",
            "ubuntu",
            "--codename",
            "noble",
            "--out",
            &o,
        ],
        false,
    );
    let t = text(&out);
    assert_eq!(code(&out), 0, "{t}");
    assert!(t.contains(&format!("key={o}/tailscale-repo.gpg")), "{t}");
    let curl = h
        .log_lines()
        .into_iter()
        .find(|l| l.contains(" curl "))
        .expect("curl");
    assert!(
        curl.starts_with("uid=1000 curl -q ")
            && curl.ends_with(" https://pkgs.tailscale.com/stable/ubuntu/noble.noarmor.gpg"),
        "{curl}"
    );
    assert!(
        curl.contains("--proto =https --proto-redir =https")
            && curl.contains("--max-filesize 65536"),
        "{curl}"
    );

    let out = h.run(
        &[
            "fetch-key",
            "--id",
            "fedora",
            "--codename",
            "x",
            "--out",
            &o,
        ],
        false,
    );
    assert_eq!(code(&out), 0);
    assert!(h
        .log_lines()
        .iter()
        .any(|l| l.ends_with(" https://pkgs.tailscale.com/stable/fedora/repo.gpg")));

    h.touch("gpg_fpr", "1111111111111111111111111111111111111111");
    let out = h.run(
        &[
            "fetch-key",
            "--id",
            "debian",
            "--codename",
            "bookworm",
            "--out",
            &o,
        ],
        false,
    );
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert!(
        !h.out.join("tailscale-repo.gpg").exists(),
        "a key that does not match is deleted"
    );

    for (id, codename) in [("arch", "x"), ("ubuntu", "No-ble"), ("ubuntu", "../x")] {
        let out = h.run(
            &["fetch-key", "--id", id, "--codename", codename, "--out", &o],
            false,
        );
        assert_eq!(code(&out), 2, "{id} {codename}");
    }
}

/// STX15 (R1-2): every message naming `tailscale up`, `tailscale status` or the Funnel-off
/// spelling comes from `hint`, so setup.sh never contains them (SET20 unchanged).
#[test]
fn test_stx_hint_prints_the_manual_steps() {
    let h = Hx::new("hint");
    for (reason, needle) in [
        (
            "down",
            "[FAIL] tailscale: the connection is DOWN - run: sudo tailscale up",
        ),
        ("logged_out", "sudo tailscale up"),
        ("missing", "https://tailscale.com/download/linux"),
        ("funnel_off", "sudo tailscale funnel --https=443 off"),
        ("no_https", "HTTPS Certificates"),
        ("no_funnel_cap", "funnel attribute"),
        ("foreign_handler", "tailscale serve status"),
        ("stuck", "Docs/REMOTE_COMPANION.md section 2q"),
        ("unverified", "Wi-Fi and the Tailscale VPN off"),
    ] {
        let out = h.run(&["hint", reason], false);
        assert_eq!(code(&out), 0);
        assert!(text(&out).contains(needle), "{reason}: {}", text(&out));
    }
    assert_eq!(code(&h.run(&["hint", "anything"], false)), 2);
    assert!(h.log_lines().is_empty(), "hint runs nothing");
}

/// STX16: the docs, the ADR, the matrix rows and walkthrough 432 record the exposure.
#[test]
fn test_stx_docs_adr_matrix_and_walkthrough() {
    let adr = read_repo("AI/DECISIONS.md");
    assert!(adr.contains("Setup Exposes the Phone Companion Through Tailscale"));
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    for row in ["| STX1 |", "| STX16 |", "| STX24 |"] {
        assert!(matrix.contains(row), "matrix row {row}");
    }
    let walkthrough = read_repo("AI/walkthroughs/432_setup_tailscale_exposure.md");
    assert!(walkthrough.contains("setup_exposure.sh"));
    let research = read_repo("AI/research_funnel.md");
    for needle in [
        "6.b Hairpin",
        "176.58.90.145",
        "2F625B3A774B946822EDDBEEB1547A3DDAAF03C6",
    ] {
        assert!(research.contains(needle), "{needle}");
    }
    let remote = read_repo("Docs/REMOTE_COMPANION.md");
    assert!(remote.contains("## 2q. Funnel does not answer"));
    assert!(read_repo("Docs/PACKAGING_AND_PROVISIONING.md").contains("--no-tailscale"));
    assert!(read_repo("README.md").contains("--no-tailscale"));
}

/// STX25 (review fix): the probe windows, the Running waits and the sign-in wait are bounded by
/// elapsed monotonic seconds (`/proc/uptime`), so 90 s, 30 s and the about 5 minutes of a
/// recovery hold however long each curl or status call takes; a round count stays as a backstop.
#[test]
fn test_stx_windows_are_bounded_by_elapsed_time() {
    let helper = read_repo(HELPER);
    let body = |name: &str| {
        let start = helper
            .find(&format!("\n{name}() {{"))
            .unwrap_or_else(|| panic!("{name}"));
        let end = helper[start + 1..].find("\n}\n").unwrap() + start + 1;
        helper[start..end].to_string()
    };
    let now = body("now_s");
    assert!(now.contains("< /proc/uptime"), "monotonic seconds: {now}");
    for name in ["run_probe", "wait_running"] {
        let b = body(name);
        assert!(
            b.contains("start=\"$(now_s)\"") && b.contains("$(now_s) - start"),
            "{name} measures elapsed time: {b}"
        );
    }
    assert!(
        body("run_probe").contains("-ge \"${window}\""),
        "the window bounds the probe"
    );
}

//! The PIN blind relay and the unlock modes of a physical security key (GitHub #817 PR 3; ADR
//! 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes"; matrix HWK30).
//!
//! `pam_soos.so` gains exactly one key-related dependency, the pure `soos-ctap-pin`; the PIN
//! hash is only sent after a fresh `SO_PEERCRED` check of a root daemon end; the relay starts
//! only on the daemon's challenge tag; and the daemon builds the key unlock only behind a mode
//! other than `off`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

const ADR_TITLE: &str = "Physical Security Key PIN Blind Relay and Unlock Modes";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Body of `fn <name>` in `text`, up to the next top-level `\n}\n`.
fn fn_body<'a>(text: &'a str, signature: &str) -> &'a str {
    let start = text
        .find(signature)
        .unwrap_or_else(|| panic!("`{signature}` must exist"));
    let rest = &text[start..];
    &rest[..rest.find("\n}\n").expect("function end")]
}

/// Lines of a manifest's `[dependencies]` table.
fn dependency_names(manifest: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut inside = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[dependencies]";
            continue;
        }
        if inside && !line.is_empty() && !line.starts_with('#') {
            if let Some((name, _)) = line.split_once('=') {
                names.push(name.trim().to_owned());
            }
        }
    }
    names
}

/// HWK30a: `soos-ctap-pin` is pure: five RustCrypto dependencies, no I/O, randomness, clock,
/// thread, logging or unsafe.
#[test]
fn test_hwk30_ctap_pin_is_pure() {
    let manifest = read("crates/ctap-pin/Cargo.toml");
    assert_eq!(
        dependency_names(&manifest),
        ["p256", "sha2", "hmac", "aes", "zeroize"]
    );
    // Review suggestion: only the curve arithmetic, so `pam_soos.so` links no ECDSA code.
    let p256 = manifest
        .lines()
        .find(|line| line.trim_start().starts_with("p256 ="))
        .expect("p256 dependency");
    assert!(p256.contains("default-features = false"), "{p256}");
    assert!(p256.contains("features = [\"arithmetic\"]"), "{p256}");
    assert!(
        !p256.contains("ecdsa") && !p256.contains("workspace"),
        "{p256}"
    );
    let lib = read("crates/ctap-pin/src/lib.rs");
    assert!(lib.contains("#![forbid(unsafe_code)]"));
    for forbidden in [
        "std::fs",
        "std::net",
        "std::io",
        "std::time",
        "std::thread",
        "getrandom",
        "OsRng",
        "println!",
        "eprintln!",
        "tracing",
        "log::",
    ] {
        assert!(
            !lib.contains(forbidden),
            "crates/ctap-pin/src/lib.rs must not use `{forbidden}`"
        );
    }
}

/// HWK30b: the PAM module links `soos-ctap-pin` and no other key crate.
#[test]
fn test_hwk30_pam_links_only_the_pure_pin_crate() {
    let deps = dependency_names(&read("crates/pam/Cargo.toml"));
    assert!(deps.iter().any(|d| d == "soos-ctap-pin"));
    for dep in &deps {
        assert!(
            !dep.contains("hwkey") && !dep.contains("hidraw") && !dep.contains("tokio"),
            "soos-pam must not depend on {dep}"
        );
    }
}

/// HWK30c: the PIN hash goes only to a root daemon end, checked on the socket right before the
/// write (review MINOR-6 of #817), and only the test feature relaxes "root".
#[test]
fn test_hwk30_pin_hash_only_after_a_root_peer_check() {
    let ipc = read("crates/pam/src/ipc.rs");
    let send = fn_body(&ipc, "pub fn send_key_pin_hash(");
    let check = send
        .find("verify_daemon_peer(stream, expected_peer_uid)?;")
        .expect("the PIN hash send checks the daemon end");
    let write = send
        .find("write_all_before_deadline(")
        .expect("the PIN hash send writes");
    assert!(check < write, "SO_PEERCRED check before the write");
    let peer = fn_body(&ipc, "pub fn relay_peer_uid(");
    assert!(peer.contains("#[cfg(not(feature = \"test-daemon-uid\"))]"));
    assert!(peer.contains("crate::config::DAEMON_UID"));
    let relay = fn_body(&ipc, "fn run_key_relay<");
    assert!(relay.contains("send_key_pin_hash(stream, relay_peer_uid(config), &hash, deadline)?;"));
    assert_eq!(
        relay.matches("write_all_before_deadline(").count(),
        1,
        "only the param"
    );
    // Review MAJOR-2: no PIN prompt without the stack's `key_pin` opt-in, checked before it.
    let opt_in = relay
        .find("if !config.key_pin {")
        .expect("the relay checks the key_pin opt-in");
    let prompt = relay
        .find("conversation.key_pin()")
        .expect("the PIN prompt");
    assert!(opt_in < prompt, "opt-in checked before the PIN prompt");
    let config = read("crates/pam/src/config.rs");
    assert!(
        config.contains("            key_pin: false,"),
        "off by default"
    );
    let exchange = fn_body(&ipc, "pub fn authenticate_before_with_conversation<");
    assert!(
        exchange.contains("if full_buf.last() == Some(&MESSAGE_TAG_KEY_PIN_CHALLENGE) {"),
        "the relay starts only on the daemon's challenge tag"
    );
}

/// HWK30d: the PIN prompt goes through the PAM conversation with echo off, and the module never
/// logs or shows the PIN.
#[test]
fn test_hwk30_pin_prompt_is_echo_off_and_never_logged() {
    let lib = read("crates/pam/src/lib.rs");
    let pin = fn_body(&lib, "    fn key_pin(&mut self, prompt: &str)");
    assert!(pin.contains("PAM_PROMPT_ECHO_OFF"));
    assert!(!pin.contains("PAM_PROMPT_ECHO_ON"));
    for file in ["crates/pam/src/lib.rs", "crates/pam/src/ipc.rs"] {
        let text = read(file);
        for line in text.lines().filter(|l| l.contains("syslog::log")) {
            assert!(
                !line.contains("pin") && !line.contains("token"),
                "{file}: `{line}` must not log the PIN path"
            );
        }
    }
}

/// HWK30e: ADR, docs and matrix rows.
#[test]
fn test_hwk30_adr_docs_and_matrix() {
    assert!(read("AI/DECISIONS.md").contains(ADR_TITLE));
    let doc = read("Docs/CTAP_PIN_CRATE.md");
    for needle in [
        "soos-ctap-pin",
        "#![forbid(unsafe_code)]",
        "relay_pin_hash",
        ADR_TITLE,
    ] {
        assert!(
            doc.contains(needle),
            "Docs/CTAP_PIN_CRATE.md must mention `{needle}`"
        );
    }
    assert!(read("Docs/README.md").contains("(CTAP_PIN_CRATE.md)"));
    let ipc = read("Docs/IPC_PROTOCOL.md");
    for needle in [
        "KeyPinChallenge",
        "KeyPinHash",
        "KeyPinToken",
        "KeyPinParam",
        "0xB0",
    ] {
        assert!(
            ipc.contains(needle),
            "Docs/IPC_PROTOCOL.md must document `{needle}`"
        );
    }
    let daemon = read("Docs/DAEMON.md");
    assert!(daemon.contains("key_and_face") && daemon.contains("fallback"));
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in [
        "HWK23", "HWK24", "HWK25", "HWK26", "HWK27", "HWK28", "HWK29", "HWK30", "HWK31", "HWK32",
        "HWK33", "HWK34", "HWK35", "HWK36", "HWK46", "HWK47", "HWK48", "HWK49",
    ] {
        assert!(matrix.contains(&format!("| {row} ")), "matrix row {row}");
    }
}

/// HWK30f (review MAJOR-1 and MAJOR-2 b): every key mode passes the key path's gates (step 7a,
/// before `key_only` leaves at 7b and before the face pipeline), the gates include the shadow
/// password lock, the attempt reservation and the presentation-attack back-off, and the daemon
/// reads the key's PIN retries before it sends the challenge.
#[test]
fn test_hwk30_key_path_gates_and_retry_floor() {
    let dispatcher = read("crates/daemon/src/dispatcher.rs");
    let gates = fn_body(&dispatcher, "    async fn key_path_gates(");
    let lock = gates.find("check_password_lock(").expect("password lock");
    let reserve = gates.find("record_attempt(").expect("attempt reservation");
    let backoff = gates.find("self.face_backoff.check(").expect("back-off");
    assert!(lock < reserve && reserve < backoff);
    let step_7a = dispatcher
        .find("match self.key_path_gates(&req, now_ns).await {")
        .expect("step 7a");
    let step_7b = dispatcher
        .find("// Step 7b (GitHub #817, `[hwkey] mode = key_only`)")
        .expect("step 7b");
    let step_8 = dispatcher
        .find("// Step 8: Full pipeline processing")
        .expect("step 8");
    assert!(step_7a < step_7b && step_7b < step_8);
    assert!(
        dispatcher.contains("if !attempt_reserved {"),
        "one attempt per request"
    );
    let unlock = read("crates/daemon/src/hwkey_unlock.rs");
    let retries = unlock
        .find("key.read_pin_retries(deadline)? < KEY_MIN_PIN_RETRIES")
        .expect("retry floor");
    let challenge = unlock
        .find("let challenge = KeyPinChallenge {")
        .expect("challenge");
    assert!(retries < challenge, "retries read before the PIN is asked");
}

/// HWK49 (GitHub #928): the production opener, which needs a real hidraw node to run, picks the
/// key with the tested selection loop; that loop accepts only a verified presence challenge;
/// and the daemon asks the key nothing about the PIN before it was picked.
#[test]
fn test_hwk49_the_key_is_verified_before_any_pin_exchange() {
    let relay = read("crates/hwkey-adapter/src/relay.rs");
    let opener = fn_body(&relay, "impl RelayOpener for HidrawRelayOpener {");
    assert_eq!(opener.matches("first_holding(").count(), 1);
    assert!(!opener.contains("get_assertion("));
    assert!(fn_body(&relay, "pub fn first_holding<").contains("holds_credential(&mut key,"));
    let probe = fn_body(&relay, "pub fn holds_credential(");
    assert!(probe.contains("Purpose::Presence"));
    assert!(probe.contains("verify_presence(store, &challenge, &answer.response())"));

    let unlock = read("crates/daemon/src/hwkey_unlock.rs");
    let run = &unlock[unlock.find("    pub async fn run(").expect("run")..];
    let open = run.find("opener.open_holding(").expect("key selection");
    for call in [
        "key.relay_info(",
        "key.read_pin_retries(",
        "key.key_agreement(",
        "key.relay_pin_token(",
    ] {
        assert!(
            open < run.find(call).expect(call),
            "`{call}` before the proof"
        );
    }
    let docs = read("Docs/HWKEY_ADAPTER_CRATE.md");
    assert!(docs.contains("inline"), "the remaining limit is documented");
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|line| line.starts_with("* **[2026-12-26] Verified Key Before the PIN Relay"))
        .expect("the ADR");
    assert!(adr.contains("a device that can forward the probe to the genuine key"));
}

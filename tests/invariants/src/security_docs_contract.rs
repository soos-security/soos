//! Security documentation contract (GitHub #483 = batch 6 of the 2026-11-10 security review,
//! tracking issue #477; spec `AI/architect_spec_security_docs.md`; matrix SDC1–SDC11).
//!
//! The documents an owner or an administrator acts on must not promise a protection that the
//! code does not give, nor hand out a command that silently weakens the host:
//!
//! - SDC1 (#636 XDOC-01): the remote-unlock revocation is an ordered procedure whose first step
//!   (passkey removal) always works; removing the phone from the tailnet and editing
//!   `allowed_logins` are never offered as a Funnel revocation; an incident section exists;
//! - SDC2 (#541 G304-01): the manual GDM recipe names the authselect second-factor rules;
//! - SDC3 (#542 G304-02): no activation or rescue command drops the enabled authselect features
//!   or the hand-added Debian lines;
//! - SDC4 (#618 SECR-04): `SECURITY.md` names a private reporting channel;
//! - SDC5 (#639 XDOC-04): the polkit statements carry the version and socket condition;
//! - SDC6 (#543 G304-03): the wlroots presence recipe keeps the idle and suspend locks and its
//!   `unlock` hook never signals the wrapper itself;
//! - SDC7 (#544 G304-04): the physical procedure never leaves `HandleLidSwitch=ignore` behind;
//! - SDC8 (#545, #578, #580): no generic PAM example ends the stack on `pam_unix.so`;
//! - SDC9 (#594 RCAMB-03): the camera-view section says what `scripts/setup.sh` turns on;
//! - SDC10 (#638 XDOC-03): the threat model covers the Internet-reachable companion.
//!
//! std only.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

const README: &str = "README.md";
const SECURITY: &str = "SECURITY.md";
const REMOTE_DOC: &str = "Docs/REMOTE_COMPANION.md";
const DEPLOY_DOC: &str = "Docs/DISTRIBUTION_DEPLOYMENT.md";
const PACKAGING_DOC: &str = "Docs/PACKAGING_AND_PROVISIONING.md";
const PAM_DOC: &str = "Docs/PAM_MODULE.md";
const NETWORK_LOCK_DOC: &str = "Docs/NETWORK_LOCK.md";
const ARCHITECTURE: &str = "AI/ARCHITECTURE.md";
const DECISIONS: &str = "AI/DECISIONS.md";
const SCREENSAVER: &str = "tests/physical/screensaver_test.md";
const INSTALL_SH: &str = "scripts/install.sh";
const RPM_SPEC: &str = "packaging/rpm/soos.spec";

/// The activation command that drops every authselect feature it does not name.
const FIXED_ACTIVATION: &str = "authselect select custom/soos with-faillock --force";
/// Lines around a `FIXED_ACTIVATION` that must hold the carry-over instruction.
const CARRY_OVER_WINDOW: usize = 6;
/// The authselect hardening features a fixed-feature `select` silently drops.
const HARDENING_FEATURES: [&str; 3] = ["without-nullok", "with-pamaccess", "with-pam-u2f-2fa"];

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    let path = workspace_root().join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("Cannot read {}: {e}", path.display()))
}

/// The Markdown files of a repository directory, sorted, as repository-relative paths.
fn markdown_in(dir: &str) -> Vec<String> {
    let mut files: Vec<String> = fs::read_dir(workspace_root().join(dir))
        .unwrap_or_else(|e| panic!("read_dir {dir}: {e}"))
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".md"))
        .map(|name| format!("{dir}/{name}"))
        .collect();
    files.sort();
    files
}

/// The documents an operator follows: README, `Docs/`, the architecture and the physical
/// procedures.
fn operator_documents() -> Vec<String> {
    let mut files = vec![README.to_string(), ARCHITECTURE.to_string()];
    files.extend(markdown_in("Docs"));
    files.extend(markdown_in("tests/physical"));
    files
}

/// The text from the first `start` to the first `end` after it (or the end of the text).
fn section<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text
        .find(start)
        .unwrap_or_else(|| panic!("missing section start `{start}`"));
    let rest = &text[from..];
    let to = rest[start.len()..]
        .find(end)
        .map_or(rest.len(), |i| i + start.len());
    &rest[..to]
}

/// Whitespace collapsed to single spaces.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Sentence-like units of collapsed text: split on ". " and ";".
fn units(text: &str) -> Vec<String> {
    collapse(text)
        .split(". ")
        .flat_map(|s| s.split(';'))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Line numbers (0-based) of the lines holding `needle`, whose `window` lines on either side
/// do not contain any of `context`.
fn lines_without_context(text: &str, needle: &str, context: &[&str], window: usize) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let mut bad = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if !line.contains(needle) {
            continue;
        }
        let lo = i.saturating_sub(window);
        let hi = (i + window + 1).min(lines.len());
        let around = lines[lo..hi].join("\n");
        if !context.iter().any(|c| around.contains(c)) {
            bad.push(i);
        }
    }
    bad
}

/// The README section whose level-2 heading starts with `title`.
fn readme_section<'a>(readme: &'a str, title: &str) -> &'a str {
    section(readme, &format!("\n## {title}"), "\n## ")
}

/// The ADR register line of the entry whose title starts with `title` (`* **[date] title`).
fn adr_line<'a>(decisions: &'a str, title: &str) -> &'a str {
    let marker = format!("] {title}");
    decisions
        .lines()
        .find(|l| l.starts_with("* **[") && l.contains(&marker))
        .unwrap_or_else(|| panic!("{DECISIONS} must hold the ADR `{title}`"))
}

// ---------------------------------------------------------------------------------------
// SDC1 — remote unlock revocation and incident response (#636 XDOC-01)
// ---------------------------------------------------------------------------------------

/// SDC1: the §2a revocation is ordered (passkey removal before the configuration switches),
/// never offers the tailnet or `allowed_logins` as a Funnel revocation, states that removing
/// the phone from the tailnet does not affect Funnel, and an incident section exists and is
/// linked from the README security section.
#[test]
fn test_sdc1_revocation_procedure_and_incident_section() {
    let doc = read(REMOTE_DOC);
    let s2a = section(&doc, "## 2a.", "\n## ");
    assert!(
        !s2a.contains("or remove the device from the tailnet"),
        "{REMOTE_DOC} §2a must not offer tailnet removal as an alternative revocation"
    );
    for unit in units(s2a) {
        let lower = unit.to_ascii_lowercase();
        if lower.contains("revok") && lower.contains("allowed_logins") {
            assert!(
                lower.contains("not"),
                "{REMOTE_DOC} §2a must not present `allowed_logins` as a revocation: {unit}"
            );
        }
    }
    let procedure = section(s2a, "**Revoking remote unlock", "\n\n## ");
    let remove = procedure
        .find("soos-remote passkeys remove")
        .expect("the revocation procedure names `soos-remote passkeys remove`");
    let switch = procedure
        .find("allow_unlock = false")
        .expect("the revocation procedure names `allow_unlock = false`");
    assert!(
        remove < switch,
        "{REMOTE_DOC} §2a: passkey removal (always effective) must come first"
    );
    assert!(
        procedure.contains("allow_funnel = false"),
        "{REMOTE_DOC} §2a: the procedure closes the Internet path with `allow_funnel = false`"
    );
    assert!(
        units(procedure).iter().any(|u| u.contains("from the tailnet")
            && u.contains("does not")
            && u.contains("Funnel")),
        "{REMOTE_DOC} §2a must state that removing the phone from the tailnet does not affect Funnel"
    );

    let incident = section(&doc, "## 2l. Revocation and incident response", "\n## ");
    for needle in [
        "### Lost or stolen phone",
        "### Compromised passkey account",
        "### Lost or stolen PC",
        "soos-remote passkeys remove",
        "soos-remote push remove",
        "systemctl --user disable --now soos-remote",
        "/etc/soos/disabled",
        "tailscale funnel --https=443 off",
        "`funnel` attribute",
        "master.key",
    ] {
        assert!(
            incident.contains(needle),
            "{REMOTE_DOC} §2l must cover `{needle}`"
        );
    }
    assert!(
        units(incident)
            .iter()
            .any(|u| u.contains("/etc/soos/disabled")
                && u.contains("does not")
                && u.contains("soos-remote")),
        "{REMOTE_DOC} §2l must say that the kill switch does not stop soos-remote"
    );

    let readme = read(README);
    let security = readme_section(&readme, "Security");
    assert!(
        security.contains("Docs/REMOTE_COMPANION.md) §2l") && security.contains("incident"),
        "the README security section must link the incident procedure (§2l)"
    );
}

// ---------------------------------------------------------------------------------------
// SDC2 — manual GDM recipe and second factors (#541 G304-01)
// ---------------------------------------------------------------------------------------

/// SDC2: the manual recipe (item 6) and the hand-written rule (item 3) say that every
/// `required`/`requisite` auth rule before the first credential module is copied, name the
/// authselect `pam_u2f.so` and `pam_deny.so` rules, and send the administrator to
/// `authselect current` first.
#[test]
fn test_sdc2_manual_gdm_recipe_names_second_factor_rules() {
    let doc = read(DEPLOY_DOC);
    let recipe = section(&doc, "Manual recipe for these stacks", "\n---");
    for needle in [
        "pam_u2f.so",
        "with-pam-u2f-2fa",
        "pam_deny.so",
        "with-smartcard-required",
        "authselect current",
        "not a complete list",
    ] {
        assert!(
            recipe.contains(needle),
            "{DEPLOY_DOC} §2.1 item 6 manual recipe must name `{needle}`"
        );
    }
    let hand_rule = section(&doc, "**Resolving a refusal.**", "4. The account phase");
    assert!(
        collapse(hand_rule).contains("every `required`/`requisite` auth rule"),
        "{DEPLOY_DOC} §2.1 item 3 must copy every `required`/`requisite` auth rule, not only the listed gates"
    );
    assert!(
        !doc.contains("with-mfa"),
        "{DEPLOY_DOC} must not name `with-mfa` (not a rule of the sssd password-auth)"
    );
}

// ---------------------------------------------------------------------------------------
// SDC3 — activation and rescue commands keep the host's features (#542 G304-02)
// ---------------------------------------------------------------------------------------

/// SDC3: no operator document selects `sssd` or a bare `local` profile with `--force`, no
/// operator document regenerates the Debian stacks with `pam-auth-update --force`, every
/// fixed-feature activation command sits next to a carry-over instruction, the README and
/// §4.3 name the hardening features at stake, the rescue uses the recorded profile, and the
/// installer hint and the RPM comment carry the features over.
#[test]
fn test_sdc3_authselect_and_pam_auth_update_commands_keep_features() {
    for rel in operator_documents() {
        let text = read(&rel);
        for forbidden in ["authselect select sssd", "authselect select local --force"] {
            assert!(
                !text.contains(forbidden),
                "{rel}: `{forbidden}` drops the enabled authselect features; use the recorded profile"
            );
        }
        // The Docker matrix page describes a disposable test container, not a host procedure.
        if rel != "Docs/PAM_DOCKER_TEST_MATRIX.md" {
            for forbidden in [
                "pam-auth-update --force",
                "pam-auth-update --package --force",
            ] {
                assert!(
                    !text.contains(forbidden),
                    "{rel}: `{forbidden}` regenerates common-* and drops hand-added lines"
                );
            }
        }
        let bad = lines_without_context(
            &text,
            FIXED_ACTIVATION,
            &["authselect current", "authselect.previous"],
            CARRY_OVER_WINDOW,
        );
        assert!(
            bad.is_empty(),
            "{rel}: `{FIXED_ACTIVATION}` on line(s) {:?} without the feature carry-over next to it",
            bad.iter().map(|i| i + 1).collect::<Vec<_>>()
        );
    }

    let readme = read(README);
    let activate = section(&readme, "### 4. Activate PAM", "\n### ");
    let deploy = read(DEPLOY_DOC);
    let s43 = section(&deploy, "### 4.3", "\n### ");
    for feature in HARDENING_FEATURES {
        assert!(
            activate.contains(feature),
            "README activation must name `{feature}` among the features to carry over"
        );
        assert!(
            s43.contains(feature),
            "{DEPLOY_DOC} §4.3 must name `{feature}` among the features to carry over"
        );
    }
    let s44 = section(&deploy, "### 4.4", "\n## ");
    assert!(
        s44.contains("authselect select $(cat /etc/soos/authselect.previous) --force"),
        "{DEPLOY_DOC} §4.4 manual rollback restores the recorded profile"
    );
    let screensaver = read(SCREENSAVER);
    let s6 = section(&screensaver, "## 6.", "\n## ");
    assert!(
        s6.contains("authselect.previous"),
        "{SCREENSAVER} §6 restores the recorded authselect profile"
    );
    let s32 = section(&deploy, "### 3.2", "\n### ");
    assert!(
        s32.contains("hand-added"),
        "{DEPLOY_DOC} §3.2 must warn that the interactive override drops hand-added lines"
    );

    let install = read(INSTALL_SH);
    let hint = install
        .lines()
        .find(|l| l.contains("Activate with:"))
        .expect("install.sh prints an activation hint");
    assert!(
        hint.contains("authselect current") && !hint.contains(FIXED_ACTIVATION),
        "install.sh activation hint must carry the current features over: {hint}"
    );
    let spec = read(RPM_SPEC);
    let bad = lines_without_context(
        &spec,
        FIXED_ACTIVATION,
        &["authselect current", "authselect.previous"],
        CARRY_OVER_WINDOW,
    );
    assert!(
        bad.is_empty(),
        "{RPM_SPEC}: the activation comment must carry the current features over"
    );
}

// ---------------------------------------------------------------------------------------
// SDC4 — security policy (#618 SECR-04)
// ---------------------------------------------------------------------------------------

/// SDC4: `SECURITY.md` exists at the root with a private reporting channel and the supported
/// versions; the README links it; an ADR records it.
#[test]
fn test_sdc4_security_policy_names_a_private_channel() {
    assert!(
        workspace_root().join(SECURITY).is_file(),
        "{SECURITY} must exist at the repository root"
    );
    let policy = read(SECURITY);
    for needle in [
        "security/advisories/new",
        "public issue",
        "## Supported versions",
        "## Reporting a vulnerability",
        "## Disclosure",
    ] {
        assert!(
            policy.contains(needle),
            "{SECURITY} must contain `{needle}`"
        );
    }
    let readme = read(README);
    let contributing = readme_section(&readme, "Contributing and security");
    assert!(
        contributing.contains("(SECURITY.md)"),
        "the README contributing section must link SECURITY.md"
    );
    assert!(
        !contributing.contains("no separate `SECURITY.md`"),
        "the README must no longer say there is no SECURITY.md"
    );
    let decisions = read(DECISIONS);
    assert!(
        adr_line(&decisions, "Security Documentation Corrections").contains("SECURITY.md"),
        "the 2026-11-20 ADR records SECURITY.md"
    );
}

// ---------------------------------------------------------------------------------------
// SDC5 — polkit and the face (#639 XDOC-04)
// ---------------------------------------------------------------------------------------

/// SDC5: the network-lock and PAM pages no longer promise that polkit always asks for the
/// password; they name polkit 127, the socket unit and the setuid helper; the two ADR
/// statements carry the amendment note.
#[test]
fn test_sdc5_polkit_statements_are_conditional() {
    for rel in [NETWORK_LOCK_DOC, PAM_DOC] {
        let text = read(rel);
        for stale in [
            "polkit ≥ 126",
            "always ask for the password",
            "always prompts for the administrator password",
            "always fall back to the password",
        ] {
            assert!(
                !text.contains(stale),
                "{rel} must not state `{stale}` unconditionally"
            );
        }
        for needle in ["polkit 127", "polkit-agent-helper.socket", "setuid"] {
            assert!(text.contains(needle), "{rel} must name `{needle}`");
        }
    }
    let decisions = read(DECISIONS);
    for title in [
        "Opt-In polkit Wi-Fi Lock",
        "Session Policy Hardening Follow-ups",
    ] {
        assert!(
            adr_line(&decisions, title).contains("Amended by ADR 2026-11-20"),
            "ADR `{title}` must carry the 2026-11-20 amendment note on its polkit statement"
        );
    }
}

// ---------------------------------------------------------------------------------------
// SDC6 — wlroots presence recipe (#543 G304-03, chain CH-LOCAL-05)
// ---------------------------------------------------------------------------------------

/// SDC6: the presence recipe keeps the idle and suspend locks (`swayidle -w`,
/// `before-sleep 'swaylock -f'`, `timeout`), the wrapper clears the hint through a `trap`, and
/// no `unlock` hook signals a process whose name merely contains the locker's name.
#[test]
fn test_sdc6_presence_recipe_keeps_idle_and_suspend_locks() {
    let deploy = read(DEPLOY_DOC);
    let s55 = section(&deploy, "### 5.5", "\n## ");
    for needle in [
        "swayidle -w",
        "before-sleep 'swaylock -f'",
        "timeout ",
        "pkill -x -USR1 swaylock",
        "trap ",
    ] {
        assert!(
            s55.contains(needle),
            "{DEPLOY_DOC} §5.5 must contain `{needle}`"
        );
    }
    let remote = read(REMOTE_DOC);
    let s3 = section(&remote, "## 3. Requirements on the desktop", "\n## ");
    for needle in ["before-sleep 'swaylock -f'", "pkill -x -USR1 swaylock"] {
        assert!(
            s3.contains(needle),
            "{REMOTE_DOC} §3 must contain `{needle}`"
        );
    }
    for rel in operator_documents() {
        let text = read(&rel);
        assert!(
            !text.contains("pkill -USR1"),
            "{rel}: `pkill -USR1 <name>` also signals the presence wrapper; use `pkill -x -USR1`"
        );
    }
}

// ---------------------------------------------------------------------------------------
// SDC7 — lid switch in the physical procedure (#544 G304-04)
// ---------------------------------------------------------------------------------------

/// SDC7: no physical procedure asks for `HandleLidSwitch=ignore`; Test Case 6 relies on the
/// docked default (`HandleLidSwitchDocked`) and tells the tester not to change the lid switch.
#[test]
fn test_sdc7_physical_procedure_keeps_the_lid_switch() {
    for rel in markdown_in("tests/physical") {
        assert!(
            !read(&rel).contains("HandleLidSwitch=ignore"),
            "{rel} must not ask for `HandleLidSwitch=ignore`"
        );
    }
    let doc = read(SCREENSAVER);
    let case6 = section(&doc, "**Test Case 6", "\n7. ");
    for needle in ["HandleLidSwitchDocked", "do not change `HandleLidSwitch`"] {
        assert!(
            case6.contains(needle),
            "{SCREENSAVER} Test Case 6 must contain `{needle}`"
        );
    }
}

// ---------------------------------------------------------------------------------------
// SDC8 — generic PAM examples (#545 G304-05, #578 PSTK-05, #580 PSTKB-02)
// ---------------------------------------------------------------------------------------

/// SDC8: no operator document shows an `auth` rule that ends the stack on `pam_unix.so`; the
/// four generic summaries point to the per-distribution stacks and name the failure accounting;
/// the "universal ... enforce" claim and the Debian faillock claim are gone.
#[test]
fn test_sdc8_generic_pam_examples_keep_the_password_rule_unchanged() {
    for rel in operator_documents() {
        for line in read(&rel).lines() {
            let trimmed = line.trim_start();
            assert!(
                !(trimmed.starts_with("auth")
                    && trimmed.contains("pam_unix.so")
                    && trimmed.contains("success=done")),
                "{rel}: a `success=done` pam_unix.so rule skips authsucc, pam_env and later factors: {line}"
            );
        }
    }
    let architecture = read(ARCHITECTURE);
    let pam_doc = read(PAM_DOC);
    let packaging = read(PACKAGING_DOC);
    let screensaver = read(SCREENSAVER);
    for (rel, summary) in [
        (
            ARCHITECTURE,
            section(&architecture, "### Universal PAM Stack Ordering", "\n### "),
        ),
        (
            PAM_DOC,
            section(&pam_doc, "## 5. PAM Stack Configuration Example", "\n---"),
        ),
        (
            PACKAGING_DOC,
            section(&packaging, "## 4. Universal PAM Stack Ordering", "\n### "),
        ),
        (SCREENSAVER, section(&screensaver, "## 2.", "\n---")),
    ] {
        for needle in ["DISTRIBUTION_DEPLOYMENT.md", "pam_faillock.so authfail"] {
            assert!(
                summary.contains(needle),
                "{rel}: the generic PAM summary must name `{needle}`"
            );
        }
    }
    assert!(
        !packaging.contains("enforce the following universal"),
        "{PACKAGING_DOC} §4 must not claim every configuration enforces the summary"
    );
    assert!(
        !architecture.contains("preserves `pam_unix` and `pam_faillock`"),
        "{ARCHITECTURE} §5: the stock Debian/Ubuntu common-auth has no pam_faillock"
    );
}

// ---------------------------------------------------------------------------------------
// SDC9 — camera view setup wording (#594 RCAMB-03)
// ---------------------------------------------------------------------------------------

/// SDC9: §2f says that `scripts/setup.sh` turns both sides on (and how to opt out), and the
/// owner steps are labelled as the manual setup.
#[test]
fn test_sdc9_camera_view_section_names_the_setup_behaviour() {
    let doc = read(REMOTE_DOC);
    for stale in [
        "installer never change `daemon.toml`",
        "off by default on both sides",
    ] {
        assert!(
            !doc.contains(stale),
            "{REMOTE_DOC} must not say `{stale}`: scripts/setup.sh creates the [preview] section"
        );
    }
    let s2f = section(&doc, "## 2f.", "\n## ");
    for needle in ["--camera-view off", "**Manual setup**"] {
        assert!(
            s2f.contains(needle),
            "{REMOTE_DOC} §2f must contain `{needle}`"
        );
    }
}

// ---------------------------------------------------------------------------------------
// SDC10 — threat model of the Internet-reachable companion (#638 XDOC-03)
// ---------------------------------------------------------------------------------------

/// SDC10: ARCHITECTURE §2 names the remote actors and assets and points to RC-1..RC-5 and the
/// companion residuals; §13 no longer says the default deployment is tailnet-only; the README
/// no longer calls the password the root of trust and names the weakest enabled path.
#[test]
fn test_sdc10_threat_model_covers_the_remote_companion() {
    let architecture = read(ARCHITECTURE);
    let s2 = section(&architecture, "## 2. Threat Model", "\n## 3.");
    for needle in [
        "Remote unlock",
        "Funnel",
        "stolen",
        "synced passkey",
        "tailscaled",
        "RC-1",
        "Docs/REMOTE_COMPANION.md",
        "same-UID malware",
    ] {
        assert!(
            s2.contains(needle),
            "{ARCHITECTURE} §2 must name `{needle}`"
        );
    }
    assert!(
        !s2.contains("out of scope for Phase 1"),
        "{ARCHITECTURE} §2 must not frame the model as local-only Phase 1"
    );
    assert!(
        !collapse(&architecture).contains("the default deployment stays tailnet-only"),
        "{ARCHITECTURE} §13 must not say the default deployment stays tailnet-only"
    );
    let readme = read(README);
    let security = collapse(readme_section(&readme, "Security"));
    assert!(
        !security.contains("The password remains the root of trust"),
        "the README must not call the password the root of trust"
    );
    assert!(
        security.contains("weakest"),
        "the README security section must say the weakest enabled path sets the level"
    );
}

// ---------------------------------------------------------------------------------------
// SDC11 — helpers
// ---------------------------------------------------------------------------------------

/// SDC11: the section, unit and window helpers on synthetic input.
#[test]
fn test_sdc_helpers() {
    let text = "# T\n## 2a. A\none. two\n## 2b. B\nthree\n";
    assert_eq!(section(text, "## 2a.", "\n## "), "## 2a. A\none. two");
    assert_eq!(section(text, "## 2b.", "\n## "), "## 2b. B\nthree\n");
    assert_eq!(units("a.  b. c; d"), ["a", "b", "c", "d"]);
    let lines = "x\nauthselect current --raw\ny\nsudo authselect select custom/soos with-faillock --force\n";
    assert!(lines_without_context(lines, FIXED_ACTIVATION, &["authselect current"], 2).is_empty());
    let far = "authselect current --raw\na\nb\nc\nd\nsudo authselect select custom/soos with-faillock --force\n";
    assert_eq!(
        lines_without_context(far, FIXED_ACTIVATION, &["authselect current"], 2),
        vec![5]
    );
    let adrs = "* **[2026-01-01] Old Title:** x *(Amended by ADR 2026-01-02 \"New Title\")*\n\
                * **[2026-01-02] New Title:** y\n";
    assert!(adr_line(adrs, "New Title").ends_with(" y"));
    assert!(adr_line(adrs, "Old Title").contains("Amended"));
    let readme = "intro\n## Security model\nbody\n## Comparison\nrest\n";
    assert_eq!(
        readme_section(readme, "Security"),
        "\n## Security model\nbody"
    );
}

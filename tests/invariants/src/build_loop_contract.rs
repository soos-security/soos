//! Fast build and test loop and crate granularity (GitHub #670, #671; spec
//! AI/architect_spec_agent_build_guide.md; rows BL1-BL6).
//!
//! Agents build this workspace many times per task. These checks keep the documented loop
//! (per-crate commands while iterating, the full gate once before the commit, one heavy build at
//! a time, no short timeout around a build) and the crate-granularity rule from drifting out of
//! the documents every agent reads first.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use crate::remote_companion_contract::read;

/// The body of the `## <title>` section of `doc` (up to the next `## ` heading).
fn section<'a>(doc: &'a str, title: &str) -> &'a str {
    let heading = format!("## {title}");
    let start = doc
        .find(&heading)
        .unwrap_or_else(|| panic!("missing section '{heading}'"));
    let body = &doc[start + heading.len()..];
    let end = body.find("\n## ").unwrap_or(body.len());
    &body[..end]
}

/// `text` with every run of whitespace collapsed to one space, so re-wrapping a paragraph never
/// changes the outcome.
fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn assert_mentions(text: &str, needles: &[&str], what: &str) {
    let text = squash(text);
    for needle in needles {
        assert!(
            text.contains(&squash(needle)),
            "{what} must mention `{needle}`"
        );
    }
}

#[test]
fn test_bl1_claude_md_imports_agents_md() {
    let claude = read("CLAUDE.md");
    let first = claude
        .lines()
        .find(|l| !l.trim().is_empty())
        .expect("CLAUDE.md must not be empty");
    assert_eq!(
        first.trim(),
        "@AGENTS.md",
        "CLAUDE.md must import AGENTS.md on its first line so AGENTS.md stays the single source \
         of truth (GitHub #670)"
    );
}

#[test]
fn test_bl2_agents_md_has_the_mandatory_fast_build_and_test_loop() {
    let agents = read("AGENTS.md");
    let loop_rules = section(&agents, "Fast Build and Test Loop (MANDATORY)");
    assert_mentions(
        loop_rules,
        &[
            "cargo check --locked -p",
            "cargo test --locked -p",
            "cargo clippy --locked --workspace --all-targets --all-features -- -D warnings",
            "cargo test --locked --workspace --all-targets --all-features",
            "cargo deny --locked check",
            "one heavy build at a time",
            "short `timeout`",
            "RUSTC_WRAPPER",
            "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER",
            "never in `~/.cargo/config.toml`",
        ],
        "AGENTS.md 'Fast Build and Test Loop (MANDATORY)'",
    );
}

#[test]
fn test_bl3_agents_md_has_the_crate_granularity_rule() {
    let agents = read("AGENTS.md");
    let rule = section(&agents, "Crate Granularity (MANDATORY)");
    assert_mentions(
        rule,
        &[
            "its own crate",
            "20,000 lines",
            "test_business_crates_forbid_unsafe_code",
            "Docs/<NAME>_CRATE.md",
            "`gui`",
            "`admin-cli`",
            "cargo build --timings",
        ],
        "AGENTS.md 'Crate Granularity (MANDATORY)'",
    );
}

#[test]
fn test_bl4_developer_guide_and_shared_facts_document_the_loop() {
    let guide = read("Docs/DEVELOPMENT_WORKFLOW.md");
    let loop_doc = section(&guide, "11. Fast Build and Test Loop");
    assert_mentions(
        loop_doc,
        &[
            "cargo check --locked -p",
            "cargo test --locked -p",
            "CARGO_TARGET_DIR",
            "--timings",
            "never in `~/.cargo/config.toml`",
        ],
        "Docs/DEVELOPMENT_WORKFLOW.md section 11",
    );
    let facts = read(".agents/skills/dev-workflow/references/project-facts.md");
    assert_mentions(
        &facts,
        &["cargo check --locked -p", "cargo test --locked -p"],
        "project-facts.md",
    );
}

#[test]
fn test_bl5_architect_checklist_applies_crate_granularity() {
    let architect = read(".agents/skills/architect-agent/SKILL.md");
    let start = architect
        .find("8. **Crate granularity**")
        .expect("architect checklist item 8 must be the crate-granularity rule");
    let end = architect[start..]
        .find("\n9. ")
        .map_or(architect.len(), |i| start + i);
    assert_mentions(
        &architect[start..end],
        &[
            "Crate granularity",
            "20,000 lines",
            "\"util\" crate",
            "Docs/<NAME>_CRATE.md",
        ],
        "architect-agent SKILL.md",
    );
}

#[test]
fn test_bl6_adr_records_the_loop_and_the_granularity_rule() {
    let decisions = read("AI/DECISIONS.md");
    let entry = decisions
        .lines()
        .find(|l| l.contains("Fast Build and Test Loop and Crate Granularity"))
        .expect("AI/DECISIONS.md must record the ADR (GitHub #670, #671)");
    assert_mentions(
        entry,
        &[
            "GitHub #669",
            "GitHub #671",
            "`RUSTC_WRAPPER`",
            "`~/.cargo/config.toml`",
        ],
        "the ADR entry",
    );
}

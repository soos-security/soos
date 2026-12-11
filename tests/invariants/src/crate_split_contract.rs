//! Split of `soos-remote` and `soos-daemon` (GitHub #671, split part; spec
//! AI/architect_spec_split_remote_daemon.md; ADRs 2026-12-10 "Split of `soos-remote` Into Domain
//! Crates" and "Split of `soos-daemon`: Admission Crate and Test-Binary Consolidation"; rows
//! SPL18-SPL19).
//!
//! The extraction PRs add their own checks here (SPL1-SPL17). This first part keeps the owner's
//! decisions and the amended crate-granularity rule from drifting out of the documents every
//! agent reads first.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use crate::remote_companion_contract::read;

const SPEC: &str = "AI/architect_spec_split_remote_daemon.md";
const REMOTE_ADR: &str = "Split of `soos-remote` Into Domain Crates";
const DAEMON_ADR: &str = "Split of `soos-daemon`: Admission Crate and Test-Binary Consolidation";

/// `text` with every run of whitespace collapsed to one space, so re-wrapping a paragraph never
/// changes the outcome.
fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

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

/// The single ADR entry line of `AI/DECISIONS.md` whose title is `title`.
fn adr_entry(decisions: &str, title: &str) -> String {
    let marker = format!("] {title} (GitHub #671");
    let entries: Vec<&str> = decisions.lines().filter(|l| l.contains(&marker)).collect();
    assert_eq!(
        entries.len(),
        1,
        "AI/DECISIONS.md must hold exactly one ADR entry titled '{title}'"
    );
    squash(entries[0])
}

#[test]
fn test_spl18_split_adrs_are_accepted_with_the_owner_answers() {
    let decisions = read("AI/DECISIONS.md");
    for title in [REMOTE_ADR, DAEMON_ADR] {
        let entry = adr_entry(&decisions, title);
        assert!(
            entry.contains("Status: Accepted"),
            "ADR '{title}' must be Accepted (owner decision of 2026-12-10)"
        );
        assert!(
            !entry.contains("Proposed") && !entry.contains("pending owner approval"),
            "ADR '{title}' must no longer read as a proposal awaiting the owner"
        );
        assert!(
            entry.contains("owner decision of 2026-12-10"),
            "ADR '{title}' must cite the owner decision"
        );
    }
    let spec = read(SPEC);
    let answers = squash(section(&spec, "8. Owner decisions (2026-12-10)"));
    for question in ["Q1", "Q2", "Q3", "Q4", "Q5", "Q6", "Q7"] {
        assert!(
            answers.contains(&format!("**{question}.")),
            "the spec must record the owner's answer to {question}"
        );
    }
    assert!(
        !squash(&spec).contains("Status: Proposed") && !squash(&spec).contains("**Proposed"),
        "the spec must no longer describe the ADRs as Proposed"
    );
}

#[test]
fn test_spl19_granularity_rule_counts_src_lines() {
    let agents = read("AGENTS.md");
    let rule = squash(section(&agents, "Crate Granularity (MANDATORY)"));
    for needle in [
        "lines of Rust in its `src/`",
        "test binaries",
        "GitHub #671",
    ] {
        assert!(
            rule.contains(needle),
            "AGENTS.md 'Crate Granularity (MANDATORY)' must mention `{needle}` (owner decision \
             Q1 of #671)"
        );
    }
    assert!(
        !rule.contains("(tests included)"),
        "the split threshold no longer counts integration tests (owner decision Q1 of #671)"
    );

    let architect = read(".agents/skills/architect-agent/SKILL.md");
    let start = architect
        .find("8. **Crate granularity**")
        .expect("architect checklist item 8 must be the crate-granularity rule");
    let end = architect[start..]
        .find("\n9. ")
        .map_or(architect.len(), |i| start + i);
    assert!(
        squash(&architect[start..end]).contains("lines of Rust in its `src/`"),
        "the architect checklist must apply the `src/` threshold"
    );

    let decisions = read("AI/DECISIONS.md");
    let base = decisions
        .lines()
        .find(|l| l.contains("Fast Build and Test Loop and Crate Granularity (GitHub #670"))
        .expect("the 2026-12-02 ADR must exist");
    assert!(
        squash(base).contains(&format!(
            "Item (3) amended by ADR 2026-12-10 \"{REMOTE_ADR}\""
        )),
        "the 2026-12-02 ADR must point at the amendment of its item (3)"
    );
}

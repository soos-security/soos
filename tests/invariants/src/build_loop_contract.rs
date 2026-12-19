//! Fast build and test loop and crate granularity (GitHub #670, #671; spec
//! AI/architect_spec_agent_build_guide.md; rows BL1-BL7).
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

/// The split threshold of the crate-granularity rule: lines of Rust in a crate's `src/`
/// (`wc -l` of every `*.rs` file under it), as `AGENTS.md` "Crate Granularity (MANDATORY)" states.
const CRATE_SRC_LINE_LIMIT: usize = 20_000;

/// Lines of every `*.rs` file under `dir`, recursively, counted like `wc -l` (newline bytes).
/// Symbolic links are not followed, so a link can neither hide code nor count it twice.
fn rust_lines_under(dir: &std::path::Path) -> usize {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = std::fs::read_dir(&current)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", current.display()));
        for entry in entries {
            let entry = entry.unwrap_or_else(|e| panic!("cannot read {}: {e}", current.display()));
            let kind = entry
                .file_type()
                .unwrap_or_else(|e| panic!("cannot stat {}: {e}", entry.path().display()));
            let path = entry.path();
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
                let bytes = std::fs::read(&path)
                    .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
                total += bytes.iter().filter(|&&b| b == b'\n').count();
            }
        }
    }
    total
}

#[test]
fn test_bl7_every_crate_src_stays_under_the_split_threshold() {
    let crates_dir = crate::remote_companion_contract::workspace_root().join("crates");
    let mut sizes = Vec::new();
    for entry in std::fs::read_dir(&crates_dir).expect("crates/ must be readable") {
        let entry = entry.expect("crates/ entry must be readable");
        let src = entry.path().join("src");
        if entry.file_type().expect("crates/ entry type").is_dir() && src.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            sizes.push((name, rust_lines_under(&src)));
        }
    }
    // Guard against a vacuous pass: the scan must see the workspace and its largest crates.
    assert!(
        sizes.len() >= 30,
        "expected the workspace crates, scanned {}",
        sizes.len()
    );
    let remote = sizes
        .iter()
        .find(|(name, _)| name == "remote")
        .map(|(_, n)| *n);
    assert!(
        remote.is_some_and(|n| n > 10_000),
        "the scan must count crates/remote/src, got {remote:?}"
    );
    let over: Vec<String> = sizes
        .iter()
        .filter(|(_, lines)| *lines > CRATE_SRC_LINE_LIMIT)
        .map(|(name, lines)| format!("crates/{name}/src: {lines} lines"))
        .collect();
    assert!(
        over.is_empty(),
        "crate-granularity rule (AGENTS.md, ADR 2026-12-02 \"Fast Build and Test Loop and Crate \
         Granularity\", GitHub #671): split these crates before they pass {CRATE_SRC_LINE_LIMIT} \
         lines of Rust in src/: {over:?}"
    );
}

#[test]
fn test_bl7_line_counter_counts_rust_files_recursively_and_skips_links() {
    let root = std::env::temp_dir().join(format!("soos-bl7-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("nested")).unwrap();
    std::fs::write(root.join("lib.rs"), "a\nb\nc\n").unwrap();
    std::fs::write(root.join("nested/mod.rs"), "x\ny\n").unwrap();
    std::fs::write(root.join("notes.md"), "1\n2\n3\n4\n").unwrap();
    std::os::unix::fs::symlink(root.join("lib.rs"), root.join("link.rs")).unwrap();
    let counted = rust_lines_under(&root);
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        counted, 5,
        "3 + 2 lines of .rs; .md and the symlink are not counted"
    );
}

#[test]
fn test_bl7_threshold_matches_agents_md() {
    let agents = read("AGENTS.md");
    assert_mentions(
        section(&agents, "Crate Granularity (MANDATORY)"),
        &["20,000 lines of Rust in its `src/`"],
        "AGENTS.md crate-granularity section",
    );
    assert_eq!(CRATE_SRC_LINE_LIMIT, 20_000);
}

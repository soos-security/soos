//! `soos-cli` PR 3 (GitHub #832, ADR 2026-12-18 "Two User-Facing Entry Points: `soos` and
//! `soos-cli`", PR 3 amendment; matrix SCF5–SCF8). SCF1–SCF4 live in `crates/cli/tests/it`.
//!
//! Every forwarded subcommand names a real program (a `[[bin]]` of its crate), and every menu
//! entry is resolved against the real command line of the program it runs: the clap
//! subcommands and long flags of `soos-admin`, `soos-enroll` and `soos-lockstatus`, read from
//! their `args.rs`, and the hand-written parser of `soos-lights`. A rename in one of those programs
//! fails here instead of leaving a menu entry that exits 2. `soos-setup` has no entry; the command
//! line that its documents name is resolved too.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "Contract tests utilize direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

const ADR_TITLE: &str = "Two User-Facing Entry Points: `soos` and `soos-cli`";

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

/// The forwarded tools: `Tool` variant, `soos-cli` subcommand, program, crate directory.
const TOOLS: [(&str, &str, &str, &str); 5] = [
    ("Admin", "admin", "soos-admin", "crates/admin-cli"),
    ("Enroll", "enroll", "soos-enroll", "crates/enrollment-cli"),
    ("Setup", "setup", "soos-setup", "crates/setup-tui"),
    ("Lights", "lights", "soos-lights", "crates/lights"),
    (
        "Lockstatus",
        "lockstatus",
        "soos-lockstatus",
        "crates/lockstatus",
    ),
];

/// One menu entry read from `crates/cli/src/menu.rs`: the `Tool` variant and the arguments.
#[derive(Debug)]
struct MenuEntry {
    tool: String,
    args: Vec<String>,
}

fn menu_entries() -> Vec<MenuEntry> {
    let menu = read("crates/cli/src/menu.rs");
    let block = menu
        .split("pub const ENTRIES: [Entry; ")
        .nth(1)
        .and_then(|rest| rest.split("\n];").next())
        .expect("ENTRIES");
    let mut out = Vec::new();
    for chunk in block.split("Entry {").skip(1) {
        let tool = chunk
            .split("tool: Tool::")
            .nth(1)
            .and_then(|r| r.split(',').next())
            .expect("tool")
            .trim()
            .to_string();
        let args = chunk
            .split("args: &[")
            .nth(1)
            .and_then(|r| r.split(']').next())
            .expect("args")
            .split(',')
            .map(|a| a.trim().trim_matches('"').to_string())
            .filter(|a| !a.is_empty())
            .collect();
        out.push(MenuEntry { tool, args });
    }
    out
}

/// Body lines of `pub <kind> <name> {` up to its closing `}` at column 0.
fn item_body<'a>(src: &'a str, kind: &str, name: &str) -> Option<Vec<&'a str>> {
    let header = format!("pub {kind} {name} {{");
    let mut lines = src.lines().skip_while(|l| l.trim_end() != header);
    lines.next()?;
    Some(lines.take_while(|l| *l != "}").collect())
}

/// `CamelCase` → `kebab-case` (clap's default subcommand and flag naming).
fn kebab(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else if c == '_' {
            out.push('-');
        } else {
            out.push(c);
        }
    }
    out
}

/// The quoted value of `key = "…"` in an attribute text (`key` a whole word, so `name` never
/// matches `value_name`).
fn attr_value(attrs: &str, key: &str) -> Option<String> {
    let needle = format!("{key} = \"");
    attrs.match_indices(needle.as_str()).find_map(|(at, _)| {
        let before = attrs[..at].chars().next_back();
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            return None;
        }
        attrs
            .get(at.saturating_add(needle.len())..)?
            .split('"')
            .next()
            .map(str::to_string)
    })
}

/// A top-level field of a struct: name, type and its attribute text.
struct Field {
    name: String,
    ty: String,
    attrs: String,
}

impl Field {
    /// The long flag of the field (`--name`), if it has one.
    fn long(&self) -> Option<String> {
        if let Some(name) = attr_value(&self.attrs, "long") {
            return Some(name);
        }
        let has_long = self
            .attrs
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|word| word == "long");
        has_long.then(|| kebab(&self.name))
    }
}

fn fields(src: &str, name: &str) -> Vec<Field> {
    let body = item_body(src, "struct", name).unwrap_or_else(|| panic!("struct {name}"));
    let mut out = Vec::new();
    let mut attrs = String::new();
    for line in body {
        if line.starts_with("        ") {
            // Continuation of a multi-line attribute or of a type.
            attrs.push_str(line);
            continue;
        }
        let text = line.trim();
        if text.starts_with("///") || text.is_empty() {
            continue;
        }
        if text.starts_with("#[") {
            attrs.push_str(text);
            continue;
        }
        if let Some(rest) = text.strip_prefix("pub ") {
            if let Some((name, ty)) = rest.split_once(':') {
                out.push(Field {
                    name: name.trim().to_string(),
                    ty: ty.trim().trim_end_matches(',').trim().to_string(),
                    attrs: std::mem::take(&mut attrs),
                });
                continue;
            }
        }
        attrs.clear();
    }
    out
}

/// A variant of a clap `Subcommand` enum: its command-line name and its payload struct.
struct Variant {
    cli_name: String,
    payload: Option<String>,
}

fn variants(src: &str, name: &str) -> Vec<Variant> {
    let body = item_body(src, "enum", name).unwrap_or_else(|| panic!("enum {name}"));
    let mut out = Vec::new();
    let mut attrs = String::new();
    for line in body {
        if line.starts_with("        ") {
            continue;
        }
        let text = line.trim();
        if text.starts_with("///") || text.is_empty() {
            continue;
        }
        if text.starts_with("#[") {
            attrs.push_str(text);
            continue;
        }
        if !text.starts_with(|c: char| c.is_ascii_uppercase()) {
            attrs.clear();
            continue;
        }
        let ident: String = text
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        let rest = &text[ident.len()..];
        let payload = rest
            .strip_prefix('(')
            .and_then(|r| r.split(')').next())
            .map(|t| t.trim().to_string());
        let cli_name = attr_value(&attrs, "name").unwrap_or_else(|| kebab(&ident));
        attrs.clear();
        out.push(Variant { cli_name, payload });
    }
    out
}

/// Resolves `args` against the clap derive of `src`, from the struct `root`: each word is a
/// subcommand of the current struct's `#[command(subcommand)]` enum, each `--flag` a long
/// field of a struct in scope (the root's flags are global or top-level). A variant with named
/// fields or none ends the subcommand chain.
fn resolve_clap(src: &str, root: &str, args: &[String]) -> Result<(), String> {
    let mut scope = vec![root.to_string()];
    let mut current = Some(root.to_string());
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if let Some(flag) = arg.strip_prefix("--") {
            let field = scope
                .iter()
                .rev()
                .flat_map(|s| fields(src, s))
                .find(|f| f.long().as_deref() == Some(flag))
                .ok_or_else(|| format!("no long flag `--{flag}` in {scope:?}"))?;
            if field.ty != "bool" && iter.next().is_none() {
                return Err(format!("`--{flag}` needs a value"));
            }
            continue;
        }
        let parent = current
            .take()
            .ok_or_else(|| format!("`{arg}`: no subcommand is expected here"))?;
        let enum_name = fields(src, &parent)
            .into_iter()
            .find(|f| f.attrs.contains("command(subcommand)"))
            .map(|f| f.ty)
            .ok_or_else(|| format!("`{arg}`: {parent} has no subcommand"))?;
        let variant = variants(src, &enum_name)
            .into_iter()
            .find(|v| v.cli_name == *arg)
            .ok_or_else(|| format!("`{arg}` is not a subcommand of {enum_name}"))?;
        if let Some(payload) = &variant.payload {
            scope.push(payload.clone());
        }
        current = variant.payload;
    }
    Ok(())
}

/// Resolves a `soos-lights` argument list against its hand-written parser: `probe` and a
/// `probe` command (`crates/lights/src/cli.rs`, `probe.rs`). The menu runs no service mode.
fn resolve_lights(args: &[String]) -> Result<(), String> {
    let cli = read("crates/lights/src/cli.rs");
    let probe = read("crates/lights/src/probe.rs");
    match args {
        [first, cmd] if first == "probe" => {
            if !cli.contains("if first == \"probe\" {") {
                return Err("soos-lights has no `probe` subcommand".to_string());
            }
            if probe.contains(&format!("if cmd == \"{cmd}\" =>")) {
                Ok(())
            } else {
                Err(format!("`probe {cmd}` is not a soos-lights probe command"))
            }
        }
        _ => Err(format!("unexpected soos-lights menu arguments {args:?}")),
    }
}

/// Resolves a `soos-setup` argument list against its hand-written parser
/// (`crates/setup-tui/src/main.rs`): only `--setup-script <its default>` is accepted here,
/// which is exactly what `soos-setup` alone runs.
fn resolve_setup(args: &[String]) -> Result<(), String> {
    let main = read("crates/setup-tui/src/main.rs");
    match args {
        [flag, value] if flag == "--setup-script" => {
            if !main.contains("\"--setup-script\" => {") {
                return Err("soos-setup has no `--setup-script` option".to_string());
            }
            if main.contains(&format!("const DEFAULT_SETUP_SCRIPT: &str = \"{value}\";")) {
                Ok(())
            } else {
                Err(format!("`{value}` is not the default setup script"))
            }
        }
        _ => Err(format!("unexpected soos-setup menu arguments {args:?}")),
    }
}

fn resolve(tool: &str, args: &[String]) -> Result<(), String> {
    match tool {
        "Admin" => resolve_clap(&read("crates/admin-cli/src/args.rs"), "Cli", args),
        "Enroll" => resolve_clap(&read("crates/enrollment-cli/src/args.rs"), "Cli", args),
        "Lockstatus" => resolve_clap(&read("crates/lockstatus/src/args.rs"), "Args", args),
        "Lights" => resolve_lights(args),
        "Setup" => resolve_setup(args),
        other => Err(format!("unknown tool {other}")),
    }
}

/// SCF5: every forwarded subcommand names a real program: `forward.rs` maps it to the
/// `[[bin]]` name of its crate, `Tool::ALL` lists every tool, the usage names it, and only
/// the five programs are forwarded.
#[test]
fn test_scf5_forwarded_subcommands_name_real_programs() {
    let forward = read("crates/cli/src/forward.rs");
    let all = forward
        .split("pub const ALL: [Tool; ")
        .nth(1)
        .and_then(|r| r.split("];").next())
        .expect("Tool::ALL");
    assert!(all.starts_with("5]"), "five forwarded tools");
    let usage = read("crates/cli/src/args.rs");
    for (variant, sub, program, krate) in TOOLS {
        assert!(
            all.contains(&format!("Tool::{variant}")),
            "ALL lists {variant}"
        );
        assert!(
            forward.contains(&format!("Tool::{variant} => \"{sub}\",")),
            "{variant} is `soos-cli {sub}`"
        );
        assert!(
            forward.contains(&format!("Tool::{variant} => \"{program}\",")),
            "{variant} runs {program}"
        );
        let manifest = read(&format!("{krate}/Cargo.toml"));
        let bins: Vec<&str> = manifest
            .split("[[bin]]")
            .skip(1)
            .filter_map(|b| b.lines().find(|l| l.trim_start().starts_with("name = ")))
            .map(|l| l.trim().trim_start_matches("name = ").trim_matches('"'))
            .collect();
        assert!(
            bins.contains(&program),
            "{krate}/Cargo.toml builds the program {program}: {bins:?}"
        );
        assert!(
            usage.contains(&format!("soos-cli {sub} [ARGS...]")),
            "the usage lists `soos-cli {sub}`"
        );
    }
}

/// SCF6: every menu entry resolves against the real command line of the program it runs (clap
/// subcommands and long flags of `soos-admin`, `soos-enroll`, `soos-lockstatus`; the
/// hand-written parser of `soos-lights`), and `soos-setup` has none. The resolver itself rejects a
/// renamed subcommand or flag.
#[test]
fn test_scf6_menu_entries_resolve_against_the_real_programs() {
    let entries = menu_entries();
    assert!(entries.len() >= 12, "every menu entry is read: {entries:?}");
    for entry in &entries {
        if let Err(e) = resolve(&entry.tool, &entry.args) {
            panic!("menu entry {} {:?}: {e}", entry.tool, entry.args);
        }
    }
    for (tool, _, _, _) in TOOLS {
        // No package installs soos-setup: it is a subcommand only (owner decision of 2026-12-28).
        assert_eq!(
            entries.iter().any(|e| e.tool == tool),
            tool != "Setup",
            "the menu has an entry of {tool}"
        );
    }
    // The resolver is not vacuous: a renamed word or flag fails.
    let owned = |items: &[&str]| items.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    for (tool, args) in [
        ("Admin", owned(&["camera", "lst"])),
        ("Admin", owned(&["lost-mode", "status", "extra"])),
        ("Admin", owned(&["status", "--no-such-flag"])),
        ("Enroll", owned(&["enrol"])),
        ("Lockstatus", owned(&["--onse"])),
        ("Lights", owned(&["probe", "lst"])),
        ("Setup", owned(&["--setup-script", "setup.sh"])),
    ] {
        assert!(
            resolve(tool, &args).is_err(),
            "{tool} {args:?} must not resolve"
        );
    }
    for (tool, args) in [
        ("Admin", owned(&["--format", "json", "status"])),
        ("Admin", owned(&["key-unlock", "--plain-stick", "off"])),
        ("Enroll", owned(&["presence", "status"])),
        ("Lockstatus", owned(&["--watch", "--eyes"])),
        ("Lights", owned(&["probe", "kbd-list"])),
        ("Setup", owned(&["--setup-script", "scripts/setup.sh"])),
    ] {
        assert!(resolve(tool, &args).is_ok(), "{tool} {args:?} resolves");
    }
}

/// SCF7: the install paths keep the sibling rule true: `soos-lights` and `soos-lockstatus`
/// are installed in the bin directory of `soos-cli` by `install.sh`, the PKGBUILD and the RPM
/// spec; no package installs `soos-setup` (the reason of its missing-program hint), and the Nix
/// package, which builds the whole workspace, removes it from `$out/bin`. The crate
/// page states that the rule trusts the binary's own directory.
#[test]
fn test_scf7_install_paths_and_trusted_directory() {
    let install = read("scripts/install.sh");
    for needle in [
        "\"${TARGET_BIN_DIR}/${CLI_ARTIFACT}\"",
        "\"${TARGET_BIN_DIR}/${LIGHTS_ARTIFACT}\"",
        "OPTIONAL_ARTIFACTS=(soos-lockstatus soos-lock-widget)",
    ] {
        assert!(install.contains(needle), "install.sh: `{needle}`");
    }
    let pkgbuild = read("packaging/arch/PKGBUILD");
    let spec = read("packaging/rpm/soos.spec");
    for program in ["soos-cli", "soos-lights", "soos-lockstatus"] {
        assert!(pkgbuild.contains(&format!("\"${{pkgdir}}/usr/bin/{program}\"")));
        assert!(spec.contains(&format!("%{{buildroot}}%{{_bindir}}/{program}")));
    }
    for rel in [
        "packaging/arch/PKGBUILD",
        "packaging/rpm/soos.spec",
        "scripts/install.sh",
    ] {
        assert!(
            !read(rel)
                .lines()
                .any(|l| l.contains("soos-setup") && l.contains("install ")),
            "{rel}: soos-setup is not installed"
        );
    }

    // The Nix package builds the whole workspace (every release program lands in $out/bin), so
    // it removes soos-setup explicitly, and nothing in nix/ installs it again.
    let nix = read("nix/package.nix");
    assert!(nix.contains("cargoBuildFlags = [ \"--workspace\" ];"));
    assert!(
        nix.lines()
            .any(|l| l.trim() == "rm -f \"$out/bin/soos-setup\""),
        "nix/package.nix removes $out/bin/soos-setup"
    );
    for entry in fs::read_dir(root().join("nix")).unwrap().flatten() {
        let text = fs::read_to_string(entry.path()).unwrap_or_default();
        for line in text.lines().filter(|l| l.contains("soos-setup")) {
            let code = line.trim_start();
            assert!(
                code.starts_with('#') || code == "rm -f \"$out/bin/soos-setup\"",
                "{}: soos-setup is never installed: {line}",
                entry.path().display()
            );
        }
    }

    let page = read("Docs/SOOS_CLI_CRATE.md");
    for needle in [
        "trusts the directory of the binary",
        "user-writable directory",
        "soos-cli setup",
        "soos-cli lights",
        "soos-cli lockstatus",
        "source checkout",
    ] {
        assert!(page.contains(needle), "Docs/SOOS_CLI_CRATE.md: `{needle}`");
    }
}

/// SCF8: the ADR amendment records the PR 3 decisions.
#[test]
fn test_scf8_adr_amendment() {
    let decisions = read("AI/DECISIONS.md");
    let amendment = decisions
        .lines()
        .find(|l| l.contains("PR 3 of") && l.contains(ADR_TITLE))
        .expect("the PR 3 amendment of the ADR is registered");
    for needle in [
        "soos-setup",
        "soos-lights",
        "soos-lockstatus",
        "/proc/self/exe",
        "PATH",
        "127",
        "--once",
        "--watch",
        "source checkout",
        "not as root",
        "SCF6",
    ] {
        assert!(
            amendment.contains(needle),
            "the amendment covers `{needle}`"
        );
    }
}

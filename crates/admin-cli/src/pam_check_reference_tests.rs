//! The model of `pam check` and `gdm enable` against a small evaluator of the libpam dispatch
//! loop (`_pam_dispatch_aux`), over many generated stacks (GitHub #948). The evaluator shares
//! no code with the model and keeps the whole state of libpam (impression, `reset` of a
//! substack, `done` ignored after a failure, a jump that grants nothing). Its rules were compared
//! once, outside the repository, with the real libpam of the development machine
//! (`pam_start_confdir` and `pam_debug.so`): 6000 stacks, no difference in the verdict.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "unit tests use direct assertions"
)]
use super::*;

/// `(control, module)`; the soos rule of the check is one of them.
type Line = (&'static str, &'static str);

#[derive(Debug, Clone)]
enum Item {
    Line(usize, Line),
    Sub(Vec<Item>),
}

const SOOS: Line = ("[success=done default=ignore]", "pam_soos.so");

/// Building blocks: credential modules, conditions, gates, factors, unlisted authenticators.
const LINES: &[Line] = &[
    ("sufficient", "pam_unix.so"),
    ("required", "pam_unix.so"),
    ("[success=1 default=ignore]", "pam_unix.so"),
    ("[success=2 default=ignore]", "pam_unix.so"),
    ("optional", "pam_unix.so"),
    ("sufficient", "pam_sss.so"),
    ("requisite", "pam_sss.so"),
    ("[success=1 default=bad]", "pam_sss.so"),
    (
        "[success=done user_unknown=ignore default=die]",
        "pam_sss.so",
    ),
    ("[success=ok user_unknown=1 default=bad]", "pam_krb5.so"),
    ("[success=1 default=ignore]", "pam_succeed_if.so"),
    ("[success=ok default=1]", "pam_succeed_if.so"),
    ("[success=2 default=ignore]", "pam_succeed_if.so"),
    ("requisite", "pam_deny.so"),
    ("required", "pam_deny.so"),
    ("required", "pam_u2f.so"),
    ("[success=ok default=bad]", "pam_oath.so"),
    ("sufficient", "pam_radius_auth.so"),
    ("required", "pam_permit.so"),
    ("[default=reset]", "pam_permit.so"),
];

fn control_value(control: &str, code: &str) -> String {
    let expanded = match control {
        "required" => "success=ok ignore=ignore default=bad",
        "requisite" => "success=ok ignore=ignore default=die",
        "sufficient" => "success=done default=ignore",
        "optional" => "success=ok default=ignore",
        bracketed => bracketed.trim_matches(|c| c == '[' || c == ']'),
    };
    let value = |key: &str| {
        expanded
            .split(' ')
            .find_map(|token| token.strip_prefix(key)?.strip_prefix('='))
    };
    value(code)
        .or(value("default"))
        .unwrap_or("bad")
        .to_string()
}

fn is_listed(module: &str) -> bool {
    ["pam_unix.so", "pam_sss.so", "pam_krb5.so"].contains(&module)
}

/// Codes the module of `line` may return in the password scenario.
fn codes(line: Line) -> &'static [&'static str] {
    match line.1 {
        "pam_deny.so" => &["auth_err"],
        "pam_permit.so" => &["success"],
        "pam_soos.so" => &["ignore"],
        module if is_listed(module) => &["success", "auth_err", "user_unknown"],
        _ => &["success", "auth_err"],
    }
}

/// Impression and status of `_pam_dispatch_aux`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Impression {
    Undefined,
    Positive,
    /// Positive with a status other than `PAM_SUCCESS`.
    PositiveFailure,
    Negative,
}

struct Libpam<'a> {
    world: &'a [&'static str],
    face: bool,
    impression: Impression,
    visited: Vec<usize>,
    soos_ended: bool,
}

impl Libpam<'_> {
    fn frame(&mut self, items: &[Item]) {
        let start = self.impression;
        let mut next = 0;
        while next < items.len() {
            let (id, line) = match &items[next] {
                Item::Sub(inner) => {
                    self.frame(inner);
                    next += 1;
                    continue;
                }
                Item::Line(id, line) => (*id, *line),
            };
            next += 1;
            self.visited.push(id);
            let soos = line.1 == SOOS.1;
            let code = if soos && self.face {
                "success"
            } else {
                self.world[id]
            };
            match control_value(line.0, code).as_str() {
                "ignore" => {}
                "reset" => self.impression = start,
                "bad" => self.impression = Impression::Negative,
                "die" => {
                    self.impression = Impression::Negative;
                    return;
                }
                value @ ("ok" | "done") => {
                    if matches!(
                        self.impression,
                        Impression::Undefined | Impression::Positive
                    ) {
                        self.impression = if code == "success" {
                            Impression::Positive
                        } else {
                            Impression::PositiveFailure
                        };
                    }
                    if value == "done" && self.impression != Impression::Negative {
                        self.soos_ended |= soos;
                        return;
                    }
                }
                // A jump has the side effect of `ignore` in `pam_authenticate`.
                jump => {
                    next += jump.parse::<usize>().unwrap();
                    if next > items.len() {
                        self.impression = Impression::Negative;
                        return;
                    }
                }
            }
        }
    }

    fn run<'a>(items: &[Item], world: &'a [&'static str], face: bool) -> Libpam<'a> {
        let mut run = Libpam {
            world,
            face,
            impression: Impression::Undefined,
            visited: Vec::new(),
            soos_ended: false,
        };
        run.frame(items);
        run
    }

    fn passed(&self) -> bool {
        self.impression == Impression::Positive
    }
}

/// A world in which a face match skips something the password path enforces: the soos rule ends
/// its stack, the face passes, and the password of the same account goes through an enforcing
/// rule that the face did not run, or is refused although other conditions let it in.
fn weakness(items: &[Item], lines: &[Line]) -> Option<Vec<&'static str>> {
    let count: usize = lines.iter().map(|line| codes(*line).len()).product();
    let worlds: Vec<Vec<&'static str>> = (0..count)
        .map(|mut index| {
            lines
                .iter()
                .map(|line| {
                    let codes = codes(*line);
                    let code = codes[index % codes.len()];
                    index /= codes.len();
                    code
                })
                .collect()
        })
        // Two copies of the same gate give the same answer to one login.
        .filter(|world: &Vec<&'static str>| {
            lines.iter().enumerate().all(|(id, line)| {
                let first = lines.iter().position(|other| other == line).unwrap_or(id);
                is_listed(line.1) || world[first] == world[id]
            })
        })
        .collect();
    let authenticates = |id: usize| is_listed(lines[id].1) || lines[id].1 == "pam_radius_auth.so";
    let account = |world: &[&'static str]| -> Vec<&'static str> {
        (0..lines.len())
            .filter(|id| authenticates(*id))
            .map(|id| world[id])
            .collect()
    };
    let admitted: HashSet<Vec<&'static str>> = worlds
        .iter()
        .filter(|world| {
            let run = Libpam::run(items, world, false);
            run.passed()
                && run
                    .visited
                    .iter()
                    .any(|id| authenticates(*id) && world[*id] == "success")
        })
        .map(|world| account(world))
        .collect();
    // A login that passes after `pam_deny.so` met a `reset`: that rule enforced nothing.
    let enforcing = |id: usize| {
        let (control, module) = lines[id];
        !is_listed(module)
            && !["pam_soos.so", "pam_permit.so", "pam_deny.so"].contains(&module)
            && ["bad", "die"].contains(&control_value(control, "auth_err").as_str())
    };
    worlds.iter().find_map(|world| {
        let face = Libpam::run(items, world, true);
        if !face.soos_ended || !face.passed() {
            return None;
        }
        let password = Libpam::run(items, world, false);
        let skipped = password.passed()
            && password.visited.iter().any(|id| {
                enforcing(*id) && !face.visited.iter().any(|ran| lines[*ran] == lines[*id])
            });
        let refused = !password.passed() && admitted.contains(&account(world));
        (skipped || refused).then(|| world.clone())
    })
}

fn to_nodes(items: &[Item], in_anchor: bool) -> Vec<Node> {
    items
        .iter()
        .map(|item| match item {
            Item::Sub(inner) => Node::Substack(to_nodes(inner, in_anchor)),
            Item::Line(id, (control, module)) => Node::Rule(Rule {
                id: id + 1,
                stack: "s".into(),
                line: id + 1,
                control: (*control).into(),
                module: (*module).into(),
                args: Vec::new(),
                soos_primary: *module == SOOS.1,
                in_anchor,
            }),
        })
        .collect()
}

/// Deterministic generator (a linear congruential one): the same stacks on every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from((self.0 >> 33) % u64::try_from(bound).unwrap()).unwrap()
    }
}

/// `SOOS_PAM_MODEL_STACKS` sets the number of stacks for a longer local run.
///
/// PSK25 — no generated stack has a weakness and a clean report, and a stack that `gdm enable`
/// accepts has none once its rule is in front of it.
#[test]
fn test_f007_model_agrees_with_a_libpam_evaluator() {
    let stacks: usize = std::env::var("SOOS_PAM_MODEL_STACKS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(3000);
    let mut dice = Dice(948);
    let dir = tempfile::tempdir().unwrap();
    let (mut weak, mut clean) = (0_usize, 0_usize);
    for _ in 0..stacks {
        let mut lines: Vec<Line> = (0..3 + dice.below(4))
            .map(|_| LINES[dice.below(LINES.len())])
            .collect();
        if dice.below(2) == 0 {
            lines.push(("required", "pam_deny.so"));
        }
        // Most stacks start with the soos rule, as `gdm enable` writes them.
        let at = if dice.below(3) == 0 {
            dice.below(lines.len())
        } else {
            0
        };
        lines.insert(at, SOOS);
        let mut items: Vec<Item> = lines
            .iter()
            .enumerate()
            .map(|(id, line)| Item::Line(id, *line))
            .collect();
        if dice.below(3) == 0 {
            let from = dice.below(items.len());
            let to = from + 1 + dice.below(items.len() - from);
            let inner = items.drain(from..to).collect();
            items.insert(from, Item::Sub(inner));
        }

        let world = weakness(&items, &lines);
        let nodes = to_nodes(&items, false);
        let is_clean = matches!(compare(&nodes), Ok(None));
        assert!(
            world.is_none() || !is_clean,
            "pam check misses {items:?} in {world:?}"
        );
        weak += usize::from(world.is_some());
        clean += usize::from(is_clean);

        // `gdm enable` on the same rules without the soos rule, when its scan of the rules
        // before the first credential module would let it go on.
        if at == 0 && is_listed(lines[1].1) {
            let text: String = lines[1..]
                .iter()
                .map(|(control, module)| format!("auth {control} {module}\n"))
                .collect();
            fs::write(dir.path().join("shared"), &text).unwrap();
            let inline: Vec<Item> = lines
                .iter()
                .enumerate()
                .map(|(id, line)| Item::Line(id, *line))
                .collect();
            let mut substack = inline.clone();
            let inner = substack.drain(1..).collect();
            substack.push(Item::Sub(inner));
            let edited: Vec<&str> = text.lines().collect();
            for (items, edited) in [
                (&inline, edited.as_slice()),
                (&inline, ["@include shared"].as_slice()),
                (&substack, ["auth substack shared"].as_slice()),
            ] {
                let accepted = matches!(gdm_tail_skips(dir.path(), "gdm", edited, 0), Ok(None));
                let world = accepted.then(|| weakness(items, &lines)).flatten();
                assert!(
                    world.is_none(),
                    "gdm enable accepts {edited:?} {lines:?} in {world:?}"
                );
            }
        }
    }
    // The generator reaches both sides.
    assert!(weak > stacks / 20 && clean > stacks / 20, "{weak} {clean}");
}

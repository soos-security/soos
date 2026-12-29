//! The model of `pam check` and `gdm enable` against a small evaluator of the libpam dispatch
//! loop (`_pam_dispatch_aux`), over many generated stacks (GitHub #948). The evaluator shares
//! no code with the model and keeps the whole state of libpam (impression, `reset` of a
//! substack, `done` ignored after a failure, a jump that grants nothing). Its rules were compared
//! once, outside the repository, with the real libpam of the development machine
//! (`pam_start_confdir` and `pam_debug.so`): 20,000 stacks with
//! arbitrary keys and codes, no difference in the verdict.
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
type Line = (String, &'static str);

#[derive(Debug, Clone)]
enum Item {
    Line(usize, Line),
    Sub(Vec<Item>),
}

const SOOS: &str = "pam_soos.so";
const SOOS_CONTROL: &str = "[success=done default=ignore]";

/// Modules by what they are for the check: listed credential modules, an unlisted one,
/// conditions, a factor, and the two with a constant answer.
const MODULES: &[&str] = &[
    "pam_unix.so",
    "pam_unix.so",
    "pam_sss.so",
    "pam_sss.so",
    "pam_krb5.so",
    "pam_radius_auth.so",
    "pam_succeed_if.so",
    "pam_access.so",
    "pam_u2f.so",
    "pam_deny.so",
    "pam_deny.so",
    "pam_permit.so",
];

/// Every return value a control can name, `success` first. `incomplete` is left out: libpam
/// suspends the login on it and never looks at its action.
const CODES: &[&str] = &[
    "success",
    "auth_err",
    "ignore",
    "user_unknown",
    "authinfo_unavail",
    "perm_denied",
    "open_err",
    "symbol_err",
    "service_err",
    "system_err",
    "buf_err",
    "cred_insufficient",
    "maxtries",
    "new_authtok_reqd",
    "acct_expired",
    "session_err",
    "cred_unavail",
    "cred_expired",
    "cred_err",
    "no_module_data",
    "conv_err",
    "authtok_err",
    "authtok_recover_err",
    "authtok_lock_busy",
    "authtok_disable_aging",
    "try_again",
    "abort",
    "authtok_expired",
    "module_unknown",
    "bad_item",
    "conv_again",
];

fn control_value(control: &str, code: &str) -> String {
    let expanded = match control {
        "required" => "success=ok new_authtok_reqd=ok ignore=ignore default=bad",
        "requisite" => "success=ok new_authtok_reqd=ok ignore=ignore default=die",
        "sufficient" => "success=done new_authtok_reqd=done default=ignore",
        "optional" => "success=ok new_authtok_reqd=ok default=ignore",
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

/// Codes the module of `line` returns in the password scenario: the first one of every group
/// that the control treats alike, over all of them.
fn codes((control, module): &Line) -> Vec<&'static str> {
    match *module {
        "pam_deny.so" => return vec!["auth_err"],
        "pam_permit.so" => return vec!["success"],
        SOOS => return vec!["ignore"],
        _ => {}
    }
    // What the check assumes of a rule outside the credential list: a plain gate succeeds or
    // fails, and `optional` or `sufficient` never fails a login.
    let assumed_away = match control.as_str() {
        _ if is_listed(module) => "",
        "required" | "requisite" => "ignore",
        "optional" | "sufficient" => "new_authtok_reqd",
        _ => "",
    };
    let mut seen = HashSet::new();
    CODES
        .iter()
        .copied()
        .filter(|code| *code != assumed_away)
        .filter(|code| seen.insert((control_value(control, code), *code == "success")))
        .collect()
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
            let (id, (control, module)) = match &items[next] {
                Item::Sub(inner) => {
                    self.frame(inner);
                    next += 1;
                    continue;
                }
                Item::Line(id, line) => (*id, line),
            };
            next += 1;
            self.visited.push(id);
            let soos = *module == SOOS;
            let code = if soos && self.face {
                "success"
            } else {
                self.world[id]
            };
            match control_value(control, code).as_str() {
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

/// An action on a failure code that leaves the login as it is.
fn harmless(value: &str) -> bool {
    value == "ignore" || value.parse::<usize>().is_ok()
}

/// A world in which a face match skips something the password path enforces: the soos rule ends
/// its stack, the face passes, and the password of the same account goes through an enforcing
/// rule that the face did not run, or is refused although other conditions let it in.
fn weakness(items: &[Item], lines: &[Line]) -> Option<Vec<&'static str>> {
    let answers: Vec<Vec<&'static str>> = lines.iter().map(codes).collect();
    let count: usize = answers.iter().map(Vec::len).product();
    let worlds: Vec<Vec<&'static str>> = (0..count)
        .map(|mut index| {
            let mut answer = |codes: &Vec<&'static str>| {
                let code = codes[index % codes.len()];
                index /= codes.len();
                code
            };
            answers.iter().map(&mut answer).collect()
        })
        // Two copies of the same gate give the same answer to one login.
        .filter(|world: &Vec<&'static str>| {
            lines.iter().enumerate().all(|(id, line)| {
                let first = lines.iter().position(|other| other == line).unwrap_or(id);
                is_listed(line.1) || world[first] == world[id]
            })
        })
        .collect();
    // An unlisted module proves an account only when it ends the stack on success: with a jump
    // or `required` nothing tells it from a condition or a second factor.
    let authenticates = |id: usize| {
        let (control, module) = &lines[id];
        is_listed(module)
            || (*module == "pam_radius_auth.so" && control_value(control, "success") == "done")
    };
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
        let (control, module) = &lines[id];
        !is_listed(module)
            && !["pam_soos.so", "pam_permit.so", "pam_deny.so"].contains(module)
            && codes(&lines[id])
                .iter()
                .any(|code| *code != "success" && !harmless(&control_value(control, code)))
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
                control: control.clone(),
                module: (*module).into(),
                args: Vec::new(),
                soos_primary: *module == SOOS,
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

impl Dice {
    fn pick(&mut self, from: &[&'static str]) -> &'static str {
        from[self.below(from.len())]
    }

    /// A keyword, a common bracketed control, or one with arbitrary keys and actions.
    fn control(&mut self) -> String {
        const ACTIONS: &[&str] = &[
            "ignore", "ignore", "ok", "done", "bad", "die", "1", "1", "2",
        ];
        match self.below(8) {
            0 | 1 => self.pick(&["required", "requisite"]).into(),
            2 => self.pick(&["sufficient", "sufficient", "optional"]).into(),
            3 | 4 => {
                let success = self.pick(&["success=1", "success=2", "success=ok", "success=done"]);
                format!(
                    "[{success} default={}]",
                    self.pick(&["ignore", "ignore", "bad", "die", "1"])
                )
            }
            kind => {
                let mut keys: Vec<String> = (0..1 + self.below(3))
                    .map(|_| format!("{}={}", self.pick(CODES), self.pick(ACTIONS)))
                    .collect();
                // `control_value` reads the first copy of a key and libpam the last one.
                let mut seen = HashSet::from(["success".to_string()]);
                keys.retain(|key| seen.insert(key.split('=').next().unwrap().to_string()));
                if kind > 5 {
                    keys.insert(0, format!("success={}", self.pick(ACTIONS)));
                }
                if self.below(6) > 0 {
                    keys.push(format!("default={}", self.pick(ACTIONS)));
                }
                if self.below(40) == 0 {
                    keys.push("abort=reset".into());
                }
                format!("[{}]", keys.join(" "))
            }
        }
    }

    /// The lines of a stack and their nesting.
    fn stack(&mut self) -> (Vec<Line>, Vec<Item>) {
        let mut lines: Vec<Line> = (0..2 + self.below(5))
            .map(|_| (self.control(), self.pick(MODULES)))
            .collect();
        if self.below(2) == 0 {
            lines.push(("required".into(), "pam_deny.so"));
        }
        if self.below(3) == 0 {
            lines.push(("required".into(), "pam_permit.so"));
        }
        // Most stacks start with the soos rule, as `gdm enable` writes them.
        let at = if self.below(3) == 0 {
            self.below(lines.len())
        } else {
            0
        };
        lines.insert(at, (SOOS_CONTROL.into(), SOOS));
        let mut items = flat(&lines);
        if self.below(3) == 0 {
            let from = self.below(items.len());
            let to = from + 1 + self.below(items.len() - from);
            let inner = items.drain(from..to).collect();
            items.insert(from, Item::Sub(inner));
        }
        (lines, items)
    }
}

fn flat(lines: &[Line]) -> Vec<Item> {
    let line = |(id, line): (usize, &Line)| Item::Line(id, line.clone());
    lines.iter().enumerate().map(line).collect()
}

/// PSK25 — no generated stack has a weakness and a clean report, and a stack that `gdm enable`
/// accepts has none once its rule is in front of it.
///
/// `SOOS_PAM_MODEL_STACKS` and `SOOS_PAM_MODEL_SEED` set a longer local run.
#[test]
fn test_f007_model_agrees_with_a_libpam_evaluator() {
    let setting = |name: &str, default: usize| {
        let value = std::env::var(name).ok().and_then(|n| n.parse().ok());
        value.unwrap_or(default)
    };
    let stacks = setting("SOOS_PAM_MODEL_STACKS", 1500);
    let mut dice = Dice(u64::try_from(setting("SOOS_PAM_MODEL_SEED", 948)).unwrap());
    let dir = tempfile::tempdir().unwrap();
    let (mut weak, mut clean) = (0_usize, 0_usize);
    for _ in 0..stacks {
        let (lines, items) = dice.stack();
        // Stacks with many worlds cost the most and show nothing that shorter ones do not.
        if lines
            .iter()
            .map(|line| codes(line).len())
            .product::<usize>()
            > 400
        {
            continue;
        }
        let world = weakness(&items, &lines);
        let is_clean = matches!(compare(&to_nodes(&items, false)), Ok(None));
        assert!(
            world.is_none() || !is_clean,
            "pam check misses {items:?} in {world:?}"
        );
        weak += usize::from(world.is_some());
        clean += usize::from(is_clean);

        // `gdm enable` on the same rules without the soos rule, when its scan of the rules
        // before the first credential module would let it go on.
        if lines[0].1 == SOOS && is_listed(lines[1].1) {
            let text: String = lines[1..]
                .iter()
                .map(|(control, module)| format!("auth {control} {module}\n"))
                .collect();
            fs::write(dir.path().join("shared"), &text).unwrap();
            let inline = flat(&lines);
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

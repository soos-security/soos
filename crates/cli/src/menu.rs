//! The menu model (pure): a fixed list of subcommands of the forwarded programs (`soos-admin`,
//! `soos-enroll`, `soos-setup`, `soos-lights`, `soos-lockstatus`), the selection, and what Enter
//! does. An entry that any user may run is run through the forwarding rule. An entry that needs
//! root is run as it is when the menu itself runs as root, and through `sudo` when the PC has it
//! ([`Menu::allow_sudo`], owner decision of 2026-12-28); otherwise the menu shows the exact
//! command to type (`sudo soos-cli …`) and runs nothing. An entry for the user's own account (the setup wizard) is not run
//! when the menu runs as root: the menu shows the command to type as the normal user instead.
//!
//! Only user-facing modes are entries: read-only checks and the setup wizard. Service and
//! locker modes (`soos-lights` without arguments, `soos-lockstatus --watch`, `--alarm-frame`)
//! stay reachable by `soos-cli lights …` / `soos-cli lockstatus …` and by the programs
//! themselves, never from the menu.

use crate::forward::Tool;
use crate::input::Key;

/// Who may run an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Privilege {
    /// Any user: the program itself refuses what the user may not see.
    AnyUser,
    /// Root only: run through `sudo` unless the menu runs as root; shown as a command without it.
    Root,
    /// The user's own account only, never root (the program refuses root): shown as a command
    /// to type as the normal user when the menu runs as root.
    User,
}

/// One menu entry: a subcommand of a forwarded tool with fixed arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// What the entry does, as shown.
    pub title: &'static str,
    /// The program it runs.
    pub tool: Tool,
    /// The arguments, exactly as passed to the program.
    pub args: &'static [&'static str],
    /// Who may run it.
    pub privilege: Privilege,
}

/// The menu, in display order: read-only checks first, then the root actions, then the setup
/// wizard.
pub const ENTRIES: [Entry; 13] = [
    Entry {
        title: "Daemon status",
        tool: Tool::Admin,
        args: &["status"],
        privilege: Privilege::AnyUser,
    },
    Entry {
        title: "Cameras",
        tool: Tool::Admin,
        args: &["camera", "list"],
        privilege: Privilege::AnyUser,
    },
    Entry {
        title: "PAM stack check",
        tool: Tool::Admin,
        args: &["pam", "check"],
        privilege: Privilege::AnyUser,
    },
    Entry {
        title: "Lost mode status",
        tool: Tool::Admin,
        args: &["lost-mode", "status"],
        privilege: Privilege::AnyUser,
    },
    Entry {
        title: "Recent daemon logs",
        tool: Tool::Admin,
        args: &["logs"],
        privilege: Privilege::AnyUser,
    },
    Entry {
        title: "Lock-screen scan state",
        tool: Tool::Lockstatus,
        args: &["--once"],
        privilege: Privilege::AnyUser,
    },
    Entry {
        title: "Alarm lights devices",
        tool: Tool::Lights,
        args: &["probe", "list"],
        privilege: Privilege::AnyUser,
    },
    Entry {
        title: "Proximity token status",
        tool: Tool::Admin,
        args: &["proximity", "status"],
        privilege: Privilege::Root,
    },
    Entry {
        title: "Security keys",
        tool: Tool::Admin,
        args: &["key", "list"],
        privilege: Privilege::Root,
    },
    Entry {
        title: "Enrol my face",
        tool: Tool::Enroll,
        args: &["enroll"],
        privilege: Privilege::Root,
    },
    Entry {
        title: "Verify my face",
        tool: Tool::Enroll,
        args: &["verify"],
        privilege: Privilege::Root,
    },
    Entry {
        title: "Enrolled users",
        tool: Tool::Enroll,
        args: &["list"],
        privilege: Privilege::Root,
    },
    Entry {
        title: "Setup wizard",
        tool: Tool::Setup,
        args: &["--setup-script", "scripts/setup.sh"],
        privilege: Privilege::User,
    },
];

/// The command an entry stands for: `soos-cli <subcommand> <args…>`.
pub fn command_line(entry: &Entry) -> String {
    let mut line = format!("soos-cli {}", entry.tool.subcommand());
    for arg in entry.args {
        line.push(' ');
        line.push_str(arg);
    }
    line
}

/// What the binary has to do after a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    /// Nothing; draw again.
    None,
    /// Run the tool with these arguments (forwarding rule), then call [`Menu::run_finished`].
    Run {
        /// The program.
        tool: Tool,
        /// Its arguments.
        args: Vec<String>,
    },
    /// Run the tool with these arguments through `sudo`, which asks for the password, then call
    /// [`Menu::run_finished`] or [`Menu::sudo_failed`].
    RunAsRoot {
        /// The program.
        tool: Tool,
        /// Its arguments.
        args: Vec<String>,
    },
    /// Leave the menu with this exit code.
    Quit(u8),
}

/// The menu state.
#[derive(Debug, Clone)]
pub struct Menu {
    selected: usize,
    is_root: bool,
    has_sudo: bool,
    notice: Option<String>,
    last_run: Option<usize>,
}

impl Menu {
    /// A menu on the first entry; `is_root` is the effective uid check of the binary.
    pub fn new(is_root: bool) -> Self {
        Self {
            selected: 0,
            is_root,
            has_sudo: false,
            notice: None,
            last_run: None,
        }
    }

    /// `sudo` is on this PC: root entries run through it.
    pub fn allow_sudo(&mut self) {
        self.has_sudo = true;
    }

    /// The selected entry index.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// True when the menu runs as root (root entries run).
    pub fn is_root(&self) -> bool {
        self.is_root
    }

    /// True when the chosen entry talks with the user while it runs: enrolment asks before it saves,
    /// and both tell the user how to stand in front of the camera.
    pub fn chosen_talks(&self) -> bool {
        ENTRIES.get(self.selected).is_some_and(|e| {
            e.tool == Tool::Enroll && matches!(e.args.first(), Some(&"enroll" | &"verify"))
        })
    }

    /// The text shown in place of the list, if any.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Takes the notice away; empty when there is none.
    pub fn take_notice(&mut self) -> String {
        self.notice.take().unwrap_or_default()
    }

    /// Handles one key.
    pub fn handle(&mut self, key: Key) -> MenuAction {
        match key {
            Key::Up => {
                self.selected = self.selected.saturating_sub(1);
                self.notice = None;
                MenuAction::None
            }
            Key::Down => {
                let last = ENTRIES.len().saturating_sub(1);
                self.selected = self.selected.saturating_add(1).min(last);
                self.notice = None;
                MenuAction::None
            }
            Key::Quit | Key::Char('q') => MenuAction::Quit(0),
            Key::Char(_) => MenuAction::None,
            // Back from the notice to the list.
            Key::Enter if self.notice.is_some() => {
                self.notice = None;
                MenuAction::None
            }
            Key::Enter => {
                let Some(entry) = ENTRIES.get(self.selected) else {
                    return MenuAction::None;
                };
                let args = entry.args.iter().map(|a| (*a).to_string()).collect();
                if entry.privilege == Privilege::Root && !self.is_root {
                    if self.has_sudo {
                        self.last_run = Some(self.selected);
                        return MenuAction::RunAsRoot {
                            tool: entry.tool,
                            args,
                        };
                    }
                    self.notice = Some(format!(
                        "Needs root. Run it yourself in a terminal: sudo {}",
                        command_line(entry)
                    ));
                    return MenuAction::None;
                }
                if entry.privilege == Privilege::User && self.is_root {
                    self.notice = Some(format!(
                        "Runs as your normal user, not as root. Leave this root menu and run: {}",
                        command_line(entry)
                    ));
                    return MenuAction::None;
                }
                self.notice = None;
                self.last_run = Some(self.selected);
                MenuAction::Run {
                    tool: entry.tool,
                    args,
                }
            }
        }
    }

    /// `sudo` did not give the rights, for `reason`: shows it with the command to type instead.
    pub fn sudo_failed(&mut self, reason: &str) {
        let command = ENTRIES.get(self.selected).map(command_line);
        self.notice = Some(format!(
            "{reason} You can also run it yourself in a terminal: sudo {}",
            command.unwrap_or_default()
        ));
    }

    /// Records how the last run ended (`None`: ended by a signal).
    pub fn run_finished(&mut self, code: Option<i32>) {
        let command = self
            .last_run
            .and_then(|i| ENTRIES.get(i))
            .map_or_else(|| "the command".to_string(), command_line);
        self.notice = Some(match code {
            Some(c) => format!("`{command}` ended with exit {c}."),
            None => format!("`{command}` was ended by a signal."),
        });
    }
}

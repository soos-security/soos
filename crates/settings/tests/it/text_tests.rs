//! Nothing that the old tour said or gave to copy is lost (DUI58).

use soos_settings::{entries, entry, Command, Entry, Value};

fn row(name: &str) -> &'static Entry {
    entry(name).unwrap()
}

/// The nine features of the tour of eleven pages: where each one went, what it does and what
/// turning it off changes. One sentence changed, as the design asks: "when you log in or unlock
/// the screen" is "when you unlock the screen", because no face opens the first session.
const FEATURES: [(&str, &str, &str); 9] = [
    (
        "flag.disabled",
        "soos checks your face with the camera when you unlock the screen. It is off for sudo, su \
         and polkit unless you turn it on with [auth] elevation = \"allow\" in \
         /etc/soos/daemon.toml. Your password always remains accepted as a fallback, and a failed \
         or unavailable check never blocks it. A per-service switch \
         (/etc/soos/<service>.disable) can still turn it off for one service.",
        "Off: soos stops checking faces everywhere; presence auto-unlock, phone unlock and the \
         phone camera view stop too, so only passwords unlock this PC.",
    ),
    (
        "arrival",
        "While your session is locked, soos-daemon looks for your face every few seconds and \
         unlocks the session when it is verified, without a keypress. It unlocks only after the \
         camera has seen the room empty in good light, and only for an account that turned it on \
         (soos-enroll presence on; accounts enrolled before this option existed keep it, newer \
         ones start with it off). The PC then opens whenever you are in front of it, even if you \
         did not mean to use it. Presence does not run your lock screen's own authentication \
         modules, a second factor included (a security key, a one-time code): none is asked for, \
         so keep presence off if your lock screen relies on one. Presence unlock stops if an \
         administrator arms lost mode.",
        "Off: the session stays locked until you unlock it yourself; face unlock at a prompt \
         keeps working.",
    ),
    (
        "unit.soos-remote",
        "A small service in your user session shows the lock state of this PC on your phone and \
         lets you lock it remotely. It listens only on a local socket that Tailscale publishes to \
         devices of your tailnet.",
        "Off: the service is stopped and disabled; the phone page is unreachable.",
    ),
    (
        "remote.allow_unlock",
        "Locking from the phone is always available while the companion runs. Unlocking from the \
         phone additionally needs a passkey check (Face ID, fingerprint or screen lock) every \
         time, and is refused while a security key mode requires the key.",
        "Off: the phone can still lock this PC, never unlock it.",
    ),
    (
        "remote.allow_funnel",
        "Tailscale Funnel makes the phone page reachable from the Internet without the VPN app on \
         the phone. Every action still needs your passkey, but the page is then exposed beyond \
         your tailnet.",
        "Off: requests from the Internet are refused with 403, so only devices signed in to your \
         tailnet can use the page; the public Funnel listener stays published until you run \
         tailscale funnel --https=443 off on this PC.",
    ),
    (
        "remote.push_notifications",
        "Failed password attempts on this PC are pushed to your phone as notifications. Alerts \
         carry the time, source, account and count, never the typed text.",
        "Off: no notification is sent; alerts remain visible on the phone page.",
    ),
    (
        "remote.camera_view",
        "You can watch the PC camera live from the phone, for a limited time and after a passkey \
         check per view. Nothing is recorded or stored.",
        "Off: the phone can no longer open the camera of this PC.",
    ),
    (
        "rule.network-lock",
        "Changing or disconnecting the Wi-Fi of this PC asks for an administrator password, so \
         whoever holds the PC cannot cut it off the network to silence the phone companion. \
         Connecting to known networks keeps working.",
        "Off: any local user can change the Wi-Fi again without a password; the optional \
         airplane-mode lock is removed as well.",
    ),
    (
        "remote.offline_alerts",
        "Your phone is told when this PC comes back online after being offline, with how long it \
         was away. It uses the push alerts, so those must stay on.",
        "Off: no offline history is recorded and no back-online notification is sent; push alerts \
         keep working.",
    ),
];

/// DUI58: what each of the nine features does, and what turning it off changes, is behind "More"
/// of its row, word for word.
#[test]
fn test_dui58_the_texts_of_the_nine_features_are_behind_more() {
    for (name, does, off) in FEATURES {
        let more = row(name).more;
        assert!(more.contains(&does), "{name}: what it does");
        assert!(more.contains(&off), "{name}: what off changes");
    }
}

/// DUI58: what the five phone features need, as the tour said it with their command.
#[test]
fn test_dui58_what_the_phone_features_need_is_behind_more() {
    for (name, needs) in [
        (
            "remote.allow_unlock",
            "It needs `rp_id` and a registered passkey.",
        ),
        (
            "remote.allow_funnel",
            "It needs `rp_id` and the Tailscale Funnel policy of your tailnet.",
        ),
        (
            "remote.push_notifications",
            "It needs `password_alerts = true`, `rp_id` and the soos-push-sender system service.",
        ),
        (
            "remote.camera_view",
            "It needs `rp_id`, and [preview] of /etc/soos/daemon.toml must allow your uid and \
             `remote_view` (administrator change).",
        ),
        (
            "remote.offline_alerts",
            "It needs `push_notifications = true` (soos-remote refuses offline alerts without \
             push alerts).",
        ),
    ] {
        assert!(row(name).more.contains(&needs), "{name}");
    }
}

/// DUI58: the commands of the tour, letter for letter: one of its lines is the sentence and the
/// line to copy put together.
#[test]
fn test_dui58_the_commands_of_the_tour_are_still_there() {
    let by_hand = |name: &str, on: bool| {
        let by_hand = row(name).by_hand(&Value::Switch(on)).unwrap();
        format!("{} {}", by_hand.say, by_hand.run)
    };
    for key in [
        "allow_unlock",
        "allow_funnel",
        "push_notifications",
        "camera_view",
        "offline_alerts",
    ] {
        for on in [true, false] {
            assert_eq!(
                by_hand(&format!("remote.{key}"), on),
                format!(
                    "Set `{key} = {on}` in ~/.config/soos/remote.toml, then run: systemctl --user \
                     restart soos-remote.service"
                )
            );
        }
    }
    assert_eq!(
        by_hand("presence.enabled", true),
        "As root, set `enabled = true` under [presence] in /etc/soos/daemon.toml, then run: sudo \
         systemctl restart soos-daemon.service"
    );
    assert_eq!(
        row("arrival").note("the flag file is there"),
        Some("Also remove /etc/soos/presence.disable.")
    );

    let one_line = |command: &Command| format!("{} {}", command.say, command.lines.join("\n"));
    let commands =
        |name: &str| -> Vec<String> { row(name).commands.iter().map(one_line).collect() };
    assert!(commands("remote.camera_view").contains(
        &"As root, set `enabled = true`, `remote_view = true` and your uid in `allowed_uids` under \
          [preview] in /etc/soos/daemon.toml, then run: sudo systemctl restart soos-daemon.service"
            .to_owned()
    ));
    for verb in ["enable", "disable"] {
        assert!(commands("unit.soos-remote").contains(&format!(
            "Run as your own user (not root): systemctl --user {verb} --now soos-remote.service"
        )));
    }

    let lines = |command: &Command| command.lines.join("\n");
    let off = row("remote.allow_funnel")
        .commands
        .iter()
        .find(|command| command.turns == Some(false))
        .unwrap();
    assert_eq!(
        lines(off),
        "tailscale funnel --https=443 off\n\
         # if tailscale serve status no longer lists the companion socket:\n\
         tailscale serve --bg unix:$XDG_RUNTIME_DIR/soos-remote/remote.sock"
    );
    let wifi: Vec<String> = row("rule.network-lock")
        .commands
        .iter()
        .map(lines)
        .collect();
    assert_eq!(
        wifi,
        [
            "sudo soos-admin network-lock install --rfkill",
            "sudo soos-admin network-lock install",
        ]
    );
    let masked = row("unit.soos-remote")
        .needs
        .iter()
        .find(|need| need.missing == "The unit is masked, so it cannot start.")
        .and_then(|need| need.command)
        .unwrap();
    assert_eq!(
        lines(masked),
        "systemctl --user unmask soos-remote.service && systemctl --user enable --now \
         soos-remote.service"
    );
    let installed = row("unit.soos-remote").needs[0].command.unwrap();
    assert_eq!(
        installed.say,
        "The phone companion is not installed for this user (scripts/install_remote.sh, \
         Docs/REMOTE_COMPANION.md)."
    );
}

/// DUI58: how to write a value by hand names the key, its table and the real file, and the app
/// never tells the person to write what it does not offer.
#[test]
fn test_dui58_a_value_by_hand_names_its_key_and_its_file() {
    for (name, value, say, run) in [
        (
            "pipeline.thresholds.match_threshold",
            Value::Number(55),
            "As root, set `match_threshold = 0.55` under [pipeline.thresholds] in \
             /etc/soos/daemon.toml, then run:",
            "sudo systemctl restart soos-daemon.service",
        ),
        (
            "log_level",
            Value::Word("warn"),
            "As root, set `log_level = \"warn\"` at the top of /etc/soos/daemon.toml, then run:",
            "sudo systemctl restart soos-daemon.service",
        ),
        (
            "remote.device_bound_actions",
            Value::Word("both"),
            "Set `device_bound_actions = [\"unlock\", \"camera\"]` in \
             ~/.config/soos/remote.toml, then run:",
            "systemctl --user restart soos-remote.service",
        ),
        (
            "lights.keyboard_backlight.pattern",
            Value::Word("steady"),
            "Set `pattern = \"steady\"` under [keyboard_backlight] in ~/.config/soos/lights.toml, \
             then run:",
            "systemctl --user restart soos-lights.service",
        ),
    ] {
        let by_hand = row(name).by_hand(&value).unwrap();
        assert_eq!((by_hand.say.as_str(), by_hand.run), (say, run));
    }
    let threshold = row("pipeline.thresholds.match_threshold");
    assert_eq!(threshold.by_hand(&Value::Number(30)), None);
    assert_eq!(row("flag.disabled").by_hand(&Value::Switch(true)), None);
}

/// DUI58: a line written by hand beside the marked block of a command makes that command refuse
/// the file, so these rows give the command and never a line.
#[test]
fn test_dui58_a_row_that_only_a_command_writes_gives_the_command() {
    let on = Value::Switch(true);
    let setup = "./scripts/setup.sh --only-phase presence --key-unlock ";
    for (name, value, command) in [
        (
            "presence.absence_lock",
            &on,
            "sudo soos-admin absence-lock on",
        ),
        (
            "presence.absence_lock_delay_s",
            &Value::Number(12),
            "sudo soos-admin absence-lock on --delay-s <seconds>",
        ),
        ("presence.sonar_enabled", &on, "sudo soos-admin sonar on"),
        (
            "presence.sonar_max_unconfirmed_s",
            &Value::Number(30),
            "sudo soos-admin sonar on --max-unconfirmed-s <seconds>",
        ),
        (
            "hwkey.mode",
            &Value::Word("fallback"),
            &format!("{setup}<mode>"),
        ),
        (
            "hwkey.plain_stick",
            &on,
            &format!("{setup}key_and_face --key-plain-stick on"),
        ),
    ] {
        let row = row(name);
        assert!(row.written(value).is_some(), "{name}");
        assert_eq!(row.by_hand(value), None, "{name}");
        let mut lines = row.commands.iter().flat_map(|command| command.lines);
        assert!(lines.any(|line| *line == command), "{name}: {command}");
    }
}

/// DUI58: a text that the person typed is written as one TOML string, whatever it holds.
#[test]
fn test_dui58_a_typed_text_stays_one_text() {
    let contact = row("lost_mode.lock_screen_contact");
    for text in [
        "",
        "+33 6 12 34 56 78",
        "me@example.org",
        "a \"b\" \\ 'c' #",
    ] {
        let written = contact.written(&Value::Text(text.to_owned())).unwrap();
        let file: toml::Table = format!("contact = {written}").parse().unwrap();
        assert_eq!(file["contact"].as_str(), Some(text));
        assert_eq!(file.len(), 1);
    }
    for refused in ["a\nb = 1", "<b>", "\u{202e}", &"x".repeat(65)] {
        assert_eq!(contact.written(&Value::Text(refused.to_owned())), None);
    }
}

/// DUI58: no line to copy holds more than one line, none of them is empty, and each says what to
/// do with it.
#[test]
fn test_dui58_every_command_is_whole() {
    let mut commands: Vec<&Command> = Vec::new();
    for row in entries() {
        commands.extend(row.commands);
        commands.extend(row.needs.iter().filter_map(|need| need.command));
    }
    assert!(commands.len() > 30);
    for command in commands {
        assert!(!command.say.is_empty() && !command.lines.is_empty());
        for line in command.lines {
            assert!(!line.trim().is_empty() && !line.contains('\n'), "{line}");
        }
    }
}

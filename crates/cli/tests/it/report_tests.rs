//! SCM6–SCM7: what a program writes is not trusted: it is cleaned and bounded before it reaches
//! the screen, then wrapped; `LiveText` places it on the page while the program runs.

use soos_cli::report::{clean, Captured, LiveText, Report, MAX_CAPTURE};

#[test]
fn test_scm6_no_control_character_reaches_the_screen() {
    let raw = "a\x1b[2Jb\x1b]0;title\x07c\r\n\td\u{202e}e\u{9b}31mf\u{200b}\u{feff}g\x08h\u{61c}";
    let text = clean(raw);
    assert!(
        text.chars().all(|c| c == '\n' || !c.is_control()),
        "{text:?}"
    );
    for hidden in ['\u{202e}', '\u{200b}', '\u{feff}', '\u{61c}', '\u{9b}'] {
        assert!(!text.contains(hidden), "{text:?}");
    }
    assert!(text.contains("\n    d"), "a tab is spaces: {text:?}");
    assert_eq!(clean("é — ok\n"), "é — ok\n");
}

#[test]
fn test_scm6_the_frame_of_a_report_is_dropped() {
    let raw = "====================\n    SOOS REPORT\n====================\nUnit: up\n--------------------\nHealth: GOOD\n====================\nLast: off\n";
    let report = Report::new("Status", String::new(), true, raw);
    let rows: Vec<String> = report.rows(70).iter().map(|r| r.text()).collect();
    assert_eq!(rows, ["Unit: up", "", "Health: GOOD", "", "Last: off"]);
}

#[test]
fn test_scm6_long_lines_wrap_and_lose_nothing() {
    let raw = format!("{}\n", "0123456789".repeat(20));
    let report = Report::new("Logs", String::new(), true, &raw);
    let rows = report.rows(40);
    assert!(rows.len() >= 5);
    for row in &rows {
        assert!(row.text().chars().count() <= 40, "{:?}", row.text());
    }
    let joined: String = rows.iter().map(|r| r.text().trim().to_string()).collect();
    assert_eq!(joined, raw.trim());
}

#[test]
fn test_scm6_the_capture_is_bounded_and_keeps_split_characters() {
    let mut captured = Captured::default();
    assert_eq!(captured.push(&[b'a', 0xc3]), "a");
    assert_eq!(captured.push(&[0xa9, b'\n']), "é\n");
    assert_eq!(captured.push(&[0xff, b'b']), "\u{fffd}b");
    let block = vec![b'x'; 64 * 1024];
    for _ in 0..10 {
        let _ = captured.push(&block);
    }
    assert!(captured.text().len() <= MAX_CAPTURE + 200);
    assert!(captured.text().ends_with("(the rest is not shown)\n"));
}

#[test]
fn test_scm7_live_text_stays_in_its_column_and_width() {
    let mut live = LiveText::new(4, 10);
    let out = live.feed("abc\n0123456789XY", false);
    // Column 5 (from 1) starts every row, the long line is cut at 10.
    assert_eq!(out, "\x1b[5Gabc\r\n\x1b[5G0123456789\r\n\x1b[5GXY");
    // The line goes on where it was.
    assert_eq!(live.feed("Z\n", false), "Z\r\n");
}

#[test]
fn test_scm7_an_answer_ends_the_line_of_its_question() {
    let mut live = LiveText::new(2, 40);
    assert_eq!(live.feed("Save? [y/N]: ", false), "\x1b[3GSave? [y/N]: ");
    // The user typed `y` and Enter: the terminal moved to the next row by itself.
    assert_eq!(live.feed("Saved\n", true), "\x1b[3GSaved\r\n");
}

/// The largest text costs a linear work, whatever it holds: a picture is drawn ten times a second.
#[test]
fn test_scm6_the_largest_text_does_not_hold_the_menu() {
    for text in ["\n".repeat(MAX_CAPTURE), "x".repeat(MAX_CAPTURE)] {
        let start = std::time::Instant::now();
        let report = Report::new("Logs", String::new(), true, &text);
        assert!(!report.rows(76).is_empty());
        assert!(start.elapsed().as_millis() < 2000, "{:?}", start.elapsed());
    }
}

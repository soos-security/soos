//! STW20: the wizard's key input ends on a closed or failing terminal instead of spinning, reads
//! only on request (never while the setup script owns the terminal) and maps raw-mode bytes to
//! keys. Regression of a hung-up `soos-setup` spinning at full CPU for hours.

use std::io::{self, Read};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use soos_setup_tui::input::{parse_keys, KeyReader, Poll, EXIT_HANGUP, MAX_INTERRUPTED_READS};
use soos_setup_tui::wizard::Key;

/// A reader that counts its reads and answers each with `answer`.
struct Scripted<F: FnMut() -> io::Result<Vec<u8>>> {
    reads: Arc<AtomicUsize>,
    answer: F,
}

impl<F: FnMut() -> io::Result<Vec<u8>>> Read for Scripted<F> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let bytes = (self.answer)()?;
        let n = bytes.len().min(buf.len());
        buf[..n].copy_from_slice(&bytes[..n]);
        Ok(n)
    }
}

fn scripted<F>(answer: F) -> (KeyReader, Arc<AtomicUsize>)
where
    F: FnMut() -> io::Result<Vec<u8>> + Send + 'static,
{
    let reads = Arc::new(AtomicUsize::new(0));
    let reader = Scripted {
        reads: Arc::clone(&reads),
        answer,
    };
    (KeyReader::spawn(reader).unwrap(), reads)
}

/// Polls until the reader reports something other than `Idle`, within a bounded time.
fn settle(keys: &mut KeyReader) -> Poll {
    let start = Instant::now();
    loop {
        match keys.next(Duration::from_millis(50)) {
            Poll::Idle => assert!(
                start.elapsed() < Duration::from_secs(5),
                "the input never settled"
            ),
            other => return other,
        }
    }
}

/// STW20: end of file (a hung-up terminal reads 0 bytes) closes the input once: one read, no
/// retry, and every later call answers `Closed` at once.
#[test]
fn test_stw20_end_of_file_closes_without_spinning() {
    assert_eq!(EXIT_HANGUP, 129);
    let (mut keys, reads) = scripted(|| Ok(Vec::new()));
    assert_eq!(settle(&mut keys), Poll::Closed);
    let start = Instant::now();
    for _ in 0..1000 {
        assert_eq!(keys.next(Duration::from_secs(1)), Poll::Closed);
    }
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "Closed is immediate"
    );
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(reads.load(Ordering::SeqCst), 1, "exactly one read: no spin");
    assert!(!keys.pending());
}

/// STW20: a read error (EIO of a hung-up terminal) closes the input once.
#[test]
fn test_stw20_read_error_closes_without_spinning() {
    let (mut keys, reads) = scripted(|| Err(io::Error::from_raw_os_error(5)));
    assert_eq!(settle(&mut keys), Poll::Closed);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

/// STW20: interrupted reads are retried, but a bounded number of times.
#[test]
fn test_stw20_interrupted_reads_are_bounded() {
    let (mut keys, reads) = scripted(|| Err(io::ErrorKind::Interrupted.into()));
    assert_eq!(settle(&mut keys), Poll::Closed);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        reads.load(Ordering::SeqCst),
        usize::try_from(MAX_INTERRUPTED_READS).unwrap()
    );
}

/// STW20: one read per request: a blocked read stays the only one while the wizard waits, and
/// after keys are returned nothing reads ahead (the setup script gets the terminal's input).
#[test]
fn test_stw20_reads_only_on_request() {
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let (mut keys, reads) = scripted(move || Ok(rx.recv().unwrap_or_default()));
    for _ in 0..5 {
        assert_eq!(keys.next(Duration::from_millis(20)), Poll::Idle);
    }
    assert!(keys.pending());
    assert_eq!(reads.load(Ordering::SeqCst), 1, "one pending read only");
    tx.send(b"\r".to_vec()).unwrap();
    assert_eq!(settle(&mut keys), Poll::Keys(vec![Key::Enter]));
    assert!(!keys.pending(), "no read ahead after keys are returned");
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    // The terminal goes away while the wizard waits on a question: closed, bounded.
    drop(tx);
    assert_eq!(settle(&mut keys), Poll::Closed);
}

/// STW20: raw-mode bytes map to the wizard's keys.
#[test]
fn test_stw20_raw_bytes_map_to_keys() {
    assert_eq!(
        parse_keys(b"\x1b[A\x1bOB\x1b[Z\t\r\n\n\x7f\x08\x03\x04ab@"),
        [
            Key::Up,
            Key::Down,
            Key::Up,
            Key::Down,
            Key::Enter,
            Key::Enter,
            Key::Backspace,
            Key::Backspace,
            Key::Quit,
            Key::Quit,
            Key::Char('a'),
            Key::Char('b'),
            Key::Char('@'),
        ]
    );
    assert_eq!(parse_keys(b"\x1b"), [Key::Back], "a lone Esc goes back");
    assert_eq!(parse_keys(b"\x1bq"), [Key::Back, Key::Char('q')]);
    assert_eq!(
        parse_keys(b"\x1b[1;5C\x1b[15~x"),
        [Key::Char('x')],
        "other sequences are ignored"
    );
    assert_eq!(
        parse_keys("\u{e9}\x01\x1b[".as_bytes()),
        [],
        "non-ASCII, other controls and a cut sequence are ignored"
    );
    assert_eq!(parse_keys(b""), []);
}

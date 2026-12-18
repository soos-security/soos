//! SCL5: the menu's keys from the bytes of a raw-mode terminal, and the reader that ends on a
//! closed input instead of spinning (the `soos-setup` input design, GitHub #707).

use std::io::{self, Read};
use std::time::Duration;

use soos_cli::input::{parse_keys, Key, KeyReader, Poll};

#[test]
fn test_scl5_parse_keys() {
    assert_eq!(parse_keys(b"\x1b[A\x1bOB"), vec![Key::Up, Key::Down]);
    assert_eq!(parse_keys(b"\x1b[Z\t"), vec![Key::Up, Key::Down]);
    assert_eq!(parse_keys(b"\r\n\n"), vec![Key::Enter, Key::Enter]);
    assert_eq!(
        parse_keys(b"\x03\x04\x1b"),
        vec![Key::Quit, Key::Quit, Key::Quit]
    );
    assert_eq!(parse_keys(b"kq"), vec![Key::Char('k'), Key::Char('q')]);
    // Other escape sequences, control bytes and non-ASCII bytes are ignored.
    assert_eq!(parse_keys(b"\x1b[1;5C\x01\xc3\xa9"), Vec::<Key>::new());
}

#[test]
fn test_scl5_reader_reports_keys_then_closed_once() {
    let mut reader = KeyReader::spawn(io::Cursor::new(b"\r".to_vec())).expect("spawn");
    assert_eq!(
        reader.next(Duration::from_secs(5)),
        Poll::Keys(vec![Key::Enter])
    );
    assert_eq!(reader.next(Duration::from_secs(5)), Poll::Closed);
    assert_eq!(reader.next(Duration::from_secs(5)), Poll::Closed);
}

struct Failing;

impl Read for Failing {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::BrokenPipe))
    }
}

struct Interrupted;

impl Read for Interrupted {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::Interrupted))
    }
}

#[test]
fn test_scl5_reader_ends_on_errors_and_endless_interrupts() {
    let mut failing = KeyReader::spawn(Failing).expect("spawn");
    assert_eq!(failing.next(Duration::from_secs(5)), Poll::Closed);
    let mut interrupted = KeyReader::spawn(Interrupted).expect("spawn");
    assert_eq!(interrupted.next(Duration::from_secs(5)), Poll::Closed);
}

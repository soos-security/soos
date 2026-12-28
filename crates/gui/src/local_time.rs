//! Dates on the clock of this PC.
//!
//! The workspace has no library for time zones and the one of the C library is out of reach of safe
//! Rust, so the zone file of the system is read instead. Where it does not say the hour, a date is given in
//! UTC and says so: a date on screen is never an hour off without a word.

use std::io::{ErrorKind, Read};
use std::path::Path;

/// The zone of the system (TZif, RFC 8536).
pub const ZONE_FILE: &str = "/etc/localtime";
/// Most that is read of it: the largest zone there is takes 4 KB.
const MAX_ZONE_BYTES: u64 = 64 * 1024;

const DAY_S: i64 = 86_400;

/// How far the clock of this PC is ahead of UTC, now and in the past. The default is a clock that
/// is in UTC.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Zone {
    /// From this second on, this many seconds ahead; in the order of time.
    changes: Vec<(i64, i64)>,
    /// From this second on, it is not known.
    unknown: Option<i64>,
}

/// A minute on the clock of this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    /// Days since 1 January 1970.
    pub number: i64,
    /// Whether it is on the clock of this PC. If that is not known it is in UTC, and says so.
    pub local: bool,
    /// Seconds since midnight.
    second: i64,
}

/// Takes the next `count` pieces of `size` bytes off `file`.
fn take<'a>(file: &mut &'a [u8], count: usize, size: usize) -> Option<&'a [u8]> {
    let (piece, rest) = file.split_at_checked(count.checked_mul(size)?)?;
    *file = rest;
    Some(piece)
}

/// The six counts of a header: UTC marks, standard marks, leap seconds, changes, kinds, letters.
fn header(file: &mut &[u8]) -> Option<[usize; 6]> {
    let (mark, counts) = take(file, 1, 44)?.split_at_checked(20)?;
    // From the second version on, the times are 64 bits wide.
    let known = mark.starts_with(b"TZif") && mark.get(4).is_some_and(|version| *version >= b'2');
    let mut out = [0; 6];
    for (count, bytes) in out.iter_mut().zip(counts.as_chunks().0) {
        *count = usize::try_from(u32::from_be_bytes(*bytes)).ok()?;
    }
    known.then_some(out)
}

impl Zone {
    /// The zone of the file at `path`, which is [`ZONE_FILE`] for this PC.
    pub fn read(path: impl AsRef<Path>) -> Self {
        let mut bytes = Vec::new();
        let read = std::fs::File::open(path)
            .and_then(|file| file.take(MAX_ZONE_BYTES).read_to_end(&mut bytes));
        let zone = match read {
            // Without this file the clock of the system is in UTC (localtime(5)).
            Err(e) if e.kind() == ErrorKind::NotFound => Some(Self::default()),
            read => read.ok().and_then(|_| Self::parse(&bytes)),
        };
        zone.unwrap_or_else(|| {
            tracing::warn!("the time zone of this PC could not be read: dates are in UTC");
            Self {
                unknown: Some(i64::MIN),
                ..Self::default()
            }
        })
    }

    /// Reads the content of a zone file; `None` when it is not one.
    pub fn parse(mut file: &[u8]) -> Option<Self> {
        let file = &mut file;
        // The first half repeats the second one with times of 32 bits.
        let [utc, standard, leaps, changes, kinds, letters] = header(file)?;
        let first = [
            (changes, 5),
            (kinds, 6),
            (letters, 1),
            (leaps, 8),
            (standard, 1),
            (utc, 1),
        ];
        for (count, size) in first {
            take(file, count, size)?;
        }
        let [utc, standard, leaps, changes, kinds, letters] = header(file)?;
        let times = take(file, changes, 8)?;
        let kind_of = take(file, changes, 1)?;
        let kinds = take(file, kinds, 6)?.as_chunks::<6>().0;
        for (count, size) in [(letters, 1), (leaps, 12), (standard, 1), (utc, 1)] {
            take(file, count, size)?;
        }
        let ahead = |kind: u8| {
            let [a, b, c, d, ..] = *kinds.get(usize::from(kind))?;
            Some(i64::from(i32::from_be_bytes([a, b, c, d])))
        };
        // Before the first change the first kind holds.
        let mut out = vec![(i64::MIN, ahead(0)?)];
        for (time, kind) in times.as_chunks().0.iter().zip(kind_of) {
            out.push((i64::from_be_bytes(*time), ahead(*kind)?));
        }
        // shortcut: the rule for the years after the last change (a comma in the last line) is not
        // read, so these dates are in UTC. The files of the distributions list every change up to
        // 2037; read the rule when one of them ships files that stop earlier (`zic -b slim`).
        let rule = file.strip_prefix(b"\n")?.strip_suffix(b"\n")?;
        let last = out.last()?.0;
        Some(Self {
            changes: out,
            unknown: rule.contains(&b',').then_some(last),
        })
    }

    /// Seconds ahead of UTC at `at`.
    fn ahead(&self, at: i64) -> Option<i64> {
        let change = self.changes.iter().rfind(|(from, _)| *from <= at);
        let known = self.unknown.is_none_or(|from| at < from);
        known.then_some(change.map_or(0, |(_, ahead)| *ahead))
    }

    /// The minute of `at`, in seconds since 1970.
    pub fn date(&self, at: u64) -> Date {
        let at = i64::try_from(at).unwrap_or(i64::MAX);
        let ahead = self.ahead(at);
        let here = at.saturating_add(ahead.unwrap_or(0));
        Date {
            number: here.div_euclid(DAY_S),
            local: ahead.is_some(),
            second: here.rem_euclid(DAY_S),
        }
    }
}

impl Date {
    /// "24 Dec 2026".
    pub fn day(&self) -> String {
        format!("{}{}", self.civil(), self.mark())
    }

    /// "24 Dec 2026, 09:12".
    pub fn minute(&self) -> String {
        let (hour, minute) = (self.second / 3600, self.second % 3600 / 60);
        format!("{}, {hour:02}:{minute:02}{}", self.civil(), self.mark())
    }

    fn mark(&self) -> &'static str {
        if self.local {
            ""
        } else {
            " UTC"
        }
    }

    /// Day, month and year (H. Hinnant, "chrono-Compatible Low-Level Date Algorithms").
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "a day number is i64::MAX seconds / 86,400 at most: far from the ends of i64"
    )]
    fn civil(&self) -> String {
        const MONTHS: [&str; 12] = [
            "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec", "Jan", "Feb",
        ];
        // Days since 1 March of the year 0; the leap day is the last one of such a year.
        let days = self.number + 719_468;
        let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
        let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let month = (5 * day + 2) / 153;
        let day = day - (153 * month + 2) / 5 + 1;
        let year = era * 400 + year + i64::from(month >= 10);
        let name = usize::try_from(month).ok().and_then(|m| MONTHS.get(m));
        format!("{day} {} {year}", name.unwrap_or(&""))
    }
}

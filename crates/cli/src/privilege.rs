//! The effective uid of the menu. An unreadable uid counts as not root: root entries then
//! go through `sudo`, or are only shown without it.

/// The effective uid: the second field of the `Uid:` line of `/proc/self/status`.
pub fn effective_uid_from_status(text: &str) -> Option<u32> {
    let line = text.lines().find_map(|l| l.strip_prefix("Uid:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

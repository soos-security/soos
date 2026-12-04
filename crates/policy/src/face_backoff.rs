//! Escalating per-UID face back-off driven by presentation-attack (spoof) vetoes only
//! (security review 2026-11-10, GitHub #507 / DDEC-01).
//!
//! Clock domain: **`CLOCK_REALTIME` nanoseconds** (`now_unix_ns`), because the state must
//! survive a reboot, which `CLOCK_MONOTONIC` cannot express. The crate stays clockless: every
//! entry point takes `now_unix_ns` from the caller.

use std::collections::BTreeMap;

/// Magic + version line of the persisted state format (§5).
const MAGIC_LINE: &str = "soos-face-backoff 1";

/// Tuning of the escalating per-UID face back-off (security review 2026-11-10, #507 DDEC-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceBackoffConfig {
    /// Spoof vetoes that cost no cool-down at all. `0` escalates from the first veto.
    pub free_vetoes: u32,
    /// Cool-down applied to the first charged veto, in nanoseconds. `0` disables the
    /// back-off entirely (every gate answers `Allowed`); the daemon refuses that value in
    /// its config validation unless `free_vetoes` is also meaningless.
    pub base_cooldown_ns: u64,
    /// Upper bound of one cool-down, in nanoseconds (the escalation doubles until it
    /// reaches it).
    pub max_cooldown_ns: u64,
    /// Quiet period after which the veto counter of a UID is forgotten, in nanoseconds.
    /// `u64::MAX` means "never forget" (the daemon config validation refuses `0`: it is a
    /// lockout risk).
    pub decay_ns: u64,
    /// Maximum number of UIDs tracked at once; the least recently updated entry that is
    /// not currently cooling down is evicted (see `FaceBackoff::record_veto`).
    pub max_tracked_uids: usize,
}

impl FaceBackoffConfig {
    /// Spoof vetoes that cost no cool-down at all (default: 3).
    pub const DEFAULT_FREE_VETOES: u32 = 3;
    /// Cool-down applied to the first charged veto (default: 30 s).
    pub const DEFAULT_BASE_COOLDOWN_NS: u64 = 30_000_000_000;
    /// Upper bound of one cool-down (default: 15 min).
    pub const DEFAULT_MAX_COOLDOWN_NS: u64 = 900_000_000_000;
    /// Quiet period after which the veto counter of a UID is forgotten (default: 1 h).
    pub const DEFAULT_DECAY_NS: u64 = 3_600_000_000_000;
    /// Maximum number of UIDs tracked at once (default: 1024).
    pub const DEFAULT_MAX_TRACKED_UIDS: usize = 1024;
    /// Charged spoof vetoes (vetoes beyond `free_vetoes`) after which a UID leaves the
    /// time-bounded cool-down ladder for the terminal "password required" state (default: 7,
    /// so the 10th veto with the default 3 free ones; owner ruling of 2026-12-03 on #507).
    /// Not a field of [`FaceBackoffConfig`]; applied with
    /// [`FaceBackoff::with_password_required_after`].
    pub const DEFAULT_PASSWORD_REQUIRED_VETOES: u32 = 7;
}

impl Default for FaceBackoffConfig {
    fn default() -> Self {
        Self {
            free_vetoes: Self::DEFAULT_FREE_VETOES,
            base_cooldown_ns: Self::DEFAULT_BASE_COOLDOWN_NS,
            max_cooldown_ns: Self::DEFAULT_MAX_COOLDOWN_NS,
            decay_ns: Self::DEFAULT_DECAY_NS,
            max_tracked_uids: Self::DEFAULT_MAX_TRACKED_UIDS,
        }
    }
}

/// Decision of the back-off gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackoffDecision {
    /// Face verification may run.
    Allowed,
    /// Face verification is in a cool-down; `retry_after_ns` is the remaining wait
    /// (saturating, never larger than `max_cooldown_ns`).
    CoolingDown { retry_after_ns: u64, vetoes: u32 },
}

/// Persisted state of one UID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceBackoffEntry {
    /// Spoof vetoes counted since the last decay.
    pub vetoes: u32,
    /// `CLOCK_REALTIME` nanoseconds of the last counted veto.
    pub last_veto_unix_ns: u64,
    /// `CLOCK_REALTIME` nanoseconds at which the current cool-down ends (`0`: none).
    pub cooldown_until_unix_ns: u64,
}

/// Per-UID escalating back-off driven by presentation-attack vetoes only.
///
/// Counts **spoof vetoes**, never non-matches, no-face captures or empty-room presence
/// scans: a passer-by, an empty room and the owner's own failed match can never arm it
/// (fix-design caveat `G202-01`). The escalation is a time-bounded cool-down ladder that
/// expires by itself; only when [`Self::with_password_required_after`] is set does it end in
/// a terminal "password required" state that only [`Self::reset_uid`] clears (the daemon
/// calls it for a root peer's `PasswordSucceeded` event and nowhere else, so no
/// unprivileged peer can forge a reset). The password path is never touched.
#[derive(Debug, Clone)]
pub struct FaceBackoff {
    config: FaceBackoffConfig,
    entries: BTreeMap<u32, FaceBackoffEntry>,
    /// Charged vetoes after which a UID needs a password (`None`: never; the bounded ladder
    /// only). See [`Self::with_password_required_after`].
    password_required_after: Option<u32>,
}

/// `cooldown_until_unix_ns` marker of the terminal "password required" state: a cool-down
/// that never ends by itself.
const PASSWORD_REQUIRED_UNTIL: u64 = u64::MAX;

impl FaceBackoff {
    /// Constructs a new, empty back-off. `max_cooldown_ns` smaller than `base_cooldown_ns`
    /// is clamped up to `base_cooldown_ns` (a smaller value would make the escalation
    /// shrink instead of grow).
    #[must_use]
    pub fn new(config: FaceBackoffConfig) -> Self {
        let mut config = config;
        if config.max_cooldown_ns < config.base_cooldown_ns {
            config.max_cooldown_ns = config.base_cooldown_ns;
        }
        Self {
            config,
            entries: BTreeMap::new(),
            password_required_after: None,
        }
    }

    /// Enables the terminal "password required" state (owner ruling of 2026-12-03 on #507):
    /// once a UID has `charged_vetoes` charged spoof vetoes (vetoes beyond `free_vetoes`), face
    /// stays refused for it with no expiry and no decay until [`Self::reset_uid`]. The
    /// escalation ladder before that point is unchanged. `0` disables the state again and
    /// drops every terminal entry already loaded (an operator who turns the feature off must
    /// not stay locked out by a stale file).
    ///
    /// Only spoof vetoes ever reach this type (caveat `G202-01`), and the reset is the
    /// caller's to authorize: the daemon accepts it only from a root peer after a real
    /// password success.
    #[must_use]
    pub fn with_password_required_after(mut self, charged_vetoes: u32) -> Self {
        if charged_vetoes == 0 {
            self.password_required_after = None;
            self.entries
                .retain(|_, entry| entry.cooldown_until_unix_ns != PASSWORD_REQUIRED_UNTIL);
        } else {
            self.password_required_after = Some(charged_vetoes);
        }
        self
    }

    /// Whether `uid` is in the terminal "password required" state (see
    /// [`Self::with_password_required_after`]).
    #[must_use]
    pub fn password_required(&self, uid: u32, now_unix_ns: u64) -> bool {
        self.entry(uid, now_unix_ns)
            .is_some_and(|entry| entry.cooldown_until_unix_ns == PASSWORD_REQUIRED_UNTIL)
    }

    /// Access the (possibly clamped, see [`Self::new`]) configuration.
    #[must_use]
    pub const fn config(&self) -> &FaceBackoffConfig {
        &self.config
    }

    /// Number of UIDs currently tracked (physical map size; a decayed-but-not-pruned entry
    /// still counts until [`Self::prune`] removes it).
    #[must_use]
    pub fn tracked_uids(&self) -> usize {
        self.entries.len()
    }

    /// Whether `entry`'s last veto is older than `decay_ns` as of `now_unix_ns` (strictly
    /// older: an elapsed time exactly equal to `decay_ns` is not yet decayed, so
    /// `decay_ns == u64::MAX` can never be reached by any finite elapsed time).
    /// A terminal "password required" entry never decays: only a reset ends it.
    fn is_decayed(&self, entry: &FaceBackoffEntry, now_unix_ns: u64) -> bool {
        entry.cooldown_until_unix_ns != PASSWORD_REQUIRED_UNTIL
            && now_unix_ns.saturating_sub(entry.last_veto_unix_ns) > self.config.decay_ns
    }

    /// Current entry of a UID, decay applied (a physically present but decayed entry reads
    /// as absent).
    #[must_use]
    pub fn entry(&self, uid: u32, now_unix_ns: u64) -> Option<FaceBackoffEntry> {
        let entry = self.entries.get(&uid)?;
        if self.is_decayed(entry, now_unix_ns) {
            None
        } else {
            Some(*entry)
        }
    }

    /// Gate consulted before any camera or vision work.
    #[must_use]
    pub fn check(&self, uid: u32, now_unix_ns: u64) -> BackoffDecision {
        let Some(entry) = self.entry(uid, now_unix_ns) else {
            return BackoffDecision::Allowed;
        };
        if entry.cooldown_until_unix_ns > now_unix_ns {
            let retry_after_ns = entry
                .cooldown_until_unix_ns
                .saturating_sub(now_unix_ns)
                .min(self.config.max_cooldown_ns);
            BackoffDecision::CoolingDown {
                retry_after_ns,
                vetoes: entry.vetoes,
            }
        } else {
            BackoffDecision::Allowed
        }
    }

    /// Records one presentation-attack veto and returns the resulting cool-down.
    ///
    /// Escalation: the first `free_vetoes` vetoes return `Allowed`; veto number
    /// `free_vetoes + 1 + k` yields `min(base_cooldown_ns * 2^k, max_cooldown_ns)`,
    /// computed with a checked multiplication, so any `k` whose product overflows `u64`
    /// clamps to `max_cooldown_ns`: the cool-down never decreases from one veto to the
    /// next and never wraps back to zero.
    ///
    /// At capacity, the eviction candidate is the oldest `last_veto_unix_ns` among entries
    /// that are not currently cooling down. If every tracked entry is cooling down, the
    /// decision below is still computed and returned correctly as if `uid` had been
    /// inserted, but nothing is persisted for it (`uid_hint` is attacker-steerable on the
    /// privileged PAM/greeter path; without this rule an attacker could walk a real
    /// target's entry out of the table by presenting spoofed vetoes against other UIDs,
    /// resetting the target's escalation level -- a bypass of the back-off, not a
    /// `G202-01` lockout).
    pub fn record_veto(&mut self, uid: u32, now_unix_ns: u64) -> BackoffDecision {
        // A decayed entry is treated as if the UID had never been seen.
        let existing = self
            .entries
            .get(&uid)
            .copied()
            .filter(|entry| !self.is_decayed(entry, now_unix_ns));

        let vetoes_before = existing.map_or(0, |entry| entry.vetoes);
        let new_vetoes = vetoes_before.saturating_add(1);
        let last_veto_unix_ns = existing.map_or(now_unix_ns, |entry| {
            now_unix_ns.max(entry.last_veto_unix_ns)
        });

        let charged = new_vetoes.saturating_sub(self.config.free_vetoes);
        let terminal = self
            .password_required_after
            .is_some_and(|threshold| charged >= threshold);
        let cooldown_ns = if new_vetoes <= self.config.free_vetoes {
            0
        } else {
            let k = new_vetoes
                .saturating_sub(self.config.free_vetoes)
                .saturating_sub(1);
            // `base * 2^k`, saturating. Not `base.checked_shl(k)`: that only rejects
            // `k >= 64` and silently shifts set bits out of the `u64` before that (with the
            // 30 s default base the result is 0 from `k = 54` on), which turned a long
            // escalation back into no cool-down at all.
            1_u64
                .checked_shl(k)
                .and_then(|factor| self.config.base_cooldown_ns.checked_mul(factor))
                .unwrap_or(u64::MAX)
                .min(self.config.max_cooldown_ns)
        };

        let cooldown_until_unix_ns = if terminal {
            PASSWORD_REQUIRED_UNTIL
        } else if cooldown_ns == 0 {
            0
        } else {
            last_veto_unix_ns.saturating_add(cooldown_ns)
        };

        let decision = if cooldown_until_unix_ns == 0 {
            BackoffDecision::Allowed
        } else {
            let retry_after_ns = cooldown_until_unix_ns
                .saturating_sub(now_unix_ns)
                .min(self.config.max_cooldown_ns);
            BackoffDecision::CoolingDown {
                retry_after_ns,
                vetoes: new_vetoes,
            }
        };

        let new_entry = FaceBackoffEntry {
            vetoes: new_vetoes,
            last_veto_unix_ns,
            cooldown_until_unix_ns,
        };
        self.insert_respecting_capacity(uid, new_entry, now_unix_ns);

        decision
    }

    /// Inserts `entry` for `uid`, respecting `max_tracked_uids`. `uid` already tracked is
    /// always updated in place. A new `uid` is inserted when there is spare capacity, or
    /// when an evictable victim exists (the oldest `last_veto_unix_ns` among entries whose
    /// cool-down has already ended); otherwise `uid` is silently not tracked.
    fn insert_respecting_capacity(&mut self, uid: u32, entry: FaceBackoffEntry, now_unix_ns: u64) {
        if self.config.max_tracked_uids == 0 {
            return;
        }
        if self.entries.contains_key(&uid) || self.entries.len() < self.config.max_tracked_uids {
            self.entries.insert(uid, entry);
            return;
        }
        let victim = self
            .entries
            .iter()
            .filter(|(_, e)| e.cooldown_until_unix_ns <= now_unix_ns)
            .min_by_key(|(_, e)| e.last_veto_unix_ns)
            .map(|(&victim_uid, _)| victim_uid);
        if let Some(victim_uid) = victim {
            self.entries.remove(&victim_uid);
            self.entries.insert(uid, entry);
        }
        // Else: capacity is full and every tracked entry is still cooling down; `uid`'s
        // decision was already computed and returned above, but it is not persisted.
    }

    /// Drops entries whose last veto is older than `decay_ns`.
    pub fn prune(&mut self, now_unix_ns: u64) {
        let decay_ns = self.config.decay_ns;
        self.entries.retain(|_, entry| {
            entry.cooldown_until_unix_ns == PASSWORD_REQUIRED_UNTIL
                || now_unix_ns.saturating_sub(entry.last_veto_unix_ns) <= decay_ns
        });
    }

    /// Clears one UID, terminal "password required" state included; returns whether an entry
    /// was removed. The only way out of the terminal state: the daemon calls it for a root
    /// peer's `PasswordSucceeded` event and nowhere else.
    pub fn reset_uid(&mut self, uid: u32) -> bool {
        self.entries.remove(&uid).is_some()
    }

    /// Serializes the live state as the line format of §5. Pure: no I/O.
    #[must_use]
    pub fn encode_state(&self, _now_unix_ns: u64) -> String {
        use std::fmt::Write as _;

        let mut out = String::from(MAGIC_LINE);
        out.push('\n');
        for (uid, entry) in &self.entries {
            // `write!` into a `String` never fails (no I/O); the result is deliberately
            // discarded.
            let _ = writeln!(
                out,
                "{uid} {} {} {}",
                entry.vetoes, entry.last_veto_unix_ns, entry.cooldown_until_unix_ns
            );
        }
        out
    }

    /// Parses the line format of §5. Pure: no I/O, never panics on arbitrary input.
    ///
    /// Returns the recovered back-off and the number of lines that were skipped as
    /// malformed (the caller logs that count). A payload whose first line is not the
    /// expected magic/version yields an empty state and `skipped = number of lines`.
    #[must_use]
    pub fn decode_state(
        config: FaceBackoffConfig,
        payload: &str,
        now_unix_ns: u64,
    ) -> (Self, usize) {
        let mut lines = payload.lines();
        let first = lines.next();
        if first != Some(MAGIC_LINE) {
            let skipped = 1usize.saturating_add(lines.count());
            return (Self::new(config), skipped);
        }

        let mut backoff = Self::new(config);
        let decay_ns = backoff.config.decay_ns;
        let mut skipped = 0usize;
        for line in lines {
            match parse_state_line(line) {
                Some((uid, vetoes, last_veto_unix_ns, cooldown_until_unix_ns)) => {
                    if backoff.entries.contains_key(&uid) {
                        skipped = skipped.saturating_add(1);
                        continue;
                    }
                    // Dropped (not counted as malformed): an entry older than decay_ns at
                    // load time is forgotten, exactly as if the UID had never been seen.
                    // A terminal "password required" entry is never forgotten.
                    if cooldown_until_unix_ns != PASSWORD_REQUIRED_UNTIL
                        && now_unix_ns.saturating_sub(last_veto_unix_ns) > decay_ns
                    {
                        continue;
                    }
                    backoff.entries.insert(
                        uid,
                        FaceBackoffEntry {
                            vetoes,
                            last_veto_unix_ns,
                            cooldown_until_unix_ns,
                        },
                    );
                }
                None => skipped = skipped.saturating_add(1),
            }
        }
        (backoff, skipped)
    }
}

/// Parses one data line of the persisted format: four whitespace-separated decimal fields,
/// `<uid> <vetoes> <last_veto_unix_ns> <cooldown_until_unix_ns>`. Returns `None` on any
/// deviation (wrong field count, a non-decimal field, or a `uid` out of `u32` range).
fn parse_state_line(line: &str) -> Option<(u32, u32, u64, u64)> {
    let mut fields = line.split_whitespace();
    let uid = fields.next()?.parse::<u32>().ok()?;
    let vetoes = fields.next()?.parse::<u32>().ok()?;
    let last_veto_unix_ns = fields.next()?.parse::<u64>().ok()?;
    let cooldown_until_unix_ns = fields.next()?.parse::<u64>().ok()?;
    if fields.next().is_some() {
        return None;
    }
    Some((uid, vetoes, last_veto_unix_ns, cooldown_until_unix_ns))
}

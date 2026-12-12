//! Per-lock-period ledger of the non-unlocking presence scans (security review 2026-11-10,
//! GitHub #515 / DPRS-01, owner ruling of 2026-12-03).
//!
//! Two jobs, both keyed on one lock period (`(session id, lock epoch)`):
//!
//! 1. **Cap**: after [`PRESENCE_MAX_SPOOF_VETOES_PER_LOCK`] presentation-attack vetoes in one
//!    lock period, presence stops scanning that period (password required). This also bounds
//!    the number of PAD trials an unattended attacker gets from one lock period.
//! 2. **Summary**: a rate-limited, value-free summary of the counts of `SpoofVetoed` and
//!    `NoMatch` scans, so a night of attempts leaves a trace in the journal.
//!
//! Only integer counters live here: no frame, embedding, score, template or user name. Only
//! [`Outcome::SpoofVetoed`] counts toward the cap, never a `NoMatch`, an empty room or a skipped
//! tick (caveat `G202-01`: the owner must never be locked out of face by a passer-by). The cap
//! lasts until the lock period ends (the session unlocks, or logind reports a new lock); it
//! never persists and needs no reset signal.

use std::collections::BTreeMap;

use crate::session_state::SessionId;

/// Presentation-attack vetoes after which presence stops scanning the current lock period.
pub const PRESENCE_MAX_SPOOF_VETOES_PER_LOCK: u32 = 5;

/// Minimum time between two summaries of one lock period (the cap and the end of the period
/// always report).
pub const PRESENCE_SUMMARY_INTERVAL_MS: u64 = 300_000;

/// Counted outcome of a presence scan that did not unlock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// A capture was classified as a presentation attack.
    SpoofVetoed,
    /// The consensus did not reach `Allow` (no veto).
    NoMatch,
}

/// Counts of one lock period, as reported in a summary line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    /// Owner UID of the session.
    pub uid: u32,
    /// Presentation-attack vetoes in the period.
    pub spoof_vetoes: u32,
    /// Non-matching scans in the period.
    pub no_matches: u32,
    /// Whether the cap was reached: presence no longer scans this period.
    pub capped: bool,
    /// Whether the lock period has ended (final summary).
    pub ended: bool,
}

#[derive(Debug, Clone, Copy)]
struct PeriodStats {
    uid: u32,
    spoof_vetoes: u32,
    no_matches: u32,
    capped: bool,
    /// Counts at the last summary (`None`: never reported).
    reported: Option<(u32, u32)>,
    last_summary_ns: Option<u64>,
}

impl PeriodStats {
    fn summary(&self, ended: bool) -> Summary {
        Summary {
            uid: self.uid,
            spoof_vetoes: self.spoof_vetoes,
            no_matches: self.no_matches,
            capped: self.capped,
            ended,
        }
    }

    fn unreported(&self) -> bool {
        self.reported != Some((self.spoof_vetoes, self.no_matches))
    }
}

/// Ledger of the observed lock periods; entries exist only for periods that had at least one
/// counted scan and are dropped as soon as the tracker no longer holds the period.
#[derive(Debug)]
pub struct PeriodLedger {
    periods: BTreeMap<(SessionId, u64), PeriodStats>,
    max_spoof_vetoes: u32,
    summary_interval_ns: u64,
}

impl Default for PeriodLedger {
    fn default() -> Self {
        Self::new(
            PRESENCE_MAX_SPOOF_VETOES_PER_LOCK,
            PRESENCE_SUMMARY_INTERVAL_MS.saturating_mul(1_000_000),
        )
    }
}

impl PeriodLedger {
    /// A ledger with an explicit cap and summary interval (production uses
    /// [`PeriodLedger::default`]).
    #[must_use]
    pub fn new(max_spoof_vetoes: u32, summary_interval_ns: u64) -> Self {
        Self {
            periods: BTreeMap::new(),
            max_spoof_vetoes,
            summary_interval_ns,
        }
    }

    /// Whether presence stopped scanning this lock period.
    #[must_use]
    pub fn is_capped(&self, id: &SessionId, epoch: u64) -> bool {
        self.periods
            .get(&(id.clone(), epoch))
            .is_some_and(|stats| stats.capped)
    }

    /// Number of lock periods currently held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.periods.len()
    }

    /// Whether no lock period is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.periods.is_empty()
    }

    /// Counts one scan of the period and returns the summary to log, if one is due: always at
    /// the scan that reaches the cap, otherwise at most once per summary interval and only
    /// when a count changed since the last summary.
    pub fn record(
        &mut self,
        id: &SessionId,
        epoch: u64,
        uid: u32,
        outcome: Outcome,
        now_ns: u64,
    ) -> Option<Summary> {
        let stats = self
            .periods
            .entry((id.clone(), epoch))
            .or_insert_with(|| PeriodStats {
                uid,
                spoof_vetoes: 0,
                no_matches: 0,
                capped: false,
                reported: None,
                last_summary_ns: None,
            });
        let mut reached_cap = false;
        match outcome {
            Outcome::SpoofVetoed => {
                stats.spoof_vetoes = stats.spoof_vetoes.saturating_add(1);
                if !stats.capped && stats.spoof_vetoes >= self.max_spoof_vetoes {
                    stats.capped = true;
                    reached_cap = true;
                }
            }
            Outcome::NoMatch => stats.no_matches = stats.no_matches.saturating_add(1),
        }
        // The first counted scan of a period never reports on its own (the existing
        // per-period veto warning covers it): the clock starts there.
        let due = match stats.last_summary_ns {
            None => {
                stats.last_summary_ns = Some(now_ns);
                false
            }
            Some(last) => now_ns.saturating_sub(last) >= self.summary_interval_ns,
        };
        if (reached_cap || due) && stats.unreported() {
            stats.reported = Some((stats.spoof_vetoes, stats.no_matches));
            stats.last_summary_ns = Some(now_ns);
            Some(stats.summary(false))
        } else {
            None
        }
    }

    /// Drops every period `live` no longer accepts and returns the final summary of those with
    /// counts not yet reported.
    pub fn retain_live(&mut self, live: impl Fn(&SessionId, u64) -> bool) -> Vec<Summary> {
        let mut ended = Vec::new();
        self.periods.retain(|(id, epoch), stats| {
            if live(id, *epoch) {
                return true;
            }
            if stats.unreported() {
                ended.push(stats.summary(true));
            }
            false
        });
        ended
    }
}

use std::sync::atomic::{AtomicU64, Ordering};

use crate::types::{MatchQuality, MetricsSnapshot};

#[derive(Debug, Default)]
pub struct Metrics {
    enqueued_total: AtomicU64,
    cancelled_total: AtomicU64,
    active_waiting: AtomicU64,
    match_attempts: AtomicU64,
    match_failures: AtomicU64,
    claim_conflicts: AtomicU64,
    matches_created: AtomicU64,
    players_matched: AtomicU64,
    total_wait_ms: AtomicU64,
    max_wait_ms: AtomicU64,
    total_team_delta_milli: AtomicU64,
    total_skill_range: AtomicU64,
}

impl Metrics {
    pub fn record_enqueue(&self) {
        self.enqueued_total.fetch_add(1, Ordering::Relaxed);
        self.active_waiting.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_cancel(&self) {
        self.cancelled_total.fetch_add(1, Ordering::Relaxed);
        self.active_waiting.fetch_sub(1, Ordering::Relaxed);
    }

    pub fn record_attempt(&self) {
        self.match_attempts.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_failure(&self) {
        self.match_failures.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_claim_conflict(&self) {
        self.claim_conflicts.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_match(&self, player_waits_ms: &[u64], quality: &MatchQuality) {
        let matched = player_waits_ms.len() as u64;
        let total_wait = player_waits_ms.iter().copied().sum::<u64>();

        self.matches_created.fetch_add(1, Ordering::Relaxed);
        self.players_matched.fetch_add(matched, Ordering::Relaxed);
        self.active_waiting.fetch_sub(matched, Ordering::Relaxed);
        self.total_wait_ms.fetch_add(total_wait, Ordering::Relaxed);
        self.total_team_delta_milli.fetch_add(
            (quality.team_mmr_delta * 1000.0).round() as u64,
            Ordering::Relaxed,
        );
        self.total_skill_range
            .fetch_add(quality.skill_range as u64, Ordering::Relaxed);

        for wait_ms in player_waits_ms {
            self.update_max_wait(*wait_ms);
        }
    }

    pub fn snapshot(&self) -> MetricsSnapshot {
        let matches_created = self.matches_created.load(Ordering::Relaxed);
        let players_matched = self.players_matched.load(Ordering::Relaxed);
        let total_wait_ms = self.total_wait_ms.load(Ordering::Relaxed);
        let total_team_delta_milli = self.total_team_delta_milli.load(Ordering::Relaxed);
        let total_skill_range = self.total_skill_range.load(Ordering::Relaxed);

        MetricsSnapshot {
            enqueued_total: self.enqueued_total.load(Ordering::Relaxed),
            cancelled_total: self.cancelled_total.load(Ordering::Relaxed),
            active_waiting: self.active_waiting.load(Ordering::Relaxed),
            match_attempts: self.match_attempts.load(Ordering::Relaxed),
            match_failures: self.match_failures.load(Ordering::Relaxed),
            claim_conflicts: self.claim_conflicts.load(Ordering::Relaxed),
            matches_created,
            players_matched,
            average_wait_ms: ratio(total_wait_ms, players_matched),
            max_wait_ms: self.max_wait_ms.load(Ordering::Relaxed),
            average_team_mmr_delta: ratio(total_team_delta_milli, matches_created) / 1000.0,
            average_skill_range: ratio(total_skill_range, matches_created),
        }
    }

    fn update_max_wait(&self, wait_ms: u64) {
        let mut current = self.max_wait_ms.load(Ordering::Relaxed);
        while wait_ms > current {
            match self.max_wait_ms.compare_exchange_weak(
                current,
                wait_ms,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(observed) => current = observed,
            }
        }
    }
}

fn ratio(total: u64, count: u64) -> f64 {
    if count == 0 {
        0.0
    } else {
        total as f64 / count as f64
    }
}

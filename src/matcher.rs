use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use tokio::time::sleep;
use tracing::{debug, info};

use crate::{
    config::MatchmakerConfig,
    metrics::Metrics,
    pool::{EnqueueError, MatchPool, WaitingPlayer},
    team_optimizer::optimize_teams,
    types::{
        CancelResponse, EnqueueRequest, EnqueueResponse, MatchSummary, MetricsSnapshot, PlayerId,
        MATCH_SIZE,
    },
};

#[derive(Debug)]
pub struct Matchmaker {
    config: MatchmakerConfig,
    pool: MatchPool,
    metrics: Arc<Metrics>,
    next_match_id: AtomicU64,
    recent_matches: Mutex<VecDeque<MatchSummary>>,
}

impl Matchmaker {
    pub fn new(config: MatchmakerConfig) -> Self {
        Self {
            pool: MatchPool::new(config.bucket_width),
            config,
            metrics: Arc::new(Metrics::default()),
            next_match_id: AtomicU64::new(1),
            recent_matches: Mutex::new(VecDeque::new()),
        }
    }

    pub fn start_workers(self: &Arc<Self>) {
        for worker_id in 0..self.config.worker_count {
            let matcher = Arc::clone(self);
            tokio::spawn(async move {
                matcher.run_worker(worker_id).await;
            });
        }

        info!(
            workers = self.config.worker_count,
            "matchmaking workers started"
        );
    }

    pub fn enqueue(&self, request: EnqueueRequest) -> Result<EnqueueResponse, EnqueueError> {
        let player_id = request.player_id;
        self.pool.enqueue(request)?;
        self.metrics.record_enqueue();

        Ok(EnqueueResponse {
            player_id,
            status: "queued".to_string(),
        })
    }

    pub fn cancel(&self, player_id: PlayerId) -> CancelResponse {
        let cancelled = self.pool.cancel(player_id);
        if cancelled {
            self.metrics.record_cancel();
        }

        CancelResponse {
            player_id,
            cancelled,
        }
    }

    pub fn metrics(&self) -> MetricsSnapshot {
        self.metrics.snapshot()
    }

    pub fn recent_matches(&self) -> Vec<MatchSummary> {
        self.recent_matches
            .lock()
            .expect("recent match lock poisoned")
            .iter()
            .cloned()
            .collect()
    }

    async fn run_worker(self: Arc<Self>, worker_id: usize) {
        loop {
            if self.try_create_match().is_none() {
                sleep(self.config.worker_idle_sleep).await;
            } else {
                debug!(worker_id, "match created");
            }
        }
    }

    fn try_create_match(&self) -> Option<MatchSummary> {
        let anchor_id = self.pool.pop_anchor_id()?;
        let anchor = self.pool.get(anchor_id)?;

        if !self.pool.claim(&anchor) {
            self.metrics.record_claim_conflict();
            return None;
        }

        self.metrics.record_attempt();

        let tolerance = self.tolerance_for(&anchor);
        let (mut candidates, claim_conflicts) = self.pool.collect_claimed_candidates(
            &anchor,
            tolerance,
            self.config.candidate_pool_size,
        );

        for _ in 0..claim_conflicts {
            self.metrics.record_claim_conflict();
        }

        if candidates.len() < MATCH_SIZE {
            self.release_all(candidates);
            self.metrics.record_failure();
            return None;
        }

        candidates.sort_by_key(|player| player.skill.abs_diff(anchor.skill));

        let overflow = candidates.split_off(MATCH_SIZE);
        self.release_all(overflow);

        let (team_a, team_b, quality) = optimize_teams(&candidates);
        let player_waits_ms = team_a
            .iter()
            .chain(team_b.iter())
            .map(|player| player.wait_ms)
            .collect::<Vec<_>>();

        for player in &candidates {
            self.pool.mark_matched(player);
        }

        let match_summary = MatchSummary {
            match_id: self.next_match_id.fetch_add(1, Ordering::Relaxed),
            region: anchor.region.clone(),
            created_at_unix_ms: unix_ms_now(),
            team_a,
            team_b,
            quality,
        };

        self.metrics
            .record_match(&player_waits_ms, &match_summary.quality);
        self.push_recent_match(match_summary.clone());

        Some(match_summary)
    }

    fn release_all(&self, players: Vec<Arc<WaitingPlayer>>) {
        for player in players {
            self.pool.release(&player);
        }
    }

    fn tolerance_for(&self, player: &WaitingPlayer) -> u32 {
        let relaxed = self.config.base_tolerance.saturating_add(
            self.config
                .relaxation_per_second
                .saturating_mul(player.wait_seconds() as u32),
        );

        relaxed.min(self.config.max_tolerance)
    }

    fn push_recent_match(&self, match_summary: MatchSummary) {
        let mut matches = self
            .recent_matches
            .lock()
            .expect("recent match lock poisoned");
        matches.push_front(match_summary);

        while matches.len() > self.config.recent_matches_limit {
            matches.pop_back();
        }
    }
}

fn unix_ms_now() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default()
}

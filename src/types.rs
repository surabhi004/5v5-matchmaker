use serde::{Deserialize, Serialize};

pub type PlayerId = u64;

pub const TEAM_SIZE: usize = 5;
pub const MATCH_SIZE: usize = TEAM_SIZE * 2;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EnqueueRequest {
    pub player_id: PlayerId,
    pub skill: u32,
    pub region: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnqueueResponse {
    pub player_id: PlayerId,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CancelResponse {
    pub player_id: PlayerId,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ErrorResponse {
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub service: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerInMatch {
    pub player_id: PlayerId,
    pub skill: u32,
    pub wait_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MatchQuality {
    pub team_mmr_delta: f64,
    pub skill_range: u32,
    pub average_wait_ms: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MatchSummary {
    pub match_id: u64,
    pub region: String,
    pub created_at_unix_ms: u128,
    pub team_a: Vec<PlayerInMatch>,
    pub team_b: Vec<PlayerInMatch>,
    pub quality: MatchQuality,
}

#[derive(Debug, Clone, Serialize)]
pub struct MetricsSnapshot {
    pub enqueued_total: u64,
    pub cancelled_total: u64,
    pub active_waiting: u64,
    pub match_attempts: u64,
    pub match_failures: u64,
    pub claim_conflicts: u64,
    pub matches_created: u64,
    pub players_matched: u64,
    pub average_wait_ms: f64,
    pub max_wait_ms: u64,
    pub average_team_mmr_delta: f64,
    pub average_skill_range: f64,
}

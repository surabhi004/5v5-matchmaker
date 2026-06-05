use std::sync::Arc;

use crate::{
    pool::WaitingPlayer,
    types::{MatchQuality, PlayerInMatch, TEAM_SIZE},
};

pub fn optimize_teams(
    players: &[Arc<WaitingPlayer>],
) -> (Vec<PlayerInMatch>, Vec<PlayerInMatch>, MatchQuality) {
    debug_assert_eq!(players.len(), TEAM_SIZE * 2);

    let mut best_mask = 0_u16;
    let mut best_delta = f64::MAX;

    for mask in 0..(1_u16 << players.len()) {
        if mask.count_ones() as usize != TEAM_SIZE {
            continue;
        }

        if mask & 1 == 0 {
            continue;
        }

        let team_a_skill = players
            .iter()
            .enumerate()
            .filter(|(index, _)| mask & (1_u16 << index) != 0)
            .map(|(_, player)| player.skill as u64)
            .sum::<u64>();
        let team_b_skill = players
            .iter()
            .enumerate()
            .filter(|(index, _)| mask & (1_u16 << index) == 0)
            .map(|(_, player)| player.skill as u64)
            .sum::<u64>();

        let delta =
            (team_a_skill as f64 / TEAM_SIZE as f64 - team_b_skill as f64 / TEAM_SIZE as f64).abs();

        if delta < best_delta {
            best_delta = delta;
            best_mask = mask;
        }
    }

    let mut team_a = Vec::with_capacity(TEAM_SIZE);
    let mut team_b = Vec::with_capacity(TEAM_SIZE);
    let mut total_wait_ms = 0_u64;
    let mut min_skill = u32::MAX;
    let mut max_skill = 0_u32;

    for (index, player) in players.iter().enumerate() {
        let wait_ms = player.enqueued_at.elapsed().as_millis() as u64;
        total_wait_ms += wait_ms;
        min_skill = min_skill.min(player.skill);
        max_skill = max_skill.max(player.skill);

        let player_in_match = PlayerInMatch {
            player_id: player.player_id,
            skill: player.skill,
            wait_ms,
        };

        if best_mask & (1_u16 << index) != 0 {
            team_a.push(player_in_match);
        } else {
            team_b.push(player_in_match);
        }
    }

    let quality = MatchQuality {
        team_mmr_delta: best_delta,
        skill_range: max_skill.saturating_sub(min_skill),
        average_wait_ms: total_wait_ms as f64 / players.len() as f64,
    };

    (team_a, team_b, quality)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::AtomicU8,
        time::{Duration, Instant},
    };

    fn player(player_id: u64, skill: u32) -> Arc<WaitingPlayer> {
        Arc::new(WaitingPlayer {
            player_id,
            skill,
            region: "iad".to_string(),
            enqueued_at: Instant::now() - Duration::from_millis(25),
            state: AtomicU8::new(0),
        })
    }

    #[test]
    fn finds_a_balanced_split_for_ten_players() {
        let players = vec![
            player(1, 1000),
            player(2, 1010),
            player(3, 1020),
            player(4, 1030),
            player(5, 1040),
            player(6, 1050),
            player(7, 1060),
            player(8, 1070),
            player(9, 1080),
            player(10, 1090),
        ];

        let (_, _, quality) = optimize_teams(&players);

        assert_eq!(quality.team_mmr_delta, 2.0);
        assert_eq!(quality.skill_range, 90);
    }
}

use std::{
    collections::HashSet,
    hash::{Hash, Hasher},
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
    time::Instant,
};

use crossbeam_queue::SegQueue;
use dashmap::{mapref::entry::Entry, DashMap};

use crate::types::{EnqueueRequest, PlayerId};

const STATE_WAITING: u8 = 0;
const STATE_CLAIMED: u8 = 1;
const STATE_MATCHED: u8 = 2;
const STATE_CANCELLED: u8 = 3;

#[derive(Debug)]
pub struct WaitingPlayer {
    pub player_id: PlayerId,
    pub skill: u32,
    pub region: String,
    pub enqueued_at: Instant,
    pub(crate) state: AtomicU8,
}

impl WaitingPlayer {
    fn new(request: EnqueueRequest) -> Self {
        Self {
            player_id: request.player_id,
            skill: request.skill,
            region: request.region,
            enqueued_at: Instant::now(),
            state: AtomicU8::new(STATE_WAITING),
        }
    }

    pub fn wait_seconds(&self) -> u64 {
        self.enqueued_at.elapsed().as_secs()
    }
}

#[derive(Debug, Clone, Eq)]
struct BucketKey {
    region: String,
    bucket: i32,
}

impl BucketKey {
    fn new(region: &str, bucket: i32) -> Self {
        Self {
            region: region.to_string(),
            bucket,
        }
    }
}

impl PartialEq for BucketKey {
    fn eq(&self, other: &Self) -> bool {
        self.region == other.region && self.bucket == other.bucket
    }
}

impl Hash for BucketKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.region.hash(state);
        self.bucket.hash(state);
    }
}

#[derive(Debug)]
pub enum EnqueueError {
    DuplicatePlayer,
}

#[derive(Debug)]
pub struct MatchPool {
    players: DashMap<PlayerId, Arc<WaitingPlayer>>,
    ready_queue: SegQueue<PlayerId>,
    buckets: DashMap<BucketKey, Arc<SegQueue<PlayerId>>>,
    bucket_width: u32,
}

impl MatchPool {
    pub fn new(bucket_width: u32) -> Self {
        Self {
            players: DashMap::new(),
            ready_queue: SegQueue::new(),
            buckets: DashMap::new(),
            bucket_width: bucket_width.max(1),
        }
    }

    pub fn enqueue(&self, request: EnqueueRequest) -> Result<(), EnqueueError> {
        let player_id = request.player_id;
        let player = Arc::new(WaitingPlayer::new(request));

        match self.players.entry(player_id) {
            Entry::Occupied(_) => Err(EnqueueError::DuplicatePlayer),
            Entry::Vacant(entry) => {
                entry.insert(Arc::clone(&player));
                self.requeue(&player);
                Ok(())
            }
        }
    }

    pub fn cancel(&self, player_id: PlayerId) -> bool {
        let Some(player) = self.get(player_id) else {
            return false;
        };

        if player
            .state
            .compare_exchange(
                STATE_WAITING,
                STATE_CANCELLED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
        {
            self.players.remove(&player_id);
            true
        } else {
            false
        }
    }

    pub fn pop_anchor_id(&self) -> Option<PlayerId> {
        self.ready_queue.pop()
    }

    pub fn get(&self, player_id: PlayerId) -> Option<Arc<WaitingPlayer>> {
        self.players
            .get(&player_id)
            .map(|player| Arc::clone(&player))
    }

    pub fn claim(&self, player: &WaitingPlayer) -> bool {
        player
            .state
            .compare_exchange(
                STATE_WAITING,
                STATE_CLAIMED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    pub fn release(&self, player: &Arc<WaitingPlayer>) {
        if player
            .state
            .compare_exchange(
                STATE_CLAIMED,
                STATE_WAITING,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
        {
            self.requeue(player);
        }
    }

    pub fn mark_matched(&self, player: &WaitingPlayer) {
        player.state.store(STATE_MATCHED, Ordering::Release);
        self.players.remove(&player.player_id);
    }

    pub fn pop_candidate_from_bucket(&self, region: &str, bucket: i32) -> Option<PlayerId> {
        self.buckets
            .get(&BucketKey::new(region, bucket))
            .and_then(|queue| queue.pop())
    }

    pub fn bucket_for_skill(&self, skill: u32) -> i32 {
        (skill / self.bucket_width) as i32
    }

    pub fn bucket_span_for_tolerance(&self, tolerance: u32) -> i32 {
        (tolerance / self.bucket_width) as i32 + 1
    }

    pub fn requeue(&self, player: &Arc<WaitingPlayer>) {
        let bucket = self.bucket_for_skill(player.skill);
        let key = BucketKey::new(&player.region, bucket);
        let queue = self
            .buckets
            .entry(key)
            .or_insert_with(|| Arc::new(SegQueue::new()))
            .clone();

        queue.push(player.player_id);
        self.ready_queue.push(player.player_id);
    }

    pub fn collect_claimed_candidates(
        &self,
        anchor: &Arc<WaitingPlayer>,
        tolerance: u32,
        candidate_limit: usize,
    ) -> (Vec<Arc<WaitingPlayer>>, usize) {
        let mut candidates = Vec::with_capacity(candidate_limit);
        let mut seen = HashSet::with_capacity(candidate_limit * 2);
        let mut claim_conflicts = 0;

        candidates.push(Arc::clone(anchor));
        seen.insert(anchor.player_id);

        let anchor_bucket = self.bucket_for_skill(anchor.skill);
        let bucket_span = self.bucket_span_for_tolerance(tolerance);

        for offset in 0..=bucket_span {
            for bucket in nearby_buckets(anchor_bucket, offset) {
                while candidates.len() < candidate_limit {
                    let Some(player_id) = self.pop_candidate_from_bucket(&anchor.region, bucket)
                    else {
                        break;
                    };

                    if !seen.insert(player_id) {
                        continue;
                    }

                    let Some(player) = self.get(player_id) else {
                        continue;
                    };

                    if player.skill.abs_diff(anchor.skill) > tolerance {
                        continue;
                    }

                    if self.claim(&player) {
                        candidates.push(player);
                    } else {
                        claim_conflicts += 1;
                    }
                }

                if candidates.len() >= candidate_limit {
                    return (candidates, claim_conflicts);
                }
            }
        }

        (candidates, claim_conflicts)
    }
}

fn nearby_buckets(anchor_bucket: i32, offset: i32) -> Vec<i32> {
    if offset == 0 {
        vec![anchor_bucket]
    } else {
        vec![anchor_bucket - offset, anchor_bucket + offset]
    }
}

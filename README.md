# 5v5 Real-Time Competitive Matchmaker

Runnable Rust service for an in-memory 5v5 matchmaking engine, plus a simulation binary that injects thousands of concurrent player requests.

## Run The Service

```bash
cargo run
```

The service listens on `http://127.0.0.1:3000` by default.

Useful environment variables:

```bash
MATCHMAKER_BIND_ADDR=127.0.0.1:3000
MATCHMAKER_WORKERS=8
MATCHMAKER_BUCKET_WIDTH=50
MATCHMAKER_BASE_TOLERANCE=100
MATCHMAKER_RELAXATION_PER_SECOND=25
MATCHMAKER_MAX_TOLERANCE=650
MATCHMAKER_CANDIDATE_POOL_SIZE=20
```

## Run The Simulation

Start the service in one terminal, then run:

```bash
cargo run --bin simulate -- --players 10000 --concurrency 250 --drain-seconds 2
```

The simulator prints enqueue throughput and then fetches `/metrics`.

## API

```bash
curl -X POST http://127.0.0.1:3000/enqueue \
  -H 'Content-Type: application/json' \
  -d '{"player_id":1,"skill":1500,"region":"iad"}'
```

```bash
curl -X DELETE http://127.0.0.1:3000/players/1
curl http://127.0.0.1:3000/metrics
curl http://127.0.0.1:3000/matches/recent
curl http://127.0.0.1:3000/health
```

## Design Notes

- Players are held in memory in a concurrent `DashMap`.
- Skill buckets are backed by lock-free `SegQueue`s.
- Worker threads claim players through atomic state transitions: `Waiting -> Claimed -> Matched`.
- Stale queue entries are tolerated because the atomic state is the source of truth.
- Match search starts from an anchor player, scans nearby skill buckets in the same region, and expands tolerance based on wait time.
- After selecting 10 compatible players, team balancing is exact: all `C(10, 5)` splits are checked and the lowest team MMR delta wins.
- Hot-path metrics use atomics so `/metrics` does not block matchmaking workers.

## Complexity

For each worker attempt:

- Anchor pop: `O(1)`.
- Candidate scan: bounded by `candidate_pool_size`, effectively `O(k)`.
- Team optimization: `C(10, 5) = 252` combinations, constant time for 5v5.
- Memory: `O(n)` for waiting players plus queue entries. Duplicate stale queue IDs can exist briefly, but they are harmless and cleaned up by state checks.

## Current Scope

This first runnable version focuses on solo-player matchmaking. Natural extensions are party matchmaking, per-mode queues, region fallback, persistence/event streaming for completed matches, and cross-process sharding by region or skill band.

## Engineering Write-Up

This section explains the implementation approach for the 5v5 real-time competitive matchmaker, including the core algorithm, concurrency model, trade-offs, complexity, and scaling considerations.

### Overview

The service keeps waiting players in memory and continuously forms 10-player matches split into two teams of 5. Each player submits a `player_id`, `skill`, and `region`. Matchmaking workers run in the background, claim players atomically, search nearby skill buckets, and create matches when enough compatible players are available.

The implementation is written in Rust using:

- `tokio` for async runtime and worker tasks
- `axum` for the HTTP API
- `DashMap` for concurrent player lookup
- `crossbeam_queue::SegQueue` for low-contention player queues
- atomics for player state transitions and metrics

The API supports:

- `POST /enqueue`
- `DELETE /players/:player_id`
- `GET /metrics`
- `GET /matches/recent`
- `GET /health`

### Core Algorithm

The matchmaker uses an anchor-based bucket search.

When a worker attempts to make a match:

1. It pops an anchor player ID from the ready queue.
2. It atomically claims that player.
3. It computes a skill tolerance based on how long the player has waited.
4. It scans nearby skill buckets within the same region.
5. It claims a bounded candidate pool of compatible players.
6. If at least 10 players are claimed, it chooses the closest 10 by skill distance from the anchor.
7. It runs exact 5v5 team optimization across those 10 players.
8. It marks matched players as evicted from the waiting pool.
9. It releases any unused claimed players back to the queue.

This keeps each matchmaking attempt bounded and predictable. The algorithm does not try to globally optimize the entire pool, because that would increase latency and contention. Instead, it optimizes locally around the oldest available anchor candidate.

### Latency Vs. Match Quality

The central matchmaking trade-off is that stricter matching improves quality but increases wait time. Looser matching reduces wait time but may create uneven or low-quality games.

This implementation handles that trade-off with time-based skill relaxation:

```text
tolerance = min(
  base_tolerance + wait_seconds * relaxation_per_second,
  max_tolerance
)
```

Newly queued players search a narrow MMR window. As they wait longer, their acceptable range expands. This prevents high-skill or low-skill players from waiting indefinitely when the pool is sparse.

The current defaults are:

- base tolerance: `100`
- relaxation: `25` MMR per second
- max tolerance: `650`
- bucket width: `50`

These values are configurable through environment variables.

### Thread-Safe State And Atomic Eviction

Multiple workers can scan the same queues at the same time, so correctness depends on atomic player state transitions.

Each waiting player has an atomic state:

```text
Waiting -> Claimed -> Matched
Waiting -> Cancelled
Claimed -> Waiting
```

A worker can only use a player if it successfully changes the state from `Waiting` to `Claimed` with compare-and-swap. If two workers see the same player ID, only one can claim it.

When a match is created, players are marked `Matched` and removed from the `DashMap`. If a worker cannot complete a match, claimed players are released back to `Waiting` and requeued.

The queue may contain stale duplicate player IDs because requeueing is intentionally cheap. This is safe because the atomic state and `DashMap` are the source of truth. Stale IDs are ignored when popped.

This design favors throughput and simple correctness over perfectly clean queues.

### Team Balance Optimization

Finding 10 compatible players is only half the problem. They must also be split into fair teams.

For 10 players, exact optimization is cheap:

```text
C(10, 5) = 252 possible team splits
```

The optimizer checks every possible 5-player Team A combination and puts the remaining 5 players on Team B. It picks the split with the lowest average MMR difference.

To avoid evaluating mirrored duplicates, the implementation requires the first player to be on Team A. This cuts redundant combinations while preserving the optimal answer.

The output quality metrics include:

- team MMR delta
- skill range
- average wait time

### Low-Latency Metrics

Metrics are updated with atomics instead of locks in the hot path.

Tracked metrics include:

- total enqueued players
- active waiting players
- cancelled players
- match attempts
- match failures
- claim conflicts
- matches created
- players matched
- average wait time
- max wait time
- average team MMR delta
- average skill range

This means `GET /metrics` can return a snapshot without blocking matchmaking workers.

The service does keep a small recent-match list behind a mutex, but that is only touched when a match is actually created and is capped by `recent_matches_limit`.

### Simulation

The simulation binary lives at:

```text
src/bin/simulate.rs
```

It generates thousands of mock player requests with mixed skill distributions and regions, then sends concurrent `POST /enqueue` requests to the service.

Example:

```bash
cargo run --bin simulate -- --players 10000 --concurrency 250 --drain-seconds 2
```

The script prints:

- accepted enqueue count
- failed enqueue count
- elapsed enqueue time
- enqueue throughput
- final `/metrics` snapshot

This demonstrates that the service can accept many concurrent player requests while background workers continue creating matches.

### Algorithmic Trade-Offs

#### Local Search Instead Of Global Optimization

The implementation optimizes around one anchor player at a time. This keeps matching fast and bounded, but it may miss a globally better grouping that considers the entire pool.

This is a reasonable trade-off for real-time matchmaking because players care about quick, good-enough matches more than mathematically perfect global assignments.

#### Bounded Candidate Pool

Workers collect up to `candidate_pool_size` candidates. This prevents any one worker from scanning too much of the pool and creating latency spikes.

The trade-off is that if the best candidate is outside the bounded pool, the match may be slightly lower quality.

#### Stale Queue Entries

Requeued players can leave stale IDs in queues. This avoids expensive removal from lock-free queues, which would require more coordination.

The trade-off is extra failed pops and claim conflicts over time. Correctness is preserved because player state is atomic.

#### Exact Team Split

For 5v5, brute-force team optimization is better than a heuristic because the search space is tiny and constant. This gives optimal team balance without meaningful latency cost.

### Time Complexity

Let:

- `n` be the number of waiting players
- `k` be `candidate_pool_size`
- `b` be the number of scanned buckets

For each worker attempt:

```text
Anchor pop:        O(1)
Player lookup:     O(1) average
Candidate search:  O(k) bounded by candidate_pool_size
Team optimization: O(C(10, 5) * 10), effectively O(1)
Metrics update:    O(1)
```

Since `k` is bounded and team size is fixed, each successful match attempt is effectively constant time in practice.

In the worst case, sparse pools can cause more failed attempts because workers repeatedly find anchors without enough nearby candidates. Time-based relaxation reduces that risk as players wait longer.

### Space Complexity

The primary space cost is the waiting player pool:

```text
O(n)
```

Additional structures:

- bucket queues: `O(n)` player IDs
- ready queue: `O(n)` player IDs
- recent matches: `O(m)`, capped by config
- stale queue entries: can temporarily exceed `n` due to requeueing

The design is memory efficient for a single-process in-memory matchmaker, but long-running production deployments should add stale-entry compaction or queue-generation tracking.

### Scaling Challenges

#### Multi-Core Scaling

The current design scales across cores by running multiple matchmaking workers. Shared state is protected through concurrent maps, lock-free queues, and atomic state transitions.

The main contention points are:

- hot skill buckets
- the global ready queue
- repeated claim conflicts

These can be improved by sharding ready queues by region and skill range.

#### Multi-Process Or Multi-Node Scaling

For larger scale, a single in-memory process is not enough. The natural next step is sharding:

```text
shard = hash(region, mode, skill_band)
```

Each shard can run its own worker pool and own its subset of waiting players. This avoids cross-node locking in the hot path.

Players near shard boundaries need special handling. Options include:

- overlapping skill bands
- periodic cross-shard expansion
- routing long-waiting players to broader fallback shards

#### Fault Tolerance

The current implementation is in-memory only. If the process dies, waiting players are lost.

Production options:

- write enqueue/cancel/match events to Kafka, Redpanda, or another durable log
- rebuild waiting state from the event stream on restart
- publish completed matches to downstream game-session services

#### Parties

The current version supports solo players. Real games often need party matchmaking. Parties make the problem harder because a party must be kept together and has aggregate skill, size, region, and latency constraints.

A party-aware version would bucket parties by:

- party size
- average or weighted skill
- region
- wait time

It would then compose parties into 10-player candidate sets before running team optimization.

#### Latency And Network Constraints

The current model uses region as a coarse compatibility filter. A production system would also consider latency measurements and data-center preference.

A likely design is:

- start with the player's preferred region
- expand to nearby regions after wait thresholds
- reject matches where measured latency exceeds hard limits

#### Observability

The current metrics are intentionally cheap and useful for a take-home. Production observability would add:

- latency histograms
- per-region queue depth
- per-skill-band queue depth
- match quality percentiles
- wait-time percentiles
- worker loop timing
- failed-attempt reasons

### Current Limitations

- No party matchmaking
- No persistent event log
- No distributed sharding
- No region fallback
- No queue compaction
- No latency histogram
- Candidate selection is local, not globally optimal
- The current simulator sends HTTP requests but does not simulate cancellations or reconnects

### Summary

The implementation focuses on a practical real-time matchmaking shape:

- bounded local candidate search for low latency
- atomic player state for thread-safe eviction
- time-based relaxation to avoid indefinite waits
- exact 5v5 team balancing
- atomic metrics for cheap observability
- simulation tooling to demonstrate concurrent load

The result is a runnable baseline that demonstrates the core engineering choices required for a high-throughput 5v5 matchmaking system, while leaving clear paths for production hardening around sharding, persistence, parties, and deeper observability.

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

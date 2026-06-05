use std::{env, str::FromStr, time::Duration};

#[derive(Debug, Clone)]
pub struct MatchmakerConfig {
    pub worker_count: usize,
    pub bucket_width: u32,
    pub base_tolerance: u32,
    pub relaxation_per_second: u32,
    pub max_tolerance: u32,
    pub candidate_pool_size: usize,
    pub worker_idle_sleep: Duration,
    pub recent_matches_limit: usize,
}

impl Default for MatchmakerConfig {
    fn default() -> Self {
        let default_workers = std::thread::available_parallelism()
            .map(|parallelism| parallelism.get())
            .unwrap_or(4)
            .clamp(2, 8);

        Self {
            worker_count: default_workers,
            bucket_width: 50,
            base_tolerance: 100,
            relaxation_per_second: 25,
            max_tolerance: 650,
            candidate_pool_size: 20,
            worker_idle_sleep: Duration::from_millis(2),
            recent_matches_limit: 100,
        }
    }
}

impl MatchmakerConfig {
    pub fn from_env() -> Self {
        let defaults = Self::default();

        Self {
            worker_count: read_env("MATCHMAKER_WORKERS", defaults.worker_count),
            bucket_width: read_env("MATCHMAKER_BUCKET_WIDTH", defaults.bucket_width),
            base_tolerance: read_env("MATCHMAKER_BASE_TOLERANCE", defaults.base_tolerance),
            relaxation_per_second: read_env(
                "MATCHMAKER_RELAXATION_PER_SECOND",
                defaults.relaxation_per_second,
            ),
            max_tolerance: read_env("MATCHMAKER_MAX_TOLERANCE", defaults.max_tolerance),
            candidate_pool_size: read_env(
                "MATCHMAKER_CANDIDATE_POOL_SIZE",
                defaults.candidate_pool_size,
            )
            .max(10),
            worker_idle_sleep: Duration::from_millis(read_env(
                "MATCHMAKER_WORKER_IDLE_SLEEP_MS",
                defaults.worker_idle_sleep.as_millis() as u64,
            )),
            recent_matches_limit: read_env(
                "MATCHMAKER_RECENT_MATCHES_LIMIT",
                defaults.recent_matches_limit,
            ),
        }
    }
}

pub fn bind_addr_from_env() -> String {
    env::var("MATCHMAKER_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".to_string())
}

fn read_env<T>(key: &str, default: T) -> T
where
    T: FromStr,
{
    env::var(key)
        .ok()
        .and_then(|value| value.parse::<T>().ok())
        .unwrap_or(default)
}

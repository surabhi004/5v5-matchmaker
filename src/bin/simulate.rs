use std::{env, error::Error, sync::Arc, time::Instant};

use eterna_labs_take_home::types::EnqueueRequest;
use rand::Rng;
use reqwest::Client;
use serde_json::Value;
use tokio::{sync::Semaphore, task::JoinSet, time::Duration};

#[derive(Debug, Clone)]
struct SimConfig {
    url: String,
    players: u64,
    concurrency: usize,
    drain_seconds: u64,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            url: "http://127.0.0.1:3000".to_string(),
            players: 10_000,
            concurrency: 250,
            drain_seconds: 2,
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let config = SimConfig::from_args();
    let client = Client::new();
    let enqueue_url = format!("{}/enqueue", config.url.trim_end_matches('/'));
    let metrics_url = format!("{}/metrics", config.url.trim_end_matches('/'));

    println!(
        "injecting {} players at concurrency {} into {}",
        config.players, config.concurrency, config.url
    );

    let started = Instant::now();
    let semaphore = Arc::new(Semaphore::new(config.concurrency));
    let mut join_set = JoinSet::new();

    for request in generate_requests(config.players) {
        let permit = Arc::clone(&semaphore).acquire_owned().await?;
        let client = client.clone();
        let enqueue_url = enqueue_url.clone();

        join_set.spawn(async move {
            let _permit = permit;
            match client.post(enqueue_url).json(&request).send().await {
                Ok(response) if response.status().is_success() => true,
                Ok(response) => {
                    eprintln!("enqueue failed with status {}", response.status());
                    false
                }
                Err(error) => {
                    eprintln!("enqueue request failed: {error}");
                    false
                }
            }
        });
    }

    let mut accepted = 0_u64;
    let mut failed = 0_u64;

    while let Some(result) = join_set.join_next().await {
        match result {
            Ok(true) => accepted += 1,
            Ok(false) | Err(_) => failed += 1,
        }
    }

    let enqueue_elapsed = started.elapsed();
    let throughput = accepted as f64 / enqueue_elapsed.as_secs_f64();

    println!(
        "enqueue complete: accepted={}, failed={}, elapsed_ms={}, throughput={:.0}/sec",
        accepted,
        failed,
        enqueue_elapsed.as_millis(),
        throughput
    );

    tokio::time::sleep(Duration::from_secs(config.drain_seconds)).await;

    let metrics: Value = client.get(metrics_url).send().await?.json().await?;
    println!("{}", serde_json::to_string_pretty(&metrics)?);

    Ok(())
}

impl SimConfig {
    fn from_args() -> Self {
        let mut config = Self::default();
        let mut args = env::args().skip(1);

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--url" => {
                    if let Some(value) = args.next() {
                        config.url = value;
                    }
                }
                "--players" => {
                    if let Some(value) = args.next().and_then(|value| value.parse().ok()) {
                        config.players = value;
                    }
                }
                "--concurrency" => {
                    if let Some(value) = args.next().and_then(|value| value.parse().ok()) {
                        config.concurrency = value;
                    }
                }
                "--drain-seconds" => {
                    if let Some(value) = args.next().and_then(|value| value.parse().ok()) {
                        config.drain_seconds = value;
                    }
                }
                "--help" | "-h" => {
                    print_help_and_exit();
                }
                unknown => {
                    eprintln!("ignoring unknown argument: {unknown}");
                }
            }
        }

        config.concurrency = config.concurrency.max(1);
        config
    }
}

fn generate_requests(players: u64) -> Vec<EnqueueRequest> {
    let mut rng = rand::thread_rng();
    let regions = ["iad", "sfo", "fra", "sin"];

    (1..=players)
        .map(|player_id| EnqueueRequest {
            player_id,
            skill: sample_skill(&mut rng),
            region: regions[rng.gen_range(0..regions.len())].to_string(),
        })
        .collect()
}

fn sample_skill(rng: &mut impl Rng) -> u32 {
    let roll = rng.gen_range(0..100);

    match roll {
        0..=14 => rng.gen_range(400..1000),
        15..=84 => rng.gen_range(1000..2000),
        _ => rng.gen_range(2000..3000),
    }
}

fn print_help_and_exit() -> ! {
    println!(
        "Usage: cargo run --bin simulate -- [--url URL] [--players N] [--concurrency N] [--drain-seconds N]"
    );
    std::process::exit(0);
}

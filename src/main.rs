use std::{error::Error, sync::Arc};

use eterna_labs_take_home::{
    api,
    config::{bind_addr_from_env, MatchmakerConfig},
    matcher::Matchmaker,
};
use tokio::{net::TcpListener, signal};
use tracing::info;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "eterna_labs_take_home=info,tower_http=info".into()),
        )
        .init();

    let config = MatchmakerConfig::from_env();
    let bind_addr = bind_addr_from_env();
    let matcher = Arc::new(Matchmaker::new(config));
    matcher.start_workers();

    let listener = TcpListener::bind(&bind_addr).await?;
    let local_addr = listener.local_addr()?;
    info!(%local_addr, "matchmaker service listening");
    println!("matchmaker service listening on http://{local_addr}");

    axum::serve(listener, api::router(matcher))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

async fn shutdown_signal() {
    if let Err(error) = signal::ctrl_c().await {
        eprintln!("failed to listen for shutdown signal: {error}");
    }
}

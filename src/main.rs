//! `meshmap [config file]`

use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use meshmap::config::Config;
use meshmap::ingest::{self, Mesh, now};
use meshmap::store::{Millis, Store};
use meshmap::web;

const DAY: Millis = 24 * 60 * 60 * 1000;
const PRUNE_EVERY: Duration = Duration::from_secs(60 * 60);

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("meshmap.toml"), PathBuf::from);
    let config = Config::load(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mesh = Arc::new(Mesh::new(
        Store::open(&config.database)?,
        config.read_senders,
    ));

    let listener = tokio::net::TcpListener::bind(&config.listen).await?;
    eprintln!("meshmap: serving http://{}", listener.local_addr()?);
    let app = web::router(mesh.clone(), config.map);
    // Any of these ending is fatal, so that a supervisor can restart it.
    tokio::select! {
        served = axum::serve(listener, app) => served?,
        stopped = ingest::run(mesh.clone(), config.broker) => stopped?,
        pruned = prune(mesh, Millis::from(config.keep_days) * DAY) => pruned?,
        _ = stop_signal() => eprintln!("meshmap: stopping"),
    }
    Ok(())
}

async fn prune(mesh: Arc<Mesh>, keep: Millis) -> rusqlite::Result<()> {
    let mut timer = tokio::time::interval(PRUNE_EVERY);
    loop {
        timer.tick().await;
        mesh.store().prune(now() - keep)?;
    }
}

#[cfg(unix)]
async fn stop_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => tokio::select! {
            _ = terminate.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        },
        Err(_) => drop(tokio::signal::ctrl_c().await),
    }
}

#[cfg(not(unix))]
async fn stop_signal() {
    drop(tokio::signal::ctrl_c().await);
}

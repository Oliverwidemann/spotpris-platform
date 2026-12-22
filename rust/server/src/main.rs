//! `spotpris-server`: HTTP-API'et fra `docs/kontrakter.md`. Python-serveren er facit.

mod app;
mod mae;
mod metrics;
mod predict;
mod store;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

/// Så længe får igangværende kald til at blive færdige, når serveren stoppes.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

/// Så længe ventes der på den første indlæsning, før der lyttes.
const FIRST_LOAD_WAIT: Duration = Duration::from_secs(5);

#[derive(Parser)]
struct Args {
    /// Mappen med priser, modeller og evalueringer.
    #[arg(long, env = "DATA_DIR", default_value = "data")]
    data_dir: PathBuf,

    #[arg(long, default_value = "0.0.0.0:8000")]
    listen: SocketAddr,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let state = Arc::new(app::State::new(&args.data_dir)?);
    // Før der lyttes, så det første kald har data. Startup-proben giver 60 sekunder.
    state.watch_files(FIRST_LOAD_WAIT)?;
    let listener = TcpListener::bind(args.listen)
        .await
        .with_context(|| format!("kan ikke lytte på {}", args.listen))?;
    eprintln!("INFO lytter på {}", args.listen);

    // Kubernetes sender SIGTERM; Ctrl-C sender SIGINT.
    let mut terminate = signal(SignalKind::terminate()).context("kan ikke lytte på SIGTERM")?;
    let mut interrupt = signal(SignalKind::interrupt()).context("kan ikke lytte på SIGINT")?;
    let shutdown = async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
        eprintln!("INFO stopper");
        // En klient, der aldrig bliver færdig, må ikke holde processen i live.
        tokio::spawn(async {
            tokio::time::sleep(SHUTDOWN_GRACE).await;
            std::process::exit(0);
        });
    };

    axum::serve(listener, app::router(state))
        .with_graceful_shutdown(shutdown)
        .await
        .context("serveren stoppede med en fejl")
}

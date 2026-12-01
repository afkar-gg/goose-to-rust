mod config;
mod crypto;
mod db;
mod http_api;

use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;
use tracing_subscriber::EnvFilter;

use crate::config::Config;
use crate::db::import_json::import_from_dir;
use crate::db::Db;

#[derive(Debug, Parser)]
#[command(name = "goose-to-rust", about = "Rust rewrite of the Goose Discord bot")]
struct Cli {
    /// Import dcbot JSON state files (config.json, userMemory.json, graphStats.json, welcomedGuilds.json) into SQLite and exit.
    #[arg(long, value_name = "DIR")]
    import_json: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();

    let cli = Cli::parse();
    let cfg = Config::load()?;
    let db = Db::connect(&cfg.database_url).await?;

    if let Some(dir) = cli.import_json {
        let summary = import_from_dir(&db, &dir).await?;
        tracing::info!(
            dir = %dir.display(),
            guilds = summary.guilds,
            provider_keys = summary.provider_keys,
            blacklist_entries = summary.blacklist_entries,
            whitelist_entries = summary.whitelist_entries,
            user_memories = summary.user_memories,
            graph_rows = summary.graph_rows,
            welcomed_guilds = summary.welcomed_guilds,
            global_settings = summary.global_settings,
            "JSON import completed"
        );
        return Ok(());
    }

    cfg.validate_for_bot()?;
    tracing::info!(
        database = %cfg.database_url,
        http_bind = %cfg.http_bind,
        "Goose foundation initialized (Discord runtime scheduled for Phase 5)"
    );

    http_api::serve(&cfg.http_bind, db, shutdown_signal()).await?;
    tracing::info!("Shutdown complete");
    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("Shutdown signal received");
}

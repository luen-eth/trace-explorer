// Migration runner: a dedicated compose service that must finish successfully
// before the API and the indexer start.

use anyhow::Result;
use explorer_core::config::Config;
use explorer_core::db;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,sqlx=info")),
        )
        .init();

    let cfg = Config::from_env()?;
    let pool = db::connect_with_retry(&cfg.database_url, 30).await?;
    db::migrate(&pool).await?;
    let version = db::schema_version(&pool).await?;
    tracing::info!(version, "migrations applied");
    println!("{}", serde_json::json!({"status": "ok", "schema_version": version}));
    Ok(())
}

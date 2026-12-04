//! Liveness and readiness endpoints for the indexer container.

use std::net::SocketAddr;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use sqlx::PgPool;

#[derive(Clone)]
struct HealthState {
    pool: PgPool,
    instance_id: i64,
}

pub async fn serve(port: u16, pool: PgPool, instance_id: i64) {
    let state = HealthState { pool, instance_id };
    let app = Router::new()
        .route("/health/live", get(live))
        .route("/health/ready", get(ready))
        .with_state(state);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => {
            tracing::info!(port, "indexer health endpoint listening");
            let _ = axum::serve(listener, app).await;
        }
        Err(e) => tracing::warn!(port, error = %e, "cannot bind the indexer health endpoint"),
    }
}

async fn live() -> Json<Value> {
    Json(json!({"status": "live"}))
}

async fn ready(State(s): State<HealthState>) -> (StatusCode, Json<Value>) {
    let db = sqlx::query("SELECT 1").fetch_one(&s.pool).await.is_ok();
    let checkpoint: Option<i64> = sqlx::query_scalar(
        "SELECT block_number FROM indexer_checkpoints WHERE instance_id=$1 AND name='head'",
    )
    .bind(s.instance_id)
    .fetch_optional(&s.pool)
    .await
    .ok()
    .flatten();
    let ready = db && checkpoint.is_some();
    (
        if ready { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE },
        Json(json!({
            "status": if ready { "ready" } else { "not_ready" },
            "database": db,
            "checkpoint": checkpoint,
        })),
    )
}

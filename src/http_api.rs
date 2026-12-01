use std::future::Future;

use anyhow::{Context, Result};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use tokio::net::TcpListener;

use crate::db::Db;

pub fn router(db: Db) -> Router {
    Router::new()
        .route("/health", get(health_handler))
        .with_state(db)
}

async fn health_handler(State(db): State<Db>) -> impl IntoResponse {
    match db.health_check().await {
        Ok(()) => (StatusCode::OK, Json(json!({ "status": "ok", "db": "ok" }))),
        Err(err) => {
            tracing::warn!(error = %err, "Health check DB query failed");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "status": "degraded", "db": "error" })),
            )
        }
    }
}

pub async fn serve<F>(bind_addr: &str, db: Db, shutdown: F) -> Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind(bind_addr)
        .await
        .with_context(|| format!("Failed to bind HTTP server on {bind_addr}"))?;
    tracing::info!(addr = %bind_addr, "HTTP server listening");
    axum::serve(listener, router(db))
        .with_graceful_shutdown(shutdown)
        .await
        .context("HTTP server error")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn health_endpoint_reports_ok() {
        let db = Db::connect("sqlite::memory:").await.unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            axum::serve(listener, router(db))
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await
                .unwrap();
        });

        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut buf = String::new();
        stream.read_to_string(&mut buf).await.unwrap();

        let _ = tx.send(());
        server.await.unwrap();

        assert!(buf.starts_with("HTTP/1.1 200 OK"), "unexpected response: {buf}");
        assert!(buf.contains("\"status\":\"ok\""));
        assert!(buf.contains("\"db\":\"ok\""));
    }
}

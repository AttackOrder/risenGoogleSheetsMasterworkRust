use risen_backend::{
    autovetter::StubAutovetter,
    http::{router, AppState},
};
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

/// Environment variables:
/// - `BACKEND_BIND`  address to listen on (default `0.0.0.0:8080`)
/// - `VET_API_KEY`   shared secret callers must send as a bearer token (required unless
///                   `ALLOW_NO_AUTH=true`)
/// - `REGION`        op.gg region accepted in raw input (default `na`)
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let bind = std::env::var("BACKEND_BIND").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let region = std::env::var("REGION").unwrap_or_else(|_| "na".into());
    let api_key = std::env::var("VET_API_KEY").ok().filter(|k| !k.is_empty());
    let allow_no_auth = std::env::var("ALLOW_NO_AUTH").is_ok_and(|v| v == "true");
    if api_key.is_none() && !allow_no_auth {
        anyhow::bail!("VET_API_KEY is not set. Set it, or set ALLOW_NO_AUTH=true for local testing only.");
    }
    if api_key.is_none() {
        tracing::warn!("ALLOW_NO_AUTH=true: /vet accepts requests without an API key");
    }

    let state = AppState {
        vetter: Arc::new(StubAutovetter),
        api_key,
        region,
    };
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!("risen-backend listening on {bind}");
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

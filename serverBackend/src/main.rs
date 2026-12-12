use risen_backend::{
    autovetter::{Autovetter, RankVetter, StubAutovetter},
    http::{router, AppState},
    uc_scraper::UcScraper,
};
use risen_shared::vetting::VetRules;
use std::sync::Arc;
use std::time::Duration;
use tracing_subscriber::EnvFilter;

/// Environment variables:
/// - `BACKEND_BIND`    address to listen on (default `0.0.0.0:8080`)
/// - `VET_API_KEY`     shared secret callers must send as a bearer token (required unless
///                     `ALLOW_NO_AUTH=true`)
/// - `REGION`          region for League of Graphs / op.gg (default `na`)
/// - `VETTER`          `uc` / `opgg` (default) or `stub` (approves everyone, no browser)
/// - `PYTHON_BIN`      optional path to Python 3 executable with `seleniumbase` installed
/// - `SCRAPER_SCRIPT`  optional path to `scrape_account.py`
/// - `VET_CACHE_HOURS` how long an account's data is reused (default 24)
/// - `VET_PLAYER_PAUSE_SECS` minimum pause between browser scrapes across all requests (default 5)
/// - `VET_SPLIT_YEAR`  split year for requests that send no rules (default 2027)
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let env = |k: &str, d: &str| std::env::var(k).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| d.to_string());
    let num = |k: &str, d: u64| -> anyhow::Result<u64> {
        env(k, &d.to_string()).parse().map_err(|_| anyhow::anyhow!("{k} must be a whole number"))
    };

    let bind = env("BACKEND_BIND", "0.0.0.0:8080");
    let region = env("REGION", "na");
    let api_key = std::env::var("VET_API_KEY").ok().filter(|k| !k.is_empty());
    let allow_no_auth = std::env::var("ALLOW_NO_AUTH").is_ok_and(|v| v == "true");
    if api_key.is_none() && !allow_no_auth {
        anyhow::bail!("VET_API_KEY is not set. Set it, or set ALLOW_NO_AUTH=true for local testing only.");
    }
    if api_key.is_none() {
        tracing::warn!("ALLOW_NO_AUTH=true: /vet accepts requests without an API key");
    }

    let vetter: Arc<dyn Autovetter> = match env("VETTER", "uc").as_str() {
        "stub" => {
            tracing::warn!("VETTER=stub: every player is approved without checks");
            Arc::new(StubAutovetter)
        }
        "uc" | "opgg" => {
            let pause = Duration::from_secs(num("VET_PLAYER_PAUSE_SECS", 5)?);
            tracing::info!(
                "vetting with League of Graphs (peaks) + op.gg (this season's peak, games) via SeleniumBase UC (scrape pause {}s)",
                pause.as_secs()
            );
            let scraper = UcScraper::with_pause(
                region.clone(),
                Duration::from_secs(num("VET_CACHE_HOURS", 24)? * 3600),
                pause,
            );
            // UcScraper enforces `pause` globally across single-player and batch requests.
            Arc::new(RankVetter::new(Arc::new(scraper), Duration::ZERO))
        }
        other => anyhow::bail!("VETTER must be `uc`, `opgg`, or `stub`, not `{other}`"),
    };
    let split_year = u16::try_from(num("VET_SPLIT_YEAR", 2027)?)?;

    let state = AppState { vetter, api_key, region, default_rules: VetRules::for_split(split_year) };
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!("risen-backend listening on {bind}");
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

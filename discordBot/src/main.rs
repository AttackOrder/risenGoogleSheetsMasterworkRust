//! risen-bot: Discord bot that runs League of Legends seasons on Google Sheets.
//!
//! Usage:
//!   risen-bot                                    run the bot
//!   risen-bot setup-template <spreadsheet_id>    make the blank template from an existing season sheet
//!   risen-bot google-login [port]                sign a Google account in once (auth = "oauth"); port defaults to 8085

mod commands;
mod config;
mod google;
mod league;
#[cfg(test)]
mod multi_season_tests;
mod riot_codes;
mod schedule;
mod season;
mod setup;
mod sheet;
mod vetter_client;

use anyhow::Context;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,serenity=warn".into()))
        .init();

    let args: Vec<String> = std::env::args().collect();
    let cfg = config::Config::load()?;
    if args.get(1).map(String::as_str) == Some("google-login") {
        let port = match args.get(2) {
            Some(p) => p.parse().context("port must be a number")?,
            None => 8085,
        };
        return google::login::google_login(&cfg.google, port).await;
    }
    let google = google::GoogleClient::new(&cfg.google)?;

    match args.get(1).map(String::as_str) {
        Some("setup-template") => {
            let source = args
                .get(2)
                .context("usage: risen-bot setup-template <source_spreadsheet_id>")?;
            setup::setup_template(&cfg, &google, source).await
        }
        Some(other) => anyhow::bail!("unknown command `{other}`; run with no arguments to start the bot"),
        None => commands::run_bot(cfg, google).await,
    }
}

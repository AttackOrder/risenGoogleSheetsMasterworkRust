//! Fetches accounts from op.gg with a Chromium (or Chrome) browser driven over WebDriver (a
//! Selenium server such as the `selenium/standalone-chromium` container, which also runs on ARM).
//!
//! Per account: open the profile, press op.gg's **Update** button if it's available and
//! reload, read the Ranked Solo/Duo box, then open the Champions page filtered to Ranked
//! Solo/Duo once per needed season and read the total games. Pages are read from their
//! visible text by [`crate::opgg_page`].
//!
//! This is an ordinary automated browser: nothing hides the automation. If op.gg shows a bot
//! check, the account fails with a message and the player goes to manual review.
//! One browser runs at a time; results are cached per account.

use crate::autovetter::{AccountSource, AccountStats, FetchError};
use crate::opgg_page::{self, is_challenge, is_not_found};
use async_trait::async_trait;
use risen_shared::{opgg, RiotId};
use serde_json::json;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use thirtyfour::common::capabilities::chromium::ChromiumLikeCapabilities;
use thirtyfour::prelude::*;
use tokio::sync::Mutex;

/// Ad and tracker hosts blocked in the browser, so pages load faster.
const BLOCKED_URLS: &[&str] = &[
    "*doubleclick.net*",
    "*googlesyndication.com*",
    "*googleadservices.com*",
    "*google-analytics.com*",
    "*googletagmanager.com*",
    "*googletagservices.com*",
    "*adservice.google.com*",
    "*amazon-adsystem.com*",
    "*adnxs.com*",
    "*rubiconproject.com*",
    "*pubmatic.com*",
    "*openx.net*",
    "*criteo.com*",
    "*criteo.net*",
    "*taboola.com*",
    "*outbrain.com*",
    "*scorecardresearch.com*",
    "*quantserve.com*",
    "*casalemedia.com*",
    "*smartadserver.com*",
    "*adsrvr.org*",
    "*moatads.com*",
    "*playwire.com*",
    "*nitropay.com*",
    "*ezoic.net*",
    "*facebook.net*",
    "*hotjar.com*",
];

/// How long to wait for a page to show what we're looking for.
const PAGE_TIMEOUT: Duration = Duration::from_secs(20);
/// After pressing Update, how long to give op.gg before reloading.
const UPDATE_WAIT: Duration = Duration::from_secs(6);

pub struct OpggScraper {
    pub webdriver_url: String,
    pub region: String,
    pub cache_ttl: Duration,
    cache: Mutex<HashMap<String, (Instant, AccountStats)>>,
    /// One browser at a time.
    browser: Mutex<()>,
}

impl OpggScraper {
    pub fn new(webdriver_url: String, region: String, cache_ttl: Duration) -> Self {
        Self { webdriver_url, region, cache_ttl, cache: Mutex::new(HashMap::new()), browser: Mutex::new(()) }
    }

    async fn cached(&self, account: &RiotId, seasons: &[u16]) -> Option<AccountStats> {
        let cache = self.cache.lock().await;
        let (at, stats) = cache.get(&account.key())?;
        (at.elapsed() < self.cache_ttl && seasons.iter().all(|s| stats.games.contains_key(s))).then(|| stats.clone())
    }

    async fn start_browser(&self) -> Result<WebDriver, FetchError> {
        let mut caps = DesiredCapabilities::chrome();
        for arg in ["--window-size=1366,900", "--lang=en-US", "--blink-settings=imagesEnabled=false"] {
            caps.add_arg(arg).map_err(|e| FetchError::Failed(format!("browser setup: {e}")))?;
        }
        let driver = WebDriver::new(self.webdriver_url.as_str(), caps)
            .await
            .map_err(|e| FetchError::Failed(format!("couldn't start the browser at {}: {e}", self.webdriver_url)))?;
        let _ = driver.set_page_load_timeout(Duration::from_secs(45)).await;
        let cdp = driver.cdp();
        let blocked = async {
            cdp.send_raw("Network.enable", json!({})).await?;
            cdp.send_raw("Network.setBlockedURLs", json!({ "urls": BLOCKED_URLS })).await
        };
        if let Err(e) = blocked.await {
            tracing::warn!("couldn't turn on ad blocking in the browser: {e}");
        }
        Ok(driver)
    }

    async fn scrape(&self, driver: &WebDriver, account: &RiotId, seasons: &[u16]) -> Result<AccountStats, FetchError> {
        let profile_url = opgg::profile_url(account, &self.region);
        let ready = |text: &str| opgg_page::parse_profile(text).is_some() || is_not_found(text);
        let text = open(driver, &profile_url, ready).await?;
        if is_not_found(&text) {
            return Err(FetchError::NotFound);
        }

        // Ask op.gg to refresh the account, then reload.
        let pressed = driver
            .execute(
                "const b=[...document.querySelectorAll('button')].find(b=>b.innerText.trim()==='Update'&&!b.disabled);\
                 if(b){b.click();return true}return false",
                Vec::new(),
            )
            .await
            .map(|r| r.json().as_bool().unwrap_or(false))
            .unwrap_or(false);
        let text = if pressed {
            tokio::time::sleep(UPDATE_WAIT).await;
            open(driver, &profile_url, ready).await?
        } else {
            text
        };
        let profile = opgg_page::parse_profile(&text)
            .ok_or_else(|| FetchError::Failed("op.gg's profile page didn't show a Ranked Solo/Duo box".into()))?;

        if seasons.is_empty() {
            return Ok(AccountStats {
                current_season: profile.current_season,
                current: profile.current,
                season_top: profile.season_top,
                past: profile.past,
                games: Default::default(),
            });
        }

        // Season ids from the Champions page's season dropdown.
        let champions = format!("{profile_url}/champions?queue_type=SOLORANKED");
        open(driver, &champions, |t| t.contains("Season 20")).await?;
        let options: Vec<(String, String)> = driver
            .execute(
                "const s=[...document.querySelectorAll('select')].find(s=>[...s.options].some(o=>/^Season 20/.test(o.text)));\
                 return s?[...s.options].map(o=>[o.value,o.text]):[]",
                Vec::new(),
            )
            .await
            .ok()
            .and_then(|r| serde_json::from_value(r.json().clone()).ok())
            .unwrap_or_default();
        let ids = opgg_page::season_ids(&options);
        if ids.is_empty() {
            return Err(FetchError::Failed("couldn't read op.gg's season list".into()));
        }

        let mut games = std::collections::BTreeMap::new();
        for &season in seasons {
            let mut total = 0;
            // A season op.gg doesn't list hasn't started: 0 games.
            for sid in ids.get(&season).into_iter().flatten() {
                let url = format!("{champions}&season_id={sid}");
                let text = open(driver, &url, |t| opgg_page::parse_season_games(t).is_some()).await?;
                total += opgg_page::parse_season_games(&text).unwrap_or(0);
            }
            games.insert(season, total);
        }
        Ok(AccountStats {
            current_season: profile.current_season,
            current: profile.current,
            season_top: profile.season_top,
            past: profile.past,
            games,
        })
    }
}

/// Opens `url` and waits until its text satisfies `ready`. Bot checks and timeouts fail.
async fn open(driver: &WebDriver, url: &str, ready: impl Fn(&str) -> bool) -> Result<String, FetchError> {
    driver.goto(url).await.map_err(|e| FetchError::Failed(format!("couldn't open {url}: {e}")))?;
    let start = Instant::now();
    loop {
        let (title, text) = page_text(driver).await;
        if ready(&text) {
            return Ok(text);
        }
        if start.elapsed() > PAGE_TIMEOUT {
            return Err(FetchError::Failed(if is_challenge(&title, &text) {
                "op.gg showed a bot check instead of the page".into()
            } else {
                format!("op.gg page didn't load as expected within {}s ({url})", PAGE_TIMEOUT.as_secs())
            }));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn page_text(driver: &WebDriver) -> (String, String) {
    let v = driver
        .execute("return [document.title, document.body ? document.body.innerText : '']", Vec::new())
        .await
        .map(|r| r.json().clone())
        .unwrap_or_default();
    let s = |i: usize| v.get(i).and_then(|x| x.as_str()).unwrap_or("").to_string();
    (s(0), s(1))
}

#[async_trait]
impl AccountSource for OpggScraper {
    async fn fetch(&self, account: &RiotId, seasons: &[u16]) -> Result<AccountStats, FetchError> {
        if let Some(stats) = self.cached(account, seasons).await {
            return Ok(stats);
        }
        let _one_at_a_time = self.browser.lock().await;
        if let Some(stats) = self.cached(account, seasons).await {
            return Ok(stats);
        }
        let driver = self.start_browser().await?;
        let result = self.scrape(&driver, account, seasons).await;
        if let Err(e) = driver.quit().await {
            tracing::warn!("closing the browser: {e}");
        }
        if let Ok(stats) = &result {
            self.cache.lock().await.insert(account.key(), (Instant::now(), stats.clone()));
        }
        result
    }

    async fn is_cached(&self, account: &RiotId, seasons: &[u16]) -> bool {
        self.cached(account, seasons).await.is_some()
    }
}

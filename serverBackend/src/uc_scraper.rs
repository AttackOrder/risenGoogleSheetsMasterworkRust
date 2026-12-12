//! Fetches account data using a cross-platform Python helper backed by SeleniumBase UC mode
//! (`Driver(uc=True)` with AdGuard DNS ad-blocking).
//!
//! - 2025/2026 peak ranks (and current rank) come from League of Graphs.
//! - 2025/2026 solo queue game counts come from op.gg.
//!
//! Works on Windows, macOS (Intel and Apple Silicon), and Linux (via Xvfb in Docker).

use crate::autovetter::{AccountSource, AccountStats, FetchError};
use async_trait::async_trait;
use risen_shared::rank::Rank;
use risen_shared::RiotId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::{Mutex, OnceCell};

/// Default per-account timeout covering League of Graphs + op.gg + Cloudflare wait.
const SCRAPE_TIMEOUT: Duration = Duration::from_secs(150);

#[derive(Debug, Clone)]
struct PythonCommand {
    program: String,
    prefix_args: Vec<String>,
}

impl PythonCommand {
    fn new(program: impl Into<String>, prefix_args: &[&str]) -> Self {
        Self {
            program: program.into(),
            prefix_args: prefix_args.iter().map(|s| (*s).to_string()).collect(),
        }
    }
}

pub struct UcScraper {
    pub region: String,
    pub cache_ttl: Duration,
    pub script_path: PathBuf,
    pub timeout: Duration,
    python_override: Option<String>,
    resolved_python: OnceCell<PythonCommand>,
    cache: Mutex<HashMap<String, (Instant, AccountStats)>>,
    /// One browser session at a time to avoid concurrent uc_driver patching races.
    browser: Mutex<()>,
}

#[derive(Debug, Serialize)]
struct ScraperInput<'a> {
    game_name: &'a str,
    tag_line: &'a str,
    region: &'a str,
    peak_seasons: &'a [u16],
    game_seasons: &'a [u16],
}

#[derive(Debug, Deserialize)]
struct ScraperOutput {
    status: String,
    #[serde(default)]
    current: Option<String>,
    #[serde(default)]
    season_peaks: BTreeMap<String, String>,
    #[serde(default)]
    games: BTreeMap<String, u32>,
    #[serde(default)]
    error: Option<String>,
}

impl UcScraper {
    pub fn new(region: String, cache_ttl: Duration) -> Self {
        let python_override = std::env::var("PYTHON_BIN").ok().filter(|s| !s.trim().is_empty());
        Self {
            region,
            cache_ttl,
            script_path: resolve_script_path(),
            timeout: SCRAPE_TIMEOUT,
            python_override,
            resolved_python: OnceCell::new(),
            cache: Mutex::new(HashMap::new()),
            browser: Mutex::new(()),
        }
    }

    async fn cached(&self, account: &RiotId, peak_seasons: &[u16], game_seasons: &[u16]) -> Option<AccountStats> {
        let cache = self.cache.lock().await;
        let (at, stats) = cache.get(&account.key())?;
        let fresh = at.elapsed() < self.cache_ttl;
        let has_peaks = peak_seasons.iter().all(|s| stats.checked_peak_seasons.contains(s));
        let has_games = game_seasons.iter().all(|s| stats.games.contains_key(s));
        (fresh && has_peaks && has_games).then(|| stats.clone())
    }

    async fn python(&self) -> Result<&PythonCommand, FetchError> {
        self.resolved_python
            .get_or_try_init(|| resolve_python_command(self.python_override.as_deref()))
            .await
    }

    async fn run_scraper(
        &self,
        account: &RiotId,
        peak_seasons: &[u16],
        game_seasons: &[u16],
    ) -> Result<AccountStats, FetchError> {
        if !self.script_path.exists() {
            return Err(FetchError::Failed(format!(
                "scraper script not found at {}",
                self.script_path.display()
            )));
        }

        let py = self.python().await?;
        let payload = serde_json::to_vec(&ScraperInput {
            game_name: &account.game_name,
            tag_line: &account.tag_line,
            region: &self.region,
            peak_seasons,
            game_seasons,
        })
        .map_err(|e| FetchError::Failed(format!("failed to encode scraper input: {e}")))?;

        let mut cmd = Command::new(&py.program);
        cmd.args(&py.prefix_args)
            .arg(&self.script_path)
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = cmd.spawn().map_err(|e| {
            FetchError::Failed(format!("couldn't start Python scraper ({}): {e}", py.program))
        })?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(&payload)
                .await
                .map_err(|e| FetchError::Failed(format!("couldn't write to scraper stdin: {e}")))?;
        }

        let output = tokio::time::timeout(self.timeout, child.wait_with_output())
            .await
            .map_err(|_| {
                FetchError::Failed(format!(
                    "scraper timed out after {}s",
                    self.timeout.as_secs()
                ))
            })?
            .map_err(|e| FetchError::Failed(format!("scraper process error: {e}")))?;

        let stderr = String::from_utf8_lossy(&output.stderr);
        for line in stderr.lines().filter(|l| !l.trim().is_empty()) {
            tracing::debug!(account = %account, "{line}");
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() && stdout.trim().is_empty() {
            let detail = stderr.lines().last().unwrap_or("unknown error").trim();
            return Err(FetchError::Failed(format!(
                "scraper exited with {}: {detail}",
                output.status
            )));
        }

        parse_scraper_output(&stdout, peak_seasons)
    }
}

/// Resolves the scraper script path across development, Windows/Mac binaries, and Docker.
pub fn resolve_script_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("SCRAPER_SCRIPT") {
        let p = PathBuf::from(explicit.trim());
        if !explicit.trim().is_empty() {
            return p;
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("scrape_account.py"));
            candidates.push(dir.join("scraper/scrape_account.py"));
            candidates.push(dir.join("../share/risen/scrape_account.py"));
        }
    }
    candidates.push(PathBuf::from("/usr/local/share/risen/scrape_account.py"));
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("serverBackend/scraper/scrape_account.py"));
        candidates.push(cwd.join("scraper/scrape_account.py"));
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("scraper/scrape_account.py"));

    candidates
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("serverBackend/scraper/scrape_account.py"))
}

fn python_candidates(override_bin: Option<&str>) -> Vec<PythonCommand> {
    if let Some(bin) = override_bin {
        return vec![PythonCommand::new(bin, &[])];
    }

    let mut out = Vec::new();

    // Prefer a local virtualenv if present (cross-platform Windows & macOS/Linux).
    if cfg!(windows) {
        for venv in [".venv\\Scripts\\python.exe", "serverBackend\\.venv\\Scripts\\python.exe"] {
            if Path::new(venv).exists() {
                out.push(PythonCommand::new(venv, &[]));
            }
        }
        out.push(PythonCommand::new("py", &["-3"]));
        out.push(PythonCommand::new("python", &[]));
        out.push(PythonCommand::new("python3", &[]));
    } else {
        for venv in [
            ".venv/bin/python3",
            ".venv/bin/python",
            "serverBackend/.venv/bin/python3",
            "serverBackend/.venv/bin/python",
        ] {
            if Path::new(venv).exists() {
                out.push(PythonCommand::new(venv, &[]));
            }
        }
        out.push(PythonCommand::new("python3", &[]));
        if cfg!(target_os = "macos") {
            // GUI / launchd processes on macOS often omit Homebrew paths from PATH.
            out.push(PythonCommand::new("/opt/homebrew/bin/python3", &[]));
            out.push(PythonCommand::new("/usr/local/bin/python3", &[]));
            out.push(PythonCommand::new(
                "/Library/Frameworks/Python.framework/Versions/Current/bin/python3",
                &[],
            ));
        }
        out.push(PythonCommand::new("python", &[]));
    }

    out
}

async fn check_python(cmd: &PythonCommand, snippet: &str) -> bool {
    let Ok(out) = Command::new(&cmd.program)
        .args(&cmd.prefix_args)
        .args(["-c", snippet])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .await
    else {
        return false;
    };
    out.status.success()
}

async fn resolve_python_command(override_bin: Option<&str>) -> Result<PythonCommand, FetchError> {
    let candidates = python_candidates(override_bin);

    // Pass 1: find a Python 3 interpreter that already has seleniumbase + bs4 installed.
    for cand in &candidates {
        if check_python(cand, "import sys, seleniumbase, bs4; assert sys.version_info[0] >= 3").await {
            return Ok(cand.clone());
        }
    }

    // Pass 2: detect whether Python 3 exists without the dependencies, for a helpful message.
    for cand in &candidates {
        if check_python(cand, "import sys; assert sys.version_info[0] >= 3").await {
            return Err(FetchError::Failed(format!(
                "Python ({}) is missing `seleniumbase` or `beautifulsoup4`; run `pip install -r serverBackend/requirements.txt`",
                cand.program
            )));
        }
    }

    Err(FetchError::Failed(
        "Python 3 with `seleniumbase` was not found (set PYTHON_BIN or install Python 3 + `pip install -r serverBackend/requirements.txt`)".into(),
    ))
}

/// Parses the JSON output printed by `scrape_account.py`.
pub fn parse_scraper_output(stdout: &str, checked_peaks: &[u16]) -> Result<AccountStats, FetchError> {
    let json_line = stdout
        .lines()
        .rev()
        .find(|line| line.trim_start().starts_with('{'))
        .ok_or_else(|| FetchError::Failed("scraper returned no JSON output".into()))?;

    let out: ScraperOutput = serde_json::from_str(json_line)
        .map_err(|e| FetchError::Failed(format!("invalid JSON from scraper: {e}")))?;

    match out.status.as_str() {
        "ok" => {
            let current = match out.current.as_deref() {
                Some(s) if !s.trim().is_empty() => Some(
                    Rank::parse(s)
                        .ok_or_else(|| FetchError::Failed(format!("unrecognised current rank `{s}`")))?,
                ),
                _ => None,
            };

            let mut season_peaks = BTreeMap::new();
            for (year_str, rank_str) in out.season_peaks {
                let Ok(year) = year_str.parse::<u16>() else {
                    continue;
                };
                if let Some(r) = Rank::parse(&rank_str) {
                    season_peaks.insert(year, r);
                } else {
                    return Err(FetchError::Failed(format!(
                        "unrecognised {year} peak rank `{rank_str}`"
                    )));
                }
            }

            let mut games = BTreeMap::new();
            for (year_str, count) in out.games {
                if let Ok(year) = year_str.parse::<u16>() {
                    games.insert(year, count);
                }
            }

            let checked_peak_seasons: BTreeSet<u16> = checked_peaks.iter().copied().collect();
            Ok(AccountStats { current, season_peaks, checked_peak_seasons, games })
        }
        "not_found" => Err(FetchError::NotFound),
        "failed" => Err(FetchError::Failed(
            out.error.unwrap_or_else(|| "unknown scraper failure".into()),
        )),
        other => Err(FetchError::Failed(format!("unknown scraper status `{other}`"))),
    }
}

#[async_trait]
impl AccountSource for UcScraper {
    async fn fetch(
        &self,
        account: &RiotId,
        peak_seasons: &[u16],
        game_seasons: &[u16],
    ) -> Result<AccountStats, FetchError> {
        if let Some(stats) = self.cached(account, peak_seasons, game_seasons).await {
            return Ok(stats);
        }
        let _one_at_a_time = self.browser.lock().await;
        if let Some(stats) = self.cached(account, peak_seasons, game_seasons).await {
            return Ok(stats);
        }
        let result = self.run_scraper(account, peak_seasons, game_seasons).await;
        if let Ok(stats) = &result {
            self.cache.lock().await.insert(account.key(), (Instant::now(), stats.clone()));
        }
        result
    }

    async fn is_cached(&self, account: &RiotId, peak_seasons: &[u16], game_seasons: &[u16]) -> bool {
        self.cached(account, peak_seasons, game_seasons).await.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use risen_shared::rank::Tier;

    #[test]
    fn parses_ok_output() {
        let stdout = "Downloading driver...\n{\"status\":\"ok\",\"current\":\"Emerald 2 40 LP\",\"season_peaks\":{\"2025\":\"Diamond 4 10 LP\",\"2026\":\"Emerald 1 55 LP\"},\"games\":{\"2025\":120,\"2026\":180}}\n";
        let stats = parse_scraper_output(stdout, &[2025, 2026]).unwrap();
        assert_eq!(stats.current, Some(Rank::new(Tier::Emerald, 2, 40)));
        assert_eq!(stats.season_peaks[&2025], Rank::new(Tier::Diamond, 4, 10));
        assert_eq!(stats.season_peaks[&2026], Rank::new(Tier::Emerald, 1, 55));
        assert_eq!(stats.games[&2025], 120);
        assert_eq!(stats.games[&2026], 180);
        assert!(stats.checked_peak_seasons.contains(&2025));
        assert!(stats.checked_peak_seasons.contains(&2026));
    }

    #[test]
    fn parses_not_found_and_failed() {
        assert_eq!(
            parse_scraper_output(r#"{"status":"not_found","error":"missing"}"#, &[2025, 2026]),
            Err(FetchError::NotFound)
        );
        assert_eq!(
            parse_scraper_output(r#"{"status":"failed","error":"Cloudflare"}"#, &[2025, 2026]),
            Err(FetchError::Failed("Cloudflare".into()))
        );
    }

    #[test]
    fn script_path_resolves() {
        let p = resolve_script_path();
        assert!(p.ends_with("scrape_account.py"), "{}", p.display());
    }
}

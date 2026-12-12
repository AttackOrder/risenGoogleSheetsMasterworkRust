//! Screenshots of a season sheet as Google draws it: Google exports the sheet as web pages, and
//! headless Chrome or Edge photographs the tabs. No browser sign-in or public sharing is needed.

use crate::config::{GoogleAuthMode, GoogleConfig};
use crate::google::{auth::GoogleAuth, http_client};
use anyhow::{ensure, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub struct Album {
    http: reqwest::Client,
    auth: GoogleAuth,
    folder: String,
    /// Phase and file of every screenshot so far.
    pub shots: Vec<(String, PathBuf)>,
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("target").join("season-screenshots")
}

impl Album {
    /// An empty album in its own folder; screenshots of an earlier run are removed.
    pub fn new(cfg: &GoogleConfig, folder: &str) -> Self {
        let dir = root().join(folder);
        if dir.exists() {
            std::fs::remove_dir_all(&dir).unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        let http = http_client().unwrap();
        let auth = match cfg.auth {
            GoogleAuthMode::ServiceAccount => GoogleAuth::service_account(&cfg.service_account_key_path, http.clone()),
            GoogleAuthMode::Oauth => GoogleAuth::oauth(&cfg.oauth_client_path, &cfg.oauth_token_path, http.clone()),
        };
        Self { http, auth: auth.unwrap(), folder: folder.into(), shots: Vec::new() }
    }

    /// One picture of `tabs`, one under the other.
    pub async fn shoot(&mut self, spreadsheet_id: &str, title: &str, phase: &str, tabs: &[&str]) -> Result<()> {
        let zip = self.export(spreadsheet_id).await?;
        let png = root().join(&self.folder).join(format!("{:02} {phase}.png", self.shots.len() + 1));
        let work = std::env::temp_dir().join(format!("risen-season-{}", std::process::id()));
        let (title, tabs) = (format!("{title}: {phase}"), tabs.iter().map(|t| t.to_string()).collect::<Vec<_>>());
        let out = png.clone();
        tokio::task::spawn_blocking(move || {
            let result = photograph(&work, &zip, &title, &tabs, &out);
            let _ = std::fs::remove_dir_all(&work);
            result
        })
        .await??;
        self.shots.push((phase.into(), png));
        Ok(())
    }

    /// The whole sheet as zipped web pages, one per tab.
    async fn export(&self, spreadsheet_id: &str) -> Result<Vec<u8>> {
        let url = format!("https://www.googleapis.com/drive/v3/files/{spreadsheet_id}/export");
        let mut delay = Duration::from_secs(2);
        loop {
            let request = self.http.get(&url).query(&[("mimeType", "application/zip")]);
            let response = request.bearer_auth(self.auth.token().await?).send().await?;
            let status = response.status();
            if status.is_success() {
                return Ok(response.bytes().await?.to_vec());
            }
            let busy = status.is_server_error() || status.as_u16() == 429;
            let text = response.text().await?;
            ensure!(busy && delay < Duration::from_secs(60), "exporting the sheet failed ({status}): {text}");
            tokio::time::sleep(delay).await;
            delay *= 2;
        }
    }
}

fn photograph(work: &Path, zip: &[u8], title: &str, tabs: &[String], png: &Path) -> Result<()> {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work)?;
    std::fs::write(work.join("sheet.zip"), zip)?;
    unzip(work)?;

    // Every tab's page names its styles .s0, .s1…, so each one's styles are nested under its own class.
    let mut body = String::new();
    for (i, tab) in tabs.iter().enumerate() {
        let page = std::fs::read_to_string(work.join(format!("{tab}.html"))).with_context(|| format!("no tab `{tab}`"))?;
        let page = page
            .replace("<style type=\"text/css\">", &format!("<style>.tab{i} {{"))
            .replace("</style>", "}</style>");
        body.push_str(&format!("<h2>{tab}</h2><div class=\"tab{i}\">{page}</div>"));
    }
    let html = format!(
        "<!DOCTYPE html><meta charset=\"utf-8\"><style>html{{background:#fff}}\
         body{{margin:0;padding:16px;width:max-content;font-family:Arial}}h1{{font-size:22px;margin:0}}\
         h2{{font-size:15px;margin:18px 0 6px;color:#444}}</style><body><h1>{title}</h1>{body}\
         <script>onload=()=>{{const b=document.body;document.title=`size ${{b.offsetWidth}}x${{b.offsetHeight}}.`}}</script>"
    );
    let file = work.join("page.html");
    std::fs::write(&file, html)?;

    // Once to measure the page, once to photograph it at that size.
    let dom = browser(work, &["--dump-dom".into()], &file)?;
    let size = dom.split("<title>size ").nth(1).and_then(|s| s.split('.').next()).context("the page has no size")?;
    let (w, h) = size.split_once('x').context("the page has no size")?;
    browser(work, &[format!("--window-size={w},{h}"), format!("--screenshot={}", png.display())], &file)?;
    ensure!(png.exists(), "the browser made no screenshot");
    Ok(())
}

fn browser(work: &Path, args: &[String], page: &Path) -> Result<String> {
    let out = Command::new(find_browser()?)
        .args(["--headless", "--disable-gpu", "--no-first-run", "--hide-scrollbars"])
        .arg(format!("--user-data-dir={}", work.join("profile").display()))
        .args(args)
        .arg(page)
        .output()
        .context("starting the browser")?;
    ensure!(out.status.success(), "the browser failed: {}", String::from_utf8_lossy(&out.stderr));
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `CHROME_BINARY`, else Chrome, Edge or Chromium where they are usually installed.
fn find_browser() -> Result<PathBuf> {
    let usual = [
        "C:/Program Files/Google/Chrome/Application/chrome.exe",
        "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
    ];
    std::env::var("CHROME_BINARY")
        .into_iter()
        .chain(usual.map(String::from))
        .map(PathBuf::from)
        .find(|p| p.exists())
        .context("no Chrome or Edge found; set CHROME_BINARY to its path")
}

fn unzip(work: &Path) -> Result<()> {
    // Windows' own tar reads zip files; another tar on the PATH (Git's) may not.
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        ("C:/Windows/System32/tar.exe", &["-xf", "sheet.zip"])
    } else {
        ("unzip", &["-q", "sheet.zip"])
    };
    let out = Command::new(program).args(args).current_dir(work).output().context("unpacking the exported sheet")?;
    ensure!(out.status.success(), "unpacking the exported sheet failed: {}", String::from_utf8_lossy(&out.stderr));
    Ok(())
}

/// A page with every screenshot, by tournament. `albums`: season title, sheet link, album.
pub fn write_index(albums: &[(&str, &str, &Album)]) -> PathBuf {
    let mut html = String::from(
        "<!DOCTYPE html><meta charset=\"utf-8\"><title>Season screenshots</title>\
         <style>body{font-family:Arial;margin:24px}img{max-width:100%;border:1px solid #ccc}</style>",
    );
    for (title, url, album) in albums {
        html.push_str(&format!("<h1><a href=\"{url}\">{title}</a></h1>"));
        for (phase, png) in &album.shots {
            let file = png.file_name().unwrap().to_string_lossy();
            let src = format!("{}/{file}", album.folder).replace(' ', "%20");
            html.push_str(&format!("<h3>{phase}</h3><a href=\"{src}\"><img loading=\"lazy\" src=\"{src}\"></a>"));
        }
    }
    let path = root().join("index.html");
    std::fs::write(&path, html).unwrap();
    path
}

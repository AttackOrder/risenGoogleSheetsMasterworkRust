#!/usr/bin/env python3
"""
Cross-platform (Windows, macOS, Linux) account scraper using SeleniumBase UC mode
with AdGuard DNS ad-blocking.

Reads a JSON request from stdin:
  {
    "game_name": "Hide on matcha",
    "tag_line": "OwO",
    "region": "na",
    "peak_seasons": [2025, 2026],
    "game_seasons": [2025, 2026]
  }

Outputs a single JSON object to stdout:
  {
    "status": "ok" | "not_found" | "failed",
    "current": "Emerald 2 40 LP" | null,
    "season_peaks": {"2025": "...", "2026": "..."},
    "games": {"2025": 120, "2026": 160},
    "error": "..."
  }
"""

from __future__ import annotations

import contextlib
import json
import os
import re
import sys
import time
import urllib.parse
from typing import Any

ADGUARD_ARGS = (
    "--force-secure-dns-mode=secure,"
    "--force-secure-dns-templates=https://dns.adguard-dns.com/dns-query,"
    "--lang=en-US"
)

TIERS = (
    "Iron|Bronze|Silver|Gold|Platinum|Emerald|Diamond|Master|Grandmaster|Challenger"
)
APEX_TIERS = "Master|Grandmaster|Challenger"
DIV_TIERS = "Iron|Bronze|Silver|Gold|Platinum|Emerald|Diamond"
TIER_ORDER = {
    "iron": 0,
    "bronze": 1,
    "silver": 2,
    "gold": 3,
    "platinum": 4,
    "plat": 4,
    "emerald": 5,
    "diamond": 6,
    "master": 7,
    "grandmaster": 8,
    "gm": 8,
    "challenger": 9,
    "chall": 9,
}
ROMAN_MAP = {"I": 1, "II": 2, "III": 3, "IV": 4}

ALL_CHAMPIONS_RE = re.compile(r"All champions\s*\n\s*([\d,]+)W\s*\n\s*([\d,]+)L")
SEASON_OPTION_RE = re.compile(r"^Season (\d{4})(?: S\d)?$")
LOG_TOOLTIP_RANK_RE = re.compile(
    r"Ranked Solo/Duo.*?reached\s+(.*?)\s+during", re.IGNORECASE | re.DOTALL
)
RANK_EXTRACT_RE = re.compile(
    rf"\b(?:({APEX_TIERS})(?:[,\s()]*([\d,]+)\s*LP)?|({DIV_TIERS})\s+(I{{1,3}}|IV|[1-4])\b(?:[,\s()]*([\d,]+)\s*LP)?)\b",
    re.IGNORECASE,
)
OPGG_SOLO_RANK_RE = re.compile(
    rf"\nRanked Solo/Duo\n((?:{TIERS})(?: [1-4])?)\n([\d,]+) LP"
)


def log(msg: str) -> None:
    print(f"[scrape_account] {msg}", file=sys.stderr, flush=True)


def clean_rank(raw: str | None) -> str | None:
    """Normalizes a rank string into a form `risen_shared::rank::Rank::parse` accepts."""
    if not raw:
        return None
    text = re.sub(r"\s+", " ", raw).strip()
    if not text or "unranked" in text.lower():
        return None
    m = RANK_EXTRACT_RE.search(text)
    if not m:
        return None
    if m.group(1):
        tier = m.group(1).capitalize()
        lp = m.group(2)
        parts = [tier]
    else:
        tier = m.group(3).capitalize()
        div = m.group(4)
        lp = m.group(5)
        div_num = ROMAN_MAP.get(div.upper()) or int(div)
        parts = [tier, str(div_num)]
    if lp:
        parts.append(f"{lp.replace(',', '')} LP")
    return " ".join(parts)


def rank_sort_key(rank_str: str) -> tuple[int, int, int]:
    """Comparable tuple matching `risen_shared::rank::Rank` ordering."""
    cleaned = rank_str.replace(",", "")
    words = [w for w in cleaned.split() if w.lower() != "lp"]
    if not words:
        return (-1, 0, 0)
    tier = TIER_ORDER.get(words[0].lower(), -1)
    if tier >= TIER_ORDER["master"]:
        lp = int(words[1]) if len(words) > 1 and words[1].isdigit() else 0
        return (tier, 0, lp)
    if len(words) < 2:
        return (-1, 0, 0)
    div = ROMAN_MAP.get(words[1].upper()) or (int(words[1]) if words[1].isdigit() else 5)
    lp = int(words[2]) if len(words) > 2 and words[2].isdigit() else 0
    return (tier, 5 - div, lp)


def parse_log_tooltip_peak(tooltip_text: str) -> str | None:
    """Extracts the Ranked Solo/Duo peak rank from a League of Graphs badge tooltip."""
    if not tooltip_text:
        return None
    # Stop before Ranked Flex / Ranked 5s / TFT sections so flex ranks cannot leak in.
    solo_section = re.split(
        r"Ranked\s+(?:Flex|5s|TFT)", tooltip_text, maxsplit=1, flags=re.IGNORECASE
    )[0]
    m = LOG_TOOLTIP_RANK_RE.search(solo_section)
    if not m:
        return None
    return clean_rank(m.group(1))


def parse_log_current_rank(html: str) -> str | None:
    """Extracts current Soloqueue rank from League of Graphs profile HTML."""
    from bs4 import BeautifulSoup

    soup = BeautifulSoup(html, "html.parser")
    for box in soup.select(".mainRankingBoxText, .rankingBox, .best-league"):
        text = box.get_text(" ", strip=True)
        if not re.search(r"\bSoloqueue\b|\bRanked Solo/Duo\b", text, re.IGNORECASE):
            continue
        if re.search(r"\bFlex\b|\bTFT\b", text, re.IGNORECASE):
            continue
        if "unranked" in text.lower():
            return None
        tier_el = box.select_one(".leagueTier")
        lp_el = box.select_one(".leaguePoints")
        if tier_el:
            combined = tier_el.get_text(" ", strip=True)
            if lp_el:
                combined = f"{combined} {lp_el.get_text(' ', strip=True)}"
            parsed = clean_rank(combined)
            if parsed:
                return parsed
        parsed = clean_rank(text)
        if parsed:
            return parsed
    return None


def parse_opgg_current_rank(body_text: str) -> str | None:
    """Fallback: parses current Solo/Duo rank from op.gg's visible text."""
    m = OPGG_SOLO_RANK_RE.search(body_text)
    if not m:
        return None
    return clean_rank(f"{m.group(1)} {m.group(2)} LP")


def parse_opgg_season_ids(options: list[list[str]]) -> dict[int, list[str]]:
    """Groups op.gg Champions season dropdown (value, label) pairs by year."""
    out: dict[int, list[str]] = {}
    for pair in options:
        if len(pair) < 2:
            continue
        value, label = str(pair[0]), str(pair[1]).strip()
        m = SEASON_OPTION_RE.match(label)
        if m:
            year = int(m.group(1))
            out.setdefault(year, []).append(value)
    return out


def parse_opgg_season_games(text: str) -> int | None:
    """Parses total solo queue games from op.gg's Champions page text."""
    m = ALL_CHAMPIONS_RE.search(text)
    if m:
        return int(m.group(1).replace(",", "")) + int(m.group(2).replace(",", ""))
    if "No matches recorded yet" in text:
        return 0
    return None


def is_challenge(title: str, text: str) -> bool:
    t = (title or "").lower()
    b = text or ""
    return (
        "just a moment" in t
        or "cloudflare" in t
        or "attention required" in t
        or "Verify you are human" in b
        or "Checking your browser" in b
        or "needs to review the security of your connection" in b
    )


def create_driver():
    from seleniumbase import Driver

    kwargs: dict[str, Any] = {
        "uc": True,
        "chromium_arg": ADGUARD_ARGS,
    }
    chrome_bin = os.environ.get("CHROME_BINARY", "").strip()
    if chrome_bin:
        kwargs["binary_location"] = chrome_bin

    headless_env = os.environ.get("SCRAPER_HEADLESS", "").strip().lower()
    if headless_env in ("1", "true", "yes"):
        kwargs["headless2"] = True
    elif sys.platform.startswith("linux") and not os.environ.get("DISPLAY"):
        # Inside Docker / headless Linux, UC mode needs Xvfb instead of headless Chrome.
        kwargs["xvfb"] = True

    # Redirect any SeleniumBase stdout messages to stderr so stdout stays pure JSON.
    with contextlib.redirect_stdout(sys.stderr):
        driver = Driver(**kwargs)
        try:
            driver.set_window_size(1920, 1080)
        except Exception:
            pass
    return driver


def open_and_wait_cf(driver, url: str, timeout: float = 20.0) -> tuple[str, str]:
    """Opens URL with UC reconnect and waits for Cloudflare challenge to clear."""
    with contextlib.redirect_stdout(sys.stderr):
        if hasattr(driver, "uc_open_with_reconnect"):
            driver.uc_open_with_reconnect(url, reconnect_time=4)
        else:
            driver.get(url)

    deadline = time.monotonic() + timeout
    clicked_captcha = False
    while True:
        title = driver.title or ""
        try:
            body = driver.execute_script(
                "return document.body ? document.body.innerText : ''"
            ) or ""
        except Exception:
            body = ""
        if not is_challenge(title, body):
            return title, body
        if not clicked_captcha and hasattr(driver, "uc_gui_click_captcha"):
            clicked_captcha = True
            try:
                with contextlib.redirect_stdout(sys.stderr):
                    driver.uc_gui_click_captcha()
            except Exception:
                pass
        if time.monotonic() >= deadline:
            return title, body
        time.sleep(1.0)


def fetch_leagueofgraphs(
    driver,
    game_name: str,
    tag_line: str,
    region: str,
    peak_seasons: list[int],
) -> tuple[str, dict[int, str], str | None, str | None]:
    """
    Returns (status, season_peaks, current_rank, error_message) where status is
    'ok', 'not_found', or 'failed'.
    """
    from bs4 import BeautifulSoup
    from selenium.webdriver.common.action_chains import ActionChains
    from selenium.webdriver.common.by import By

    url_name = urllib.parse.quote(game_name.replace(" ", ""))
    url_tag = urllib.parse.quote(tag_line.replace(" ", ""))
    url = f"https://www.leagueofgraphs.com/summoner/{region.lower()}/{url_name}-{url_tag}"
    log(f"Opening League of Graphs: {url}")

    title, body = open_and_wait_cf(driver, url, timeout=22.0)
    if is_challenge(title, body):
        return "failed", {}, None, "League of Graphs showed a Cloudflare challenge"

    time.sleep(3.0)
    try:
        body = driver.execute_script(
            "return document.body ? document.body.innerText : ''"
        ) or body
        title = driver.title or title
    except Exception:
        pass

    lower_body = body.lower()
    if (
        "summoner not found" in lower_body
        or "was not found" in lower_body
        or title.lower().startswith("not found")
    ):
        return "not_found", {}, None, "Summoner not found on League of Graphs"

    current_rank = parse_log_current_rank(driver.page_source or "")
    season_peaks: dict[int, str] = {}

    if peak_seasons:
        xpath_parts = [f"contains(text(), 'S{y}')" for y in peak_seasons]
        xpath = "//*[" + " or ".join(xpath_parts) + "]"
        badge_candidates = driver.find_elements(By.XPATH, xpath)
        seen_tags: set[str] = set()

        for badge in badge_candidates:
            try:
                tag_text = (badge.text or "").strip()
                if not tag_text or len(tag_text) > 40 or tag_text in seen_tags:
                    continue

                matched_year = None
                for y in peak_seasons:
                    if re.search(rf"S{y}(?!\d)", tag_text):
                        matched_year = y
                        break
                if matched_year is None:
                    continue

                tooltip_text = ""
                tooltip_attr_html = badge.get_attribute("tooltip")
                if tooltip_attr_html:
                    tooltip_text = (
                        BeautifulSoup(tooltip_attr_html, "html.parser")
                        .get_text(separator="\n")
                        .strip()
                    )

                if not tooltip_text:
                    try:
                        tooltip_elem = badge.find_element(By.XPATH, ".//tooltip")
                        tooltip_raw = tooltip_elem.get_attribute("innerHTML") or ""
                        tooltip_text = (
                            BeautifulSoup(tooltip_raw, "html.parser")
                            .get_text(separator="\n")
                            .strip()
                        )
                    except Exception:
                        pass

                if not tooltip_text:
                    tooltip_attr = (
                        badge.get_attribute("title")
                        or badge.get_attribute("data-tippy-content")
                        or badge.get_attribute("data-content")
                    )
                    if tooltip_attr:
                        tooltip_text = tooltip_attr

                if not tooltip_text:
                    ActionChains(driver).move_to_element(badge).perform()
                    time.sleep(0.5)
                    tooltips = driver.find_elements(
                        By.XPATH,
                        "//*[contains(@class, 'tippy-content') or contains(@class, 'tooltip')]",
                    )
                    for tt in tooltips:
                        if tt.is_displayed():
                            tooltip_text = (tt.text or "").strip()
                            break

                if tooltip_text:
                    seen_tags.add(tag_text)
                    peak = parse_log_tooltip_peak(tooltip_text)
                    if peak:
                        prev = season_peaks.get(matched_year)
                        if prev is None or rank_sort_key(peak) > rank_sort_key(prev):
                            season_peaks[matched_year] = peak
            except Exception as exc:
                log(f"Warning: could not process badge: {exc}")

    return "ok", season_peaks, current_rank, None


def wait_opgg_condition(driver, url: str, pred, timeout: float = 20.0) -> tuple[str, str, bool]:
    """Opens an op.gg URL and polls until `pred(text)` is true or timeout expires."""
    title, body = open_and_wait_cf(driver, url, timeout=timeout)
    if is_challenge(title, body):
        return title, body, False

    deadline = time.monotonic() + timeout
    while True:
        try:
            title = driver.title or ""
            body = driver.execute_script(
                "return document.body ? document.body.innerText : ''"
            ) or ""
        except Exception:
            title, body = "", ""
        if pred(body):
            return title, body, True
        if time.monotonic() >= deadline:
            return title, body, False
        time.sleep(0.5)


def fetch_opgg_games(
    driver,
    game_name: str,
    tag_line: str,
    region: str,
    game_seasons: list[int],
) -> tuple[str, dict[int, int], str | None, str | None]:
    """
    Returns (status, games_by_year, fallback_current_rank, error_message).
    """
    url_name = urllib.parse.quote(game_name, safe="-_.~")
    url_tag = urllib.parse.quote(tag_line, safe="-_.~")
    profile_url = f"https://op.gg/lol/summoners/{region.lower()}/{url_name}-{url_tag}"
    log(f"Opening op.gg profile: {profile_url}")

    def profile_ready(text: str) -> bool:
        return "Ranked Solo/Duo" in text or "No search results for" in text

    title, body, ok = wait_opgg_condition(driver, profile_url, profile_ready)
    if not ok:
        if is_challenge(title, body):
            return "failed", {}, None, "op.gg showed a bot check instead of the page"
        return "failed", {}, None, "op.gg profile page didn't load Ranked Solo/Duo"

    if "No search results for" in body:
        return "not_found", {}, None, "Summoner not found on op.gg"

    # Press op.gg's Update button if available, then reload.
    try:
        pressed = driver.execute_script(
            "const b=[...document.querySelectorAll('button')]"
            ".find(b=>b.innerText.trim()==='Update'&&!b.disabled);"
            "if(b){b.click();return true}return false"
        )
    except Exception:
        pressed = False

    if pressed:
        time.sleep(6.0)
        title, body, ok = wait_opgg_condition(driver, profile_url, profile_ready)
        if not ok:
            return "failed", {}, None, "op.gg profile reload timed out after Update"

    fallback_current = parse_opgg_current_rank(body)

    if not game_seasons:
        return "ok", {}, fallback_current, None

    champions_url = f"{profile_url}/champions?queue_type=SOLORANKED"
    title, body, ok = wait_opgg_condition(
        driver, champions_url, lambda t: "Season 20" in t or "No matches recorded yet" in t
    )
    if not ok:
        if is_challenge(title, body):
            return "failed", {}, fallback_current, "op.gg showed a bot check on Champions page"
        return "failed", {}, fallback_current, "couldn't load op.gg Champions page"

    try:
        options = driver.execute_script(
            "const s=[...document.querySelectorAll('select')]"
            ".find(s=>[...s.options].some(o=>/^Season 20/.test(o.text)));"
            "return s?[...s.options].map(o=>[o.value,o.text]):[]"
        ) or []
    except Exception:
        options = []

    ids = parse_opgg_season_ids(options)
    if not ids:
        return "failed", {}, fallback_current, "couldn't read op.gg's season list"

    games: dict[int, int] = {}
    for year in game_seasons:
        total = 0
        for sid in ids.get(year, []):
            season_url = f"{champions_url}&season_id={sid}"
            t_title, t_body, t_ok = wait_opgg_condition(
                driver, season_url, lambda t: parse_opgg_season_games(t) is not None
            )
            if not t_ok:
                if is_challenge(t_title, t_body):
                    return "failed", {}, fallback_current, f"op.gg showed a bot check on season {year}"
                return "failed", {}, fallback_current, f"op.gg season {year} games didn't load"
            total += parse_opgg_season_games(t_body) or 0
        games[year] = total

    return "ok", games, fallback_current, None


def scrape_account(payload: dict[str, Any]) -> dict[str, Any]:
    game_name = str(payload["game_name"])
    tag_line = str(payload["tag_line"])
    region = str(payload.get("region", "na"))
    peak_seasons = [int(y) for y in payload.get("peak_seasons", [2025, 2026])]
    game_seasons = [int(y) for y in payload.get("game_seasons", [2025, 2026])]

    max_retries = 2
    last_error = "unknown error"

    for attempt in range(max_retries):
        driver = None
        try:
            driver = create_driver()

            log_status, season_peaks, current_rank, log_err = fetch_leagueofgraphs(
                driver, game_name, tag_line, region, peak_seasons
            )
            if log_status == "not_found":
                return {"status": "not_found", "error": log_err}
            if log_status != "ok":
                last_error = log_err or "League of Graphs scrape failed"
                if attempt < max_retries - 1:
                    log(f"Retrying after League of Graphs error: {last_error}")
                    continue
                return {"status": "failed", "error": last_error}

            games: dict[int, int] = {}
            if game_seasons:
                opgg_status, games, opgg_current, opgg_err = fetch_opgg_games(
                    driver, game_name, tag_line, region, game_seasons
                )
                if opgg_status == "not_found":
                    return {"status": "not_found", "error": opgg_err}
                if opgg_status != "ok":
                    last_error = opgg_err or "op.gg scrape failed"
                    if attempt < max_retries - 1:
                        log(f"Retrying after op.gg error: {last_error}")
                        continue
                    return {"status": "failed", "error": last_error}
                if current_rank is None:
                    current_rank = opgg_current

            return {
                "status": "ok",
                "current": current_rank,
                "season_peaks": {str(k): v for k, v in season_peaks.items()},
                "games": {str(k): v for k, v in games.items()},
            }
        except Exception as exc:
            last_error = f"browser error: {exc}"
            log(f"Attempt {attempt + 1} failed: {last_error}")
            if attempt >= max_retries - 1:
                return {"status": "failed", "error": last_error}
        finally:
            if driver is not None:
                try:
                    driver.quit()
                except Exception:
                    pass
        time.sleep(2.0)

    return {"status": "failed", "error": last_error}


def main() -> int:
    try:
        raw = sys.stdin.read()
        payload = json.loads(raw)
    except Exception as exc:
        print(json.dumps({"status": "failed", "error": f"invalid scraper input: {exc}"}))
        return 0

    result = scrape_account(payload)
    print(json.dumps(result), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

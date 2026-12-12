#!/usr/bin/env python3
"""
Cross-platform (Windows, macOS, Linux) account scraper using SeleniumBase UC/CDP mode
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
import datetime
import json
import os
import re
import shutil
import sys
import tempfile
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
OPGG_SOLO_START_RE = re.compile(
    rf"\nRanked Solo/Duo\n(?:Unranked|(?:{TIERS}))"
)
OPGG_SOLO_END_RE = re.compile(r"\n(?:Ranked Flex|Ranked 5s)\n")
OPGG_SOLO_RANK_RE = re.compile(
    rf"^((?:{TIERS})(?: [1-4])?)\n([\d,]+) LP"
)
OPGG_TOP_TIER_RE = re.compile(
    rf"\n((?:{TIERS})(?: [1-4])?)\n([\d,]+) LP\nTop tier"
)
OPGG_CURRENT_SEASON_RE = re.compile(
    r"\bS(\d{4}) (?:play style|most-played champions)"
)
GRAPH_DD1_RE = re.compile(
    r"#graphDD1.*?const\s+graphData\s*=\s*(\[.*?\]);\s*const\s+lpData\s*=\s*(\{.*?\});\s*const\s+rankData\s*=\s*(\{.*?\});",
    re.DOTALL,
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
    solo_section = re.split(
        r"Ranked\s+(?:Flex|5s|TFT)", tooltip_text, maxsplit=1, flags=re.IGNORECASE
    )[0]
    m = LOG_TOOLTIP_RANK_RE.search(solo_section)
    if not m:
        return None
    return clean_rank(m.group(1))


def parse_log_badge_peaks(html: str, peak_seasons: list[int]) -> dict[int, str]:
    """Extracts completed-season Solo/Duo peaks from League of Graphs season badges."""
    from bs4 import BeautifulSoup

    soup = BeautifulSoup(html, "html.parser")
    peaks: dict[int, str] = {}
    if not peak_seasons:
        return peaks

    for badge in soup.select(".lolg-bs__tags-inner .tag, .tag[tooltip], [tooltip]"):
        tag_text = badge.get_text(" ", strip=True)
        if not tag_text or len(tag_text) > 50:
            continue
        matched_year = None
        for y in peak_seasons:
            if re.search(rf"S{y}(?!\d)", tag_text):
                matched_year = y
                break
        if matched_year is None:
            continue

        tooltip_raw = badge.get("tooltip") or ""
        if not tooltip_raw:
            tt = badge.select_one("tooltip")
            if tt:
                tooltip_raw = str(tt)
        if not tooltip_raw:
            tooltip_raw = (
                badge.get("title")
                or badge.get("data-tippy-content")
                or badge.get("data-content")
                or ""
            )
        if not tooltip_raw:
            continue

        tooltip_text = (
            BeautifulSoup(str(tooltip_raw), "html.parser")
            .get_text(separator="\n")
            .strip()
        )
        peak = parse_log_tooltip_peak(tooltip_text)
        if peak:
            prev = peaks.get(matched_year)
            if prev is None or rank_sort_key(peak) > rank_sort_key(prev):
                peaks[matched_year] = peak
    return peaks


def parse_log_graph_peaks(html: str, peak_seasons: list[int]) -> dict[int, str]:
    """
    Extracts Soloqueue season peaks from League of Graphs' #graphDD1 ranking history.
    Uses each point's own UTC timestamp, shifting early-January pre-reset points
    (before a January `null` reset gap in `graphData`) to the previous season.
    """
    if not peak_seasons:
        return {}
    m = GRAPH_DD1_RE.search(html)
    if not m:
        return {}
    try:
        graph_data = json.loads(m.group(1))
        lp_data = json.loads(m.group(2))
        rank_data = json.loads(m.group(3))
    except Exception:
        return {}

    season_starts: dict[int, int] = {}
    for i, pt in enumerate(graph_data):
        if not isinstance(pt, list) or len(pt) < 2:
            continue
        if pt[1] is None:
            dt = datetime.datetime.fromtimestamp(int(pt[0]) / 1000.0, datetime.timezone.utc)
            if dt.month == 1 and dt.day <= 25 and dt.year not in season_starts:
                for nxt in graph_data[i + 1 :]:
                    if isinstance(nxt, list) and len(nxt) >= 2 and nxt[1] is not None:
                        season_starts[dt.year] = int(nxt[0])
                        break

    peaks: dict[int, str] = {}
    wanted = set(peak_seasons)
    for ts_key, entry in rank_data.items():
        if not entry or entry.get("slug") == "all":
            continue
        ts = int(ts_key)
        dt = datetime.datetime.fromtimestamp(ts / 1000.0, datetime.timezone.utc)
        year = dt.year - 1 if (dt.month == 1 and dt.day <= 25 and dt.year in season_starts and ts < season_starts[dt.year]) else dt.year
        if year not in wanted:
            continue

        tier_str = entry.get("tierRankString")
        lp = lp_data.get(ts_key)
        lp_num = 0 if lp is None else int(lp)
        cleaned = clean_rank(f"{tier_str} {lp_num} LP")
        if not cleaned:
            continue
        prev = peaks.get(year)
        if prev is None or rank_sort_key(cleaned) > rank_sort_key(prev):
            peaks[year] = cleaned

    return peaks


def parse_log_current_rank(html: str) -> str | None:
    """Extracts current Soloqueue rank from League of Graphs profile HTML."""
    from bs4 import BeautifulSoup

    soup = BeautifulSoup(html, "html.parser")

    # Modern League of Graphs layout: `.lolg-pr__tab` containing `.lolg-pr__queue` == "Soloqueue".
    for tab in soup.select(".lolg-pr__tab"):
        queue_el = tab.select_one(".lolg-pr__queue")
        queue_text = queue_el.get_text(" ", strip=True) if queue_el else ""
        if not re.search(r"\bSoloqueue\b|\bRanked Solo/Duo\b", queue_text, re.IGNORECASE):
            continue
        if re.search(r"\bFlex\b|\b5s\b|\bTFT\b", queue_text, re.IGNORECASE):
            continue
        text = tab.get_text(" ", strip=True)
        if "unranked" in text.lower():
            return None
        parsed = clean_rank(text)
        if parsed:
            return parsed

    # Header badge fallback: `Diamond IV (Soloqueue)`.
    for badge in soup.select(".lolg-summoner-header__badge-queue"):
        text = badge.get_text(" ", strip=True)
        if re.search(r"\(Soloqueue\)", text, re.IGNORECASE):
            parsed = clean_rank(text)
            if parsed:
                return parsed

    # Legacy League of Graphs layout fallback.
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


def parse_opgg_profile(body_text: str) -> tuple[str | None, str | None, int | None]:
    """
    Parses op.gg's Ranked Solo/Duo box from visible text:
    returns (current_rank, top_tier_peak, current_season).
    """
    m_start = OPGG_SOLO_START_RE.search(body_text)
    if not m_start:
        return None, None, None
    rest = body_text[m_start.start() + len("\nRanked Solo/Duo\n") :]
    m_end = OPGG_SOLO_END_RE.search(rest)
    section = rest[: m_end.start()] if m_end else rest

    m_cur = OPGG_SOLO_RANK_RE.search(section)
    current = clean_rank(f"{m_cur.group(1)} {m_cur.group(2)} LP") if m_cur else None

    m_top = OPGG_TOP_TIER_RE.search(section)
    top_tier = clean_rank(f"{m_top.group(1)} {m_top.group(2)} LP") if m_top else None

    m_season = OPGG_CURRENT_SEASON_RE.search(body_text)
    current_season = int(m_season.group(1)) if m_season else None

    return current, top_tier, current_season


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


def sb_kwargs() -> dict[str, Any]:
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
    elif sys.platform.startswith("linux") and not os.environ.get("DISPLAY") and shutil.which("xauth"):
        kwargs["xvfb"] = True

    return kwargs


@contextlib.contextmanager
def ensure_linux_display():
    """Starts an Xvfb display on headless Linux if DISPLAY is unset and xauth is absent."""
    disp = None
    if sys.platform.startswith("linux") and not os.environ.get("DISPLAY") and not shutil.which("xauth"):
        try:
            from sbvirtualdisplay import Display

            with contextlib.redirect_stdout(sys.stderr):
                disp = Display(visible=0, size=(1920, 1080))
                disp.start()
        except Exception as exc:
            disp = None
            log(f"Warning: could not start sbvirtualdisplay: {exc}")
    try:
        yield
    finally:
        if disp is not None:
            try:
                disp.stop()
            except Exception:
                pass


def cdp_body_text(sb) -> str:
    try:
        val = sb.cdp.evaluate("document.body ? document.body.innerText : ''")
        return val if isinstance(val, str) else ""
    except Exception:
        return ""


def open_and_wait_cf(sb, url: str, timeout: float = 22.0) -> tuple[str, str]:
    """Opens URL in SeleniumBase CDP mode and solves/waits for Cloudflare challenges."""
    is_active = getattr(sb.driver, "is_cdp_mode_active", None)
    if callable(is_active) and is_active():
        sb.cdp.open(url)
    else:
        sb.activate_cdp_mode(url)
    sb.sleep(2.0)

    deadline = time.monotonic() + timeout
    solved_once = False
    while True:
        try:
            title = sb.cdp.get_title() or ""
        except Exception:
            title = ""
        body = cdp_body_text(sb)
        if not is_challenge(title, body):
            return title, body
        if not solved_once:
            solved_once = True
            try:
                sb.cdp.solve_captcha()
                sb.sleep(3.0)
                continue
            except Exception as exc:
                log(f"Captcha solve attempt note: {exc}")
        if time.monotonic() >= deadline:
            return title, body
        sb.sleep(1.0)


def fetch_leagueofgraphs(
    sb,
    game_name: str,
    tag_line: str,
    region: str,
    peak_seasons: list[int],
) -> tuple[str, dict[int, str], str | None, str | None]:
    """
    Returns (status, season_peaks, current_rank, error_message) where status is
    'ok', 'not_found', or 'failed'.
    """
    url_name = urllib.parse.quote(game_name.replace(" ", ""))
    url_tag = urllib.parse.quote(tag_line.replace(" ", ""))
    url = f"https://www.leagueofgraphs.com/summoner/{region.lower()}/{url_name}-{url_tag}"
    log(f"Opening League of Graphs: {url}")

    title, body = open_and_wait_cf(sb, url, timeout=25.0)
    if is_challenge(title, body):
        return "failed", {}, None, "League of Graphs showed a Cloudflare challenge"

    sb.sleep(2.0)
    body = cdp_body_text(sb) or body
    try:
        title = sb.cdp.get_title() or title
    except Exception:
        pass

    lower_body = body.lower()
    if (
        "summoner not found" in lower_body
        or "was not found" in lower_body
        or title.lower().startswith("not found")
    ):
        return "not_found", {}, None, "Summoner not found on League of Graphs"

    html = sb.cdp.get_page_source() or ""
    current_rank = parse_log_current_rank(html)

    # Combine badge peaks (completed seasons like S2025) and #graphDD1 peaks (active
    # seasons like 2026 before S2026 badge exists), taking the higher rank per season.
    season_peaks = parse_log_badge_peaks(html, peak_seasons)
    graph_peaks = parse_log_graph_peaks(html, peak_seasons)
    for year, rank_str in graph_peaks.items():
        prev = season_peaks.get(year)
        if prev is None or rank_sort_key(rank_str) > rank_sort_key(prev):
            season_peaks[year] = rank_str

    return "ok", season_peaks, current_rank, None


def wait_opgg_condition(sb, url: str, pred, timeout: float = 20.0) -> tuple[str, str, bool]:
    """Opens an op.gg URL in CDP mode and polls until `pred(text)` is true or timeout expires."""
    title, body = open_and_wait_cf(sb, url, timeout=timeout)
    if is_challenge(title, body):
        return title, body, False

    deadline = time.monotonic() + timeout
    while True:
        try:
            title = sb.cdp.get_title() or ""
        except Exception:
            title = ""
        body = cdp_body_text(sb)
        if pred(body):
            return title, body, True
        if time.monotonic() >= deadline:
            return title, body, False
        sb.sleep(0.5)


def fetch_opgg_profile_and_games(
    sb,
    game_name: str,
    tag_line: str,
    region: str,
    game_seasons: list[int],
) -> tuple[str, dict[int, int], str | None, str | None, int | None, str | None]:
    """
    Returns (status, games_by_year, fallback_current_rank, opgg_top_tier, opgg_current_season, error_message).
    """
    url_name = urllib.parse.quote(game_name, safe="-_.~")
    url_tag = urllib.parse.quote(tag_line, safe="-_.~")
    profile_url = f"https://op.gg/lol/summoners/{region.lower()}/{url_name}-{url_tag}"
    log(f"Opening op.gg profile: {profile_url}")

    def profile_ready(text: str) -> bool:
        return "Ranked Solo/Duo" in text or "No search results for" in text

    title, body, ok = wait_opgg_condition(sb, profile_url, profile_ready)
    if not ok:
        if is_challenge(title, body):
            return "failed", {}, None, None, None, "op.gg showed a bot check instead of the page"
        return "failed", {}, None, None, None, "op.gg profile page didn't load Ranked Solo/Duo"

    if "No search results for" in body:
        return "not_found", {}, None, None, None, "Summoner not found on op.gg"

    # Press op.gg's Update button if available, then reload.
    try:
        pressed = bool(
            sb.cdp.evaluate(
                "(() => { const b=[...document.querySelectorAll('button')]"
                ".find(b=>b.innerText.trim()==='Update'&&!b.disabled);"
                "if(b){b.click();return true}return false })()"
            )
        )
    except Exception:
        pressed = False

    if pressed:
        sb.sleep(6.0)
        title, body, ok = wait_opgg_condition(sb, profile_url, profile_ready)
        if not ok:
            return "failed", {}, None, None, None, "op.gg profile reload timed out after Update"

    fallback_current, opgg_top_tier, opgg_current_season = parse_opgg_profile(body)

    if not game_seasons:
        return "ok", {}, fallback_current, opgg_top_tier, opgg_current_season, None

    champions_url = f"{profile_url}/champions?queue_type=SOLORANKED"
    title, body, ok = wait_opgg_condition(
        sb, champions_url, lambda t: "Season 20" in t or "No matches recorded yet" in t
    )
    if not ok:
        if is_challenge(title, body):
            return "failed", {}, fallback_current, opgg_top_tier, opgg_current_season, "op.gg showed a bot check on Champions page"
        return "failed", {}, fallback_current, opgg_top_tier, opgg_current_season, "couldn't load op.gg Champions page"

    try:
        options = (
            sb.cdp.evaluate(
                "(() => { const s=[...document.querySelectorAll('select')]"
                ".find(s=>[...s.options].some(o=>/^Season 20/.test(o.text)));"
                "return s?[...s.options].map(o=>[o.value,o.text]):[] })()"
            )
            or []
        )
    except Exception:
        options = []

    ids = parse_opgg_season_ids(options)
    if not ids:
        return "failed", {}, fallback_current, opgg_top_tier, opgg_current_season, "couldn't read op.gg's season list"

    games: dict[int, int] = {}
    for year in game_seasons:
        total = 0
        for sid in ids.get(year, []):
            season_url = f"{champions_url}&season_id={sid}"
            t_title, t_body, t_ok = wait_opgg_condition(
                sb, season_url, lambda t: parse_opgg_season_games(t) is not None
            )
            if not t_ok:
                if is_challenge(t_title, t_body):
                    return "failed", {}, fallback_current, opgg_top_tier, opgg_current_season, f"op.gg showed a bot check on season {year}"
                return "failed", {}, fallback_current, opgg_top_tier, opgg_current_season, f"op.gg season {year} games didn't load"
            total += parse_opgg_season_games(t_body) or 0
        games[year] = total

    return "ok", games, fallback_current, opgg_top_tier, opgg_current_season, None


def scrape_account(payload: dict[str, Any]) -> dict[str, Any]:
    from seleniumbase import SB

    game_name = str(payload["game_name"])
    tag_line = str(payload["tag_line"])
    region = str(payload.get("region", "na"))
    peak_seasons = [int(y) for y in payload.get("peak_seasons", [2025, 2026])]
    game_seasons = [int(y) for y in payload.get("game_seasons", [2025, 2026])]

    max_retries = 2
    last_error = "unknown error"
    kwargs = sb_kwargs()

    orig_cwd = os.getcwd()
    with tempfile.TemporaryDirectory(prefix="risen_uc_") as tmpdir:
        os.chdir(tmpdir)
        try:
            for attempt in range(max_retries):
                try:
                    with contextlib.redirect_stdout(sys.stderr):
                        with ensure_linux_display():
                            with SB(**kwargs) as sb:
                                try:
                                    sb.driver.set_window_size(1920, 1080)
                                except Exception:
                                    pass

                                log_status, season_peaks, current_rank, log_err = fetch_leagueofgraphs(
                                    sb, game_name, tag_line, region, peak_seasons
                                )
                                if log_status == "not_found":
                                    return {"status": "not_found", "error": log_err}
                                if log_status != "ok":
                                    last_error = log_err or "League of Graphs scrape failed"
                                    if attempt < max_retries - 1:
                                        log(f"Retrying after League of Graphs error: {last_error}")
                                        continue
                                    return {"status": "failed", "error": last_error}

                                opgg_status, games, opgg_current, opgg_top_tier, opgg_current_season, opgg_err = fetch_opgg_profile_and_games(
                                    sb, game_name, tag_line, region, game_seasons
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
                                    "opgg_top_tier": opgg_top_tier,
                                    "opgg_current_season": opgg_current_season,
                                    "games": {str(k): v for k, v in games.items()},
                                }
                except Exception as exc:
                    last_error = f"browser error: {exc}"
                    log(f"Attempt {attempt + 1} failed: {last_error}")
                    if attempt >= max_retries - 1:
                        return {"status": "failed", "error": last_error}
                time.sleep(2.0)
        finally:
            os.chdir(orig_cwd)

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

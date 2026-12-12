import unittest
from scrape_account import (
    clean_rank,
    parse_log_current_rank,
    parse_log_tooltip_peak,
    parse_opgg_current_rank,
    parse_opgg_season_games,
    parse_opgg_season_ids,
    rank_sort_key,
)


class ScrapeAccountParserTests(unittest.TestCase):
    def test_clean_rank_formats(self):
        self.assertEqual(clean_rank("Diamond IV"), "Diamond 4")
        self.assertEqual(clean_rank("Diamond IV (50 LP)"), "Diamond 4 50 LP")
        self.assertEqual(clean_rank("Emerald II 83 LP"), "Emerald 2 83 LP")
        self.assertEqual(clean_rank("Master 350LP"), "Master 350 LP")
        self.assertEqual(clean_rank("Challenger 1,250 LP"), "Challenger 1250 LP")
        self.assertIsNone(clean_rank("Unranked"))

    def test_rank_ordering(self):
        self.assertLess(rank_sort_key("Emerald 1 99 LP"), rank_sort_key("Diamond 4 0 LP"))
        self.assertLess(rank_sort_key("Diamond 4"), rank_sort_key("Diamond 1"))
        self.assertLess(rank_sort_key("Master 200 LP"), rank_sort_key("Grandmaster 50 LP"))

    def test_parse_log_tooltip_peak(self):
        tip = "S2025\nRanked Solo/Duo\nThis player reached Diamond IV (42 LP) during S2025."
        self.assertEqual(parse_log_tooltip_peak(tip), "Diamond 4 42 LP")

        # Must not leak Ranked Flex when Solo/Duo has no rank.
        flex_only = "S2026\nRanked Solo/Duo: Unranked\nRanked Flex\nThis player reached Gold I during S2026."
        self.assertIsNone(parse_log_tooltip_peak(flex_only))

    def test_parse_log_current_rank(self):
        html = """
        <div class="mainRankingBoxText">
            <div class="queue">Soloqueue</div>
            <div class="leagueTier">Emerald I</div>
            <div class="leaguePoints">45 LP</div>
        </div>
        <div class="mainRankingBoxText">
            <div class="queue">Flex</div>
            <div class="leagueTier">Diamond II</div>
        </div>
        """
        self.assertEqual(parse_log_current_rank(html), "Emerald 1 45 LP")

    def test_parse_opgg_helpers(self):
        body = "Stats\nRanked Solo/Duo\nEmerald 2\n40 LP\n100W 90L\n"
        self.assertEqual(parse_opgg_current_rank(body), "Emerald 2 40 LP")

        ids = parse_opgg_season_ids([["33", "Season 2026"], ["31", "Season 2025"], ["29", "Season 2024 S3"]])
        self.assertEqual(ids, {2026: ["33"], 2025: ["31"], 2024: ["29"]})

        page = "All champions\n369W\n298L\n55%"
        self.assertEqual(parse_opgg_season_games(page), 667)
        self.assertEqual(parse_opgg_season_games("No matches recorded yet."), 0)
        self.assertIsNone(parse_opgg_season_games("Loading..."))


if __name__ == "__main__":
    unittest.main()

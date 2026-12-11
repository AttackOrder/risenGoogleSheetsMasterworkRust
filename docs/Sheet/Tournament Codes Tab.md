---
tags: [sheet]
---
# Tournament Codes Tab

Code: `write_codes` in `discordBot/src/sheet/mod.rs`. Tab name: `TOURNAMENT CODES`.

## Layout
```text
Row 1   Codes: Week 3 (September 26)
Row 2   Matchup     | Game 1 | Game 2 | Game 3 | Game 4 | Game 5
Row 3+  GGS vs CBT  | code   | code   | code   |        |
```
Each run of [[generatecodes command]] clears the tab and writes the codes for **one match date**:
one row per match, one code per possible game (3 for best of three, 5 for best of five). The title
row says which week or round and date the codes are for.

Codes are placeholders (`PLACEHOLDER-…-G1`) until the Riot API is connected; see
[[Riot Tournament Codes]].

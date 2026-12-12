//! Captain commands: /replacemember, /subin, /reportmatch.

use super::{is_admin, log, reply, vet_players, Context, Error};
use risen_shared::vetting::VetStatus;
use crate::league::{self, date_label, Progress};
use crate::schedule::playoffs::PlayoffResult;
use crate::schedule::stage::Stage;
use crate::sheet::tiebreakers::{self, TiebreakerResult};
use crate::season;
use crate::sheet::bracket::BracketTab;
use crate::sheet::schedule_tab::ScheduleTab;
use crate::sheet::teams::{Slot, TeamRow, TeamsTab};
use anyhow::{bail, Context as _};
use poise::serenity_prelude as serenity;
use risen_shared::{opgg, RiotId};

#[derive(Debug, Clone, Copy, poise::ChoiceParameter)]
pub enum RoleChoice {
    Top,
    Jungle,
    Mid,
    Bottom,
    Support,
}

impl From<RoleChoice> for Slot {
    fn from(r: RoleChoice) -> Self {
        match r {
            RoleChoice::Top => Slot::Top,
            RoleChoice::Jungle => Slot::Jungle,
            RoleChoice::Mid => Slot::Mid,
            RoleChoice::Bottom => Slot::Bottom,
            RoleChoice::Support => Slot::Support,
        }
    }
}

/// Replace a starter: give the new player's na.op.gg or multi.op.gg link. They are vetted first.
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn replacemember(
    ctx: Context<'_>,
    #[description = "Tournament name (e.g. Unstoppable) or the sheet's full title"] tournament: String,
    #[description = "Your team's tag, e.g. GGS"] team_tag: String,
    #[description = "Role to replace"] player_role: RoleChoice,
    #[description = "New player: na.op.gg link, multi.op.gg link (their main + alts) or Riot ID"] new_player: String,
    #[rename = "override"]
    #[description = "Admins only. True: skip vetting (after checking a held or denied player)"]
    override_vetting: Option<bool>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    replace_slot(ctx, player_role.into(), &new_player, &tournament, &team_tag, override_vetting == Some(true)).await
}

/// Fill a sub slot: give the new player's na.op.gg or multi.op.gg link. They are vetted first.
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn subin(
    ctx: Context<'_>,
    #[description = "Tournament name (e.g. Unstoppable) or the sheet's full title"] tournament: String,
    #[description = "Your team's tag, e.g. GGS"] team_tag: String,
    #[description = "Sub slot (1–5)"]
    #[min = 1]
    #[max = 5]
    sub_slot: u8,
    #[description = "New player: na.op.gg link, multi.op.gg link (their main + alts) or Riot ID"] new_player: String,
    #[rename = "override"]
    #[description = "Admins only. True: skip vetting (after checking a held or denied player)"]
    override_vetting: Option<bool>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    replace_slot(ctx, Slot::Sub(sub_slot), &new_player, &tournament, &team_tag, override_vetting == Some(true)).await
}

/// The team with this tag, if `user` may change its roster: its captain, or an admin.
pub fn roster_team<'a>(teams: &'a TeamsTab, tag: &str, user: u64, admin: bool) -> anyhow::Result<&'a TeamRow> {
    let tag = tag.trim();
    let team = teams.find_tag(tag).with_context(|| format!("no team with tag `{tag}` in this tournament"))?;
    if !admin && team.manager_id != Some(user) {
        bail!("you are not {}'s captain; only its captain or an admin can change its roster", team.tag);
    }
    Ok(team)
}

async fn replace_slot(
    ctx: Context<'_>,
    slot: Slot,
    input: &str,
    tournament: &str,
    team_tag: &str,
    overridden: bool,
) -> Result<(), Error> {
    let data = ctx.data();
    let admin = is_admin(ctx).await;
    if overridden && !admin {
        bail!("only admins can use `override`");
    }
    let region = data.cfg.league.region.clone();
    let accounts = opgg::parse_player_input(input, &region)?;
    let season = &season::resolve(&data.google, &data.cfg, tournament).await?;
    let teams = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
    let team = roster_team(&teams, team_tag, ctx.author().id.get(), admin)?;

    if !admin {
        if let Some(reason) = league::roster_lock(data, season, &team.tag).await? {
            bail!("{reason}");
        }
    }

    // Checked now to fail fast, and again under the lock after vetting (which takes minutes).
    roster_conflicts(&teams, &team.tag, slot, &accounts)?;

    let vet_text = if overridden {
        "⚠️ Vetting skipped: changed with `override`.".to_string()
    } else {
        let vetting = vet_players(ctx, season, vec![(slot.label(), accounts.clone())], false).await?;
        match vetting.status() {
            VetStatus::Approved => {}
            VetStatus::Denied => {
                return reply(ctx, format!("❌ Not approved; the roster was not changed.\n{}", vetting.lines())).await;
            }
            VetStatus::ManualReview => {
                let text = format!(
                    "🔍 **{}** {}: `{}` is held for manual review; the roster was not changed. An admin will \
                     check them and can make the change with `override: True`.\n{}",
                    team.tag,
                    slot.label(),
                    accounts[0],
                    vetting.lines()
                );
                log(ctx, format!("{text}\nRequested by {} ({}).", ctx.author().name, season.title)).await;
                return reply(ctx, text).await;
            }
        }
        vetting.lines()
    };

    let _guard = data.lock(&season.spreadsheet_id).await;
    let teams = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
    let team = teams.find_tag(&team.tag).context("the team is no longer on the sheet")?.clone();
    // The roster may have changed while the player was being vetted.
    let vacate = roster_conflicts(&teams, &team.tag, slot, &accounts)
        .map_err(|e| anyhow::anyhow!("{e:#}. The roster changed while the player was being vetted; nothing was written."))?;
    let previous = team.players[slot.index()].text.clone();
    let mut requests = vec![teams.player_cell_request(team.row, slot, &accounts, teams.legend.new_player, &region)];
    if let Some(bench) = vacate {
        requests.push(teams.player_cell_request(team.row, bench, &[], teams.legend.rostered, &region));
    }
    if slot.is_starter() {
        let mut starters: Vec<_> = team.players[..5].iter().map(|p| p.accounts.first().cloned()).collect();
        starters[slot.index()] = accounts.first().cloned();
        let starters: Vec<_> = starters.into_iter().flatten().collect();
        requests.extend(teams.opgg_request(team.row, &starters, &region));
    }
    data.google.batch_update(&season.spreadsheet_id, requests).await?;

    let new_name = accounts[0].to_string();
    let mut change = if previous.is_empty() {
        format!("**{}** {}: `{new_name}` added (slot was empty)", team.tag, slot.label())
    } else {
        format!("**{}** {}: `{previous}` replaced by `{new_name}`", team.tag, slot.label())
    };
    if let Some(bench) = vacate {
        change.push_str(&format!(" (moved up from {}, which is now empty)", bench.label()));
    }
    let by = if overridden { format!("by {}, with override", ctx.author().name) } else { format!("by {}", ctx.author().name) };
    log(ctx, format!("🔁 {change} ({}, {by})\n{vet_text}", season.title)).await;
    reply(ctx, format!("✅ {change}\n{vet_text}")).await
}

/// Whether `accounts` can go into `team_tag`'s `slot`. A player already on the same team's bench
/// can be promoted to a starter slot: the bench slot to empty is returned.
fn roster_conflicts(teams: &TeamsTab, team_tag: &str, slot: Slot, accounts: &[RiotId]) -> anyhow::Result<Option<Slot>> {
    let mut vacate = None;
    for a in accounts {
        if let Some((t, s)) = teams.who_has(a) {
            let same_team = t.tag == team_tag;
            if same_team && s == slot {
                bail!("`{a}` is already {team_tag}'s {}", slot.label());
            } else if same_team && slot.is_starter() && !s.is_starter() {
                vacate = Some(s);
            } else {
                bail!("`{a}` is already on {} ({})", t.tag, s.label());
            }
        }
    }
    Ok(vacate)
}

/// Report a match result with a screenshot. Either team's captain (or an admin) can report.
#[poise::command(slash_command, guild_only, ephemeral)]
#[allow(clippy::too_many_arguments)]
pub async fn reportmatch(
    ctx: Context<'_>,
    #[description = "Tournament name (e.g. Unstoppable) or the sheet's full title"] tournament: String,
    #[description = "Week number (1, 2…), round of 12/16, quarterfinals, semifinals, finals, or tiebreaker1–3"]
    week: String,
    #[description = "Screenshot of the final game's result"] screenshot: serenity::Attachment,
    #[description = "Tag of the team that won the series"] winning_team_tag: String,
    #[description = "Tag of the team that lost the series"] losing_team_tag: String,
    #[description = "Games the winner won, e.g. 2"]
    #[min = 0]
    #[max = 9]
    winning_team_record: u32,
    #[description = "Games the loser won, e.g. 1"]
    #[min = 0]
    #[max = 9]
    losing_team_record: u32,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let data = ctx.data();
    let admin = is_admin(ctx).await;
    let Some(stage) = Stage::parse(&week) else {
        bail!(
            "Result not recorded: `{}` isn't a week. Use a week number (1, 2…), a playoff round (round of 12, \
             quarterfinals, semifinals, finals…), or tiebreaker1–3.",
            week.trim()
        );
    };
    let winner = winning_team_tag.trim().to_uppercase();
    let loser = losing_team_tag.trim().to_uppercase();
    if winner == loser {
        bail!("Result not recorded: the winning and losing team tags are the same (`{winner}`).");
    }
    if !screenshot.content_type.as_deref().unwrap_or("").starts_with("image/") {
        bail!("Result not recorded: the screenshot must be an image (PNG, JPG…).");
    }

    let mut season = season::resolve(&data.google, &data.cfg, &tournament).await?;
    let id = season.spreadsheet_id.clone();
    let teams = TeamsTab::load(&data.google, &id, &data.cfg.league.region).await?;
    let w_team = teams.find_tag(&winner).with_context(|| format!("no team with tag `{winner}`"))?.clone();
    let l_team = teams.find_tag(&loser).with_context(|| format!("no team with tag `{loser}`"))?.clone();
    let user = ctx.author().id.get();
    if !admin && w_team.manager_id != Some(user) && l_team.manager_id != Some(user) {
        bail!("only the captains of {winner} or {loser}, or an admin, can report this match");
    }

    let _guard = data.lock(&id).await;

    // Find the match the report is for. Re-reporting a recorded result is an admin correction.
    let mut playoff_target = None;
    let mut regular_target = None;
    let mut tiebreaker_tab = None;
    let regular_needed = data.cfg.league.regular_best_of / 2 + 1;
    let schedule = ScheduleTab::load(&data.google, &id, season.meta.match_rows).await?;
    // What the screenshot, reply and log call this match; playoff rounds use the bracket's name.
    let mut stage_label = stage.to_string();
    match stage {
        Stage::Week(n) => {
            let Some(w) = schedule.weeks.get(n - 1) else {
                bail!("Result not recorded: the schedule has {} weeks, so there is no Week {n}.", schedule.weeks.len());
            };
            let Some(m) = w.matches.iter().find(|m| m.involves(&winner, &loser)) else {
                let elsewhere: Vec<String> = schedule
                    .weeks
                    .iter()
                    .enumerate()
                    .filter(|(_, w)| w.matches.iter().any(|m| m.involves(&winner, &loser)))
                    .map(|(i, _)| format!("Week {}", i + 1))
                    .collect();
                let hint = if elsewhere.is_empty() {
                    "They have no regular-season match.".to_string()
                } else {
                    format!("They play in {}.", elsewhere.join(", "))
                };
                bail!("Result not recorded: {winner} and {loser} don't play each other in Week {n}. {hint}");
            };
            if m.is_reported() && !admin {
                bail!("Result not recorded: {winner} vs {loser} in Week {n} is already reported; ask an admin to correct it.");
            }
            check_series_score(regular_needed, "regular-season", winning_team_record, losing_team_record)?;
            regular_target = Some((n - 1, m));
        }
        Stage::Playoff(wanted) => {
            let Some(playoff) = season.meta.playoff.as_ref().filter(|p| !p.seeds.is_empty()) else {
                bail!("Result not recorded: the playoffs haven't been seeded yet.");
            };
            let names: Vec<String> =
                playoff.rounds.iter().map(|r| r.name.split(" (").next().unwrap_or(&r.name).to_string()).collect();
            let Some(round) = wanted.round_index(&names, playoff.bracket_size) else {
                bail!("Result not recorded: this bracket has no {stage}. Its rounds are {}.", names.join(", "));
            };
            stage_label = names[round].clone();
            let stage = &stage_label;
            let bracket = BracketTab::load(&data.google, &id).await?;
            let mut results = bracket.results(playoff);
            let found = playoff.matches.iter().filter(|m| m.round == round && !playoff.is_bye_match(m)).find(|m| {
                let (a, b) = playoff.sides(m, &results);
                let (Some(a), Some(b)) = (a.team(), b.team()) else { return false };
                [a, b].iter().any(|t| t.eq_ignore_ascii_case(&winner)) && [a, b].iter().any(|t| t.eq_ignore_ascii_case(&loser))
            });
            let Some(m) = found else {
                let next = playoff
                    .next_match_for(&winner, &results)
                    .filter(|(m, _)| {
                        let (a, b) = playoff.sides(m, &results);
                        [a.team(), b.team()].iter().flatten().any(|t| t.eq_ignore_ascii_case(&loser))
                    })
                    .map(|(m, _)| format!(" Their match is in the {}.", playoff.rounds[m.round].name.split(" (").next().unwrap_or("")))
                    .unwrap_or_default();
                bail!("Result not recorded: {winner} and {loser} don't play each other in the {stage}.{next}");
            };
            if results.contains_key(&m.id) {
                if !admin {
                    bail!("Result not recorded: {winner} vs {loser} in the {stage} is already reported; ask an admin to correct it.");
                }
                results.remove(&m.id);
            }
            check_series_score(data.cfg.league.playoff_best_of / 2 + 1, "playoff", winning_team_record, losing_team_record)?;
            playoff_target = Some((bracket, m.id.clone(), results));
        }
        Stage::Tiebreaker(n) => {
            // Tiebreakers are usually one game; a regular-season series score is accepted too.
            if !(winning_team_record == 1 && losing_team_record == 0) {
                check_series_score(regular_needed, "tiebreaker", winning_team_record, losing_team_record)
                    .map_err(|e| anyhow::anyhow!("{e} A single-game tiebreaker is reported as 1-0."))?;
            }
            let tab = tiebreakers::ensure_tab(&data.google, &id).await?;
            if let Some(prev) = tiebreakers::recorded_winner(&data.google, &id, n).await? {
                if !admin {
                    bail!("Result not recorded: Tiebreaker {n} is already reported (won by {prev}); ask an admin to correct it.");
                }
            }
            tiebreaker_tab = Some((tab, n));
        }
    }
    // Upload the screenshot.
    let folder_id = match season.meta.screenshots_folder_id.clone() {
        Some(f) => f,
        None => {
            let folder = data
                .google
                .drive_find_or_create_folder(&format!("{} Screenshots", season.title), &data.cfg.google.shared_folder_id)
                .await?;
            season.meta.screenshots_folder_id = Some(folder.id.clone());
            season.save_meta(&data.google).await?;
            folder.id
        }
    };
    let bytes = screenshot.download().await.context("downloading the screenshot from Discord")?;
    let ext = screenshot.filename.rsplit('.').next().filter(|e| e.len() <= 5).unwrap_or("png");
    let file_name = format!("{stage_label} - {winner} {winning_team_record}-{losing_team_record} {loser}.{ext}");
    let mime = screenshot.content_type.clone().unwrap_or_else(|| "image/png".into());
    let uploaded = data.google.drive_upload(&file_name, &mime, bytes, &folder_id).await?;
    let link = uploaded.web_view_link.unwrap_or_default();

    let score = format!("{winner} {winning_team_record}-{losing_team_record} {loser}");
    let mut follow_up = Vec::new();
    if let Some((bracket, mid, mut results)) = playoff_target {
        let playoff = season.meta.playoff.clone().expect("playoff target implies bracket");
        results.insert(
            mid.clone(),
            PlayoffResult {
                winner: winner.clone(),
                loser: loser.clone(),
                winner_games: winning_team_record,
                loser_games: losing_team_record,
            },
        );
        bracket.write_matches(&data.google, &id, &playoff, &results).await?;
        if playoff.final_match().is_some_and(|f| f.id == mid) {
            follow_up.push(format!("🏆 **{winner}** are the {} champions!", season.title));
        } else if let Some((next, date)) = playoff.next_match_for(&winner, &results) {
            let (a, b) = playoff.sides(next, &results);
            follow_up.push(format!(
                "{winner} advance to the {}: {} vs {} on {}.",
                playoff.rounds[next.round].name,
                a.label(),
                b.label(),
                date_label(date)
            ));
        }
    } else if let Some((tab, n)) = tiebreaker_tab {
        let result = TiebreakerResult {
            winner: &winner,
            loser: &loser,
            score: format!("{winning_team_record}-{losing_team_record}"),
            date: data.today().format("%-m/%-d/%Y").to_string(),
            screenshot: &link,
        };
        data.google.batch_update(&id, vec![tiebreakers::result_request(tab, n, &result)]).await?;
        follow_up.push(format!(
            "Written to the **{}** tab. Tiebreakers don't reseed the playoffs by themselves: if this decides \
             seeding, an admin reorders the tied teams on the Teams tab and runs /seedplayoffs.",
            tiebreakers::TAB
        ));
    } else if let Some((_, m)) = regular_target {
        let (left, right) = if m.left.eq_ignore_ascii_case(&winner) {
            (winning_team_record, losing_team_record)
        } else {
            (losing_team_record, winning_team_record)
        };
        ScheduleTab::write_scores(&data.google, &id, m, left, right).await?;
        let ties = league::refresh_standings(data, &season).await?.ties;
        match league::advance_regular_season(data, &mut season).await? {
            Progress::Nothing => {}
            Progress::SwissRoundPaired { week, pairs } => {
                let list: Vec<String> = pairs.iter().map(|(a, b)| format!("{a} vs {b}")).collect();
                follow_up.push(format!("📅 Week {week} is now paired: {}", list.join(", ")));
            }
            Progress::PlayoffsSeeded { seeds } => {
                follow_up.push(format!("🏆 Regular season complete. Playoff seeds: {seeds}"));
                if !ties.is_empty() {
                    let list: Vec<String> = ties.iter().map(|t| t.join("/")).collect();
                    follow_up.push(format!(
                        "⚠️ Ties the tiebreakers could not settle (seeded in sheet order): {}. An admin can reorder \
                         those rows on the Teams tab and run /seedplayoffs.",
                        list.join(", ")
                    ));
                }
            }
        }
    }

    let summary = format!("**{}** {stage_label}: {score}", season.title);
    log(
        ctx,
        format!("📝 {summary} (reported by {})\nScreenshot: {link}\n{}", ctx.author().name, follow_up.join("\n")),
    )
    .await;
    reply(ctx, format!("✅ Recorded {score}.\n{}", follow_up.join("\n"))).await
}

/// Rejects a score a series can't end with. `needed` is the wins needed (2 for best-of-3).
fn check_series_score(needed: u32, stage: &str, winner_games: u32, loser_games: u32) -> anyhow::Result<()> {
    if winner_games == needed && loser_games < needed {
        return Ok(());
    }
    let possible: Vec<String> = (0..needed).map(|l| format!("{needed}-{l}")).collect();
    let possible = match possible.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => possible.join(""),
    };
    bail!(
        "Result not recorded: {winner_games}-{loser_games} isn't a possible score. A best-of-{} {stage} series \
         ends {possible} (winning team's games first). Nothing was saved; run /reportmatch again with the right score.",
        needed * 2 - 1
    )
}

#[cfg(test)]
mod tests {
    use super::check_series_score;

    #[test]
    fn series_scores() {
        for (w, l) in [(2, 0), (2, 1)] {
            assert!(check_series_score(2, "regular-season", w, l).is_ok(), "{w}-{l}");
        }
        for (w, l) in [(3, 0), (1, 0), (2, 2), (0, 2), (1, 2)] {
            assert!(check_series_score(2, "regular-season", w, l).is_err(), "{w}-{l}");
        }
        let e = check_series_score(2, "regular-season", 3, 0).unwrap_err().to_string();
        assert_eq!(
            e,
            "Result not recorded: 3-0 isn't a possible score. A best-of-3 regular-season series ends 2-0 or 2-1 \
             (winning team's games first). Nothing was saved; run /reportmatch again with the right score."
        );
        assert!(check_series_score(3, "playoff", 3, 2).is_ok());
        let e = check_series_score(3, "playoff", 4, 1).unwrap_err().to_string();
        assert!(e.contains("A best-of-5 playoff series ends 3-0, 3-1 or 3-2"), "{e}");
    }
}

//! Captain commands: /replacemember, /subin, /reportmatch.

use super::{is_admin, log, reply, resolve_team, vet_players, Context, Error};
use risen_shared::vetting::VetStatus;
use crate::league::{self, date_label, Progress};
use crate::schedule::playoffs::PlayoffResult;
use crate::season;
use crate::sheet::bracket::BracketTab;
use crate::sheet::schedule_tab::ScheduleTab;
use crate::sheet::teams::{Slot, TeamsTab};
use crate::sheet;
use anyhow::{bail, Context as _};
use poise::serenity_prelude as serenity;
use risen_shared::opgg;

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

/// Replace one of your team's starters. The new player is vetted first.
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn replacemember(
    ctx: Context<'_>,
    #[description = "Role to replace"] player_role: RoleChoice,
    #[description = "New player: Riot ID or op.gg / multi op.gg link"] new_player: String,
    #[description = "Tournament (if you captain teams in more than one)"] tournament: Option<String>,
    #[description = "Admins only: team tag to act for"] team: Option<String>,
    #[rename = "override"]
    #[description = "Admins only. True: skip vetting (after checking a held or denied player)"]
    override_vetting: Option<bool>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    replace_slot(ctx, player_role.into(), &new_player, tournament.as_deref(), team.as_deref(), override_vetting == Some(true)).await
}

/// Put a player in one of your team's sub slots. The new player is vetted first.
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn subin(
    ctx: Context<'_>,
    #[description = "Sub slot (1–5)"]
    #[min = 1]
    #[max = 5]
    sub_slot: u8,
    #[description = "New player: Riot ID or op.gg / multi op.gg link"] new_player: String,
    #[description = "Tournament (if you captain teams in more than one)"] tournament: Option<String>,
    #[description = "Admins only: team tag to act for"] team: Option<String>,
    #[rename = "override"]
    #[description = "Admins only. True: skip vetting (after checking a held or denied player)"]
    override_vetting: Option<bool>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    replace_slot(ctx, Slot::Sub(sub_slot), &new_player, tournament.as_deref(), team.as_deref(), override_vetting == Some(true)).await
}

async fn replace_slot(
    ctx: Context<'_>,
    slot: Slot,
    input: &str,
    tournament: Option<&str>,
    team_tag: Option<&str>,
    overridden: bool,
) -> Result<(), Error> {
    let data = ctx.data();
    if overridden && !is_admin(ctx).await {
        bail!("only admins can use `override`");
    }
    let region = data.cfg.league.region.clone();
    let accounts = opgg::parse_player_input(input, &region)?;
    let tc = resolve_team(ctx, tournament, team_tag).await?;
    let (season, team) = (&tc.season, &tc.team);

    if !tc.as_admin {
        if let Some(reason) = league::roster_lock(data, season, &team.tag).await? {
            bail!("{reason}");
        }
    }

    // A player already on this team's bench can be promoted (their sub slot is freed).
    let mut vacate: Option<Slot> = None;
    for a in &accounts {
        if let Some((t, s)) = tc.teams.who_has(a) {
            let same_team = t.tag == team.tag;
            if same_team && s == slot {
                bail!("`{a}` is already {}'s {}", team.tag, slot.label());
            } else if same_team && slot.is_starter() && !s.is_starter() {
                vacate = Some(s);
            } else {
                bail!("`{a}` is already on {} ({})", t.tag, s.label());
            }
        }
    }

    let (growth_clause, peak_rank, vet_text) = if overridden {
        (false, None, "⚠️ Vetting skipped: changed with `override`.".to_string())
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
                     check op.gg and can make the change with `team: {}` and `override: True`.\n{}",
                    team.tag,
                    slot.label(),
                    accounts[0],
                    team.tag,
                    vetting.lines()
                );
                log(ctx, format!("{text}\nRequested by {} ({}).", ctx.author().name, season.title)).await;
                return reply(ctx, text).await;
            }
        }
        let v = vetting.resp.players.first().context("the autovetter returned no verdict")?;
        (v.growth_clause, v.peak_rank.clone(), vetting.lines())
    };

    let _guard = data.lock(&season.spreadsheet_id).await;
    let teams = TeamsTab::load(&data.google, &season.spreadsheet_id, &region).await?;
    let team = teams.find_tag(&team.tag).context("the team is no longer on the sheet")?.clone();
    let previous = team.players[slot.index()].text.clone();
    let color = if growth_clause { teams.legend.growth } else { teams.legend.new_player };
    let mut requests = vec![teams.player_cell_request(team.row, slot, &accounts, color, &region)];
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
    if growth_clause {
        sheet::append_gc_row(
            &data.google,
            &season.spreadsheet_id,
            &accounts[0].to_string(),
            peak_rank.as_deref().unwrap_or(""),
            &team.name,
            &team.tag,
            &data.today().format("%-m/%-d/%Y").to_string(),
        )
        .await?;
    }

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

/// Report a match result with a screenshot. Either team's captain (or an admin) can report.
#[poise::command(slash_command, guild_only, ephemeral)]
pub async fn reportmatch(
    ctx: Context<'_>,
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
    #[description = "Tournament (needed when several are running)"] tournament: Option<String>,
) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let data = ctx.data();
    let admin = is_admin(ctx).await;
    let winner = winning_team_tag.trim().to_uppercase();
    let loser = losing_team_tag.trim().to_uppercase();
    if winner == loser {
        bail!("the winning and losing teams are the same");
    }
    if !screenshot.content_type.as_deref().unwrap_or("").starts_with("image/") {
        bail!("the screenshot must be an image");
    }

    let mut season = season::resolve(&data.google, &data.cfg, tournament.as_deref()).await?;
    let id = season.spreadsheet_id.clone();
    let teams = TeamsTab::load(&data.google, &id, &data.cfg.league.region).await?;
    let w_team = teams.find_tag(&winner).with_context(|| format!("no team with tag `{winner}`"))?.clone();
    let l_team = teams.find_tag(&loser).with_context(|| format!("no team with tag `{loser}`"))?.clone();
    let user = ctx.author().id.get();
    if !admin && w_team.manager_id != Some(user) && l_team.manager_id != Some(user) {
        bail!("only the captains of {winner} or {loser}, or an admin, can report this match");
    }

    let _guard = data.lock(&id).await;

    // Playoffs first: is there a bracket match between these teams?
    let playoff_target = match season.meta.playoff.as_ref().filter(|p| !p.seeds.is_empty()) {
        Some(playoff) => {
            let bracket = BracketTab::load(&data.google, &id).await?;
            let mut results = bracket.results(playoff);
            let pending = playoff.find_match(&winner, &loser, &results).map(|m| m.id.clone());
            let reported = playoff
                .matches
                .iter()
                .filter(|m| {
                    results.get(&m.id).is_some_and(|r| {
                        (r.winner == winner && r.loser == loser) || (r.winner == loser && r.loser == winner)
                    })
                })
                .max_by_key(|m| m.round)
                .map(|m| m.id.clone());
            match (pending, reported) {
                (Some(mid), _) => Some((bracket, mid, results)),
                (None, Some(mid)) if admin => {
                    results.remove(&mid);
                    Some((bracket, mid, results))
                }
                (None, Some(_)) => bail!("this playoff match is already reported; ask an admin to correct it"),
                (None, None) => None,
            }
        }
        None => None,
    };

    let (needed, stage) = if playoff_target.is_some() {
        (data.cfg.league.playoff_best_of / 2 + 1, "playoff")
    } else {
        (data.cfg.league.regular_best_of / 2 + 1, "regular-season")
    };
    if winning_team_record != needed || losing_team_record >= needed {
        bail!(
            "a best-of-{} {stage} series ends {needed}-0 to {needed}-{}; got {winning_team_record}-{losing_team_record}",
            needed * 2 - 1,
            needed - 1
        );
    }

    // Find the regular-season match if it isn't a playoff one.
    let schedule = ScheduleTab::load(&data.google, &id, season.meta.match_rows).await?;
    let regular_target = if playoff_target.is_none() {
        let candidates: Vec<(usize, &crate::sheet::schedule_tab::MatchSlot)> = schedule
            .weeks
            .iter()
            .enumerate()
            .flat_map(|(w, week)| week.matches.iter().map(move |m| (w, m)))
            .filter(|(_, m)| m.involves(&winner, &loser))
            .collect();
        if candidates.is_empty() {
            bail!("{winner} and {loser} have no scheduled match");
        }
        match candidates.iter().find(|(_, m)| !m.is_reported()) {
            Some(c) => Some(*c),
            None if admin => candidates.last().copied(),
            None => bail!("{winner} vs {loser} is already reported; ask an admin to correct it"),
        }
    } else {
        None
    };

    // Upload the screenshot.
    let stage_label = match (&playoff_target, &regular_target) {
        (Some((_, mid, _)), _) => {
            let playoff = season.meta.playoff.as_ref().expect("playoff target implies bracket");
            let m = playoff.matches.iter().find(|m| &m.id == mid).expect("match exists");
            playoff.rounds[m.round].name.split(" (").next().unwrap_or("Playoffs").to_string()
        }
        (None, Some((w, _))) => format!("Week {}", w + 1),
        _ => unreachable!("one target is always set"),
    };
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
    } else if let Some((_, m)) = regular_target {
        let (left, right) = if m.left.eq_ignore_ascii_case(&winner) {
            (winning_team_record, losing_team_record)
        } else {
            (losing_team_record, winning_team_record)
        };
        ScheduleTab::write_scores(&data.google, &id, m, left, right).await?;
        let ties = league::refresh_standings(data, &season).await?;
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

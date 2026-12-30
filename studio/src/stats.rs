//! Scenario board Playtest page: filterable aggregate dashboard + playthrough table + detail.

use rune::{El, Family, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Field, Kit};
use std::sync::mpsc::{Receiver, TryRecvError};

use crate::model::{Section, Selection, Studio, Surface};
use crate::shell;
use crate::stats_jobs::{self, Reader};

const PAGE_SIZE: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Cohort {
    scenario: String,
    source: String,
    dice: String,
}

enum Query {
    Dashboard { cohort: Cohort, reuse_grid: bool },
    Detail,
}

#[derive(Default)]
pub(crate) struct Jobs {
    pub(crate) wake: Option<rune::Waker>,
    reader: Option<Reader>,
    sequence: u64,
    pending: Option<(u64, Query)>,
    scenario: Option<String>,
    grid_cohort: Option<Cohort>,
    error: Option<String>,
    page: usize,
    batch: Option<(String, Receiver<stats_jobs::Result>)>,
    batches: std::collections::HashMap<String, String>,
    replay: Option<(String, String, Receiver<stats_jobs::Result>)>,
    replay_notice: Option<String>,
}

impl Jobs {
    #[cfg(test)]
    pub(crate) fn fail(&mut self, error: &str) {
        self.error = Some(error.into());
    }

    pub(crate) fn cancel_read(&mut self) {
        self.pending = None;
        if let Some(reader) = &self.reader {
            reader.cancel_pending();
        }
    }

    fn submit(&mut self, query: Query, args: Vec<String>) {
        self.pending = None;
        self.error = None;
        if self.reader.is_none() {
            match Reader::start(self.wake.clone()) {
                Ok(reader) => self.reader = Some(reader),
                Err(err) => {
                    self.error = Some(format!("Could not start the Playtest worker: {err}"));
                    return;
                }
            }
        }
        self.sequence = self.sequence.wrapping_add(1);
        match self.reader.as_ref().unwrap().submit(self.sequence, args) {
            Ok(()) => self.pending = Some((self.sequence, query)),
            Err(error) => {
                self.reader = None;
                self.error = Some(error);
            }
        }
    }
}

fn context(s: &mut Studio, command: &str) -> Option<(Cohort, Vec<String>)> {
    let scene = s.open_scenario()?;
    let id = scene.id.clone();
    let file = scene.file.clone();
    if s.stats_jobs.scenario.as_ref() != Some(&id) {
        s.stats_jobs.cancel_read();
        s.stats_focus_campaign = None;
        s.stats_dashboard = None;
        s.stats_dossier = None;
        s.stats_jobs.grid_cohort = None;
        s.stats_jobs.page = 0;
        s.stats_jobs.scenario = Some(id.clone());
    }
    let cohort = Cohort {
        scenario: id.clone(),
        source: s.stats_filter.clone(),
        dice: s.stats_dice_filter.clone(),
    };
    let mut args = vec!["--cmd".into(), command.into(), "--scenario-id".into(), id];
    if !file.is_empty() {
        let path = crate::hold::scenarios_dir().join(file);
        args.extend(["--scenario".into(), path.to_string_lossy().into_owned()]);
    }
    Some((cohort, args))
}

fn add_filters(args: &mut Vec<String>, cohort: &Cohort) {
    args.extend([
        "--source".into(),
        cohort.source.clone(),
        "--dice".into(),
        cohort.dice.clone(),
    ]);
}

pub fn refresh_dashboard(s: &mut Studio) {
    request_dashboard(s, false);
}

/// Changing only focus doesn't change the underlying table cohort.
pub fn refresh_focus(s: &mut Studio) {
    request_dashboard(s, true);
}

fn request_dashboard(s: &mut Studio, reuse_grid: bool) {
    let Some((cohort, mut args)) = context(s, "dashboard") else {
        s.stats_jobs.cancel_read();
        s.stats_dashboard = None;
        s.stats_jobs.error = Some("Choose a scenario to see its playtests.".into());
        return;
    };
    if s.stats_jobs.grid_cohort.as_ref() != Some(&cohort) {
        s.stats_dashboard = None;
        s.stats_jobs.page = 0;
    }
    add_filters(&mut args, &cohort);
    if let Some(focus) = &s.stats_focus_campaign {
        args.extend(["--campaign".into(), focus.clone()]);
    }
    let reuse_grid = reuse_grid
        && s.stats_dashboard
            .as_ref()
            .and_then(|d| d["playthroughs"].as_array())
            .is_some();
    if reuse_grid {
        args.push("--omit-playthroughs".into());
    }
    s.stats_jobs
        .submit(Query::Dashboard { cohort, reuse_grid }, args);
}

pub fn refresh_dossier(s: &mut Studio, campaign_id: &str) {
    s.stats_dossier = None;
    s.stats_jobs.replay_notice = None;
    if let Some((cohort, mut args)) = context(s, "dossier") {
        add_filters(&mut args, &cohort);
        args.extend([
            "--campaign".into(),
            campaign_id.into(),
            "--no-compare".into(),
        ]);
        s.stats_jobs.submit(Query::Detail, args);
    }
}

pub fn run_batch(s: &mut Studio) {
    if s.stats_jobs.batch.is_some() {
        return;
    }
    let Some((cohort, mut args)) = context(s, "batch") else {
        return;
    };
    args.extend([
        "--n-det".into(),
        s.stats_n_det.max(0).to_string(),
        "--n-live".into(),
        s.stats_n_live.max(0).to_string(),
        "--step-cap".into(),
        "40".into(),
    ]);
    if !s.stats_use_llm {
        args.push("--no-llm".into());
    }
    match stats_jobs::start_job(args, s.stats_jobs.wake.clone()) {
        Ok(receiver) => {
            s.stats_jobs.batches.remove(&cohort.scenario);
            s.stats_jobs.batch = Some((cohort.scenario, receiver));
        }
        Err(err) => {
            s.stats_jobs
                .batches
                .insert(cohort.scenario, format!("Could not start batch: {err}"));
        }
    }
}

pub fn replay(s: &mut Studio, campaign_id: &str) {
    if s.stats_jobs.replay.is_some() {
        return;
    }
    let Some((cohort, mut args)) = context(s, "replay") else {
        return;
    };
    args.extend(["--campaign".into(), campaign_id.into()]);
    match stats_jobs::start_job(args, s.stats_jobs.wake.clone()) {
        Ok(receiver) => {
            s.stats_jobs.replay_notice = None;
            s.stats_jobs.replay = Some((cohort.scenario, campaign_id.into(), receiver));
        }
        Err(err) => s.stats_jobs.replay_notice = Some(format!("Could not start replay: {err}")),
    }
}

fn finish_read(s: &mut Studio, id: u64, result: stats_jobs::Result) -> bool {
    if s.stats_jobs
        .pending
        .as_ref()
        .is_none_or(|(current, _)| id != *current)
    {
        return false;
    }
    let (_, query) = s.stats_jobs.pending.take().unwrap();
    let mut value = match result {
        Ok(value) => value,
        Err(error) => {
            s.stats_jobs.error = Some(error);
            return true;
        }
    };
    match query {
        Query::Dashboard { cohort, reuse_grid } => {
            if reuse_grid
                && !value["playthroughs"].is_array()
                && let Some(previous) = &mut s.stats_dashboard
            {
                value["playthroughs"] = previous["playthroughs"].take();
            }
            let rows = value["playthroughs"].as_array().map_or(0, Vec::len);
            s.stats_jobs.page = s.stats_jobs.page.min(rows.saturating_sub(1) / PAGE_SIZE);
            s.stats_focus_campaign = value["filter"]["campaign"].as_str().map(str::to_owned);
            s.stats_jobs.grid_cohort = Some(cohort);
            s.stats_dashboard = Some(value);
        }
        Query::Detail => s.stats_dossier = Some(value),
    }
    true
}

fn try_job(receiver: &Receiver<stats_jobs::Result>) -> Option<stats_jobs::Result> {
    match receiver.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Disconnected) => {
            Some(Err("The playtest job stopped unexpectedly.".into()))
        }
        Err(TryRecvError::Empty) => None,
    }
}

/// Called by Rune on its event thread. Only nonblocking channel receives and
/// state swaps happen here; workers wake the window when results arrive.
pub fn poll(s: &mut Studio) -> bool {
    let visible = s.surface == Surface::Board && s.section == Section::Stats;
    if !visible && s.stats_jobs.pending.is_some() {
        s.stats_jobs.cancel_read();
    }
    let mut changed = false;
    while let Some(response) = s
        .stats_jobs
        .reader
        .as_ref()
        .map(|reader| reader.replies.try_recv())
    {
        match response {
            Ok((id, result)) => changed |= finish_read(s, id, result),
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => {
                s.stats_jobs.reader = None;
                if s.stats_jobs.pending.take().is_some() {
                    s.stats_jobs.error = Some("The Playtest worker stopped. Try Refresh.".into());
                    changed = true;
                }
                break;
            }
        }
    }
    if let Some(result) = s.stats_jobs.batch.as_ref().and_then(|(_, rx)| try_job(rx)) {
        let (scenario, _) = s.stats_jobs.batch.take().unwrap();
        let message = match result {
            Ok(value) => {
                let count = value["count"].as_u64().unwrap_or(0);
                let trimmed = value["notes"].as_array().is_some_and(|notes| {
                    notes
                        .iter()
                        .any(|note| note.as_str() == Some("wall_clock_budget"))
                });
                if trimmed {
                    format!("Stopped at the time limit. Saved {count} completed runs.")
                } else {
                    format!("Automated playtests finished ({count} runs).")
                }
            }
            Err(err) => format!("Batch did not finish: {err}"),
        };
        let same_scenario = s.scenario.as_ref() == Some(&scenario);
        s.stats_jobs.batches.insert(scenario, message);
        if same_scenario && visible && matches!(s.selection, Selection::StatsOverview) {
            // A failed job can also have saved some runs before failing.
            refresh_dashboard(s);
        } else if same_scenario {
            s.stats_jobs.grid_cohort = None;
        }
        changed |= visible;
    }
    if let Some(result) = s
        .stats_jobs
        .replay
        .as_ref()
        .and_then(|(_, _, rx)| try_job(rx))
    {
        let (scenario, campaign, _) = s.stats_jobs.replay.take().unwrap();
        if visible
            && s.scenario.as_ref() == Some(&scenario)
            && matches!(&s.selection, Selection::Playthrough(id) if *id == campaign)
        {
            let message = match result {
                Ok(value) if value["ok"].as_bool() == Some(true) => {
                    "Replay matched the final location and action results.".into()
                }
                Ok(value) => format!(
                    "Replay: {}",
                    value["message"]
                        .as_str()
                        .or_else(|| value["reason"].as_str())
                        .unwrap_or("diverged")
                ),
                Err(err) => format!("Replay failed: {err}"),
            };
            s.stats_jobs.replay_notice = Some(message);
        }
        changed |= visible;
    }
    changed
}

/// Left control rail: clearly separated Source / Dice / Actions groups.
pub fn sidebar(s: &Studio, k: &Kit) -> El {
    let mut rail = col()
        .key("stats-filter-rail")
        .w(240.0)
        .h_full()
        .min_h(0.0)
        .padding(12.0)
        .gap(14.0)
        .fill(shell::ink())
        .border_sides([0.0, 1.0, 0.0, 0.0], shell::bone().alpha(0.10));

    if let Selection::Playthrough(id) = &s.selection {
        let id = id.clone();
        return rail.child(shell::stack_title(k, "Playthrough")).child(
            Button::new("Refresh playthrough")
                .variant(ButtonVariant::Outline)
                .on_press(move |studio: &mut Studio| refresh_dossier(studio, &id))
                .build(k)
                .key("stats-refresh-playthrough"),
        );
    }

    rail = rail.child(shell::stack_title(k, "Filters"));

    rail = rail.child(filter_group(
        k,
        "Source",
        &[
            ("all", "All"),
            ("human", "Human"),
            ("cursor", "Cursor"),
            ("scripted", "Scripted"),
            ("unknown", "Unknown"),
        ],
        &s.stats_filter,
        |studio, id| {
            if studio.stats_filter != id {
                studio.stats_filter = id;
                refresh_dashboard(studio);
            }
        },
        "source",
    ));

    rail = rail.child(rail_divider("stats-div-source-dice"));

    rail = rail.child(filter_group(
        k,
        "Dice",
        &[("all", "All"), ("det", "Deterministic"), ("live", "Live")],
        &s.stats_dice_filter,
        |studio, id| {
            if studio.stats_dice_filter != id {
                studio.stats_dice_filter = id;
                refresh_dashboard(studio);
            }
        },
        "dice",
    ));

    rail = rail.child(rail_divider("stats-div-dice-actions"));

    let mut actions = col().w_full().gap(8.0).child(shell::kicker(k, "Actions"));
    actions = actions.child(
        Button::new("Refresh")
            .variant(ButtonVariant::Outline)
            .on_press(|studio: &mut Studio| refresh_dashboard(studio))
            .build(k)
            .key("stats-refresh")
            .w_full(),
    );
    if s.stats_focus_campaign.is_some() {
        actions = actions.child(
            Button::new("Clear selection")
                .variant(ButtonVariant::Ghost)
                .on_press(|studio: &mut Studio| studio.clear_stats_focus())
                .build(k)
                .key("stats-clear-focus")
                .w_full(),
        );
    }
    rail = rail.child(actions);

    shell::scrolling(rail).w(240.0).h_full().min_h(0.0)
}

fn rail_divider(key: &str) -> El {
    el().key(key)
        .w_full()
        .h(1.0)
        .fill(shell::bone().alpha(0.12))
}

fn filter_group(
    k: &Kit,
    title: &str,
    options: &[(&str, &str)],
    current: &str,
    on_pick: impl Fn(&mut Studio, String) + Clone + 'static,
    key: &str,
) -> El {
    let group = col()
        .w_full()
        .gap(8.0)
        .padding(10.0)
        .radius(8.0)
        .fill(shell::ink_deep())
        .border(1.0, shell::bone().alpha(0.10))
        .child(shell::kicker(k, title));

    let mut chips = col().w_full().gap(6.0);
    for (id, label) in options {
        let on = current == *id;
        let pick = (*id).to_string();
        let handler = on_pick.clone();
        chips = chips.child(
            Button::new(*label)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |studio: &mut Studio| handler(studio, pick.clone()))
                .build(k)
                .key(format!("stats-{key}-{id}"))
                .w_full(),
        );
    }
    group.child(chips)
}

pub fn canvas(s: &Studio, k: &Kit) -> El {
    match &s.selection {
        Selection::Playthrough(id) => detail_page(s, k, id),
        _ => dashboard_page(s, k),
    }
}

fn dashboard_page(s: &Studio, k: &Kit) -> El {
    let empty = s
        .stats_dashboard
        .as_ref()
        .and_then(|d| d.get("empty").and_then(|v| v.as_bool()))
        .unwrap_or(true);

    let mut page = col()
        .key("stats-canvas")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .gap(14.0)
        .padding(16.0);

    page = page.child(scorecard_header(s, k, empty));

    if let Some(error) = &s.stats_jobs.error {
        let text = if s.stats_dashboard.is_some() {
            format!("Could not refresh Playtest. Showing the last loaded data. {error}")
        } else {
            format!("Could not load Playtest. {error}")
        };
        page = page.child(shell::prose(k, &text));
    }

    if let Some(dash) = s.stats_dashboard.as_ref() {
        page = page.child(kpi_cards(k, dash));
        if empty {
            let filtered = s.stats_filter != "all" || s.stats_dice_filter != "all";
            page = page.child(shell::prose(
                k,
                if filtered {
                    "No playthroughs match these filters."
                } else {
                    "No playthroughs yet. Run automated playtests to seed the scorecard."
                },
            ));
        } else {
            page = page.child(charts_row(k, dash));
            page = page.child(playthrough_table(s, k, dash));
        }
        page = page.child(versions_table(k, dash));
    }
    if s.stats_dashboard.is_some() || s.stats_jobs.error.is_some() || s.stats_jobs.batch.is_some() {
        page = page.child(batch_controls(s, k));
    }

    shell::scrolling(page)
}

fn scorecard_header(s: &Studio, k: &Kit, empty: bool) -> El {
    let title = s
        .open_scenario()
        .map(|sc| sc.title.clone())
        .unwrap_or_else(|| "Scenario".into());
    let focused = s.stats_focus_campaign.is_some();
    let (pill, pill_fill) = if s.stats_jobs.pending.is_some() {
        ("UPDATING…".to_string(), shell::ink_raise())
    } else if s.stats_jobs.error.is_some() {
        ("REFRESH FAILED".to_string(), shell::color("#6B3A2A"))
    } else if empty {
        ("NO DATA".to_string(), shell::ink_raise())
    } else if focused {
        ("FOCUSED RUN".to_string(), shell::brass().alpha(0.28))
    } else {
        let runs = s
            .stats_dashboard
            .as_ref()
            .and_then(|d| d.get("kpi"))
            .and_then(|kpi| kpi.get("runs"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let win = s
            .stats_dashboard
            .as_ref()
            .and_then(|d| d.get("kpi"))
            .and_then(|kpi| kpi.get("win_rate"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        (
            format!("{runs} RUNS · WIN {win}%"),
            shell::color("#3D5A45").alpha(0.55),
        )
    };

    let mut strip = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .padding(14.0)
        .radius(8.0)
        .fill(shell::ink_deep())
        .border(1.0, shell::bone().alpha(0.12))
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .child(shell::stack_title(k, "Playtest scorecard"))
                .child(shell::prose(k, &title)),
        );

    if focused {
        strip = strip.child(
            Button::new("Clear focus")
                .variant(ButtonVariant::Ghost)
                .on_press(|studio: &mut Studio| studio.clear_stats_focus())
                .build(k)
                .key("stats-clear-focus-btn"),
        );
    }

    strip.child(
        text(pill)
            .font(TextStyle {
                size: 11.0,
                weight: 700.0,
                ..k.ty.small
            })
            .color(shell::cream())
            .px(10.0)
            .py(6.0)
            .radius(999.0)
            .fill(pill_fill)
            .border(1.0, shell::bone().alpha(0.16))
            .shrink(),
    )
}

fn detail_page(s: &Studio, k: &Kit, id: &str) -> El {
    let mut page = col()
        .key("stats-detail")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .gap(14.0)
        .padding(16.0);

    page = page.child(
        row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(
                Button::new("← Dashboard")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|studio: &mut Studio| studio.select_stats_overview())
                    .build(k)
                    .key("stats-detail-back"),
            )
            .child(shell::stack_title(k, "Playthrough").grow(1.0).min_w(0.0)),
    );
    page = page.child(shell::kicker(k, id));

    let Some(doc) = s.stats_dossier.as_ref() else {
        let status = s.stats_jobs.error.as_ref().map_or_else(
            || "Loading playthrough…".into(),
            |error| format!("Could not load playthrough. {error}"),
        );
        page = page.child(shell::prose(k, &status));
        return shell::scrolling(page);
    };

    if let Some(header) = doc.get("header") {
        let outcome = header
            .get("outcome")
            .and_then(|v| v.as_str())
            .unwrap_or("—");
        let source = header
            .get("play_source")
            .and_then(|v| v.as_str())
            .unwrap_or("—");
        let det = header
            .get("deterministic")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let place = header
            .get("last_location_name")
            .and_then(|v| v.as_str())
            .unwrap_or("—");
        let rev = header
            .get("revision_short")
            .and_then(|v| v.as_str())
            .unwrap_or("—");
        page = page.child(
            row()
                .w_full()
                .gap(8.0)
                .child(chip(k, "Outcome", outcome))
                .child(chip(k, "Source", source))
                .child(chip(k, "Dice", if det { "Deterministic" } else { "Live" }))
                .child(chip(k, "Place", place))
                .child(chip(k, "Rev", rev)),
        );

        let replayable = header
            .get("replayable")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let cid = id.to_string();
        if replayable {
            let replaying = s
                .stats_jobs
                .replay
                .as_ref()
                .is_some_and(|(_, run, _)| run == id);
            page = page.child(
                Button::new(if replaying { "Replaying…" } else { "Replay" })
                    .variant(ButtonVariant::Submit)
                    .disabled(s.stats_jobs.replay.is_some())
                    .on_press(move |studio: &mut Studio| replay(studio, &cid))
                    .build(k)
                    .key("stats-replay"),
            );
        } else {
            page = page.child(shell::prose(
                k,
                if det {
                    "Replay requires a recorded seed, scenario revision, and action log."
                } else {
                    "Live dice — not deterministically replayable."
                },
            ));
        }
        if let Some(message) = &s.stats_jobs.replay_notice {
            page = page.child(shell::prose(k, message));
        }
    }

    page = page.child(section_title(k, "Path"));
    page = page.child(path_list(k, doc));
    page = page.child(section_title(k, "Timeline"));
    page = page.child(timeline_table(k, doc));
    page = page.child(section_title(k, "Rolls"));
    page = page.child(rolls_table(k, doc));
    page = page.child(section_title(k, "Blocked"));
    page = page.child(blocked_list(k, doc));
    page = page.child(section_title(k, "Objectives"));
    page = page.child(objectives_list(k, doc));

    shell::scrolling(page)
}

fn chip(k: &Kit, role: &str, value: &str) -> El {
    col()
        .gap(2.0)
        .items_start()
        .shrink()
        .child(shell::kicker(k, role))
        .child(
            text(value.to_owned())
                .font(TextStyle {
                    size: 12.0,
                    weight: 600.0,
                    ..k.ty.small
                })
                .color(shell::bone())
                .px(8.0)
                .py(4.0)
                .radius(6.0)
                .fill(shell::ink_raise())
                .border(1.0, shell::bone().alpha(0.14))
                .shrink(),
        )
}

fn kpi_cards(k: &Kit, dash: &serde_json::Value) -> El {
    let kpi = dash.get("kpi").cloned().unwrap_or(serde_json::json!({}));
    let outcomes = dash
        .get("outcomes")
        .cloned()
        .unwrap_or(serde_json::json!({}));
    let runs = kpi.get("runs").and_then(|v| v.as_u64()).unwrap_or(0);
    let win = kpi.get("win_rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let loss = kpi.get("loss_rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let incomplete = kpi
        .get("incomplete_rate")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let won_n = outcomes.get("won").and_then(|v| v.as_u64()).unwrap_or(0);
    let lost_n = outcomes.get("lost").and_then(|v| v.as_u64()).unwrap_or(0);
    let incomplete_n = outcomes
        .get("incomplete")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        + outcomes.get("active").and_then(|v| v.as_u64()).unwrap_or(0);
    let median = kpi
        .get("median_events")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let p90 = kpi
        .get("p90_events")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let det_pct = kpi
        .get("deterministic_pct")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let insight = kpi_insight(dash);

    row()
        .w_full()
        .gap(10.0)
        .child(
            kpi_card(
                k,
                "RUNS",
                &runs.to_string(),
                &format!("{det_pct}% det"),
                &format!("Median events  {median}"),
                &format!("P90 events  {p90}"),
                &insight,
            )
            .grow(1.0)
            .min_w(0.0),
        )
        .child(
            kpi_card(
                k,
                "WIN RATE",
                &format!("{win}%"),
                &format!("{won_n} won"),
                &format!("Wins  {won_n}"),
                &format!("Share  {win}%"),
                if won_n == 0 {
                    "No completed wins in cohort"
                } else {
                    "Completed objectives observed"
                },
            )
            .grow(1.0)
            .min_w(0.0),
        )
        .child(
            kpi_card(
                k,
                "LOSS RATE",
                &format!("{loss}%"),
                &format!("{lost_n} lost"),
                &format!("Losses  {lost_n}"),
                &format!("Share  {loss}%"),
                if lost_n == 0 {
                    "No terminal losses logged"
                } else {
                    "Terminal failure outcomes"
                },
            )
            .grow(1.0)
            .min_w(0.0),
        )
        .child(
            kpi_card(
                k,
                "INCOMPLETE",
                &format!("{incomplete}%"),
                &format!("{incomplete_n} open"),
                &format!("Open  {incomplete_n}"),
                &format!("Share  {incomplete}%"),
                if incomplete >= 80.0 {
                    "Most runs stall before resolution"
                } else {
                    "Completion mix within cohort"
                },
            )
            .grow(1.0)
            .min_w(0.0),
        )
}

fn kpi_insight(dash: &serde_json::Value) -> String {
    if let Some(stuck) = dash.get("stuck").and_then(|v| v.as_array()) {
        if let Some(top) = stuck.first() {
            let kind = top
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("blocked");
            let count = top.get("count").and_then(|v| v.as_u64()).unwrap_or(0);
            return format!("Top friction  {kind} ×{count}");
        }
    }
    if let Some(routes) = dash.get("routes").and_then(|v| v.as_array()) {
        let mut ranked: Vec<&serde_json::Value> = routes.iter().collect();
        ranked.sort_by(|a, b| {
            let ar = a.get("rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let br = b.get("rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
            br.partial_cmp(&ar).unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(second) = ranked.get(1) {
            let name = second.get("name").and_then(|v| v.as_str()).unwrap_or("?");
            let rate = second.get("rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if rate < 100.0 {
                return format!("Coverage drops after  {name} ({rate}%)");
            }
        }
    }
    "No blocked attempts".into()
}

fn kpi_card(
    k: &Kit,
    label: &str,
    primary: &str,
    corner: &str,
    row_a: &str,
    row_b: &str,
    insight: &str,
) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .padding(14.0)
        .radius(8.0)
        .fill(shell::ink_deep())
        .border(1.0, shell::bone().alpha(0.12))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(shell::kicker(k, label).grow(1.0).min_w(0.0))
                .child(
                    text(corner.to_owned())
                        .font(TextStyle {
                            size: 11.0,
                            weight: 650.0,
                            ..k.ty.small
                        })
                        .color(shell::dark_kicker())
                        .shrink(),
                ),
        )
        .child(
            text(primary.to_owned())
                .font(TextStyle {
                    family: Family::Named("IM FELL English"),
                    size: 28.0,
                    weight: 400.0,
                    ..k.ty.body_medium
                })
                .color(shell::cream()),
        )
        .child(kpi_secondary(k, row_a))
        .child(kpi_secondary(k, row_b))
        .child(
            text(insight.to_owned())
                .font(TextStyle {
                    size: 11.0,
                    weight: 500.0,
                    ..k.ty.small
                })
                .color(shell::muted())
                .wrap()
                .w_full()
                .min_w(0.0)
                .pt(4.0),
        )
}

fn kpi_secondary(k: &Kit, line: &str) -> El {
    text(line.to_owned())
        .font(TextStyle {
            size: 12.0,
            weight: 500.0,
            ..k.ty.small
        })
        .color(shell::bone())
}

fn charts_row(k: &Kit, dash: &serde_json::Value) -> El {
    row()
        .w_full()
        .gap(10.0)
        .items_start()
        .child(
            chart_panel(
                k,
                "ROUTE COVERAGE",
                "Places reached across the cohort",
                routes_body(k, dash),
            )
            .grow(1.0)
            .min_w(0.0),
        )
        .child(
            chart_panel(
                k,
                "OUTCOME MIX",
                "Win / loss / incomplete share",
                outcome_stack(k, dash),
            )
            .grow(1.0)
            .min_w(0.0),
        )
        .child(
            chart_panel(
                k,
                "STUCK / FRICTION",
                "Blocked attempts by kind",
                stuck_bars(k, dash),
            )
            .grow(1.0)
            .min_w(0.0),
        )
}

fn chart_panel(k: &Kit, title: &str, subtitle: &str, body: El) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .padding(14.0)
        .radius(8.0)
        .fill(shell::ink_deep())
        .border(1.0, shell::bone().alpha(0.10))
        .child(shell::kicker(k, title))
        .child(
            text(subtitle.to_owned())
                .font(TextStyle {
                    size: 11.0,
                    weight: 500.0,
                    ..k.ty.small
                })
                .color(shell::muted())
                .wrap()
                .w_full()
                .min_w(0.0),
        )
        .child(body)
}

fn section_title(k: &Kit, title: &str) -> El {
    shell::kicker(k, title)
}

fn routes_body(k: &Kit, dash: &serde_json::Value) -> El {
    let Some(routes) = dash.get("routes").and_then(|v| v.as_array()) else {
        return shell::prose(k, "No route data.");
    };
    if routes.is_empty() {
        return shell::prose(k, "No places in manifest.");
    }
    let mut ranked: Vec<&serde_json::Value> = routes.iter().collect();
    ranked.sort_by(|a, b| {
        let ar = a.get("rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let br = b.get("rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
        br.partial_cmp(&ar).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut list = col().w_full().gap(6.0);
    for r in ranked.iter().take(8) {
        let name = r.get("name").and_then(|v| v.as_str()).unwrap_or("?");
        let rate = r.get("rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
        list = list.child(meter_row(k, name, rate, shell::brass()));
    }
    let disc = top_discovery_line(dash);
    if !disc.is_empty() {
        list = list.child(
            text(disc)
                .font(TextStyle {
                    size: 11.0,
                    weight: 500.0,
                    ..k.ty.small
                })
                .color(shell::muted())
                .wrap()
                .w_full()
                .min_w(0.0)
                .pt(6.0),
        );
    }
    list
}

fn top_discovery_line(dash: &serde_json::Value) -> String {
    let Some(rows) = dash.get("discoveries").and_then(|v| v.as_array()) else {
        return String::new();
    };
    let mut ranked: Vec<&serde_json::Value> = rows.iter().collect();
    ranked.sort_by(|a, b| {
        let ar = a.get("rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let br = b.get("rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
        br.partial_cmp(&ar).unwrap_or(std::cmp::Ordering::Equal)
    });
    ranked
        .first()
        .and_then(|r| {
            let name = r.get("name")?.as_str()?;
            let rate = r.get("rate")?.as_f64()?;
            Some(format!("Top discovery  {name} · {rate}%"))
        })
        .unwrap_or_default()
}

fn outcome_stack(k: &Kit, dash: &serde_json::Value) -> El {
    let kpi = dash.get("kpi");
    let win = kpi
        .and_then(|v| v.get("win_rate"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let loss = kpi
        .and_then(|v| v.get("loss_rate"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let incomplete = kpi
        .and_then(|v| v.get("incomplete_rate"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let outcomes = dash.get("outcomes");
    let won_n = outcomes
        .and_then(|v| v.get("won"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let lost_n = outcomes
        .and_then(|v| v.get("lost"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let incomplete_n = outcomes
        .and_then(|v| v.get("incomplete"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        + outcomes
            .and_then(|v| v.get("active"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

    let w = (win as f32 / 100.0).max(0.0);
    let l = (loss as f32 / 100.0).max(0.0);
    let i = (incomplete as f32 / 100.0).max(0.0);
    let sum = (w + l + i).max(0.001);

    col()
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .h(18.0)
                .radius(4.0)
                .clip_soft(0.0)
                .fill(shell::ink_raise())
                .child(el().h_full().grow(w / sum).fill(shell::color("#6B8F71")))
                .child(el().h_full().grow(l / sum).fill(shell::color("#B85C38")))
                .child(el().h_full().grow(i / sum).fill(shell::dark_kicker())),
        )
        .child(legend_row(
            k,
            "Win",
            &format!("{won_n} · {win}%"),
            shell::color("#6B8F71"),
        ))
        .child(legend_row(
            k,
            "Loss",
            &format!("{lost_n} · {loss}%"),
            shell::color("#B85C38"),
        ))
        .child(legend_row(
            k,
            "Incomplete",
            &format!("{incomplete_n} · {incomplete}%"),
            shell::dark_kicker(),
        ))
}

fn legend_row(k: &Kit, label: &str, value: &str, swatch: rune::Color) -> El {
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(el().w(10.0).h(10.0).radius(2.0).fill(swatch).shrink())
        .child(
            text(label.to_owned())
                .font(TextStyle {
                    size: 12.0,
                    weight: 600.0,
                    ..k.ty.small
                })
                .color(shell::cream())
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(value.to_owned())
                .font(TextStyle {
                    size: 12.0,
                    weight: 600.0,
                    ..k.ty.small
                })
                .color(shell::bone()),
        )
}

fn stuck_bars(k: &Kit, dash: &serde_json::Value) -> El {
    let Some(stuck) = dash.get("stuck").and_then(|v| v.as_array()) else {
        return shell::prose(k, "Clear — no blocked attempts.");
    };
    if stuck.is_empty() {
        return shell::prose(k, "Clear — no blocked attempts.");
    }
    let max = stuck
        .iter()
        .filter_map(|r| r.get("count").and_then(|v| v.as_u64()))
        .max()
        .unwrap_or(1)
        .max(1) as f64;
    let mut list = col().w_full().gap(6.0);
    for r in stuck.iter().take(8) {
        let kind = r.get("kind").and_then(|v| v.as_str()).unwrap_or("blocked");
        let count = r.get("count").and_then(|v| v.as_u64()).unwrap_or(0);
        list = list.child(meter_row_value(
            k,
            kind,
            count as f64 / max,
            count.to_string(),
            shell::color("#B85C38"),
        ));
    }
    list
}

fn meter_row(k: &Kit, label: &str, rate: f64, fill_color: rune::Color) -> El {
    meter_row_value(k, label, rate / 100.0, format!("{rate:.0}%"), fill_color)
}

fn meter_row_value(
    k: &Kit,
    label: &str,
    fraction: f64,
    value: String,
    fill_color: rune::Color,
) -> El {
    let fill = (fraction as f32).clamp(0.0, 1.0);
    let rest = 1.0 - fill;
    col()
        .w_full()
        .min_w(0.0)
        .gap(3.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    text(label.to_owned())
                        .font(TextStyle {
                            size: 12.0,
                            weight: 600.0,
                            ..k.ty.small
                        })
                        .color(shell::cream())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_fade(),
                )
                .child(
                    text(value)
                        .font(TextStyle {
                            size: 11.0,
                            weight: 650.0,
                            ..k.ty.small
                        })
                        .color(shell::dark_kicker()),
                ),
        )
        .child(
            row()
                .w_full()
                .h(8.0)
                .radius(4.0)
                .clip_soft(0.0)
                .fill(shell::ink_raise())
                .child(el().h_full().grow(fill).fill(fill_color))
                .child(el().h_full().grow(rest)),
        )
}

fn scorecard_plate(k: &Kit, title: &str, body: El) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .padding(12.0)
        .radius(8.0)
        .fill(shell::ink_deep())
        .border(1.0, shell::bone().alpha(0.10))
        .child(shell::kicker(k, title))
        .child(body)
}

fn versions_table(k: &Kit, dash: &serde_json::Value) -> El {
    let Some(rows) = dash.get("versions").and_then(|v| v.as_array()) else {
        return scorecard_plate(k, "VERSIONS", shell::prose(k, "No pinned versions."));
    };
    if rows.is_empty() {
        return scorecard_plate(k, "VERSIONS", shell::prose(k, "No pinned versions."));
    }
    let mut table = col()
        .w_full()
        .gap(0.0)
        .radius(6.0)
        .border(1.0, shell::bone().alpha(0.10))
        .clip_soft(0.0)
        .child(table_header(
            k,
            &["Rev", "Plays", "Win%", "Pin"],
            &[1.0, 0.5, 0.5, 0.5],
        ));
    for (i, r) in rows.iter().take(10).enumerate() {
        let rev = r
            .get("revision_short")
            .and_then(|v| v.as_str())
            .unwrap_or("—");
        let plays = r
            .get("play_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .to_string();
        let win = format!(
            "{:.0}%",
            r.get("win_rate").and_then(|v| v.as_f64()).unwrap_or(0.0)
        );
        let live = r.get("is_live").and_then(|v| v.as_bool()).unwrap_or(false);
        let pin = if live { "LIVE" } else { "—" };
        table = table.child(table_data_row(
            k,
            &[rev, &plays, &win, pin],
            &[1.0, 0.5, 0.5, 0.5],
            i % 2 == 1,
        ));
    }
    scorecard_plate(k, "VERSIONS", table)
}

fn playthrough_table(s: &Studio, k: &Kit, dash: &serde_json::Value) -> El {
    let Some(list) = dash.get("playthroughs").and_then(|v| v.as_array()) else {
        return scorecard_plate(k, "PLAYTHROUGHS", shell::prose(k, "No playthroughs."));
    };
    let mut table = col()
        .w_full()
        .gap(0.0)
        .radius(6.0)
        .border(1.0, shell::bone().alpha(0.10))
        .clip_soft(0.0)
        .child(table_header(
            k,
            &[
                "Outcome",
                "Source",
                "Dice",
                "Last place",
                "Rev",
                "Act",
                "Rolls",
                "",
            ],
            &[0.95, 0.7, 0.45, 1.1, 0.55, 0.4, 0.45, 0.7],
        ));

    if list.is_empty() {
        table = table.child(shell::prose(k, "No playthroughs match these filters.").padding(10.0));
    }

    let first = s.stats_jobs.page * PAGE_SIZE;
    for (i, play) in list.iter().enumerate().skip(first).take(PAGE_SIZE) {
        let id = play
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            continue;
        }
        let outcome = play.get("outcome").and_then(|v| v.as_str()).unwrap_or("?");
        let source = play
            .get("play_source")
            .and_then(|v| v.as_str())
            .unwrap_or("?");
        let det = play
            .get("deterministic")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let dice = if det { "Det" } else { "Live" };
        let place = play
            .get("last_location_name")
            .and_then(|v| v.as_str())
            .unwrap_or("—");
        let rev = play
            .get("revision_short")
            .and_then(|v| v.as_str())
            .unwrap_or("—");
        let actions = play
            .get("action_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .to_string();
        let rolls = play
            .get("roll_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .to_string();
        let selected = s.stats_focus_campaign.as_deref() == Some(id.as_str());
        let cid = id.clone();
        let explore_id = id.clone();
        let zebra = i % 2 == 1;

        let cells = row()
            .w_full()
            .gap(8.0)
            .items_center()
            .px(10.0)
            .py(7.0)
            .child(outcome_pill(k, outcome).grow(0.95).min_w(0.0))
            .child(cell_text(k, source).grow(0.7).min_w(0.0))
            .child(cell_text(k, dice).grow(0.45).min_w(0.0))
            .child(cell_text(k, place).grow(1.1).min_w(0.0))
            .child(cell_text(k, rev).grow(0.55).min_w(0.0))
            .child(cell_text(k, &actions).grow(0.4).min_w(0.0))
            .child(cell_text(k, &rolls).grow(0.45).min_w(0.0))
            .child(
                Button::new("Explore")
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |studio: &mut Studio| studio.select_playthrough(&explore_id))
                    .build(k)
                    .key(format!("stats-explore-{id}"))
                    .grow(0.7)
                    .min_w(0.0),
            )
            .on_press(move |studio: &mut Studio| studio.focus_stats_campaign(&cid));

        let fill = if selected {
            shell::brass().alpha(0.18)
        } else if zebra {
            shell::ink()
        } else {
            shell::ink_deep()
        };
        table = table.child(
            cells
                .fill(fill)
                .border_sides([0.0, 0.0, 1.0, 0.0], shell::bone().alpha(0.08))
                .key(format!("stats-row-{id}")),
        );
    }

    let mut body = col().w_full().gap(8.0);
    if list.len() > PAGE_SIZE {
        let last = (first + PAGE_SIZE).min(list.len());
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    shell::prose(k, &format!("{}–{last} of {}", first + 1, list.len())).grow(1.0),
                )
                .child(
                    Button::new("Previous")
                        .variant(ButtonVariant::Outline)
                        .disabled(first == 0)
                        .on_press(|studio: &mut Studio| {
                            studio.stats_jobs.page = studio.stats_jobs.page.saturating_sub(1);
                        })
                        .build(k)
                        .key("stats-previous-page"),
                )
                .child(
                    Button::new("Next")
                        .variant(ButtonVariant::Outline)
                        .disabled(last == list.len())
                        .on_press(|studio: &mut Studio| studio.stats_jobs.page += 1)
                        .build(k)
                        .key("stats-next-page"),
                ),
        );
    }
    scorecard_plate(k, "PLAYTHROUGHS", body.child(table))
}

fn outcome_pill(k: &Kit, outcome: &str) -> El {
    let (label, fill) = match outcome {
        "won" => ("WON".to_string(), shell::color("#3D5A45")),
        "lost" => ("LOST".to_string(), shell::color("#6B3A2A")),
        "incomplete" | "active" => ("INCOMPLETE".to_string(), shell::color("#3A3428")),
        other => (other.to_uppercase(), shell::ink_raise()),
    };
    text(label)
        .font(TextStyle {
            size: 10.0,
            weight: 750.0,
            ..k.ty.small
        })
        .color(shell::cream())
        .px(8.0)
        .py(3.0)
        .radius(4.0)
        .fill(fill)
        .border(1.0, shell::bone().alpha(0.12))
        .shrink()
}

fn table_header(k: &Kit, labels: &[&str], grows: &[f32]) -> El {
    let mut line = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .px(10.0)
        .py(8.0)
        .fill(shell::ink_raise())
        .border_sides([0.0, 0.0, 1.0, 0.0], shell::bone().alpha(0.12));
    for (label, grow) in labels.iter().zip(grows.iter()) {
        line = line.child(
            text((*label).to_owned())
                .font(TextStyle {
                    size: 11.0,
                    weight: 700.0,
                    ..k.ty.small
                })
                .color(shell::dark_kicker())
                .grow(*grow)
                .min_w(0.0)
                .truncate_fade(),
        );
    }
    line
}

fn table_data_row(k: &Kit, values: &[&str], grows: &[f32], zebra: bool) -> El {
    let mut line = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .px(10.0)
        .py(7.0)
        .fill(if zebra {
            shell::ink()
        } else {
            shell::ink_deep()
        })
        .border_sides([0.0, 0.0, 1.0, 0.0], shell::bone().alpha(0.08));
    for (value, grow) in values.iter().zip(grows.iter()) {
        line = line.child(cell_text(k, value).grow(*grow).min_w(0.0));
    }
    line
}

fn cell_text(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(TextStyle {
            size: 12.0,
            weight: 500.0,
            ..k.ty.small
        })
        .color(shell::bone())
        .truncate_fade()
}

fn batch_controls(s: &Studio, k: &Kit) -> El {
    let label = if s
        .stats_dashboard
        .as_ref()
        .and_then(|d| d.get("empty").and_then(|v| v.as_bool()))
        .unwrap_or(true)
    {
        "Run automated playtests"
    } else {
        "Run more playtests"
    };
    let busy = s.stats_jobs.batch.is_some();
    let mut controls = col()
        .w_full()
        .gap(10.0)
        .padding(12.0)
        .radius(8.0)
        .fill(shell::ink_deep())
        .border(1.0, shell::bone().alpha(0.10))
        .child(section_title(k, "Automated playtests"))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(
                    Field::new()
                        .label("Deterministic")
                        .control(count_stepper(
                            k,
                            s.stats_n_det,
                            "−",
                            "+",
                            |studio| {
                                studio.stats_n_det = (studio.stats_n_det - 1).max(0);
                            },
                            |studio| {
                                studio.stats_n_det = (studio.stats_n_det + 1).min(20);
                            },
                            "det",
                        ))
                        .build(k)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    Field::new()
                        .label("Live dice")
                        .control(count_stepper(
                            k,
                            s.stats_n_live,
                            "−",
                            "+",
                            |studio| {
                                studio.stats_n_live = (studio.stats_n_live - 1).max(0);
                            },
                            |studio| {
                                studio.stats_n_live = (studio.stats_n_live + 1).min(20);
                            },
                            "live",
                        ))
                        .build(k)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    Field::new()
                        .label("Chooser")
                        .control(
                            Button::new(if s.stats_use_llm {
                                "LLM on"
                            } else {
                                "Heuristic"
                            })
                            .variant(ButtonVariant::Ghost)
                            .on_press(|studio: &mut Studio| {
                                studio.stats_use_llm = !studio.stats_use_llm;
                            })
                            .build(k)
                            .key("stats-llm-toggle"),
                        )
                        .build(k)
                        .grow(1.0)
                        .min_w(0.0),
                ),
        )
        .child(
            Button::new(if busy { "Running…" } else { label })
                .variant(ButtonVariant::Submit)
                .disabled(busy || (s.stats_n_det == 0 && s.stats_n_live == 0))
                .on_press(run_batch)
                .build(k)
                .key("stats-run-batch"),
        );
    if let Some((scenario, _)) = &s.stats_jobs.batch {
        let note = if s.scenario.as_ref() == Some(scenario) {
            "You can keep working while this batch runs."
        } else {
            "A batch is running for another scenario."
        };
        controls = controls.child(shell::prose(k, note));
    }
    if let Some(notice) = s
        .scenario
        .as_ref()
        .and_then(|id| s.stats_jobs.batches.get(id))
    {
        controls = controls.child(shell::prose(k, notice));
    }
    controls
}

fn count_stepper(
    k: &Kit,
    value: i32,
    minus: &str,
    plus: &str,
    on_minus: impl Fn(&mut Studio) + Clone + 'static,
    on_plus: impl Fn(&mut Studio) + Clone + 'static,
    key: &str,
) -> El {
    row()
        .gap(8.0)
        .items_center()
        .child(
            Button::new(minus)
                .variant(ButtonVariant::Ghost)
                .on_press(on_minus)
                .build(k)
                .key(format!("stats-{key}-minus")),
        )
        .child(
            text(value.to_string())
                .font(TextStyle {
                    size: 14.0,
                    weight: 700.0,
                    ..k.ty.body_medium
                })
                .color(shell::cream()),
        )
        .child(
            Button::new(plus)
                .variant(ButtonVariant::Ghost)
                .on_press(on_plus)
                .build(k)
                .key(format!("stats-{key}-plus")),
        )
}

fn path_list(k: &Kit, doc: &serde_json::Value) -> El {
    let Some(path) = doc.get("path").and_then(|v| v.as_array()) else {
        return shell::prose(k, "No moves.");
    };
    if path.is_empty() {
        return shell::prose(k, "No moves.");
    }
    let mut list = col().w_full().gap(4.0);
    for (i, step) in path.iter().enumerate() {
        let name = step.get("name").and_then(|v| v.as_str()).unwrap_or("?");
        list = list.child(shell::prose(k, &format!("{}. {name}", i + 1)));
    }
    list
}

fn timeline_table(k: &Kit, doc: &serde_json::Value) -> El {
    let Some(timeline) = doc.get("timeline").and_then(|v| v.as_array()) else {
        return shell::prose(k, "No events.");
    };
    if timeline.is_empty() {
        return shell::prose(k, "No events.");
    }
    let mut table = col()
        .w_full()
        .gap(0.0)
        .radius(8.0)
        .border(1.0, shell::bone().alpha(0.10))
        .child(table_header(k, &["Kind", "Type"], &[0.6, 1.4]));
    for row in timeline.iter().take(60) {
        let kind = row.get("kind").and_then(|v| v.as_str()).unwrap_or("?");
        let ty = row.get("type").and_then(|v| v.as_str()).unwrap_or("?");
        table = table.child(table_data_row(k, &[kind, ty], &[0.6, 1.4], false));
    }
    table
}

fn rolls_table(k: &Kit, doc: &serde_json::Value) -> El {
    let Some(rolls) = doc.get("rolls").and_then(|v| v.as_array()) else {
        return shell::prose(k, "No rolls.");
    };
    if rolls.is_empty() {
        return shell::prose(k, "No rolls.");
    }
    let mut table = col()
        .w_full()
        .gap(0.0)
        .radius(8.0)
        .border(1.0, shell::bone().alpha(0.10))
        .child(table_header(
            k,
            &["Purpose", "Formula", "Total", "Outcome"],
            &[1.0, 1.0, 0.5, 0.8],
        ));
    for r in rolls.iter().take(40) {
        let purpose = r.get("purpose").and_then(|v| v.as_str()).unwrap_or("roll");
        let formula = r.get("formula").and_then(|v| v.as_str()).unwrap_or("—");
        let total = r
            .get("total")
            .map(|v| v.to_string())
            .unwrap_or_else(|| "—".into());
        let outcome = r.get("outcome").and_then(|v| v.as_str()).unwrap_or("");
        table = table.child(table_data_row(
            k,
            &[purpose, formula, &total, outcome],
            &[1.0, 1.0, 0.5, 0.8],
            false,
        ));
    }
    table
}

fn blocked_list(k: &Kit, doc: &serde_json::Value) -> El {
    let Some(blocked) = doc.get("blocked").and_then(|v| v.as_array()) else {
        return shell::prose(k, "No blocked attempts.");
    };
    if blocked.is_empty() {
        return shell::prose(k, "No blocked attempts.");
    }
    let mut list = col().w_full().gap(4.0);
    for row in blocked.iter().take(24) {
        let kind = row
            .get("payload")
            .and_then(|payload| payload.get("kind"))
            .or_else(|| row.get("kind"))
            .or_else(|| row.get("type"))
            .and_then(|v| v.as_str())
            .unwrap_or("blocked");
        let reason = row
            .get("reason")
            .or_else(|| row.get("payload").and_then(|p| p.get("reason")))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let line = if reason.is_empty() {
            kind.to_string()
        } else {
            format!("{kind} — {reason}")
        };
        list = list.child(shell::prose(k, &line));
    }
    list
}

fn objectives_list(k: &Kit, doc: &serde_json::Value) -> El {
    let Some(objectives) = doc.get("objectives") else {
        return shell::prose(k, "No objectives.");
    };
    if let Some(arr) = objectives.as_array() {
        if arr.is_empty() {
            return shell::prose(k, "No objectives.");
        }
        let mut list = col().w_full().gap(4.0);
        for obj in arr {
            let name = obj
                .get("name")
                .or_else(|| obj.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            let status = obj.get("status").and_then(|v| v.as_str()).unwrap_or("—");
            list = list.child(shell::prose(k, &format!("{name}: {status}")));
        }
        return list;
    }
    if let Some(map) = objectives.as_object() {
        if map.is_empty() {
            return shell::prose(k, "No objectives.");
        }
        let mut list = col().w_full().gap(4.0);
        for (name, st) in map {
            let status = st
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or_else(|| st.as_str().unwrap_or("—"));
            list = list.child(shell::prose(k, &format!("{name}: {status}")));
        }
        return list;
    }
    shell::prose(k, "No objectives.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> (Studio, Cohort) {
        let mut s = Studio::sample();
        s.surface = Surface::Board;
        s.section = Section::Stats;
        s.selection = Selection::StatsOverview;
        let (cohort, _) = context(&mut s, "dashboard").unwrap();
        (s, cohort)
    }

    #[test]
    fn stats_focus_response_preserves_the_grid_and_drops_stale_responses() {
        let (mut s, cohort) = fixture();
        let rows: Vec<_> = (0..100)
            .map(|id| json!({"id": format!("run-{id}")}))
            .collect();
        s.stats_dashboard = Some(json!({"playthroughs": rows, "kpi": {"runs": 100}}));
        s.stats_jobs.page = 1;
        s.stats_jobs.pending = Some((
            2,
            Query::Dashboard {
                cohort,
                reuse_grid: true,
            },
        ));
        assert!(!finish_read(&mut s, 1, Ok(json!({"playthroughs": []}))));
        assert!(finish_read(
            &mut s,
            2,
            Ok(json!({
                "filter": {"campaign": "run-51"}, "kpi": {"runs": 1},
            }))
        ));
        let dash = s.stats_dashboard.as_ref().unwrap();
        assert_eq!(dash["kpi"]["runs"], 1);
        assert_eq!(dash["playthroughs"].as_array().unwrap().len(), 100);
        assert_eq!(s.stats_jobs.page, 1);
        assert_eq!(s.stats_focus_campaign.as_deref(), Some("run-51"));
    }

    #[test]
    fn stats_failure_is_not_an_empty_cohort_and_switch_clears_the_old_scope() {
        let (mut s, cohort) = fixture();
        s.stats_jobs.pending = Some((
            1,
            Query::Dashboard {
                cohort,
                reuse_grid: false,
            },
        ));
        assert!(finish_read(&mut s, 1, Err("offline".into())));
        assert!(s.stats_dashboard.is_none());
        assert_eq!(s.stats_jobs.error.as_deref(), Some("offline"));
        s.stats_dashboard = Some(json!({"playthroughs": [{"id": "run-a"}]}));
        s.stats_focus_campaign = Some("run-a".into());
        s.scenario = s
            .scenarios
            .iter()
            .find(|scene| Some(&scene.id) != s.scenario.as_ref())
            .map(|scene| scene.id.clone());
        context(&mut s, "dashboard").unwrap();
        assert!(s.stats_focus_campaign.is_none());
        assert!(s.stats_dashboard.is_none());
    }
}

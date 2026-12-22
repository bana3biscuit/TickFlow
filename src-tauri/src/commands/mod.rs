use std::sync::Mutex;

use chrono::{Local, TimeZone};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, Size, State};

use crate::db::repo::Repository;
use crate::domain::calculator::{
    base_hour_cents, build_ticker_snapshot, monthly_workday_cents, parse_overtime_interval,
    pay_period_for, rate_cents_per_sec, scheduled_payday,
};
use crate::domain::calendar::Calendar;
use crate::domain::models::{
    DayType, LedgerEntry, OvertimeTemplate, PayPeriodSummary, SalaryProfile, TickerSnapshot,
    WidgetDisplayMode, WorkState,
};
use crate::domain::state_machine::{ScheduledOvertime, StateMachine};
use crate::system::stealth::{set_window_exclude_from_capture, BossKeyGuard};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_title: String,
    pub release_notes: String,
    pub release_url: String,
    pub installer_url: Option<String>,
}

fn parse_semver_tuple(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split('.').map(|s| {
        s.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u64>()
            .unwrap_or(0)
    });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    parse_semver_tuple(latest) > parse_semver_tuple(current)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarDayInfo {
    pub date_str: String,
    pub day_type: DayType,
    pub note: Option<String>,
    pub is_override: bool,
    pub overtime_cents: i64,
    pub overtime_labels: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StealthSettings {
    pub hide_amount: bool,
    pub display_mode: WidgetDisplayMode,
    pub fullscreen_auto_hide: bool,
    pub exclude_from_capture: bool,
    pub boss_key: String,
    pub double_tap_to_restore: bool,
    pub tray_alias_name: String,
    pub tray_icon_preset: String,
}

impl Default for StealthSettings {
    fn default() -> Self {
        Self {
            hide_amount: false,
            display_mode: WidgetDisplayMode::Card,
            fullscreen_auto_hide: true,
            exclude_from_capture: true,
            boss_key: "Alt+Shift+H".to_string(),
            double_tap_to_restore: true,
            tray_alias_name: "TickFlow".to_string(),
            tray_icon_preset: "default".to_string(),
        }
    }
}

pub struct AppRuntime {
    pub conn: Connection,
    pub calendar: Calendar,
    pub machine: StateMachine,
    pub scheduled_today: Vec<ScheduledOvertime>,
    pub settled_today_cents: f64,
    pub segment_start_ms: i64,
    pub active_state: WorkState,
    pub active_ot_name: Option<String>,
    pub boss_key_guard: BossKeyGuard,
    pub hidden_by_fullscreen: bool,
}

pub struct AppState(pub Mutex<AppRuntime>);

impl AppRuntime {
    pub fn load_stealth_settings(&self) -> StealthSettings {
        let repo = Repository { conn: &self.conn };
        repo.get_setting("stealth_settings")
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<StealthSettings>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_stealth_settings(&self, settings: &StealthSettings) -> Result<(), String> {
        let repo = Repository { conn: &self.conn };
        let raw = serde_json::to_string(settings).map_err(|e| e.to_string())?;
        repo.set_setting("stealth_settings", &raw)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn compute_snapshot(&mut self) -> Result<TickerSnapshot, String> {
        let now_local = Local::now();
        let now_naive = now_local.naive_local();
        let now_ms = now_local.timestamp_millis();
        let today = now_naive.date();

        let repo = Repository { conn: &self.conn };
        let profile = repo
            .get_salary_profile(Some(&today.to_string()))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "No salary profile configured".to_string())?;
        let templates = repo.list_overtime_templates().map_err(|e| e.to_string())?;
        let stealth = self.load_stealth_settings();

        let day_type = self.calendar.resolve_day_type(today);
        let resolved_state =
            self.machine
                .derive(now_naive, &profile, day_type, &self.scheduled_today);
        if resolved_state != self.active_state {
            let elapsed_secs = ((now_ms - self.segment_start_ms).max(0) as f64) / 1000.0;
            let prev_rate =
                rate_cents_per_sec(&profile, &self.calendar, today, self.active_state, 1.0);
            self.settled_today_cents += elapsed_secs * prev_rate;
            self.active_state = resolved_state;
            self.segment_start_ms = now_ms;
        }

        let elapsed_secs = ((now_ms - self.segment_start_ms).max(0) as f64) / 1000.0;
        let current_rate =
            rate_cents_per_sec(&profile, &self.calendar, today, self.active_state, 1.0);
        let today_float = self.settled_today_cents + elapsed_secs * current_rate;

        let (p_start, _p_end) = pay_period_for(today, &profile);
        let payday = scheduled_payday(p_start, &profile, &self.calendar);

        let mut past_workdays = 0i64;
        let mut cursor = p_start;
        while cursor < today {
            if matches!(
                self.calendar.resolve_day_type(cursor),
                DayType::Workday
                    | DayType::MakeupWorkday
                    | DayType::Holiday3x
                    | DayType::CompanyPaidOff
            ) {
                past_workdays += 1;
            }
            cursor += chrono::Duration::days(1);
        }
        let day_base = monthly_workday_cents(&profile, &self.calendar, today);
        let current_period_key = p_start.format("%Y-%m").to_string();
        let ledger_entries = repo
            .list_ledger_entries(Some(&current_period_key))
            .map_err(|e| e.to_string())?;
        let ledger_sum: i64 = ledger_entries
            .iter()
            .filter(|e| !e.settled_separately)
            .map(|e| e.amount_cents)
            .sum();
        let period_earned = (past_workdays as f64 * day_base).round() as i64
            + today_float.round() as i64
            + ledger_sum;

        let periods = repo.list_pay_periods().map_err(|e| e.to_string())?;
        let mut unsettled_previous = 0i64;
        let mut has_pending_verification = false;
        for period in &periods {
            if period.period_key != current_period_key && period.status != "settled" {
                unsettled_previous += profile.monthly_base_cents;
                if let Ok(pd) =
                    chrono::NaiveDate::parse_from_str(&period.scheduled_payday, "%Y-%m-%d")
                {
                    if today >= pd {
                        has_pending_verification = true;
                    }
                }
            }
        }

        let mut snap = build_ticker_snapshot(
            now_ms,
            today,
            self.active_state,
            &profile,
            &self.calendar,
            today_float,
            self.machine.today_slack_secs,
            period_earned,
            unsettled_previous,
            payday,
            &templates,
            stealth.hide_amount,
            stealth.display_mode,
        );
        snap.has_pending_payday_verification = has_pending_verification;
        if let Some(ref name) = self.active_ot_name {
            snap.active_overtime_template_name = Some(name.clone());
        }
        Ok(snap)
    }
}

pub fn apply_widget_window_size(app: &AppHandle, mode: WidgetDisplayMode) {
    if let Some(win) = app.get_webview_window("widget") {
        let (w, h) = match mode {
            WidgetDisplayMode::Card => (368.0, 144.0),
            WidgetDisplayMode::Mini => (220.0, 40.0),
            WidgetDisplayMode::Player => (368.0, 144.0),
        };
        let _ = win.set_size(Size::Logical(LogicalSize {
            width: w,
            height: h,
        }));
    }
}

pub fn apply_capture_protection(app: &AppHandle, exclude: bool) {
    #[cfg(windows)]
    {
        if let Some(win) = app.get_webview_window("widget") {
            if let Ok(hwnd) = win.hwnd() {
                let _ = set_window_exclude_from_capture(hwnd.0 as isize, exclude);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (app, exclude);
    }
}

#[tauri::command]
pub fn get_ticker_snapshot(state: State<'_, AppState>) -> Result<TickerSnapshot, String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    rt.compute_snapshot()
}

#[tauri::command]
pub fn switch_work_state(
    app: AppHandle,
    state_mgr: State<'_, AppState>,
    state: WorkState,
) -> Result<TickerSnapshot, String> {
    let mut rt = state_mgr.0.lock().map_err(|e| e.to_string())?;
    let now_local = Local::now();
    let now_ms = now_local.timestamp_millis();
    let today = now_local.date_naive();

    let profile = {
        let repo = Repository { conn: &rt.conn };
        repo.get_salary_profile(Some(&today.to_string()))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "No salary profile".to_string())?
    };
    let elapsed_secs = ((now_ms - rt.segment_start_ms).max(0) as f64) / 1000.0;
    let prev_rate = rate_cents_per_sec(&profile, &rt.calendar, today, rt.active_state, 1.0);
    rt.settled_today_cents += elapsed_secs * prev_rate;

    rt.machine.set_manual(Some(state), now_local.naive_local());
    rt.active_state = state;
    rt.segment_start_ms = now_ms;
    if state != WorkState::Overtime {
        rt.active_ot_name = None;
    }

    let snap = rt.compute_snapshot()?;
    let _ = app.emit("ticker:snapshot", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn start_overtime_with_template(
    app: AppHandle,
    state_mgr: State<'_, AppState>,
    template_id: i64,
    snap_to_start: bool,
) -> Result<TickerSnapshot, String> {
    let mut rt = state_mgr.0.lock().map_err(|e| e.to_string())?;
    let now = Local::now();
    let today = now.date_naive();
    let templates = {
        let repo = Repository { conn: &rt.conn };
        repo.list_overtime_templates().map_err(|e| e.to_string())?
    };
    let tpl = templates
        .into_iter()
        .find(|t| t.id == template_id)
        .ok_or_else(|| "Overtime template not found".to_string())?;

    if let Some(iv) = parse_overtime_interval(today, &tpl.start_hhmm, &tpl.end_hhmm) {
        if snap_to_start && now.naive_local() > iv.start {
            let profile = {
                let repo = Repository { conn: &rt.conn };
                repo.get_salary_profile(Some(&today.to_string()))
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "No salary profile".to_string())?
            };
            let missed_secs = (now.naive_local() - iv.start).num_seconds().max(0) as f64;
            let ot_rate =
                rate_cents_per_sec(&profile, &rt.calendar, today, WorkState::Overtime, 1.0);
            rt.settled_today_cents += missed_secs * ot_rate;
        }
        rt.scheduled_today.push(ScheduledOvertime {
            template: tpl.clone(),
            start: iv.start,
            end: iv.end,
        });
    }

    rt.machine
        .set_manual(Some(WorkState::Overtime), now.naive_local());
    rt.active_state = WorkState::Overtime;
    rt.segment_start_ms = now.timestamp_millis();
    rt.active_ot_name = Some(format!("{} {}-{}", tpl.name, tpl.start_hhmm, tpl.end_hhmm));

    let snap = rt.compute_snapshot()?;
    let _ = app.emit("ticker:snapshot", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn schedule_overtime_today(
    app: AppHandle,
    state_mgr: State<'_, AppState>,
    template_id: i64,
) -> Result<TickerSnapshot, String> {
    let mut rt = state_mgr.0.lock().map_err(|e| e.to_string())?;
    let today = Local::now().date_naive();
    let tpl = {
        let repo = Repository { conn: &rt.conn };
        repo.list_overtime_templates()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|t| t.id == template_id)
            .ok_or_else(|| "Overtime template not found".to_string())?
    };

    if let Some(iv) = parse_overtime_interval(today, &tpl.start_hhmm, &tpl.end_hhmm) {
        let start_ts = Local
            .from_local_datetime(&iv.start)
            .single()
            .map(|dt| dt.timestamp_millis())
            .unwrap_or(0);
        let end_ts = Local
            .from_local_datetime(&iv.end)
            .single()
            .map(|dt| dt.timestamp_millis())
            .unwrap_or(0);
        {
            let repo = Repository { conn: &rt.conn };
            repo.schedule_overtime(&today.to_string(), tpl.id, start_ts, end_ts)
                .map_err(|e| e.to_string())?;
        }
        rt.scheduled_today.push(ScheduledOvertime {
            template: tpl.clone(),
            start: iv.start,
            end: iv.end,
        });
        rt.active_ot_name = Some(format!(
            "已预约 {} {}-{}",
            tpl.name, tpl.start_hhmm, tpl.end_hhmm
        ));
    }

    let snap = rt.compute_snapshot()?;
    let _ = app.emit("ticker:snapshot", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn get_salary_profiles(state: State<'_, AppState>) -> Result<Vec<SalaryProfile>, String> {
    let rt = state.0.lock().map_err(|e| e.to_string())?;
    let repo = Repository { conn: &rt.conn };
    repo.list_salary_profiles().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_salary_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    profile: SalaryProfile,
) -> Result<SalaryProfile, String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    let id = {
        let repo = Repository { conn: &rt.conn };
        repo.save_salary_profile(&profile)
            .map_err(|e| e.to_string())?
    };
    let mut saved = profile;
    saved.id = id;
    if let Ok(snap) = rt.compute_snapshot() {
        let _ = app.emit("ticker:snapshot", &snap);
    }
    Ok(saved)
}

#[tauri::command]
pub fn get_overtime_templates(state: State<'_, AppState>) -> Result<Vec<OvertimeTemplate>, String> {
    let rt = state.0.lock().map_err(|e| e.to_string())?;
    let repo = Repository { conn: &rt.conn };
    repo.list_overtime_templates().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_overtime_template(
    state: State<'_, AppState>,
    template: OvertimeTemplate,
) -> Result<OvertimeTemplate, String> {
    let rt = state.0.lock().map_err(|e| e.to_string())?;
    let repo = Repository { conn: &rt.conn };
    let id = repo
        .save_overtime_template(&template)
        .map_err(|e| e.to_string())?;
    let mut saved = template;
    saved.id = id;
    Ok(saved)
}

#[tauri::command]
pub fn get_pay_periods(state: State<'_, AppState>) -> Result<Vec<PayPeriodSummary>, String> {
    let rt = state.0.lock().map_err(|e| e.to_string())?;
    let repo = Repository { conn: &rt.conn };
    let profile = repo
        .get_salary_profile(None)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No profile".to_string())?;
    let mut periods = repo.list_pay_periods().map_err(|e| e.to_string())?;
    let today = Local::now().date_naive();
    for p in &mut periods {
        if p.estimated_cents == 0 {
            p.estimated_cents = profile.monthly_base_cents;
        }
        if p.status == "open" {
            if let Ok(end_date) = chrono::NaiveDate::parse_from_str(&p.end_date, "%Y-%m-%d") {
                if today > end_date {
                    p.status = "pending_pay".to_string();
                }
            }
        }
    }
    Ok(periods)
}

#[tauri::command]
pub fn settle_pay_period(
    app: AppHandle,
    state: State<'_, AppState>,
    period_key: String,
    settled_cents: i64,
    sync_as_new_baseline: Option<bool>,
) -> Result<Vec<PayPeriodSummary>, String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    {
        let repo = Repository { conn: &rt.conn };
        repo.settle_pay_period(&period_key, settled_cents)
            .map_err(|e| e.to_string())?;

        if sync_as_new_baseline.unwrap_or(false) && settled_cents > 0 {
            if let Some(mut profile) = repo.get_salary_profile(None).map_err(|e| e.to_string())? {
                profile.monthly_base_cents = settled_cents;
                profile.effective_from = Local::now().date_naive().to_string();
                let _ = repo.save_salary_profile(&profile);
            }
        }
    }
    if let Ok(snap) = rt.compute_snapshot() {
        let _ = app.emit("ticker:snapshot", &snap);
    }
    let repo = Repository { conn: &rt.conn };
    let profile = repo.get_salary_profile(None).map_err(|e| e.to_string())?;
    let mut periods = repo.list_pay_periods().map_err(|e| e.to_string())?;
    if let Some(p_ref) = profile {
        for p in &mut periods {
            if p.estimated_cents == 0 {
                p.estimated_cents = p_ref.monthly_base_cents;
            }
        }
    }
    Ok(periods)
}

#[tauri::command]
pub fn delete_ledger_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> Result<(), String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    {
        let repo = Repository { conn: &rt.conn };
        repo.delete_ledger_entry(id).map_err(|e| e.to_string())?;
    }
    if let Ok(snap) = rt.compute_snapshot() {
        let _ = app.emit("ticker:snapshot", &snap);
    }
    Ok(())
}

#[tauri::command]
pub fn get_month_calendar(
    state: State<'_, AppState>,
    year: i32,
    month: u32,
) -> Result<Vec<CalendarDayInfo>, String> {
    let rt = state.0.lock().map_err(|e| e.to_string())?;
    let repo = Repository { conn: &rt.conn };
    let overrides = repo.list_calendar_overrides().map_err(|e| e.to_string())?;
    let override_map: std::collections::HashMap<String, (DayType, Option<String>)> = overrides
        .into_iter()
        .map(|(d, dt, n)| (d, (dt, n)))
        .collect();
    let entries = repo.list_ledger_entries(None).map_err(|e| e.to_string())?;

    let first = chrono::NaiveDate::from_ymd_opt(year, month, 1)
        .ok_or_else(|| "Invalid year/month".to_string())?;
    let next_first = if month == 12 {
        chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap()
    } else {
        chrono::NaiveDate::from_ymd_opt(year, month + 1, 1).unwrap()
    };

    let mut days = Vec::new();
    let mut cursor = first;
    while cursor < next_first {
        let ds = cursor.to_string();
        let day_type = rt.calendar.resolve_day_type(cursor);
        let ov = override_map.get(&ds);
        let note = ov
            .and_then(|(_, n)| n.clone())
            .or_else(|| rt.calendar.resolve_builtin_note(cursor));

        let mut overtime_cents = 0i64;
        let mut overtime_labels = Vec::new();
        for e in &entries {
            if e.entry_date == ds && e.category == "overtime" {
                overtime_cents += e.amount_cents;
                overtime_labels.push(e.title.clone());
            }
        }

        days.push(CalendarDayInfo {
            date_str: ds,
            day_type,
            note,
            is_override: ov.is_some(),
            overtime_cents,
            overtime_labels,
        });
        cursor += chrono::Duration::days(1);
    }
    Ok(days)
}

#[tauri::command]
pub fn set_calendar_override(
    app: AppHandle,
    state: State<'_, AppState>,
    date_str: String,
    day_type: DayType,
    note: Option<String>,
) -> Result<(), String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    let date = chrono::NaiveDate::parse_from_str(&date_str, "%Y-%m-%d")
        .map_err(|e| format!("Invalid date: {e}"))?;
    {
        let repo = Repository { conn: &rt.conn };
        repo.set_calendar_override(&date_str, day_type, note.as_deref())
            .map_err(|e| e.to_string())?;
    }
    rt.calendar.set_override(date, day_type);
    if let Ok(snap) = rt.compute_snapshot() {
        let _ = app.emit("ticker:snapshot", &snap);
    }
    Ok(())
}

#[tauri::command]
pub fn quick_log_overtime_for_date(
    app: AppHandle,
    state: State<'_, AppState>,
    date_str: String,
    template_id: i64,
) -> Result<LedgerEntry, String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    let date = chrono::NaiveDate::parse_from_str(&date_str, "%Y-%m-%d")
        .map_err(|e| format!("Invalid date: {e}"))?;

    let (profile, tpl) = {
        let repo = Repository { conn: &rt.conn };
        let profile = repo
            .get_salary_profile(Some(&date_str))
            .map_err(|e| e.to_string())?
            .or_else(|| repo.get_salary_profile(None).ok().flatten())
            .ok_or_else(|| "No salary profile".to_string())?;
        let tpl = repo
            .list_overtime_templates()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|t| t.id == template_id)
            .ok_or_else(|| "Overtime template not found".to_string())?;
        (profile, tpl)
    };

    let iv = parse_overtime_interval(date, &tpl.start_hhmm, &tpl.end_hhmm)
        .ok_or_else(|| "Invalid template time range".to_string())?;
    let hours = ((iv.end - iv.start).num_minutes().max(0) as f64) / 60.0;

    let day_type = rt.calendar.resolve_day_type(date);
    let default_mult = match day_type {
        DayType::Holiday3x => profile.ot_rate_holiday,
        DayType::Weekend | DayType::CompanyPaidOff => profile.ot_rate_weekend,
        DayType::Workday | DayType::MakeupWorkday => profile.ot_rate_workday,
    };
    let mult = tpl.rate_multiplier.unwrap_or(default_mult);
    let amount_cents = match tpl.settlement_mode {
        crate::domain::models::OvertimeSettlementMode::CompOff => 0,
        crate::domain::models::OvertimeSettlementMode::FixedHourly => {
            let h_cents = tpl
                .fixed_hour_cents
                .or(profile.ot_fixed_hour_cents)
                .unwrap_or(0) as f64;
            (hours * h_cents).round() as i64
        }
        crate::domain::models::OvertimeSettlementMode::Paid => {
            let h_cents = base_hour_cents(&profile, &rt.calendar, date);
            (hours * h_cents * mult).round() as i64
        }
    };

    let (p_start, _) = pay_period_for(date, &profile);
    let period_key = p_start.format("%Y-%m").to_string();
    let entry = LedgerEntry {
        id: 0,
        period_key,
        entry_date: date_str,
        category: "overtime".to_string(),
        title: format!("{} ({}-{} · {:.1}h)", tpl.name, tpl.start_hhmm, tpl.end_hhmm, hours),
        amount_cents,
        include_in_today: false,
        settled_separately: false,
        note: Some(format!("模板补录 · {:.1}x", mult)),
    };

    let id = {
        let repo = Repository { conn: &rt.conn };
        repo.add_ledger_entry(&entry).map_err(|e| e.to_string())?
    };
    let mut saved = entry;
    saved.id = id;
    if let Ok(snap) = rt.compute_snapshot() {
        let _ = app.emit("ticker:snapshot", &snap);
    }
    Ok(saved)
}

#[tauri::command]
pub fn get_ledger_entries(
    state: State<'_, AppState>,
    period_key: Option<String>,
) -> Result<Vec<LedgerEntry>, String> {
    let rt = state.0.lock().map_err(|e| e.to_string())?;
    let repo = Repository { conn: &rt.conn };
    repo.list_ledger_entries(period_key.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn add_ledger_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    entry: LedgerEntry,
) -> Result<LedgerEntry, String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    let id = {
        let repo = Repository { conn: &rt.conn };
        repo.add_ledger_entry(&entry).map_err(|e| e.to_string())?
    };
    let mut saved = entry;
    saved.id = id;
    if let Ok(snap) = rt.compute_snapshot() {
        let _ = app.emit("ticker:snapshot", &snap);
    }
    Ok(saved)
}

#[tauri::command]
pub fn get_stealth_settings(state: State<'_, AppState>) -> Result<StealthSettings, String> {
    let rt = state.0.lock().map_err(|e| e.to_string())?;
    Ok(rt.load_stealth_settings())
}

#[tauri::command]
pub fn update_stealth_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: StealthSettings,
) -> Result<StealthSettings, String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    rt.save_stealth_settings(&settings)?;
    apply_widget_window_size(&app, settings.display_mode);
    apply_capture_protection(&app, settings.exclude_from_capture);
    if let Ok(snap) = rt.compute_snapshot() {
        let _ = app.emit("ticker:snapshot", &snap);
    }
    Ok(settings)
}

#[tauri::command]
pub fn open_dashboard_window(app: AppHandle, tab: Option<String>) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("dashboard") {
        if let Some(t) = tab {
            let _ = win.eval(&format!("window.location.hash = '{}';", t));
        }
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
    Ok(())
}

#[tauri::command]
pub fn hide_widget_to_tray(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    rt.boss_key_guard.mark_hidden();
    if let Some(win) = app.get_webview_window("widget") {
        let _ = win.hide();
    }
    Ok(())
}

#[tauri::command]
pub fn set_widget_display_mode(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: WidgetDisplayMode,
) -> Result<TickerSnapshot, String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    let mut stealth = rt.load_stealth_settings();
    stealth.display_mode = mode;
    rt.save_stealth_settings(&stealth)?;
    apply_widget_window_size(&app, mode);
    let snap = rt.compute_snapshot()?;
    let _ = app.emit("ticker:snapshot", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn check_for_updates() -> Result<UpdateCheckResult, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let api_url = "https://api.github.com/repos/bana3biscuit/TickFlow/releases/latest";

    #[cfg(windows)]
    let output = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        std::process::Command::new("curl.exe")
            .args([
                "-fsSL",
                "--max-time",
                "12",
                "-H",
                "Accept: application/vnd.github+json",
                "-H",
                &format!("User-Agent: TickFlow/{current_version}"),
                api_url,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("无法调用系统网络组件检查更新: {e}"))?
    };

    #[cfg(not(windows))]
    let output = std::process::Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "12",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            &format!("User-Agent: TickFlow/{current_version}"),
            api_url,
        ])
        .output()
        .map_err(|e| format!("无法调用 curl 检查更新: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("检查更新失败，请检查网络连接（{}）", stderr.trim()));
    }

    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("解析更新信息失败: {e}"))?;

    let raw_tag = json["tag_name"].as_str().unwrap_or(&current_version);
    let latest_version = raw_tag.trim_start_matches(['v', 'V']).to_string();
    let release_title = json["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(raw_tag)
        .to_string();
    let release_notes = json["body"].as_str().unwrap_or("").trim().to_string();
    let release_url = json["html_url"]
        .as_str()
        .unwrap_or("https://github.com/bana3biscuit/TickFlow/releases")
        .to_string();

    let installer_url = json["assets"].as_array().and_then(|assets| {
        assets.iter().find_map(|a| {
            let name = a["name"].as_str().unwrap_or("");
            if name.ends_with("-setup.exe") || name.ends_with(".exe") {
                a["browser_download_url"].as_str().map(|s| s.to_string())
            } else {
                None
            }
        })
    });

    Ok(UpdateCheckResult {
        has_update: is_newer_version(&current_version, &latest_version),
        current_version,
        latest_version,
        release_title,
        release_notes,
        release_url,
        installer_url,
    })
}

#[tauri::command]
pub fn open_release_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://github.com/bana3biscuit/TickFlow/") {
        return Err("仅允许打开 TickFlow 官方 GitHub 发布链接".to_string());
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("无法打开浏览器: {e}"))?;
    }

    Ok(())
}

#[cfg(test)]
mod update_tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
    }
}

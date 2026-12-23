use std::sync::Mutex;

use chrono::{Datelike, Local, NaiveDate, TimeZone, Timelike};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, Size, State};

use crate::db::repo::Repository;
use crate::domain::calculator::{
    base_hour_cents, build_ticker_snapshot, calc_schedule_work_mins,
    elapsed_scheduled_work_secs_before, elapsed_work_secs_from_custom_start, monthly_workday_cents,
    parse_overtime_interval, pay_period_for, rate_cents_per_sec, scheduled_payday,
};
use crate::domain::calendar::Calendar;
use crate::domain::models::{
    DayType, LedgerEntry, MonthlyRichSummary, OvertimeTemplate, PayPeriodSummary, SalaryProfile,
    SummaryPopupPayload, TickerSnapshot, WebhookSettings, WidgetDisplayMode, WorkState,
    WorkSummaryRecord,
};
use crate::domain::state_machine::{ScheduledOvertime, StateMachine};
use crate::system::stealth::{set_window_exclude_from_capture, BossKeyGuard};
use crate::system::webhook::{detect_local_ipv4, WebhookServerHandle};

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
    pub current_date: NaiveDate,
    pub settled_today_cents: f64,
    pub today_work_secs: f64,
    pub today_work_cents: f64,
    pub current_ot_secs: f64,
    pub current_ot_cents: f64,
    pub current_ot_multiplier: f64,
    pub daily_summary_auto_triggered: bool,
    pub initialized_today_from_schedule: bool,
    pub today_custom_start_mins: Option<i32>,
    pub segment_start_ms: i64,
    pub active_state: WorkState,
    pub active_ot_name: Option<String>,
    pub boss_key_guard: BossKeyGuard,
    pub hidden_by_fullscreen: bool,
    pub pending_summary: Option<SummaryPopupPayload>,
    pub webhook_server: WebhookServerHandle,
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

    pub fn load_webhook_settings(&self) -> WebhookSettings {
        let repo = Repository { conn: &self.conn };
        repo.get_setting("webhook_settings")
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<WebhookSettings>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_webhook_settings(&self, settings: &WebhookSettings) -> Result<(), String> {
        let repo = Repository { conn: &self.conn };
        let raw = serde_json::to_string(settings).map_err(|e| e.to_string())?;
        repo.set_setting("webhook_settings", &raw)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn ensure_same_day(&mut self, today: NaiveDate, now_ms: i64) {
        if today != self.current_date {
            self.current_date = today;
            self.settled_today_cents = 0.0;
            self.today_work_secs = 0.0;
            self.today_work_cents = 0.0;
            self.current_ot_secs = 0.0;
            self.current_ot_cents = 0.0;
            self.daily_summary_auto_triggered = false;
            self.initialized_today_from_schedule = false;
            self.today_custom_start_mins = None;
            self.scheduled_today.clear();
            self.active_ot_name = None;
            self.machine.today_slack_secs = 0;
            self.machine.slack_started = None;
            self.machine.clear_manual();
            self.active_state = WorkState::OffDuty;
            self.segment_start_ms = now_ms;
        }
    }

    fn default_ot_multiplier(&self, profile: &SalaryProfile, today: NaiveDate) -> f64 {
        match self.calendar.resolve_day_type(today) {
            DayType::Holiday3x => profile.ot_rate_holiday,
            DayType::Weekend | DayType::CompanyPaidOff => profile.ot_rate_weekend,
            DayType::Workday | DayType::MakeupWorkday => profile.ot_rate_workday,
        }
    }

    fn settle_active_segment(&mut self, now_ms: i64, today: NaiveDate, profile: &SalaryProfile) {
        let elapsed_secs = ((now_ms - self.segment_start_ms).max(0) as f64) / 1000.0;
        let mult = if self.active_state == WorkState::Overtime {
            self.current_ot_multiplier
        } else {
            1.0
        };
        let prev_rate = rate_cents_per_sec(profile, &self.calendar, today, self.active_state, mult);
        let delta_cents = elapsed_secs * prev_rate;
        self.settled_today_cents += delta_cents;
        match self.active_state {
            WorkState::Working | WorkState::Slacking => {
                self.today_work_secs += elapsed_secs;
                self.today_work_cents += delta_cents;
            }
            WorkState::Overtime => {
                self.current_ot_secs += elapsed_secs;
                self.current_ot_cents += delta_cents;
            }
            _ => {}
        }
        self.segment_start_ms = now_ms;
    }

    fn record_daily_summary(
        &self,
        today: NaiveDate,
        profile: &SalaryProfile,
        hide_amount: bool,
    ) -> Result<SummaryPopupPayload, String> {
        let slack_secs = self.machine.today_slack_secs;
        let slack_cents = (slack_secs as f64
            * rate_cents_per_sec(profile, &self.calendar, today, WorkState::Working, 1.0))
        .round() as i64;
        let mut rec = WorkSummaryRecord {
            id: 0,
            date_str: today.to_string(),
            summary_type: "daily".to_string(),
            duration_secs: self.today_work_secs.round() as i64,
            earned_cents: self.today_work_cents.round() as i64,
            slack_secs,
            slack_cents,
            overtime_label: None,
            rate_multiplier: None,
            created_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        };
        let repo = Repository { conn: &self.conn };
        rec.id = repo.save_work_summary(&rec).map_err(|e| e.to_string())?;
        Ok(SummaryPopupPayload {
            kind: "daily".to_string(),
            hide_amount,
            daily: Some(rec),
            monthly: None,
        })
    }

    fn record_overtime_summary(
        &mut self,
        today: NaiveDate,
        hide_amount: bool,
    ) -> Result<SummaryPopupPayload, String> {
        let mut rec = WorkSummaryRecord {
            id: 0,
            date_str: today.to_string(),
            summary_type: "overtime".to_string(),
            duration_secs: self.current_ot_secs.round() as i64,
            earned_cents: self.current_ot_cents.round() as i64,
            slack_secs: 0,
            slack_cents: 0,
            overtime_label: self
                .active_ot_name
                .clone()
                .or_else(|| Some("自由加班".to_string())),
            rate_multiplier: Some(self.current_ot_multiplier),
            created_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        };
        let repo = Repository { conn: &self.conn };
        rec.id = repo.save_work_summary(&rec).map_err(|e| e.to_string())?;
        self.current_ot_secs = 0.0;
        self.current_ot_cents = 0.0;
        Ok(SummaryPopupPayload {
            kind: "overtime".to_string(),
            hide_amount,
            daily: Some(rec),
            monthly: None,
        })
    }

    pub fn build_monthly_rich_summary(
        &self,
        year: i32,
        month: u32,
    ) -> Result<MonthlyRichSummary, String> {
        let period_key = format!("{year:04}-{month:02}");
        let first_day = NaiveDate::from_ymd_opt(year, month, 1)
            .ok_or_else(|| "Invalid year/month".to_string())?;
        let next_first = if month == 12 {
            NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap()
        } else {
            NaiveDate::from_ymd_opt(year, month + 1, 1).unwrap()
        };
        let last_day = next_first - chrono::Duration::days(1);

        let repo = Repository { conn: &self.conn };
        let profile = repo
            .get_salary_profile(Some(&last_day.to_string()))
            .map_err(|e| e.to_string())?
            .or_else(|| repo.get_salary_profile(None).ok().flatten())
            .ok_or_else(|| "No salary profile configured".to_string())?;
        let summaries = repo
            .list_summaries_for_month(&period_key)
            .map_err(|e| e.to_string())?;
        let entries = repo
            .list_ledger_entries(Some(&period_key))
            .map_err(|e| e.to_string())?;

        let daily_rows: Vec<&WorkSummaryRecord> = summaries
            .iter()
            .filter(|s| s.summary_type == "daily")
            .collect();
        let ot_rows: Vec<&WorkSummaryRecord> = summaries
            .iter()
            .filter(|s| s.summary_type == "overtime")
            .collect();

        let (total_work_days, total_work_secs, total_base_earned_cents, total_slack_secs, total_slack_cents) =
            if !daily_rows.is_empty() {
                let days = daily_rows.len() as i64;
                let secs: i64 = daily_rows.iter().map(|r| r.duration_secs).sum();
                let earned: i64 = daily_rows.iter().map(|r| r.earned_cents).sum();
                let s_secs: i64 = daily_rows.iter().map(|r| r.slack_secs).sum();
                let s_cents: i64 = daily_rows.iter().map(|r| r.slack_cents).sum();
                (days, secs, earned, s_secs, s_cents)
            } else {
                // Fallback when upgrading mid-month: estimate from scheduled calendar workdays
                let workdays = self.calendar.count_workdays_in_period(first_day, last_day) as i64;
                let secs = workdays * (profile.standard_work_mins as i64) * 60;
                (workdays, secs, profile.monthly_base_cents, 0, 0)
            };

        let mut total_overtime_sessions = ot_rows.len() as i64;
        let mut total_overtime_secs: i64 = ot_rows.iter().map(|r| r.duration_secs).sum();
        let mut total_overtime_earned_cents: i64 = ot_rows.iter().map(|r| r.earned_cents).sum();

        let mut ledger_bonus_cents = 0i64;
        let mut ledger_deduction_cents = 0i64;
        for e in &entries {
            if e.category == "overtime" {
                total_overtime_sessions += 1;
                total_overtime_earned_cents += e.amount_cents;
                if total_overtime_secs == 0 {
                    // Estimate seconds from base hour rate if logged directly via ledger
                    let h_cents = base_hour_cents(&profile, &self.calendar, first_day).max(1.0);
                    total_overtime_secs += ((e.amount_cents as f64 / h_cents) * 3600.0).round() as i64;
                }
            } else if e.amount_cents >= 0 {
                ledger_bonus_cents += e.amount_cents;
            } else {
                ledger_deduction_cents += e.amount_cents;
            }
        }

        let grand_total_earned_cents = total_base_earned_cents
            + total_overtime_earned_cents
            + ledger_bonus_cents
            + ledger_deduction_cents;
        let target_monthly_cents = profile.monthly_base_cents.max(1);
        let completion_percent =
            ((grand_total_earned_cents as f64 / target_monthly_cents as f64) * 1000.0).round()
                / 10.0;
        let avg_daily_earned_cents = if total_work_days > 0 {
            grand_total_earned_cents / total_work_days
        } else {
            0
        };

        let work_hours = total_work_secs as f64 / 3600.0;
        let ot_hours = total_overtime_secs as f64 / 3600.0;
        let share_text = format!(
            "【薪流 TickFlow · {year}年{month}月战报】\n出勤：{total_work_days} 天（共 {work_hours:.1} 小时）\n底薪估算：¥{:.2}\n加班战果：{total_overtime_sessions} 次 / {ot_hours:.1} 小时（+¥{:.2}）\n奖金/补贴：+¥{:.2} | 扣款：¥{:.2}\n本月总计：¥{:.2}（月薪基准达成 {completion_percent:.1}%）",
            total_base_earned_cents as f64 / 100.0,
            total_overtime_earned_cents as f64 / 100.0,
            ledger_bonus_cents as f64 / 100.0,
            ledger_deduction_cents as f64 / 100.0,
            grand_total_earned_cents as f64 / 100.0,
        );

        Ok(MonthlyRichSummary {
            period_key,
            year,
            month,
            total_work_days,
            total_work_secs,
            total_base_earned_cents,
            total_overtime_sessions,
            total_overtime_secs,
            total_overtime_earned_cents,
            total_slack_secs,
            total_slack_cents,
            ledger_bonus_cents,
            ledger_deduction_cents,
            grand_total_earned_cents,
            target_monthly_cents,
            completion_percent,
            avg_daily_earned_cents,
            share_text,
        })
    }

    pub fn compute_snapshot(&mut self) -> Result<TickerSnapshot, String> {
        let (snap, _) = self.compute_snapshot_with_events()?;
        Ok(snap)
    }

    pub fn compute_snapshot_with_events(
        &mut self,
    ) -> Result<(TickerSnapshot, Option<SummaryPopupPayload>), String> {
        let now_local = Local::now();
        let now_naive = now_local.naive_local();
        let now_ms = now_local.timestamp_millis();
        let today = now_naive.date();
        self.ensure_same_day(today, now_ms);

        let (profile, templates) = {
            let repo = Repository { conn: &self.conn };
            let profile = repo
                .get_salary_profile(Some(&today.to_string()))
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "No salary profile configured".to_string())?;
            let templates = repo.list_overtime_templates().map_err(|e| e.to_string())?;
            (profile, templates)
        };
        let stealth = self.load_stealth_settings();

        let day_type = self.calendar.resolve_day_type(today);

        // Initialize today's already-completed scheduled work once when launching mid-workday
        if !self.initialized_today_from_schedule {
            self.initialized_today_from_schedule = true;
            if matches!(day_type, DayType::Workday | DayType::MakeupWorkday) {
                let prior_secs = elapsed_scheduled_work_secs_before(now_naive, &profile);
                if prior_secs > 0.0 {
                    let work_rate =
                        rate_cents_per_sec(&profile, &self.calendar, today, WorkState::Working, 1.0);
                    let prior_cents = prior_secs * work_rate;
                    self.today_work_secs = prior_secs;
                    self.today_work_cents = prior_cents;
                    self.settled_today_cents = prior_cents;
                }
            }
        }

        let mut resolved_state =
            self.machine
                .derive(now_naive, &profile, day_type, &self.scheduled_today);

        // If user backfilled an earlier custom start time today (e.g. 08:00 client visit
        // before normal 09:00 shift), keep state Working until normal schedule begins,
        // while preserving automatic lunch & off-duty transitions later in the day.
        if self.machine.manual.is_none() && resolved_state == WorkState::OffDuty {
            if let Some(custom_mins) = self.today_custom_start_mins {
                let now_mins = now_naive.time().hour() as i32 * 60 + now_naive.time().minute() as i32;
                let first_work_mins = profile
                    .schedule
                    .iter()
                    .filter(|s| s.slot_type == "work")
                    .filter_map(|s| {
                        let h = s.start.get(0..2)?.parse::<i32>().ok()?;
                        let m = s.start.get(3..5)?.parse::<i32>().ok()?;
                        Some(h * 60 + m)
                    })
                    .min()
                    .unwrap_or(9 * 60);
                if now_mins >= custom_mins && now_mins < first_work_mins {
                    resolved_state = WorkState::Working;
                }
            }
        }

        let mut triggered_summary: Option<SummaryPopupPayload> = None;
        if resolved_state != self.active_state {
            let prev_state = self.active_state;
            self.settle_active_segment(now_ms, today, &profile);
            self.active_state = resolved_state;
            if resolved_state == WorkState::Overtime {
                self.current_ot_secs = 0.0;
                self.current_ot_cents = 0.0;
                self.current_ot_multiplier = self.default_ot_multiplier(&profile, today);
            }

            if prev_state == WorkState::Overtime && resolved_state != WorkState::Overtime {
                if self.current_ot_secs >= 1.0 {
                    if let Ok(payload) = self.record_overtime_summary(today, stealth.hide_amount) {
                        triggered_summary = Some(payload);
                    }
                }
                self.active_ot_name = None;
            } else if matches!(prev_state, WorkState::Working | WorkState::Slacking)
                && resolved_state == WorkState::OffDuty
                && !self.daily_summary_auto_triggered
                && self.today_work_secs >= 60.0
            {
                self.daily_summary_auto_triggered = true;
                if let Ok(payload) =
                    self.record_daily_summary(today, &profile, stealth.hide_amount)
                {
                    triggered_summary = Some(payload);
                }
            }
        }

        let elapsed_secs = ((now_ms - self.segment_start_ms).max(0) as f64) / 1000.0;
        let mult = if self.active_state == WorkState::Overtime {
            self.current_ot_multiplier
        } else {
            1.0
        };
        let current_rate =
            rate_cents_per_sec(&profile, &self.calendar, today, self.active_state, mult);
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
        let (ledger_entries, periods) = {
            let repo = Repository { conn: &self.conn };
            let ledger_entries = repo
                .list_ledger_entries(Some(&current_period_key))
                .map_err(|e| e.to_string())?;
            let periods = repo.list_pay_periods().map_err(|e| e.to_string())?;
            (ledger_entries, periods)
        };
        let ledger_sum: i64 = ledger_entries
            .iter()
            .filter(|e| !e.settled_separately)
            .map(|e| e.amount_cents)
            .sum();
        let period_earned = (past_workdays as f64 * day_base).round() as i64
            + today_float.round() as i64
            + ledger_sum;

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
        Ok((snap, triggered_summary))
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
        for label in ["widget", "summary"] {
            if let Some(win) = app.get_webview_window(label) {
                if let Ok(hwnd) = win.hwnd() {
                    let _ = set_window_exclude_from_capture(hwnd.0 as isize, exclude);
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (app, exclude);
    }
}

pub fn present_summary_popup(
    app: &AppHandle,
    rt: &mut AppRuntime,
    payload: SummaryPopupPayload,
    force_show: bool,
) {
    rt.pending_summary = Some(payload.clone());
    let _ = app.emit("summary:saved", &payload);

    if !force_show && (rt.boss_key_guard.is_hidden() || rt.hidden_by_fullscreen) {
        return;
    }

    let stealth = rt.load_stealth_settings();
    if let Some(win) = app.get_webview_window("summary") {
        let (w, h) = if payload.kind == "monthly" {
            (460.0, 540.0)
        } else {
            (390.0, 310.0)
        };
        let _ = win.set_size(Size::Logical(LogicalSize {
            width: w,
            height: h,
        }));
        let _ = win.center();
        #[cfg(windows)]
        if let Ok(hwnd) = win.hwnd() {
            let _ = set_window_exclude_from_capture(hwnd.0 as isize, stealth.exclude_from_capture);
        }
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_always_on_top(true);
        let _ = win.set_focus();
    }
    let _ = app.emit("summary:show", &payload);
}

pub fn maybe_trigger_monthly_15th_summary(app: &AppHandle, rt: &mut AppRuntime) {
    let today = Local::now().date_naive();
    let repo = Repository { conn: &rt.conn };
    let payday_day = repo
        .get_salary_profile(Some(&today.to_string()))
        .ok()
        .flatten()
        .map(|p| p.payday_day)
        .unwrap_or(15);

    // Trigger on the 15th (or configured payday) of the month
    if today.day() != 15 && today.day() != payday_day {
        return;
    }

    let (prev_y, prev_m) = if today.month() == 1 {
        (today.year() - 1, 12)
    } else {
        (today.year(), today.month() - 1)
    };
    let prev_key = format!("{prev_y:04}-{prev_m:02}");
    let already_shown = repo
        .get_setting("last_monthly_summary_shown")
        .ok()
        .flatten()
        .as_deref()
        == Some(prev_key.as_str());
    if already_shown {
        return;
    }

    let _ = repo.set_setting("last_monthly_summary_shown", &prev_key);
    let stealth = rt.load_stealth_settings();
    if let Ok(monthly) = rt.build_monthly_rich_summary(prev_y, prev_m) {
        let payload = SummaryPopupPayload {
            kind: "monthly".to_string(),
            hide_amount: stealth.hide_amount,
            daily: None,
            monthly: Some(monthly),
        };
        present_summary_popup(app, rt, payload, false);
    }
}

pub fn handle_webhook_clock_action(
    app: &AppHandle,
    token: &str,
    action: &str,
    skip_token_check: bool,
) -> Result<String, (u16, String)> {
    let state = app
        .try_state::<AppState>()
        .ok_or_else(|| (500, "应用状态未就绪".to_string()))?;
    let mut rt = state
        .0
        .lock()
        .map_err(|_| (500, "无法锁定应用状态".to_string()))?;

    let mut wh = rt.load_webhook_settings();
    if !skip_token_check {
        if !wh.enabled {
            return Err((403, "本地 Webhook 未开启".to_string()));
        }
        if !wh.token.is_empty() && token != wh.token {
            return Err((401, "口令（token）校验失败".to_string()));
        }
    }

    let now_local = Local::now();
    let now_ms = now_local.timestamp_millis();
    let today = now_local.date_naive();
    rt.ensure_same_day(today, now_ms);
    let stealth = rt.load_stealth_settings();

    let profile = {
        let repo = Repository { conn: &rt.conn };
        repo.get_salary_profile(Some(&today.to_string()))
            .map_err(|e| (500, e.to_string()))?
            .ok_or_else(|| (500, "未配置薪酬方案".to_string()))?
    };

    let (msg, summary_to_show) = match action {
        "ping" => ("Webhook 连通正常".to_string(), None),
        "clock_in" | "work" | "start" => {
            rt.settle_active_segment(now_ms, today, &profile);
            rt.machine
                .set_manual(Some(WorkState::Working), now_local.naive_local());
            rt.active_state = WorkState::Working;
            rt.active_ot_name = None;
            rt.daily_summary_auto_triggered = false;
            ("已同步企业微信上班打卡，开始实时计薪".to_string(), None)
        }
        "clock_out" | "off_duty" | "end" => {
            let prev = rt.active_state;
            rt.settle_active_segment(now_ms, today, &profile);
            rt.machine
                .set_manual(Some(WorkState::OffDuty), now_local.naive_local());
            rt.active_state = WorkState::OffDuty;
            let summary = if prev == WorkState::Overtime {
                let s = rt.record_overtime_summary(today, stealth.hide_amount).ok();
                rt.active_ot_name = None;
                s
            } else {
                rt.daily_summary_auto_triggered = true;
                rt.record_daily_summary(today, &profile, stealth.hide_amount)
                    .ok()
            };
            ("已同步企业微信下班打卡，已生成今日总结".to_string(), summary)
        }
        "overtime_start" | "ot_start" => {
            rt.settle_active_segment(now_ms, today, &profile);
            rt.current_ot_secs = 0.0;
            rt.current_ot_cents = 0.0;
            rt.current_ot_multiplier = rt.default_ot_multiplier(&profile, today);
            rt.machine
                .set_manual(Some(WorkState::Overtime), now_local.naive_local());
            rt.active_state = WorkState::Overtime;
            rt.active_ot_name = Some("企业微信加班打卡".to_string());
            ("已同步企业微信加班开始".to_string(), None)
        }
        "overtime_end" | "ot_end" => {
            let prev = rt.active_state;
            rt.settle_active_segment(now_ms, today, &profile);
            rt.machine
                .set_manual(Some(WorkState::OffDuty), now_local.naive_local());
            rt.active_state = WorkState::OffDuty;
            let summary = if prev == WorkState::Overtime || rt.current_ot_secs > 0.0 {
                rt.record_overtime_summary(today, stealth.hide_amount).ok()
            } else {
                None
            };
            rt.active_ot_name = None;
            ("已同步企业微信加班结束，已生成加班总结".to_string(), summary)
        }
        _ => {
            return Err((
                400,
                format!("不支持的 action: {action}（支持 clock_in / clock_out / overtime_start / overtime_end / ping）"),
            ));
        }
    };

    wh.last_event_text = Some(format!("{action} · {msg}"));
    wh.last_event_at = Some(now_local.format("%Y-%m-%d %H:%M:%S").to_string());
    let _ = rt.save_webhook_settings(&wh);

    if let Ok(snap) = rt.compute_snapshot() {
        let _ = app.emit("ticker:snapshot", &snap);
    }
    let _ = app.emit("webhook:updated", &wh);
    if let Some(payload) = summary_to_show {
        present_summary_popup(app, &mut rt, payload, false);
    }

    Ok(msg)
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
    rt.ensure_same_day(today, now_ms);
    let stealth = rt.load_stealth_settings();

    let profile = {
        let repo = Repository { conn: &rt.conn };
        repo.get_salary_profile(Some(&today.to_string()))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "No salary profile".to_string())?
    };

    let prev_state = rt.active_state;
    rt.settle_active_segment(now_ms, today, &profile);

    rt.machine.set_manual(Some(state), now_local.naive_local());
    rt.active_state = state;

    let mut summary_to_show: Option<SummaryPopupPayload> = None;
    if prev_state == WorkState::Overtime && state != WorkState::Overtime {
        if rt.current_ot_secs >= 1.0 {
            summary_to_show = rt.record_overtime_summary(today, stealth.hide_amount).ok();
        }
        rt.active_ot_name = None;
    } else if state == WorkState::OffDuty
        && matches!(prev_state, WorkState::Working | WorkState::Slacking)
    {
        rt.daily_summary_auto_triggered = true;
        summary_to_show = rt
            .record_daily_summary(today, &profile, stealth.hide_amount)
            .ok();
    }

    if state == WorkState::Overtime {
        rt.current_ot_secs = 0.0;
        rt.current_ot_cents = 0.0;
        rt.current_ot_multiplier = rt.default_ot_multiplier(&profile, today);
    } else if state == WorkState::Working {
        rt.daily_summary_auto_triggered = false;
    }

    let snap = rt.compute_snapshot()?;
    let _ = app.emit("ticker:snapshot", &snap);
    if let Some(payload) = summary_to_show {
        present_summary_popup(&app, &mut rt, payload, false);
    }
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
        let profile = {
            let repo = Repository { conn: &rt.conn };
            repo.get_salary_profile(Some(&today.to_string()))
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "No salary profile".to_string())?
        };
        let mult = tpl
            .rate_multiplier
            .unwrap_or_else(|| rt.default_ot_multiplier(&profile, today));
        rt.settle_active_segment(now.timestamp_millis(), today, &profile);
        rt.current_ot_secs = 0.0;
        rt.current_ot_cents = 0.0;
        rt.current_ot_multiplier = mult;

        if snap_to_start && now.naive_local() > iv.start {
            let missed_secs = (now.naive_local() - iv.start).num_seconds().max(0) as f64;
            let ot_rate =
                rate_cents_per_sec(&profile, &rt.calendar, today, WorkState::Overtime, mult);
            let missed_cents = missed_secs * ot_rate;
            rt.settled_today_cents += missed_cents;
            rt.current_ot_secs += missed_secs;
            rt.current_ot_cents += missed_cents;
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
    mut profile: SalaryProfile,
) -> Result<SalaryProfile, String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    profile.standard_work_mins = calc_schedule_work_mins(&profile.schedule);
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

#[tauri::command]
pub fn get_webhook_settings(state: State<'_, AppState>) -> Result<WebhookSettings, String> {
    let rt = state.0.lock().map_err(|e| e.to_string())?;
    Ok(rt.load_webhook_settings())
}

#[tauri::command]
pub fn update_webhook_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: WebhookSettings,
) -> Result<WebhookSettings, String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    rt.save_webhook_settings(&settings)?;
    rt.webhook_server.restart(app, settings.clone())?;
    Ok(settings)
}

#[tauri::command]
pub fn get_local_ip_address() -> String {
    detect_local_ipv4()
}

#[tauri::command]
pub fn test_webhook_action(app: AppHandle, action: String) -> Result<String, String> {
    handle_webhook_clock_action(&app, "", &action, true).map_err(|(_, msg)| msg)
}

#[tauri::command]
pub fn get_daily_summaries(
    state: State<'_, AppState>,
    date_str: String,
) -> Result<Vec<WorkSummaryRecord>, String> {
    let rt = state.0.lock().map_err(|e| e.to_string())?;
    let repo = Repository { conn: &rt.conn };
    repo.list_summaries_for_date(&date_str)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_monthly_summary(
    state: State<'_, AppState>,
    year: Option<i32>,
    month: Option<u32>,
) -> Result<MonthlyRichSummary, String> {
    let rt = state.0.lock().map_err(|e| e.to_string())?;
    let today = Local::now().date_naive();
    let (y, m) = match (year, month) {
        (Some(yy), Some(mm)) => (yy, mm),
        _ => {
            if today.month() == 1 {
                (today.year() - 1, 12)
            } else {
                (today.year(), today.month() - 1)
            }
        }
    };
    rt.build_monthly_rich_summary(y, m)
}

#[tauri::command]
pub fn show_summary_popup(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    year: Option<i32>,
    month: Option<u32>,
) -> Result<SummaryPopupPayload, String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    let now_local = Local::now();
    let now_ms = now_local.timestamp_millis();
    let today = now_local.date_naive();
    rt.ensure_same_day(today, now_ms);
    let stealth = rt.load_stealth_settings();

    let payload = if kind == "monthly" {
        let (y, m) = match (year, month) {
            (Some(yy), Some(mm)) => (yy, mm),
            _ => {
                if today.month() == 1 {
                    (today.year() - 1, 12)
                } else {
                    (today.year(), today.month() - 1)
                }
            }
        };
        let monthly = rt.build_monthly_rich_summary(y, m)?;
        SummaryPopupPayload {
            kind: "monthly".to_string(),
            hide_amount: stealth.hide_amount,
            daily: None,
            monthly: Some(monthly),
        }
    } else if kind == "overtime" {
        let profile = {
            let repo = Repository { conn: &rt.conn };
            repo.get_salary_profile(Some(&today.to_string()))
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "No salary profile".to_string())?
        };
        if rt.active_state == WorkState::Overtime {
            rt.settle_active_segment(now_ms, today, &profile);
        }
        let rec = if rt.current_ot_secs > 0.0 {
            WorkSummaryRecord {
                id: 0,
                date_str: today.to_string(),
                summary_type: "overtime".to_string(),
                duration_secs: rt.current_ot_secs.round() as i64,
                earned_cents: rt.current_ot_cents.round() as i64,
                slack_secs: 0,
                slack_cents: 0,
                overtime_label: rt
                    .active_ot_name
                    .clone()
                    .or_else(|| Some("今日加班".to_string())),
                rate_multiplier: Some(rt.current_ot_multiplier),
                created_at: now_local.format("%Y-%m-%d %H:%M:%S").to_string(),
            }
        } else {
            let repo = Repository { conn: &rt.conn };
            repo.list_summaries_for_date(&today.to_string())
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|s| s.summary_type == "overtime")
                .unwrap_or(WorkSummaryRecord {
                    id: 0,
                    date_str: today.to_string(),
                    summary_type: "overtime".to_string(),
                    duration_secs: 0,
                    earned_cents: 0,
                    slack_secs: 0,
                    slack_cents: 0,
                    overtime_label: Some("今日暂无加班记录".to_string()),
                    rate_multiplier: Some(profile.ot_rate_workday),
                    created_at: now_local.format("%Y-%m-%d %H:%M:%S").to_string(),
                })
        };
        SummaryPopupPayload {
            kind: "overtime".to_string(),
            hide_amount: stealth.hide_amount,
            daily: Some(rec),
            monthly: None,
        }
    } else {
        let profile = {
            let repo = Repository { conn: &rt.conn };
            repo.get_salary_profile(Some(&today.to_string()))
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "No salary profile".to_string())?
        };
        rt.settle_active_segment(now_ms, today, &profile);
        rt.record_daily_summary(today, &profile, stealth.hide_amount)?
    };

    present_summary_popup(&app, &mut rt, payload.clone(), true);
    Ok(payload)
}

#[tauri::command]
pub fn get_pending_summary(state: State<'_, AppState>) -> Result<Option<SummaryPopupPayload>, String> {
    let rt = state.0.lock().map_err(|e| e.to_string())?;
    Ok(rt.pending_summary.clone())
}

#[tauri::command]
pub fn close_summary_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("summary") {
        let _ = win.hide();
    }
    Ok(())
}

#[tauri::command]
pub fn backfill_today_start_time(
    app: AppHandle,
    state: State<'_, AppState>,
    start_hhmm: String,
) -> Result<TickerSnapshot, String> {
    let mut rt = state.0.lock().map_err(|e| e.to_string())?;
    let now_local = Local::now();
    let now_naive = now_local.naive_local();
    let now_ms = now_local.timestamp_millis();
    let today = now_naive.date();
    rt.ensure_same_day(today, now_ms);

    let profile = {
        let repo = Repository { conn: &rt.conn };
        repo.get_salary_profile(Some(&today.to_string()))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "No salary profile".to_string())?
    };

    let parsed_time = chrono::NaiveTime::parse_from_str(start_hhmm.trim(), "%H:%M")
        .map_err(|_| "时间格式无效，请使用 HH:MM（例如 08:00）".to_string())?;
    let custom_mins = parsed_time.hour() as i32 * 60 + parsed_time.minute() as i32;

    let secs = elapsed_work_secs_from_custom_start(now_naive, &start_hhmm, &profile)
        .ok_or_else(|| "无法计算补记工时".to_string())?;
    let work_rate = rate_cents_per_sec(&profile, &rt.calendar, today, WorkState::Working, 1.0);
    let earned_cents = secs * work_rate;

    rt.today_work_secs = secs;
    rt.today_work_cents = earned_cents;
    rt.settled_today_cents = earned_cents + rt.current_ot_cents;
    rt.segment_start_ms = now_ms;
    rt.initialized_today_from_schedule = true;
    rt.today_custom_start_mins = Some(custom_mins);
    rt.daily_summary_auto_triggered = false;
    // Clear manual lock so lunch break & off-duty still auto-transition normally
    rt.machine.clear_manual();

    let snap = rt.compute_snapshot()?;
    let _ = app.emit("ticker:snapshot", &snap);
    Ok(snap)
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

use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkState {
    OffDuty,
    Working,
    Slacking,
    Lunch,
    Overtime,
    Leave,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DayType {
    Workday,
    Weekend,
    #[serde(rename = "holiday_3x")]
    Holiday3x,
    MakeupWorkday,
    CompanyPaidOff,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DailyBaseMode {
    ActualWorkdays,
    #[serde(rename = "fixed_2175")]
    Fixed2175,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaydayWeekendRule {
    Exact,
    PrevWorkday,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OvertimeSettlementMode {
    Paid,
    CompOff,
    FixedHourly,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetDisplayMode {
    Card,
    Mini,
    Player,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleSlot {
    pub start: String,
    pub end: String,
    #[serde(rename = "type")]
    pub slot_type: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SalaryProfile {
    pub id: i64,
    pub name: String,
    pub effective_from: String,
    pub pay_mode: String,
    pub monthly_base_cents: i64,
    pub gross_monthly_cents: Option<i64>,
    pub fixed_deduct_cents: i64,
    pub cycle_start_day: u32,
    pub payday_day: u32,
    pub payday_offset_month: i32,
    pub payday_weekend_rule: PaydayWeekendRule,
    pub daily_base_mode: DailyBaseMode,
    pub ot_leave_base_mode: DailyBaseMode,
    pub standard_work_mins: u32,
    pub schedule: Vec<ScheduleSlot>,
    pub ot_rate_workday: f64,
    pub ot_rate_weekend: f64,
    pub ot_rate_holiday: f64,
    pub ot_fixed_hour_cents: Option<i64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OvertimeTemplate {
    pub id: i64,
    pub name: String,
    pub start_hhmm: String,
    pub end_hhmm: String,
    pub settlement_mode: OvertimeSettlementMode,
    pub rate_multiplier: Option<f64>,
    pub fixed_hour_cents: Option<i64>,
    pub auto_stop_at_end: bool,
    pub sort_order: i32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PayPeriodSummary {
    pub id: i64,
    pub period_key: String,
    pub start_date: String,
    pub end_date: String,
    pub scheduled_payday: String,
    pub status: String,
    pub estimated_cents: i64,
    pub settled_cents: Option<i64>,
    pub settled_at: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerEntry {
    pub id: i64,
    pub period_key: String,
    pub entry_date: String,
    pub category: String,
    pub title: String,
    pub amount_cents: i64,
    pub include_in_today: bool,
    pub settled_separately: bool,
    pub note: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TickerSnapshot {
    pub timestamp_ms: i64,
    pub date_str: String,
    pub day_type: DayType,
    pub day_type_label: String,
    pub state: WorkState,
    pub state_label: String,
    pub today_earned_cents: i64,
    pub today_earned_float_cents: f64,
    pub rate_cents_per_sec: f64,
    pub today_slack_cents: i64,
    pub today_slack_secs: i64,
    pub period_earned_cents: i64,
    pub pending_receivable_cents: i64,
    pub days_until_payday: i64,
    pub has_pending_payday_verification: bool,
    pub active_overtime_template_name: Option<String>,
    pub suggested_overtime_template: Option<OvertimeTemplate>,
    pub hide_amount: bool,
    pub display_mode: WidgetDisplayMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkSummaryRecord {
    pub id: i64,
    pub date_str: String,
    pub summary_type: String, // "daily" | "overtime"
    pub duration_secs: i64,
    pub earned_cents: i64,
    pub slack_secs: i64,
    pub slack_cents: i64,
    pub overtime_label: Option<String>,
    pub rate_multiplier: Option<f64>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyRichSummary {
    pub period_key: String,
    pub year: i32,
    pub month: u32,
    pub total_work_days: i64,
    pub total_work_secs: i64,
    pub total_base_earned_cents: i64,
    pub total_overtime_sessions: i64,
    pub total_overtime_secs: i64,
    pub total_overtime_earned_cents: i64,
    pub total_slack_secs: i64,
    pub total_slack_cents: i64,
    pub ledger_bonus_cents: i64,
    pub ledger_deduction_cents: i64,
    pub grand_total_earned_cents: i64,
    pub target_monthly_cents: i64,
    pub completion_percent: f64,
    pub avg_daily_earned_cents: i64,
    pub share_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryPopupPayload {
    pub kind: String, // "daily" | "overtime" | "monthly"
    pub hide_amount: bool,
    pub daily: Option<WorkSummaryRecord>,
    pub monthly: Option<MonthlyRichSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookSettings {
    pub enabled: bool,
    pub port: u16,
    pub token: String,
    pub bind_lan: bool,
    pub last_event_text: Option<String>,
    pub last_event_at: Option<String>,
}

impl Default for WebhookSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 17890,
            token: "tickflow2026".to_string(),
            bind_lan: true,
            last_event_text: None,
            last_event_at: None,
        }
    }
}

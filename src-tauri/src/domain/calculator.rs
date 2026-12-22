use crate::domain::{calendar::Calendar, models::*};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
#[derive(Debug, Clone)]
pub struct OvertimeInterval {
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
}
pub fn parse_overtime_interval(
    date: NaiveDate,
    start: &str,
    end: &str,
) -> Option<OvertimeInterval> {
    let p = |s: &str| NaiveTime::parse_from_str(s, "%H:%M").ok();
    let a = p(start)?;
    let b = p(end)?;
    let mut e = date.and_time(b);
    let s = date.and_time(a);
    if b <= a {
        e += Duration::days(1)
    }
    Some(OvertimeInterval { start: s, end: e })
}
pub fn clamp_overtime(now: NaiveDateTime, iv: OvertimeInterval) -> Option<OvertimeInterval> {
    if now >= iv.end {
        return None;
    }
    Some(OvertimeInterval {
        start: if now > iv.start { now } else { iv.start },
        end: iv.end,
    })
}
pub fn monthly_workday_cents(profile: &SalaryProfile, calendar: &Calendar, date: NaiveDate) -> f64 {
    let start = NaiveDate::from_ymd_opt(date.year(), date.month(), 1).unwrap();
    let end = (if date.month() == 12 {
        NaiveDate::from_ymd_opt(date.year() + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(date.year(), date.month() + 1, 1).unwrap()
    }) - Duration::days(1);
    match profile.daily_base_mode {
        DailyBaseMode::Fixed2175 => profile.monthly_base_cents as f64 / 21.75,
        _ => {
            profile.monthly_base_cents as f64
                / calendar.count_workdays_in_period(start, end).max(1) as f64
        }
    }
}
pub fn base_hour_cents(profile: &SalaryProfile, calendar: &Calendar, date: NaiveDate) -> f64 {
    let day = match profile.ot_leave_base_mode {
        DailyBaseMode::Fixed2175 => profile.monthly_base_cents as f64 / 21.75,
        DailyBaseMode::ActualWorkdays => monthly_workday_cents(profile, calendar, date),
    };
    day / (profile.standard_work_mins.max(1) as f64 / 60.0)
}
pub fn rate_cents_per_sec(
    profile: &SalaryProfile,
    calendar: &Calendar,
    date: NaiveDate,
    state: WorkState,
    multiplier: f64,
) -> f64 {
    match state {
        WorkState::Working | WorkState::Slacking => {
            monthly_workday_cents(profile, calendar, date)
                / (profile.standard_work_mins.max(1) as f64 * 60.0)
        }
        WorkState::Overtime => base_hour_cents(profile, calendar, date) * multiplier / 3600.0,
        _ => 0.0,
    }
}
pub fn pay_period_for(date: NaiveDate, profile: &SalaryProfile) -> (NaiveDate, NaiveDate) {
    let y = date.year();
    let m = date.month();
    let start = if date.day() >= profile.cycle_start_day {
        NaiveDate::from_ymd_opt(y, m, profile.cycle_start_day.min(28)).unwrap()
    } else {
        let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
        (NaiveDate::from_ymd_opt(py, pm, profile.cycle_start_day.min(28)).unwrap())
    };
    let (ny, nm) = if start.month() == 12 {
        (start.year() + 1, 1)
    } else {
        (start.year(), start.month() + 1)
    };
    let end = NaiveDate::from_ymd_opt(ny, nm, profile.cycle_start_day.min(28)).unwrap()
        - Duration::days(1);
    (start, end)
}
pub fn scheduled_payday(
    period_start: NaiveDate,
    profile: &SalaryProfile,
    calendar: &Calendar,
) -> NaiveDate {
    let mut y = period_start.year();
    let mut m = period_start.month() as i32 + profile.payday_offset_month;
    if m > 12 {
        y += ((m - 1) / 12) as i32;
        m = (m - 1) % 12 + 1
    }
    let last = if m == 12 {
        NaiveDate::from_ymd_opt(y + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(y, m as u32 + 1, 1).unwrap()
    } - Duration::days(1);
    calendar.adjust_payday_for_weekend(
        NaiveDate::from_ymd_opt(y, m as u32, profile.payday_day.min(last.day())).unwrap(),
        profile.payday_weekend_rule,
    )
}
pub fn build_ticker_snapshot(
    timestamp_ms: i64,
    date: NaiveDate,
    state: WorkState,
    profile: &SalaryProfile,
    calendar: &Calendar,
    settled_today: f64,
    today_slack_secs: i64,
    period_earned: i64,
    unsettled_previous: i64,
    payday: NaiveDate,
    templates: &[OvertimeTemplate],
    hide_amount: bool,
    display_mode: WidgetDisplayMode,
) -> TickerSnapshot {
    let mult = if state == WorkState::Overtime {
        profile.ot_rate_workday
    } else {
        1.0
    };
    let rate = rate_cents_per_sec(profile, calendar, date, state, mult);
    let now = NaiveDateTime::from_timestamp_millis(timestamp_ms)
        .unwrap_or_else(|| date.and_hms_opt(0, 0, 0).unwrap());
    let today_float = settled_today + rate * ((timestamp_ms as f64 / 1000.0) % 86400.0);
    let suggestion = templates
        .iter()
        .find(|t| {
            if let Some(iv) = parse_overtime_interval(date, &t.start_hhmm, &t.end_hhmm) {
                let delta = (now - iv.start).num_seconds();
                delta >= -1800 && delta <= 3600 && now < iv.end
            } else {
                false
            }
        })
        .cloned();
    let active = templates
        .iter()
        .find(|t| {
            parse_overtime_interval(date, &t.start_hhmm, &t.end_hhmm)
                .map(|iv| now >= iv.start && now < iv.end)
                .unwrap_or(false)
        })
        .map(|t| t.name.clone());
    let days = (payday - date).num_days().max(0);
    let day_type = calendar.resolve_day_type(date);
    let day_type_label = match day_type {
        DayType::Workday => "工作日",
        DayType::Weekend => "休息日",
        DayType::Holiday3x => "法定假日",
        DayType::MakeupWorkday => "调休补班",
        DayType::CompanyPaidOff => "公司带薪假",
    }
    .to_string();
    let state_label = match state {
        WorkState::Working => "工作中",
        WorkState::Slacking => "摸鱼中",
        WorkState::Lunch => "午休中",
        WorkState::Overtime => "加班中",
        WorkState::Leave => "请假中",
        WorkState::OffDuty => "已下班",
    }
    .to_string();
    TickerSnapshot {
        timestamp_ms,
        date_str: date.to_string(),
        day_type,
        day_type_label,
        state,
        state_label,
        today_earned_cents: today_float.round() as i64,
        today_earned_float_cents: today_float,
        rate_cents_per_sec: rate,
        today_slack_cents: (today_slack_secs as f64
            * rate_cents_per_sec(profile, calendar, date, WorkState::Working, 1.0))
        .round() as i64,
        today_slack_secs,
        period_earned_cents: period_earned,
        pending_receivable_cents: unsettled_previous + period_earned,
        days_until_payday: days,
        has_pending_payday_verification: date >= payday,
        active_overtime_template_name: active,
        suggested_overtime_template: suggestion,
        hide_amount,
        display_mode,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overnight() {
        let d = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let x = parse_overtime_interval(d, "22:00", "01:00").unwrap();
        assert_eq!((x.end - x.start).num_hours(), 3)
    }
}

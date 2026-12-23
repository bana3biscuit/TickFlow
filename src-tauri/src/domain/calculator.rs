use crate::domain::{calendar::Calendar, models::*};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
#[derive(Debug, Clone)]
pub struct OvertimeInterval {
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
}
pub fn calc_schedule_work_mins(schedule: &[ScheduleSlot]) -> u32 {
    let mut total: i64 = 0;
    for slot in schedule {
        if slot.slot_type != "work" {
            continue;
        }
        if let (Ok(st), Ok(en)) = (
            NaiveTime::parse_from_str(&slot.start, "%H:%M"),
            NaiveTime::parse_from_str(&slot.end, "%H:%M"),
        ) {
            let mins = (en - st).num_minutes();
            if mins > 0 {
                total += mins;
            }
        }
    }
    if total > 0 {
        total as u32
    } else {
        480
    }
}

pub fn elapsed_scheduled_work_secs_before(now: NaiveDateTime, profile: &SalaryProfile) -> f64 {
    let today = now.date();
    let mut total_secs: i64 = 0;
    for slot in &profile.schedule {
        if slot.slot_type != "work" {
            continue;
        }
        if let (Ok(st), Ok(en)) = (
            NaiveTime::parse_from_str(&slot.start, "%H:%M"),
            NaiveTime::parse_from_str(&slot.end, "%H:%M"),
        ) {
            let s_dt = today.and_time(st);
            let e_dt = today.and_time(en);
            if e_dt <= s_dt {
                continue;
            }
            if now >= e_dt {
                total_secs += (e_dt - s_dt).num_seconds();
            } else if now > s_dt {
                total_secs += (now - s_dt).num_seconds();
            }
        }
    }
    total_secs.max(0) as f64
}

pub fn elapsed_work_secs_from_custom_start(
    now: NaiveDateTime,
    start_hhmm: &str,
    profile: &SalaryProfile,
) -> Option<f64> {
    let start_time = NaiveTime::parse_from_str(start_hhmm.trim(), "%H:%M").ok()?;
    let today = now.date();
    let start_dt = today.and_time(start_time);
    if now <= start_dt {
        return Some(0.0);
    }

    let mut total_secs = (now - start_dt).num_seconds();
    // Subtract any overlap with configured lunch slots between [start_dt, now]
    for slot in &profile.schedule {
        if slot.slot_type != "lunch" {
            continue;
        }
        if let (Ok(st), Ok(en)) = (
            NaiveTime::parse_from_str(&slot.start, "%H:%M"),
            NaiveTime::parse_from_str(&slot.end, "%H:%M"),
        ) {
            let l_start = today.and_time(st);
            let l_end = today.and_time(en);
            if l_end <= l_start {
                continue;
            }
            let ov_start = start_dt.max(l_start);
            let ov_end = now.min(l_end);
            if ov_end > ov_start {
                total_secs -= (ov_end - ov_start).num_seconds();
            }
        }
    }
    Some(total_secs.max(0) as f64)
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
    let today_float = settled_today;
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

    #[test]
    fn custom_start_subtracts_lunch() {
        let d = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let profile = SalaryProfile {
            id: 1,
            name: "test".into(),
            effective_from: "2026-01-01".into(),
            pay_mode: "monthly".into(),
            monthly_base_cents: 1500000,
            gross_monthly_cents: None,
            fixed_deduct_cents: 0,
            cycle_start_day: 1,
            payday_day: 15,
            payday_offset_month: 1,
            payday_weekend_rule: PaydayWeekendRule::Exact,
            daily_base_mode: DailyBaseMode::ActualWorkdays,
            ot_leave_base_mode: DailyBaseMode::Fixed2175,
            standard_work_mins: 450,
            schedule: vec![
                ScheduleSlot {
                    start: "09:00".into(),
                    end: "12:00".into(),
                    slot_type: "work".into(),
                },
                ScheduleSlot {
                    start: "12:00".into(),
                    end: "13:30".into(),
                    slot_type: "lunch".into(),
                },
                ScheduleSlot {
                    start: "13:30".into(),
                    end: "18:00".into(),
                    slot_type: "work".into(),
                },
            ],
            ot_rate_workday: 1.5,
            ot_rate_weekend: 2.0,
            ot_rate_holiday: 3.0,
            ot_fixed_hour_cents: None,
        };
        // From 08:00 to 14:30 = 6.5h minus 1.5h lunch = 5.0h = 18000s
        let now = d.and_hms_opt(14, 30, 0).unwrap();
        let secs = elapsed_work_secs_from_custom_start(now, "08:00", &profile).unwrap();
        assert_eq!(secs as i64, 18000);
    }
}

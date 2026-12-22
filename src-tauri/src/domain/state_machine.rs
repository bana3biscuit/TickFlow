use crate::domain::{calculator::parse_overtime_interval, models::*};
use chrono::{NaiveDate, NaiveDateTime};
#[derive(Debug, Clone)]
pub struct ScheduledOvertime {
    pub template: OvertimeTemplate,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
}
#[derive(Debug, Clone)]
pub struct StateMachine {
    pub manual: Option<WorkState>,
    pub current: WorkState,
    pub slack_started: Option<NaiveDateTime>,
    pub today_slack_secs: i64,
}
impl Default for StateMachine {
    fn default() -> Self {
        Self {
            manual: None,
            current: WorkState::OffDuty,
            slack_started: None,
            today_slack_secs: 0,
        }
    }
}
impl StateMachine {
    pub fn set_manual(&mut self, state: Option<WorkState>, now: NaiveDateTime) {
        if self.current == WorkState::Slacking {
            if let Some(s) = self.slack_started {
                self.today_slack_secs += (now - s).num_seconds().max(0)
            }
        }
        self.manual = state;
        self.current = state.unwrap_or(WorkState::OffDuty);
        self.slack_started = if self.current == WorkState::Slacking {
            Some(now)
        } else {
            None
        };
    }
    pub fn derive(
        &mut self,
        now: NaiveDateTime,
        profile: &SalaryProfile,
        day: crate::domain::models::DayType,
        scheduled: &[ScheduledOvertime],
    ) -> WorkState {
        if let Some(s) = self.manual {
            return s;
        }
        if let Some(x) = scheduled.iter().find(|x| now >= x.start && now < x.end) {
            self.current = WorkState::Overtime;
            return self.current;
        }
        if !matches!(day, DayType::Workday | DayType::MakeupWorkday) {
            self.current = WorkState::OffDuty;
            return self.current;
        }
        let mins = now.time().hour() as i32 * 60 + now.time().minute() as i32;
        for slot in &profile.schedule {
            let parse = |s: &str| {
                s.get(0..2).and_then(|h| {
                    s.get(3..5)
                        .and_then(|m| Some((h.parse::<i32>().ok()?, m.parse::<i32>().ok()?)))
                })
            };
            if let (Some((a, b)), Some((c, d))) = (parse(&slot.start), parse(&slot.end)) {
                let st = a * 60 + b;
                let en = c * 60 + d;
                if mins >= st && mins < en {
                    self.current = if slot.slot_type == "lunch" {
                        WorkState::Lunch
                    } else {
                        WorkState::Working
                    };
                    return self.current;
                }
            }
        }
        self.current = WorkState::OffDuty;
        self.current
    }
    pub fn clear_manual(&mut self) {
        self.manual = None
    }
    pub fn schedule_for(date: NaiveDate, template: OvertimeTemplate) -> Option<ScheduledOvertime> {
        let iv = parse_overtime_interval(date, &template.start_hhmm, &template.end_hhmm)?;
        Some(ScheduledOvertime {
            template,
            start: iv.start,
            end: iv.end,
        })
    }
}
use chrono::Timelike;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auto_lunch() {
        let p = SalaryProfile {
            id: 0,
            name: "x".into(),
            effective_from: "2026-01-01".into(),
            pay_mode: "monthly".into(),
            monthly_base_cents: 1,
            gross_monthly_cents: None,
            fixed_deduct_cents: 0,
            cycle_start_day: 1,
            payday_day: 15,
            payday_offset_month: 1,
            payday_weekend_rule: PaydayWeekendRule::Exact,
            daily_base_mode: DailyBaseMode::ActualWorkdays,
            ot_leave_base_mode: DailyBaseMode::Fixed2175,
            standard_work_mins: 480,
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
            ],
            ot_rate_workday: 1.5,
            ot_rate_weekend: 2.,
            ot_rate_holiday: 3.,
            ot_fixed_hour_cents: None,
        };
        let mut s = StateMachine::default();
        assert_eq!(
            s.derive(
                NaiveDate::from_ymd_opt(2026, 1, 1)
                    .unwrap()
                    .and_hms_opt(12, 30, 0)
                    .unwrap(),
                &p,
                DayType::Workday,
                &[]
            ),
            WorkState::Lunch
        )
    }
}

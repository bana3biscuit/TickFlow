use crate::domain::models::{DayType, PaydayWeekendRule};
use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::Deserialize;
use std::collections::HashMap;
#[derive(Deserialize)]
struct Builtin {
    holidays: HashMap<String, Item>,
}
#[derive(Deserialize)]
struct Item {
    #[serde(rename = "dayType")]
    day_type: String,
    note: Option<String>,
}
#[derive(Debug, Clone, Default)]
pub struct Calendar {
    pub overrides: HashMap<NaiveDate, DayType>,
}
impl Calendar {
    pub fn new() -> Self {
        Self {
            overrides: HashMap::new(),
        }
    }
    pub fn with_overrides(overrides: HashMap<NaiveDate, DayType>) -> Self {
        Self { overrides }
    }
    pub fn set_override(&mut self, date: NaiveDate, ty: DayType) {
        self.overrides.insert(date, ty);
    }
    pub fn resolve_builtin_note(&self, date: NaiveDate) -> Option<String> {
        let raw = include_str!("../assets/holidays_cn.json");
        if let Ok(b) = serde_json::from_str::<Builtin>(raw) {
            if let Some(i) = b.holidays.get(&date.to_string()) {
                return i.note.clone();
            }
        }
        None
    }
    pub fn resolve_day_type(&self, date: NaiveDate) -> DayType {
        if let Some(x) = self.overrides.get(&date) {
            return *x;
        }
        let raw = include_str!("../assets/holidays_cn.json");
        if let Ok(b) = serde_json::from_str::<Builtin>(raw) {
            if let Some(i) = b.holidays.get(&date.to_string()) {
                return match i.day_type.as_str() {
                    "holiday_3x" => DayType::Holiday3x,
                    "makeup_workday" => DayType::MakeupWorkday,
                    "company_paid_off" => DayType::CompanyPaidOff,
                    "workday" => DayType::Workday,
                    _ => DayType::Weekend,
                };
            }
        }
        match date.weekday() {
            Weekday::Sat | Weekday::Sun => DayType::Weekend,
            _ => DayType::Workday,
        }
    }
    pub fn count_workdays_in_period(&self, start: NaiveDate, end: NaiveDate) -> u32 {
        let mut d = start;
        let mut n = 0;
        while d <= end {
            if matches!(
                self.resolve_day_type(d),
                DayType::Workday | DayType::MakeupWorkday
            ) {
                n += 1
            }
            d += Duration::days(1)
        }
        n
    }
    pub fn adjust_payday_for_weekend(&self, date: NaiveDate, rule: PaydayWeekendRule) -> NaiveDate {
        if rule == PaydayWeekendRule::Exact {
            return date;
        }
        let mut d = date;
        while matches!(
            self.resolve_day_type(d),
            DayType::Weekend | DayType::CompanyPaidOff | DayType::Holiday3x
        ) {
            d -= Duration::days(1)
        }
        d
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weekend() {
        let c = Calendar::new();
        assert_eq!(
            c.resolve_day_type(NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()),
            DayType::Weekend
        );
    }
    #[test]
    fn count() {
        let c = Calendar::new();
        assert_eq!(
            c.count_workdays_in_period(
                NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()
            ),
            5
        );
    }
}

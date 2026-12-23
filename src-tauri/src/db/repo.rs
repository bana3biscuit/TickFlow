use super::migrations;
use crate::domain::models::*;
use chrono::{Datelike, Duration, NaiveDate, Utc};
use rusqlite::{params, Connection, OptionalExtension, Result};
pub struct Repository<'a> {
    pub conn: &'a Connection,
}
impl<'a> Repository<'a> {
    pub fn new(conn: &'a Connection) -> Result<Self> {
        migrations::migrate(conn)?;
        let r = Self { conn };
        r.initialize_defaults()?;
        Ok(r)
    }
    pub fn initialize_defaults(&self) -> Result<()> {
        if self
            .conn
            .query_row("SELECT COUNT(*) FROM salary_profiles", [], |r| {
                r.get::<_, i64>(0)
            })?
            == 0
        {
            let schedule = serde_json::to_string(&vec![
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
            ])
            .unwrap();
            self.conn.execute("INSERT INTO salary_profiles(name,effective_from,pay_mode,monthly_base_cents,fixed_deduct_cents,cycle_start_day,payday_day,payday_offset_month,payday_weekend_rule,daily_base_mode,ot_leave_base_mode,standard_work_mins,schedule_json,created_at) VALUES('默认方案',date('now'),'monthly',1500000,0,1,15,1,'prev_workday','actual_workdays','fixed_2175',450,?,datetime('now'))",[schedule])?;
        }
        if self
            .conn
            .query_row("SELECT COUNT(*) FROM overtime_templates", [], |r| {
                r.get::<_, i64>(0)
            })?
            == 0
        {
            self.conn.execute("INSERT INTO overtime_templates(name,start_hhmm,end_hhmm,settlement_mode,rate_multiplier,auto_stop_at_end) VALUES('晚间加班','19:00','23:00','paid',1.5,1)",[])?;
        }
        let p: SalaryProfile = self.get_salary_profile(None)?.unwrap();
        let today = Utc::now().date_naive();
        let (s, e) = crate::domain::calculator::pay_period_for(today, &p);
        for d in [s, e - Duration::days(31)] {
            let (ps, pe) = crate::domain::calculator::pay_period_for(d, &p);
            let key = ps.format("%Y-%m").to_string();
            self.conn.execute(
                "INSERT OR IGNORE INTO pay_periods(period_key,start_date,end_date,scheduled_payday) VALUES(?,?,?,?)",
                params![
                    key,
                    ps.to_string(),
                    pe.to_string(),
                    crate::domain::calculator::scheduled_payday(
                        ps,
                        &p,
                        &crate::domain::calendar::Calendar::new()
                    )
                    .to_string()
                ],
            )?;
        }
        Ok(())
    }
    pub fn get_salary_profile(&self, date: Option<&str>) -> Result<Option<SalaryProfile>> {
        let sql="SELECT id,name,effective_from,pay_mode,monthly_base_cents,gross_monthly_cents,fixed_deduct_cents,cycle_start_day,payday_day,payday_offset_month,payday_weekend_rule,daily_base_mode,ot_leave_base_mode,standard_work_mins,schedule_json,ot_rate_workday,ot_rate_weekend,ot_rate_holiday,ot_fixed_hour_cents FROM salary_profiles WHERE effective_from<=COALESCE(?,date('now')) ORDER BY effective_from DESC,id DESC LIMIT 1";
        self.conn
            .query_row(sql, params![date], |r| {
                let sched: String = r.get(14)?;
                Ok(SalaryProfile {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    effective_from: r.get(2)?,
                    pay_mode: r.get(3)?,
                    monthly_base_cents: r.get(4)?,
                    gross_monthly_cents: r.get(5)?,
                    fixed_deduct_cents: r.get(6)?,
                    cycle_start_day: r.get(7)?,
                    payday_day: r.get(8)?,
                    payday_offset_month: r.get(9)?,
                    payday_weekend_rule: match r.get::<_, String>(10)?.as_str() {
                        "exact" => PaydayWeekendRule::Exact,
                        _ => PaydayWeekendRule::PrevWorkday,
                    },
                    daily_base_mode: if r.get::<_, String>(11)? == "fixed_2175" {
                        DailyBaseMode::Fixed2175
                    } else {
                        DailyBaseMode::ActualWorkdays
                    },
                    ot_leave_base_mode: if r.get::<_, String>(12)? == "actual_workdays" {
                        DailyBaseMode::ActualWorkdays
                    } else {
                        DailyBaseMode::Fixed2175
                    },
                    standard_work_mins: r.get(13)?,
                    schedule: serde_json::from_str(&sched).unwrap_or_default(),
                    ot_rate_workday: r.get(15)?,
                    ot_rate_weekend: r.get(16)?,
                    ot_rate_holiday: r.get(17)?,
                    ot_fixed_hour_cents: r.get(18)?,
                })
            })
            .optional()
    }
    pub fn save_salary_profile(&self, p: &SalaryProfile) -> Result<i64> {
        let schedule = serde_json::to_string(&p.schedule).unwrap();
        let payday_rule = match p.payday_weekend_rule {
            PaydayWeekendRule::Exact => "exact",
            PaydayWeekendRule::PrevWorkday => "prev_workday",
        };
        let daily_mode = match p.daily_base_mode {
            DailyBaseMode::ActualWorkdays => "actual_workdays",
            DailyBaseMode::Fixed2175 => "fixed_2175",
        };
        let ot_mode = match p.ot_leave_base_mode {
            DailyBaseMode::ActualWorkdays => "actual_workdays",
            DailyBaseMode::Fixed2175 => "fixed_2175",
        };
        self.conn.execute(
            "INSERT INTO salary_profiles(name,effective_from,pay_mode,monthly_base_cents,gross_monthly_cents,fixed_deduct_cents,cycle_start_day,payday_day,payday_offset_month,payday_weekend_rule,daily_base_mode,ot_leave_base_mode,standard_work_mins,schedule_json,ot_rate_workday,ot_rate_weekend,ot_rate_holiday,ot_fixed_hour_cents,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,datetime('now'))",
            params![
                p.name,
                p.effective_from,
                p.pay_mode,
                p.monthly_base_cents,
                p.gross_monthly_cents,
                p.fixed_deduct_cents,
                p.cycle_start_day,
                p.payday_day,
                p.payday_offset_month,
                payday_rule,
                daily_mode,
                ot_mode,
                p.standard_work_mins,
                schedule,
                p.ot_rate_workday,
                p.ot_rate_weekend,
                p.ot_rate_holiday,
                p.ot_fixed_hour_cents
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn list_salary_profiles(&self) -> Result<Vec<SalaryProfile>> {
        let mut st = self.conn.prepare(
            "SELECT id,name,effective_from,pay_mode,monthly_base_cents,gross_monthly_cents,fixed_deduct_cents,cycle_start_day,payday_day,payday_offset_month,payday_weekend_rule,daily_base_mode,ot_leave_base_mode,standard_work_mins,schedule_json,ot_rate_workday,ot_rate_weekend,ot_rate_holiday,ot_fixed_hour_cents FROM salary_profiles ORDER BY effective_from DESC, id DESC",
        )?;
        let rows = st.query_map([], |r| {
            let sched: String = r.get(14)?;
            Ok(SalaryProfile {
                id: r.get(0)?,
                name: r.get(1)?,
                effective_from: r.get(2)?,
                pay_mode: r.get(3)?,
                monthly_base_cents: r.get(4)?,
                gross_monthly_cents: r.get(5)?,
                fixed_deduct_cents: r.get(6)?,
                cycle_start_day: r.get(7)?,
                payday_day: r.get(8)?,
                payday_offset_month: r.get(9)?,
                payday_weekend_rule: match r.get::<_, String>(10)?.as_str() {
                    "exact" => PaydayWeekendRule::Exact,
                    _ => PaydayWeekendRule::PrevWorkday,
                },
                daily_base_mode: if r.get::<_, String>(11)? == "fixed_2175" {
                    DailyBaseMode::Fixed2175
                } else {
                    DailyBaseMode::ActualWorkdays
                },
                ot_leave_base_mode: if r.get::<_, String>(12)? == "actual_workdays" {
                    DailyBaseMode::ActualWorkdays
                } else {
                    DailyBaseMode::Fixed2175
                },
                standard_work_mins: r.get(13)?,
                schedule: serde_json::from_str(&sched).unwrap_or_default(),
                ot_rate_workday: r.get(15)?,
                ot_rate_weekend: r.get(16)?,
                ot_rate_holiday: r.get(17)?,
                ot_fixed_hour_cents: r.get(18)?,
            })
        })?;
        rows.collect()
    }
    pub fn list_ledger_entries(&self, period_key: Option<&str>) -> Result<Vec<LedgerEntry>> {
        let mut out = Vec::new();
        if let Some(pk) = period_key {
            let mut st = self.conn.prepare(
                "SELECT id,period_key,entry_date,category,title,amount_cents,include_in_today,settled_separately,note FROM ledger_entries WHERE period_key=? ORDER BY entry_date DESC, id DESC",
            )?;
            let rows = st.query_map([pk], |r| {
                Ok(LedgerEntry {
                    id: r.get(0)?,
                    period_key: r.get(1)?,
                    entry_date: r.get(2)?,
                    category: r.get(3)?,
                    title: r.get(4)?,
                    amount_cents: r.get(5)?,
                    include_in_today: r.get::<_, i64>(6)? != 0,
                    settled_separately: r.get::<_, i64>(7)? != 0,
                    note: r.get(8)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut st = self.conn.prepare(
                "SELECT id,period_key,entry_date,category,title,amount_cents,include_in_today,settled_separately,note FROM ledger_entries ORDER BY entry_date DESC, id DESC",
            )?;
            let rows = st.query_map([], |r| {
                Ok(LedgerEntry {
                    id: r.get(0)?,
                    period_key: r.get(1)?,
                    entry_date: r.get(2)?,
                    category: r.get(3)?,
                    title: r.get(4)?,
                    amount_cents: r.get(5)?,
                    include_in_today: r.get::<_, i64>(6)? != 0,
                    settled_separately: r.get::<_, i64>(7)? != 0,
                    note: r.get(8)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }
    pub fn list_overtime_templates(&self) -> Result<Vec<OvertimeTemplate>> {
        let mut st=self.conn.prepare("SELECT id,name,start_hhmm,end_hhmm,settlement_mode,rate_multiplier,fixed_hour_cents,auto_stop_at_end,sort_order FROM overtime_templates ORDER BY sort_order,id")?;
        let rows = st.query_map([], |r| {
            Ok(OvertimeTemplate {
                id: r.get(0)?,
                name: r.get(1)?,
                start_hhmm: r.get(2)?,
                end_hhmm: r.get(3)?,
                settlement_mode: match r.get::<_, String>(4)?.as_str() {
                    "comp_off" => OvertimeSettlementMode::CompOff,
                    "fixed_hourly" => OvertimeSettlementMode::FixedHourly,
                    _ => OvertimeSettlementMode::Paid,
                },
                rate_multiplier: r.get(5)?,
                fixed_hour_cents: r.get(6)?,
                auto_stop_at_end: r.get::<_, i64>(7)? != 0,
                sort_order: r.get(8)?,
            })
        })?;
        rows.collect()
    }
    pub fn add_ledger_entry(&self, e: &LedgerEntry) -> Result<i64> {
        self.conn.execute("INSERT INTO ledger_entries(period_key,entry_date,category,title,amount_cents,include_in_today,settled_separately,note,created_at) VALUES(?,?,?,?,?,?,?,?,datetime('now'))",params![e.period_key,e.entry_date,e.category,e.title,e.amount_cents,e.include_in_today as i32,e.settled_separately as i32,e.note])?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn delete_ledger_entry(&self, id: i64) -> Result<usize> {
        self.conn
            .execute("DELETE FROM ledger_entries WHERE id=?", [id])
    }
    pub fn record_work_session(
        &self,
        date: &str,
        kind: &str,
        start: i64,
        rate: f64,
        origin: &str,
    ) -> Result<i64> {
        self.conn.execute("INSERT INTO work_sessions(date_str,session_type,start_ts,rate_multiplier,origin) VALUES(?,?,?,?,?)",params![date,kind,start,rate,origin])?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn end_work_session(&self, id: i64, end: i64) -> Result<usize> {
        self.conn.execute(
            "UPDATE work_sessions SET end_ts=? WHERE id=?",
            params![end, id],
        )
    }
    pub fn set_setting(&self, key: &str, value: &str) -> Result<usize> {
        self.conn.execute("INSERT INTO app_settings(key,value_json) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json",params![key,value])
    }
    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key=?",
                [key],
                |r| r.get(0),
            )
            .optional()
    }
    pub fn settle_pay_period(&self, key: &str, actual: i64) -> Result<usize> {
        self.conn.execute("UPDATE pay_periods SET status='settled',settled_at=datetime('now'),settled_cents=? WHERE period_key=?",params![actual,key])
    }
    pub fn set_calendar_override(
        &self,
        date_str: &str,
        day_type: DayType,
        note: Option<&str>,
    ) -> Result<usize> {
        let dt_str = match day_type {
            DayType::Workday => "workday",
            DayType::Weekend => "weekend",
            DayType::Holiday3x => "holiday_3x",
            DayType::MakeupWorkday => "makeup_workday",
            DayType::CompanyPaidOff => "company_paid_off",
        };
        self.conn.execute(
            "INSERT INTO calendar_overrides(date_str, day_type, note, source) VALUES(?,?,?, 'user') ON CONFLICT(date_str) DO UPDATE SET day_type=excluded.day_type, note=excluded.note, source='user'",
            params![date_str, dt_str, note],
        )
    }
    pub fn list_calendar_overrides(&self) -> Result<Vec<(String, DayType, Option<String>)>> {
        let mut st = self
            .conn
            .prepare("SELECT date_str, day_type, note FROM calendar_overrides")?;
        let rows = st.query_map([], |r| {
            let dt = match r.get::<_, String>(1)?.as_str() {
                "holiday_3x" => DayType::Holiday3x,
                "makeup_workday" => DayType::MakeupWorkday,
                "company_paid_off" => DayType::CompanyPaidOff,
                "weekend" => DayType::Weekend,
                _ => DayType::Workday,
            };
            Ok((r.get(0)?, dt, r.get(2)?))
        })?;
        rows.collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn init() {
        let c = Connection::open_in_memory().unwrap();
        let r = Repository::new(&c).unwrap();
        assert!(r.get_salary_profile(None).unwrap().is_some());
        assert_eq!(r.list_overtime_templates().unwrap().len(), 1);
    }
}

impl<'a> Repository<'a> {
    pub fn save_overtime_template(&self, t: &OvertimeTemplate) -> Result<i64> {
        let mode_str = match t.settlement_mode {
            OvertimeSettlementMode::Paid => "paid",
            OvertimeSettlementMode::CompOff => "comp_off",
            OvertimeSettlementMode::FixedHourly => "fixed_hourly",
        };
        self.conn.execute(
            "INSERT INTO overtime_templates(name,start_hhmm,end_hhmm,settlement_mode,rate_multiplier,fixed_hour_cents,auto_stop_at_end,sort_order) VALUES(?,?,?,?,?,?,?,?)",
            params![
                t.name,
                t.start_hhmm,
                t.end_hhmm,
                mode_str,
                t.rate_multiplier,
                t.fixed_hour_cents,
                t.auto_stop_at_end as i32,
                t.sort_order
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn delete_overtime_template(&self, id: i64) -> Result<usize> {
        self.conn
            .execute("DELETE FROM overtime_templates WHERE id=?", [id])
    }
    pub fn schedule_overtime(
        &self,
        date: &str,
        template_id: i64,
        start_ts: i64,
        end_ts: i64,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO scheduled_overtimes(date_str,template_id,start_ts,end_ts) VALUES(?,?,?,?)",
            params![date, template_id, start_ts, end_ts],
        )?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn cancel_scheduled_overtime(&self, id: i64) -> Result<usize> {
        self.conn.execute(
            "UPDATE scheduled_overtimes SET status='cancelled' WHERE id=?",
            [id],
        )
    }
    pub fn list_pay_periods(&self) -> Result<Vec<PayPeriodSummary>> {
        let mut s=self.conn.prepare("SELECT id,period_key,start_date,end_date,scheduled_payday,status,0,settled_cents,settled_at FROM pay_periods ORDER BY start_date")?;
        let rows = s.query_map([], |r| {
            Ok(PayPeriodSummary {
                id: r.get(0)?,
                period_key: r.get(1)?,
                start_date: r.get(2)?,
                end_date: r.get(3)?,
                scheduled_payday: r.get(4)?,
                status: r.get(5)?,
                estimated_cents: r.get(6)?,
                settled_cents: r.get(7)?,
                settled_at: r.get(8)?,
            })
        })?;
        rows.collect()
    }

    pub fn save_work_summary(&self, rec: &WorkSummaryRecord) -> Result<i64> {
        if rec.summary_type == "daily" {
            // Upsert daily summary per date so manual re-clock-out updates the same day's record
            if let Some(existing_id) = self
                .conn
                .query_row(
                    "SELECT id FROM daily_summaries WHERE date_str=? AND summary_type='daily' ORDER BY id DESC LIMIT 1",
                    [&rec.date_str],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
            {
                self.conn.execute(
                    "UPDATE daily_summaries SET duration_secs=?, earned_cents=?, slack_secs=?, slack_cents=?, created_at=datetime('now','localtime') WHERE id=?",
                    params![
                        rec.duration_secs,
                        rec.earned_cents,
                        rec.slack_secs,
                        rec.slack_cents,
                        existing_id
                    ],
                )?;
                return Ok(existing_id);
            }
        }
        self.conn.execute(
            "INSERT INTO daily_summaries(date_str,summary_type,duration_secs,earned_cents,slack_secs,slack_cents,overtime_label,rate_multiplier,created_at) VALUES(?,?,?,?,?,?,?,?,datetime('now','localtime'))",
            params![
                rec.date_str,
                rec.summary_type,
                rec.duration_secs,
                rec.earned_cents,
                rec.slack_secs,
                rec.slack_cents,
                rec.overtime_label,
                rec.rate_multiplier
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list_summaries_for_date(&self, date_str: &str) -> Result<Vec<WorkSummaryRecord>> {
        let mut st = self.conn.prepare(
            "SELECT id,date_str,summary_type,duration_secs,earned_cents,slack_secs,slack_cents,overtime_label,rate_multiplier,created_at FROM daily_summaries WHERE date_str=? ORDER BY id DESC",
        )?;
        let rows = st.query_map([date_str], |r| {
            Ok(WorkSummaryRecord {
                id: r.get(0)?,
                date_str: r.get(1)?,
                summary_type: r.get(2)?,
                duration_secs: r.get(3)?,
                earned_cents: r.get(4)?,
                slack_secs: r.get(5)?,
                slack_cents: r.get(6)?,
                overtime_label: r.get(7)?,
                rate_multiplier: r.get(8)?,
                created_at: r.get(9)?,
            })
        })?;
        rows.collect()
    }

    pub fn list_summaries_for_month(&self, prefix_ym: &str) -> Result<Vec<WorkSummaryRecord>> {
        let pattern = format!("{prefix_ym}-%");
        let mut st = self.conn.prepare(
            "SELECT id,date_str,summary_type,duration_secs,earned_cents,slack_secs,slack_cents,overtime_label,rate_multiplier,created_at FROM daily_summaries WHERE date_str LIKE ? ORDER BY date_str ASC, id ASC",
        )?;
        let rows = st.query_map([pattern], |r| {
            Ok(WorkSummaryRecord {
                id: r.get(0)?,
                date_str: r.get(1)?,
                summary_type: r.get(2)?,
                duration_secs: r.get(3)?,
                earned_cents: r.get(4)?,
                slack_secs: r.get(5)?,
                slack_cents: r.get(6)?,
                overtime_label: r.get(7)?,
                rate_multiplier: r.get(8)?,
                created_at: r.get(9)?,
            })
        })?;
        rows.collect()
    }
}

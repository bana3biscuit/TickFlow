export type WorkState =
  | 'off_duty'
  | 'working'
  | 'slacking'
  | 'lunch'
  | 'overtime'
  | 'leave';

export type DayType =
  | 'workday'
  | 'weekend'
  | 'holiday_3x'
  | 'makeup_workday'
  | 'company_paid_off';

export type DailyBaseMode = 'actual_workdays' | 'fixed_2175';
export type PaydayWeekendRule = 'exact' | 'prev_workday';
export type OvertimeSettlementMode = 'paid' | 'comp_off' | 'fixed_hourly';
export type WidgetDisplayMode = 'card' | 'mini' | 'player';

export interface ScheduleSlot {
  start: string; // "HH:mm"
  end: string;   // "HH:mm"
  type: 'work' | 'lunch';
}

export interface SalaryProfile {
  id: number;
  name: string;
  effectiveFrom: string; // YYYY-MM-DD
  payMode: 'monthly' | 'hourly' | 'daily';
  monthlyBaseCents: number;
  grossMonthlyCents: number | null;
  fixedDeductCents: number;
  cycleStartDay: number;
  paydayDay: number;
  paydayOffsetMonth: number;
  paydayWeekendRule: PaydayWeekendRule;
  dailyBaseMode: DailyBaseMode;
  otLeaveBaseMode: DailyBaseMode;
  standardWorkMins: number;
  schedule: ScheduleSlot[];
  otRateWorkday: number;
  otRateWeekend: number;
  otRateHoliday: number;
  otFixedHourCents: number | null;
}

export interface OvertimeTemplate {
  id: number;
  name: string;
  startHhmm: string; // e.g. "19:00"
  endHhmm: string;   // e.g. "23:00"
  settlementMode: OvertimeSettlementMode;
  rateMultiplier: number | null;
  fixedHourCents: number | null;
  autoStopAtEnd: boolean;
  sortOrder: number;
}

export interface PayPeriodSummary {
  id: number;
  periodKey: string; // e.g. "2026-11"
  startDate: string;
  endDate: string;
  scheduledPayday: string;
  status: 'open' | 'pending_pay' | 'settled';
  estimatedCents: number;
  settledCents: number | null;
  settledAt: string | null;
}

export interface LedgerEntry {
  id: number;
  periodKey: string;
  entryDate: string;
  category:
    | 'bonus'
    | 'performance'
    | 'commission'
    | 'travel_allowance'
    | 'overtime'
    | 'deduction'
    | 'other';
  title: string;
  amountCents: number;
  includeInToday: boolean;
  settledSeparately: boolean;
  note: string | null;
}

export interface TickerSnapshot {
  /** Unix timestamp in milliseconds when snapshot was calculated */
  timestampMs: number;
  dateStr: string;
  dayType: DayType;
  dayTypeLabel: string; // e.g. "工作日" / "调休补班" / "法定假日" / "休息日"
  state: WorkState;
  stateLabel: string;   // e.g. "工作中" / "摸鱼中" / "午休中" / "加班中" / "已下班"
  /** Today's earned cents at timestampMs (integer cents, may have fractional cents via todayEarnedFloatCents) */
  todayEarnedCents: number;
  todayEarnedFloatCents: number;
  /** Current earning rate in cents per second (0 when paused/off_duty/comp_off) */
  rateCentsPerSec: number;
  /** Today's paid slacking earned cents (subset of todayEarned) */
  todaySlackCents: number;
  todaySlackSecs: number;
  /** Current pay period accumulated cents */
  periodEarnedCents: number;
  /** Pending receivable cents = unsettled previous periods + current period */
  pendingReceivableCents: number;
  /** Days until next unpaid payday; 0 means payday today or overdue pending verification */
  daysUntilPayday: number;
  hasPendingPaydayVerification: boolean;
  /** Active overtime template name if running/scheduled today */
  activeOvertimeTemplateName: string | null;
  /** Whether a matching overtime template can be snapped to right now */
  suggestedOvertimeTemplate: OvertimeTemplate | null;
  /** UI & stealth flags */
  hideAmount: boolean;
  displayMode: WidgetDisplayMode;
}

export interface CalendarDayInfo {
  dateStr: string;
  dayType: DayType;
  note: string | null;
  isOverride: boolean;
  overtimeCents: number;
  overtimeLabels: string[];
}

export interface StealthSettings {
  hideAmount: boolean;
  displayMode: WidgetDisplayMode;
  fullscreenAutoHide: boolean;
  excludeFromCapture: boolean;
  bossKey: string;
  doubleTapToRestore: boolean;
  trayAliasName: string;
  trayIconPreset: string;
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  releaseTitle: string;
  releaseNotes: string;
  releaseUrl: string;
  installerUrl: string | null;
}

export interface WorkSummaryRecord {
  id: number;
  dateStr: string;
  summaryType: 'daily' | 'overtime';
  durationSecs: number;
  earnedCents: number;
  slackSecs: number;
  slackCents: number;
  overtimeLabel: string | null;
  rateMultiplier: number | null;
  createdAt: string;
}

export interface MonthlyRichSummary {
  periodKey: string;
  year: number;
  month: number;
  totalWorkDays: number;
  totalWorkSecs: number;
  totalBaseEarnedCents: number;
  totalOvertimeSessions: number;
  totalOvertimeSecs: number;
  totalOvertimeEarnedCents: number;
  totalSlackSecs: number;
  totalSlackCents: number;
  ledgerBonusCents: number;
  ledgerDeductionCents: number;
  grandTotalEarnedCents: number;
  targetMonthlyCents: number;
  completionPercent: number;
  avgDailyEarnedCents: number;
  shareText: string;
}

export interface SummaryPopupPayload {
  kind: 'daily' | 'overtime' | 'monthly';
  hideAmount: boolean;
  daily: WorkSummaryRecord | null;
  monthly: MonthlyRichSummary | null;
}

export interface WebhookSettings {
  enabled: boolean;
  port: number;
  token: string;
  bindLan: boolean;
  lastEventText: string | null;
  lastEventAt: string | null;
}

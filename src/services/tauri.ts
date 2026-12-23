import type {
  CalendarDayInfo,
  DayType,
  LedgerEntry,
  MonthlyRichSummary,
  OvertimeTemplate,
  PayPeriodSummary,
  SalaryProfile,
  StealthSettings,
  SummaryPopupPayload,
  TickerSnapshot,
  UpdateCheckResult,
  WebhookSettings,
  WidgetDisplayMode,
  WorkState,
  WorkSummaryRecord,
} from '@/types/tickflow';

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

// --- In-memory mock fallback for browser preview ---
let mockState: WorkState = 'working';
let mockHideAmount = false;
let mockDisplayMode: WidgetDisplayMode = 'card';
let mockBaseTodayCents = 2442;
let mockLastSwitchMs = Date.now();
let mockSlackCents = 312;
let mockSlackSecs = 165;
let mockActiveOtName: string | null = null;

const mockTemplates: OvertimeTemplate[] = [
  {
    id: 1,
    name: '晚间加班',
    startHhmm: '19:00',
    endHhmm: '23:00',
    settlementMode: 'paid',
    rateMultiplier: 1.5,
    fixedHourCents: null,
    autoStopAtEnd: true,
    sortOrder: 0,
  },
];

let mockProfiles: SalaryProfile[] = [
  {
    id: 1,
    name: '默认方案',
    effectiveFrom: '2026-01-01',
    payMode: 'monthly',
    monthlyBaseCents: 1800000,
    grossMonthlyCents: 2200000,
    fixedDeductCents: 400000,
    cycleStartDay: 1,
    paydayDay: 15,
    paydayOffsetMonth: 1,
    paydayWeekendRule: 'prev_workday',
    dailyBaseMode: 'actual_workdays',
    otLeaveBaseMode: 'fixed_2175',
    standardWorkMins: 480,
    schedule: [
      { start: '09:00', end: '12:00', type: 'work' },
      { start: '12:00', end: '13:30', type: 'lunch' },
      { start: '13:30', end: '18:00', type: 'work' },
    ],
    otRateWorkday: 1.5,
    otRateWeekend: 2.0,
    otRateHoliday: 3.0,
    otFixedHourCents: null,
  },
];

let mockPeriods: PayPeriodSummary[] = [
  {
    id: 1,
    periodKey: '2026-11',
    startDate: '2026-11-01',
    endDate: '2026-11-30',
    scheduledPayday: '2026-12-15',
    status: 'pending_pay',
    estimatedCents: 800000,
    settledCents: null,
    settledAt: null,
  },
  {
    id: 2,
    periodKey: '2026-12',
    startDate: '2026-12-01',
    endDate: '2026-12-31',
    scheduledPayday: '2027-01-15',
    status: 'open',
    estimatedCents: 1100000,
    settledCents: null,
    settledAt: null,
  },
];

let mockLedger: LedgerEntry[] = [
  {
    id: 1,
    periodKey: '2026-12',
    entryDate: '2026-12-18',
    category: 'travel_allowance',
    title: '出差补贴（2天）',
    amountCents: 30000,
    includeInToday: false,
    settledSeparately: false,
    note: '上海客户现场',
  },
  {
    id: 2,
    periodKey: '2026-12',
    entryDate: '2026-12-20',
    category: 'performance',
    title: '月度绩效激励',
    amountCents: 120000,
    includeInToday: false,
    settledSeparately: false,
    note: null,
  },
];

let mockStealth: StealthSettings = {
  hideAmount: false,
  displayMode: 'card',
  fullscreenAutoHide: true,
  excludeFromCapture: true,
  bossKey: 'Alt+Shift+H',
  doubleTapToRestore: true,
  trayAliasName: 'TickFlow',
  trayIconPreset: 'default',
};

function currentMockRate(state: WorkState): number {
  const baseRate = 1.89; // cents / sec
  switch (state) {
    case 'working':
    case 'slacking':
      return baseRate;
    case 'overtime':
      return baseRate * 1.5;
    default:
      return 0;
  }
}

function stateLabel(state: WorkState): string {
  switch (state) {
    case 'working':
      return '工作中';
    case 'slacking':
      return '摸鱼中';
    case 'lunch':
      return '午休中';
    case 'overtime':
      return '加班中';
    case 'leave':
      return '请假中';
    case 'off_duty':
      return '已下班';
  }
}

function buildMockSnapshot(): TickerSnapshot {
  const now = Date.now();
  const elapsedSec = Math.max(0, (now - mockLastSwitchMs) / 1000);
  const rate = currentMockRate(mockState);
  const floatCents = mockBaseTodayCents + elapsedSec * rate;
  const pendingPrev = mockPeriods
    .filter((p) => p.status === 'pending_pay')
    .reduce((acc, p) => acc + p.estimatedCents, 0);
  const currentPeriod = mockPeriods.find((p) => p.status === 'open')?.estimatedCents ?? 1100000;

  return {
    timestampMs: now,
    dateStr: new Date().toISOString().slice(0, 10),
    dayType: 'workday',
    dayTypeLabel: '工作日',
    state: mockState,
    stateLabel: stateLabel(mockState),
    todayEarnedCents: Math.round(floatCents),
    todayEarnedFloatCents: floatCents,
    rateCentsPerSec: rate,
    todaySlackCents:
      mockState === 'slacking' ? Math.round(mockSlackCents + elapsedSec * rate) : mockSlackCents,
    todaySlackSecs:
      mockState === 'slacking' ? Math.round(mockSlackSecs + elapsedSec) : mockSlackSecs,
    periodEarnedCents: currentPeriod + Math.round(floatCents),
    pendingReceivableCents: pendingPrev + currentPeriod + Math.round(floatCents),
    daysUntilPayday: pendingPrev > 0 ? 0 : 9,
    hasPendingPaydayVerification: pendingPrev > 0,
    activeOvertimeTemplateName: mockActiveOtName,
    suggestedOvertimeTemplate: mockTemplates[0] ?? null,
    hideAmount: mockHideAmount,
    displayMode: mockDisplayMode,
  };
}

async function invokeCmd<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<T>(cmd, args);
}

export const tickflowApi = {
  async getTickerSnapshot(): Promise<TickerSnapshot> {
    if (isTauriRuntime()) {
      return invokeCmd<TickerSnapshot>('get_ticker_snapshot');
    }
    return buildMockSnapshot();
  },

  async switchWorkState(state: WorkState): Promise<TickerSnapshot> {
    if (isTauriRuntime()) {
      return invokeCmd<TickerSnapshot>('switch_work_state', { state });
    }
    const snap = buildMockSnapshot();
    mockBaseTodayCents = snap.todayEarnedFloatCents;
    mockSlackCents = snap.todaySlackCents;
    mockSlackSecs = snap.todaySlackSecs;
    mockLastSwitchMs = Date.now();
    mockState = state;
    if (state !== 'overtime') mockActiveOtName = null;
    return buildMockSnapshot();
  },

  async startOvertimeWithTemplate(templateId: number, snapToStart: boolean): Promise<TickerSnapshot> {
    if (isTauriRuntime()) {
      return invokeCmd<TickerSnapshot>('start_overtime_with_template', {
        templateId,
        snapToStart,
      });
    }
    const tpl = mockTemplates.find((t) => t.id === templateId);
    const snap = buildMockSnapshot();
    mockBaseTodayCents = snap.todayEarnedFloatCents + (snapToStart ? 220 : 0);
    mockLastSwitchMs = Date.now();
    mockState = 'overtime';
    mockActiveOtName = tpl ? `${tpl.name} ${tpl.startHhmm}-${tpl.endHhmm}` : '晚间加班';
    return buildMockSnapshot();
  },

  async scheduleOvertimeToday(templateId: number): Promise<TickerSnapshot> {
    if (isTauriRuntime()) {
      return invokeCmd<TickerSnapshot>('schedule_overtime_today', { templateId });
    }
    const tpl = mockTemplates.find((t) => t.id === templateId);
    mockActiveOtName = tpl ? `已预约 ${tpl.name} ${tpl.startHhmm}-${tpl.endHhmm}` : '已预约加班';
    return buildMockSnapshot();
  },

  async getSalaryProfiles(): Promise<SalaryProfile[]> {
    if (isTauriRuntime()) {
      return invokeCmd<SalaryProfile[]>('get_salary_profiles');
    }
    return [...mockProfiles];
  },

  async saveSalaryProfile(profile: SalaryProfile): Promise<SalaryProfile> {
    if (isTauriRuntime()) {
      return invokeCmd<SalaryProfile>('save_salary_profile', { profile });
    }
    const idx = mockProfiles.findIndex((p) => p.id === profile.id);
    if (idx >= 0) {
      mockProfiles[idx] = profile;
      return profile;
    }
    const created = { ...profile, id: Date.now() };
    mockProfiles = [created, ...mockProfiles];
    return created;
  },

  async getOvertimeTemplates(): Promise<OvertimeTemplate[]> {
    if (isTauriRuntime()) {
      return invokeCmd<OvertimeTemplate[]>('get_overtime_templates');
    }
    return [...mockTemplates];
  },

  async saveOvertimeTemplate(template: OvertimeTemplate): Promise<OvertimeTemplate> {
    if (isTauriRuntime()) {
      return invokeCmd<OvertimeTemplate>('save_overtime_template', { template });
    }
    const idx = mockTemplates.findIndex((t) => t.id === template.id);
    if (idx >= 0) {
      mockTemplates[idx] = template;
      return template;
    }
    const created = { ...template, id: Date.now() };
    mockTemplates.push(created);
    return created;
  },

  async getPayPeriods(): Promise<PayPeriodSummary[]> {
    if (isTauriRuntime()) {
      return invokeCmd<PayPeriodSummary[]>('get_pay_periods');
    }
    return [...mockPeriods];
  },

  async settlePayPeriod(
    periodKey: string,
    settledCents: number,
    syncAsNewBaseline = false,
  ): Promise<PayPeriodSummary[]> {
    if (isTauriRuntime()) {
      return invokeCmd<PayPeriodSummary[]>('settle_pay_period', {
        periodKey,
        settledCents,
        syncAsNewBaseline,
      });
    }
    mockPeriods = mockPeriods.map((p) =>
      p.periodKey === periodKey
        ? {
            ...p,
            status: 'settled',
            settledCents,
            settledAt: new Date().toISOString(),
          }
        : p,
    );
    if (syncAsNewBaseline && settledCents > 0 && mockProfiles[0]) {
      mockProfiles = [
        {
          ...mockProfiles[0],
          id: Date.now(),
          monthlyBaseCents: settledCents,
          effectiveFrom: new Date().toISOString().slice(0, 10),
        },
        ...mockProfiles,
      ];
    }
    return [...mockPeriods];
  },

  async getLedgerEntries(periodKey?: string): Promise<LedgerEntry[]> {
    if (isTauriRuntime()) {
      return invokeCmd<LedgerEntry[]>('get_ledger_entries', { periodKey: periodKey ?? null });
    }
    return periodKey ? mockLedger.filter((e) => e.periodKey === periodKey) : [...mockLedger];
  },

  async addLedgerEntry(entry: Omit<LedgerEntry, 'id'>): Promise<LedgerEntry> {
    if (isTauriRuntime()) {
      return invokeCmd<LedgerEntry>('add_ledger_entry', { entry: { ...entry, id: 0 } });
    }
    const created: LedgerEntry = { ...entry, id: Date.now() };
    mockLedger = [created, ...mockLedger];
    return created;
  },

  async deleteLedgerEntry(id: number): Promise<void> {
    if (isTauriRuntime()) {
      await invokeCmd<void>('delete_ledger_entry', { id });
      return;
    }
    mockLedger = mockLedger.filter((e) => e.id !== id);
  },

  async getMonthCalendar(year: number, month: number): Promise<CalendarDayInfo[]> {
    if (isTauriRuntime()) {
      return invokeCmd<CalendarDayInfo[]>('get_month_calendar', { year, month });
    }
    const daysCount = new Date(year, month, 0).getDate();
    const out: CalendarDayInfo[] = [];
    for (let d = 1; d <= daysCount; d++) {
      const ds = `${year}-${String(month).padStart(2, '0')}-${String(d).padStart(2, '0')}`;
      const wd = new Date(year, month - 1, d).getDay();
      const dayType: DayType = wd === 0 || wd === 6 ? 'weekend' : 'workday';
      const ots = mockLedger.filter((e) => e.entryDate === ds && e.category === 'overtime');
      out.push({
        dateStr: ds,
        dayType,
        note: null,
        isOverride: false,
        overtimeCents: ots.reduce((s, e) => s + e.amountCents, 0),
        overtimeLabels: ots.map((e) => e.title),
      });
    }
    return out;
  },

  async setCalendarOverride(
    dateStr: string,
    dayType: DayType,
    note?: string,
  ): Promise<void> {
    if (isTauriRuntime()) {
      await invokeCmd<void>('set_calendar_override', {
        dateStr,
        dayType,
        note: note ?? null,
      });
    }
  },

  async quickLogOvertimeForDate(dateStr: string, templateId: number): Promise<LedgerEntry> {
    if (isTauriRuntime()) {
      return invokeCmd<LedgerEntry>('quick_log_overtime_for_date', { dateStr, templateId });
    }
    const tpl = mockTemplates.find((t) => t.id === templateId) ?? mockTemplates[0];
    const created: LedgerEntry = {
      id: Date.now(),
      periodKey: dateStr.slice(0, 7),
      entryDate: dateStr,
      category: 'overtime',
      title: `${tpl?.name ?? '晚间加班'} (${tpl?.startHhmm ?? '19:00'}-${tpl?.endHhmm ?? '23:00'} · 4.0h)`,
      amountCents: 62000,
      includeInToday: false,
      settledSeparately: false,
      note: '模板补录 · 1.5x',
    };
    mockLedger = [created, ...mockLedger];
    return created;
  },

  async getStealthSettings(): Promise<StealthSettings> {
    if (isTauriRuntime()) {
      return invokeCmd<StealthSettings>('get_stealth_settings');
    }
    return { ...mockStealth };
  },

  async updateStealthSettings(settings: StealthSettings): Promise<StealthSettings> {
    if (isTauriRuntime()) {
      return invokeCmd<StealthSettings>('update_stealth_settings', { settings });
    }
    mockStealth = { ...settings };
    mockHideAmount = settings.hideAmount;
    mockDisplayMode = settings.displayMode;
    return { ...mockStealth };
  },

  async openDashboardWindow(tab?: string): Promise<void> {
    if (isTauriRuntime()) {
      await invokeCmd<void>('open_dashboard_window', { tab: tab ?? null });
      return;
    }
    window.open(`/index.html${tab ? `#${tab}` : ''}`, '_blank');
  },

  async hideWidgetToTray(): Promise<void> {
    if (isTauriRuntime()) {
      await invokeCmd<void>('hide_widget_to_tray');
    }
  },

  async setWidgetDisplayMode(mode: WidgetDisplayMode): Promise<TickerSnapshot> {
    if (isTauriRuntime()) {
      return invokeCmd<TickerSnapshot>('set_widget_display_mode', { mode });
    }
    mockDisplayMode = mode;
    mockStealth.displayMode = mode;
    return buildMockSnapshot();
  },

  async checkForUpdates(): Promise<UpdateCheckResult> {
    if (isTauriRuntime()) {
      return invokeCmd<UpdateCheckResult>('check_for_updates');
    }
    return {
      currentVersion: '0.1.1',
      latestVersion: '0.1.1',
      hasUpdate: false,
      releaseTitle: '薪流 TickFlow v0.1.1',
      releaseNotes: '当前为浏览器预览模式。',
      releaseUrl: 'https://github.com/bana3biscuit/TickFlow/releases/tag/v0.1.1',
      installerUrl: null,
    };
  },

  async openReleaseUrl(url: string): Promise<void> {
    if (isTauriRuntime()) {
      await invokeCmd<void>('open_release_url', { url });
      return;
    }
    window.open(url, '_blank', 'noopener,noreferrer');
  },

  async subscribeSnapshot(cb: (snapshot: TickerSnapshot) => void): Promise<() => void> {
    if (isTauriRuntime()) {
      const { listen } = await import('@tauri-apps/api/event');
      const unlisten = await listen<TickerSnapshot>('ticker:snapshot', (event) => {
        cb(event.payload);
      });
      return unlisten;
    }
    return () => {};
  },

  async getWebhookSettings(): Promise<WebhookSettings> {
    if (isTauriRuntime()) {
      return invokeCmd<WebhookSettings>('get_webhook_settings');
    }
    return {
      enabled: false,
      port: 17890,
      token: 'tickflow2026',
      bindLan: true,
      lastEventText: null,
      lastEventAt: null,
    };
  },

  async updateWebhookSettings(settings: WebhookSettings): Promise<WebhookSettings> {
    if (isTauriRuntime()) {
      return invokeCmd<WebhookSettings>('update_webhook_settings', { settings });
    }
    return settings;
  },

  async getLocalIpAddress(): Promise<string> {
    if (isTauriRuntime()) {
      return invokeCmd<string>('get_local_ip_address');
    }
    return '192.168.1.100';
  },

  async testWebhookAction(action: string): Promise<string> {
    if (isTauriRuntime()) {
      return invokeCmd<string>('test_webhook_action', { action });
    }
    return `浏览器预览：已模拟执行 ${action}`;
  },

  async getDailySummaries(dateStr: string): Promise<WorkSummaryRecord[]> {
    if (isTauriRuntime()) {
      return invokeCmd<WorkSummaryRecord[]>('get_daily_summaries', { dateStr });
    }
    return [];
  },

  async getMonthlySummary(year?: number, month?: number): Promise<MonthlyRichSummary> {
    if (isTauriRuntime()) {
      return invokeCmd<MonthlyRichSummary>('get_monthly_summary', {
        year: year ?? null,
        month: month ?? null,
      });
    }
    const now = new Date();
    const y = year ?? (now.getMonth() === 0 ? now.getFullYear() - 1 : now.getFullYear());
    const m = month ?? (now.getMonth() === 0 ? 12 : now.getMonth());
    return {
      periodKey: `${y}-${String(m).padStart(2, '0')}`,
      year: y,
      month: m,
      totalWorkDays: 22,
      totalWorkSecs: 22 * 8 * 3600,
      totalBaseEarnedCents: 1500000,
      totalOvertimeSessions: 3,
      totalOvertimeSecs: 9 * 3600,
      totalOvertimeEarnedCents: 112000,
      totalSlackSecs: 5400,
      totalSlackCents: 12800,
      ledgerBonusCents: 120000,
      ledgerDeductionCents: 0,
      grandTotalEarnedCents: 1732000,
      targetMonthlyCents: 1500000,
      completionPercent: 115.5,
      avgDailyEarnedCents: 78727,
      shareText: `【薪流 TickFlow · ${y}年${m}月战报】预览数据`,
    };
  },

  async showSummaryPopup(
    kind: 'daily' | 'overtime' | 'monthly',
    year?: number,
    month?: number,
  ): Promise<SummaryPopupPayload> {
    if (isTauriRuntime()) {
      return invokeCmd<SummaryPopupPayload>('show_summary_popup', {
        kind,
        year: year ?? null,
        month: month ?? null,
      });
    }
    return {
      kind,
      hideAmount: mockHideAmount,
      daily:
        kind === 'monthly'
          ? null
          : {
              id: 1,
              dateStr: new Date().toISOString().slice(0, 10),
              summaryType: kind,
              durationSecs: kind === 'overtime' ? 7200 : 28800,
              earnedCents: kind === 'overtime' ? 24500 : 68180,
              slackSecs: kind === 'overtime' ? 0 : 900,
              slackCents: kind === 'overtime' ? 0 : 2130,
              overtimeLabel: kind === 'overtime' ? '晚间加班 19:00-21:00' : null,
              rateMultiplier: kind === 'overtime' ? 1.5 : null,
              createdAt: new Date().toISOString(),
            },
      monthly: kind === 'monthly' ? await this.getMonthlySummary(year, month) : null,
    };
  },

  async getPendingSummary(): Promise<SummaryPopupPayload | null> {
    if (isTauriRuntime()) {
      return invokeCmd<SummaryPopupPayload | null>('get_pending_summary');
    }
    return null;
  },

  async closeSummaryWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invokeCmd<void>('close_summary_window');
    }
  },

  async backfillTodayStartTime(startHhmm: string): Promise<TickerSnapshot> {
    if (isTauriRuntime()) {
      return invokeCmd<TickerSnapshot>('backfill_today_start_time', { startHhmm });
    }
    return buildMockSnapshot();
  },

  async subscribeSummaryShow(cb: (payload: SummaryPopupPayload) => void): Promise<() => void> {
    if (isTauriRuntime()) {
      const { listen } = await import('@tauri-apps/api/event');
      return listen<SummaryPopupPayload>('summary:show', (event) => {
        cb(event.payload);
      });
    }
    return () => {};
  },

  async subscribeWebhookUpdated(cb: (settings: WebhookSettings) => void): Promise<() => void> {
    if (isTauriRuntime()) {
      const { listen } = await import('@tauri-apps/api/event');
      return listen<WebhookSettings>('webhook:updated', (event) => {
        cb(event.payload);
      });
    }
    return () => {};
  },
};

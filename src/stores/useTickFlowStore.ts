import { useEffect, useState } from 'react';
import { create } from 'zustand';
import { tickflowApi } from '@/services/tauri';
import type {
  CalendarDayInfo,
  DayType,
  LedgerEntry,
  OvertimeTemplate,
  PayPeriodSummary,
  SalaryProfile,
  StealthSettings,
  TickerSnapshot,
  WidgetDisplayMode,
  WorkState,
} from '@/types/tickflow';

interface TickFlowStore {
  snapshot: TickerSnapshot | null;
  stealth: StealthSettings | null;
  profiles: SalaryProfile[];
  templates: OvertimeTemplate[];
  periods: PayPeriodSummary[];
  ledger: LedgerEntry[];
  monthDays: CalendarDayInfo[];
  loading: boolean;

  bootstrapWidget: () => Promise<void>;
  bootstrapDashboard: () => Promise<void>;
  setSnapshot: (snap: TickerSnapshot) => void;
  switchState: (state: WorkState) => Promise<void>;
  startOvertimeTemplate: (templateId: number, snapToStart: boolean) => Promise<void>;
  scheduleOvertimeToday: (templateId: number) => Promise<void>;
  toggleHideAmount: () => Promise<void>;
  setDisplayMode: (mode: WidgetDisplayMode) => Promise<void>;
  saveProfile: (profile: SalaryProfile) => Promise<void>;
  saveTemplate: (template: OvertimeTemplate) => Promise<void>;
  settlePeriod: (
    periodKey: string,
    settledCents: number,
    syncAsNewBaseline?: boolean,
  ) => Promise<void>;
  addLedger: (entry: Omit<LedgerEntry, 'id'>) => Promise<void>;
  deleteLedger: (id: number) => Promise<void>;
  loadMonthCalendar: (year: number, month: number) => Promise<void>;
  setCalendarOverride: (
    dateStr: string,
    dayType: DayType,
    year: number,
    month: number,
    note?: string,
  ) => Promise<void>;
  quickLogOvertime: (
    dateStr: string,
    templateId: number,
    year: number,
    month: number,
  ) => Promise<void>;
  updateStealth: (settings: StealthSettings) => Promise<void>;
}

export const useTickFlowStore = create<TickFlowStore>((set, get) => ({
  snapshot: null,
  stealth: null,
  profiles: [],
  templates: [],
  periods: [],
  ledger: [],
  monthDays: [],
  loading: false,

  bootstrapWidget: async () => {
    set({ loading: true });
    try {
      const [snapshot, stealth, templates] = await Promise.all([
        tickflowApi.getTickerSnapshot(),
        tickflowApi.getStealthSettings(),
        tickflowApi.getOvertimeTemplates(),
      ]);
      set({ snapshot, stealth, templates, loading: false });
    } catch {
      set({ loading: false });
    }
  },

  bootstrapDashboard: async () => {
    set({ loading: true });
    try {
      const [snapshot, stealth, profiles, templates, periods, ledger] = await Promise.all([
        tickflowApi.getTickerSnapshot(),
        tickflowApi.getStealthSettings(),
        tickflowApi.getSalaryProfiles(),
        tickflowApi.getOvertimeTemplates(),
        tickflowApi.getPayPeriods(),
        tickflowApi.getLedgerEntries(),
      ]);
      set({ snapshot, stealth, profiles, templates, periods, ledger, loading: false });
    } catch {
      set({ loading: false });
    }
  },

  setSnapshot: (snap) => set({ snapshot: snap }),

  switchState: async (state) => {
    const snap = await tickflowApi.switchWorkState(state);
    set({ snapshot: snap });
  },

  startOvertimeTemplate: async (templateId, snapToStart) => {
    const snap = await tickflowApi.startOvertimeWithTemplate(templateId, snapToStart);
    set({ snapshot: snap });
  },

  scheduleOvertimeToday: async (templateId) => {
    const snap = await tickflowApi.scheduleOvertimeToday(templateId);
    set({ snapshot: snap });
  },

  toggleHideAmount: async () => {
    const { stealth, snapshot } = get();
    const nextHide = !(stealth?.hideAmount ?? snapshot?.hideAmount ?? false);
    const nextStealth: StealthSettings = {
      hideAmount: nextHide,
      displayMode: stealth?.displayMode ?? snapshot?.displayMode ?? 'card',
      fullscreenAutoHide: stealth?.fullscreenAutoHide ?? true,
      excludeFromCapture: stealth?.excludeFromCapture ?? true,
      bossKey: stealth?.bossKey ?? 'Alt+Shift+H',
      doubleTapToRestore: stealth?.doubleTapToRestore ?? true,
      trayAliasName: stealth?.trayAliasName ?? 'TickFlow',
      trayIconPreset: stealth?.trayIconPreset ?? 'default',
    };
    const updated = await tickflowApi.updateStealthSettings(nextStealth);
    set((s) => ({
      stealth: updated,
      snapshot: s.snapshot ? { ...s.snapshot, hideAmount: updated.hideAmount } : null,
    }));
  },

  setDisplayMode: async (mode) => {
    const snap = await tickflowApi.setWidgetDisplayMode(mode);
    set((s) => ({
      snapshot: snap,
      stealth: s.stealth ? { ...s.stealth, displayMode: mode } : s.stealth,
    }));
  },

  saveProfile: async (profile) => {
    await tickflowApi.saveSalaryProfile(profile);
    const [profiles, snapshot] = await Promise.all([
      tickflowApi.getSalaryProfiles(),
      tickflowApi.getTickerSnapshot(),
    ]);
    set({ profiles, snapshot });
  },

  saveTemplate: async (template) => {
    await tickflowApi.saveOvertimeTemplate(template);
    const [templates, snapshot] = await Promise.all([
      tickflowApi.getOvertimeTemplates(),
      tickflowApi.getTickerSnapshot(),
    ]);
    set({ templates, snapshot });
  },

  settlePeriod: async (periodKey, settledCents, syncAsNewBaseline = false) => {
    const periods = await tickflowApi.settlePayPeriod(
      periodKey,
      settledCents,
      syncAsNewBaseline,
    );
    const [profiles, snapshot] = await Promise.all([
      tickflowApi.getSalaryProfiles(),
      tickflowApi.getTickerSnapshot(),
    ]);
    set({ periods, profiles, snapshot });
  },

  addLedger: async (entry) => {
    await tickflowApi.addLedgerEntry(entry);
    const [ledger, snapshot] = await Promise.all([
      tickflowApi.getLedgerEntries(),
      tickflowApi.getTickerSnapshot(),
    ]);
    set({ ledger, snapshot });
  },

  deleteLedger: async (id) => {
    await tickflowApi.deleteLedgerEntry(id);
    const [ledger, snapshot] = await Promise.all([
      tickflowApi.getLedgerEntries(),
      tickflowApi.getTickerSnapshot(),
    ]);
    set({ ledger, snapshot });
  },

  loadMonthCalendar: async (year, month) => {
    const monthDays = await tickflowApi.getMonthCalendar(year, month);
    set({ monthDays });
  },

  setCalendarOverride: async (dateStr, dayType, year, month, note) => {
    await tickflowApi.setCalendarOverride(dateStr, dayType, note);
    const [monthDays, snapshot] = await Promise.all([
      tickflowApi.getMonthCalendar(year, month),
      tickflowApi.getTickerSnapshot(),
    ]);
    set({ monthDays, snapshot });
  },

  quickLogOvertime: async (dateStr, templateId, year, month) => {
    await tickflowApi.quickLogOvertimeForDate(dateStr, templateId);
    const [monthDays, ledger, snapshot] = await Promise.all([
      tickflowApi.getMonthCalendar(year, month),
      tickflowApi.getLedgerEntries(),
      tickflowApi.getTickerSnapshot(),
    ]);
    set({ monthDays, ledger, snapshot });
  },

  updateStealth: async (settings) => {
    const updated = await tickflowApi.updateStealthSettings(settings);
    const snapshot = await tickflowApi.getTickerSnapshot();
    set({ stealth: updated, snapshot });
  },
}));

/**
 * Drift-free live interpolation hook: computes live cents purely from
 * backend snapshot timestamp + earning rate rather than incremental addition.
 */
export function useInterpolatedTicker(snapshot: TickerSnapshot | null) {
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    if (!snapshot || snapshot.rateCentsPerSec <= 0) return;
    const timer = window.setInterval(() => {
      setNowMs(Date.now());
    }, 100);
    return () => window.clearInterval(timer);
  }, [snapshot]);

  if (!snapshot) {
    return {
      todayCents: 0,
      periodCents: 0,
      pendingCents: 0,
      slackCents: 0,
    };
  }

  const elapsedSec = Math.max(0, (nowMs - snapshot.timestampMs) / 1000);
  const deltaCents = snapshot.rateCentsPerSec > 0 ? elapsedSec * snapshot.rateCentsPerSec : 0;

  return {
    todayCents: snapshot.todayEarnedFloatCents + deltaCents,
    periodCents: snapshot.periodEarnedCents + deltaCents,
    pendingCents: snapshot.pendingReceivableCents + deltaCents,
    slackCents:
      snapshot.state === 'slacking'
        ? snapshot.todaySlackCents + deltaCents
        : snapshot.todaySlackCents,
  };
}

export function formatYuan(cents: number): string {
  return `¥${(cents / 100).toFixed(2)}`;
}

export function formatCompactYuan(cents: number): string {
  const yuan = cents / 100;
  if (Math.abs(yuan) >= 10000) {
    return `¥${(yuan / 10000).toFixed(1)}万`;
  }
  return `¥${Math.round(yuan).toLocaleString('zh-CN')}`;
}

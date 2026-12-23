import { useEffect, useMemo, useState } from 'react';
import {
  Award,
  CalendarDays,
  Check,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Clock,
  Coffee,
  Copy,
  Download,
  ExternalLink,
  LayoutDashboard,
  Link2,
  Moon,
  Plus,
  RefreshCw,
  Shield,
  Sliders,
  Sun,
  Trash2,
  Wallet,
} from 'lucide-react';
import { isTauriRuntime, tickflowApi } from '@/services/tauri';
import type { Update } from '@tauri-apps/plugin-updater';
import {
  formatYuan,
  useInterpolatedTicker,
  useTickFlowStore,
} from '@/stores/useTickFlowStore';
import type {
  DailyBaseMode,
  DayType,
  LedgerEntry,
  ScheduleSlot,
  UpdateCheckResult,
  WebhookSettings,
  WidgetDisplayMode,
  WorkSummaryRecord,
} from '@/types/tickflow';

type TabKey = 'overview' | 'calendar' | 'ledger' | 'salary' | 'wecom' | 'stealth';

const NAV_ITEMS: { key: TabKey; label: string; icon: typeof LayoutDashboard }[] = [
  { key: 'overview', label: '概览与今日', icon: LayoutDashboard },
  { key: 'calendar', label: '考勤日历', icon: CalendarDays },
  { key: 'ledger', label: '账本与核销', icon: Wallet },
  { key: 'salary', label: '薪酬与排班', icon: Sliders },
  { key: 'wecom', label: '企微打卡联动', icon: Link2 },
  { key: 'stealth', label: '低调与隐私', icon: Shield },
];

function parseHhmmMins(hhmm: string): number | null {
  const m = /^(\d{2}):(\d{2})$/.exec(hhmm.trim());
  if (!m) return null;
  return Number(m[1]) * 60 + Number(m[2]);
}

function formatDurationShort(totalSecs: number): string {
  const s = Math.max(0, Math.round(totalSecs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (h > 0 && m > 0) return `${h}小时${m}分`;
  if (h > 0) return `${h}小时`;
  if (m > 0) return `${m}分钟`;
  return `${s}秒`;
}

const CATEGORY_LABELS: Record<LedgerEntry['category'], string> = {
  bonus: '奖金',
  performance: '绩效',
  commission: '提成',
  travel_allowance: '出差补贴',
  overtime: '加班',
  deduction: '扣款',
  other: '其他',
};

const DAY_TYPE_OPTIONS: { value: DayType; label: string }[] = [
  { value: 'workday', label: '正常工作日' },
  { value: 'weekend', label: '休息日' },
  { value: 'holiday_3x', label: '法定 3 倍假日' },
  { value: 'makeup_workday', label: '调休补班' },
  { value: 'company_paid_off', label: '公司带薪假' },
];

function initialTabFromHash(): TabKey {
  const hash = window.location.hash.replace('#', '');
  if (NAV_ITEMS.some((n) => n.key === hash)) {
    return hash as TabKey;
  }
  return 'overview';
}

function dayTypeBadge(dayType: DayType): { text: string; cls: string } | null {
  switch (dayType) {
    case 'holiday_3x':
      return { text: '3x', cls: 'bg-rose-500/25 text-rose-200 border-rose-400/30' };
    case 'makeup_workday':
      return { text: '补', cls: 'bg-amber-500/20 text-amber-200 border-amber-400/30' };
    case 'company_paid_off':
      return { text: '假', cls: 'bg-emerald-500/20 text-emerald-200 border-emerald-400/30' };
    case 'weekend':
      return { text: '休', cls: 'bg-zinc-700/60 text-zinc-300 border-zinc-500/30' };
    case 'workday':
      return null;
  }
}

export function DashboardApp() {
  const {
    snapshot,
    stealth,
    profiles,
    templates,
    periods,
    ledger,
    monthDays,
    bootstrapDashboard,
    setSnapshot,
    saveProfile,
    saveTemplate,
    scheduleOvertimeToday,
    settlePeriod,
    addLedger,
    deleteLedger,
    loadMonthCalendar,
    setCalendarOverride,
    quickLogOvertime,
    updateStealth,
  } = useTickFlowStore();

  const [tab, setTab] = useState<TabKey>(initialTabFromHash);
  const live = useInterpolatedTicker(snapshot);

  // Calendar view state
  const nowDate = useMemo(() => new Date(), []);
  const [calYear, setCalYear] = useState(nowDate.getFullYear());
  const [calMonth, setCalMonth] = useState(nowDate.getMonth() + 1);
  const [selectedDateStr, setSelectedDateStr] = useState(
    () => nowDate.toISOString().slice(0, 10),
  );

  // Salary form state
  const activeProfile = profiles[0] ?? null;
  const [monthlyYuan, setMonthlyYuan] = useState('15000');
  const [paydayDay, setPaydayDay] = useState('15');
  const [dailyBaseMode, setDailyBaseMode] = useState<DailyBaseMode>('actual_workdays');
  const [otLeaveBaseMode, setOtLeaveBaseMode] = useState<DailyBaseMode>('fixed_2175');
  const [workStart, setWorkStart] = useState('09:00');
  const [workEnd, setWorkEnd] = useState('18:00');
  const [hasLunch, setHasLunch] = useState(true);
  const [lunchStart, setLunchStart] = useState('12:00');
  const [lunchEnd, setLunchEnd] = useState('13:30');
  const [savedTip, setSavedTip] = useState<string | null>(null);

  // Selected day saved summaries
  const [selectedDaySummaries, setSelectedDaySummaries] = useState<WorkSummaryRecord[]>([]);

  // Backfill custom start time today (e.g. client site visit at 08:00)
  const [customStartTime, setCustomStartTime] = useState('08:00');

  // WeCom local webhook settings
  const [webhook, setWebhook] = useState<WebhookSettings>({
    enabled: false,
    port: 17890,
    token: 'tickflow2026',
    bindLan: true,
    lastEventText: null,
    lastEventAt: null,
  });
  const [localIp, setLocalIp] = useState('127.0.0.1');
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  // Overtime template quick editor
  const [otName, setOtName] = useState('晚间加班');
  const [otStart, setOtStart] = useState('19:00');
  const [otEnd, setOtEnd] = useState('23:00');

  // Ledger quick add
  const [entryTitle, setEntryTitle] = useState('');
  const [entryYuan, setEntryYuan] = useState('');
  const [entryCategory, setEntryCategory] = useState<LedgerEntry['category']>('bonus');

  // Manual settlement input map + sync baseline toggle (default ON)
  const [settleInputs, setSettleInputs] = useState<Record<string, string>>({});
  const [syncBaselineMap, setSyncBaselineMap] = useState<Record<string, boolean>>({});

  // Manual update check & in-app silent updater state (strictly user-triggered)
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(null);
  const [nativeUpdate, setNativeUpdate] = useState<Update | null>(null);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<number | null>(null);
  const [updateStage, setUpdateStage] = useState<string | null>(null);
  const [updateError, setUpdateError] = useState<string | null>(null);

  const handleCheckUpdate = async () => {
    setCheckingUpdate(true);
    setUpdateError(null);
    setNativeUpdate(null);
    setUpdateProgress(null);
    setUpdateStage(null);
    try {
      if (isTauriRuntime()) {
        try {
          const { check } = await import('@tauri-apps/plugin-updater');
          const upd = await check();
          if (upd) {
            setNativeUpdate(upd);
            setUpdateResult({
              currentVersion: upd.currentVersion,
              latestVersion: upd.version,
              hasUpdate: true,
              releaseTitle: `薪流 TickFlow v${upd.version}`,
              releaseNotes: upd.body ?? '',
              releaseUrl: `https://github.com/bana3biscuit/TickFlow/releases/tag/v${upd.version}`,
              installerUrl: null,
            });
            return;
          }
          setUpdateResult({
            currentVersion: '0.2.1',
            latestVersion: '0.2.1',
            hasUpdate: false,
            releaseTitle: '薪流 TickFlow v0.2.1',
            releaseNotes: '',
            releaseUrl: 'https://github.com/bana3biscuit/TickFlow/releases',
            installerUrl: null,
          });
          return;
        } catch {
          // Fallback to GitHub Releases API check if latest.json is unavailable
        }
      }
      const res = await tickflowApi.checkForUpdates();
      setUpdateResult(res);
    } catch (err) {
      setUpdateError(err instanceof Error ? err.message : String(err));
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleInstallNativeUpdate = async () => {
    if (!nativeUpdate || installingUpdate) return;
    setInstallingUpdate(true);
    setUpdateError(null);
    setUpdateProgress(0);
    setUpdateStage('正在下载更新包…');
    try {
      let downloaded = 0;
      let total = 0;
      await nativeUpdate.downloadAndInstall((event) => {
        if (event.event === 'Started') {
          total = event.data.contentLength ?? 0;
          setUpdateStage('正在下载更新包…');
        } else if (event.event === 'Progress') {
          downloaded += event.data.chunkLength;
          if (total > 0) {
            setUpdateProgress(Math.min(100, Math.round((downloaded / total) * 100)));
          }
        } else if (event.event === 'Finished') {
          setUpdateProgress(100);
          setUpdateStage('下载完成，正在安装并重启…');
        }
      });
      const { relaunch } = await import('@tauri-apps/plugin-process');
      await relaunch();
    } catch (err) {
      setUpdateError(`应用内更新失败：${err instanceof Error ? err.message : String(err)}`);
      setInstallingUpdate(false);
      setUpdateStage(null);
    }
  };

  useEffect(() => {
    void bootstrapDashboard();
    void tickflowApi.getWebhookSettings().then(setWebhook).catch(() => {});
    void tickflowApi.getLocalIpAddress().then(setLocalIp).catch(() => {});

    let unlistenSnap: (() => void) | undefined;
    let unlistenWh: (() => void) | undefined;
    void tickflowApi.subscribeSnapshot((next) => setSnapshot(next)).then((fn) => {
      unlistenSnap = fn;
    });
    void tickflowApi.subscribeWebhookUpdated((next) => setWebhook(next)).then((fn) => {
      unlistenWh = fn;
    });

    const onFocusOrVisible = () => {
      if (document.visibilityState === 'visible') {
        void tickflowApi.getTickerSnapshot().then((snap) => setSnapshot(snap)).catch(() => {});
      }
    };
    window.addEventListener('focus', onFocusOrVisible);
    document.addEventListener('visibilitychange', onFocusOrVisible);

    return () => {
      unlistenSnap?.();
      unlistenWh?.();
      window.removeEventListener('focus', onFocusOrVisible);
      document.removeEventListener('visibilitychange', onFocusOrVisible);
    };
  }, [bootstrapDashboard, setSnapshot]);

  useEffect(() => {
    if (tab === 'calendar') {
      void loadMonthCalendar(calYear, calMonth);
    }
  }, [tab, calYear, calMonth, loadMonthCalendar]);

  useEffect(() => {
    if (tab === 'calendar' && selectedDateStr) {
      void tickflowApi
        .getDailySummaries(selectedDateStr)
        .then(setSelectedDaySummaries)
        .catch(() => setSelectedDaySummaries([]));
    }
  }, [tab, selectedDateStr]);

  useEffect(() => {
    if (activeProfile) {
      setMonthlyYuan(String((activeProfile.monthlyBaseCents / 100).toFixed(2).replace(/\.00$/, '')));
      setPaydayDay(String(activeProfile.paydayDay));
      setDailyBaseMode(activeProfile.dailyBaseMode);
      setOtLeaveBaseMode(activeProfile.otLeaveBaseMode);

      const workSlots = activeProfile.schedule.filter((s) => s.type === 'work');
      const lunchSlot = activeProfile.schedule.find((s) => s.type === 'lunch');
      if (workSlots.length >= 2) {
        setWorkStart(workSlots[0].start);
        setWorkEnd(workSlots[workSlots.length - 1].end);
        setHasLunch(true);
        setLunchStart(lunchSlot?.start ?? workSlots[0].end);
        setLunchEnd(lunchSlot?.end ?? workSlots[1].start);
      } else if (workSlots.length === 1) {
        setWorkStart(workSlots[0].start);
        setWorkEnd(workSlots[0].end);
        setHasLunch(false);
      }
    }
  }, [activeProfile]);

  const computedWorkMins = useMemo(() => {
    const ws = parseHhmmMins(workStart);
    const we = parseHhmmMins(workEnd);
    if (ws === null || we === null || we <= ws) return 480;
    let total = we - ws;
    if (hasLunch) {
      const ls = parseHhmmMins(lunchStart);
      const le = parseHhmmMins(lunchEnd);
      if (ls !== null && le !== null && le > ls && ls >= ws && le <= we) {
        total -= le - ls;
      }
    }
    return Math.max(60, total);
  }, [workStart, workEnd, hasLunch, lunchStart, lunchEnd]);

  const buildScheduleSlots = (): ScheduleSlot[] => {
    const ws = parseHhmmMins(workStart);
    const we = parseHhmmMins(workEnd);
    const ls = parseHhmmMins(lunchStart);
    const le = parseHhmmMins(lunchEnd);
    if (
      hasLunch &&
      ws !== null &&
      we !== null &&
      ls !== null &&
      le !== null &&
      ls > ws &&
      le > ls &&
      we > le
    ) {
      return [
        { start: workStart, end: lunchStart, type: 'work' },
        { start: lunchStart, end: lunchEnd, type: 'lunch' },
        { start: lunchEnd, end: workEnd, type: 'work' },
      ];
    }
    return [{ start: workStart, end: workEnd, type: 'work' }];
  };

  const flashTip = (msg: string) => {
    setSavedTip(msg);
    window.setTimeout(() => setSavedTip(null), 2600);
  };

  // Settled history stats (last actual & recent 3-period average)
  const settledStats = useMemo(() => {
    const settled = periods
      .filter((p) => p.status === 'settled' && p.settledCents !== null && p.settledCents > 0)
      .sort((a, b) => b.periodKey.localeCompare(a.periodKey));
    const latestCents = settled[0]?.settledCents ?? null;
    const recent3 = settled.slice(0, 3);
    const avg3Cents =
      recent3.length >= 2
        ? Math.round(
            recent3.reduce((sum, p) => sum + (p.settledCents ?? 0), 0) / recent3.length,
          )
        : null;
    return { latestCents, avg3Cents, count: settled.length };
  }, [periods]);

  // Calendar grid leading blanks (Monday = 0 .. Sunday = 6)
  const leadingBlanks = useMemo(() => {
    const jsDay = new Date(calYear, calMonth - 1, 1).getDay();
    return jsDay === 0 ? 6 : jsDay - 1;
  }, [calYear, calMonth]);

  const selectedDayInfo = useMemo(
    () => monthDays.find((d) => d.dateStr === selectedDateStr) ?? monthDays[0] ?? null,
    [monthDays, selectedDateStr],
  );

  const shiftMonth = (delta: number) => {
    let m = calMonth + delta;
    let y = calYear;
    if (m < 1) {
      m = 12;
      y -= 1;
    } else if (m > 12) {
      m = 1;
      y += 1;
    }
    setCalYear(y);
    setCalMonth(m);
  };

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-zinc-950 text-zinc-100">
      {/* Sidebar */}
      <aside className="flex w-56 shrink-0 flex-col justify-between border-r border-white/8 bg-zinc-900/50 p-4">
        <div>
          <div className="mb-6 flex items-center gap-2.5 px-2">
            <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-emerald-500/20 text-emerald-300 ring-1 ring-emerald-400/30">
              <Clock className="h-4 w-4" />
            </div>
            <div>
              <div className="text-sm font-semibold tracking-tight">薪流 TickFlow</div>
              <div className="text-[11px] text-zinc-500">纯离线 · 本地隐私</div>
            </div>
          </div>

          <nav className="space-y-1">
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon;
              const active = tab === item.key;
              return (
                <button
                  key={item.key}
                  type="button"
                  onClick={() => setTab(item.key)}
                  className={`flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-sm transition ${
                    active
                      ? 'bg-emerald-500/15 font-medium text-emerald-200 ring-1 ring-emerald-400/25'
                      : 'text-zinc-400 hover:bg-white/5 hover:text-zinc-100'
                  }`}
                >
                  <Icon className="h-4 w-4" />
                  <span>{item.label}</span>
                  {item.key === 'ledger' && snapshot?.hasPendingPaydayVerification && (
                    <span className="ml-auto h-2 w-2 rounded-full bg-emerald-400" />
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        <div className="rounded-xl border border-white/8 bg-black/25 p-3">
          <div className="text-[11px] text-zinc-400">今日已赚</div>
          <div className="tabular-money mt-0.5 text-lg font-bold text-white">
            {snapshot?.hideAmount ? '¥ ••••' : formatYuan(live.todayCents)}
          </div>
          <div className="mt-1 flex items-center gap-1.5 text-[11px] text-emerald-300">
            <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
            <span>{snapshot?.stateLabel ?? '加载中'}</span>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex-1 overflow-y-auto p-6">
        {savedTip && (
          <div className="mb-4 inline-flex items-center gap-2 rounded-xl border border-emerald-400/30 bg-emerald-500/15 px-3 py-1.5 text-xs text-emerald-200">
            <CheckCircle2 className="h-3.5 w-3.5" />
            <span>{savedTip}</span>
          </div>
        )}

        {tab === 'overview' && (
          <div className="space-y-6">
            <div>
              <h1 className="text-xl font-semibold">概览与今日进度</h1>
              <p className="mt-1 text-xs text-zinc-400">
                日常按“参考月到手（如上次实发）”实时跳动，发薪日手动填入实发校准并可一键同步为下期基准。
              </p>
            </div>

            <div className="grid grid-cols-4 gap-4">
              <div className="rounded-2xl border border-white/8 bg-zinc-900/60 p-4">
                <div className="text-xs text-zinc-400">今日已赚</div>
                <div className="tabular-money mt-2 text-2xl font-bold text-white">
                  {formatYuan(live.todayCents)}
                </div>
                <div className="mt-1 text-xs text-emerald-300">
                  {snapshot && snapshot.rateCentsPerSec > 0
                    ? `每秒 +${snapshot.rateCentsPerSec.toFixed(2)} 分`
                    : '当前暂停计费'}
                </div>
              </div>
              <div className="rounded-2xl border border-white/8 bg-zinc-900/60 p-4">
                <div className="text-xs text-zinc-400">本期预估累计</div>
                <div className="tabular-money mt-2 text-2xl font-bold text-white">
                  {formatYuan(live.periodCents)}
                </div>
                <div className="mt-1 text-xs text-zinc-400">含底薪、加班与本期账本</div>
              </div>
              <div className="rounded-2xl border border-white/8 bg-zinc-900/60 p-4">
                <div className="text-xs text-zinc-400">待收总额</div>
                <div className="tabular-money mt-2 text-2xl font-bold text-emerald-300">
                  {formatYuan(live.pendingCents)}
                </div>
                <div className="mt-1 text-xs text-zinc-400">
                  {snapshot?.hasPendingPaydayVerification
                    ? '有往期工资待手动核销'
                    : `距发薪日还有 ${snapshot?.daysUntilPayday ?? '--'} 天`}
                </div>
              </div>
              <div className="rounded-2xl border border-white/8 bg-zinc-900/60 p-4">
                <div className="flex items-center gap-1.5 text-xs text-zinc-400">
                  <Coffee className="h-3.5 w-3.5 text-sky-400" />
                  <span>今日带薪摸鱼</span>
                </div>
                <div className="tabular-money mt-2 text-2xl font-bold text-sky-300">
                  {formatYuan(live.slackCents)}
                </div>
                <div className="mt-1 text-xs text-zinc-400">
                  累计 {Math.floor((snapshot?.todaySlackSecs ?? 0) / 60)} 分钟
                </div>
              </div>
            </div>

            {/* Daily & Monthly 15th Summary Quick Triggers */}
            <div className="rounded-2xl border border-white/8 bg-zinc-900/60 p-5">
              <div className="flex flex-wrap items-center justify-between gap-4">
                <div>
                  <h2 className="flex items-center gap-2 text-sm font-medium text-emerald-200">
                    <Award className="h-4 w-4" />
                    下班总结、加班战果与 15 号月度战报
                  </h2>
                  <p className="mt-1 text-xs text-zinc-400">
                    正常下班自动弹出精简核心总结，加班结束单独弹出加班总结；每月 15 号自动汇总上月丰富月度战报。
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={() => void tickflowApi.showSummaryPopup('daily')}
                    className="inline-flex items-center gap-1.5 rounded-xl border border-emerald-400/25 bg-emerald-500/15 px-3 py-2 text-xs font-medium text-emerald-200 transition hover:bg-emerald-500/25"
                  >
                    <Sun className="h-3.5 w-3.5" />
                    <span>查看今日下班总结</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => void tickflowApi.showSummaryPopup('overtime')}
                    className="inline-flex items-center gap-1.5 rounded-xl border border-amber-400/25 bg-amber-500/15 px-3 py-2 text-xs font-medium text-amber-200 transition hover:bg-amber-500/25"
                  >
                    <Moon className="h-3.5 w-3.5" />
                    <span>查看今日加班总结</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => void tickflowApi.showSummaryPopup('monthly')}
                    className="inline-flex items-center gap-1.5 rounded-xl border border-sky-400/25 bg-sky-500/15 px-3 py-2 text-xs font-medium text-sky-200 transition hover:bg-sky-500/25"
                  >
                    <Award className="h-3.5 w-3.5" />
                    <span>上月丰富月报（15号）</span>
                  </button>
                </div>
              </div>
            </div>

            {/* Backfill Today's Actual Start Time (Client Visit / Early Start) */}
            <div className="rounded-2xl border border-white/8 bg-zinc-900/60 p-5">
              <div className="flex flex-wrap items-center justify-between gap-4">
                <div>
                  <h2 className="flex items-center gap-2 text-sm font-medium text-sky-200">
                    <Clock className="h-4 w-4" />
                    外勤 / 补记今日实际到岗时间
                  </h2>
                  <p className="mt-1 text-xs text-zinc-400">
                    比如早上 08:00 先去客户现场、中午才回公司开电脑：填好实际开始时间，一键补齐工时与已赚金额（自动扣除午休，且不锁死后续自动午休/下班）。
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={() => setCustomStartTime('08:00')}
                    className={`rounded-lg border px-2.5 py-1.5 text-xs transition ${
                      customStartTime === '08:00'
                        ? 'border-sky-400/40 bg-sky-500/20 text-sky-200'
                        : 'border-white/10 bg-white/5 text-zinc-300 hover:bg-white/10'
                    }`}
                  >
                    08:00
                  </button>
                  <button
                    type="button"
                    onClick={() => setCustomStartTime('08:30')}
                    className={`rounded-lg border px-2.5 py-1.5 text-xs transition ${
                      customStartTime === '08:30'
                        ? 'border-sky-400/40 bg-sky-500/20 text-sky-200'
                        : 'border-white/10 bg-white/5 text-zinc-300 hover:bg-white/10'
                    }`}
                  >
                    08:30
                  </button>
                  <input
                    type="time"
                    value={customStartTime}
                    onChange={(e) => setCustomStartTime(e.target.value)}
                    className="tabular-money rounded-xl border border-white/12 bg-zinc-950 px-3 py-1.5 text-xs text-white"
                  />
                  <button
                    type="button"
                    onClick={() => {
                      void tickflowApi
                        .backfillTodayStartTime(customStartTime)
                        .then((snap) => {
                          setSnapshot(snap);
                          flashTip(`已按今日 ${customStartTime} 起算补齐工时，后续仍按排班自动午休/下班`);
                        })
                        .catch((err) => flashTip(`补记失败：${String(err)}`));
                    }}
                    className="rounded-xl bg-sky-500/25 px-3.5 py-1.5 text-xs font-medium text-sky-200 ring-1 ring-sky-400/30 transition hover:bg-sky-500/35"
                  >
                    一键按此时起算
                  </button>
                </div>
              </div>
            </div>

            {templates.length > 0 && (
              <div className="rounded-2xl border border-white/8 bg-zinc-900/60 p-5">
                <div className="flex items-center justify-between gap-4">
                  <div>
                    <h2 className="flex items-center gap-2 text-sm font-medium text-amber-200">
                      <Moon className="h-4 w-4" />
                      偶发加班快捷预约
                    </h2>
                    <p className="mt-1 text-xs text-zinc-400">
                      如果今晚需要加班，点一下即可预约：下班先自动休息，到点自动开跳并在结束时间封顶。
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => {
                      void scheduleOvertimeToday(templates[0].id);
                      flashTip(
                        `已预约今晚「${templates[0].name}」${templates[0].startHhmm}-${templates[0].endHhmm}`,
                      );
                    }}
                    className="shrink-0 rounded-xl bg-amber-500/20 px-4 py-2 text-xs font-medium text-amber-200 ring-1 ring-amber-400/30 transition hover:bg-amber-500/30"
                  >
                    今晚套用：{templates[0].name} ({templates[0].startHhmm}–{templates[0].endHhmm})
                  </button>
                </div>
              </div>
            )}
          </div>
        )}

        {tab === 'calendar' && (
          <div className="space-y-4">
            <div className="flex items-center justify-between">
              <div>
                <h1 className="text-xl font-semibold">考勤日历与加班补录</h1>
                <p className="mt-1 text-xs text-zinc-400">
                  点击任意一天，可 1 秒补录常用加班模板（如 19:00–23:00）或覆写当日节假日/补班状态。
                </p>
              </div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => shiftMonth(-1)}
                  className="rounded-lg border border-white/10 bg-zinc-900 p-1.5 text-zinc-300 hover:bg-white/10"
                >
                  <ChevronLeft className="h-4 w-4" />
                </button>
                <span className="tabular-money min-w-[96px] text-center text-sm font-medium">
                  {calYear} 年 {calMonth} 月
                </span>
                <button
                  type="button"
                  onClick={() => shiftMonth(1)}
                  className="rounded-lg border border-white/10 bg-zinc-900 p-1.5 text-zinc-300 hover:bg-white/10"
                >
                  <ChevronRight className="h-4 w-4" />
                </button>
                <button
                  type="button"
                  onClick={() => {
                    const today = new Date();
                    setCalYear(today.getFullYear());
                    setCalMonth(today.getMonth() + 1);
                    setSelectedDateStr(today.toISOString().slice(0, 10));
                  }}
                  className="rounded-lg border border-white/10 bg-white/5 px-2.5 py-1.5 text-xs text-zinc-300 hover:bg-white/10"
                >
                  本月
                </button>
              </div>
            </div>

            <div className="grid grid-cols-12 gap-4">
              {/* Calendar Grid */}
              <div className="col-span-8 rounded-2xl border border-white/8 bg-zinc-900/60 p-4">
                <div className="mb-2 grid grid-cols-7 text-center text-[11px] text-zinc-500">
                  {['一', '二', '三', '四', '五', '六', '日'].map((w) => (
                    <div key={w} className="py-1">
                      周{w}
                    </div>
                  ))}
                </div>
                <div className="grid grid-cols-7 gap-1.5">
                  {Array.from({ length: leadingBlanks }).map((_, i) => (
                    <div key={`blank-${i}`} className="h-16 rounded-xl bg-transparent" />
                  ))}
                  {monthDays.map((day) => {
                    const dayNum = Number(day.dateStr.slice(8, 10));
                    const isToday = day.dateStr === snapshot?.dateStr;
                    const isSelected = day.dateStr === selectedDateStr;
                    const badge = dayTypeBadge(day.dayType);
                    return (
                      <button
                        key={day.dateStr}
                        type="button"
                        onClick={() => setSelectedDateStr(day.dateStr)}
                        className={`flex h-16 flex-col justify-between rounded-xl border p-1.5 text-left transition ${
                          isSelected
                            ? 'border-emerald-400/60 bg-emerald-500/15'
                            : isToday
                              ? 'border-white/25 bg-white/8'
                              : 'border-white/6 bg-black/20 hover:border-white/15 hover:bg-white/5'
                        }`}
                      >
                        <div className="flex items-start justify-between">
                          <span
                            className={`tabular-money text-xs font-medium ${
                              isToday ? 'text-emerald-300' : 'text-zinc-200'
                            }`}
                          >
                            {dayNum}
                          </span>
                          {badge && (
                            <span
                              className={`rounded border px-1 text-[9px] leading-tight ${badge.cls}`}
                            >
                              {badge.text}
                            </span>
                          )}
                        </div>
                        <div className="space-y-0.5 overflow-hidden">
                          {day.overtimeCents > 0 && (
                            <div className="tabular-money truncate rounded bg-amber-500/20 px-1 text-[9px] text-amber-200">
                              +¥{Math.round(day.overtimeCents / 100)}
                            </div>
                          )}
                          {day.note && (
                            <div className="truncate text-[9px] text-zinc-400">{day.note}</div>
                          )}
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Selected Day Inspector */}
              <div className="col-span-4 space-y-4 rounded-2xl border border-white/8 bg-zinc-900/60 p-4">
                {selectedDayInfo ? (
                  <>
                    <div>
                      <div className="tabular-money text-base font-semibold text-white">
                        {selectedDayInfo.dateStr}
                      </div>
                      <div className="mt-0.5 text-xs text-zinc-400">
                        {DAY_TYPE_OPTIONS.find((o) => o.value === selectedDayInfo.dayType)?.label}
                        {selectedDayInfo.note ? ` · ${selectedDayInfo.note}` : ''}
                      </div>
                    </div>

                    <div className="space-y-2">
                      <div className="text-xs font-medium text-amber-200">1 秒补录加班模板</div>
                      {templates.map((tpl) => (
                        <button
                          key={tpl.id}
                          type="button"
                          onClick={() => {
                            void quickLogOvertime(
                              selectedDayInfo.dateStr,
                              tpl.id,
                              calYear,
                              calMonth,
                            );
                            flashTip(
                              `已为 ${selectedDayInfo.dateStr} 补录「${tpl.name}」并重算本期/待收`,
                            );
                          }}
                          className="flex w-full items-center justify-between rounded-xl border border-amber-400/25 bg-amber-500/15 px-3 py-2 text-xs text-amber-100 transition hover:bg-amber-500/25"
                        >
                          <span>
                            + {tpl.name} ({tpl.startHhmm}–{tpl.endHhmm})
                          </span>
                          <Moon className="h-3.5 w-3.5" />
                        </button>
                      ))}
                    </div>

                    {selectedDaySummaries.length > 0 && (
                      <div className="space-y-1.5 rounded-xl border border-emerald-400/20 bg-emerald-500/8 p-3">
                        <div className="text-[11px] font-medium text-emerald-200">
                          当日下班 / 加班总结记录
                        </div>
                        {selectedDaySummaries.map((rec) => (
                          <div
                            key={rec.id}
                            className="flex items-center justify-between text-xs text-zinc-200"
                          >
                            <span>
                              {rec.summaryType === 'overtime'
                                ? `🌙 ${rec.overtimeLabel ?? '加班'}`
                                : '☀️ 常规下班'}
                              {' · '}
                              {formatDurationShort(rec.durationSecs)}
                            </span>
                            <span
                              className={`tabular-money font-semibold ${
                                rec.summaryType === 'overtime'
                                  ? 'text-amber-300'
                                  : 'text-emerald-300'
                              }`}
                            >
                              {formatYuan(rec.earnedCents)}
                            </span>
                          </div>
                        ))}
                      </div>
                    )}

                    {selectedDayInfo.overtimeLabels.length > 0 && (
                      <div className="space-y-1.5 rounded-xl border border-white/8 bg-black/25 p-3">
                        <div className="text-[11px] text-zinc-400">
                          当日已录加班（共 {formatYuan(selectedDayInfo.overtimeCents)}）
                        </div>
                        {selectedDayInfo.overtimeLabels.map((lbl, idx) => (
                          <div key={idx} className="text-xs text-amber-200">
                            • {lbl}
                          </div>
                        ))}
                        <div className="text-[10px] text-zinc-500">
                          如需撤销可在「账本与核销」列表中删除对应记录
                        </div>
                      </div>
                    )}

                    <div className="space-y-2 border-t border-white/8 pt-3">
                      <div className="text-xs font-medium text-zinc-300">覆写当日类型</div>
                      <div className="grid grid-cols-2 gap-1.5">
                        {DAY_TYPE_OPTIONS.map((opt) => (
                          <button
                            key={opt.value}
                            type="button"
                            onClick={() => {
                              void setCalendarOverride(
                                selectedDayInfo.dateStr,
                                opt.value,
                                calYear,
                                calMonth,
                              );
                              flashTip(`${selectedDayInfo.dateStr} 已设为「${opt.label}」`);
                            }}
                            className={`rounded-lg border px-2 py-1.5 text-[11px] transition ${
                              selectedDayInfo.dayType === opt.value
                                ? 'border-emerald-400/40 bg-emerald-500/20 text-emerald-200'
                                : 'border-white/8 bg-black/20 text-zinc-300 hover:bg-white/10'
                            }`}
                          >
                            {opt.label}
                          </button>
                        ))}
                      </div>
                    </div>
                  </>
                ) : (
                  <div className="text-xs text-zinc-400">请选择一个日期</div>
                )}
              </div>
            </div>
          </div>
        )}

        {tab === 'ledger' && (
          <div className="space-y-6">
            <div>
              <h1 className="text-xl font-semibold">账本与发薪手动核销</h1>
              <p className="mt-1 text-xs text-zinc-400">
                每月实发有上下波动没关系：发薪日直接填银行卡实际到账数核销，自动记录差额并可一键同步为下期参考基准。
              </p>
            </div>

            {/* Pay period manual settlement */}
            <div className="space-y-3">
              <h2 className="text-sm font-medium text-zinc-300">计薪周期与核销台</h2>
              {periods.map((period) => {
                const inputVal =
                  settleInputs[period.periodKey] ??
                  String((period.estimatedCents / 100).toFixed(2));
                const syncBaseline = syncBaselineMap[period.periodKey] ?? true;
                const varianceCents =
                  period.settledCents !== null
                    ? period.settledCents - period.estimatedCents
                    : null;

                return (
                  <div
                    key={period.periodKey}
                    className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-white/8 bg-zinc-900/60 p-4"
                  >
                    <div>
                      <div className="flex items-center gap-2">
                        <span className="font-medium text-white">{period.periodKey} 计薪周期</span>
                        <span
                          className={`rounded-full px-2 py-0.5 text-[11px] ${
                            period.status === 'settled'
                              ? 'bg-zinc-700/60 text-zinc-300'
                              : period.status === 'pending_pay'
                                ? 'bg-emerald-500/20 text-emerald-300'
                                : 'bg-sky-500/20 text-sky-300'
                          }`}
                        >
                          {period.status === 'settled'
                            ? '已核销'
                            : period.status === 'pending_pay'
                              ? '待手动核销'
                              : '进行中'}
                        </span>
                      </div>
                      <div className="mt-1 text-xs text-zinc-400">
                        周期：{period.startDate} ~ {period.endDate} · 预计发薪日：
                        {period.scheduledPayday} · 预估 {formatYuan(period.estimatedCents)}
                      </div>
                    </div>

                    <div className="flex items-center gap-3">
                      {period.status === 'settled' ? (
                        <div className="text-right">
                          <div className="tabular-money text-sm font-semibold text-zinc-100">
                            实发 {formatYuan(period.settledCents ?? period.estimatedCents)}
                          </div>
                          {varianceCents !== null && varianceCents !== 0 && (
                            <div
                              className={`tabular-money text-[11px] ${
                                varianceCents > 0 ? 'text-emerald-300' : 'text-amber-300'
                              }`}
                            >
                              较预估 {varianceCents > 0 ? '+' : ''}
                              {formatYuan(varianceCents)}
                            </div>
                          )}
                        </div>
                      ) : (
                        <div className="flex flex-col items-end gap-1.5">
                          <div className="flex items-center gap-2">
                            <input
                              type="number"
                              step="0.01"
                              value={inputVal}
                              onChange={(e) =>
                                setSettleInputs((prev) => ({
                                  ...prev,
                                  [period.periodKey]: e.target.value,
                                }))
                              }
                              className="tabular-money w-32 rounded-lg border border-white/12 bg-black/40 px-2.5 py-1.5 text-right text-xs text-white outline-none focus:border-emerald-400"
                            />
                            <button
                              type="button"
                              onClick={() => {
                                const cents = Math.round(Number(inputVal || 0) * 100);
                                void settlePeriod(period.periodKey, cents, syncBaseline);
                                flashTip(
                                  syncBaseline
                                    ? `${period.periodKey} 已按实发核销，并同步为下期参考基准`
                                    : `${period.periodKey} 已按实发核销到账`,
                                );
                              }}
                              className="rounded-lg bg-emerald-500/25 px-3 py-1.5 text-xs font-medium text-emerald-200 ring-1 ring-emerald-400/30 transition hover:bg-emerald-500/35"
                            >
                              确认已到账
                            </button>
                          </div>
                          <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-zinc-400">
                            <input
                              type="checkbox"
                              checked={syncBaseline}
                              onChange={(e) =>
                                setSyncBaselineMap((prev) => ({
                                  ...prev,
                                  [period.periodKey]: e.target.checked,
                                }))
                              }
                              className="h-3.5 w-3.5 accent-emerald-400"
                            />
                            <span>顺手将本次实发设为下期参考基准</span>
                          </label>
                        </div>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>

            {/* Add bonus / allowance / deduction entry */}
            <div className="space-y-3 rounded-2xl border border-white/8 bg-zinc-900/60 p-4">
              <h2 className="text-sm font-medium text-zinc-300">
                录入奖金 / 绩效 / 提成 / 出差补贴 / 扣款
              </h2>
              <div className="grid grid-cols-4 gap-2">
                <select
                  value={entryCategory}
                  onChange={(e) => setEntryCategory(e.target.value as LedgerEntry['category'])}
                  className="rounded-lg border border-white/12 bg-zinc-950 px-3 py-2 text-xs text-zinc-100"
                >
                  <option value="bonus">奖金</option>
                  <option value="performance">绩效</option>
                  <option value="commission">提成</option>
                  <option value="travel_allowance">出差补贴</option>
                  <option value="overtime">加班费</option>
                  <option value="deduction">扣款（自动按负数扣减）</option>
                  <option value="other">其他</option>
                </select>
                <input
                  type="text"
                  placeholder="说明（如：Q4绩效 / 餐费扣款）"
                  value={entryTitle}
                  onChange={(e) => setEntryTitle(e.target.value)}
                  className="rounded-lg border border-white/12 bg-zinc-950 px-3 py-2 text-xs text-zinc-100"
                />
                <input
                  type="number"
                  step="0.01"
                  placeholder="金额（元）"
                  value={entryYuan}
                  onChange={(e) => setEntryYuan(e.target.value)}
                  className="tabular-money rounded-lg border border-white/12 bg-zinc-950 px-3 py-2 text-xs text-zinc-100"
                />
                <button
                  type="button"
                  onClick={() => {
                    if (!entryTitle.trim() || !entryYuan) return;
                    const amountCents = Math.round(Number(entryYuan) * 100);
                    const openPeriod =
                      periods.find((p) => p.status === 'open')?.periodKey ??
                      new Date().toISOString().slice(0, 7);
                    void addLedger({
                      periodKey: openPeriod,
                      entryDate: new Date().toISOString().slice(0, 10),
                      category: entryCategory,
                      title: entryTitle.trim(),
                      amountCents:
                        entryCategory === 'deduction'
                          ? -Math.abs(amountCents)
                          : amountCents,
                      includeInToday: false,
                      settledSeparately: false,
                      note: null,
                    });
                    setEntryTitle('');
                    setEntryYuan('');
                    flashTip('已计入本期账本');
                  }}
                  className="flex items-center justify-center gap-1 rounded-lg bg-white/10 px-3 py-2 text-xs font-medium text-white transition hover:bg-white/15"
                >
                  <Plus className="h-3.5 w-3.5" />
                  <span>记一笔</span>
                </button>
              </div>

              <div className="divide-y divide-white/6 pt-2">
                {ledger.length === 0 ? (
                  <div className="py-4 text-center text-xs text-zinc-500">
                    暂无变动账本记录
                  </div>
                ) : (
                  ledger.map((item) => (
                    <div key={item.id} className="flex items-center justify-between py-2.5 text-xs">
                      <div className="flex items-center gap-2">
                        <span className="rounded bg-white/8 px-1.5 py-0.5 text-[10px] text-zinc-300">
                          {CATEGORY_LABELS[item.category] ?? item.category}
                        </span>
                        <span className="font-medium text-zinc-100">{item.title}</span>
                        <span className="text-zinc-500">{item.entryDate}</span>
                      </div>
                      <div className="flex items-center gap-3">
                        <span
                          className={`tabular-money font-semibold ${
                            item.amountCents >= 0 ? 'text-emerald-300' : 'text-rose-300'
                          }`}
                        >
                          {item.amountCents >= 0 ? '+' : ''}
                          {formatYuan(item.amountCents)}
                        </span>
                        <button
                          type="button"
                          onClick={() => {
                            void deleteLedger(item.id);
                            flashTip(`已删除「${item.title}」`);
                          }}
                          title="删除该条记录"
                          className="rounded p-1 text-zinc-500 transition hover:bg-rose-500/15 hover:text-rose-300"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                  ))
                )}
              </div>
            </div>
          </div>
        )}

        {tab === 'salary' && (
          <div className="space-y-6">
            <h1 className="text-xl font-semibold">薪酬方案与常用加班模板</h1>

            {activeProfile && (
              <div className="space-y-4 rounded-2xl border border-white/8 bg-zinc-900/60 p-5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <h2 className="text-sm font-medium text-zinc-200">
                      参考月到手基准（建议直接填上一次银行卡实发）
                    </h2>
                    <p className="mt-0.5 text-xs text-zinc-400">
                      日常跳数按此基准实时估算，发薪日手动核销时可自动更新为最新实发。
                    </p>
                  </div>
                  {(settledStats.latestCents || settledStats.avg3Cents) && (
                    <div className="flex items-center gap-2">
                      {settledStats.latestCents && (
                        <button
                          type="button"
                          onClick={() => {
                            setMonthlyYuan((settledStats.latestCents! / 100).toFixed(2));
                            flashTip('已填入上次实发金额，点击保存生效');
                          }}
                          className="rounded-lg border border-emerald-400/25 bg-emerald-500/10 px-2.5 py-1 text-[11px] text-emerald-200 hover:bg-emerald-500/20"
                        >
                          填入上次实发 {formatYuan(settledStats.latestCents)}
                        </button>
                      )}
                      {settledStats.avg3Cents && (
                        <button
                          type="button"
                          onClick={() => {
                            setMonthlyYuan((settledStats.avg3Cents! / 100).toFixed(2));
                            flashTip('已填入近 3 期实发均值，点击保存生效');
                          }}
                          className="rounded-lg border border-sky-400/25 bg-sky-500/10 px-2.5 py-1 text-[11px] text-sky-200 hover:bg-sky-500/20"
                        >
                          填入近3期均值 {formatYuan(settledStats.avg3Cents)}
                        </button>
                      )}
                    </div>
                  )}
                </div>

                <div className="grid grid-cols-2 gap-4">
                  <label className="block space-y-1.5 text-xs">
                    <span className="text-zinc-400">参考月到手底薪（元，支持小数）</span>
                    <input
                      type="number"
                      step="0.01"
                      value={monthlyYuan}
                      onChange={(e) => setMonthlyYuan(e.target.value)}
                      className="tabular-money w-full rounded-xl border border-white/12 bg-zinc-950 px-3 py-2 text-sm text-white"
                    />
                  </label>
                  <label className="block space-y-1.5 text-xs">
                    <span className="text-zinc-400">每月发薪日（次月发上月）</span>
                    <input
                      type="number"
                      min={1}
                      max={31}
                      value={paydayDay}
                      onChange={(e) => setPaydayDay(e.target.value)}
                      className="tabular-money w-full rounded-xl border border-white/12 bg-zinc-950 px-3 py-2 text-sm text-white"
                    />
                  </label>
                  <label className="block space-y-1.5 text-xs">
                    <span className="text-zinc-400">日常底薪平摊口径</span>
                    <select
                      value={dailyBaseMode}
                      onChange={(e) => setDailyBaseMode(e.target.value as DailyBaseMode)}
                      className="w-full rounded-xl border border-white/12 bg-zinc-950 px-3 py-2 text-sm text-white"
                    >
                      <option value="actual_workdays">当月实际工作日平摊（满勤=月薪）</option>
                      <option value="fixed_2175">固定 21.75 天法定计薪日</option>
                    </select>
                  </label>
                  <label className="block space-y-1.5 text-xs">
                    <span className="text-zinc-400">加班与请假折算基数</span>
                    <select
                      value={otLeaveBaseMode}
                      onChange={(e) => setOtLeaveBaseMode(e.target.value as DailyBaseMode)}
                      className="w-full rounded-xl border border-white/12 bg-zinc-950 px-3 py-2 text-sm text-white"
                    >
                      <option value="fixed_2175">法定 21.75 天（劳动法常用）</option>
                      <option value="actual_workdays">跟随当月工作日</option>
                    </select>
                  </label>
                </div>

                {/* Standard Shift & Lunch Break Editor */}
                <div className="space-y-3 rounded-xl border border-white/8 bg-black/25 p-4">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <div className="text-xs font-medium text-zinc-100">上下班与午休时间</div>
                      <div className="mt-0.5 text-[11px] text-zinc-400">
                        到达上班时间自动开始计薪，午休自动暂停，到达下班时间自动签退并弹出今日总结。
                      </div>
                    </div>
                    <span className="tabular-money rounded-lg border border-emerald-400/25 bg-emerald-500/12 px-2.5 py-1 text-[11px] font-medium text-emerald-200">
                      每日标准工时：{(computedWorkMins / 60).toFixed(1)} 小时（{computedWorkMins} 分钟）
                    </span>
                  </div>

                  <div className="grid grid-cols-2 gap-4">
                    <label className="block space-y-1 text-xs">
                      <span className="text-zinc-400">上班时间</span>
                      <input
                        type="time"
                        value={workStart}
                        onChange={(e) => setWorkStart(e.target.value)}
                        className="tabular-money w-full rounded-xl border border-white/12 bg-zinc-950 px-3 py-2 text-sm text-white"
                      />
                    </label>
                    <label className="block space-y-1 text-xs">
                      <span className="text-zinc-400">下班时间</span>
                      <input
                        type="time"
                        value={workEnd}
                        onChange={(e) => setWorkEnd(e.target.value)}
                        className="tabular-money w-full rounded-xl border border-white/12 bg-zinc-950 px-3 py-2 text-sm text-white"
                      />
                    </label>
                  </div>

                  <label className="flex cursor-pointer items-center gap-2 text-xs text-zinc-300">
                    <input
                      type="checkbox"
                      checked={hasLunch}
                      onChange={(e) => setHasLunch(e.target.checked)}
                      className="h-3.5 w-3.5 accent-emerald-400"
                    />
                    <span>包含午休时段（午休期间自动暂停计费，不计入工时）</span>
                  </label>

                  {hasLunch && (
                    <div className="grid grid-cols-2 gap-4">
                      <label className="block space-y-1 text-xs">
                        <span className="text-zinc-400">午休开始</span>
                        <input
                          type="time"
                          value={lunchStart}
                          onChange={(e) => setLunchStart(e.target.value)}
                          className="tabular-money w-full rounded-xl border border-white/12 bg-zinc-950 px-3 py-2 text-sm text-white"
                        />
                      </label>
                      <label className="block space-y-1 text-xs">
                        <span className="text-zinc-400">午休结束</span>
                        <input
                          type="time"
                          value={lunchEnd}
                          onChange={(e) => setLunchEnd(e.target.value)}
                          className="tabular-money w-full rounded-xl border border-white/12 bg-zinc-950 px-3 py-2 text-sm text-white"
                        />
                      </label>
                    </div>
                  )}
                </div>

                <button
                  type="button"
                  onClick={() => {
                    void saveProfile({
                      ...activeProfile,
                      monthlyBaseCents: Math.round(Number(monthlyYuan || 0) * 100),
                      paydayDay: Math.max(1, Math.min(31, Number(paydayDay || 15))),
                      dailyBaseMode,
                      otLeaveBaseMode,
                      standardWorkMins: computedWorkMins,
                      schedule: buildScheduleSlots(),
                    });
                    flashTip('薪酬基准与上下班排班已保存并实时生效');
                  }}
                  className="rounded-xl bg-emerald-500/25 px-4 py-2 text-xs font-medium text-emerald-200 ring-1 ring-emerald-400/30 transition hover:bg-emerald-500/35"
                >
                  保存薪酬与排班方案
                </button>
              </div>
            )}

            <div className="space-y-4 rounded-2xl border border-white/8 bg-zinc-900/60 p-5">
              <h2 className="text-sm font-medium text-zinc-200">常用加班模板（适配偶发固定时段）</h2>
              <div className="space-y-2">
                {templates.map((tpl) => (
                  <div
                    key={tpl.id}
                    className="flex items-center justify-between rounded-xl border border-white/8 bg-black/25 px-3.5 py-2.5 text-xs"
                  >
                    <div>
                      <span className="font-medium text-amber-200">{tpl.name}</span>
                      <span className="tabular-money ml-2 text-zinc-300">
                        {tpl.startHhmm} – {tpl.endHhmm}
                      </span>
                      <span className="ml-2 text-zinc-500">
                        {tpl.autoStopAtEnd ? '到点自动封顶' : '手动停止'}
                      </span>
                    </div>
                    <button
                      type="button"
                      onClick={() => {
                        void scheduleOvertimeToday(tpl.id);
                        flashTip(`已预约今晚「${tpl.name}」`);
                      }}
                      className="rounded-lg bg-amber-500/20 px-2.5 py-1 text-amber-200 hover:bg-amber-500/30"
                    >
                      今晚套用
                    </button>
                  </div>
                ))}
              </div>

              <div className="grid grid-cols-4 gap-2 pt-2">
                <input
                  type="text"
                  value={otName}
                  onChange={(e) => setOtName(e.target.value)}
                  placeholder="模板名"
                  className="rounded-lg border border-white/12 bg-zinc-950 px-3 py-1.5 text-xs text-white"
                />
                <input
                  type="time"
                  value={otStart}
                  onChange={(e) => setOtStart(e.target.value)}
                  className="rounded-lg border border-white/12 bg-zinc-950 px-3 py-1.5 text-xs text-white"
                />
                <input
                  type="time"
                  value={otEnd}
                  onChange={(e) => setOtEnd(e.target.value)}
                  className="rounded-lg border border-white/12 bg-zinc-950 px-3 py-1.5 text-xs text-white"
                />
                <button
                  type="button"
                  onClick={() => {
                    void saveTemplate({
                      id: 0,
                      name: otName.trim() || '晚间加班',
                      startHhmm: otStart,
                      endHhmm: otEnd,
                      settlementMode: 'paid',
                      rateMultiplier: 1.5,
                      fixedHourCents: null,
                      autoStopAtEnd: true,
                      sortOrder: templates.length,
                    });
                    flashTip('加班模板已新增');
                  }}
                  className="rounded-lg bg-white/10 px-3 py-1.5 text-xs font-medium text-white hover:bg-white/15"
                >
                  新增模板
                </button>
              </div>
            </div>
          </div>
        )}

        {tab === 'wecom' && (
          <div className="space-y-6">
            <div>
              <h1 className="text-xl font-semibold">企业微信打卡联动（本机 Webhook）</h1>
              <p className="mt-1 text-xs text-zinc-400">
                无需企业管理员权限！开启本机轻量回调服务后，用手机 iOS 快捷指令或安卓自动化在企业微信打卡时发一条局域网请求，即可自动同步上下班与加班总结。
              </p>
              <div className="mt-2 rounded-xl border border-amber-400/25 bg-amber-500/10 px-3.5 py-2 text-[11px] text-amber-200">
                网络说明：局域网 IP 回调要求手机和电脑在同一 Wi-Fi 下。如果手机只用 4G/5G 流量，可在手机和电脑上用 Tailscale / ZeroTier 组虚拟局域网（把 IP 换成组网 IP 即可），或平时直接靠自动排班 + 概览页「补记今日实际到岗时间」。
              </div>
            </div>

            <div className="space-y-4 rounded-2xl border border-white/8 bg-zinc-900/60 p-5">
              <label className="flex cursor-pointer items-center justify-between rounded-xl border border-white/6 bg-black/25 px-4 py-3">
                <div>
                  <div className="text-sm font-medium text-zinc-100">启用本机 Webhook 接收服务</div>
                  <div className="mt-0.5 text-xs text-zinc-400">
                    仅监听本机/局域网端口，不上传任何数据到云端，随时可关闭
                  </div>
                </div>
                <input
                  type="checkbox"
                  checked={webhook.enabled}
                  onChange={(e) => {
                    const next = { ...webhook, enabled: e.target.checked };
                    setWebhook(next);
                    void tickflowApi
                      .updateWebhookSettings(next)
                      .then((saved) => {
                        setWebhook(saved);
                        flashTip(saved.enabled ? `本机 Webhook 已开启（端口 ${saved.port}）` : '已关闭本机 Webhook');
                      })
                      .catch((err) => flashTip(`设置失败：${String(err)}`));
                  }}
                  className="h-4 w-4 accent-emerald-400"
                />
              </label>

              <div className="grid grid-cols-3 gap-4">
                <label className="block space-y-1.5 text-xs">
                  <span className="text-zinc-400">监听端口</span>
                  <input
                    type="number"
                    min={1024}
                    max={65535}
                    value={webhook.port}
                    onChange={(e) =>
                      setWebhook((prev) => ({
                        ...prev,
                        port: Math.max(1024, Math.min(65535, Number(e.target.value) || 17890)),
                      }))
                    }
                    className="tabular-money w-full rounded-xl border border-white/12 bg-zinc-950 px-3 py-2 text-sm text-white"
                  />
                </label>
                <label className="block space-y-1.5 text-xs">
                  <span className="text-zinc-400">安全口令（Token）</span>
                  <input
                    type="text"
                    value={webhook.token}
                    onChange={(e) => setWebhook((prev) => ({ ...prev, token: e.target.value }))}
                    className="w-full rounded-xl border border-white/12 bg-zinc-950 px-3 py-2 text-sm text-white"
                  />
                </label>
                <label className="flex cursor-pointer items-center gap-2 self-end rounded-xl border border-white/8 bg-black/25 px-3 py-2.5 text-xs text-zinc-300">
                  <input
                    type="checkbox"
                    checked={webhook.bindLan}
                    onChange={(e) => setWebhook((prev) => ({ ...prev, bindLan: e.target.checked }))}
                    className="h-3.5 w-3.5 accent-emerald-400"
                  />
                  <span>允许同 Wi-Fi 手机访问</span>
                </label>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2">
                <button
                  type="button"
                  onClick={() => {
                    void tickflowApi
                      .updateWebhookSettings(webhook)
                      .then((saved) => {
                        setWebhook(saved);
                        flashTip('Webhook 配置已保存并生效');
                      })
                      .catch((err) => flashTip(`保存失败：${String(err)}`));
                  }}
                  className="rounded-xl bg-emerald-500/25 px-4 py-2 text-xs font-medium text-emerald-200 ring-1 ring-emerald-400/30 transition hover:bg-emerald-500/35"
                >
                  保存并应用配置
                </button>

                {webhook.lastEventText && (
                  <div className="text-xs text-emerald-300">
                    最近触发：{webhook.lastEventAt} · {webhook.lastEventText}
                  </div>
                )}
              </div>
            </div>

            {/* Copyable URLs + One-click Test */}
            <div className="space-y-3 rounded-2xl border border-white/8 bg-zinc-900/60 p-5">
              <div className="flex items-center justify-between">
                <h2 className="text-sm font-medium text-zinc-200">
                  回调地址（当前电脑局域网 IP：{localIp}）
                </h2>
                <button
                  type="button"
                  onClick={() =>
                    void tickflowApi.getLocalIpAddress().then((ip) => {
                      setLocalIp(ip);
                      flashTip(`已刷新本机 IP：${ip}`);
                    })
                  }
                  className="text-xs text-zinc-400 hover:text-zinc-200"
                >
                  刷新 IP
                </button>
              </div>

              <div className="space-y-2">
                {[
                  { key: 'clock_in', label: '上班打卡', desc: '切换为工作中并开始计薪' },
                  { key: 'clock_out', label: '下班打卡', desc: '签退并弹出今日下班总结' },
                  { key: 'overtime_start', label: '开始加班', desc: '进入加班计薪模式' },
                  { key: 'overtime_end', label: '结束加班', desc: '结束加班并单独弹出加班总结' },
                ].map((item) => {
                  const host = webhook.bindLan ? localIp : '127.0.0.1';
                  const url = `http://${host}:${webhook.port}/webhook/wecom?token=${encodeURIComponent(webhook.token)}&action=${item.key}`;
                  return (
                    <div
                      key={item.key}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-white/8 bg-black/25 px-3.5 py-2.5 text-xs"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span className="font-medium text-white">{item.label}</span>
                          <span className="text-[11px] text-zinc-500">{item.desc}</span>
                        </div>
                        <div className="mt-1 truncate font-mono text-[11px] text-zinc-400">
                          {url}
                        </div>
                      </div>
                      <div className="flex items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => {
                            void navigator.clipboard.writeText(url);
                            setCopiedKey(item.key);
                            window.setTimeout(() => setCopiedKey(null), 1800);
                          }}
                          className="inline-flex items-center gap-1 rounded-lg border border-white/10 bg-white/5 px-2.5 py-1 text-[11px] text-zinc-200 hover:bg-white/12"
                        >
                          {copiedKey === item.key ? (
                            <Check className="h-3 w-3 text-emerald-300" />
                          ) : (
                            <Copy className="h-3 w-3" />
                          )}
                          <span>{copiedKey === item.key ? '已复制' : '复制地址'}</span>
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            void tickflowApi
                              .testWebhookAction(item.key)
                              .then((msg) => flashTip(`测试成功：${msg}`))
                              .catch((err) => flashTip(`测试失败：${String(err)}`));
                          }}
                          className="rounded-lg bg-emerald-500/20 px-2.5 py-1 text-[11px] font-medium text-emerald-200 hover:bg-emerald-500/30"
                        >
                          一键测试
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>

            {/* Setup Guide */}
            <div className="space-y-2.5 rounded-2xl border border-white/8 bg-zinc-900/60 p-5 text-xs text-zinc-300">
              <h2 className="text-sm font-medium text-zinc-100">手机端 1 分钟配好自动联动</h2>
              <div className="grid grid-cols-2 gap-3">
                <div className="rounded-xl border border-white/6 bg-black/20 p-3.5 space-y-1.5">
                  <div className="font-medium text-emerald-300">iOS（苹果快捷指令）</div>
                  <ol className="list-decimal space-y-1 pl-4 text-[11px] text-zinc-400">
                    <li>打开手机「快捷指令」→「自动化」→ 新建个人自动化。</li>
                    <li>选择触发条件：连接公司 Wi-Fi，或「打开 App → 企业微信」。</li>
                    <li>添加操作「获取 URL 内容」，粘贴上面的上班/下班回调地址（GET 即可）。</li>
                    <li>关闭“运行前询问”，以后连上公司网/进企微打卡就会自动同步！</li>
                  </ol>
                </div>
                <div className="rounded-xl border border-white/6 bg-black/20 p-3.5 space-y-1.5">
                  <div className="font-medium text-sky-300">Android（MacroDroid / Tasker / 小米澎湃自动任务）</div>
                  <ol className="list-decimal space-y-1 pl-4 text-[11px] text-zinc-400">
                    <li>新建自动化，触发器选「收到通知 → 企业微信」，关键词填“打卡成功”。</li>
                    <li>添加条件（如早上 11 点前走 `clock_in`，下午 17 点后走 `clock_out`）。</li>
                    <li>动作选「HTTP GET 请求」，填入对应的局域网回调地址即可全自动联动。</li>
                  </ol>
                </div>
              </div>
            </div>
          </div>
        )}

        {tab === 'stealth' && stealth && (
          <div className="space-y-6">
            <div>
              <h1 className="text-xl font-semibold">低调防社死与隐私保护</h1>
              <p className="mt-1 text-xs text-zinc-400">
                软件不截屏、不读剪贴板、不录键鼠，仅检查前台全屏用于自动让出屏幕。
              </p>
            </div>

            <div className="space-y-3 rounded-2xl border border-white/8 bg-zinc-900/60 p-5 text-sm">
              {[
                {
                  key: 'fullscreenAutoHide' as const,
                  title: '全屏自动避让',
                  desc: '全屏游戏、看视频或演示 PPT 时自动隐藏悬浮窗，退出全屏后恢复',
                },
                {
                  key: 'excludeFromCapture' as const,
                  title: '防共享屏幕 / 防截图捕获',
                  desc: '开启 Win32 原生防捕获，腾讯会议/飞书投屏时对方画面看不到悬浮窗',
                },
                {
                  key: 'doubleTapToRestore' as const,
                  title: '防误触还原（双连击 / 双击托盘）',
                  desc: '收进托盘后需连按两次老板键或双击托盘图标才恢复，防旁人在身边手滑弹出',
                },
                {
                  key: 'hideAmount' as const,
                  title: '金额一键脱敏隐藏',
                  desc: '将悬浮窗金额替换为 ¥ ••••，仅保留状态',
                },
              ].map((item) => (
                <label
                  key={item.key}
                  className="flex cursor-pointer items-center justify-between rounded-xl border border-white/6 bg-black/20 px-4 py-3"
                >
                  <div>
                    <div className="font-medium text-zinc-100">{item.title}</div>
                    <div className="mt-0.5 text-xs text-zinc-400">{item.desc}</div>
                  </div>
                  <input
                    type="checkbox"
                    checked={stealth[item.key]}
                    onChange={(e) => {
                      void updateStealth({ ...stealth, [item.key]: e.target.checked });
                      flashTip('隐私设置已更新');
                    }}
                    className="h-4 w-4 accent-emerald-400"
                  />
                </label>
              ))}

              <div className="flex items-center justify-between rounded-xl border border-white/6 bg-black/20 px-4 py-3">
                <div>
                  <div className="font-medium text-zinc-100">悬浮窗外观形态</div>
                  <div className="mt-0.5 text-xs text-zinc-400">
                    支持在标准卡片、超窄迷你条与迷你音乐播放器伪装间随时切换
                  </div>
                </div>
                <select
                  value={stealth.displayMode}
                  onChange={(e) => {
                    void updateStealth({
                      ...stealth,
                      displayMode: e.target.value as WidgetDisplayMode,
                    });
                    flashTip('已切换悬浮窗外观');
                  }}
                  className="rounded-lg border border-white/12 bg-zinc-950 px-3 py-1.5 text-xs text-white"
                >
                  <option value="card">标准磨砂卡片</option>
                  <option value="mini">超窄迷你条</option>
                  <option value="player">音乐播放器伪装</option>
                </select>
              </div>
            </div>

            {/* About & Manual Update Check */}
            <div className="space-y-3 rounded-2xl border border-white/8 bg-zinc-900/60 p-5">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <div className="text-sm font-medium text-zinc-100">
                    关于与手动检查更新
                  </div>
                  <div className="mt-0.5 text-xs text-zinc-400">
                    当前版本 v{updateResult?.currentVersion ?? '0.2.1'} · 平时零后台联网，仅在点击检查时请求一次更新清单，支持应用内一键静默更新。
                  </div>
                </div>
                <button
                  type="button"
                  disabled={checkingUpdate}
                  onClick={() => void handleCheckUpdate()}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-white/10 px-3.5 py-2 text-xs font-medium text-zinc-100 transition hover:bg-white/15 disabled:opacity-50"
                >
                  <RefreshCw className={`h-3.5 w-3.5 ${checkingUpdate ? 'animate-spin' : ''}`} />
                  <span>{checkingUpdate ? '正在检查…' : '检查更新'}</span>
                </button>
              </div>

              {updateError && (
                <div className="rounded-xl border border-rose-400/25 bg-rose-500/10 px-3.5 py-2.5 text-xs text-rose-200">
                  {updateError}
                </div>
              )}

              {updateResult && (
                <div className="space-y-2.5 rounded-xl border border-white/8 bg-black/25 p-3.5 text-xs">
                  {updateResult.hasUpdate ? (
                    <>
                      <div className="flex items-center justify-between">
                        <span className="font-medium text-emerald-300">
                          发现新版本 v{updateResult.latestVersion}（{updateResult.releaseTitle}）
                        </span>
                      </div>
                      {updateResult.releaseNotes && (
                        <p className="whitespace-pre-wrap leading-relaxed text-zinc-300">
                          {updateResult.releaseNotes}
                        </p>
                      )}
                      {installingUpdate && (
                        <div className="space-y-1.5 pt-1">
                          <div className="flex items-center justify-between text-[11px] text-emerald-300">
                            <span>{updateStage ?? '正在更新…'}</span>
                            {updateProgress !== null && (
                              <span className="tabular-money">{updateProgress}%</span>
                            )}
                          </div>
                          <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/10">
                            <div
                              className="h-full rounded-full bg-emerald-400 transition-all"
                              style={{ width: `${updateProgress ?? 15}%` }}
                            />
                          </div>
                        </div>
                      )}
                      <div className="flex items-center gap-2 pt-1">
                        {nativeUpdate && (
                          <button
                            type="button"
                            disabled={installingUpdate}
                            onClick={() => void handleInstallNativeUpdate()}
                            className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500/25 px-3 py-1.5 font-medium text-emerald-200 ring-1 ring-emerald-400/30 transition hover:bg-emerald-500/35 disabled:opacity-50"
                          >
                            <Download className="h-3.5 w-3.5" />
                            <span>{installingUpdate ? '正在静默更新…' : '应用内一键更新并重启'}</span>
                          </button>
                        )}
                        {!nativeUpdate && updateResult.installerUrl && (
                          <button
                            type="button"
                            onClick={() =>
                              void tickflowApi.openReleaseUrl(updateResult.installerUrl!)
                            }
                            className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500/25 px-3 py-1.5 font-medium text-emerald-200 ring-1 ring-emerald-400/30 transition hover:bg-emerald-500/35"
                          >
                            <Download className="h-3.5 w-3.5" />
                            <span>下载新版安装包</span>
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => void tickflowApi.openReleaseUrl(updateResult.releaseUrl)}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-white/10 px-3 py-1.5 text-zinc-200 transition hover:bg-white/15"
                        >
                          <ExternalLink className="h-3.5 w-3.5" />
                          <span>查看 GitHub Release</span>
                        </button>
                      </div>
                    </>
                  ) : (
                    <div className="flex items-center justify-between text-zinc-300">
                      <span>当前已是最新版本（v{updateResult.currentVersion}）</span>
                      <button
                        type="button"
                        onClick={() => void tickflowApi.openReleaseUrl(updateResult.releaseUrl)}
                        className="inline-flex items-center gap-1 text-zinc-400 hover:text-zinc-200"
                      >
                        <span>查看发布页</span>
                        <ExternalLink className="h-3 w-3" />
                      </button>
                    </div>
                  )}
                </div>
              )}
            </div>
          </div>
        )}
      </main>
    </div>
  );
}

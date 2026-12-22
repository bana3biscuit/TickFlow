import { useEffect, useState } from 'react';
import {
  Calendar,
  Clock,
  Coffee,
  Disc3,
  Eye,
  EyeOff,
  LogOut,
  Menu,
  Minus,
  Moon,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  Utensils,
} from 'lucide-react';
import { tickflowApi } from '@/services/tauri';
import {
  formatCompactYuan,
  formatYuan,
  useInterpolatedTicker,
  useTickFlowStore,
} from '@/stores/useTickFlowStore';
import type { WidgetDisplayMode, WorkState } from '@/types/tickflow';

function getStatePillStyle(state: WorkState): string {
  switch (state) {
    case 'working':
      return 'bg-emerald-500/20 text-emerald-300 border-emerald-400/30';
    case 'overtime':
      return 'bg-amber-500/20 text-amber-300 border-amber-400/30';
    case 'slacking':
      return 'bg-sky-500/20 text-sky-300 border-sky-400/30';
    case 'lunch':
      return 'bg-zinc-500/25 text-zinc-200 border-zinc-400/25';
    case 'leave':
      return 'bg-rose-500/20 text-rose-300 border-rose-400/30';
    case 'off_duty':
      return 'bg-zinc-700/40 text-zinc-400 border-zinc-500/25';
  }
}

function nextDisplayMode(mode: WidgetDisplayMode): WidgetDisplayMode {
  if (mode === 'card') return 'mini';
  if (mode === 'mini') return 'player';
  return 'card';
}

export function WidgetApp() {
  const {
    snapshot,
    templates,
    bootstrapWidget,
    setSnapshot,
    switchState,
    startOvertimeTemplate,
    scheduleOvertimeToday,
    toggleHideAmount,
    setDisplayMode,
  } = useTickFlowStore();

  const [showOtPopover, setShowOtPopover] = useState(false);
  const [playerPlaying, setPlayerPlaying] = useState(true);

  useEffect(() => {
    void bootstrapWidget();
    let unlisten: (() => void) | undefined;
    void tickflowApi.subscribeSnapshot((next) => setSnapshot(next)).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [bootstrapWidget, setSnapshot]);

  const live = useInterpolatedTicker(snapshot);
  const mode: WidgetDisplayMode = snapshot?.displayMode ?? 'card';
  const hideAmount = snapshot?.hideAmount ?? false;
  const activeState: WorkState = snapshot?.state ?? 'off_duty';
  const primaryTemplate = snapshot?.suggestedOvertimeTemplate ?? templates[0] ?? null;

  // --- Mode 2: Ultra-slim mini bar ---
  if (mode === 'mini') {
    return (
      <div
        data-tauri-drag-region
        className="flex h-full w-full items-center justify-between rounded-full border border-white/12 bg-zinc-950/90 px-3 text-zinc-100 shadow-2xl backdrop-blur-xl"
      >
        <div className="flex items-center gap-2 pointer-events-none">
          <span
            className={`h-2 w-2 rounded-full ${
              activeState === 'working'
                ? 'bg-emerald-400 animate-pulse'
                : activeState === 'overtime'
                  ? 'bg-amber-400 animate-pulse'
                  : activeState === 'slacking'
                    ? 'bg-sky-400 animate-pulse'
                    : 'bg-zinc-500'
            }`}
          />
          <span className="tabular-money text-sm font-semibold tracking-tight">
            {hideAmount ? '¥ ••••' : formatYuan(live.todayCents)}
          </span>
        </div>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => void toggleHideAmount()}
            title={hideAmount ? '显示金额' : '隐藏金额'}
            className="rounded-full p-1 text-zinc-400 transition hover:bg-white/10 hover:text-zinc-100"
          >
            {hideAmount ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
          </button>
          <button
            type="button"
            onClick={() => void setDisplayMode('card')}
            title="展开标准卡片"
            className="rounded-full p-1 text-zinc-400 transition hover:bg-white/10 hover:text-zinc-100"
          >
            <Clock className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    );
  }

  // --- Mode 3: Stealth Mini Music Player disguise ---
  if (mode === 'player') {
    return (
      <div
        data-tauri-drag-region
        className="flex h-full w-full flex-col justify-between rounded-2xl border border-white/10 bg-zinc-950/92 px-3.5 py-2.5 text-zinc-100 shadow-2xl backdrop-blur-xl"
      >
        <div className="flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <button
              type="button"
              onDoubleClick={() => void setDisplayMode('card')}
              title="双击唱片恢复薪流视图"
              className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-indigo-500/80 via-purple-500/70 to-emerald-500/60 shadow-inner"
            >
              <Disc3
                className={`h-5 w-5 text-white ${playerPlaying ? 'animate-spin' : ''}`}
                style={{ animationDuration: '6s' }}
              />
            </button>
            <div className="min-w-0 pointer-events-none">
              <div className="truncate text-xs font-medium text-zinc-100">
                Lo-Fi Focus Beats · Ambient
              </div>
              <div className="truncate text-[11px] text-zinc-400">
                Study Flow · {snapshot?.stateLabel ?? '播放中'}
              </div>
            </div>
          </div>
          <button
            type="button"
            onClick={() => void tickflowApi.hideWidgetToTray()}
            title="收进托盘"
            className="rounded-md p-1 text-zinc-500 transition hover:bg-white/10 hover:text-zinc-200"
          >
            <Minus className="h-3.5 w-3.5" />
          </button>
        </div>

        {/* Fake progress bar */}
        <div className="my-1.5 flex items-center gap-2 pointer-events-none">
          <span className="tabular-money text-[10px] text-zinc-500">01:42</span>
          <div className="h-1 flex-1 overflow-hidden rounded-full bg-white/10">
            <div className="h-full w-2/5 rounded-full bg-zinc-300/80" />
          </div>
          <span className="tabular-money text-[10px] text-zinc-500">04:18</span>
        </div>

        {/* Controls */}
        <div className="flex items-center justify-between">
          <button
            type="button"
            onClick={() => void setDisplayMode('card')}
            title="切回薪流"
            className="text-[10px] text-zinc-600 transition hover:text-zinc-300"
          >
            FLAC · 48kHz
          </button>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => void toggleHideAmount()}
              className="rounded-lg p-1.5 text-zinc-400 transition hover:bg-white/10 hover:text-white"
              title="上一首"
            >
              <SkipBack className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => {
                setPlayerPlaying((p) => !p);
                void switchState(activeState === 'working' ? 'lunch' : 'working');
              }}
              className="flex h-7 w-7 items-center justify-center rounded-full bg-zinc-100 text-zinc-950 transition hover:bg-white"
              title="播放/暂停"
            >
              {playerPlaying ? <Pause className="h-3.5 w-3.5" /> : <Play className="h-3.5 w-3.5" />}
            </button>
            <button
              type="button"
              onClick={() => void setDisplayMode('card')}
              className="rounded-lg p-1.5 text-zinc-400 transition hover:bg-white/10 hover:text-white"
              title="下一首（双击或点击切回）"
            >
              <SkipForward className="h-3.5 w-3.5" />
            </button>
          </div>
          <div className="w-12 text-right text-[10px] text-zinc-500">Vol 64%</div>
        </div>
      </div>
    );
  }

  // --- Mode 1: Standard Glassmorphism Card (matches reference aesthetic) ---
  return (
    <div
      data-tauri-drag-region
      onContextMenu={(e) => {
        e.preventDefault();
        void toggleHideAmount();
      }}
      className="relative flex h-full w-full flex-col justify-between overflow-hidden rounded-2xl border border-white/12 bg-gradient-to-br from-zinc-900/92 via-zinc-950/92 to-emerald-950/80 px-3 py-2.5 text-zinc-100 shadow-2xl backdrop-blur-xl"
    >
      {/* Top row: Calendar, Coffee (Slack), Minimize */}
      <div className="flex items-start justify-between">
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => void tickflowApi.openDashboardWindow('calendar')}
            title="打开考勤日历"
            className="flex h-6 w-6 items-center justify-center rounded-lg border border-white/10 bg-white/5 text-zinc-300 transition hover:bg-white/12 hover:text-white"
          >
            <Calendar className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={() =>
              void switchState(activeState === 'slacking' ? 'working' : 'slacking')
            }
            title={
              activeState === 'slacking'
                ? `摸鱼中（今日摸鱼已赚 ${formatYuan(live.slackCents)}），点击回到工作`
                : `开启带薪摸鱼计时（今日已摸鱼 ${formatYuan(live.slackCents)}）`
            }
            className={`flex h-6 w-6 items-center justify-center rounded-lg border transition ${
              activeState === 'slacking'
                ? 'border-sky-400/40 bg-sky-500/25 text-sky-200'
                : 'border-white/10 bg-white/5 text-zinc-300 hover:bg-white/12 hover:text-white'
            }`}
          >
            <Coffee className="h-3.5 w-3.5" />
          </button>
          {snapshot?.activeOvertimeTemplateName && (
            <span className="max-w-[140px] truncate rounded-md bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-300">
              {snapshot.activeOvertimeTemplateName}
            </span>
          )}
        </div>

        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => void toggleHideAmount()}
            title={hideAmount ? '显示金额' : '一键隐藏金额'}
            className="flex h-5 w-5 items-center justify-center rounded text-zinc-500 transition hover:bg-white/10 hover:text-zinc-200"
          >
            {hideAmount ? <Eye className="h-3 w-3" /> : <EyeOff className="h-3 w-3" />}
          </button>
          <button
            type="button"
            onClick={() => void tickflowApi.hideWidgetToTray()}
            title="收进系统托盘"
            className="flex h-5 w-5 items-center justify-center rounded text-zinc-400 transition hover:bg-white/10 hover:text-white"
          >
            <Minus className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Middle row: Status badge + Big tabular money */}
      <div className="flex items-end justify-between gap-2 my-0.5 pointer-events-none">
        <div className="flex flex-col items-start gap-1">
          <span
            className={`inline-flex items-center rounded-full border px-2 py-0.5 text-[11px] font-medium leading-none ${getStatePillStyle(activeState)}`}
          >
            {snapshot?.stateLabel ?? '加载中'}
          </span>
          <span className="text-[11px] text-zinc-400">
            {snapshot?.dayTypeLabel ?? '工作日'} · 今日已赚
          </span>
        </div>

        <div className="flex flex-col items-end">
          <div className="tabular-money text-[28px] font-bold leading-none tracking-tight text-white">
            {hideAmount ? '¥ ••••' : formatYuan(live.todayCents)}
          </div>
          <div className="tabular-money mt-1 text-[11px] text-zinc-400">
            {hideAmount
              ? '低调脱敏中'
              : snapshot && snapshot.rateCentsPerSec > 0
                ? `每秒 +${snapshot.rateCentsPerSec.toFixed(2)} 分`
                : '暂停计费'}
          </div>
        </div>
      </div>

      {/* Bottom row: Pending / Period / Payday + 6 quick action buttons */}
      <div className="flex items-center justify-between gap-2 pt-1">
        <button
          type="button"
          onClick={() => void tickflowApi.openDashboardWindow('ledger')}
          title="查看账本与发薪核销"
          className="flex items-center gap-2.5 rounded-xl border border-white/8 bg-black/25 px-2.5 py-1 text-left transition hover:border-white/15 hover:bg-black/35"
        >
          <div>
            <div className="text-[9px] leading-tight text-zinc-400">待收</div>
            <div className="tabular-money text-[11px] font-semibold text-zinc-100">
              {hideAmount ? '¥••' : formatCompactYuan(live.pendingCents)}
            </div>
          </div>
          <div>
            <div className="text-[9px] leading-tight text-zinc-400">本期</div>
            <div className="tabular-money text-[11px] font-semibold text-zinc-100">
              {hideAmount ? '¥••' : formatCompactYuan(live.periodCents)}
            </div>
          </div>
          <div>
            <div className="text-[9px] leading-tight text-zinc-400">发薪日</div>
            <div className="tabular-money flex items-center gap-1 text-[11px] font-semibold text-zinc-100">
              {snapshot?.hasPendingPaydayVerification ? (
                <>
                  <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
                  <span className="text-emerald-300">待核销</span>
                </>
              ) : (
                `${snapshot?.daysUntilPayday ?? '--'} 天`
              )}
            </div>
          </div>
        </button>

        {/* 6 compact state & stealth buttons */}
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => void tickflowApi.openDashboardWindow('overview')}
            title="打开主面板"
            className="flex h-7 w-7 items-center justify-center rounded-lg border border-white/8 bg-white/5 text-zinc-300 transition hover:bg-white/12 hover:text-white"
          >
            <Menu className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={() => void switchState('working')}
            title="工作中"
            className={`flex h-7 w-7 items-center justify-center rounded-lg border transition ${
              activeState === 'working'
                ? 'border-emerald-400/50 bg-emerald-500/30 text-emerald-200'
                : 'border-white/8 bg-white/5 text-zinc-300 hover:bg-white/12'
            }`}
          >
            <Play className="h-3.5 w-3.5 fill-current" />
          </button>
          <button
            type="button"
            onClick={() => {
              if (primaryTemplate && activeState !== 'overtime') {
                setShowOtPopover((v) => !v);
              } else {
                void switchState('overtime');
              }
            }}
            title="加班（支持晚间加班模板）"
            className={`flex h-7 w-7 items-center justify-center rounded-lg border transition ${
              activeState === 'overtime'
                ? 'border-amber-400/50 bg-amber-500/30 text-amber-200'
                : 'border-white/8 bg-white/5 text-zinc-300 hover:bg-white/12'
            }`}
          >
            <Moon className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={() => void switchState('lunch')}
            title="午休（暂停计费）"
            className={`flex h-7 w-7 items-center justify-center rounded-lg border transition ${
              activeState === 'lunch'
                ? 'border-zinc-300/40 bg-zinc-500/30 text-white'
                : 'border-white/8 bg-white/5 text-zinc-300 hover:bg-white/12'
            }`}
          >
            <Utensils className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={() => void switchState('off_duty')}
            title="下班签退"
            className={`flex h-7 w-7 items-center justify-center rounded-lg border transition ${
              activeState === 'off_duty'
                ? 'border-zinc-400/40 bg-zinc-600/40 text-white'
                : 'border-white/8 bg-white/5 text-zinc-300 hover:bg-white/12'
            }`}
          >
            <LogOut className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={() => void setDisplayMode(nextDisplayMode(mode))}
            title="切换形态（卡片 / 迷你条 / 播放器伪装）"
            className="flex h-7 w-7 items-center justify-center rounded-lg border border-white/8 bg-white/5 text-zinc-300 transition hover:bg-white/12 hover:text-white"
          >
            <Clock className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Occasional fixed-slot overtime template popover */}
      {showOtPopover && primaryTemplate && (
        <div className="absolute inset-0 z-20 flex flex-col justify-between rounded-2xl bg-zinc-950/96 p-3 backdrop-blur-xl">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium text-amber-300">
              套用「{primaryTemplate.name}」({primaryTemplate.startHhmm}–{primaryTemplate.endHhmm})
            </span>
            <button
              type="button"
              onClick={() => setShowOtPopover(false)}
              className="text-xs text-zinc-400 hover:text-white"
            >
              取消
            </button>
          </div>
          <p className="text-[11px] text-zinc-400">
            到 {primaryTemplate.endHhmm} 自动封顶结束，防止忘记关机误算通宵。
          </p>
          <div className="grid grid-cols-3 gap-1.5">
            <button
              type="button"
              onClick={() => {
                setShowOtPopover(false);
                void startOvertimeTemplate(primaryTemplate.id, true);
              }}
              className="rounded-lg bg-amber-500/25 px-2 py-1.5 text-[11px] font-medium text-amber-200 transition hover:bg-amber-500/35"
            >
              按 {primaryTemplate.startHhmm} 起算
            </button>
            <button
              type="button"
              onClick={() => {
                setShowOtPopover(false);
                void scheduleOvertimeToday(primaryTemplate.id);
              }}
              className="rounded-lg bg-emerald-500/20 px-2 py-1.5 text-[11px] font-medium text-emerald-200 transition hover:bg-emerald-500/30"
            >
              今晚预约
            </button>
            <button
              type="button"
              onClick={() => {
                setShowOtPopover(false);
                void switchState('overtime');
              }}
              className="rounded-lg bg-white/10 px-2 py-1.5 text-[11px] text-zinc-200 transition hover:bg-white/15"
            >
              自由加班
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

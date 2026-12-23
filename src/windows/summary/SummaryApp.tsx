import { useEffect, useState } from 'react';
import {
  Award,
  Check,
  Clock,
  Coffee,
  Copy,
  Eye,
  EyeOff,
  Moon,
  Sparkles,
  Sun,
  X,
} from 'lucide-react';
import { tickflowApi } from '@/services/tauri';
import { formatYuan } from '@/stores/useTickFlowStore';
import type { SummaryPopupPayload } from '@/types/tickflow';

function formatDurationZh(totalSecs: number): string {
  const secs = Math.max(0, Math.round(totalSecs));
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  if (h > 0 && m > 0) return `${h} 小时 ${m} 分钟`;
  if (h > 0) return `${h} 小时`;
  if (m > 0) return `${m} 分钟`;
  return `${secs} 秒`;
}

export function SummaryApp() {
  const [payload, setPayload] = useState<SummaryPopupPayload | null>(null);
  const [hideAmount, setHideAmount] = useState(false);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    void tickflowApi.getPendingSummary().then((p) => {
      if (p) {
        setPayload(p);
        setHideAmount(p.hideAmount);
      }
    });

    let unlisten: (() => void) | undefined;
    void tickflowApi.subscribeSummaryShow((next) => {
      setPayload(next);
      setHideAmount(next.hideAmount);
      setCopied(false);
    }).then((fn) => {
      unlisten = fn;
    });

    return () => {
      unlisten?.();
    };
  }, []);

  const handleClose = () => {
    void tickflowApi.closeSummaryWindow();
  };

  if (!payload) {
    return (
      <div
        data-tauri-drag-region
        className="flex h-screen w-screen items-center justify-center rounded-2xl border border-white/12 bg-zinc-950/95 text-xs text-zinc-400"
      >
        正在加载总结…
      </div>
    );
  }

  // --- Rich Monthly 15th Report ---
  if (payload.kind === 'monthly' && payload.monthly) {
    const m = payload.monthly;
    const progress = Math.min(100, Math.max(0, m.completionPercent));
    return (
      <div
        data-tauri-drag-region
        className="flex h-screen w-screen flex-col justify-between overflow-hidden rounded-2xl border border-emerald-400/25 bg-gradient-to-br from-zinc-900/96 via-zinc-950/96 to-emerald-950/85 p-5 text-zinc-100 shadow-2xl backdrop-blur-xl"
      >
        <div>
          <div className="flex items-start justify-between">
            <div className="flex items-center gap-2.5">
              <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-emerald-500/20 text-emerald-300 ring-1 ring-emerald-400/30">
                <Award className="h-5 w-5" />
              </div>
              <div>
                <div className="flex items-center gap-1.5 text-sm font-semibold text-white">
                  <span>{m.year} 年 {m.month} 月丰富薪酬战报</span>
                  <span className="rounded-full bg-emerald-500/20 px-2 py-0.5 text-[10px] text-emerald-300">
                    15号月度总结
                  </span>
                </div>
                <div className="mt-0.5 text-[11px] text-zinc-400">
                  上月辛苦了！来看看你每一小时的汗水换来了多少收获
                </div>
              </div>
            </div>
            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={() => setHideAmount((v) => !v)}
                title={hideAmount ? '显示金额' : '脱敏隐藏'}
                className="rounded-lg p-1.5 text-zinc-400 transition hover:bg-white/10 hover:text-white"
              >
                {hideAmount ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
              </button>
              <button
                type="button"
                onClick={handleClose}
                title="关闭"
                className="rounded-lg p-1.5 text-zinc-400 transition hover:bg-white/10 hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
          </div>

          {/* Hero Total */}
          <div className="mt-4 rounded-2xl border border-white/10 bg-black/30 p-4">
            <div className="flex items-baseline justify-between">
              <span className="text-xs text-zinc-400">上月总计预估收获</span>
              <span className="text-[11px] text-emerald-300">
                日均 {hideAmount ? '¥ ••••' : formatYuan(m.avgDailyEarnedCents)}
              </span>
            </div>
            <div className="tabular-money mt-1 text-3xl font-bold tracking-tight text-white">
              {hideAmount ? '¥ ••••••' : formatYuan(m.grandTotalEarnedCents)}
            </div>

            {/* Target Progress Bar */}
            <div className="mt-3 space-y-1">
              <div className="flex items-center justify-between text-[11px]">
                <span className="text-zinc-400">
                  较参考月薪基准（{hideAmount ? '¥••••' : formatYuan(m.targetMonthlyCents)}）
                </span>
                <span className="tabular-money font-semibold text-emerald-300">
                  达成 {m.completionPercent.toFixed(1)}%
                </span>
              </div>
              <div className="h-2 w-full overflow-hidden rounded-full bg-white/10">
                <div
                  className="h-full rounded-full bg-gradient-to-r from-emerald-400 to-teal-300 transition-all"
                  style={{ width: `${progress}%` }}
                />
              </div>
            </div>
          </div>

          {/* Rich Breakdown Grid */}
          <div className="mt-3 grid grid-cols-2 gap-2.5 text-xs">
            <div className="rounded-xl border border-white/8 bg-white/4 p-3">
              <div className="text-[11px] text-zinc-400">出勤与常规工时</div>
              <div className="tabular-money mt-1 text-sm font-semibold text-white">
                {m.totalWorkDays} 天 · {(m.totalWorkSecs / 3600).toFixed(1)} 小时
              </div>
              <div className="tabular-money mt-0.5 text-[11px] text-zinc-400">
                底薪估算 {hideAmount ? '¥••••' : formatYuan(m.totalBaseEarnedCents)}
              </div>
            </div>

            <div className="rounded-xl border border-amber-400/20 bg-amber-500/10 p-3">
              <div className="text-[11px] text-amber-200/80">加班战果</div>
              <div className="tabular-money mt-1 text-sm font-semibold text-amber-200">
                {hideAmount ? '¥••••' : `+${formatYuan(m.totalOvertimeEarnedCents)}`}
              </div>
              <div className="tabular-money mt-0.5 text-[11px] text-amber-200/70">
                {m.totalOvertimeSessions} 次 · {(m.totalOvertimeSecs / 3600).toFixed(1)} 小时
              </div>
            </div>

            <div className="rounded-xl border border-white/8 bg-white/4 p-3">
              <div className="text-[11px] text-zinc-400">奖金 / 补贴与扣款</div>
              <div className="tabular-money mt-1 text-sm font-semibold text-emerald-300">
                {hideAmount ? '¥••••' : `+${formatYuan(m.ledgerBonusCents)}`}
              </div>
              <div className="tabular-money mt-0.5 text-[11px] text-rose-300/80">
                扣款 {hideAmount ? '¥••' : formatYuan(m.ledgerDeductionCents)}
              </div>
            </div>

            <div className="rounded-xl border border-sky-400/20 bg-sky-500/10 p-3">
              <div className="flex items-center gap-1 text-[11px] text-sky-200/80">
                <Coffee className="h-3 w-3" />
                <span>带薪摸鱼回血</span>
              </div>
              <div className="tabular-money mt-1 text-sm font-semibold text-sky-200">
                {hideAmount ? '¥••••' : formatYuan(m.totalSlackCents)}
              </div>
              <div className="tabular-money mt-0.5 text-[11px] text-sky-200/70">
                累计 {formatDurationZh(m.totalSlackSecs)}
              </div>
            </div>
          </div>
        </div>

        {/* Footer Actions */}
        <div className="mt-4 flex items-center justify-between gap-2">
          <button
            type="button"
            onClick={() => {
              void navigator.clipboard.writeText(m.shareText);
              setCopied(true);
              window.setTimeout(() => setCopied(false), 2000);
            }}
            className="flex flex-1 items-center justify-center gap-1.5 rounded-xl border border-white/12 bg-white/8 px-3 py-2 text-xs font-medium text-zinc-100 transition hover:bg-white/14"
          >
            {copied ? <Check className="h-3.5 w-3.5 text-emerald-300" /> : <Copy className="h-3.5 w-3.5" />}
            <span>{copied ? '已复制战报文本' : '一键复制战报'}</span>
          </button>
          <button
            type="button"
            onClick={handleClose}
            className="rounded-xl bg-emerald-500/25 px-5 py-2 text-xs font-medium text-emerald-200 ring-1 ring-emerald-400/30 transition hover:bg-emerald-500/35"
          >
            开心收下
          </button>
        </div>
      </div>
    );
  }

  // --- Daily Off-Duty Summary OR Standalone Overtime Summary ---
  const rec = payload.daily;
  const isOvertime = payload.kind === 'overtime';

  return (
    <div
      data-tauri-drag-region
      className={`flex h-screen w-screen flex-col justify-between overflow-hidden rounded-2xl border p-5 text-zinc-100 shadow-2xl backdrop-blur-xl ${
        isOvertime
          ? 'border-amber-400/30 bg-gradient-to-br from-zinc-900/96 via-zinc-950/96 to-amber-950/75'
          : 'border-emerald-400/25 bg-gradient-to-br from-zinc-900/96 via-zinc-950/96 to-emerald-950/80'
      }`}
    >
      <div>
        <div className="flex items-start justify-between">
          <div className="flex items-center gap-2.5">
            <div
              className={`flex h-9 w-9 items-center justify-center rounded-xl ring-1 ${
                isOvertime
                  ? 'bg-amber-500/20 text-amber-300 ring-amber-400/30'
                  : 'bg-emerald-500/20 text-emerald-300 ring-emerald-400/30'
              }`}
            >
              {isOvertime ? <Moon className="h-4 w-4" /> : <Sun className="h-4 w-4" />}
            </div>
            <div>
              <div className="text-sm font-semibold text-white">
                {isOvertime ? '加班战果总结' : '今日下班总结'}
              </div>
              <div className="mt-0.5 text-[11px] text-zinc-400">
                {rec?.dateStr ?? ''} · {isOvertime ? (rec?.overtimeLabel ?? '本次加班') : '辛苦一天，好好休息'}
              </div>
            </div>
          </div>

          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={() => setHideAmount((v) => !v)}
              title={hideAmount ? '显示金额' : '脱敏隐藏'}
              className="rounded-lg p-1.5 text-zinc-400 transition hover:bg-white/10 hover:text-white"
            >
              {hideAmount ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
            </button>
            <button
              type="button"
              onClick={handleClose}
              title="关闭"
              className="rounded-lg p-1.5 text-zinc-400 transition hover:bg-white/10 hover:text-white"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Core Stats (Concise Daily / Overtime) */}
        <div className="mt-4 grid grid-cols-2 gap-3">
          <div className="rounded-xl border border-white/10 bg-black/30 p-3.5">
            <div className="flex items-center gap-1.5 text-[11px] text-zinc-400">
              <Clock className="h-3.5 w-3.5" />
              <span>{isOvertime ? '本次加班时长' : '今日上班时长'}</span>
            </div>
            <div className="tabular-money mt-1.5 text-lg font-bold text-white">
              {formatDurationZh(rec?.durationSecs ?? 0)}
            </div>
          </div>

          <div
            className={`rounded-xl border p-3.5 ${
              isOvertime
                ? 'border-amber-400/25 bg-amber-500/12'
                : 'border-emerald-400/25 bg-emerald-500/12'
            }`}
          >
            <div className="flex items-center gap-1.5 text-[11px] text-zinc-300">
              <Sparkles className="h-3.5 w-3.5" />
              <span>{isOvertime ? '本次加班赚到' : '今日已赚'}</span>
            </div>
            <div
              className={`tabular-money mt-1.5 text-lg font-bold ${
                isOvertime ? 'text-amber-200' : 'text-emerald-200'
              }`}
            >
              {hideAmount ? '¥ ••••' : formatYuan(rec?.earnedCents ?? 0)}
            </div>
          </div>
        </div>

        {/* Extra single-line context */}
        {isOvertime && rec?.rateMultiplier ? (
          <div className="mt-3 flex items-center justify-between rounded-xl border border-white/8 bg-white/4 px-3.5 py-2 text-xs text-zinc-300">
            <span>加班计薪倍率</span>
            <span className="tabular-money font-semibold text-amber-300">
              {rec.rateMultiplier.toFixed(1)}x
            </span>
          </div>
        ) : !isOvertime && (rec?.slackSecs ?? 0) > 0 ? (
          <div className="mt-3 flex items-center justify-between rounded-xl border border-sky-400/20 bg-sky-500/10 px-3.5 py-2 text-xs text-sky-200">
            <span className="flex items-center gap-1.5">
              <Coffee className="h-3.5 w-3.5" />
              <span>其中带薪摸鱼 {formatDurationZh(rec?.slackSecs ?? 0)}</span>
            </span>
            <span className="tabular-money font-semibold">
              {hideAmount ? '¥ ••••' : formatYuan(rec?.slackCents ?? 0)}
            </span>
          </div>
        ) : (
          <div className="mt-3 rounded-xl border border-white/6 bg-white/4 px-3.5 py-2 text-[11px] text-zinc-400">
            已自动存入本地考勤记录，每月 15 号将为你生成上月丰富战报。
          </div>
        )}
      </div>

      <div className="mt-4 flex justify-end">
        <button
          type="button"
          onClick={handleClose}
          className={`w-full rounded-xl py-2 text-xs font-medium transition ${
            isOvertime
              ? 'bg-amber-500/25 text-amber-200 ring-1 ring-amber-400/30 hover:bg-amber-500/35'
              : 'bg-emerald-500/25 text-emerald-200 ring-1 ring-emerald-400/30 hover:bg-emerald-500/35'
          }`}
        >
          {isOvertime ? '加班辛苦了，收下战果' : '下班啦，明天见'}
        </button>
      </div>
    </div>
  );
}

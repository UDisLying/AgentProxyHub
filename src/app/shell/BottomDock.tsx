import {
  ArrowDown,
  ArrowUp,
  Check,
  CheckCircle2,
  CircleStop,
  Copy,
  Globe,
  Loader2,
  Play,
  Square,
  Stethoscope,
  Terminal,
} from "lucide-react";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { getMonitorSnapshot, subscribeMonitorStore } from "../../features/monitor/store";
import type { CoreStatus } from "../../features/core/api";
import {
  dangerBtn,
  formatRate,
  primaryBtn,
  secondaryBtn,
  type NavView,
  type SettingsSection,
} from "../../shared/ui";

export interface BottomDockProps {
  status?: CoreStatus;
  activeNode: string | null;
  runningAgentsCount: number;
  pending?: "start" | "stop" | "testing" | "savingSettings";
  onToggleCore: () => void;
  onRunSelfTest: () => void;
  onNavigate: (view: NavView, section?: SettingsSection) => void;
}

function formatRateNbsp(bytesPerSec: number): string {
  return formatRate(bytesPerSec).replace(/ /g, "\u00A0");
}

export default function BottomDock({
  status,
  activeNode,
  runningAgentsCount,
  pending,
  onToggleCore,
  onRunSelfTest,
  onNavigate,
}: BottomDockProps) {
  const monitor = useSyncExternalStore(subscribeMonitorStore, getMonitorSnapshot);
  const [copied, setCopied] = useState(false);
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
    };
  }, []);

  const running = status?.running === true;
  const starting = status?.starting === true || pending === "start";
  const stopping = pending === "stop";
  const busy = starting || stopping;
  const mixedAddress = status?.mixedPort ? `127.0.0.1:${status.mixedPort}` : "";

  const latestSample = monitor.samples[monitor.samples.length - 1];
  const trafficOnline = running && Boolean(monitor.streams.traffic);
  const upText = formatRateNbsp(latestSample?.up ?? 0);
  const downText = formatRateNbsp(latestSample?.down ?? 0);

  async function handleCopy() {
    if (!mixedAddress) return;
    try {
      await navigator.clipboard.writeText(mixedAddress);
      setCopied(true);
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
      timerRef.current = window.setTimeout(() => {
        setCopied(false);
        timerRef.current = null;
      }, 1600);
    } catch {
      // Clipboard API may be unavailable in restricted contexts.
    }
  }

  let statusBadgeClass = "aph-badge aph-badge-neutral";
  let statusText = "待连接";
  let statusIcon = <Square size={10} strokeWidth={2.2} aria-hidden="true" />;

  if (starting) {
    statusBadgeClass = "aph-badge aph-badge-warning";
    statusText = "正在启动";
    statusIcon = (
      <Loader2
        size={11}
        className="animate-spin motion-reduce:animate-none"
        aria-hidden="true"
      />
    );
  } else if (stopping) {
    statusBadgeClass = "aph-badge aph-badge-warning";
    statusText = "正在停止";
    statusIcon = (
      <Loader2
        size={11}
        className="animate-spin motion-reduce:animate-none"
        aria-hidden="true"
      />
    );
  } else if (running) {
    statusBadgeClass = "aph-badge aph-badge-success";
    statusText = "运行中";
    statusIcon = <CheckCircle2 size={12} strokeWidth={2.1} aria-hidden="true" />;
  } else if (status) {
    statusBadgeClass = "aph-badge aph-badge-neutral";
    statusText = "已停止";
    statusIcon = <Square size={10} strokeWidth={2.2} aria-hidden="true" />;
  }

  const selfTestLabel = pending === "testing" ? "自检中" : "链路自检";

  return (
    <footer aria-label="主控操作坞" className="aph-dock">
      {/* Left: core primary action + dual-encoded status + PID */}
      <div className="flex shrink-0 items-center gap-2">
        <button
          type="button"
          className={`${running ? dangerBtn : primaryBtn} aph-btn-sm shrink-0 whitespace-nowrap`}
          disabled={!status || !!pending || status.starting}
          onClick={onToggleCore}
        >
          {busy ? (
            <Loader2
              size={12}
              className="shrink-0 animate-spin motion-reduce:animate-none"
              aria-hidden="true"
            />
          ) : running ? (
            <CircleStop size={12} strokeWidth={2} className="shrink-0" aria-hidden="true" />
          ) : (
            <Play size={12} strokeWidth={2} className="shrink-0" aria-hidden="true" />
          )}
          <span>{running ? "停止内核" : "启动内核"}</span>
        </button>

        <span className={statusBadgeClass} role="status">
          {statusIcon}
          <span>{statusText}</span>
        </span>

        {running && status?.pid !== null && status?.pid !== undefined && (
          <span className="hidden font-mono text-[11px] text-muted tabular-nums min-[640px]:inline">
            PID{"\u00A0"}
            {status.pid}
          </span>
        )}
      </div>

      {/* Center: copyable proxy endpoint + active node chip + live rates */}
      <div className="flex min-w-0 flex-1 items-center justify-center gap-2">
        {mixedAddress ? (
          <button
            type="button"
            className="aph-btn-ghost aph-btn-sm shrink-0 whitespace-nowrap border border-line bg-[var(--bg-canvas)] font-mono text-ink hover:border-line-strong tabular-nums"
            title={copied ? `已复制 ${mixedAddress}` : `点击复制混合代理地址 ${mixedAddress}`}
            aria-label={copied ? `已复制 ${mixedAddress}` : `复制 ${mixedAddress}`}
            onClick={() => void handleCopy()}
          >
            {copied ? (
              <Check
                size={12}
                className="shrink-0 text-[var(--status-success)]"
                aria-hidden="true"
              />
            ) : (
              <Copy size={11} className="shrink-0 text-muted" aria-hidden="true" />
            )}
            <span className="whitespace-nowrap">{mixedAddress}</span>
          </button>
        ) : (
          <span className="shrink-0 whitespace-nowrap font-mono text-muted tabular-nums">
            127.0.0.1:—
          </span>
        )}

        {activeNode && (
          <button
            type="button"
            className="aph-btn-ghost aph-btn-sm aph-dock-node hidden min-w-0 max-w-[168px] border border-line-subtle bg-[var(--surface-control)] text-ink hover:border-line-strong min-[640px]:inline-flex"
            title={`当前出口节点：${activeNode}（点击切换）`}
            onClick={() => onNavigate("nodes")}
          >
            <Globe size={11} className="shrink-0 text-accent" aria-hidden="true" />
            <span className="truncate">{activeNode}</span>
          </button>
        )}

        {trafficOnline && (
          <span
            className="hidden shrink-0 items-center gap-2 font-mono text-[11px] text-muted tabular-nums min-[860px]:inline-flex"
            aria-label={`实时速率 上传 ${upText} 下载 ${downText}`}
          >
            <span className="inline-flex items-center gap-0.5 text-accent">
              <ArrowUp size={11} strokeWidth={2} aria-hidden="true" />
              <span>{upText}</span>
            </span>
            <span className="inline-flex items-center gap-0.5 text-[var(--status-success)]">
              <ArrowDown size={11} strokeWidth={2} aria-hidden="true" />
              <span>{downText}</span>
            </span>
          </span>
        )}
      </div>

      {/* Right: self-test shortcut + running agents badge */}
      <div className="flex shrink-0 items-center gap-1.5">
        <button
          type="button"
          className={`${secondaryBtn} aph-btn-sm shrink-0 whitespace-nowrap`}
          disabled={!running || !!pending}
          onClick={onRunSelfTest}
          title="执行链路自检"
          aria-label={selfTestLabel}
        >
          {pending === "testing" ? (
            <Loader2
              size={12}
              className="shrink-0 animate-spin motion-reduce:animate-none"
              aria-hidden="true"
            />
          ) : (
            <Stethoscope size={12} strokeWidth={1.9} className="shrink-0" aria-hidden="true" />
          )}
          <span className="hidden min-[460px]:inline">{selfTestLabel}</span>
        </button>

        <button
          type="button"
          className={`aph-badge shrink-0 cursor-pointer whitespace-nowrap transition-colors hover:border-line-strong tabular-nums ${
            runningAgentsCount > 0 ? "aph-badge-success" : "aph-badge-neutral"
          }`}
          title="查看托管应用"
          onClick={() => onNavigate("agents")}
        >
          <Terminal size={11} strokeWidth={2} aria-hidden="true" />
          <span>{runningAgentsCount}{"\u00A0"}应用</span>
        </button>
      </div>
    </footer>
  );
}

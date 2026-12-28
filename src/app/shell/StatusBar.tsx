import { useSyncExternalStore } from "react";
import { ArrowDown, ArrowUp, CheckCircle2, Loader2, ShieldCheck, Square } from "lucide-react";
import { getMonitorSnapshot, subscribeMonitorStore } from "../../features/monitor/store";
import type { CoreStatus } from "../../features/core/api";
import type { RoutingMode } from "../../features/settings/api";
import type { UiThemePreset } from "../appearance";
import { formatRate } from "../../shared/ui";

export interface StatusBarProps {
  uiPreset: UiThemePreset;
  status?: CoreStatus;
  activeNode: string | null;
  routingMode: RoutingMode;
  runningAgentsCount: number;
  currentVersion?: string;
}

function formatRateNbsp(bytesPerSec: number): string {
  return formatRate(bytesPerSec).replace(/ /g, "\u00A0");
}

export default function StatusBar({
  uiPreset,
  status,
  activeNode,
  routingMode,
  runningAgentsCount,
  currentVersion,
}: StatusBarProps) {
  const monitor = useSyncExternalStore(subscribeMonitorStore, getMonitorSnapshot);
  const latestSample = monitor.samples[monitor.samples.length - 1];
  const trafficOnline = Boolean(monitor.streams.traffic && status?.running);
  const modeLabel = routingMode === "global" ? "全局代理" : "绕过大陆";
  const upText = formatRateNbsp(latestSample?.up ?? 0);
  const downText = formatRateNbsp(latestSample?.down ?? 0);

  const isStarting = Boolean(status?.starting);
  const isRunning = Boolean(status?.running);

  let stateText = "待连接";
  let stateClass = "text-muted";
  let stateIcon = <Square size={9} strokeWidth={2.2} aria-hidden="true" />;
  if (isStarting) {
    stateText = "启动中";
    stateClass = "text-[var(--status-warning)]";
    stateIcon = (
      <Loader2
        size={11}
        className="animate-spin motion-reduce:animate-none"
        aria-hidden="true"
      />
    );
  } else if (isRunning) {
    stateText = "运行中";
    stateClass = "text-[var(--status-success)]";
    stateIcon = <CheckCircle2 size={11} strokeWidth={2.1} aria-hidden="true" />;
  } else if (status) {
    stateText = "已停止";
    stateClass = "text-muted";
    stateIcon = <Square size={9} strokeWidth={2.2} aria-hidden="true" />;
  }

  const barClass =
    uiPreset === "glass-island"
      ? "aph-statusbar aph-glass-statusbar"
      : "aph-statusbar";

  return (
    <footer className={barClass}>
      <div className="flex min-w-0 items-center gap-2.5">
        <span className={`inline-flex shrink-0 items-center gap-1 font-medium ${stateClass}`}>
          {stateIcon}
          <span>{stateText}</span>
        </span>

        <span className="shrink-0 font-mono text-ink tabular-nums">
          127.0.0.1:{status?.mixedPort ?? "—"}
        </span>

        <span className="hidden shrink-0 text-muted min-[560px]:inline">{modeLabel}</span>

        {activeNode && (
          <span
            className="hidden min-w-0 items-center gap-1.5 text-muted min-[680px]:inline-flex"
            title={`当前节点：${activeNode}`}
          >
            <span aria-hidden="true">·</span>
            <span className="max-w-[180px] truncate text-ink">{activeNode}</span>
          </span>
        )}
      </div>

      <div className="flex shrink-0 items-center gap-2.5">
        {trafficOnline && (
          <span
            className="hidden items-center gap-2 font-mono text-muted tabular-nums min-[600px]:inline-flex"
            aria-label={`实时速率 上传 ${upText} 下载 ${downText}`}
          >
            <span className="inline-flex items-center gap-0.5 text-ink">
              <ArrowUp size={10} strokeWidth={2.2} className="text-accent" aria-hidden="true" />
              <span>{upText}</span>
            </span>
            <span className="inline-flex items-center gap-0.5 text-ink">
              <ArrowDown
                size={10}
                strokeWidth={2.2}
                className="text-[var(--status-success)]"
                aria-hidden="true"
              />
              <span>{downText}</span>
            </span>
          </span>
        )}

        <span
          className={`shrink-0 tabular-nums ${runningAgentsCount > 0 ? "text-ink" : "text-muted"}`}
        >
          应用{"\u00A0"}
          {runningAgentsCount}
          {"\u00A0"}个
        </span>

        <span className="hidden shrink-0 items-center gap-1 text-muted min-[820px]:inline-flex">
          <ShieldCheck
            size={11}
            strokeWidth={1.9}
            className="text-[var(--status-success)]"
            aria-hidden="true"
          />
          <span>回环安全 · TUN{"\u00A0"}关</span>
        </span>

        {currentVersion && (
          <span className="hidden shrink-0 font-mono text-muted tabular-nums min-[500px]:inline">
            v{currentVersion}
          </span>
        )}
      </div>
    </footer>
  );
}

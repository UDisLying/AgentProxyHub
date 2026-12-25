import { useSyncExternalStore } from "react";
import { ArrowDown, ArrowUp, ShieldCheck } from "lucide-react";
import { getMonitorSnapshot, subscribeMonitorStore } from "../api/monitorStore";
import type { CoreStatus } from "../api/tauri";
import { formatRate } from "./ui";

export interface StatusBarProps {
  status?: CoreStatus;
  activeNode: string | null;
  runningAgentsCount: number;
  currentVersion?: string;
}

export default function StatusBar({
  status,
  activeNode,
  runningAgentsCount,
  currentVersion,
}: StatusBarProps) {
  const monitor = useSyncExternalStore(subscribeMonitorStore, getMonitorSnapshot);
  const latestSample = monitor.samples[monitor.samples.length - 1];
  const trafficOnline = Boolean(monitor.streams.traffic);

  let dotClass = "aph-dot aph-dot-stopped";
  let stateText = "待连接";
  if (status?.starting) {
    dotClass = "aph-dot aph-dot-starting";
    stateText = "启动中";
  } else if (status?.running) {
    dotClass = "aph-dot aph-dot-running";
    stateText = "运行中";
  } else if (status) {
    dotClass = "aph-dot aph-dot-stopped";
    stateText = "已停止";
  }

  return (
    <footer className="aph-statusbar">
      <div className="flex items-center gap-3 min-w-0">
        <span className="inline-flex items-center gap-1.5 shrink-0">
          <span className={dotClass} aria-hidden="true" />
          <span className="text-ink font-medium">mihomo</span>
          <span className="text-tertiary">{stateText}</span>
        </span>

        <span className="font-mono text-tertiary shrink-0">
          127.0.0.1:{status?.mixedPort ?? "—"}
        </span>

        {activeNode && (
          <span
            className="hidden sm:inline-flex items-center gap-1.5 min-w-0 text-tertiary"
            title={`当前节点：${activeNode}`}
          >
            <span aria-hidden="true">·</span>
            <span className="truncate max-w-[180px] text-ink">{activeNode}</span>
          </span>
        )}
      </div>

      <div className="flex items-center gap-3 shrink-0">
        {trafficOnline && (
          <span
            className="hidden sm:inline-flex items-center gap-2 font-mono text-tertiary"
            aria-label={`实时速率 上传 ${formatRate(latestSample?.up ?? 0)} 下载 ${formatRate(latestSample?.down ?? 0)}`}
          >
            <span className="inline-flex items-center gap-0.5">
              <ArrowUp size={11} strokeWidth={2} aria-hidden="true" />
              <span>{formatRate(latestSample?.up ?? 0)}</span>
            </span>
            <span className="inline-flex items-center gap-0.5">
              <ArrowDown size={11} strokeWidth={2} aria-hidden="true" />
              <span>{formatRate(latestSample?.down ?? 0)}</span>
            </span>
          </span>
        )}

        <span className={runningAgentsCount > 0 ? "text-ink" : "text-tertiary"}>
          运行应用 {runningAgentsCount}
        </span>

        <span className="hidden min-[760px]:inline-flex items-center gap-1 text-tertiary">
          <ShieldCheck size={12} strokeWidth={1.9} aria-hidden="true" />
          <span>回环安全 · TUN 关</span>
        </span>

        {currentVersion && (
          <span className="font-mono text-tertiary">v{currentVersion}</span>
        )}
      </div>
    </footer>
  );
}

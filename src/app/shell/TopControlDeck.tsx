import { useEffect, useRef, useState } from "react";
import {
  Activity,
  Check,
  CheckCircle2,
  Copy,
  Globe,
  LayoutDashboard,
  Loader2,
  Power,
  Settings2,
  Square,
  Stethoscope,
  Terminal,
  type LucideIcon,
} from "lucide-react";
import type { CoreStatus } from "../../features/core/api";
import type { NavView } from "../../shared/ui";

export interface TopControlDeckProps {
  view: NavView;
  onSelectView: (view: NavView) => void;
  runningAgentsCount: number;
  hasVisibleUpdate: boolean;
  status?: CoreStatus;
  activeNode: string | null;
  pending?: "start" | "stop" | "testing" | "savingSettings";
  onToggleCore: () => void;
  onRunSelfTest: () => void;
}

interface NavItem {
  id: NavView;
  label: string;
  icon: LucideIcon;
}

const NAV_ITEMS: readonly NavItem[] = [
  { id: "overview", label: "概览", icon: LayoutDashboard },
  { id: "nodes", label: "节点", icon: Globe },
  { id: "agents", label: "应用", icon: Terminal },
  { id: "logs", label: "监控", icon: Activity },
  { id: "settings", label: "设置", icon: Settings2 },
];

export default function TopControlDeck({
  view,
  onSelectView,
  runningAgentsCount,
  hasVisibleUpdate,
  status,
  activeNode,
  pending,
  onToggleCore,
  onRunSelfTest,
}: TopControlDeckProps) {
  const [copied, setCopied] = useState(false);
  const copyTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const isRunning = status?.running === true;
  const isStarting = pending === "start" || status?.starting === true;
  const isStopping = pending === "stop";
  const isCoreBusy = isStarting || isStopping;
  const isTesting = pending === "testing";
  const mixedAddress = status?.mixedPort ? `127.0.0.1:${status.mixedPort}` : "";

  let statusBadgeClass = "aph-badge aph-badge-neutral";
  let statusLabel = "待连接";
  let statusIcon = <Square size={10} aria-hidden="true" />;
  if (isStarting) {
    statusBadgeClass = "aph-badge aph-badge-warning";
    statusLabel = "正在启动";
    statusIcon = (
      <Loader2
        size={11}
        className="animate-spin motion-reduce:animate-none"
        aria-hidden="true"
      />
    );
  } else if (isStopping) {
    statusBadgeClass = "aph-badge aph-badge-warning";
    statusLabel = "正在停止";
    statusIcon = (
      <Loader2
        size={11}
        className="animate-spin motion-reduce:animate-none"
        aria-hidden="true"
      />
    );
  } else if (isRunning) {
    statusBadgeClass = "aph-badge aph-badge-success";
    statusLabel = "运行中";
    statusIcon = <CheckCircle2 size={12} aria-hidden="true" />;
  } else if (status) {
    statusBadgeClass = "aph-badge aph-badge-neutral";
    statusLabel = "已停止";
    statusIcon = <Square size={10} aria-hidden="true" />;
  }

  async function handleCopyPort() {
    if (!mixedAddress) return;
    try {
      await navigator.clipboard.writeText(mixedAddress);
      setCopied(true);
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        setCopied(false);
        copyTimerRef.current = null;
      }, 1600);
    } catch {
      // Clipboard API may be unavailable in restricted contexts.
    }
  }

  return (
    <div className="aph-topbar-deck">
      <nav aria-label="主导航" className="aph-deck-nav">
        {NAV_ITEMS.map(({ id, label, icon: Icon }) => (
          <button
            key={id}
            type="button"
            data-nav={id}
            className="aph-deck-tab"
            aria-current={view === id ? "page" : undefined}
            onClick={() => onSelectView(id)}
          >
            <Icon
              size={14}
              strokeWidth={1.85}
              className="shrink-0"
              aria-hidden="true"
            />
            <span>{label}</span>
            {id === "agents" && runningAgentsCount > 0 && (
              <span className="aph-badge aph-badge-success ml-0.5 px-1.5 py-0 text-[11px] tabular-nums">
                {runningAgentsCount}
              </span>
            )}
            {id === "settings" && hasVisibleUpdate && (
              <>
                <span className="aph-dot aph-dot-accent ml-0.5" aria-hidden="true" />
                <span className="sr-only">（有可用更新）</span>
              </>
            )}
          </button>
        ))}
      </nav>

      <div className="aph-deck-controls" role="region" aria-label="常驻代理控制带">
        <span className={statusBadgeClass} role="status">
          {statusIcon}
          <span>{statusLabel}</span>
        </span>

        <button
          type="button"
          className="aph-deck-port shrink-0 whitespace-nowrap font-mono tabular-nums"
          disabled={!mixedAddress}
          title={
            copied
              ? `已复制代理地址 ${mixedAddress}`
              : mixedAddress
                ? `点击复制代理地址 ${mixedAddress}`
                : "混合代理端口未就绪"
          }
          onClick={() => void handleCopyPort()}
        >
          <span className="whitespace-nowrap">{mixedAddress || "127.0.0.1:—"}</span>
          {copied ? (
            <Check
              size={11}
              className="shrink-0 text-[var(--status-success)]"
              aria-hidden="true"
            />
          ) : (
            <Copy size={11} className="shrink-0 text-muted" aria-hidden="true" />
          )}
        </button>

        {activeNode && (
          <button
            type="button"
            className="aph-deck-node"
            title={`当前出口节点：${activeNode}（点击切换）`}
            onClick={() => onSelectView("nodes")}
          >
            <Globe size={11} className="shrink-0 text-accent" aria-hidden="true" />
            <span className="truncate">{activeNode}</span>
          </button>
        )}

        <button
          type="button"
          className="aph-btn-secondary aph-btn-sm shrink-0 whitespace-nowrap"
          disabled={!isRunning || !!pending}
          onClick={onRunSelfTest}
          title="执行本地代理链路自检"
        >
          {isTesting ? (
            <Loader2
              size={12}
              className="shrink-0 animate-spin motion-reduce:animate-none"
              aria-hidden="true"
            />
          ) : (
            <Stethoscope size={12} className="shrink-0" aria-hidden="true" />
          )}
          <span className="aph-deck-label-full">{isTesting ? "自检中…" : "链路自检"}</span>
          <span className="aph-deck-label-short">{isTesting ? "自检…" : "自检"}</span>
        </button>

        <button
          type="button"
          className={`${isRunning ? "aph-btn-danger" : "aph-btn-primary"} aph-btn-sm shrink-0 whitespace-nowrap`}
          disabled={!status || isCoreBusy || pending === "testing" || pending === "savingSettings"}
          onClick={onToggleCore}
        >
          {isCoreBusy ? (
            <Loader2
              size={12}
              className="shrink-0 animate-spin motion-reduce:animate-none"
              aria-hidden="true"
            />
          ) : (
            <Power size={12} strokeWidth={2} className="shrink-0" aria-hidden="true" />
          )}
          <span className="aph-deck-label-full">
            {isStarting ? "正在启动" : isStopping ? "正在停止" : isRunning ? "停止内核" : "启动内核"}
          </span>
          <span className="aph-deck-label-short">
            {isStarting ? "启动中" : isStopping ? "停止中" : isRunning ? "停止" : "启动"}
          </span>
        </button>
      </div>
    </div>
  );
}

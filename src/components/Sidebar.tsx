import {
  Activity,
  Globe,
  LayoutDashboard,
  Loader2,
  Power,
  Settings2,
  Terminal,
  type LucideIcon,
} from "lucide-react";
import type { CoreStatus } from "../api/tauri";
import { primaryBtn, secondaryBtn, type NavView } from "./ui";

export interface SidebarProps {
  view: NavView;
  onSelectView: (view: NavView) => void;
  runningAgentsCount: number;
  hasVisibleUpdate: boolean;
  status?: CoreStatus;
  pending?: "start" | "stop" | "testing" | "savingSettings";
  onToggleCore: () => void;
  className?: string;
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
  { id: "settings", label: "设置与外观", icon: Settings2 },
];

export default function Sidebar({
  view,
  onSelectView,
  runningAgentsCount,
  hasVisibleUpdate,
  status,
  pending,
  onToggleCore,
  className,
}: SidebarProps) {
  const isBusy = pending === "start" || pending === "stop" || Boolean(status?.starting);
  const isRunning = Boolean(status?.running);

  let dotClass = "aph-dot aph-dot-stopped";
  let stateLabel = "待连接";
  if (pending === "start" || status?.starting) {
    dotClass = "aph-dot aph-dot-starting";
    stateLabel = "正在启动";
  } else if (pending === "stop") {
    dotClass = "aph-dot aph-dot-starting";
    stateLabel = "正在停止";
  } else if (status?.running) {
    dotClass = "aph-dot aph-dot-running";
    stateLabel = "运行中";
  } else if (status) {
    dotClass = "aph-dot aph-dot-stopped";
    stateLabel = "已停止";
  }

  const asideClass = className ? `aph-island aph-sidebar ${className}` : "aph-island aph-sidebar";

  return (
    <aside aria-label="主导航侧栏" className={asideClass}>
      <nav aria-label="主导航" className="flex flex-col gap-1">
        {NAV_ITEMS.map(({ id, label, icon: Icon }) => (
          <button
            key={id}
            type="button"
            className="aph-nav-item"
            aria-current={view === id ? "page" : undefined}
            onClick={() => onSelectView(id)}
          >
            <Icon size={16} strokeWidth={1.85} className="aph-nav-icon shrink-0" aria-hidden="true" />
            <span className="truncate">{label}</span>

            {id === "agents" && runningAgentsCount > 0 && (
              <span className="aph-badge aph-badge-success ml-auto">
                {runningAgentsCount}
              </span>
            )}

            {id === "settings" && hasVisibleUpdate && (
              <span
                className="aph-dot aph-dot-accent ml-auto"
                aria-label="有可用更新"
              />
            )}
          </button>
        ))}
      </nav>

      <section aria-label="mihomo 内核控制" className="aph-card-inset p-3 mt-auto flex flex-col gap-2.5">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <span className={dotClass} aria-hidden="true" />
            <span className="text-xs font-semibold text-ink truncate">mihomo 内核</span>
          </div>
          <span className="text-xs text-muted shrink-0">{stateLabel}</span>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-0.5 font-mono text-[11px] text-tertiary">
          <span className="whitespace-nowrap">127.0.0.1:{status?.mixedPort ?? "—"}</span>
          {status?.running && status.pid !== null && (
            <span className="shrink-0">PID {status.pid}</span>
          )}
        </div>

        <button
          type="button"
          className={`${isRunning ? secondaryBtn : primaryBtn} w-full min-h-8 text-xs`}
          disabled={!status || isBusy}
          onClick={onToggleCore}
        >
          {isBusy ? (
            <Loader2 size={13} className="animate-spin shrink-0" aria-hidden="true" />
          ) : (
            <Power size={13} strokeWidth={2} className="shrink-0" aria-hidden="true" />
          )}
          <span>{isRunning ? "停止内核" : "启动内核"}</span>
        </button>
      </section>
    </aside>
  );
}

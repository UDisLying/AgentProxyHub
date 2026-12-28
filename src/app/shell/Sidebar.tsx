import {
  Activity,
  CheckCircle2,
  Globe,
  LayoutDashboard,
  Loader2,
  Power,
  Settings2,
  Square,
  Terminal,
  type LucideIcon,
} from "lucide-react";
import type { CoreStatus } from "../../features/core/api";
import { primaryBtn, secondaryBtn, type NavView } from "../../shared/ui";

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
  const isStarting = pending === "start" || Boolean(status?.starting);
  const isStopping = pending === "stop";
  const isBusy = isStarting || isStopping;
  const isRunning = Boolean(status?.running);

  let stateLabel = "待连接";
  let stateClass = "text-muted";
  let stateIcon = <Square size={10} strokeWidth={2.2} aria-hidden="true" />;
  if (isStarting) {
    stateLabel = "正在启动";
    stateClass = "text-[var(--status-warning)]";
    stateIcon = (
      <Loader2
        size={11}
        className="animate-spin motion-reduce:animate-none"
        aria-hidden="true"
      />
    );
  } else if (isStopping) {
    stateLabel = "正在停止";
    stateClass = "text-[var(--status-warning)]";
    stateIcon = (
      <Loader2
        size={11}
        className="animate-spin motion-reduce:animate-none"
        aria-hidden="true"
      />
    );
  } else if (isRunning) {
    stateLabel = "运行中";
    stateClass = "text-[var(--status-success)]";
    stateIcon = <CheckCircle2 size={12} strokeWidth={2.1} aria-hidden="true" />;
  } else if (status) {
    stateLabel = "已停止";
    stateClass = "text-muted";
    stateIcon = <Square size={10} strokeWidth={2.2} aria-hidden="true" />;
  }

  const asideClass = className
    ? `aph-island aph-glass-sidebar ${className}`
    : "aph-island aph-glass-sidebar";

  return (
    <aside aria-label="主导航侧栏" className={asideClass}>
      <nav aria-label="主导航" className="flex flex-col gap-1">
        {NAV_ITEMS.map(({ id, label, icon: Icon }) => (
          <button
            key={id}
            type="button"
            data-nav={id}
            className="aph-nav-item"
            aria-current={view === id ? "page" : undefined}
            onClick={() => onSelectView(id)}
          >
            <Icon
              size={16}
              strokeWidth={1.85}
              className="aph-nav-icon shrink-0"
              aria-hidden="true"
            />
            <span className="truncate">{label}</span>

            {id === "agents" && runningAgentsCount > 0 && (
              <span className="aph-badge aph-badge-success ml-auto tabular-nums">
                {runningAgentsCount}
              </span>
            )}

            {id === "settings" && hasVisibleUpdate && (
              <>
                <span className="aph-dot aph-dot-accent ml-auto" aria-hidden="true" />
                <span className="sr-only">（有可用更新）</span>
              </>
            )}
          </button>
        ))}
      </nav>

      <section
        aria-label="mihomo 内核控制"
        className="aph-card-inset mt-auto flex flex-col gap-2.5 p-3"
      >
        <div className="flex items-center justify-between gap-2">
          <span className="truncate text-xs font-semibold text-ink">mihomo 内核</span>
          <span className={`inline-flex shrink-0 items-center gap-1 text-xs font-medium ${stateClass}`}>
            {stateIcon}
            <span>{stateLabel}</span>
          </span>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-0.5 font-mono text-[11px] text-tertiary tabular-nums">
          <span className="whitespace-nowrap">127.0.0.1:{status?.mixedPort ?? "—"}</span>
          {isRunning && status?.pid !== null && status?.pid !== undefined && (
            <span className="shrink-0">PID{"\u00A0"}{status.pid}</span>
          )}
        </div>

        <button
          type="button"
          className={`${isRunning ? secondaryBtn : primaryBtn} min-h-8 w-full text-xs`}
          disabled={!status || isBusy}
          onClick={onToggleCore}
        >
          {isBusy ? (
            <Loader2
              size={13}
              className="shrink-0 animate-spin motion-reduce:animate-none"
              aria-hidden="true"
            />
          ) : (
            <Power size={13} strokeWidth={2} className="shrink-0" aria-hidden="true" />
          )}
          <span>{isRunning ? "停止内核" : "启动内核"}</span>
        </button>
      </section>
    </aside>
  );
}

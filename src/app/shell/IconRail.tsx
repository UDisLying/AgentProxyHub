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
import type { CoreStatus } from "../../features/core/api";
import type { NavView } from "../../shared/ui";

export interface IconRailProps {
  view: NavView;
  onSelectView: (view: NavView) => void;
  runningAgentsCount: number;
  hasVisibleUpdate: boolean;
  status?: CoreStatus;
  pending?: "start" | "stop" | "testing" | "savingSettings";
  onToggleCore: () => void;
}

interface NavItem {
  id: NavView;
  label: string;
  title: string;
  icon: LucideIcon;
}

const NAV_ITEMS: readonly NavItem[] = [
  { id: "overview", label: "概览", title: "运行概览", icon: LayoutDashboard },
  { id: "nodes", label: "节点", title: "节点与订阅", icon: Globe },
  { id: "agents", label: "应用", title: "托管应用", icon: Terminal },
  { id: "logs", label: "监控", title: "实时监控", icon: Activity },
  { id: "settings", label: "设置", title: "设置与外观", icon: Settings2 },
];

export default function IconRail({
  view,
  onSelectView,
  runningAgentsCount,
  hasVisibleUpdate,
  status,
  pending,
  onToggleCore,
}: IconRailProps) {
  const isStarting = pending === "start" || Boolean(status?.starting);
  const isStopping = pending === "stop";
  const isBusy = isStarting || isStopping;
  const isRunning = Boolean(status?.running);

  let powerClass = "aph-rail-power";
  let powerStateLabel = "停止";
  let powerActionLabel = "启动内核";
  if (isStarting) {
    powerClass = "aph-rail-power aph-rail-power-busy";
    powerStateLabel = "启动";
    powerActionLabel = "正在启动内核";
  } else if (isStopping) {
    powerClass = "aph-rail-power aph-rail-power-busy";
    powerStateLabel = "停止中";
    powerActionLabel = "正在停止内核";
  } else if (isRunning) {
    powerClass = "aph-rail-power aph-rail-power-running";
    powerStateLabel = "运行";
    powerActionLabel = "停止内核";
  }

  return (
    <aside aria-label="主导航栏" className="aph-rail">
      <nav aria-label="主导航" className="flex flex-col">
        {NAV_ITEMS.map(({ id, label, title, icon: Icon }) => {
          const active = view === id;
          return (
            <button
              key={id}
              type="button"
              data-nav={id}
              className="aph-rail-item"
              title={title}
              aria-current={active ? "page" : undefined}
              onClick={() => onSelectView(id)}
            >
              <Icon
                size={17}
                strokeWidth={active ? 2 : 1.75}
                className="aph-rail-icon shrink-0"
                aria-hidden="true"
              />
              <span>{label}</span>

              {id === "agents" && runningAgentsCount > 0 && (
                <span
                  className="aph-rail-badge tabular-nums"
                  title={`${runningAgentsCount}\u00A0个运行中`}
                >
                  {runningAgentsCount}
                  <span className="sr-only">{"\u00A0"}个运行中</span>
                </span>
              )}

              {id === "settings" && hasVisibleUpdate && (
                <>
                  <span className="aph-rail-dot" title="有可用更新" aria-hidden="true" />
                  <span className="sr-only">（有可用更新）</span>
                </>
              )}
            </button>
          );
        })}
      </nav>

      <div
        aria-label="mihomo 内核快捷开关"
        className="mt-auto flex flex-col items-center gap-1 border-t border-[var(--border-subtle)] px-1 py-2.5"
      >
        <button
          type="button"
          className={powerClass}
          title={powerActionLabel}
          aria-label={powerActionLabel}
          aria-pressed={isRunning}
          disabled={!status || isBusy}
          onClick={onToggleCore}
        >
          {isBusy ? (
            <Loader2
              size={15}
              className="animate-spin motion-reduce:animate-none"
              aria-hidden="true"
            />
          ) : (
            <Power size={15} strokeWidth={2.1} aria-hidden="true" />
          )}
        </button>

        <span
          className={`text-[10px] font-medium leading-none ${
            isBusy
              ? "text-[var(--status-warning)]"
              : isRunning
                ? "text-[var(--status-success)]"
                : "text-muted"
          }`}
        >
          {powerStateLabel}
        </span>

        <span className="font-mono text-[10px] leading-none text-muted tabular-nums">
          {status?.mixedPort ?? "—"}
        </span>
      </div>
    </aside>
  );
}

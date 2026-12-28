import {
  Activity,
  Globe,
  LayoutDashboard,
  Settings2,
  Terminal,
  type LucideIcon,
} from "lucide-react";
import type { NavView } from "../../shared/ui";

export interface TabStripProps {
  view: NavView;
  onSelectView: (view: NavView) => void;
  runningAgentsCount: number;
  hasVisibleUpdate: boolean;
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

export default function TabStrip({
  view,
  onSelectView,
  runningAgentsCount,
  hasVisibleUpdate,
}: TabStripProps) {
  return (
    <nav aria-label="主导航" className="aph-tabstrip">
      {NAV_ITEMS.map(({ id, label, icon: Icon }) => {
        const active = view === id;
        return (
          <button
            key={id}
            type="button"
            data-nav={id}
            aria-current={active ? "page" : undefined}
            className="aph-tabstrip-item"
            onClick={() => onSelectView(id)}
          >
            <Icon
              size={13}
              strokeWidth={1.85}
              className={active ? "shrink-0 text-accent" : "shrink-0"}
              aria-hidden="true"
            />
            <span className="truncate">{label}</span>
            {id === "agents" && runningAgentsCount > 0 && (
              <span className="font-mono text-[10px] font-semibold text-[var(--status-success)] tabular-nums">
                {runningAgentsCount}
              </span>
            )}
            {id === "settings" && hasVisibleUpdate && (
              <>
                <span className="aph-dot aph-dot-accent" aria-hidden="true" />
                <span className="sr-only">（有可用更新）</span>
              </>
            )}
          </button>
        );
      })}
    </nav>
  );
}

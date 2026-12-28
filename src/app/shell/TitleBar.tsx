import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Activity,
  Copy,
  Globe,
  LayoutDashboard,
  Menu,
  Minus,
  Moon,
  Network,
  Settings2,
  Square,
  Sun,
  Terminal,
  X,
  type LucideIcon,
} from "lucide-react";
import { isTauriRuntime, type UiThemePreset } from "../appearance";
import type { NavView } from "../../shared/ui";

export interface TitleBarProps {
  uiPreset: UiThemePreset;
  view: NavView;
  onSelectView: (view: NavView) => void;
  runningAgentsCount: number;
  hasVisibleUpdate: boolean;
  currentVersion?: string;
  activeUpdateVersion?: string;
  resolvedTheme: "dark" | "light";
  isNarrow: boolean;
  sidebarOpen: boolean;
  onToggleSidebar: () => void;
  onJumpToUpdate: () => void;
  onToggleTheme: () => void;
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

export default function TitleBar({
  uiPreset,
  view,
  onSelectView,
  runningAgentsCount,
  hasVisibleUpdate,
  currentVersion,
  activeUpdateVersion,
  resolvedTheme,
  isNarrow,
  sidebarOpen,
  onToggleSidebar,
  onJumpToUpdate,
  onToggleTheme,
}: TitleBarProps) {
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;

    const appWindow = getCurrentWindow();

    const syncMaximized = async () => {
      try {
        const maximized = await appWindow.isMaximized();
        if (!disposed) {
          setIsMaximized(maximized);
        }
      } catch {
        // Ignore window state query failures during teardown or preview.
      }
    };

    void syncMaximized();

    void appWindow
      .onResized(() => {
        void syncMaximized();
      })
      .then((stop) => {
        if (disposed) {
          stop();
        } else {
          unlisten = stop;
        }
      })
      .catch(() => {
        // Ignore listener registration failures outside a full Tauri window.
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const handleMinimize = () => {
    if (!isTauriRuntime()) return;
    void getCurrentWindow().minimize().catch(() => {});
  };

  const handleToggleMaximize = () => {
    if (!isTauriRuntime()) return;
    void getCurrentWindow()
      .toggleMaximize()
      .then(() => getCurrentWindow().isMaximized())
      .then((maximized) => setIsMaximized(maximized))
      .catch(() => {});
  };

  const handleClose = () => {
    if (!isTauriRuntime()) return;
    void getCurrentWindow().close().catch(() => {});
  };

  const showInlineTabs = uiPreset === "matte-dock";
  const showHamburger = uiPreset === "glass-island" && isNarrow;
  const themeActionLabel = resolvedTheme === "dark" ? "切换到浅色主题" : "切换到深色主题";
  const versionLabel = currentVersion
    ? `v${currentVersion}`
    : hasVisibleUpdate
      ? "有更新"
      : "";
  const updateTitle = hasVisibleUpdate
    ? activeUpdateVersion
      ? `发现新版本 v${activeUpdateVersion}，点击查看更新`
      : "发现新版本，点击查看更新"
    : "查看版本与更新";

  return (
    <header className="aph-titlebar">
      <div className="flex min-w-0 shrink-0 items-center gap-2">
        {showHamburger && (
          <button
            type="button"
            className="aph-btn-ghost size-7 p-0"
            aria-label="切换导航菜单"
            aria-expanded={sidebarOpen}
            onClick={onToggleSidebar}
          >
            <Menu size={16} strokeWidth={1.85} aria-hidden="true" />
          </button>
        )}

        <div className="aph-brand-mark size-5 shrink-0" aria-hidden="true">
          <Network size={12} strokeWidth={2.2} />
        </div>

        <span className="whitespace-nowrap text-[13px] font-semibold tracking-tight text-ink">
          AgentProxyHub
        </span>

        {versionLabel && (
          <button
            type="button"
            className={`aph-badge cursor-pointer transition-colors ${
              hasVisibleUpdate
                ? "aph-badge-accent hover:opacity-90"
                : "aph-badge-neutral hover:text-ink"
            } ${showInlineTabs ? "hidden min-[760px]:inline-flex" : "inline-flex"}`}
            title={updateTitle}
            aria-label={`${versionLabel}，${updateTitle}`}
            onClick={onJumpToUpdate}
          >
            {hasVisibleUpdate && <span className="aph-dot aph-dot-accent" aria-hidden="true" />}
            <span className="font-mono tabular-nums">{versionLabel}</span>
          </button>
        )}
      </div>

      <div
        className="aph-titlebar-drag"
        data-tauri-drag-region
        onDoubleClick={handleToggleMaximize}
      />

      {showInlineTabs && (
        <>
          <nav
            aria-label="主导航"
            className="aph-titlebar-tabs hidden min-[640px]:inline-flex"
          >
            {NAV_ITEMS.map(({ id, label, icon: Icon }) => {
              const active = view === id;
              return (
                <button
                  key={id}
                  type="button"
                  data-nav={id}
                  aria-current={active ? "page" : undefined}
                  className="aph-titlebar-tab"
                  onClick={() => onSelectView(id)}
                >
                  <Icon
                    size={13}
                    strokeWidth={1.85}
                    className="aph-nav-icon hidden shrink-0 min-[820px]:inline"
                    aria-hidden="true"
                  />
                  <span>{label}</span>
                  {id === "agents" && runningAgentsCount > 0 && (
                    <span className="hidden rounded-[var(--radius-pill)] bg-[var(--status-success-bg)] px-1 font-mono text-[10px] font-semibold leading-4 text-[var(--status-success)] tabular-nums min-[900px]:inline">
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

          <div
            className="aph-titlebar-drag"
            data-tauri-drag-region
            onDoubleClick={handleToggleMaximize}
          />
        </>
      )}

      <div className="flex shrink-0 items-center">
        <button
          type="button"
          data-theme-toggle=""
          className="aph-btn-ghost mr-1 size-7 p-0"
          title={themeActionLabel}
          aria-label={themeActionLabel}
          onClick={onToggleTheme}
        >
          {resolvedTheme === "dark" ? (
            <Sun size={14} strokeWidth={1.85} aria-hidden="true" />
          ) : (
            <Moon size={14} strokeWidth={1.85} aria-hidden="true" />
          )}
        </button>

        <button
          type="button"
          className="aph-win-btn"
          title="最小化"
          aria-label="最小化窗口"
          onClick={handleMinimize}
        >
          <Minus size={13} strokeWidth={1.8} aria-hidden="true" />
        </button>

        <button
          type="button"
          className="aph-win-btn"
          title={isMaximized ? "还原窗口" : "最大化窗口"}
          aria-label={isMaximized ? "还原窗口" : "最大化窗口"}
          onClick={handleToggleMaximize}
        >
          {isMaximized ? (
            <Copy size={11} strokeWidth={1.8} aria-hidden="true" />
          ) : (
            <Square size={11} strokeWidth={1.8} aria-hidden="true" />
          )}
        </button>

        <button
          type="button"
          className="aph-win-btn aph-win-btn-close"
          title="关闭"
          aria-label="关闭窗口"
          onClick={handleClose}
        >
          <X size={14} strokeWidth={1.8} aria-hidden="true" />
        </button>
      </div>
    </header>
  );
}

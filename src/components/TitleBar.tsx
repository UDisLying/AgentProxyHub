import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Menu, Minus, Moon, Network, Square, Sun, X } from "lucide-react";
import { isTauriRuntime } from "../appearance";

export interface TitleBarProps {
  currentVersion?: string;
  hasVisibleUpdate: boolean;
  activeUpdateVersion?: string;
  resolvedTheme: "dark" | "light";
  isNarrow: boolean;
  sidebarOpen: boolean;
  onToggleSidebar: () => void;
  onJumpToUpdate: () => void;
  onToggleTheme: () => void;
}

export default function TitleBar({
  currentVersion,
  hasVisibleUpdate,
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
      <div className="flex items-center gap-2 min-w-0 shrink-0">
        {isNarrow && (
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

        <div className="aph-brand-mark size-6 shrink-0" aria-hidden="true">
          <Network size={14} strokeWidth={2.1} />
        </div>

        <span className="text-sm font-semibold tracking-tight text-ink whitespace-nowrap">
          AgentProxyHub
        </span>

        {versionLabel && (
          <button
            type="button"
            className={`aph-badge cursor-pointer transition-colors ${
              hasVisibleUpdate
                ? "aph-badge-accent hover:opacity-90"
                : "aph-badge-neutral hover:text-ink"
            }`}
            title={updateTitle}
            aria-label={updateTitle}
            onClick={onJumpToUpdate}
          >
            {hasVisibleUpdate && <span className="aph-dot aph-dot-accent" aria-hidden="true" />}
            <span className="font-mono">{versionLabel}</span>
          </button>
        )}
      </div>

      <div
        className="aph-titlebar-drag"
        data-tauri-drag-region
        onDoubleClick={handleToggleMaximize}
      />

      <div className="flex items-center shrink-0">
        <button
          type="button"
          className="aph-btn-ghost size-7 p-0 mr-1"
          title={themeActionLabel}
          aria-label={themeActionLabel}
          onClick={onToggleTheme}
        >
          {resolvedTheme === "dark" ? (
            <Sun size={15} strokeWidth={1.8} aria-hidden="true" />
          ) : (
            <Moon size={15} strokeWidth={1.8} aria-hidden="true" />
          )}
        </button>

        <button
          type="button"
          className="aph-win-btn"
          title="最小化"
          aria-label="最小化窗口"
          onClick={handleMinimize}
        >
          <Minus size={14} strokeWidth={1.75} aria-hidden="true" />
        </button>

        <button
          type="button"
          className="aph-win-btn"
          title={isMaximized ? "还原窗口" : "最大化窗口"}
          aria-label={isMaximized ? "还原窗口" : "最大化窗口"}
          onClick={handleToggleMaximize}
        >
          {isMaximized ? (
            <Copy size={12} strokeWidth={1.75} aria-hidden="true" />
          ) : (
            <Square size={12} strokeWidth={1.75} aria-hidden="true" />
          )}
        </button>

        <button
          type="button"
          className="aph-win-btn aph-win-btn-close"
          title="关闭"
          aria-label="关闭窗口"
          onClick={handleClose}
        >
          <X size={15} strokeWidth={1.75} aria-hidden="true" />
        </button>
      </div>
    </header>
  );
}

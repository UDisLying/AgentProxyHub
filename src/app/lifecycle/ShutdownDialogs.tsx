import type { RefObject } from "react";
import { AlertTriangle, X } from "lucide-react";
import { dangerBtn, primaryBtn, secondaryBtn } from "../../shared/ui";
import type { RunningAgentSummary, ShutdownMode } from "./api";

interface Props {
  exitDialogRef: RefObject<HTMLDialogElement>;
  exitDialogTitleId: string;
  exitAgents: RunningAgentSummary[];
  exitingMode: ShutdownMode | null;
  handleExitChoice: (mode: ShutdownMode) => void;
  setExitAgents: (items: RunningAgentSummary[]) => void;
  installDialogRef: RefObject<HTMLDialogElement>;
  installDialogTitleId: string;
  installAgents: RunningAgentSummary[];
  installingMode: ShutdownMode | null;
  executeInstall: (mode: ShutdownMode) => void;
  setInstallAgents: (items: RunningAgentSummary[]) => void;
}

export function ShutdownDialogs({
    exitDialogRef, exitDialogTitleId, exitAgents, exitingMode,
    handleExitChoice, setExitAgents, installDialogRef, installDialogTitleId,
    installAgents, installingMode, executeInstall, setInstallAgents,
  }: Props) {
  return (
    <>
      {/* Exit confirmation modal */}
      <dialog
        ref={exitDialogRef}
        aria-labelledby={exitDialogTitleId}
        className="aph-dialog"
        onClose={(e) => {
          e.currentTarget.returnValue = "";
          if (!exitingMode) {
            setExitAgents([]);
          }
        }}
      >
        <div className="flex items-start gap-3 border-b border-[var(--border-subtle)] px-5 py-4">
          <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-[var(--status-warning-bg)] text-[var(--status-warning)]">
            <AlertTriangle size={18} aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <h2 id={exitDialogTitleId} className="text-base font-semibold text-ink">
              检测到托管应用仍在运行
            </h2>
            <p className="mt-0.5 text-xs text-muted">
              当前有 {exitAgents.length} 个由 AgentProxyHub 启动的应用正在运行
            </p>
          </div>
          <form method="dialog">
            <button
              type="submit"
              value="cancel"
              disabled={!!exitingMode}
              aria-label="关闭"
              className="aph-btn-ghost size-7 p-0!"
            >
              <X size={16} aria-hidden />
            </button>
          </form>
        </div>

        <div className="aph-scroll max-h-[55vh] overflow-y-auto px-5 py-4">
          {exitAgents.length > 0 && (
            <ul className="aph-card-inset divide-y divide-[var(--border-subtle)] px-3.5 py-1 text-sm">
              {exitAgents.map((item) => (
                <li key={item.id} className="flex items-center justify-between gap-2 py-2">
                  <span className="font-medium text-ink">{item.name}</span>
                  <span className="font-mono text-xs text-tertiary">PID {item.pid}</span>
                </li>
              ))}
            </ul>
          )}
          <p className="aph-banner-warning mt-3 px-3.5 py-2.5 text-xs leading-relaxed">
            若选择「仅退出代理」，已打开的应用不会被关闭，但其现有代理连接会中断，且后续网络请求可能退回直连或系统代理。建议先保存应用内的工作。
          </p>
        </div>

        <div className="flex flex-wrap justify-end gap-2 border-t border-[var(--border-subtle)] px-5 py-3.5">
          <form method="dialog">
            <button
              type="submit"
              value="cancel"
              autoFocus
              disabled={!!exitingMode}
              className={secondaryBtn}
            >
              取消
            </button>
          </form>
          <button
            type="button"
            disabled={!!exitingMode}
            className={secondaryBtn}
            onClick={() => handleExitChoice("proxyOnly")}
          >
            {exitingMode === "proxyOnly" ? "正在退出代理…" : "仅退出代理（保留应用）"}
          </button>
          <button
            type="button"
            disabled={!!exitingMode}
            className={dangerBtn}
            onClick={() => handleExitChoice("gracefulCloseAll")}
          >
            {exitingMode === "gracefulCloseAll" ? "正在关闭应用…" : "优雅关闭应用并退出"}
          </button>
        </div>
      </dialog>

      {/* Update install confirmation modal */}
      <dialog
        ref={installDialogRef}
        aria-labelledby={installDialogTitleId}
        className="aph-dialog"
        onClose={(e) => {
          e.currentTarget.returnValue = "";
          if (!installingMode) {
            setInstallAgents([]);
          }
        }}
      >
        <div className="flex items-start gap-3 border-b border-[var(--border-subtle)] px-5 py-4">
          <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-[var(--status-warning-bg)] text-[var(--status-warning)]">
            <AlertTriangle size={18} aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <h2 id={installDialogTitleId} className="text-base font-semibold text-ink">
              安装更新前检测到托管应用仍在运行
            </h2>
            <p className="mt-0.5 text-xs text-muted">
              当前有 {installAgents.length} 个由 AgentProxyHub 启动的应用正在运行
            </p>
          </div>
          <form method="dialog">
            <button
              type="submit"
              value="cancel"
              disabled={!!installingMode}
              aria-label="关闭"
              className="aph-btn-ghost size-7 p-0!"
            >
              <X size={16} aria-hidden />
            </button>
          </form>
        </div>

        <div className="aph-scroll max-h-[55vh] overflow-y-auto px-5 py-4">
          {installAgents.length > 0 && (
            <ul className="aph-card-inset divide-y divide-[var(--border-subtle)] px-3.5 py-1 text-sm">
              {installAgents.map((item) => (
                <li key={item.id} className="flex items-center justify-between gap-2 py-2">
                  <span className="font-medium text-ink">{item.name}</span>
                  <span className="font-mono text-xs text-tertiary">PID {item.pid}</span>
                </li>
              ))}
            </ul>
          )}
          <p className="aph-banner-warning mt-3 px-3.5 py-2.5 text-xs leading-relaxed">
            AgentProxyHub 将自动退出并完成无锁升级。选择「保留已启动的 Agent
            并更新」不会关闭已打开的 IDE 或浏览器，仅代理短暂中断数秒并在新版重启后自动恢复；若新版更新了
            ProxyLane 组件，建议选择「关闭已启动的 Agent 并更新」。
          </p>
        </div>

        <div className="flex flex-wrap justify-end gap-2 border-t border-[var(--border-subtle)] px-5 py-3.5">
          <form method="dialog">
            <button
              type="submit"
              value="cancel"
              autoFocus
              disabled={!!installingMode}
              className={secondaryBtn}
            >
              取消
            </button>
          </form>
          <button
            type="button"
            disabled={!!installingMode}
            className={secondaryBtn}
            onClick={() => void executeInstall("gracefulCloseAll")}
          >
            {installingMode === "gracefulCloseAll" ? "正在关闭 Agent…" : "关闭已启动的 Agent 并更新"}
          </button>
          <button
            type="button"
            disabled={!!installingMode}
            className={primaryBtn}
            onClick={() => void executeInstall("proxyOnly")}
          >
            {installingMode === "proxyOnly"
              ? "正在退出并移交更新器…"
              : "保留已启动的 Agent 并更新（推荐）"}
          </button>
        </div>
      </dialog>
    </>
  );
}

import type { AgentModel } from "./useAgents";
import { AlertTriangle, X } from "lucide-react";
import { dangerBtn, primaryBtn, secondaryBtn } from "../../../shared/ui";

export function ConflictDialog({ model }: { model: AgentModel }) {
  const {
    conflict, setConflict, takeoverBusy, conflictDialogRef,
    conflictCancelBtnRef, conflictTitleId, handleTakeover,
  } = model;
  return (
    <dialog
      ref={conflictDialogRef}
      aria-labelledby={conflictTitleId}
      className="aph-dialog"
      onCancel={(e) => {
        if (takeoverBusy) e.preventDefault();
      }}
      onClose={(e) => {
        e.currentTarget.returnValue = "";
        if (!takeoverBusy) {
          setConflict(null);
        }
      }}
    >
      <div className="flex flex-col gap-3 p-5">
        <div className="flex items-start gap-3">
          <span className="grid size-9 shrink-0 place-items-center rounded-[var(--radius-md)] border border-[var(--status-warning-border)] bg-[var(--status-warning-bg)] text-[var(--status-warning)]">
            <AlertTriangle size={17} aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <h2 id={conflictTitleId} className="text-base font-semibold text-ink">
              {conflict?.timedOut ? "旧实例尚未完成退出" : "检测到已有未托管实例在运行"}
            </h2>
            <p className="mt-1 text-sm leading-relaxed text-muted">{conflict?.message}</p>
          </div>
          <form method="dialog">
            <button
              type="submit"
              value="cancel"
              disabled={takeoverBusy}
              aria-label="关闭"
              className="aph-btn-ghost size-7 p-0!"
            >
              <X size={16} aria-hidden />
            </button>
          </form>
        </div>
        <p className="aph-card-inset px-3 py-2 text-xs text-muted">
          提示：请先确认该应用内没有未保存的文件或会话，再由 AgentProxyHub 关闭现有实例并通过代理通道重启。
        </p>
        <div className="mt-1 flex flex-wrap justify-end gap-2">
          <form method="dialog">
            <button
              ref={conflictCancelBtnRef}
              type="submit"
              value="cancel"
              autoFocus
              disabled={takeoverBusy}
              className={secondaryBtn}
            >
              取消
            </button>
          </form>
          {conflict?.timedOut ? (
            <button
              type="button"
              disabled={takeoverBusy}
              className={dangerBtn}
              onClick={() => void handleTakeover(true)}
            >
              {takeoverBusy ? "正在强制关闭并重启…" : "强制关闭并代理重启"}
            </button>
          ) : (
            <button
              type="button"
              disabled={takeoverBusy}
              className={primaryBtn}
              onClick={() => void handleTakeover(false)}
            >
              {takeoverBusy ? "正在优雅关闭并重启…" : "优雅关闭旧实例并代理重启"}
            </button>
          )}
        </div>
      </div>
    </dialog>
  );
}

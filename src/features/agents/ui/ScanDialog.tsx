import type { AgentModel } from "./useAgents";
import { X, XCircle } from "lucide-react";
import AgentIcon, { iconCacheKey } from "./AgentIcon";
import { ghostBtn, primaryBtn, secondaryBtn } from "../../../shared/ui";

export function ScanDialog({ model }: { model: AgentModel }) {
  const {
    iconUrls, detected, setDetected, selectedDetected,
    setSelectedDetected, busy, error, detectDialogRef,
    detectTitleId, importDetected, selectedCount,
  } = model;
  return (
    <dialog
      ref={detectDialogRef}
      aria-labelledby={detectTitleId}
      className="aph-dialog aph-dialog-wide"
      onCancel={(e) => {
        if (busy === "importing") e.preventDefault();
      }}
      onClose={(e) => {
        e.currentTarget.returnValue = "";
        setDetected(null);
      }}
    >
      {detected && detected.length > 0 && (
        <div className="flex min-h-0 flex-1 flex-col">
          <div className="flex items-start justify-between gap-3 border-b border-[var(--border-subtle)] px-5 py-4">
            <div className="min-w-0">
              <h2 id={detectTitleId} className="text-base font-semibold text-ink">
                识别到的主流 Agent（{detected.length}）
              </h2>
              <p className="mt-1 text-xs text-muted">
                勾选需要导入或更新的 Agent，UWP 应用会自动填充 AUMID 以使用原生打包注入模式。
              </p>
            </div>
            <button
              type="button"
              className={ghostBtn}
              aria-label="关闭"
              disabled={busy === "importing"}
              onClick={() => detectDialogRef.current?.close()}
            >
              <X size={16} aria-hidden />
            </button>
          </div>

          <div className="aph-scroll min-h-0 flex-1 overflow-y-auto p-5">
            {error && (
              <p
                className="aph-banner-danger mb-3 flex items-start gap-2 px-3.5 py-2.5 text-sm"
                role="alert"
              >
                <XCircle size={15} className="mt-0.5 shrink-0" aria-hidden />
                <span>{error}</span>
              </p>
            )}
            <ul className="grid gap-2">
              {detected.map((item) => {
                const status = item.status;
                const badge =
                  status === "configured"
                    ? { text: "已配置", className: "aph-badge aph-badge-neutral" }
                    : status === "update"
                      ? { text: "可更新", className: "aph-badge aph-badge-warning" }
                      : { text: "可导入", className: "aph-badge aph-badge-success" };
                return (
                  <li
                    key={item.id}
                    className="aph-card-inset p-3 transition-colors hover:border-[var(--border-strong)]"
                  >
                    <label className="flex cursor-pointer items-start gap-3">
                      <input
                        type="checkbox"
                        className="aph-checkbox mt-2"
                        checked={!!selectedDetected[item.id]}
                        onChange={(event) =>
                          setSelectedDetected({
                            ...selectedDetected,
                            [item.id]: event.target.checked,
                          })
                        }
                      />
                      <AgentIcon
                        id={item.id}
                        name={item.name}
                        exePath={item.exePath}
                        isUwp={item.isUwp}
                        iconDataUrl={iconUrls[iconCacheKey(item)]}
                        size="sm"
                      />
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="text-sm font-medium text-ink">{item.name}</span>
                          <span className="aph-badge aph-badge-accent">{item.source}</span>
                          <span className={badge.className}>{badge.text}</span>
                        </div>
                        <p className="mt-1 wrap-anywhere font-mono text-xs text-muted">
                          {item.exePath}
                        </p>
                        {item.isUwp && (item.uwpAumid || item.uwpPackageName) && (
                          <p className="mt-0.5 wrap-anywhere font-mono text-xs text-muted">
                            {item.uwpAumid
                              ? `AUMID: ${item.uwpAumid}`
                              : `PackageFamilyName: ${item.uwpPackageName}`}
                          </p>
                        )}
                      </div>
                    </label>
                  </li>
                );
              })}
            </ul>
          </div>

          <div className="flex flex-wrap items-center justify-end gap-2 border-t border-[var(--border-subtle)] px-5 py-3.5">
            <button
              type="button"
              className={secondaryBtn}
              disabled={!!busy}
              onClick={() => detectDialogRef.current?.close()}
            >
              关闭
            </button>
            <button
              type="button"
              className={primaryBtn}
              disabled={!!busy || selectedCount === 0}
              onClick={importDetected}
            >
              {busy === "importing" ? "导入中…" : `导入选中 (${selectedCount})`}
            </button>
          </div>
        </div>
      )}
    </dialog>
  );
}

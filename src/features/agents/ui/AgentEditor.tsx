import { UwpPicker } from "./UwpPicker";
import type { AgentModel } from "./useAgents";
import { FolderOpen, Package, X, XCircle } from "lucide-react";
import { pickAgentExe } from "../api";
import { ghostBtn, primaryBtn, secondaryBtn, textInput } from "../../../shared/ui";

export function AgentEditor({ model }: { model: AgentModel }) {
  const {
    isBrowserExecutable, draft, setDraft, setUwpApps,
    setUwpQuery, busy, error, editorDialogRef,
    editorNameInputRef, editorTitleId, run, openUwpPicker,
    save, draftIsBrowser, isEditingExisting,
  } = model;
  return (
    <dialog
      ref={editorDialogRef}
      aria-labelledby={editorTitleId}
      className="aph-dialog aph-dialog-wide"
      onCancel={(e) => {
        if (busy === "saving") e.preventDefault();
      }}
      onClose={(e) => {
        e.currentTarget.returnValue = "";
        setDraft(undefined);
        setUwpApps(null);
        setUwpQuery("");
      }}
    >
      {draft && (
        <form onSubmit={save} className="flex min-h-0 flex-1 flex-col">
          <div className="flex items-center justify-between gap-3 border-b border-[var(--border-subtle)] px-5 py-4">
            <h2 id={editorTitleId} className="text-base font-semibold text-ink">
              {isEditingExisting ? "编辑 Agent" : "新建 Agent"}
            </h2>
            <button
              type="button"
              className={ghostBtn}
              aria-label="关闭"
              disabled={busy === "saving"}
              onClick={() => editorDialogRef.current?.close()}
            >
              <X size={16} aria-hidden />
            </button>
          </div>

          <div className="aph-scroll min-h-0 flex-1 overflow-y-auto p-5">
            <div className="grid gap-4">
              {error && (
                <p
                  className="aph-banner-danger flex items-start gap-2 px-3.5 py-2.5 text-sm"
                  role="alert"
                >
                  <XCircle size={15} className="mt-0.5 shrink-0" aria-hidden />
                  <span>{error}</span>
                </p>
              )}

              <label className="grid gap-1.5 text-sm text-muted">
                名称
                <input
                  ref={editorNameInputRef}
                  autoFocus
                  className={textInput}
                  required
                  value={draft.name}
                  onChange={(event) => setDraft({ ...draft, name: event.target.value })}
                />
              </label>

              <div className="flex flex-wrap items-end gap-2">
                <label className="grid min-w-52 flex-1 gap-1.5 text-sm text-muted">
                  可执行文件（支持 .exe 或 UWP 启动别名）
                  <input
                    className={textInput}
                    value={draft.exePath}
                    onChange={(event) => {
                      const exePath = event.target.value;
                      setDraft({
                        ...draft,
                        exePath,
                        isolatedProfile: isBrowserExecutable(exePath)
                          ? (draft.isolatedProfile ?? false)
                          : null,
                      });
                    }}
                  />
                </label>
                <button
                  type="button"
                  className={secondaryBtn}
                  disabled={!!busy}
                  onClick={() =>
                    void run("picker", async () => {
                      const exePath = await pickAgentExe();
                      if (exePath) {
                        setDraft(
                          (current) =>
                            current && {
                              ...current,
                              exePath,
                              isolatedProfile: isBrowserExecutable(exePath)
                                ? (current.isolatedProfile ?? false)
                                : null,
                            },
                        );
                      }
                    })
                  }
                >
                  <FolderOpen size={14} aria-hidden />
                  <span>浏览 .exe</span>
                </button>
                <button
                  type="button"
                  className={secondaryBtn}
                  disabled={!!busy}
                  onClick={openUwpPicker}
                >
                  <Package size={14} aria-hidden />
                  <span>{busy === "uwp-list" ? "读取中…" : "选择 UWP 应用"}</span>
                </button>
              </div>

              <UwpPicker model={model} />

              <fieldset className="grid gap-2">
                <legend className="mb-1 text-sm text-muted">启动参数</legend>
                {draft.args.map((value, index) => (
                  <div key={index} className="flex gap-2">
                    <input
                      className={textInput + " flex-1"}
                      aria-label={`参数 ${index + 1}`}
                      value={value}
                      onChange={(event) =>
                        setDraft({
                          ...draft,
                          args: draft.args.map((arg, position) =>
                            position === index ? event.target.value : arg,
                          ),
                        })
                      }
                    />
                    <button
                      type="button"
                      className={secondaryBtn}
                      aria-label={`移除参数 ${index + 1}`}
                      onClick={() =>
                        setDraft({
                          ...draft,
                          args: draft.args.filter((_, position) => position !== index),
                        })
                      }
                    >
                      移除
                    </button>
                  </div>
                ))}
                <button
                  type="button"
                  className={secondaryBtn + " justify-self-start"}
                  onClick={() => setDraft({ ...draft, args: [...draft.args, ""] })}
                >
                  添加参数
                </button>
              </fieldset>

              <div className="grid gap-2.5 text-sm text-muted">
                <p className="text-xs text-muted">
                  子进程代理已由共享 ProxyLane 宿主自动开启（覆盖 Electron 网络服务与终端 CLI 子命令）。
                </p>
                <div className="flex flex-col gap-2">
                  {draftIsBrowser && (
                    <label className="flex cursor-pointer items-center gap-2 text-ink">
                      <input
                        type="checkbox"
                        className="aph-checkbox"
                        checked={draft.isolatedProfile ?? false}
                        onChange={(event) =>
                          setDraft({ ...draft, isolatedProfile: event.target.checked })
                        }
                      />
                      <span>
                        使用独立代理配置目录（开启后不共享原有账号与书签，可与直连浏览器同时多开）
                      </span>
                    </label>
                  )}
                  <label className="flex cursor-pointer items-center gap-2 text-ink">
                    <input
                      type="checkbox"
                      className="aph-checkbox"
                      checked={draft.isUwp}
                      onChange={(event) =>
                        setDraft({ ...draft, isUwp: event.target.checked })
                      }
                    />
                    <span>UWP / 商店打包应用（需要回环豁免与原生打包注入）</span>
                  </label>
                </div>
              </div>

              {draft.isUwp && (
                <div className="grid gap-3 sm:grid-cols-2">
                  <label className="grid gap-1.5 text-sm text-muted">
                    包系列名称（PackageFamilyName）
                    <input
                      className={textInput + " font-mono text-xs"}
                      spellCheck={false}
                      value={draft.uwpPackageName}
                      onChange={(event) =>
                        setDraft({ ...draft, uwpPackageName: event.target.value })
                      }
                    />
                  </label>
                  <label className="grid gap-1.5 text-sm text-muted">
                    应用模型 ID（AUMID，留空将自动解析）
                    <input
                      className={textInput + " font-mono text-xs"}
                      spellCheck={false}
                      placeholder="例如 OpenAI.Codex_2p2nqsd0c76g0!App"
                      value={draft.uwpAumid ?? ""}
                      onChange={(event) =>
                        setDraft({ ...draft, uwpAumid: event.target.value })
                      }
                    />
                  </label>
                </div>
              )}
            </div>
          </div>

          <div className="flex flex-wrap items-center justify-end gap-2 border-t border-[var(--border-subtle)] px-5 py-3.5">
            <button
              type="button"
              className={secondaryBtn}
              disabled={!!busy}
              onClick={() => editorDialogRef.current?.close()}
            >
              取消
            </button>
            <button
              type="submit"
              className={primaryBtn}
              disabled={!!busy || !draft.name.trim()}
            >
              {busy === "saving" ? "保存中…" : "保存 Agent"}
            </button>
          </div>
        </form>
      )}
    </dialog>
  );
}

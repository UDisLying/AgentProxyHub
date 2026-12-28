import type { AgentModel } from "./useAgents";
import { secondaryBtn, textInput } from "../../../shared/ui";

export function UwpPicker({ model }: { model: AgentModel }) {
  const {
    setUwpApps, uwpQuery, setUwpQuery, selectUwpApp,
    filteredUwp,
  } = model;
  return (
    <>
      {filteredUwp && (
        <div className="aph-card-inset grid gap-2 p-3">
          <div className="flex items-center gap-2">
            <input
              className={textInput + " flex-1"}
              placeholder="搜索已安装的 Microsoft Store / UWP 应用…"
              value={uwpQuery}
              onChange={(event) => setUwpQuery(event.target.value)}
            />
            <button
              type="button"
              className={secondaryBtn}
              onClick={() => setUwpApps(null)}
            >
              收起
            </button>
          </div>
          {filteredUwp.length === 0 ? (
            <p className="py-2 text-sm text-muted">没有匹配的 UWP 应用。</p>
          ) : (
            <ul className="aph-scroll grid max-h-56 gap-1.5 overflow-y-auto pr-1">
              {filteredUwp.map((app) => (
                <li key={app.packageFamilyName}>
                  <button
                    type="button"
                    className="aph-card-interactive w-full cursor-pointer px-3 py-2 text-left"
                    onClick={() => selectUwpApp(app)}
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="text-sm font-medium text-ink">
                        {app.displayName}
                      </span>
                      <span className="font-mono text-xs text-muted">
                        {app.aumid || app.packageFamilyName}
                      </span>
                    </div>
                    <p className="mt-0.5 truncate font-mono text-xs text-muted">
                      {app.launchPath}
                    </p>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </>
  );
}

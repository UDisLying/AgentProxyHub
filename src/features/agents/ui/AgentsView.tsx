import { ScanDialog } from "./ScanDialog";
import { AgentEditor } from "./AgentEditor";
import { ConflictDialog } from "./ConflictDialog";

import { useAgents } from "./useAgents";
import { refreshRunning } from "../store";
import {
  CheckCircle2,
  CircleStop,
  Info,
  Loader2,
  Play,
  Plus,
  Radio,
  ScanSearch,
  Square,
  Terminal,
  XCircle,
} from "lucide-react";
import { deleteAgent, fixUwpLoopback, getAgents, killAgent } from "../api";
import AgentIcon, { iconCacheKey } from "./AgentIcon";
import { type UiThemePreset } from "../../../app/appearance";
import { primaryBtn, secondaryBtn } from "../../../shared/ui";


function formatCount(count: number, unit: string): string {
  return `${count}\u00A0${unit}`;
}

export interface AgentsViewProps {
  uiPreset: UiThemePreset;
  coreRunning: boolean;
}

export default function AgentsView({ uiPreset, coreRunning }: AgentsViewProps) {
  const model = useAgents();
  const {
    agents, setAgents, running, iconUrls,
    isBrowserExecutable, draft, busy, notice,
    setNotice, error, hasDetected, run,
    handleLaunch, add, edit, scan,
  } = model;
  const useLedgerLayout = uiPreset === "matte-rail" || uiPreset === "matte-dock";

  return (
    <div className="flex flex-col gap-4">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <h1 className="text-[var(--text-xl)] font-semibold tracking-tight text-ink">托管应用</h1>
          <span className="aph-badge aph-badge-neutral aph-tabular">
            {formatCount(agents.length, "个")}已配置
          </span>
          <span
            className={
              running.length > 0 ? "aph-badge aph-badge-success" : "aph-badge aph-badge-neutral"
            }
          >
            {running.length > 0 ? (
              <CheckCircle2 size={11} strokeWidth={2.1} aria-hidden />
            ) : (
              <Square size={9} strokeWidth={2.2} aria-hidden />
            )}
            <span className="aph-tabular">{formatCount(running.length, "个")}运行中</span>
          </span>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            className={secondaryBtn}
            disabled={!!busy || !!draft}
            onClick={scan}
          >
            <ScanSearch size={14} aria-hidden />
            <span>{busy === "detecting" ? "正在识别…" : "自动识别 Agent"}</span>
          </button>
          <button
            type="button"
            className={primaryBtn}
            disabled={!!busy || !!draft}
            onClick={add}
          >
            <Plus size={14} aria-hidden />
            <span>新建 Agent</span>
          </button>
        </div>
      </header>

      {notice && (
        <p className="aph-banner-success flex items-center gap-2 px-3.5 py-2.5 text-sm" role="status">
          <CheckCircle2 size={15} className="shrink-0" aria-hidden />
          <span>{notice}</span>
        </p>
      )}
      {error && !draft && !hasDetected && (
        <p className="aph-banner-danger flex items-start gap-2 px-3.5 py-2.5 text-sm" role="alert">
          <XCircle size={15} className="mt-0.5 shrink-0" aria-hidden />
          <span>{error}</span>
        </p>
      )}

      {!coreRunning && (
        <div className="aph-card-inset flex items-center gap-2.5 px-3.5 py-2.5 text-xs text-muted">
          <Info size={14} className="shrink-0 text-accent" aria-hidden />
          <p>当前内核未运行；点击任一应用的「代理启动」将自动拉起 mihomo 内核并启动该应用。</p>
        </div>
      )}

      {agents.length === 0 ? (
        busy === "loading" ? (
          <div className="aph-card flex items-center justify-center p-10 text-sm text-muted">
            正在读取 Agent…
          </div>
        ) : (
          <div className="aph-card flex flex-col items-center justify-center gap-4 px-6 py-12 text-center">
            <span className="grid size-11 place-items-center rounded-[var(--radius-lg)] border border-[var(--accent-border)] bg-tint text-accent">
              <Terminal size={20} aria-hidden />
            </span>
            <div className="max-w-md space-y-1">
              <h2 className="text-base font-semibold text-ink">暂无托管应用</h2>
              <p className="text-sm text-muted">
                可自动扫描本机已安装的 AI Agent 与 UWP 应用，或手动添加需要经代理启动的可执行文件。
              </p>
            </div>
            <div className="flex flex-wrap items-center justify-center gap-2">
              <button type="button" className={secondaryBtn} disabled={!!busy} onClick={scan}>
                <ScanSearch size={14} aria-hidden />
                <span>{busy === "detecting" ? "正在识别…" : "自动识别 Agent"}</span>
              </button>
              <button type="button" className={primaryBtn} disabled={!!busy} onClick={add}>
                <Plus size={14} aria-hidden />
                <span>新建 Agent</span>
              </button>
            </div>
          </div>
        )
      ) : useLedgerLayout ? (
        /* Dense single-column flat ledger rows for matte-rail / matte-dock */
        <ul
          aria-label="托管应用列表"
          className="aph-card divide-y divide-[var(--border-subtle)] overflow-hidden"
        >
          {agents.map((agent) => {
            const process = running.find(({ id }) => id === agent.id);
            const canLaunch =
              Boolean(agent.exePath) || (agent.isUwp && Boolean(agent.uwpPackageName));
            const isBrowser = isBrowserExecutable(agent.exePath);
            const usesIsolated = isBrowser && (agent.isolatedProfile ?? false);
            const hitProxy =
              process !== undefined &&
              (process.totalConnections > 0 || process.activeConnections > 0);
            const isLaunching = busy === "launch-" + agent.id;

            return (
              <li
                key={agent.id}
                className="flex flex-wrap items-center gap-3 px-4 py-3 transition-colors hover:bg-[var(--surface-row-hover)]"
              >
                <AgentIcon
                  id={agent.id}
                  name={agent.name}
                  exePath={agent.exePath}
                  isUwp={agent.isUwp}
                  iconDataUrl={iconUrls[iconCacheKey(agent)]}
                  size="sm"
                />

                <div className="min-w-44 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <h2 className="wrap-anywhere text-sm font-semibold text-ink">{agent.name}</h2>
                    {agent.isUwp && <span className="aph-badge aph-badge-accent">UWP</span>}
                    {usesIsolated && <span className="aph-badge aph-badge-info">独立配置</span>}
                    {process && (
                      <span
                        className={
                          hitProxy ? "aph-badge aph-badge-success" : "aph-badge aph-badge-neutral"
                        }
                      >
                        <Radio size={11} aria-hidden />
                        <span className="aph-tabular">
                          {hitProxy
                            ? `活跃 ${process.activeConnections} / 累计 ${process.totalConnections}`
                            : "待产生代理请求"}
                        </span>
                      </span>
                    )}
                  </div>
                  <p className="mt-0.5 truncate wrap-anywhere font-mono text-xs text-muted">
                    {agent.exePath || "尚未选择可执行文件"}
                  </p>
                  {agent.isUwp && (agent.uwpAumid || agent.uwpPackageName) && (
                    <p className="mt-0.5 truncate wrap-anywhere font-mono text-[11px] text-muted">
                      {agent.uwpAumid || agent.uwpPackageName}
                    </p>
                  )}
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <span className="shrink-0" role="status">
                    {isLaunching ? (
                      <span className="aph-badge aph-badge-warning">
                        <Loader2
                          size={11}
                          className="animate-spin motion-reduce:animate-none"
                          aria-hidden
                        />
                        <span>{coreRunning ? "正在启动…" : "启动内核与应用…"}</span>
                      </span>
                    ) : process ? (
                      <span className="aph-badge aph-badge-success aph-tabular">
                        <CheckCircle2 size={11} strokeWidth={2.1} aria-hidden />
                        <span>
                          运行中 · PID{"\u00A0"}
                          {process.pid}
                        </span>
                      </span>
                    ) : (
                      <span className="aph-badge aph-badge-neutral">
                        <Square size={9} strokeWidth={2.2} aria-hidden />
                        <span>已停止</span>
                      </span>
                    )}
                  </span>

                  <div className="flex flex-wrap items-center gap-1.5">
                    {process ? (
                      <button
                        type="button"
                        className={`${secondaryBtn} h-7 min-h-0 px-2.5 text-xs`}
                        disabled={!!busy}
                        onClick={() =>
                          void run("stop", async () => {
                            await killAgent(process.pid, process.instanceId);
                            await refreshRunning();
                          })
                        }
                      >
                        <Square size={10} strokeWidth={2.2} aria-hidden />
                        <span>停止 Agent</span>
                      </button>
                    ) : (
                      <button
                        type="button"
                        className={`${primaryBtn} h-7 min-h-0 px-2.5 text-xs`}
                        disabled={!!busy || !canLaunch}
                        onClick={() => void handleLaunch(agent)}
                      >
                        <Play size={12} aria-hidden />
                        <span>代理启动</span>
                      </button>
                    )}
                    <button
                      type="button"
                      className={`${secondaryBtn} h-7 min-h-0 px-2.5 text-xs`}
                      disabled={!!busy || !!draft}
                      onClick={() => edit(agent)}
                    >
                      编辑
                    </button>
                    <button
                      type="button"
                      className={`${secondaryBtn} h-7 min-h-0 px-2.5 text-xs`}
                      disabled={!!busy || !!process || !!draft}
                      onClick={() =>
                        void run("deleting", async () => {
                          await deleteAgent(agent.id);
                          setAgents(await getAgents());
                        })
                      }
                    >
                      删除
                    </button>
                    {agent.isUwp && (
                      <button
                        type="button"
                        className={`${secondaryBtn} h-7 min-h-0 px-2.5 text-xs`}
                        disabled={!!busy || !agent.uwpPackageName}
                        onClick={() =>
                          void run("loopback", async () => {
                            setNotice(await fixUwpLoopback(agent.uwpPackageName));
                          })
                        }
                      >
                        回环豁免
                      </button>
                    )}
                  </div>
                </div>
              </li>
            );
          })}
        </ul>
      ) : (
        /* Responsive 1/2-column card grid for matte-topbar / glass-island */
        <ul aria-label="托管应用列表" className="grid gap-3.5 lg:grid-cols-2">
          {agents.map((agent) => {
            const process = running.find(({ id }) => id === agent.id);
            const canLaunch =
              Boolean(agent.exePath) || (agent.isUwp && Boolean(agent.uwpPackageName));
            const isBrowser = isBrowserExecutable(agent.exePath);
            const usesIsolated = isBrowser && (agent.isolatedProfile ?? false);
            const hitProxy =
              process !== undefined &&
              (process.totalConnections > 0 || process.activeConnections > 0);
            const isLaunching = busy === "launch-" + agent.id;

            return (
              <li key={agent.id} className="aph-card-interactive flex flex-col gap-3 p-4">
                <div className="flex items-start gap-3">
                  <AgentIcon
                    id={agent.id}
                    name={agent.name}
                    exePath={agent.exePath}
                    isUwp={agent.isUwp}
                    iconDataUrl={iconUrls[iconCacheKey(agent)]}
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <h2 className="wrap-anywhere text-sm font-semibold text-ink">
                        {agent.name}
                      </h2>
                      {agent.isUwp && <span className="aph-badge aph-badge-accent">UWP</span>}
                      {usesIsolated && <span className="aph-badge aph-badge-info">独立配置</span>}
                    </div>
                    <p className="mt-1 line-clamp-2 wrap-anywhere font-mono text-xs text-tertiary">
                      {agent.exePath || "尚未选择可执行文件"}
                    </p>
                    {agent.isUwp && (agent.uwpAumid || agent.uwpPackageName) && (
                      <p className="mt-0.5 line-clamp-1 wrap-anywhere font-mono text-xs text-tertiary opacity-80">
                        {agent.uwpAumid || agent.uwpPackageName}
                      </p>
                    )}
                  </div>
                  <span className="shrink-0" role="status">
                    {isLaunching ? (
                      <span className="aph-badge aph-badge-warning">
                        <Loader2
                          size={11}
                          className="animate-spin motion-reduce:animate-none"
                          aria-hidden
                        />
                        <span>{coreRunning ? "正在启动…" : "启动内核与应用…"}</span>
                      </span>
                    ) : process ? (
                      <span className="aph-badge aph-badge-success aph-tabular">
                        <CheckCircle2 size={11} strokeWidth={2.1} aria-hidden />
                        <span>
                          运行中 · PID{"\u00A0"}
                          {process.pid}
                        </span>
                      </span>
                    ) : (
                      <span className="aph-badge aph-badge-neutral">
                        <Square size={9} strokeWidth={2.2} aria-hidden />
                        <span>已停止</span>
                      </span>
                    )}
                  </span>
                </div>

                {process && (
                  <div className="flex flex-wrap items-center gap-2">
                    <span
                      className={
                        hitProxy ? "aph-badge aph-badge-success" : "aph-badge aph-badge-neutral"
                      }
                    >
                      {hitProxy ? (
                        <CheckCircle2 size={11} aria-hidden />
                      ) : (
                        <Radio size={12} aria-hidden />
                      )}
                      <span className="aph-tabular">
                        {hitProxy
                          ? `活跃 ${process.activeConnections} / 累计 ${process.totalConnections}\u00A0连接`
                          : "受控启动 · 待产生代理请求"}
                      </span>
                    </span>
                  </div>
                )}

                <div className="mt-auto flex flex-wrap gap-2 border-t border-[var(--border-subtle)] pt-2">
                  {process ? (
                    <button
                      type="button"
                      className={secondaryBtn}
                      disabled={!!busy}
                      onClick={() =>
                        void run("stop", async () => {
                          await killAgent(process.pid, process.instanceId);
                          await refreshRunning();
                        })
                      }
                    >
                      <CircleStop size={15} aria-hidden />
                      <span>停止 Agent</span>
                    </button>
                  ) : (
                    <button
                      type="button"
                      className={primaryBtn}
                      disabled={!!busy || !canLaunch}
                      onClick={() => void handleLaunch(agent)}
                    >
                      <Play size={15} aria-hidden />
                      <span>代理启动</span>
                    </button>
                  )}
                  <button
                    type="button"
                    className={secondaryBtn}
                    disabled={!!busy || !!draft}
                    onClick={() => edit(agent)}
                  >
                    编辑
                  </button>
                  <button
                    type="button"
                    className={secondaryBtn}
                    disabled={!!busy || !!process || !!draft}
                    onClick={() =>
                      void run("deleting", async () => {
                        await deleteAgent(agent.id);
                        setAgents(await getAgents());
                      })
                    }
                  >
                    删除
                  </button>
                  {agent.isUwp && (
                    <button
                      type="button"
                      className={secondaryBtn}
                      disabled={!!busy || !agent.uwpPackageName}
                      onClick={() =>
                        void run("loopback", async () => {
                          setNotice(await fixUwpLoopback(agent.uwpPackageName));
                        })
                      }
                    >
                      UWP 回环豁免
                    </button>
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      )}

      <ScanDialog model={model} />
      <AgentEditor model={model} />
      <ConflictDialog model={model} />
    </div>
  );
}

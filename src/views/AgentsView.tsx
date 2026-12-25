import {
  AlertTriangle,
  CheckCircle2,
  CircleStop,
  FolderOpen,
  Info,
  Loader2,
  Package,
  Play,
  Plus,
  Radio,
  ScanSearch,
  Square,
  Terminal,
  X,
  XCircle,
} from "lucide-react";
import { useCallback, useEffect, useId, useRef, useState, type FormEvent } from "react";
import {
  deleteAgent,
  detectAgents,
  fixUwpLoopback,
  getAgentIcons,
  getAgents,
  getRunningAgents,
  isBrowserExecutable,
  killAgent,
  launchAgent,
  listUwpApps,
  onAgentsChanged,
  parseAgentLaunchError,
  pickAgentExe,
  relaunchAgentTakeover,
  saveAgent,
  type AgentConfig,
  type AgentStatus,
  type DetectedAgent,
  type InstalledUwpApp,
} from "../api/agents";
import AgentIcon, { iconCacheKey } from "../components/AgentIcon";
import { isTauriRuntime, type UiThemePreset } from "../appearance";
import { dangerBtn, ghostBtn, primaryBtn, secondaryBtn, textInput } from "../components/ui";

function formatCount(count: number, unit: string): string {
  return `${count}\u00A0${unit}`;
}

function samePath(left: string, right: string) {
  return left.trim().toLowerCase() === right.trim().toLowerCase();
}

function detectionStatus(
  detected: DetectedAgent,
  existing: AgentConfig[],
): "new" | "update" | "configured" {
  const matched = existing.find((item) => item.id === detected.id);
  if (!matched) {
    const sameTarget = existing.some(
      (item) =>
        (detected.uwpPackageName && samePath(item.uwpPackageName, detected.uwpPackageName)) ||
        samePath(item.exePath, detected.exePath),
    );
    return sameTarget ? "configured" : "new";
  }
  const sameExe = samePath(matched.exePath, detected.exePath);
  const sameUwp =
    matched.isUwp === detected.isUwp &&
    samePath(matched.uwpPackageName, detected.uwpPackageName) &&
    samePath(matched.uwpAumid ?? "", detected.uwpAumid ?? "");
  return sameExe && sameUwp ? "configured" : "update";
}

interface ConflictPrompt {
  agentId: string;
  agentName: string;
  message: string;
  timedOut: boolean;
}

export interface AgentsViewProps {
  uiPreset: UiThemePreset;
  coreRunning: boolean;
  onRunningCountChange?: (count: number) => void;
}

export default function AgentsView({
  uiPreset,
  coreRunning,
  onRunningCountChange,
}: AgentsViewProps) {
  const [agents, setAgents] = useState<AgentConfig[]>([]);
  const [running, setRunning] = useState<AgentStatus[]>([]);
  const [iconUrls, setIconUrls] = useState<Record<string, string>>({});
  const [draft, setDraft] = useState<AgentConfig>();
  const [detected, setDetected] = useState<DetectedAgent[] | null>(null);
  const [selectedDetected, setSelectedDetected] = useState<Record<string, boolean>>({});
  const [uwpApps, setUwpApps] = useState<InstalledUwpApp[] | null>(null);
  const [uwpQuery, setUwpQuery] = useState("");
  const [busy, setBusy] = useState<string>("loading");
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");

  const [conflict, setConflict] = useState<ConflictPrompt | null>(null);
  const [takeoverBusy, setTakeoverBusy] = useState(false);

  const editorDialogRef = useRef<HTMLDialogElement>(null);
  const editorNameInputRef = useRef<HTMLInputElement>(null);
  const detectDialogRef = useRef<HTMLDialogElement>(null);
  const conflictDialogRef = useRef<HTMLDialogElement>(null);
  const conflictCancelBtnRef = useRef<HTMLButtonElement>(null);

  const editorTitleId = useId();
  const detectTitleId = useId();
  const conflictTitleId = useId();
  const refresh = useRef(0);
  const requestedIconKeys = useRef<Set<string>>(new Set());

  const refreshRunning = useCallback(async () => {
    const request = ++refresh.current;
    const current = await getRunningAgents();
    if (request === refresh.current) setRunning(current);
  }, []);

  useEffect(() => {
    onRunningCountChange?.(running.length);
  }, [onRunningCountChange, running.length]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const pool = [...agents, ...(detected ?? [])];
    if (pool.length === 0) return;
    const pendingRequests = pool
      .filter(
        (item) =>
          Boolean(item.exePath.trim()) || (item.isUwp && Boolean(item.uwpPackageName.trim())),
      )
      .map((item) => ({
        key: iconCacheKey(item),
        exePath: item.exePath,
        isUwp: item.isUwp,
        uwpPackageName: item.uwpPackageName,
        uwpAumid: item.uwpAumid ?? "",
      }))
      .filter((req, index, list) => list.findIndex((other) => other.key === req.key) === index)
      .filter((req) => !requestedIconKeys.current.has(req.key));

    if (pendingRequests.length === 0) return;
    for (const req of pendingRequests) {
      requestedIconKeys.current.add(req.key);
    }
    let cancelled = false;
    void getAgentIcons(pendingRequests)
      .then((resolved) => {
        if (cancelled || Object.keys(resolved).length === 0) return;
        setIconUrls((prev) => ({ ...prev, ...resolved }));
      })
      .catch(() => {
        for (const req of pendingRequests) {
          requestedIconKeys.current.delete(req.key);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [agents, detected]);

  useEffect(() => {
    const dialog = editorDialogRef.current;
    if (!dialog) return;
    if (draft) {
      if (!dialog.open) {
        dialog.showModal();
        editorNameInputRef.current?.focus();
      }
    } else if (dialog.open) {
      dialog.close();
    }
  }, [draft]);

  const hasDetected = Boolean(detected && detected.length > 0);
  useEffect(() => {
    const dialog = detectDialogRef.current;
    if (!dialog) return;
    if (hasDetected) {
      if (!dialog.open) {
        dialog.showModal();
      }
    } else if (dialog.open) {
      dialog.close();
    }
  }, [hasDetected]);

  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    async function load() {
      try {
        const dispose = await onAgentsChanged(() => {
          void refreshRunning().catch((cause) => {
            if (active) setError(String(cause));
          });
        });
        if (!active) {
          dispose();
          return;
        }
        stop = dispose;
        const saved = await getAgents();
        if (active) setAgents(saved);
        await refreshRunning();
      } catch (cause) {
        if (active) setError(String(cause));
      } finally {
        if (active) setBusy("");
      }
    }
    void load();
    const poll = window.setInterval(() => {
      void refreshRunning().catch(() => {});
    }, 2000);
    return () => {
      active = false;
      refresh.current++;
      window.clearInterval(poll);
      stop?.();
    };
  }, [refreshRunning]);

  async function run(label: string, work: () => Promise<void>) {
    setBusy(label);
    setNotice("");
    setError("");
    try {
      await work();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setBusy("");
    }
  }

  async function handleLaunch(agent: AgentConfig) {
    setBusy("launch-" + agent.id);
    setNotice("");
    setError("");
    try {
      await launchAgent(agent.id);
      await refreshRunning();
    } catch (cause) {
      const parsed = parseAgentLaunchError(cause);
      if (parsed.kind === "conflict") {
        setConflict({
          agentId: agent.id,
          agentName: agent.name,
          message: parsed.message,
          timedOut: false,
        });
        const dialog = conflictDialogRef.current;
        if (dialog && !dialog.open) {
          dialog.showModal();
          conflictCancelBtnRef.current?.focus();
        }
      } else {
        setError(parsed.message);
      }
    } finally {
      setBusy("");
    }
  }

  async function handleTakeover(force: boolean) {
    if (!conflict) return;
    setTakeoverBusy(true);
    setError("");
    try {
      await relaunchAgentTakeover(conflict.agentId, force);
      conflictDialogRef.current?.close();
      setConflict(null);
      await refreshRunning();
      setNotice(`已关闭旧实例并通过代理由受控通道重启「${conflict.agentName}」。`);
    } catch (cause) {
      const parsed = parseAgentLaunchError(cause);
      if (parsed.kind === "timeout") {
        setConflict((prev) =>
          prev
            ? {
                ...prev,
                message: parsed.message,
                timedOut: true,
              }
            : null,
        );
      } else {
        conflictDialogRef.current?.close();
        setConflict(null);
        setError(parsed.message);
      }
    } finally {
      setTakeoverBusy(false);
    }
  }

  function add() {
    setNotice("");
    setError("");
    setDetected(null);
    setUwpApps(null);
    setUwpQuery("");
    setDraft({
      id: crypto.randomUUID(),
      name: "",
      exePath: "",
      args: [],
      proxyChildren: true,
      isUwp: false,
      uwpPackageName: "",
      uwpAumid: "",
      isolatedProfile: null,
    });
  }

  function edit(agent: AgentConfig) {
    setNotice("");
    setError("");
    setDetected(null);
    setUwpApps(null);
    setUwpQuery("");
    setDraft({
      ...agent,
      uwpAumid: agent.uwpAumid ?? "",
      isolatedProfile:
        agent.isolatedProfile ?? (isBrowserExecutable(agent.exePath) ? false : null),
    });
  }

  function scan() {
    void run("detecting", async () => {
      const found = await detectAgents();
      setDraft(undefined);
      setUwpApps(null);
      setDetected(found);
      const initial: Record<string, boolean> = {};
      for (const item of found) {
        initial[item.id] = detectionStatus(item, agents) !== "configured";
      }
      setSelectedDetected(initial);
      if (found.length === 0) {
        setNotice("未在本机检测到常见 AI Agent，可手动新建或选择 UWP 应用。");
      }
    });
  }

  function importDetected() {
    if (!detected) return;
    const chosen = detected.filter((item) => selectedDetected[item.id]);
    if (chosen.length === 0) return;
    void run("importing", async () => {
      for (const item of chosen) {
        const existing = agents.find((agent) => agent.id === item.id);
        await saveAgent({
          id: item.id,
          name: existing?.name || item.name,
          exePath: item.exePath,
          args: existing ? existing.args : item.args,
          proxyChildren: true,
          isUwp: item.isUwp,
          uwpPackageName: item.uwpPackageName,
          uwpAumid: item.uwpAumid ?? "",
          isolatedProfile:
            existing?.isolatedProfile !== undefined && existing?.isolatedProfile !== null
              ? existing.isolatedProfile
              : (item.isolatedProfile ?? null),
        });
      }
      setAgents(await getAgents());
      detectDialogRef.current?.close();
      setDetected(null);
      setNotice(`已导入/更新 ${formatCount(chosen.length, "个")} Agent 配置。`);
    });
  }

  function openUwpPicker() {
    if (uwpApps) {
      setUwpApps(null);
      return;
    }
    void run("uwp-list", async () => {
      const apps = await listUwpApps();
      setUwpApps(apps);
      setUwpQuery("");
    });
  }

  function selectUwpApp(app: InstalledUwpApp) {
    setDraft(
      (current) =>
        current && {
          ...current,
          name: current.name.trim() ? current.name : app.displayName,
          exePath: app.launchPath,
          isUwp: true,
          uwpPackageName: app.packageFamilyName,
          uwpAumid: app.aumid,
        },
    );
    setUwpApps(null);
  }

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft) return;
    void run("saving", async () => {
      await saveAgent({ ...draft, proxyChildren: true });
      setAgents(await getAgents());
      editorDialogRef.current?.close();
      setDraft(undefined);
      setUwpApps(null);
      setUwpQuery("");
      setNotice("Agent 配置已保存。");
    });
  }

  const selectedCount = detected ? detected.filter((item) => selectedDetected[item.id]).length : 0;
  const filteredUwp = uwpApps?.filter((app) => {
    const q = uwpQuery.trim().toLowerCase();
    if (!q) return true;
    return (
      app.displayName.toLowerCase().includes(q) ||
      app.packageFamilyName.toLowerCase().includes(q)
    );
  });

  const draftIsBrowser = draft ? isBrowserExecutable(draft.exePath) : false;
  const isEditingExisting = draft ? agents.some(({ id }) => id === draft.id) : false;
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
                            await killAgent(process.pid);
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
                          await killAgent(process.pid);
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

      {/* ==================== Auto-Detect Dialog ==================== */}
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
                  const status = detectionStatus(item, agents);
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

      {/* ==================== Agent Editor Dialog ==================== */}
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

      {/* ==================== Conflict Takeover Dialog ==================== */}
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
    </div>
  );
}

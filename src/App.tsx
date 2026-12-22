import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  CircleStop,
  Download,
  ExternalLink,
  Network,
  Play,
  Radio,
  RefreshCw,
  Settings2,
  ShieldCheck,
  Sparkles,
  Stethoscope,
} from "lucide-react";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { getRunningAgents } from "./api/agents";
import { stopMonitorSession, syncMonitor } from "./api/monitorStore";
import {
  confirmAppExit,
  coreStart,
  coreStatus,
  coreStop,
  getRunningAgentSummaries,
  getSettings,
  onCoreChanged,
  onExitRequestedWithAgents,
  saveSettings,
  testProxyChain,
  type CoreStatus,
  type ProxySelfTestResult,
  type RoutingMode,
  type RunningAgentSummary,
  type ShutdownMode,
} from "./api/tauri";
import {
  checkForUpdates,
  downloadUpdate,
  getUpdateState,
  installDownloadedUpdate,
  onTrayOpenUpdate,
  onUpdateStateChanged,
  openReleasePage,
  setInstallOnExit,
  skipUpdateVersion,
  type UpdateState,
} from "./api/updater";
import AgentsView from "./views/AgentsView";
import LogsView from "./views/LogsView";
import NodesView from "./views/NodesView";

const secondaryBtn =
  "inline-flex cursor-pointer items-center justify-center gap-2 rounded-lg border border-line bg-white px-3.5 py-2 text-sm font-medium text-muted hover:border-indigo-300 hover:text-accent disabled:cursor-not-allowed disabled:opacity-50";
const primaryBtn =
  "inline-flex cursor-pointer items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-50";
const textInput =
  "min-w-0 rounded-lg border border-line bg-white px-3 py-2 text-sm text-slate-900 focus:border-accent focus:outline-1 focus:outline-accent";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function formatCheckedAt(unixSecs: number | null): string {
  if (!unixSecs) return "尚未检查";
  try {
    return new Intl.DateTimeFormat("zh-CN", {
      dateStyle: "short",
      timeStyle: "short",
    }).format(new Date(unixSecs * 1000));
  } catch {
    return new Date(unixSecs * 1000).toLocaleString();
  }
}

export default function App() {
  const [status, setStatus] = useState<CoreStatus>();
  const [view, setView] = useState<"core" | "nodes" | "agents" | "logs">("core");
  const [pending, setPending] = useState<"start" | "stop" | "testing" | "savingSettings">();
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [portWarning, setPortWarning] = useState("");
  const [selfTest, setSelfTest] = useState<ProxySelfTestResult | null>(null);

  const [mixedPortInput, setMixedPortInput] = useState("10818");
  const [routingMode, setRoutingMode] = useState<RoutingMode>("global");
  const [directRulesText, setDirectRulesText] = useState("");
  const [autoStartOnBoot, setAutoStartOnBoot] = useState(false);
  const [autoStartCore, setAutoStartCore] = useState(false);
  const [autoCheckUpdates, setAutoCheckUpdates] = useState(true);

  const [updateState, setUpdateState] = useState<UpdateState | null>(null);
  const [updateError, setUpdateError] = useState("");
  const [installAgents, setInstallAgents] = useState<RunningAgentSummary[]>([]);
  const [installingMode, setInstallingMode] = useState<ShutdownMode | null>(null);
  const installDialogRef = useRef<HTMLDialogElement>(null);
  const installDialogTitleId = useId();
  const updateSectionRef = useRef<HTMLElement>(null);

  const [exitAgents, setExitAgents] = useState<RunningAgentSummary[]>([]);
  const [exitingMode, setExitingMode] = useState<ShutdownMode | null>(null);
  const exitDialogRef = useRef<HTMLDialogElement>(null);
  const exitDialogTitleId = useId();
  const operation = useRef(0);

  useEffect(() => {
    let cancelled = false;
    let unlistenCore: (() => void) | undefined;
    let unlistenExit: (() => void) | undefined;
    let unlistenUpdate: (() => void) | undefined;
    let unlistenTrayUpdate: (() => void) | undefined;

    async function refresh() {
      const revision = operation.current;
      try {
        const next = await coreStatus();
        if (!cancelled && revision === operation.current) setStatus(next);
      } catch (cause) {
        if (!cancelled && revision === operation.current) setError(String(cause));
      }
    }

    async function init() {
      try {
        const cfg = await getSettings();
        if (!cancelled) {
          setMixedPortInput(String(cfg.mixedPort));
          setRoutingMode(cfg.routingMode);
          setDirectRulesText(cfg.directRules.join("\n"));
          setAutoStartOnBoot(cfg.autoStartOnBoot);
          setAutoStartCore(cfg.autoStartCore);
          setAutoCheckUpdates(cfg.autoCheckUpdates);
        }
      } catch (cause) {
        if (!cancelled) setError(String(cause));
      }

      try {
        const initialUpdate = await getUpdateState();
        if (!cancelled) {
          setUpdateState(initialUpdate);
        }
      } catch {
        // Non-fatal: updater status can be retried manually.
      }

      const stopCore = await onCoreChanged((next) => {
        if (!cancelled) setStatus(next);
      });
      if (cancelled) {
        stopCore();
        return;
      }
      unlistenCore = stopCore;

      const stopExit = await onExitRequestedWithAgents((agents) => {
        if (cancelled) return;
        setExitingMode(null);
        setExitAgents(agents);
        const dialog = exitDialogRef.current;
        if (dialog && !dialog.open) {
          dialog.showModal();
        }
      });
      if (cancelled) {
        stopExit();
        return;
      }
      unlistenExit = stopExit;

      const stopUpdate = await onUpdateStateChanged((next) => {
        if (cancelled) return;
        setUpdateState(next);
        if (next.error) {
          setUpdateError(next.error);
        } else if (next.phase !== "error") {
          setUpdateError("");
        }
      });
      if (cancelled) {
        stopUpdate();
        return;
      }
      unlistenUpdate = stopUpdate;

      const stopTrayUpdate = await onTrayOpenUpdate(() => {
        if (cancelled) return;
        setView("core");
        window.setTimeout(() => {
          updateSectionRef.current?.scrollIntoView({ behavior: "smooth", block: "center" });
        }, 50);
        void checkForUpdates(true)
          .then((next) => {
            if (!cancelled) {
              setUpdateState(next);
              setUpdateError("");
            }
          })
          .catch((cause) => {
            if (!cancelled) setUpdateError(String(cause));
          });
      });
      if (cancelled) {
        stopTrayUpdate();
        return;
      }
      unlistenTrayUpdate = stopTrayUpdate;
    }

    void refresh();
    void init();
    const timer = window.setInterval(refresh, 2000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
      unlistenCore?.();
      unlistenExit?.();
      unlistenUpdate?.();
      unlistenTrayUpdate?.();
    };
  }, []);

  async function toggleCore() {
    const stopping = status?.running === true;
    operation.current++;
    setPending(stopping ? "stop" : "start");
    setError("");
    setNotice("");
    setSelfTest(null);
    try {
      if (stopping) {
        const activeAgents = await getRunningAgents().catch(() => []);
        await coreStop();
        setStatus(await coreStatus());
        if (activeAgents.length > 0) {
          setPortWarning(
            `内核已停止；当前仍有 ${activeAgents.length} 个托管应用在运行，重新启动内核后它们将自动恢复代理联网。`,
          );
        }
      } else {
        setPortWarning("");
        setStatus(await coreStart());
      }
    } catch (cause) {
      setError(String(cause));
    } finally {
      operation.current++;
      setPending(undefined);
    }
  }

  async function runSelfTest() {
    setPending("testing");
    setError("");
    setSelfTest(null);
    try {
      setSelfTest(await testProxyChain());
    } catch (cause) {
      setError(String(cause));
    } finally {
      setPending(undefined);
    }
  }

  async function submitSettings(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const parsedPort = Number.parseInt(mixedPortInput.trim(), 10);
    if (!Number.isInteger(parsedPort) || parsedPort < 1024 || parsedPort > 65535) {
      setError("混合代理端口必须是 1024 到 65535 之间的整数。");
      return;
    }

    operation.current++;
    setPending("savingSettings");
    setError("");
    setNotice("");
    setPortWarning("");
    setSelfTest(null);
    try {
      const directRules = directRulesText
        .split(/\r?\n/)
        .map((line) => line.trim())
        .filter((line) => line.length > 0 && !line.startsWith("#"));
      const result = await saveSettings({
        mixedPort: parsedPort,
        routingMode,
        directRules,
        autoStartOnBoot,
        autoStartCore,
        autoCheckUpdates,
      });
      setStatus(result.coreStatus);
      setMixedPortInput(String(result.settings.mixedPort));
      setRoutingMode(result.settings.routingMode);
      setDirectRulesText(result.settings.directRules.join("\n"));
      setAutoStartOnBoot(result.settings.autoStartOnBoot);
      setAutoStartCore(result.settings.autoStartCore);
      setAutoCheckUpdates(result.settings.autoCheckUpdates);
      setNotice(
        result.coreStatus.running
          ? "代理与分流设置已保存并实时生效。"
          : "代理与分流设置已保存，将在启动内核时生效。",
      );
      if (result.portChangedWithRunningAgents > 0) {
        setPortWarning(
          `混合端口已切换为 ${result.settings.mixedPort}；当前有 ${result.portChangedWithRunningAgents} 个已运行的托管应用仍指向旧端口，请在「应用」页重新代理启动以切换到新端口。`,
        );
      }
    } catch (cause) {
      setError(String(cause));
    } finally {
      operation.current++;
      setPending(undefined);
    }
  }

  function handleExitChoice(mode: ShutdownMode) {
    setExitingMode(mode);
    void confirmAppExit(mode);
  }

  async function handleCheckUpdates() {
    setUpdateError("");
    try {
      const next = await checkForUpdates(true);
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
      const refreshed = await getUpdateState().catch(() => null);
      if (refreshed) setUpdateState(refreshed);
    }
  }

  async function handleDownloadUpdate() {
    setUpdateError("");
    try {
      const next = await downloadUpdate((progress) => {
        setUpdateState((prev) =>
          prev
            ? {
                ...prev,
                phase: progress.finished ? "readyToInstall" : "downloading",
                downloadedBytes: progress.downloadedBytes,
                totalBytes: progress.totalBytes,
              }
            : prev,
        );
      });
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
      const refreshed = await getUpdateState().catch(() => null);
      if (refreshed) setUpdateState(refreshed);
    }
  }

  async function handleInstallUpdateClick() {
    setUpdateError("");
    try {
      const agents = await getRunningAgentSummaries();
      if (agents.length > 0) {
        setInstallingMode(null);
        setInstallAgents(agents);
        const dialog = installDialogRef.current;
        if (dialog && !dialog.open) {
          dialog.showModal();
        }
        return;
      }
      await executeInstall("proxyOnly");
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  async function executeInstall(mode: ShutdownMode) {
    setInstallingMode(mode);
    setUpdateError("");
    try {
      await installDownloadedUpdate(mode);
    } catch (cause) {
      setInstallingMode(null);
      installDialogRef.current?.close();
      setUpdateError(String(cause));
      const refreshed = await getUpdateState().catch(() => null);
      if (refreshed) setUpdateState(refreshed);
    }
  }

  async function handleSkipVersion(version: string) {
    setUpdateError("");
    try {
      const next = await skipUpdateVersion(version);
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  async function handleToggleInstallOnExit(enabled: boolean) {
    setUpdateError("");
    try {
      const next = await setInstallOnExit(enabled);
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  async function handleOpenRelease(url: string) {
    try {
      await openReleasePage(url);
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  function jumpToUpdateSection() {
    setView("core");
    window.setTimeout(() => {
      updateSectionRef.current?.scrollIntoView({ behavior: "smooth", block: "center" });
    }, 50);
  }

  const updatePhase = updateState?.phase ?? "idle";
  const activeUpdate = updateState?.update ?? null;
  const updateBusy =
    updatePhase === "checking" || updatePhase === "downloading" || updatePhase === "installing";
  const isUpdateSkipped = Boolean(
    activeUpdate && updateState?.skippedVersion === activeUpdate.version,
  );
  const hasVisibleUpdate = Boolean(
    activeUpdate &&
      !isUpdateSkipped &&
      (updatePhase === "available" ||
        updatePhase === "downloading" ||
        updatePhase === "readyToInstall" ||
        updatePhase === "installing"),
  );
  const downloadPercent =
    updateState?.totalBytes && updateState.totalBytes > 0
      ? Math.min(100, Math.round((updateState.downloadedBytes / updateState.totalBytes) * 100))
      : null;

  const running = status?.running === true;
  const starting = status?.starting === true || pending === "start";

  useEffect(() => {
    syncMonitor(running, status?.pid ?? null);
  }, [running, status?.pid]);

  useEffect(() => () => stopMonitorSession(), []);

  const label = starting
    ? "正在启动"
    : pending === "stop"
      ? "正在停止"
      : running
        ? "运行中"
        : status
          ? "已停止"
          : "待连接";

  return (
    <div className="min-h-screen">
      <header className="border-b border-line bg-panel">
        <div className="mx-auto flex max-w-4xl flex-wrap items-center justify-between gap-3 px-6 py-5 sm:px-10">
          <div className="flex items-center gap-3">
            <span className="grid size-9 place-items-center rounded-xl bg-accent text-white">
              <Network size={19} aria-hidden />
            </span>
            <span className="text-lg font-semibold tracking-tight">AgentProxyHub</span>
            {updateState?.currentVersion && (
              <button
                type="button"
                onClick={jumpToUpdateSection}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-full border border-line bg-slate-50 px-2.5 py-0.5 font-mono text-xs text-muted hover:border-indigo-300 hover:text-accent"
                title={hasVisibleUpdate ? `发现新版本 v${activeUpdate?.version}` : "查看应用更新"}
              >
                v{updateState.currentVersion}
                {hasVisibleUpdate && (
                  <span className="size-2 rounded-full bg-accent" aria-hidden />
                )}
              </button>
            )}
          </div>
          <nav aria-label="主导航" className="flex gap-1 rounded-lg bg-slate-100 p-1">
            {(
              [
                ["core", "内核"],
                ["nodes", "节点"],
                ["agents", "应用"],
                ["logs", "监控"],
              ] as const
            ).map(([id, title]) => (
              <button
                key={id}
                type="button"
                aria-current={view === id ? "page" : undefined}
                className="cursor-pointer rounded-md px-4 py-1.5 text-sm font-medium text-muted hover:text-accent aria-[current=page]:bg-panel aria-[current=page]:text-accent aria-[current=page]:shadow-sm"
                onClick={() => setView(id)}
              >
                {title}
              </button>
            ))}
          </nav>
        </div>
      </header>

      <main className="mx-auto max-w-4xl px-6 py-10 sm:px-10">
        {hasVisibleUpdate && activeUpdate && (
          <section
            aria-label="应用更新提示"
            className="mb-6 rounded-2xl border border-indigo-200 bg-tint/70 p-4 shadow-sm"
          >
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <Sparkles size={17} className="shrink-0 text-accent" aria-hidden />
                  <span className="text-sm font-semibold text-slate-900">
                    发现新版本 v{activeUpdate.version}
                  </span>
                  <span className="rounded-full bg-white/80 px-2 py-0.5 font-mono text-xs text-muted">
                    当前 v{activeUpdate.currentVersion}
                  </span>
                  <span className="rounded-full bg-white/80 px-2 py-0.5 text-xs text-muted">
                    {activeUpdate.networkRoute === "localProxy" ? "经本地代理检测" : "直连检测"}
                  </span>
                </div>
                {activeUpdate.notes.trim() && (
                  <details className="mt-2 text-xs text-slate-700">
                    <summary className="cursor-pointer select-none font-medium text-accent hover:underline">
                      查看更新内容
                    </summary>
                    <pre className="mt-2 max-h-40 overflow-y-auto whitespace-pre-wrap rounded-lg border border-indigo-100 bg-white/90 p-3 font-sans text-xs leading-relaxed text-slate-700">
                      {activeUpdate.notes.trim()}
                    </pre>
                  </details>
                )}
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {updatePhase === "available" && updateState?.updaterSupported && (
                  <>
                    <button
                      type="button"
                      className={primaryBtn}
                      onClick={() => void handleDownloadUpdate()}
                    >
                      <Download size={16} aria-hidden />
                      下载更新
                    </button>
                    <button
                      type="button"
                      className={secondaryBtn}
                      onClick={() => void handleSkipVersion(activeUpdate.version)}
                    >
                      跳过此版本
                    </button>
                  </>
                )}
                {updatePhase === "available" && !updateState?.updaterSupported && (
                  <>
                    <button
                      type="button"
                      className={primaryBtn}
                      onClick={() => void handleOpenRelease(activeUpdate.releaseUrl)}
                    >
                      <ExternalLink size={16} aria-hidden />
                      前往 Release 下载
                    </button>
                    <button
                      type="button"
                      className={secondaryBtn}
                      onClick={() => void handleSkipVersion(activeUpdate.version)}
                    >
                      跳过此版本
                    </button>
                  </>
                )}
                {updatePhase === "readyToInstall" && (
                  <>
                    <button
                      type="button"
                      className={secondaryBtn}
                      onClick={() => void handleToggleInstallOnExit(!updateState?.installOnExit)}
                    >
                      {updateState?.installOnExit ? "已设为退出时安装" : "退出时自动安装"}
                    </button>
                    <button
                      type="button"
                      className={primaryBtn}
                      onClick={() => void handleInstallUpdateClick()}
                    >
                      <RefreshCw size={16} aria-hidden />
                      立即重启并更新
                    </button>
                  </>
                )}
                {updatePhase === "installing" && (
                  <span className="text-sm font-medium text-accent" role="status">
                    正在停止内核并拉起安装程序…
                  </span>
                )}
              </div>
            </div>

            {updatePhase === "downloading" && (
              <div className="mt-3 grid gap-1.5">
                <div className="flex items-center justify-between text-xs text-slate-700" role="status">
                  <span>正在下载并准备验签…</span>
                  <span className="font-mono">
                    {formatBytes(updateState?.downloadedBytes ?? 0)}
                    {updateState?.totalBytes ? ` / ${formatBytes(updateState.totalBytes)}` : ""}
                    {downloadPercent !== null ? ` (${downloadPercent}%)` : ""}
                  </span>
                </div>
                {updateState?.totalBytes && updateState.totalBytes > 0 ? (
                  <progress
                    className="update-progress"
                    max={updateState.totalBytes}
                    value={updateState.downloadedBytes}
                    aria-label="更新包下载进度"
                  />
                ) : (
                  <progress className="update-progress" aria-label="更新包下载进度" />
                )}
              </div>
            )}
          </section>
        )}

        {view === "logs" ? (
          <LogsView key={status?.pid ?? "offline"} coreRunning={running} />
        ) : view === "agents" ? (
          <AgentsView coreRunning={running} />
        ) : view === "nodes" ? (
          <NodesView key={status?.pid ?? "offline"} corePid={status?.pid ?? null} />
        ) : (
          <>
            <h1 className="mb-6 text-3xl font-semibold tracking-tight">代理内核</h1>

            {status?.watchdogError && (
              <div
                className="mb-4 flex items-start gap-2.5 rounded-xl border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-900"
                role="alert"
              >
                <AlertTriangle size={18} className="mt-0.5 shrink-0" aria-hidden />
                <span>{status.watchdogError}</span>
              </div>
            )}

            {portWarning && (
              <div
                className="mb-4 flex items-start gap-2.5 rounded-xl border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-900"
                role="status"
              >
                <AlertTriangle size={18} className="mt-0.5 shrink-0" aria-hidden />
                <span>{portWarning}</span>
              </div>
            )}

            <section
              className="rounded-2xl border border-line bg-panel shadow-sm"
              aria-labelledby="mihomo-title"
            >
              <div className="flex flex-wrap items-center justify-between gap-5 p-6">
                <div className="flex items-center gap-4">
                  <span className="grid size-12 place-items-center rounded-xl bg-tint text-accent">
                    <Activity size={23} aria-hidden />
                  </span>
                  <div>
                    <h2 id="mihomo-title" className="text-xl font-semibold">
                      mihomo
                    </h2>
                    <div className="mt-1 flex items-center gap-2 text-sm text-muted" role="status">
                      <span
                        className={
                          "size-2 rounded-full " +
                          (running
                            ? "bg-emerald-500"
                            : starting
                              ? "bg-amber-500"
                              : "bg-slate-400")
                        }
                      />
                      {label}
                      {status?.pid && <span className="font-mono">· PID {status.pid}</span>}
                    </div>
                  </div>
                </div>
                <div className="flex flex-wrap gap-2.5">
                  <button
                    type="button"
                    className={secondaryBtn}
                    disabled={!running || !!pending}
                    onClick={() => void runSelfTest()}
                  >
                    <Stethoscope size={17} aria-hidden />
                    {pending === "testing" ? "正在自检…" : "链路自检"}
                  </button>
                  <button
                    type="button"
                    className="inline-flex min-w-32 cursor-pointer items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2.5 text-sm font-semibold text-white hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600 disabled:cursor-wait disabled:opacity-55"
                    disabled={!status || !!pending || status.starting}
                    onClick={() => void toggleCore()}
                  >
                    {running ? <CircleStop size={17} aria-hidden /> : <Play size={17} aria-hidden />}
                    {pending === "start" || pending === "stop"
                      ? label
                      : running
                        ? "停止内核"
                        : "启动内核"}
                  </button>
                </div>
              </div>

              {error && (
                <p className="mx-6 mb-5 rounded-lg bg-red-50 p-3 text-sm text-red-800" role="alert">
                  {error}
                </p>
              )}

              {selfTest && (
                <div
                  className={
                    "mx-6 mb-5 flex items-start gap-2.5 rounded-lg px-3.5 py-2.5 text-sm " +
                    (selfTest.localPortOk &&
                    selfTest.delayMs !== null &&
                    (selfTest.geminiNode == null || selfTest.geminiDelayMs !== null)
                      ? "bg-emerald-50 text-emerald-800"
                      : "bg-amber-50 text-amber-900")
                  }
                  role="status"
                >
                  <CheckCircle2 size={17} className="mt-0.5 shrink-0" aria-hidden />
                  <span>{selfTest.message}</span>
                </div>
              )}

              <dl className="grid gap-px overflow-hidden rounded-b-2xl border-t border-line bg-line sm:grid-cols-2">
                <div className="bg-panel px-6 py-5">
                  <dt className="mb-1 flex items-center gap-2 text-sm text-muted">
                    <Radio size={15} aria-hidden />
                    混合代理端口（HTTP / SOCKS5）
                  </dt>
                  <dd className="font-mono text-sm">127.0.0.1:{status?.mixedPort ?? "—"}</dd>
                </div>
                <div className="bg-panel px-6 py-5">
                  <dt className="mb-1 flex items-center gap-2 text-sm text-muted">
                    <Activity size={15} aria-hidden />
                    内部控制接口（自动避让 9090）
                  </dt>
                  <dd className="font-mono text-sm">
                    {running && status?.controllerPort
                      ? `127.0.0.1:${status.controllerPort}`
                      : "启动时自动分配空闲端口"}
                  </dd>
                </div>
              </dl>
            </section>

            <section
              className="mt-6 rounded-2xl border border-line bg-panel p-6 shadow-sm"
              aria-labelledby="core-settings-title"
            >
              <div className="mb-4 flex items-center gap-2.5">
                <span className="grid size-9 place-items-center rounded-lg bg-tint text-accent">
                  <Settings2 size={18} aria-hidden />
                </span>
                <div>
                  <h2 id="core-settings-title" className="text-lg font-semibold">
                    端口、分流与常驻设置
                  </h2>
                  <p className="text-xs text-muted">
                    内网网段（含 WSL2 172.16/12、Tailscale 100.64/10、IPv6 私网与 .local/.lan）已默认直连保护。
                  </p>
                </div>
              </div>

              {notice && (
                <p className="mb-4 rounded-lg bg-emerald-50 px-3 py-2 text-sm text-emerald-800" role="status">
                  {notice}
                </p>
              )}

              <form onSubmit={(e) => void submitSettings(e)} className="grid gap-4">
                <div className="grid gap-4 sm:grid-cols-2">
                  <label className="grid gap-1.5 text-sm font-medium text-muted">
                    混合代理端口（1024–65535）
                    <input
                      type="number"
                      min={1024}
                      max={65535}
                      required
                      className={textInput + " font-mono"}
                      value={mixedPortInput}
                      onChange={(e) => setMixedPortInput(e.target.value)}
                    />
                  </label>

                  <label className="grid gap-1.5 text-sm font-medium text-muted">
                    托管应用分流模式
                    <select
                      className={textInput}
                      value={routingMode}
                      onChange={(e) => setRoutingMode(e.target.value as RoutingMode)}
                    >
                      <option value="global">全局代理（仅内网与下方白名单直连）</option>
                      <option value="bypassCn">绕过中国大陆域名与 IP（适合国内镜像/开发）</option>
                    </select>
                  </label>
                </div>

                <label className="grid gap-1.5 text-sm font-medium text-muted">
                  自定义直连域名 / IP 白名单（每行一条，支持域名后缀如 gitlab.corp.com、网段如 172.20.0.0/16 或 keyword:词条）
                  <textarea
                    rows={3}
                    spellCheck={false}
                    placeholder={"gitlab.corp.internal\n172.20.0.0/16"}
                    className={textInput + " font-mono text-xs"}
                    value={directRulesText}
                    onChange={(e) => setDirectRulesText(e.target.value)}
                  />
                </label>

                <div className="flex flex-wrap gap-6 text-sm text-slate-700">
                  <label className="flex cursor-pointer items-center gap-2">
                    <input
                      type="checkbox"
                      checked={autoStartOnBoot}
                      onChange={(e) => setAutoStartOnBoot(e.target.checked)}
                    />
                    开机静默自启到系统托盘
                  </label>
                  <label className="flex cursor-pointer items-center gap-2">
                    <input
                      type="checkbox"
                      checked={autoStartCore}
                      onChange={(e) => setAutoStartCore(e.target.checked)}
                    />
                    打开软件时自动启动代理内核
                  </label>
                  <label className="flex cursor-pointer items-center gap-2">
                    <input
                      type="checkbox"
                      checked={autoCheckUpdates}
                      onChange={(e) => setAutoCheckUpdates(e.target.checked)}
                    />
                    启动时静默检查应用更新（每 24 小时一次）
                  </label>
                </div>

                <div className="flex justify-end">
                  <button type="submit" className={primaryBtn} disabled={!!pending}>
                    {pending === "savingSettings" ? "正在保存…" : "保存设置"}
                  </button>
                </div>
              </form>
            </section>

            <section
              ref={updateSectionRef}
              id="app-update-section"
              className="mt-6 rounded-2xl border border-line bg-panel p-6 shadow-sm"
              aria-labelledby="app-update-title"
            >
              <div className="flex flex-wrap items-center justify-between gap-4">
                <div className="flex items-center gap-3">
                  <span className="grid size-9 place-items-center rounded-lg bg-tint text-accent">
                    <Download size={18} aria-hidden />
                  </span>
                  <div>
                    <h2 id="app-update-title" className="text-lg font-semibold">
                      应用更新
                    </h2>
                    <p className="text-xs text-muted">
                      当前版本 <span className="font-mono">v{updateState?.currentVersion ?? "—"}</span>
                      {" · "}上次检查：{formatCheckedAt(updateState?.lastCheckedAt ?? null)}
                      {activeUpdate && (
                        <>
                          {" · "}
                          {activeUpdate.networkRoute === "localProxy" ? "本地代理通道" : "直连通道"}
                        </>
                      )}
                    </p>
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    className={secondaryBtn}
                    onClick={() =>
                      void handleOpenRelease(
                        activeUpdate?.releaseUrl ??
                          updateState?.releasesUrl ??
                          "https://github.com/UDisLying/AgentProxyHub/releases",
                      )
                    }
                  >
                    <ExternalLink size={16} aria-hidden />
                    Releases
                  </button>
                  <button
                    type="button"
                    className={secondaryBtn}
                    disabled={updateBusy}
                    onClick={() => void handleCheckUpdates()}
                  >
                    <RefreshCw
                      size={16}
                      className={updatePhase === "checking" ? "animate-spin" : undefined}
                      aria-hidden
                    />
                    {updatePhase === "checking" ? "正在检查…" : "检查更新"}
                  </button>
                  {updatePhase === "available" && activeUpdate && updateState?.updaterSupported && (
                    <button
                      type="button"
                      className={primaryBtn}
                      onClick={() => void handleDownloadUpdate()}
                    >
                      <Download size={16} aria-hidden />
                      下载 v{activeUpdate.version}
                    </button>
                  )}
                  {updatePhase === "readyToInstall" && activeUpdate && (
                    <>
                      <button
                        type="button"
                        className={secondaryBtn}
                        onClick={() => void handleToggleInstallOnExit(!updateState?.installOnExit)}
                      >
                        {updateState?.installOnExit ? "已设为退出时安装" : "退出时自动安装"}
                      </button>
                      <button
                        type="button"
                        className={primaryBtn}
                        onClick={() => void handleInstallUpdateClick()}
                      >
                        <RefreshCw size={16} aria-hidden />
                        立即重启并更新 v{activeUpdate.version}
                      </button>
                    </>
                  )}
                </div>
              </div>

              {updatePhase === "upToDate" && (
                <p
                  className="mt-4 flex items-center gap-2 rounded-lg bg-emerald-50 px-3 py-2 text-sm text-emerald-800"
                  role="status"
                >
                  <CheckCircle2 size={16} className="shrink-0" aria-hidden />
                  当前已是最新版本（v{updateState?.currentVersion}）。
                </p>
              )}

              {updatePhase === "available" && activeUpdate && (
                <div
                  className="mt-4 rounded-xl border border-indigo-100 bg-tint/40 px-3.5 py-3 text-sm text-slate-800"
                  role="status"
                >
                  <p className="font-medium">
                    检测到新版本 <span className="font-mono">v{activeUpdate.version}</span>
                    {!updateState?.updaterSupported && (
                      <span className="ml-2 text-xs font-normal text-amber-800">
                        （当前为开发构建或尚未配置验签公钥，请前往 Releases 页面下载安装）
                      </span>
                    )}
                  </p>
                  {activeUpdate.notes.trim() && (
                    <pre className="mt-2 max-h-36 overflow-y-auto whitespace-pre-wrap rounded-lg border border-line bg-white p-2.5 font-sans text-xs leading-relaxed text-slate-700">
                      {activeUpdate.notes.trim()}
                    </pre>
                  )}
                </div>
              )}

              {updatePhase === "downloading" && (
                <div className="mt-4 grid gap-1.5">
                  <div className="flex items-center justify-between text-xs text-muted" role="status">
                    <span>正在下载更新包并进行 Minisign 签名校验…</span>
                    <span className="font-mono">
                      {formatBytes(updateState?.downloadedBytes ?? 0)}
                      {updateState?.totalBytes ? ` / ${formatBytes(updateState.totalBytes)}` : ""}
                      {downloadPercent !== null ? ` (${downloadPercent}%)` : ""}
                    </span>
                  </div>
                  {updateState?.totalBytes && updateState.totalBytes > 0 ? (
                    <progress
                      className="update-progress"
                      max={updateState.totalBytes}
                      value={updateState.downloadedBytes}
                      aria-label="更新包下载进度"
                    />
                  ) : (
                    <progress className="update-progress" aria-label="更新包下载进度" />
                  )}
                </div>
              )}

              {updatePhase === "readyToInstall" && activeUpdate && (
                <p
                  className="mt-4 flex items-center gap-2 rounded-lg bg-emerald-50 px-3 py-2 text-sm text-emerald-800"
                  role="status"
                >
                  <CheckCircle2 size={16} className="shrink-0" aria-hidden />
                  {updateState?.installOnExit
                    ? `v${activeUpdate.version} 已下载并验签，已安排在彻底退出 AgentProxyHub 时后台静默安装（也可随时点击「立即重启并更新」）。`
                    : `v${activeUpdate.version} 已下载并通过数字签名校验。点击「立即重启并更新」将自动退出并完成无锁升级，无需手动关闭应用。`}
                </p>
              )}

              {(updateError || updateState?.error) && (
                <div
                  className="mt-4 flex items-start gap-2 rounded-lg bg-red-50 px-3 py-2.5 text-sm text-red-800"
                  role="alert"
                >
                  <AlertTriangle size={16} className="mt-0.5 shrink-0" aria-hidden />
                  <span>{updateError || updateState?.error}</span>
                </div>
              )}

              {updateState && !updateState.pubkeyConfigured && (
                <p className="mt-3 text-xs text-muted">
                  提示：发布正式版本前，请先生成 Minisign 密钥并将公钥写入{" "}
                  <code className="font-mono">src-tauri/tauri.conf.json</code> 的{" "}
                  <code className="font-mono">plugins.updater.pubkey</code>。
                </p>
              )}
            </section>

            <p className="mt-5 flex items-center gap-2 text-sm text-muted">
              <ShieldCheck size={17} aria-hidden />
              仅监听回环地址 · TUN 已关闭 · Windows 系统代理保持原样 · 内核异常退出自动守护重拉
            </p>
          </>
        )}
      </main>

      <dialog
        ref={exitDialogRef}
        aria-labelledby={exitDialogTitleId}
        className="m-auto w-full max-w-lg rounded-2xl border border-line bg-panel p-6 text-slate-900 shadow-xl"
        onClose={(e) => {
          e.currentTarget.returnValue = "";
          if (!exitingMode) {
            setExitAgents([]);
          }
        }}
      >
        <h1 id={exitDialogTitleId} className="text-lg font-semibold">
          检测到托管应用仍在运行
        </h1>
        <p className="mt-2 text-sm text-muted">
          当前有 {exitAgents.length} 个由 AgentProxyHub 启动的应用正在运行：
        </p>
        {exitAgents.length > 0 && (
          <ul className="my-3 max-h-36 overflow-y-auto rounded-xl border border-line bg-slate-50 px-3.5 py-2 text-sm">
            {exitAgents.map((item) => (
              <li key={item.id} className="flex items-center justify-between py-1">
                <span className="font-medium">{item.name}</span>
                <span className="font-mono text-xs text-muted">PID {item.pid}</span>
              </li>
            ))}
          </ul>
        )}
        <p className="text-xs leading-relaxed text-amber-900">
          若选择「仅退出代理」，已打开的应用不会被关闭，但其现有代理连接会中断，且后续网络请求可能退回直连或系统代理。建议先保存应用内的工作。
        </p>
        <div className="mt-5 flex flex-wrap justify-end gap-2">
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
            className={primaryBtn}
            onClick={() => handleExitChoice("gracefulCloseAll")}
          >
            {exitingMode === "gracefulCloseAll" ? "正在关闭应用…" : "优雅关闭应用并退出"}
          </button>
        </div>
      </dialog>
      <dialog
        ref={installDialogRef}
        aria-labelledby={installDialogTitleId}
        className="m-auto w-full max-w-lg rounded-2xl border border-line bg-panel p-6 text-slate-900 shadow-xl"
        onClose={(e) => {
          e.currentTarget.returnValue = "";
          if (!installingMode) {
            setInstallAgents([]);
          }
        }}
      >
        <h1 id={installDialogTitleId} className="text-lg font-semibold">
          安装更新前检测到托管应用仍在运行
        </h1>
        <p className="mt-2 text-sm text-muted">
          当前有 {installAgents.length} 个由 AgentProxyHub 启动的应用正在运行：
        </p>
        {installAgents.length > 0 && (
          <ul className="my-3 max-h-36 overflow-y-auto rounded-xl border border-line bg-slate-50 px-3.5 py-2 text-sm">
            {installAgents.map((item) => (
              <li key={item.id} className="flex items-center justify-between py-1">
                <span className="font-medium">{item.name}</span>
                <span className="font-mono text-xs text-muted">PID {item.pid}</span>
              </li>
            ))}
          </ul>
        )}
        <p className="text-xs leading-relaxed text-amber-900">
          AgentProxyHub 将自动退出并完成无锁升级。选择「保留已启动的 Agent 并更新」不会关闭已打开的 IDE 或浏览器，仅代理短暂中断数秒并在新版重启后自动恢复；若新版更新了 ProxyLane 组件，建议选择「关闭已启动的 Agent 并更新」。
        </p>
        <div className="mt-5 flex flex-wrap justify-end gap-2">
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
            {installingMode === "proxyOnly" ? "正在退出并移交更新器…" : "保留已启动的 Agent 并更新（推荐）"}
          </button>
        </div>
      </dialog>
    </div>
  );
}

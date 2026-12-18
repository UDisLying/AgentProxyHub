import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  CircleStop,
  Network,
  Play,
  Radio,
  Settings2,
  ShieldCheck,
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
import AgentsView from "./views/AgentsView";
import LogsView from "./views/LogsView";
import NodesView from "./views/NodesView";

const secondaryBtn =
  "inline-flex cursor-pointer items-center justify-center gap-2 rounded-lg border border-line bg-white px-3.5 py-2 text-sm font-medium text-muted hover:border-indigo-300 hover:text-accent disabled:cursor-not-allowed disabled:opacity-50";
const primaryBtn =
  "inline-flex cursor-pointer items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-50";
const textInput =
  "min-w-0 rounded-lg border border-line bg-white px-3 py-2 text-sm text-slate-900 focus:border-accent focus:outline-1 focus:outline-accent";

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

  const [exitAgents, setExitAgents] = useState<RunningAgentSummary[]>([]);
  const [exitingMode, setExitingMode] = useState<ShutdownMode | null>(null);
  const exitDialogRef = useRef<HTMLDialogElement>(null);
  const exitDialogTitleId = useId();
  const operation = useRef(0);

  useEffect(() => {
    let cancelled = false;
    let unlistenCore: (() => void) | undefined;
    let unlistenExit: (() => void) | undefined;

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
        }
      } catch (cause) {
        if (!cancelled) setError(String(cause));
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
    }

    void refresh();
    void init();
    const timer = window.setInterval(refresh, 2000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
      unlistenCore?.();
      unlistenExit?.();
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
      });
      setStatus(result.coreStatus);
      setMixedPortInput(String(result.settings.mixedPort));
      setRoutingMode(result.settings.routingMode);
      setDirectRulesText(result.settings.directRules.join("\n"));
      setAutoStartOnBoot(result.settings.autoStartOnBoot);
      setAutoStartCore(result.settings.autoStartCore);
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
                </div>

                <div className="flex justify-end">
                  <button type="submit" className={primaryBtn} disabled={!!pending}>
                    {pending === "savingSettings" ? "正在保存…" : "保存设置"}
                  </button>
                </div>
              </form>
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
    </div>
  );
}

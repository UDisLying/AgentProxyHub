import { Activity, CircleStop, Network, Play, Radio, ShieldCheck } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { stopMonitorSession, syncMonitor } from "./api/monitorStore";
import { coreStart, coreStatus, coreStop, type CoreStatus } from "./api/tauri";
import NodesView from "./views/NodesView";
import AgentsView from "./views/AgentsView";
import LogsView from "./views/LogsView";

export default function App() {
  const [status, setStatus] = useState<CoreStatus>();
  const [view, setView] = useState<"core" | "nodes" | "agents" | "logs">("core");
  const [pending, setPending] = useState<"start" | "stop">();
  const [error, setError] = useState("");
  const operation = useRef(0);

  useEffect(() => {
    let cancelled = false;
    async function refresh() {
      const revision = operation.current;
      try {
        const next = await coreStatus();
        if (!cancelled && revision === operation.current) setStatus(next);
      } catch (cause) {
        if (!cancelled && revision === operation.current) setError(String(cause));
      }
    }
    void refresh();
    const timer = window.setInterval(refresh, 2000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, []);

  async function toggleCore() {
    const stopping = status?.running === true;
    operation.current++;
    setPending(stopping ? "stop" : "start");
    setError("");
    try {
      if (stopping) {
        await coreStop();
        setStatus(await coreStatus());
      } else {
        setStatus(await coreStart());
      }
    } catch (cause) {
      setError(String(cause));
    } finally {
      operation.current++;
      setPending(undefined);
    }
  }

  const running = status?.running === true;

  useEffect(() => {
    syncMonitor(running, status?.pid ?? null);
  }, [running, status?.pid]);

  useEffect(() => () => stopMonitorSession(), []);
  const label = pending === "start"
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
            <span className="grid size-9 place-items-center rounded-xl bg-accent text-white"><Network size={19} aria-hidden /></span>
            <span className="text-lg font-semibold tracking-tight">AgentProxyHub</span>
          </div>
          <nav aria-label="主导航" className="flex gap-1 rounded-lg bg-slate-100 p-1">
            {([["core", "内核"], ["nodes", "节点"], ["agents", "应用"], ["logs", "监控"]] as const).map(([id, title]) => (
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
        {view === "logs" ? <LogsView key={status?.pid ?? "offline"} coreRunning={running} /> :
          view === "agents" ? <AgentsView coreRunning={running} /> :
            view === "nodes" ? <NodesView key={status?.pid ?? "offline"} corePid={status?.pid ?? null} /> : <>
        <h1 className="mb-6 text-3xl font-semibold tracking-tight">代理内核</h1>
        <section className="rounded-2xl border border-line bg-panel shadow-sm" aria-labelledby="mihomo-title">
          <div className="flex flex-wrap items-center justify-between gap-5 p-6">
            <div className="flex items-center gap-4">
              <span className="grid size-12 place-items-center rounded-xl bg-tint text-accent"><Activity size={23} aria-hidden /></span>
              <div>
                <h2 id="mihomo-title" className="text-xl font-semibold">mihomo</h2>
                <div className="mt-1 flex items-center gap-2 text-sm text-muted" role="status">
                  <span className={"size-2 rounded-full " + (running ? "bg-emerald-500" : "bg-slate-400")} />
                  {label}{status?.pid && <span className="font-mono">· PID {status.pid}</span>}
                </div>
              </div>
            </div>
            <button
              type="button"
              className="inline-flex min-w-32 cursor-pointer items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2.5 text-sm font-semibold text-white hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600 disabled:cursor-wait disabled:opacity-55"
              disabled={!status || !!pending}
              onClick={() => void toggleCore()}
            >
              {running ? <CircleStop size={17} aria-hidden /> : <Play size={17} aria-hidden />}
              {pending ? label : running ? "停止内核" : "启动内核"}
            </button>
          </div>
          {error && <p className="mx-6 mb-5 rounded-lg bg-red-50 p-3 text-sm text-red-800" role="alert">{error}</p>}
          <dl className="grid gap-px overflow-hidden rounded-b-2xl border-t border-line bg-line sm:grid-cols-2">
            <div className="bg-panel px-6 py-5">
              <dt className="mb-1 flex items-center gap-2 text-sm text-muted"><Radio size={15} aria-hidden />混合代理</dt>
              <dd className="font-mono text-sm">127.0.0.1:{status?.mixedPort ?? "—"}</dd>
            </div>
            <div className="bg-panel px-6 py-5">
              <dt className="mb-1 flex items-center gap-2 text-sm text-muted"><Activity size={15} aria-hidden />控制接口</dt>
              <dd className="font-mono text-sm">127.0.0.1:{status?.controllerPort ?? "—"}</dd>
            </div>
          </dl>
        </section>
        <p className="mt-5 flex items-center gap-2 text-sm text-muted">
          <ShieldCheck size={17} aria-hidden />
          仅监听回环地址 · TUN 已关闭 · Windows 系统代理保持原样
        </p>
        </>}
      </main>
    </div>
  );
}

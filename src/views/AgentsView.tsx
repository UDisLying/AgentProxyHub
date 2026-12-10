import { CircleStop, FolderOpen, Package, Play, Plus, ScanSearch, Terminal } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import {
  deleteAgent, detectAgents, fixUwpLoopback, getAgents, getRunningAgents, killAgent, launchAgent,
  listUwpApps, onAgentsChanged, pickAgentExe, saveAgent,
  type AgentConfig, type AgentStatus, type DetectedAgent, type InstalledUwpApp,
} from "../api/agents";

const button = "inline-flex cursor-pointer items-center justify-center gap-2 rounded-lg border border-line px-3 py-2 text-sm font-medium text-muted hover:text-accent disabled:cursor-not-allowed disabled:opacity-50";
const primary = "inline-flex cursor-pointer items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-50";
const input = "min-w-0 rounded-lg border border-line bg-white px-3 py-2 text-sm text-slate-900 focus:border-accent focus:outline-1 focus:outline-accent";

function samePath(left: string, right: string) {
  return left.trim().toLowerCase() === right.trim().toLowerCase();
}

function detectionStatus(detected: DetectedAgent, existing: AgentConfig[]): "new" | "update" | "configured" {
  const matched = existing.find((item) => item.id === detected.id);
  if (!matched) {
    const sameTarget = existing.some(
      (item) =>
        (detected.uwpPackageName && samePath(item.uwpPackageName, detected.uwpPackageName))
        || samePath(item.exePath, detected.exePath),
    );
    return sameTarget ? "configured" : "new";
  }
  const sameExe = samePath(matched.exePath, detected.exePath);
  const sameUwp = matched.isUwp === detected.isUwp && samePath(matched.uwpPackageName, detected.uwpPackageName);
  return sameExe && sameUwp ? "configured" : "update";
}

export default function AgentsView({ coreRunning }: { coreRunning: boolean }) {
  const [agents, setAgents] = useState<AgentConfig[]>([]);
  const [running, setRunning] = useState<AgentStatus[]>([]);
  const [draft, setDraft] = useState<AgentConfig>();
  const [detected, setDetected] = useState<DetectedAgent[] | null>(null);
  const [selectedDetected, setSelectedDetected] = useState<Record<string, boolean>>({});
  const [uwpApps, setUwpApps] = useState<InstalledUwpApp[] | null>(null);
  const [uwpQuery, setUwpQuery] = useState("");
  const [busy, setBusy] = useState<string>("loading");
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const refresh = useRef(0);

  const refreshRunning = useCallback(async () => {
    const request = ++refresh.current;
    const current = await getRunningAgents();
    if (request === refresh.current) setRunning(current);
  }, []);

  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    async function load() {
      try {
        const dispose = await onAgentsChanged(() => {
          void refreshRunning().catch((cause) => { if (active) setError(String(cause)); });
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
    return () => {
      active = false;
      refresh.current++;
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

  function add() {
    setDetected(null);
    setUwpApps(null);
    setUwpQuery("");
    setDraft({
      id: crypto.randomUUID(), name: "", exePath: "", args: [],
      proxyChildren: true, isUwp: false, uwpPackageName: "",
    });
  }

  function edit(agent: AgentConfig) {
    setDetected(null);
    setUwpApps(null);
    setUwpQuery("");
    setDraft(agent);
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
          proxyChildren: existing ? existing.proxyChildren : item.proxyChildren,
          isUwp: item.isUwp,
          uwpPackageName: item.uwpPackageName,
        });
      }
      setAgents(await getAgents());
      setDetected(null);
      setNotice(`已导入/更新 ${chosen.length} 个 Agent 配置。`);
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
    setDraft((current) => current && {
      ...current,
      name: current.name.trim() ? current.name : app.displayName,
      exePath: app.launchPath,
      isUwp: true,
      uwpPackageName: app.packageFamilyName,
    });
    setUwpApps(null);
  }

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft) return;
    void run("saving", async () => {
      await saveAgent(draft);
      setAgents(await getAgents());
      setDraft(undefined);
      setUwpApps(null);
      setNotice("Agent 配置已保存。");
    });
  }

  const selectedCount = detected ? detected.filter((item) => selectedDetected[item.id]).length : 0;
  const filteredUwp = uwpApps?.filter((app) => {
    const q = uwpQuery.trim().toLowerCase();
    if (!q) return true;
    return app.displayName.toLowerCase().includes(q)
      || app.packageFamilyName.toLowerCase().includes(q);
  });

  return (
    <>
      <div className="mb-6 flex flex-wrap items-center justify-between gap-4">
        <h1 className="text-3xl font-semibold tracking-tight">Agent</h1>
        <div className="flex flex-wrap gap-2">
          <button type="button" className={button} disabled={!!busy || !!draft} onClick={scan}>
            <ScanSearch size={17} aria-hidden /> {busy === "detecting" ? "正在识别…" : "自动识别 Agent"}
          </button>
          <button type="button" className={primary} disabled={!!busy || !!draft} onClick={add}>
            <Plus size={17} aria-hidden /> 新建 Agent
          </button>
        </div>
      </div>
      {notice && <p className="mb-4 text-sm text-emerald-700" role="status">{notice}</p>}
      {error && <p className="mb-4 rounded-lg bg-red-50 px-3 py-2 text-sm text-red-800" role="alert">{error}</p>}
      {detected && detected.length > 0 && (
        <section className="mb-5 rounded-2xl border border-line bg-panel p-6 shadow-sm" aria-labelledby="detected-agents">
          <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 id="detected-agents" className="text-lg font-semibold">识别到的主流 Agent（{detected.length}）</h2>
              <p className="mt-1 text-sm text-muted">勾选需要导入或更新的 Agent，UWP 应用会自动填充包系列名称与启动别名。</p>
            </div>
            <div className="flex gap-2">
              <button type="button" className={primary} disabled={!!busy || selectedCount === 0} onClick={importDetected}>
                导入选中 ({selectedCount})
              </button>
              <button type="button" className={button} disabled={!!busy} onClick={() => setDetected(null)}>关闭</button>
            </div>
          </div>
          <ul className="grid gap-2">
            {detected.map((item) => {
              const status = detectionStatus(item, agents);
              const badge = status === "configured"
                ? { text: "已配置", style: "bg-slate-100 text-slate-600" }
                : status === "update"
                  ? { text: "可更新", style: "bg-amber-50 text-amber-800" }
                  : { text: "可导入", style: "bg-emerald-50 text-emerald-700" };
              return (
                <li key={item.id} className="rounded-xl border border-line bg-slate-50/60 p-3.5">
                  <label className="flex cursor-pointer items-start gap-3">
                    <input
                      type="checkbox"
                      className="mt-1"
                      checked={!!selectedDetected[item.id]}
                      onChange={(event) => setSelectedDetected({ ...selectedDetected, [item.id]: event.target.checked })}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="font-medium text-slate-900">{item.name}</span>
                        <span className="rounded-md bg-tint px-2 py-0.5 text-xs font-medium text-accent">{item.source}</span>
                        <span className={"rounded-md px-2 py-0.5 text-xs font-medium " + badge.style}>{badge.text}</span>
                      </div>
                      <p className="mt-1 wrap-anywhere font-mono text-xs text-muted">{item.exePath}</p>
                      {item.isUwp && item.uwpPackageName && (
                        <p className="mt-0.5 wrap-anywhere font-mono text-xs text-slate-500">PackageFamilyName: {item.uwpPackageName}</p>
                      )}
                    </div>
                  </label>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {draft && (
        <section className="mb-5 rounded-2xl border border-line bg-panel p-6 shadow-sm" aria-labelledby="agent-editor">
          <h2 id="agent-editor" className="mb-4 text-lg font-semibold">{agents.some(({ id }) => id === draft.id) ? "编辑 Agent" : "新建 Agent"}</h2>
          <form onSubmit={save} className="grid gap-4">
            <label className="grid gap-1.5 text-sm text-muted">
              名称
              <input className={input} required value={draft.name} onChange={(event) => setDraft({ ...draft, name: event.target.value })} />
            </label>
            <div className="flex flex-wrap items-end gap-2">
              <label className="grid min-w-52 flex-1 gap-1.5 text-sm text-muted">
                可执行文件（支持 .exe 或 UWP 启动别名）
                <input className={input} value={draft.exePath} onChange={(event) => setDraft({ ...draft, exePath: event.target.value })} />
              </label>
              <button type="button" className={button} disabled={!!busy} onClick={() => void run("picker", async () => {
                const exePath = await pickAgentExe();
                if (exePath) setDraft((current) => current && { ...current, exePath });
              })}><FolderOpen size={16} aria-hidden /> 浏览 .exe</button>
              <button type="button" className={button} disabled={!!busy} onClick={openUwpPicker}>
                <Package size={16} aria-hidden /> {busy === "uwp-list" ? "读取中…" : "选择 UWP 应用"}
              </button>
            </div>
            {filteredUwp && (
              <div className="grid gap-2 rounded-xl border border-line bg-slate-50 p-3.5">
                <div className="flex items-center gap-2">
                  <input
                    className={input + " flex-1"}
                    placeholder="搜索已安装的 Microsoft Store / UWP 应用（如 Codex、Claude）…"
                    value={uwpQuery}
                    onChange={(event) => setUwpQuery(event.target.value)}
                  />
                  <button type="button" className={button} onClick={() => setUwpApps(null)}>收起</button>
                </div>
                {filteredUwp.length === 0 ? (
                  <p className="py-2 text-sm text-muted">没有匹配的 UWP 应用。</p>
                ) : (
                  <ul className="grid max-h-56 gap-1.5 overflow-y-auto pr-1">
                    {filteredUwp.map((app) => (
                      <li key={app.packageFamilyName}>
                        <button
                          type="button"
                          className="w-full cursor-pointer rounded-lg border border-transparent bg-white px-3 py-2 text-left hover:border-accent"
                          onClick={() => selectUwpApp(app)}
                        >
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <span className="text-sm font-medium text-slate-900">{app.displayName}</span>
                            <span className="font-mono text-xs text-muted">{app.packageFamilyName}</span>
                          </div>
                          <p className="mt-0.5 truncate font-mono text-xs text-slate-500">{app.launchPath}</p>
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
                  <input className={input + " flex-1"} aria-label={"参数 " + (index + 1)} value={value} onChange={(event) => setDraft({
                    ...draft, args: draft.args.map((arg, position) => position === index ? event.target.value : arg),
                  })} />
                  <button type="button" className={button} aria-label={"删除参数 " + (index + 1)} onClick={() => setDraft({
                    ...draft, args: draft.args.filter((_, position) => position !== index),
                  })}>移除</button>
                </div>
              ))}
              <button type="button" className={button + " justify-self-start"} onClick={() => setDraft({ ...draft, args: [...draft.args, ""] })}>添加参数</button>
            </fieldset>
            <div className="flex flex-wrap gap-4 text-sm text-muted">
              <label className="flex items-center gap-2"><input type="checkbox" checked={draft.proxyChildren} onChange={(event) => setDraft({ ...draft, proxyChildren: event.target.checked })} />代理子进程（单 ProxyLane 宿主统一开启）</label>
              <label className="flex items-center gap-2"><input type="checkbox" checked={draft.isUwp} onChange={(event) => setDraft({ ...draft, isUwp: event.target.checked })} />需要 UWP 回环豁免</label>
            </div>
            {draft.isUwp && (
              <label className="grid gap-1.5 text-sm text-muted">
                包系列名称（PackageFamilyName）
                <input className={input} spellCheck={false} value={draft.uwpPackageName} onChange={(event) => setDraft({ ...draft, uwpPackageName: event.target.value })} />
              </label>
            )}
            <div className="flex gap-2">
              <button type="submit" className={primary} disabled={!!busy || !draft.name.trim()}>保存 Agent</button>
              <button type="button" className={button} disabled={!!busy} onClick={() => { setDraft(undefined); setUwpApps(null); }}>取消</button>
            </div>
          </form>
        </section>
      )}
      {!coreRunning && <p className="mb-4 text-sm text-muted">启动 mihomo 后即可代理启动 Agent。</p>}
      {agents.length === 0 && !draft && <p className="text-sm text-muted">{busy === "loading" ? "正在读取 Agent…" : "暂无 Agent。"}</p>}
      <ul className="grid gap-3">
        {agents.map((agent) => {
          const process = running.find(({ id }) => id === agent.id);
          const canLaunch = Boolean(agent.exePath) || (agent.isUwp && Boolean(agent.uwpPackageName));
          return (
            <li key={agent.id} className="rounded-2xl border border-line bg-panel p-5 shadow-sm">
              <div className="flex items-start gap-3">
                <span className="grid size-10 shrink-0 place-items-center rounded-lg bg-tint text-accent"><Terminal size={19} aria-hidden /></span>
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <h2 className="wrap-anywhere font-semibold">{agent.name}</h2>
                    {agent.isUwp && <span className="rounded-md bg-tint px-2 py-0.5 text-xs font-medium text-accent">UWP</span>}
                  </div>
                  <p className="mt-1 wrap-anywhere text-sm text-muted">{agent.exePath || "尚未选择可执行文件"}</p>
                  {agent.isUwp && agent.uwpPackageName && (
                    <p className="mt-0.5 wrap-anywhere font-mono text-xs text-slate-500">{agent.uwpPackageName}</p>
                  )}
                </div>
                <span className={"shrink-0 text-sm " + (process ? "text-emerald-700" : "text-muted")} role="status">
                  {busy === "launch-" + agent.id ? "正在启动…" : process ? "运行中 · PID " + process.pid : "已停止"}
                </span>
              </div>
              <div className="mt-4 flex flex-wrap gap-2">
                {process ? (
                  <button type="button" className={button} disabled={!!busy} onClick={() => void run("stop", async () => {
                    await killAgent(process.pid);
                    await refreshRunning();
                  })}><CircleStop size={16} aria-hidden /> 停止 Agent</button>
                ) : (
                  <button type="button" className={primary} disabled={!!busy || !coreRunning || !canLaunch} onClick={() => void run("launch-" + agent.id, async () => {
                    await launchAgent(agent.id);
                    await refreshRunning();
                  })}><Play size={16} aria-hidden /> 代理启动</button>
                )}
                <button type="button" className={button} disabled={!!busy || !!draft} onClick={() => edit(agent)}>编辑</button>
                <button type="button" className={button} disabled={!!busy || !!process || !!draft} onClick={() => void run("deleting", async () => {
                  await deleteAgent(agent.id);
                  setAgents(await getAgents());
                })}>删除</button>
                {agent.isUwp && <button type="button" className={button} disabled={!!busy || !agent.uwpPackageName} onClick={() => void run("loopback", async () => {
                  setNotice(await fixUwpLoopback(agent.uwpPackageName));
                })}>添加 UWP 回环豁免</button>}
              </div>
            </li>
          );
        })}
      </ul>
    </>
  );
}

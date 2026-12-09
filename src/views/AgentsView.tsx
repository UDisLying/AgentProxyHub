import { CircleStop, FolderOpen, Play, Plus, Terminal } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import {
  deleteAgent, fixUwpLoopback, getAgents, getRunningAgents, killAgent, launchAgent,
  onAgentsChanged, pickAgentExe, saveAgent, type AgentConfig, type AgentStatus,
} from "../api/agents";

const button = "inline-flex cursor-pointer items-center justify-center gap-2 rounded-lg border border-line px-3 py-2 text-sm font-medium text-muted hover:text-accent disabled:cursor-not-allowed disabled:opacity-50";
const primary = "inline-flex cursor-pointer items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-50";
const input = "min-w-0 rounded-lg border border-line bg-white px-3 py-2 text-sm text-slate-900 focus:border-accent focus:outline-1 focus:outline-accent";

export default function AgentsView({ coreRunning }: { coreRunning: boolean }) {
  const [agents, setAgents] = useState<AgentConfig[]>([]);
  const [running, setRunning] = useState<AgentStatus[]>([]);
  const [draft, setDraft] = useState<AgentConfig>();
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
    setDraft({
      id: crypto.randomUUID(), name: "", exePath: "", args: [],
      proxyChildren: true, isUwp: false, uwpPackageName: "",
    });
  }

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft) return;
    void run("saving", async () => {
      await saveAgent(draft);
      setAgents(await getAgents());
      setDraft(undefined);
      setNotice("Agent 配置已保存。");
    });
  }

  return (
    <>
      <div className="mb-6 flex flex-wrap items-center justify-between gap-4">
        <h1 className="text-3xl font-semibold tracking-tight">Agent</h1>
        <button type="button" className={primary} disabled={!!busy || !!draft} onClick={add}>
          <Plus size={17} aria-hidden /> 新建 Agent
        </button>
      </div>
      {notice && <p className="mb-4 text-sm text-emerald-700" role="status">{notice}</p>}
      {error && <p className="mb-4 rounded-lg bg-red-50 px-3 py-2 text-sm text-red-800" role="alert">{error}</p>}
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
                可执行文件
                <input className={input} value={draft.exePath} onChange={(event) => setDraft({ ...draft, exePath: event.target.value })} />
              </label>
              <button type="button" className={button} disabled={!!busy} onClick={() => void run("picker", async () => {
                const exePath = await pickAgentExe();
                if (exePath) setDraft((current) => current && { ...current, exePath });
              })}><FolderOpen size={16} aria-hidden /> 浏览 .exe</button>
            </div>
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
              <label className="flex items-center gap-2"><input type="checkbox" checked={draft.proxyChildren} onChange={(event) => setDraft({ ...draft, proxyChildren: event.target.checked })} />代理子进程</label>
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
              <button type="button" className={button} disabled={!!busy} onClick={() => setDraft(undefined)}>取消</button>
            </div>
          </form>
        </section>
      )}
      {!coreRunning && <p className="mb-4 text-sm text-muted">启动 mihomo 后即可代理启动 Agent。</p>}
      {agents.length === 0 && !draft && <p className="text-sm text-muted">{busy === "loading" ? "正在读取 Agent…" : "暂无 Agent。"}</p>}
      <ul className="grid gap-3">
        {agents.map((agent) => {
          const process = running.find(({ id }) => id === agent.id);
          return (
            <li key={agent.id} className="rounded-2xl border border-line bg-panel p-5 shadow-sm">
              <div className="flex items-start gap-3">
                <span className="grid size-10 shrink-0 place-items-center rounded-lg bg-tint text-accent"><Terminal size={19} aria-hidden /></span>
                <div className="min-w-0 flex-1">
                  <h2 className="wrap-anywhere font-semibold">{agent.name}</h2>
                  <p className="mt-1 wrap-anywhere text-sm text-muted">{agent.exePath || "尚未选择 .exe"}</p>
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
                  <button type="button" className={primary} disabled={!!busy || !coreRunning || !agent.exePath} onClick={() => void run("launch-" + agent.id, async () => {
                    await launchAgent(agent.id);
                    await refreshRunning();
                  })}><Play size={16} aria-hidden /> 代理启动</button>
                )}
                <button type="button" className={button} disabled={!!busy || !!draft} onClick={() => setDraft(agent)}>编辑</button>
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

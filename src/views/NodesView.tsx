import { Check, Gauge, Link2, RefreshCw } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import {
  listNodes,
  measureNode,
  measureNodeGemini,
  saveSubscription,
  selectNode,
  updateJms,
  type MihomoNodes,
} from "../api/mihomo";
import { getSettings } from "../api/tauri";

type Delay = number | null | "error";
type Action = "loading" | "saving" | "refreshing" | "testing" | "selecting";

const primaryButton =
  "inline-flex cursor-pointer items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-50";
const secondaryButton =
  "inline-flex cursor-pointer items-center justify-center gap-2 rounded-lg border border-line px-3 py-2 text-sm font-medium text-muted hover:border-indigo-300 hover:text-accent disabled:cursor-not-allowed disabled:opacity-50";

export default function NodesView({ corePid }: { corePid: number | null }) {
  const [configured, setConfigured] = useState(false);
  const [subscriptionHost, setSubscriptionHost] = useState<string | null>(null);
  const [rememberedNode, setRememberedNode] = useState<string | null>(null);
  const [url, setUrl] = useState("");
  const [nodes, setNodes] = useState<MihomoNodes>();
  const [delays, setDelays] = useState<Map<string, Delay>>(new Map());
  const [geminiDelays, setGeminiDelays] = useState<Map<string, Delay>>(new Map());
  const [action, setAction] = useState<Action | undefined>("loading");
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    async function load() {
      try {
        const cfg = await getSettings();
        if (active) {
          setConfigured(cfg.hasSubscription);
          setSubscriptionHost(cfg.subscriptionHost);
          setRememberedNode(cfg.selectedNode);
        }
        if (corePid !== null) {
          const current = await listNodes();
          if (active) setNodes(current);
        }
      } catch (cause) {
        if (active) setError(String(cause));
      } finally {
        if (active) setAction(undefined);
      }
    }

    void load();
    return () => {
      active = false;
    };
  }, [corePid]);

  async function run(next: Action, task: () => Promise<void>) {
    setAction(next);
    setError("");
    setNotice("");
    try {
      await task();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setAction(undefined);
    }
  }

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void run("saving", async () => {
      await saveSubscription(url);
      const cfg = await getSettings();
      setConfigured(cfg.hasSubscription);
      setSubscriptionHost(cfg.subscriptionHost);
      setRememberedNode(cfg.selectedNode);
      setUrl("");
      setDelays(new Map());
      setGeminiDelays(new Map());
      setNotice(corePid === null ? "已保存。下次启动内核时加载。" : "已保存并热重载。");
      if (corePid !== null) setNodes(await listNodes());
    });
  }

  function refresh() {
    void run("refreshing", async () => {
      setNodes(await updateJms());
      setDelays(new Map());
      setGeminiDelays(new Map());
      setNotice("订阅节点已更新。");
    });
  }

  function choose(name: string) {
    void run("selecting", async () => {
      const updated = await selectNode(name);
      setNodes(updated);
      setRememberedNode(updated.selected);
    });
  }

  function testAll() {
    if (!nodes) return;
    void run("testing", async () => {
      setDelays(new Map());
      setGeminiDelays(new Map());
      const queue = nodes.proxies.map(({ name }) => name);
      await Promise.all(
        Array.from({ length: Math.min(4, queue.length) }, async () => {
          for (let name = queue.shift(); name !== undefined; name = queue.shift()) {
            const [generalDelay, geminiDelay] = await Promise.all([
              measureNode(name).catch(() => "error" as const),
              measureNodeGemini(name).catch(() => "error" as const),
            ]);
            setDelays((previous) => new Map(previous).set(name, generalDelay));
            setGeminiDelays((previous) => new Map(previous).set(name, geminiDelay));
          }
        }),
      );
      setNodes(await listNodes());
    });
  }

  const busy = action !== undefined;
  const proxies = corePid === null ? [] : (nodes?.proxies ?? []);
  const autoAvailable = corePid !== null && nodes?.autoAvailable === true;
  const rows = autoAvailable
    ? [
        { name: "Agent-Auto", type: "自动选择" },
        ...proxies.filter(({ name }) => name !== "Agent-Auto"),
      ]
    : proxies;

  return (
    <>
      <h1 className="mb-6 text-3xl font-semibold tracking-tight">节点</h1>
      <section
        className="rounded-2xl border border-line bg-panel p-6 shadow-sm"
        aria-labelledby="subscription-title"
      >
        <div className="mb-4 flex flex-wrap items-center gap-3">
          <span className="grid size-9 place-items-center rounded-lg bg-tint text-accent">
            <Link2 size={18} aria-hidden />
          </span>
          <h2 id="subscription-title" className="text-xl font-semibold">
            订阅配置
          </h2>
          {configured && (
            <span className="ml-auto text-sm text-muted">
              已保存{subscriptionHost ? `（${subscriptionHost}）` : ""}
              {rememberedNode ? ` · 记忆节点：${rememberedNode}` : ""}
            </span>
          )}
        </div>
        <form className="flex flex-wrap items-end gap-3" onSubmit={save}>
          <label className="grid min-w-48 flex-1 gap-1.5 text-sm font-medium text-muted">
            Mihomo 订阅链接
            <input
              type="password"
              autoComplete="off"
              spellCheck={false}
              value={url}
              onChange={(event) => setUrl(event.target.value)}
              placeholder={configured ? "输入新链接以替换现有订阅" : "https://…"}
              disabled={action === "saving"}
              required
              className="min-w-0 rounded-lg border border-line bg-white px-3 py-2 font-mono text-sm text-slate-900 focus:border-accent focus:outline-1 focus:outline-accent"
            />
          </label>
          <button type="submit" className={primaryButton} disabled={busy || !url.trim()}>
            {action === "saving" ? "正在保存…" : "保存订阅"}
          </button>
        </form>
        {notice && (
          <p role="status" className="mt-3 text-sm text-emerald-700">
            {notice}
          </p>
        )}
        {error && (
          <p role="alert" className="mt-3 rounded-lg bg-red-50 px-3 py-2 text-sm text-red-800">
            {error}
          </p>
        )}
      </section>

      <section
        className="mt-5 overflow-hidden rounded-2xl border border-line bg-panel shadow-sm"
        aria-labelledby="nodes-title"
      >
        <div className="flex flex-wrap items-center justify-between gap-3 p-6">
          <div>
            <h2 id="nodes-title" className="text-xl font-semibold">
              可用节点
            </h2>
            {autoAvailable && (
              <p className="mt-1 text-xs text-muted">
                Agent-Auto 当前优选（优先 Gemini 可达节点，全站统一出口 IP）：
                <span className="font-mono text-slate-700">
                  {nodes?.geminiAutoNode ?? "探测中…"}
                </span>
              </p>
            )}
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              className={secondaryButton}
              disabled={busy || corePid === null || !configured}
              onClick={refresh}
            >
              <RefreshCw size={16} aria-hidden />
              {action === "refreshing" ? "正在更新…" : "更新订阅"}
            </button>
            <button
              type="button"
              className={secondaryButton}
              disabled={busy || proxies.length === 0}
              onClick={testAll}
            >
              <Gauge size={17} aria-hidden />
              {action === "testing" ? "正在测速…" : "全部测速"}
            </button>
          </div>
        </div>
        {autoAvailable && proxies.length === 0 && action !== "loading" && (
          <p className="px-6 pb-5 text-sm text-muted">暂无订阅节点，可以更新订阅后重试。</p>
        )}
        {rows.length === 0 ? (
          <p className="border-t border-line px-6 py-5 text-sm text-muted">
            {action === "loading"
              ? "正在读取节点…"
              : corePid === null
                ? "启动内核后即可查看和切换节点（重启后会自动恢复上次选择的节点）。"
                : configured
                  ? "暂无节点，可以更新订阅后重试。"
                  : "保存订阅链接后，节点将显示在这里。"}
          </p>
        ) : (
          <table className="w-full table-fixed border-t border-line text-sm">
            <thead className="bg-slate-50 text-left text-muted">
              <tr>
                <th scope="col" className="px-6 py-2.5 font-medium">
                  节点
                </th>
                <th scope="col" className="w-24 py-2.5 font-medium sm:w-28">
                  通用延迟
                </th>
                <th scope="col" className="w-24 py-2.5 font-medium sm:w-28">
                  Gemini
                </th>
                <th scope="col" className="w-24 px-3 py-2.5 text-right font-medium sm:w-28 sm:px-6">
                  选择
                </th>
              </tr>
            </thead>
            <tbody>
              {rows.map(({ name, type }) => {
                const selected = nodes?.selected === name;
                const delay = delays.get(name);
                const geminiDelay = geminiDelays.get(name);
                const formatDelay = (value: Delay | undefined) =>
                  value === null
                    ? "不可达"
                    : value === "error"
                      ? "测速失败"
                      : value === undefined
                        ? "—"
                        : value + " ms";
                const delayLabel = formatDelay(delay);
                const geminiLabel = name === "Agent-Auto" ? "自动优选" : formatDelay(geminiDelay);
                const geminiBad = geminiDelay === null || geminiDelay === "error";
                return (
                  <tr key={name} className="border-t border-line">
                    <th scope="row" className="px-6 py-3 text-left font-medium">
                      <span className="block wrap-anywhere">{name}</span>
                      <span className="mt-0.5 block text-xs font-normal text-muted">{type}</span>
                    </th>
                    <td className="py-3 font-mono text-muted">{delayLabel}</td>
                    <td
                      className={
                        "py-3 font-mono " +
                        (geminiBad ? "text-amber-700" : "text-muted")
                      }
                    >
                      {geminiLabel}
                    </td>
                    <td className="px-3 py-3 text-right sm:px-6">
                      {selected ? (
                        <span className="inline-flex items-center gap-1 text-sm font-medium text-emerald-700">
                          <Check size={15} aria-hidden />
                          已选
                        </span>
                      ) : (
                        <button
                          type="button"
                          className={secondaryButton}
                          disabled={busy}
                          onClick={() => choose(name)}
                          aria-label={"切换到 " + name}
                        >
                          切换
                        </button>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </section>
    </>
  );
}

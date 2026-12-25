import {
  Check,
  ChevronDown,
  ChevronUp,
  Gauge,
  Link2,
  RefreshCw,
  Search,
  Sparkles,
  X,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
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

export interface NodesViewProps {
  corePid: number | null;
  onSelectedNodeChange?: (node: string) => void;
}

function renderDelayBadge(value: Delay | undefined) {
  if (value === undefined) {
    return <span className="font-mono text-xs text-tertiary">—</span>;
  }
  if (value === null) {
    return <span className="aph-badge aph-badge-danger">不可达</span>;
  }
  if (value === "error") {
    return <span className="aph-badge aph-badge-danger">失败</span>;
  }
  const tone =
    value < 120
      ? "aph-badge-success"
      : value <= 300
        ? "aph-badge-warning"
        : "aph-badge-danger";
  return <span className={`aph-badge ${tone}`}>{value} ms</span>;
}

export default function NodesView({ corePid, onSelectedNodeChange }: NodesViewProps) {
  const [configured, setConfigured] = useState(false);
  const [subscriptionHost, setSubscriptionHost] = useState<string | null>(null);
  const [rememberedNode, setRememberedNode] = useState<string | null>(null);
  const [subExpanded, setSubExpanded] = useState(false);
  const [url, setUrl] = useState("");
  const [query, setQuery] = useState("");
  const [nodes, setNodes] = useState<MihomoNodes>();
  const [delays, setDelays] = useState<Map<string, Delay>>(new Map());
  const [geminiDelays, setGeminiDelays] = useState<Map<string, Delay>>(new Map());
  const [action, setAction] = useState<Action | undefined>("loading");
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");

  const onSelectedNodeChangeRef = useRef(onSelectedNodeChange);
  onSelectedNodeChangeRef.current = onSelectedNodeChange;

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
          if (active) {
            setNodes(current);
            onSelectedNodeChangeRef.current?.(current.selected);
          }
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
      setSubExpanded(false);
      setDelays(new Map());
      setGeminiDelays(new Map());
      setNotice(corePid === null ? "已保存。下次启动内核时加载。" : "已保存并热重载。");
      if (corePid !== null) {
        const current = await listNodes();
        setNodes(current);
        onSelectedNodeChangeRef.current?.(current.selected);
      }
    });
  }

  function refresh() {
    void run("refreshing", async () => {
      const updated = await updateJms();
      setNodes(updated);
      onSelectedNodeChangeRef.current?.(updated.selected);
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
      onSelectedNodeChangeRef.current?.(updated.selected);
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
      const current = await listNodes();
      setNodes(current);
      onSelectedNodeChangeRef.current?.(current.selected);
    });
  }

  const busy = action !== undefined;
  const proxies = corePid === null ? [] : (nodes?.proxies ?? []);
  const autoAvailable = corePid !== null && nodes?.autoAvailable === true;
  const autoSelected = autoAvailable && nodes?.selected === "Agent-Auto";
  const autoDelay = delays.get("Agent-Auto");
  const showSubForm = !configured || subExpanded;

  const baseRows = useMemo(
    () => (autoAvailable ? proxies.filter(({ name }) => name !== "Agent-Auto") : proxies),
    [autoAvailable, proxies],
  );

  const trimmedQuery = query.trim().toLowerCase();
  const filteredRows = useMemo(() => {
    if (!trimmedQuery) return baseRows;
    return baseRows.filter(
      ({ name, type }) =>
        name.toLowerCase().includes(trimmedQuery) || type.toLowerCase().includes(trimmedQuery),
    );
  }, [baseRows, trimmedQuery]);

  const totalCount = proxies.length;

  return (
    <div className="space-y-4">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-baseline gap-2.5">
          <h1 className="text-2xl font-semibold tracking-tight text-ink">节点</h1>
          {corePid !== null && nodes !== undefined && (
            <span className="aph-badge aph-badge-neutral">{totalCount} 个节点</span>
          )}
        </div>
        <p className="text-xs text-tertiary">
          {corePid === null
            ? "内核未启动，启动后可查看与切换节点"
            : "统一出口 IP，支持 Gemini 延迟探测与自动优选"}
        </p>
      </header>

      <section className="aph-card p-4" aria-labelledby="subscription-title">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2.5">
            <span className="grid size-8 shrink-0 place-items-center rounded-lg border border-line-subtle bg-tint text-accent">
              <Link2 size={16} aria-hidden />
            </span>
            <h2 id="subscription-title" className={configured ? "sr-only" : "text-sm font-semibold text-ink"}>
              订阅配置
            </h2>
            {configured ? (
              <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 text-sm">
                <span className="font-medium text-ink">
                  已配置订阅{subscriptionHost ? `（${subscriptionHost}）` : ""}
                </span>
                {rememberedNode && (
                  <span className="max-w-full truncate text-xs text-muted">
                    记忆节点：<span className="font-mono text-ink">{rememberedNode}</span>
                  </span>
                )}
              </div>
            ) : (
              <span className="text-xs text-tertiary">尚未配置 Mihomo 订阅链接</span>
            )}
          </div>
          {configured && (
            <button
              type="button"
              className="aph-btn-secondary shrink-0"
              aria-expanded={showSubForm}
              aria-controls="subscription-form"
              disabled={action === "saving"}
              onClick={() => setSubExpanded((previous) => !previous)}
            >
              {subExpanded ? (
                <>
                  <ChevronUp size={15} aria-hidden />
                  收起
                </>
              ) : (
                <>
                  <ChevronDown size={15} aria-hidden />
                  替换订阅
                </>
              )}
            </button>
          )}
        </div>

        {showSubForm && (
          <form
            id="subscription-form"
            className="mt-3 flex flex-wrap items-end gap-2.5 border-t border-line-subtle pt-3"
            onSubmit={save}
          >
            <label className="grid min-w-48 flex-1 gap-1.5 text-xs font-medium text-muted">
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
                className="aph-input font-mono"
              />
            </label>
            <button type="submit" className="aph-btn-primary" disabled={busy || !url.trim()}>
              {action === "saving" ? "正在保存…" : "保存订阅"}
            </button>
          </form>
        )}

        {notice && (
          <p role="status" className="aph-banner-success mt-3 px-3 py-2 text-xs">
            {notice}
          </p>
        )}
        {error && (
          <p role="alert" className="aph-banner-danger mt-3 px-3 py-2 text-xs">
            {error}
          </p>
        )}
      </section>

      {autoAvailable && (
        <section className="aph-hero-card p-4" aria-labelledby="agent-auto-title">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex min-w-0 items-center gap-3">
              <span className="aph-brand-mark size-9 shrink-0">
                <Sparkles size={17} aria-hidden />
              </span>
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <h2 id="agent-auto-title" className="text-sm font-semibold text-ink">
                    Agent-Auto 自动优选
                  </h2>
                  {autoDelay !== undefined && (
                    <span title="通用延迟">{renderDelayBadge(autoDelay)}</span>
                  )}
                </div>
                <p className="mt-1 flex flex-wrap items-center gap-1.5 text-xs text-muted">
                  <span>Gemini 优选出口：</span>
                  <span className="aph-badge aph-badge-info font-mono">
                    {nodes?.geminiAutoNode ?? "探测中…"}
                  </span>
                </p>
              </div>
            </div>
            <div className="shrink-0">
              {autoSelected ? (
                <span className="aph-badge aph-badge-success">
                  <Check size={13} aria-hidden />
                  当前已选
                </span>
              ) : (
                <button
                  type="button"
                  className="aph-btn-primary"
                  disabled={busy}
                  onClick={() => choose("Agent-Auto")}
                >
                  切换为自动优选
                </button>
              )}
            </div>
          </div>
        </section>
      )}

      <div className="flex flex-wrap items-center justify-between gap-2.5">
        <div className="relative min-w-52 flex-1 max-w-sm">
          <Search
            size={15}
            aria-hidden
            className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-tertiary"
          />
          <input
            type="text"
            role="searchbox"
            autoComplete="off"
            spellCheck={false}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Escape" && query) {
                event.preventDefault();
                setQuery("");
              }
            }}
            placeholder="搜索节点名称或协议类型…"
            aria-label="搜索节点"
            disabled={corePid === null || proxies.length === 0}
            className={`aph-input pl-9! ${query ? "pr-8!" : ""}`}
          />
          {query && (
            <button
              type="button"
              onClick={() => setQuery("")}
              aria-label="清空搜索"
              className="absolute top-1/2 right-1.5 grid size-6 -translate-y-1/2 cursor-pointer place-items-center rounded text-tertiary transition-colors hover:bg-[var(--bg-hover)] hover:text-ink focus-visible:outline-2 focus-visible:outline-[var(--border-focus)]"
            >
              <X size={13} aria-hidden />
            </button>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            className="aph-btn-secondary"
            disabled={busy || corePid === null || !configured}
            onClick={refresh}
          >
            <RefreshCw
              size={15}
              aria-hidden
              className={action === "refreshing" ? "animate-spin motion-reduce:animate-none" : ""}
            />
            {action === "refreshing" ? "正在更新…" : "更新订阅"}
          </button>
          <button
            type="button"
            className="aph-btn-secondary"
            disabled={busy || proxies.length === 0}
            onClick={testAll}
          >
            <Gauge size={15} aria-hidden />
            {action === "testing" ? "正在测速…" : "全部测速"}
          </button>
        </div>
      </div>

      <section className="aph-card overflow-hidden" aria-labelledby="nodes-list-title">
        <h2 id="nodes-list-title" className="sr-only">
          可用节点列表
        </h2>

        {baseRows.length === 0 ? (
          <div className="px-5 py-8 text-center text-sm text-muted">
            {action === "loading"
              ? "正在读取节点…"
              : corePid === null
                ? "启动内核后即可查看和切换节点（重启后会自动恢复上次选择的节点）。"
                : autoAvailable
                  ? "暂无其他可用节点，可以更新订阅后重试。"
                  : configured
                    ? "暂无节点，可以更新订阅后重试。"
                    : "保存订阅链接后，节点将显示在这里。"}
          </div>
        ) : filteredRows.length === 0 ? (
          <div className="flex flex-col items-center gap-3 px-5 py-8 text-center">
            <p className="text-sm text-muted">未找到匹配 “{query.trim()}” 的节点。</p>
            <button type="button" className="aph-btn-secondary" onClick={() => setQuery("")}>
              清空搜索
            </button>
          </div>
        ) : (
          <div className="aph-scroll overflow-x-auto">
            <table className="w-full min-w-[520px] table-fixed text-sm">
              <thead className="border-b border-line bg-[var(--surface-inset)] text-left text-xs text-muted">
                <tr>
                  <th scope="col" className="px-4 py-2.5 font-medium">
                    节点
                  </th>
                  <th scope="col" className="w-28 py-2.5 font-medium">
                    通用延迟
                  </th>
                  <th scope="col" className="w-28 py-2.5 font-medium">
                    Gemini
                  </th>
                  <th scope="col" className="w-24 px-4 py-2.5 text-right font-medium">
                    状态
                  </th>
                </tr>
              </thead>
              <tbody className="divide-y divide-line-subtle">
                {filteredRows.map(({ name, type }) => {
                  const selected = nodes?.selected === name;
                  const delay = delays.get(name);
                  const geminiDelay = geminiDelays.get(name);
                  return (
                    <tr
                      key={name}
                      className={
                        selected
                          ? "bg-[var(--bg-selected)] transition-colors"
                          : "transition-colors hover:bg-[var(--surface-row-hover)]"
                      }
                    >
                      <th scope="row" className="px-4 py-2.5 text-left font-medium text-ink">
                        <span className="block wrap-anywhere">{name}</span>
                        <span className="mt-0.5 block text-xs font-normal text-tertiary">
                          {type}
                        </span>
                      </th>
                      <td className="py-2.5">{renderDelayBadge(delay)}</td>
                      <td className="py-2.5">
                        {name === "Agent-Auto" ? (
                          <span className="aph-badge aph-badge-info">自动优选</span>
                        ) : (
                          renderDelayBadge(geminiDelay)
                        )}
                      </td>
                      <td className="px-4 py-2.5 text-right">
                        {selected ? (
                          <span className="aph-badge aph-badge-success">
                            <Check size={13} aria-hidden />
                            已选
                          </span>
                        ) : (
                          <button
                            type="button"
                            className="aph-btn-secondary"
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
          </div>
        )}
      </section>
    </div>
  );
}

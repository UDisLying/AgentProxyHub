import {
  AlertOctagon,
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Gauge,
  Link2,
  RefreshCw,
  Search,
  Sparkles,
  X,
  XCircle,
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
} from "../api";
import { getSettings } from "../../settings/api";
import type { UiThemePreset } from "../../../app/appearance";

type Delay = number | null | "error";
type Action = "loading" | "saving" | "refreshing" | "testing" | "selecting";

export interface NodesViewProps {
  uiPreset: UiThemePreset;
  corePid: number | null;
  onSelectedNodeChange?: (node: string) => void;
}

function formatCount(count: number, unit: string): string {
  return `${count}\u00A0${unit}`;
}

function formatMs(ms: number): string {
  return `${ms}\u00A0ms`;
}

function renderDelayBadge(value: Delay | undefined, prefix?: string) {
  if (value === undefined) {
    return (
      <span className="aph-tabular font-mono text-xs text-muted">
        {prefix ? `${prefix} —` : "—"}
      </span>
    );
  }
  if (value === null) {
    return (
      <span className="aph-badge aph-badge-danger">
        <XCircle size={11} aria-hidden />
        <span>{prefix ? `${prefix} 不可达` : "不可达"}</span>
      </span>
    );
  }
  if (value === "error") {
    return (
      <span className="aph-badge aph-badge-danger">
        <XCircle size={11} aria-hidden />
        <span>{prefix ? `${prefix} 失败` : "失败"}</span>
      </span>
    );
  }
  const text = prefix ? `${prefix} ${formatMs(value)}` : formatMs(value);
  if (value < 120) {
    return (
      <span className="aph-badge aph-badge-success aph-tabular font-mono">
        <CheckCircle2 size={11} aria-hidden />
        <span>{text}</span>
      </span>
    );
  }
  if (value <= 300) {
    return (
      <span className="aph-badge aph-badge-warning aph-tabular font-mono">
        <AlertTriangle size={11} aria-hidden />
        <span>{text}</span>
      </span>
    );
  }
  return (
    <span className="aph-badge aph-badge-danger aph-tabular font-mono">
      <AlertOctagon size={11} aria-hidden />
      <span>{text}</span>
    </span>
  );
}

export default function NodesView({ uiPreset, corePid, onSelectedNodeChange }: NodesViewProps) {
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

  /* ==================== Option B: matte-rail (Master-Detail Split) ==================== */
  if (uiPreset === "matte-rail") {
    return (
      <div className="aph-nodes-split">
        <section aria-labelledby="nodes-title" className="aph-nodes-master">
          <header className="flex flex-wrap items-center gap-2.5 border-b border-[var(--border-default)] bg-[var(--bg-canvas)] px-4 py-2.5">
            <div className="flex shrink-0 items-center gap-2">
              <h1
                id="nodes-title"
                className="text-[var(--text-lg)] font-semibold tracking-tight text-ink"
              >
                节点
              </h1>
              {corePid !== null && nodes !== undefined && (
                <span className="aph-badge aph-badge-neutral aph-tabular">
                  {formatCount(totalCount, "个")}
                </span>
              )}
            </div>

            <div className="relative min-w-40 flex-1">
              <Search
                size={14}
                aria-hidden
                className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-muted"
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
                placeholder="搜索节点名称或协议…"
                aria-label="搜索节点"
                disabled={corePid === null || proxies.length === 0}
                className={`aph-input pl-8! ${query ? "pr-8!" : ""}`}
              />
              {query && (
                <button
                  type="button"
                  onClick={() => setQuery("")}
                  aria-label="清空搜索"
                  className="absolute top-1/2 right-1.5 grid size-6 -translate-y-1/2 cursor-pointer place-items-center rounded-[var(--radius-sm)] text-muted transition-colors hover:bg-[var(--bg-hover)] hover:text-ink focus-visible:outline-2 focus-visible:outline-[var(--border-focus)]"
                >
                  <X size={13} aria-hidden />
                </button>
              )}
            </div>
          </header>

          <div className="aph-scroll flex-1 overflow-y-auto bg-[var(--bg-canvas)]">
            {baseRows.length === 0 ? (
              <div className="px-5 py-10 text-center text-sm text-muted">
                {action === "loading"
                  ? "正在读取节点…"
                  : corePid === null
                    ? "启动内核后即可查看和切换节点（重启后会自动恢复上次选择的节点）。"
                    : autoAvailable
                      ? "暂无其他可用节点，可以更新订阅后重试。"
                      : configured
                        ? "暂无节点，可以更新订阅后重试。"
                        : "在右侧保存订阅链接后，节点将显示在这里。"}
              </div>
            ) : filteredRows.length === 0 ? (
              <div className="flex flex-col items-center gap-3 px-5 py-10 text-center">
                <p className="text-sm text-muted">未找到匹配 “{query.trim()}” 的节点。</p>
                <button type="button" className="aph-btn-secondary" onClick={() => setQuery("")}>
                  清空搜索
                </button>
              </div>
            ) : (
              <ul aria-label="可用节点列表" className="divide-y divide-[var(--border-subtle)]">
                {filteredRows.map(({ name, type }) => {
                  const selected = nodes?.selected === name;
                  const delay = delays.get(name);
                  const geminiDelay = geminiDelays.get(name);
                  return (
                    <li
                      key={name}
                      className={`flex flex-wrap items-center justify-between gap-2.5 px-4 py-2.5 transition-colors min-[560px]:flex-nowrap ${
                        selected
                          ? "bg-[var(--bg-selected)]"
                          : "hover:bg-[var(--surface-row-hover)]"
                      }`}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="wrap-anywhere text-sm font-medium text-ink">{name}</span>
                          <span className="font-mono text-[11px] uppercase text-muted">{type}</span>
                        </div>
                        <div className="mt-1 flex flex-wrap items-center gap-1.5 min-[560px]:hidden">
                          {renderDelayBadge(delay)}
                          {name !== "Agent-Auto" && renderDelayBadge(geminiDelay, "G")}
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-2">
                        <div className="hidden items-center gap-1.5 min-[560px]:flex">
                          {renderDelayBadge(delay)}
                          {name !== "Agent-Auto" && renderDelayBadge(geminiDelay, "G")}
                        </div>

                        {selected ? (
                          <span className="aph-badge aph-badge-success">
                            <Check size={12} aria-hidden />
                            <span>已选</span>
                          </span>
                        ) : (
                          <button
                            type="button"
                            className="aph-btn-secondary h-7 min-h-0 px-2.5 text-xs"
                            disabled={busy}
                            onClick={() => choose(name)}
                            aria-label={`切换到 ${name}`}
                          >
                            切换
                          </button>
                        )}
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
        </section>

        <aside aria-label="节点操作与订阅配置" className="aph-nodes-inspector aph-scroll">
          <div className="flex flex-col gap-3 p-3.5">
            <div className="grid grid-cols-2 gap-2">
              <button
                type="button"
                className="aph-btn-secondary h-7 min-h-0 w-full px-2.5 text-xs"
                disabled={busy || corePid === null || !configured}
                onClick={refresh}
              >
                <RefreshCw
                  size={13}
                  aria-hidden
                  className={
                    action === "refreshing" ? "animate-spin motion-reduce:animate-none" : ""
                  }
                />
                <span>{action === "refreshing" ? "更新中…" : "更新订阅"}</span>
              </button>
              <button
                type="button"
                className="aph-btn-secondary h-7 min-h-0 w-full px-2.5 text-xs"
                disabled={busy || proxies.length === 0}
                onClick={testAll}
              >
                <Gauge size={13} aria-hidden />
                <span>{action === "testing" ? "测速中…" : "全部测速"}</span>
              </button>
            </div>

            {notice && (
              <p
                role="status"
                className="aph-banner-success flex items-start gap-1.5 px-2.5 py-2 text-xs"
              >
                <CheckCircle2 size={13} className="mt-0.5 shrink-0" aria-hidden />
                <span>{notice}</span>
              </p>
            )}
            {error && (
              <p
                role="alert"
                className="aph-banner-danger flex items-start gap-1.5 px-2.5 py-2 text-xs"
              >
                <XCircle size={13} className="mt-0.5 shrink-0" aria-hidden />
                <span>{error}</span>
              </p>
            )}

            {autoAvailable && (
              <section
                aria-labelledby="agent-auto-title"
                className="rounded-[var(--radius-md)] border border-[var(--accent-border)] bg-[var(--accent-muted)] p-3"
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="flex min-w-0 items-center gap-2">
                    <span className="aph-brand-mark size-6 shrink-0">
                      <Sparkles size={13} aria-hidden />
                    </span>
                    <h2 id="agent-auto-title" className="truncate text-xs font-semibold text-ink">
                      Agent-Auto 自动优选
                    </h2>
                  </div>
                  {autoDelay !== undefined && renderDelayBadge(autoDelay)}
                </div>

                <div className="mt-2 flex flex-wrap items-center gap-1.5 text-xs text-muted">
                  <span>Gemini 优选：</span>
                  <span className="aph-badge aph-badge-info max-w-full truncate font-mono">
                    {nodes?.geminiAutoNode ?? "探测中…"}
                  </span>
                </div>

                <div className="mt-2.5">
                  {autoSelected ? (
                    <span className="aph-badge aph-badge-success">
                      <Check size={12} aria-hidden />
                      <span>当前已选</span>
                    </span>
                  ) : (
                    <button
                      type="button"
                      className="aph-btn-primary h-7 min-h-0 w-full px-2.5 text-xs"
                      disabled={busy}
                      onClick={() => choose("Agent-Auto")}
                    >
                      切换为自动优选
                    </button>
                  )}
                </div>
              </section>
            )}

            <section
              aria-labelledby="subscription-title"
              className="border-t border-[var(--border-subtle)] pt-3"
            >
              <div className="flex items-center justify-between gap-2">
                <div className="flex min-w-0 items-center gap-1.5">
                  <Link2 size={14} className="shrink-0 text-accent" aria-hidden />
                  <h2 id="subscription-title" className="text-xs font-semibold text-ink">
                    订阅配置
                  </h2>
                </div>
                {configured && (
                  <button
                    type="button"
                    className="aph-btn-ghost text-xs"
                    aria-expanded={showSubForm}
                    aria-controls="subscription-form"
                    disabled={action === "saving"}
                    onClick={() => setSubExpanded((previous) => !previous)}
                  >
                    {subExpanded ? (
                      <>
                        <ChevronUp size={13} aria-hidden />
                        <span>收起</span>
                      </>
                    ) : (
                      <>
                        <ChevronDown size={13} aria-hidden />
                        <span>替换订阅</span>
                      </>
                    )}
                  </button>
                )}
              </div>

              {configured ? (
                <div className="mt-2 space-y-1 text-xs text-muted">
                  <p>
                    来源：
                    <span className="font-mono text-ink">{subscriptionHost || "已配置"}</span>
                  </p>
                  {rememberedNode && (
                    <p className="truncate" title={rememberedNode}>
                      记忆节点：<span className="font-mono text-ink">{rememberedNode}</span>
                    </p>
                  )}
                </div>
              ) : (
                <p className="mt-1.5 text-xs text-muted">尚未配置 Mihomo 订阅链接。</p>
              )}

              {showSubForm && (
                <form id="subscription-form" className="mt-2.5 grid gap-2" onSubmit={save}>
                  <label className="grid gap-1 text-xs text-muted">
                    Mihomo 订阅链接
                    <input
                      type="password"
                      autoComplete="off"
                      spellCheck={false}
                      value={url}
                      onChange={(event) => setUrl(event.target.value)}
                      placeholder={configured ? "输入新链接以替换…" : "https://…"}
                      disabled={action === "saving"}
                      required
                      className="aph-input font-mono text-xs"
                    />
                  </label>
                  <button
                    type="submit"
                    className="aph-btn-primary h-7 min-h-0 w-full px-2.5 text-xs"
                    disabled={busy || !url.trim()}
                  >
                    {action === "saving" ? "正在保存…" : "保存订阅"}
                  </button>
                </form>
              )}
            </section>

            <p className="hidden border-t border-[var(--border-subtle)] pt-3 text-[11px] leading-relaxed text-muted min-[760px]:block">
              {corePid === null
                ? "启动内核后可查看节点延迟并切换统一出口。"
                : "所有托管应用共用同一出口节点；标记 G 的延迟为 Gemini 专线探测结果。"}
            </p>
          </div>
        </aside>
      </div>
    );
  }

  /* ==================== matte-topbar / matte-dock / glass-island ==================== */
  const isGlass = uiPreset === "glass-island";

  return (
    <div className={isGlass ? "space-y-4" : "space-y-3"}>
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <h1
            className={
              isGlass
                ? "text-2xl font-semibold tracking-tight text-ink"
                : "text-[var(--text-xl)] font-semibold tracking-tight text-ink"
            }
          >
            节点
          </h1>
          {corePid !== null && nodes !== undefined && (
            <span className="aph-badge aph-badge-neutral aph-tabular">
              {formatCount(totalCount, "个节点")}
            </span>
          )}
        </div>
        <p className="text-xs text-muted">
          {corePid === null
            ? "内核未启动，启动后可查看与切换节点"
            : "统一出口 IP，支持 Gemini 延迟探测与自动优选"}
        </p>
      </header>

      <section className={isGlass ? "aph-card p-4" : "aph-card px-4 py-3"} aria-labelledby="subscription-title">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
            <span className="grid size-7 shrink-0 place-items-center rounded-[var(--radius-sm)] border border-[var(--accent-border)] bg-tint text-accent">
              <Link2 size={14} aria-hidden />
            </span>
            <h2
              id="subscription-title"
              className={configured ? "sr-only" : "text-sm font-semibold text-ink"}
            >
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
              <span className="text-xs text-muted">尚未配置 Mihomo 订阅链接</span>
            )}
          </div>
          {configured && (
            <button
              type="button"
              className={`aph-btn-secondary shrink-0${isGlass ? "" : " h-7 min-h-0 px-2.5 text-xs"}`}
              aria-expanded={showSubForm}
              aria-controls="subscription-form"
              disabled={action === "saving"}
              onClick={() => setSubExpanded((previous) => !previous)}
            >
              {subExpanded ? (
                <>
                  <ChevronUp size={13} aria-hidden />
                  <span>收起</span>
                </>
              ) : (
                <>
                  <ChevronDown size={13} aria-hidden />
                  <span>替换订阅</span>
                </>
              )}
            </button>
          )}
        </div>

        {showSubForm && (
          <form
            id="subscription-form"
            className="mt-3 flex flex-wrap items-end gap-2 border-t border-line-subtle pt-3"
            onSubmit={save}
          >
            <label className="grid min-w-44 flex-1 gap-1 text-xs font-medium text-muted">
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
          <p role="status" className="aph-banner-success mt-3 flex items-center gap-2 px-3 py-2 text-xs">
            <CheckCircle2 size={14} className="shrink-0" aria-hidden />
            <span>{notice}</span>
          </p>
        )}
        {error && (
          <p role="alert" className="aph-banner-danger mt-3 flex items-center gap-2 px-3 py-2 text-xs">
            <XCircle size={15} className="shrink-0" aria-hidden />
            <span>{error}</span>
          </p>
        )}
      </section>

      {autoAvailable && (
        <section
          className={isGlass ? "aph-hero-card p-4" : "aph-banner-accent px-4 py-3"}
          aria-labelledby="agent-auto-title"
        >
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex min-w-0 items-center gap-2.5">
              <span className={`aph-brand-mark shrink-0 ${isGlass ? "size-9" : "size-8"}`}>
                <Sparkles size={isGlass ? 17 : 15} aria-hidden />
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
                <p className="mt-0.5 flex flex-wrap items-center gap-1.5 text-xs text-muted">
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
                  <Check size={12} aria-hidden />
                  <span>当前已选</span>
                </span>
              ) : (
                <button
                  type="button"
                  className={`aph-btn-primary${isGlass ? "" : " h-7 min-h-0 px-2.5 text-xs"}`}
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

      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="relative min-w-44 max-w-sm flex-1">
          <Search
            size={14}
            aria-hidden
            className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-muted"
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
            className={`aph-input pl-8! ${query ? "pr-8!" : ""}`}
          />
          {query && (
            <button
              type="button"
              onClick={() => setQuery("")}
              aria-label="清空搜索"
              className="absolute top-1/2 right-1.5 grid size-6 -translate-y-1/2 cursor-pointer place-items-center rounded-[var(--radius-sm)] text-muted transition-colors hover:bg-[var(--bg-hover)] hover:text-ink focus-visible:outline-2 focus-visible:outline-[var(--border-focus)]"
            >
              <X size={13} aria-hidden />
            </button>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            className={`aph-btn-secondary${isGlass ? "" : " h-7 min-h-0 px-2.5 text-xs"}`}
            disabled={busy || corePid === null || !configured}
            onClick={refresh}
          >
            <RefreshCw
              size={13}
              aria-hidden
              className={
                action === "refreshing" ? "animate-spin motion-reduce:animate-none" : ""
              }
            />
            <span>{action === "refreshing" ? "正在更新…" : "更新订阅"}</span>
          </button>
          <button
            type="button"
            className={`aph-btn-secondary${isGlass ? "" : " h-7 min-h-0 px-2.5 text-xs"}`}
            disabled={busy || proxies.length === 0}
            onClick={testAll}
          >
            <Gauge size={13} aria-hidden />
            <span>{action === "testing" ? "正在测速…" : "全部测速"}</span>
          </button>
        </div>
      </div>

      <section className="aph-card overflow-hidden" aria-labelledby="nodes-list-title">
        <h2 id="nodes-list-title" className="sr-only">
          可用节点列表
        </h2>

        {baseRows.length === 0 ? (
          <div className="px-4 py-8 text-center text-sm text-muted">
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
          <div className="flex flex-col items-center gap-3 px-4 py-8 text-center">
            <p className="text-sm text-muted">未找到匹配 “{query.trim()}” 的节点。</p>
            <button
              type="button"
              className={`aph-btn-secondary${isGlass ? "" : " h-7 min-h-0 px-2.5 text-xs"}`}
              onClick={() => setQuery("")}
            >
              清空搜索
            </button>
          </div>
        ) : (
          <table className="w-full table-fixed text-sm">
            <thead className="border-b border-line bg-[var(--surface-inset)] text-left text-xs text-muted">
              <tr>
                <th scope="col" className="px-4 py-2.5 font-medium">
                  节点
                </th>
                <th scope="col" className="hidden w-28 py-2.5 font-medium min-[641px]:table-cell">
                  通用延迟
                </th>
                <th scope="col" className="hidden w-28 py-2.5 font-medium min-[641px]:table-cell">
                  Gemini
                </th>
                <th scope="col" className="w-20 px-4 py-2.5 text-right font-medium">
                  操作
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
                      <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
                        <span className="wrap-anywhere">{name}</span>
                        <span className="font-mono text-[11px] font-normal text-muted">
                          {type}
                        </span>
                      </div>
                      <div className="mt-1 flex flex-wrap items-center gap-2 min-[641px]:hidden">
                        <span className="inline-flex items-center gap-1 text-[11px] font-normal text-muted">
                          <span>通用</span>
                          {renderDelayBadge(delay)}
                        </span>
                        <span className="inline-flex items-center gap-1 text-[11px] font-normal text-muted">
                          <span>Gemini</span>
                          {name === "Agent-Auto" ? (
                            <span className="aph-badge aph-badge-info">自动优选</span>
                          ) : (
                            renderDelayBadge(geminiDelay)
                          )}
                        </span>
                      </div>
                    </th>
                    <td className="hidden py-2.5 min-[641px]:table-cell">
                      {renderDelayBadge(delay)}
                    </td>
                    <td className="hidden py-2.5 min-[641px]:table-cell">
                      {name === "Agent-Auto" ? (
                        <span className="aph-badge aph-badge-info">自动优选</span>
                      ) : (
                        renderDelayBadge(geminiDelay)
                      )}
                    </td>
                    <td className="px-4 py-2.5 text-right">
                      {selected ? (
                        <span className="aph-badge aph-badge-success">
                          <Check size={12} aria-hidden />
                          <span>已选</span>
                        </span>
                      ) : (
                        <button
                          type="button"
                          className="aph-btn-secondary h-7 min-h-0 px-2.5 text-xs"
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
    </div>
  );
}

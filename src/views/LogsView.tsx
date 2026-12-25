import {
  Activity,
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  List,
  Loader2,
  RotateCw,
  Search,
  Square,
  Terminal,
  X,
  XCircle,
} from "lucide-react";
import { useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import {
  getMonitorSnapshot,
  MONITOR_WINDOW_MS,
  retryMonitor,
  subscribeMonitorStore,
  type TrafficSample,
} from "../api/monitorStore";
import { formatBytes, formatRate } from "../components/ui";

const pageSize = 30;
const gapThresholdMs = 3_000;

type LogLevelFilter = "all" | "info" | "warning" | "error";

const LOG_LEVEL_OPTIONS: ReadonlyArray<{ value: LogLevelFilter; label: string }> = [
  { value: "all", label: "全部" },
  { value: "info", label: "info" },
  { value: "warning", label: "warning" },
  { value: "error", label: "error" },
];

function formatCount(count: number, unit: string): string {
  return `${count}\u00A0${unit}`;
}

function cssVar(styles: CSSStyleDeclaration, name: string, fallback: string) {
  return styles.getPropertyValue(name).trim() || fallback;
}

function isGlassPreset(): boolean {
  if (typeof document === "undefined") return false;
  return document.documentElement.dataset.ui === "glass";
}

function drawTrafficChart(element: HTMLCanvasElement, samples: TrafficSample[]) {
  const context = element.getContext("2d");
  if (!context) return;
  const { width, height } = element.getBoundingClientRect();
  if (!width || !height) return;

  const ratio = window.devicePixelRatio || 1;
  element.width = Math.round(width * ratio);
  element.height = Math.round(height * ratio);
  context.scale(ratio, ratio);

  const styles = getComputedStyle(document.documentElement);
  const glass = isGlassPreset();
  const upColor = cssVar(styles, "--accent", "#5ce6cc");
  const downColor = glass
    ? cssVar(styles, "--accent-2", "#5ea2ff")
    : cssVar(styles, "--status-success", "#34d399");
  const gridColor = cssVar(styles, "--border-subtle", "rgb(220 235 255 / 12%)");
  const baseGridColor =
    styles.getPropertyValue("--border").trim() ||
    cssVar(styles, "--border-default", "rgb(220 235 255 / 20%)");
  const labelColor =
    styles.getPropertyValue("--text-muted").trim() ||
    cssVar(styles, "--text-tertiary", "#93a1b7");
  const monoFont = cssVar(styles, "--font-mono", "monospace");

  const left = 84;
  const top = 14;
  const bottom = height - 24;
  const right = width - 16;
  const plotHeight = bottom - top;
  const plotWidth = right - left;
  if (plotWidth <= 0 || plotHeight <= 0) return;

  const newest = samples.at(-1)?.time ?? performance.now();
  const oldest = newest - MONITOR_WINDOW_MS;
  const peak = samples.reduce((max, { up, down }) => Math.max(max, up, down), 1);
  const magnitude = 10 ** Math.floor(Math.log10(peak));
  const ceiling = Math.ceil(peak / magnitude) * magnitude;

  context.font = `11px ${monoFont}`;
  context.textAlign = "right";
  context.textBaseline = "middle";
  context.lineWidth = 1;
  context.setLineDash([]);

  for (let i = 0; i <= 4; i++) {
    const y = Math.round(top + (plotHeight * i) / 4) + 0.5;
    context.beginPath();
    context.strokeStyle = i === 4 ? baseGridColor : gridColor;
    context.moveTo(left, y);
    context.lineTo(right, y);
    context.stroke();

    const level = ceiling * (1 - i / 4);
    if (level >= 1 || i === 4) {
      context.fillStyle = labelColor;
      context.fillText(formatRate(level), left - 8, y);
    }
  }

  context.fillStyle = labelColor;
  context.textAlign = "left";
  context.fillText("60s\u00A0前", left, height - 9);
  context.textAlign = "right";
  context.fillText("现在", right, height - 9);

  if (samples.length === 0) return;

  const series = [
    {
      field: "down" as const,
      color: downColor,
      dashed: true,
      fillAlpha: glass ? 0.14 : 0.08,
    },
    {
      field: "up" as const,
      color: upColor,
      dashed: false,
      fillAlpha: glass ? 0.22 : 0.1,
    },
  ];

  context.save();
  context.beginPath();
  context.rect(left, top - 2, plotWidth, plotHeight + 4);
  context.clip();

  for (const { field, color, dashed, fillAlpha } of series) {
    const segments: Array<Array<{ x: number; y: number }>> = [];
    let current: Array<{ x: number; y: number }> = [];
    let previous = -Infinity;

    for (const sample of samples) {
      const x = left + (plotWidth * (sample.time - oldest)) / MONITOR_WINDOW_MS;
      const y = bottom - (plotHeight * sample[field]) / ceiling;
      if (sample.time - previous > gapThresholdMs && current.length > 0) {
        segments.push(current);
        current = [];
      }
      current.push({ x, y });
      previous = sample.time;
    }
    if (current.length > 0) segments.push(current);

    for (const seg of segments) {
      if (seg.length >= 2) {
        context.save();
        context.globalAlpha = fillAlpha;
        if (glass) {
          const gradient = context.createLinearGradient(0, top, 0, bottom);
          gradient.addColorStop(0, color);
          gradient.addColorStop(1, "transparent");
          context.fillStyle = gradient;
        } else {
          context.fillStyle = color;
        }
        context.beginPath();
        context.moveTo(seg[0].x, bottom);
        for (const point of seg) {
          context.lineTo(point.x, point.y);
        }
        context.lineTo(seg[seg.length - 1].x, bottom);
        context.closePath();
        context.fill();
        context.restore();

        context.save();
        context.beginPath();
        context.lineWidth = glass ? 2 : 1.75;
        context.lineJoin = "round";
        context.lineCap = "round";
        context.strokeStyle = color;
        context.setLineDash(dashed ? (glass ? [6, 4] : [5, 4]) : []);
        context.moveTo(seg[0].x, seg[0].y);
        for (let i = 1; i < seg.length; i++) {
          context.lineTo(seg[i].x, seg[i].y);
        }
        context.stroke();
        context.restore();
      } else {
        context.save();
        context.beginPath();
        context.fillStyle = color;
        context.arc(seg[0].x, seg[0].y, 2.5, 0, Math.PI * 2);
        context.fill();
        context.restore();
      }
    }
  }

  context.restore();
}

function TrafficChart({
  samples,
  onUiPresetChange,
}: {
  samples: TrafficSample[];
  onUiPresetChange?: (isGlass: boolean) => void;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const samplesRef = useRef(samples);
  samplesRef.current = samples;
  const onUiPresetChangeRef = useRef(onUiPresetChange);
  onUiPresetChangeRef.current = onUiPresetChange;

  useLayoutEffect(() => {
    const element = canvas.current;
    if (!element) return;

    const redraw = () => {
      onUiPresetChangeRef.current?.(isGlassPreset());
      drawTrafficChart(element, samplesRef.current);
    };

    const resizeObserver = new ResizeObserver(redraw);
    resizeObserver.observe(element);

    const themeObserver = new MutationObserver(redraw);
    themeObserver.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme", "data-ui", "data-atmosphere"],
    });

    return () => {
      resizeObserver.disconnect();
      themeObserver.disconnect();
    };
  }, []);

  useLayoutEffect(() => {
    const element = canvas.current;
    if (!element) return;
    drawTrafficChart(element, samples);
  }, [samples]);

  return (
    <canvas
      ref={canvas}
      className="block h-52 w-full"
      role="img"
      aria-label="最近 60 秒的上传和下载速率折线图"
    />
  );
}

function address(host: string, port: string) {
  if (!host) return "—";
  if (!port || port === "0") return host;
  return (host.includes(":") ? "[" + host + "]" : host) + ":" + port;
}

function logLevelClass(type: string) {
  const normalized = type.toLowerCase();
  if (normalized === "error") return "text-[var(--status-danger)]";
  if (normalized === "warning") return "text-[var(--status-warning)]";
  if (normalized === "info") return "text-[var(--status-success)]";
  return "text-[var(--status-info)]";
}

export default function LogsView({ coreRunning }: { coreRunning: boolean }) {
  const { streams, samples, connections, logs, error } = useSyncExternalStore(
    subscribeMonitorStore,
    getMonitorSnapshot,
  );
  const [page, setPage] = useState(0);
  const [connQuery, setConnQuery] = useState("");
  const [logLevel, setLogLevel] = useState<LogLevelFilter>("all");
  const [logQuery, setLogQuery] = useState("");
  const [glassDownColor, setGlassDownColor] = useState<boolean>(() => isGlassPreset());

  const latest = streams.traffic ? samples.at(-1) : undefined;

  const trimmedConnQuery = connQuery.trim().toLowerCase();
  const filteredConnections = useMemo(() => {
    const sorted = [...connections].sort(
      (a, b) => b.start.localeCompare(a.start) || a.id.localeCompare(b.id),
    );
    if (!trimmedConnQuery) return sorted;
    return sorted.filter(({ metadata, chains }) => {
      const target = [
        metadata.host,
        metadata.destinationIP,
        metadata.sourceIP,
        metadata.process,
        ...(chains ?? []),
      ]
        .filter(Boolean)
        .join(" ")
        .toLowerCase();
      return target.includes(trimmedConnQuery);
    });
  }, [connections, trimmedConnQuery]);

  const pages = Math.max(1, Math.ceil(filteredConnections.length / pageSize));
  const currentPage = Math.min(page, pages - 1);
  const rows = filteredConnections.slice(currentPage * pageSize, (currentPage + 1) * pageSize);

  const trimmedLogQuery = logQuery.trim().toLowerCase();
  const filteredLogs = useMemo(() => {
    return logs
      .slice()
      .reverse()
      .filter(({ type, payload }) => {
        if (logLevel !== "all" && type.toLowerCase() !== logLevel) return false;
        if (!trimmedLogQuery) return true;
        return (
          payload.toLowerCase().includes(trimmedLogQuery) ||
          type.toLowerCase().includes(trimmedLogQuery)
        );
      });
  }, [logs, logLevel, trimmedLogQuery]);

  const connected = streams.traffic && streams.connections && streams.logs;
  const reconnecting = Object.values(streams).includes(false);
  const status = error
    ? "监控连接失败"
    : !coreRunning
      ? "内核已停止"
      : connected
        ? "实时连接"
        : reconnecting
          ? "正在重连"
          : "正在连接";

  const statusBadgeClass = error
    ? "aph-badge aph-badge-danger"
    : !coreRunning
      ? "aph-badge aph-badge-neutral"
      : connected
        ? "aph-badge aph-badge-success"
        : "aph-badge aph-badge-warning";

  const downBorderClass = glassDownColor
    ? "border-[var(--accent-2)]"
    : "border-[var(--status-success)]";
  const downTextClass = glassDownColor
    ? "text-[var(--accent-2)]"
    : "text-[var(--status-success)]";

  function renderStatusIcon() {
    if (error) return <XCircle size={11} aria-hidden />;
    if (!coreRunning) return <Square size={9} strokeWidth={2.2} aria-hidden />;
    if (connected) return <CheckCircle2 size={11} strokeWidth={2.1} aria-hidden />;
    return <Loader2 size={11} className="animate-spin motion-reduce:animate-none" aria-hidden />;
  }

  function handleConnQueryChange(value: string) {
    setConnQuery(value);
    setPage(0);
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-[var(--text-xl)] font-semibold tracking-tight text-ink">实时监控</h1>
        <span className={statusBadgeClass} role="status">
          {renderStatusIcon()}
          <span>{status}</span>
        </span>
      </div>

      {error && (
        <div
          className="aph-banner-danger flex flex-wrap items-center justify-between gap-3 px-4 py-3 text-sm"
          role="alert"
        >
          <span className="flex items-center gap-2">
            <XCircle size={15} className="shrink-0" aria-hidden />
            <span>{error}</span>
          </span>
          <button
            type="button"
            className="aph-btn-secondary h-7 min-h-0 px-2.5 text-xs"
            onClick={retryMonitor}
          >
            <RotateCw size={13} aria-hidden />
            <span>重试</span>
          </button>
        </div>
      )}

      <section className="aph-card p-4" aria-labelledby="traffic-title">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 id="traffic-title" className="flex items-center gap-2 text-sm font-semibold text-ink">
            <Activity size={15} className="text-accent" aria-hidden />
            实时速率
          </h2>
          <div className="flex items-center gap-4 text-xs text-muted" aria-hidden>
            <span className="flex items-center gap-1.5">
              <span className="inline-block h-0.5 w-4 rounded-full bg-[var(--accent)]" />
              上传
            </span>
            <span className="flex items-center gap-1.5">
              <span
                className={`inline-block h-0 w-4 border-t-2 border-dashed ${downBorderClass}`}
              />
              下载
            </span>
          </div>
        </div>

        <dl className="mt-3 mb-3 grid grid-cols-2 gap-3">
          <div className="aph-card-inset px-3 py-2">
            <dt className="flex items-center gap-1.5 text-xs text-muted">
              <ArrowUp size={12} className="text-[var(--accent)]" aria-hidden />
              上传
            </dt>
            <dd
              className="aph-tabular mt-0.5 font-mono text-base font-semibold text-ink"
              data-rate="up"
            >
              {latest ? formatRate(latest.up) : "—"}
            </dd>
          </div>
          <div className="aph-card-inset px-3 py-2">
            <dt className="flex items-center gap-1.5 text-xs text-muted">
              <ArrowDown size={12} className={downTextClass} aria-hidden />
              下载
            </dt>
            <dd
              className="aph-tabular mt-0.5 font-mono text-base font-semibold text-ink"
              data-rate="down"
            >
              {latest ? formatRate(latest.down) : "—"}
            </dd>
          </div>
        </dl>

        <div className="aph-card-inset px-2 py-2">
          <TrafficChart samples={samples} onUiPresetChange={setGlassDownColor} />
        </div>
      </section>

      <section className="aph-card overflow-hidden" aria-labelledby="connections-title">
        <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
          <div className="flex items-center gap-2">
            <h2
              id="connections-title"
              className="flex items-center gap-2 text-sm font-semibold text-ink"
            >
              <List size={15} className="text-accent" aria-hidden />
              活动连接
            </h2>
            {streams.connections && (
              <span
                className={
                  trimmedConnQuery
                    ? "aph-badge aph-badge-accent aph-tabular"
                    : "aph-badge aph-badge-neutral aph-tabular"
                }
              >
                {trimmedConnQuery
                  ? `${filteredConnections.length} / ${formatCount(connections.length, "条")}`
                  : formatCount(connections.length, "条")}
              </span>
            )}
          </div>

          <div className="relative w-full sm:w-64">
            <Search
              size={14}
              className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-muted"
              aria-hidden
            />
            <input
              type="text"
              className="aph-input pr-8! pl-8!"
              placeholder="筛选域名 / IP / 进程 / 路由"
              aria-label="筛选活动连接"
              value={connQuery}
              onChange={(e) => handleConnQueryChange(e.target.value)}
            />
            {connQuery && (
              <button
                type="button"
                className="absolute top-1/2 right-1.5 inline-flex size-6 -translate-y-1/2 cursor-pointer items-center justify-center rounded-[var(--radius-sm)] text-muted transition-colors hover:bg-[var(--bg-hover)] hover:text-ink focus-visible:outline-2 focus-visible:outline-[var(--border-focus)]"
                aria-label="清除连接筛选"
                onClick={() => handleConnQueryChange("")}
              >
                <X size={13} aria-hidden />
              </button>
            )}
          </div>
        </div>

        {!streams.connections || rows.length === 0 ? (
          <p className="border-t border-line px-4 py-6 text-sm text-muted">
            {!streams.connections
              ? coreRunning
                ? "等待连接数据…"
                : "启动 mihomo 后可以查看连接。"
              : connections.length === 0
                ? "暂无活动连接。"
                : "没有匹配筛选条件的活动连接。"}
          </p>
        ) : (
          <>
            <div className="border-t border-line">
              <table className="w-full table-fixed text-sm">
                <thead className="bg-[var(--bg-canvas)] text-left text-xs text-muted">
                  <tr>
                    <th scope="col" className="px-4 py-2 font-medium">
                      目标
                    </th>
                    <th scope="col" className="hidden px-4 py-2 font-medium min-[641px]:table-cell">
                      来源
                    </th>
                    <th scope="col" className="hidden px-4 py-2 font-medium min-[641px]:table-cell">
                      路由
                    </th>
                    <th
                      scope="col"
                      className="hidden w-24 px-4 py-2 text-right font-medium min-[641px]:table-cell"
                    >
                      上传
                    </th>
                    <th
                      scope="col"
                      className="hidden w-24 px-4 py-2 text-right font-medium min-[641px]:table-cell"
                    >
                      下载
                    </th>
                    <th
                      scope="col"
                      className="w-24 px-4 py-2 text-right font-medium min-[641px]:hidden"
                    >
                      流量
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map(({ id, metadata, upload, download, start, chains }) => {
                    const orderedChains = chains ? chains.slice().reverse() : [];
                    const lastHop = orderedChains[orderedChains.length - 1];
                    return (
                      <tr
                        key={id}
                        className="border-t border-line-subtle align-top transition-colors hover:bg-[var(--surface-row-hover)]"
                        title={new Date(start).toLocaleString()}
                      >
                        <th
                          scope="row"
                          className="wrap-anywhere px-4 py-2 text-left font-medium text-ink"
                        >
                          <span className="block">
                            {address(
                              metadata.host || metadata.destinationIP,
                              metadata.destinationPort,
                            )}
                          </span>
                          <span className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs font-normal text-muted">
                            <span className="font-mono uppercase">{metadata.network}</span>
                            {metadata.process && (
                              <span className="min-[641px]:hidden">{metadata.process}</span>
                            )}
                            {lastHop && (
                              <span className="aph-badge aph-badge-neutral min-[641px]:hidden">
                                {lastHop}
                              </span>
                            )}
                          </span>
                        </th>
                        <td className="hidden wrap-anywhere px-4 py-2 text-muted min-[641px]:table-cell">
                          <span className="aph-tabular font-mono text-xs">
                            {address(metadata.sourceIP, metadata.sourcePort)}
                          </span>
                          {metadata.process && (
                            <span className="mt-0.5 block text-xs text-muted">
                              {metadata.process}
                            </span>
                          )}
                        </td>
                        <td className="hidden wrap-anywhere px-4 py-2 min-[641px]:table-cell">
                          {orderedChains.length > 0 ? (
                            <div className="flex flex-wrap items-center gap-1 text-xs text-muted">
                              {orderedChains.map((hop, idx) => (
                                <span key={hop + "-" + idx} className="inline-flex items-center gap-1">
                                  {idx > 0 && (
                                    <span className="text-muted" aria-hidden>
                                      →
                                    </span>
                                  )}
                                  <span
                                    className={
                                      idx === orderedChains.length - 1
                                        ? "aph-badge aph-badge-neutral"
                                        : "text-muted"
                                    }
                                  >
                                    {hop}
                                  </span>
                                </span>
                              ))}
                            </div>
                          ) : (
                            <span className="text-muted">—</span>
                          )}
                        </td>
                        <td className="aph-tabular hidden w-24 whitespace-nowrap px-4 py-2 text-right font-mono text-xs text-ink min-[641px]:table-cell">
                          {formatBytes(upload)}
                        </td>
                        <td className="aph-tabular hidden w-24 whitespace-nowrap px-4 py-2 text-right font-mono text-xs text-ink min-[641px]:table-cell">
                          {formatBytes(download)}
                        </td>
                        <td className="aph-tabular w-24 whitespace-nowrap px-4 py-2 text-right font-mono text-xs text-ink min-[641px]:hidden">
                          <span className="block">↑ {formatBytes(upload)}</span>
                          <span className="mt-0.5 block text-muted">↓ {formatBytes(download)}</span>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>

            {pages > 1 && (
              <div className="flex items-center justify-between gap-3 border-t border-line px-4 py-2.5 text-xs text-muted">
                <span className="aph-tabular font-mono">
                  {currentPage * pageSize + 1}–
                  {Math.min((currentPage + 1) * pageSize, filteredConnections.length)} /{" "}
                  {filteredConnections.length}
                </span>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    className="aph-btn-secondary h-7 min-h-0 px-2.5 text-xs"
                    disabled={currentPage === 0}
                    onClick={() => setPage(currentPage - 1)}
                  >
                    <ChevronLeft size={13} aria-hidden />
                    <span>上一页</span>
                  </button>
                  <span className="aph-tabular min-w-12 text-center font-mono">
                    {currentPage + 1} / {pages}
                  </span>
                  <button
                    type="button"
                    className="aph-btn-secondary h-7 min-h-0 px-2.5 text-xs"
                    disabled={currentPage === pages - 1}
                    onClick={() => setPage(currentPage + 1)}
                  >
                    <span>下一页</span>
                    <ChevronRight size={13} aria-hidden />
                  </button>
                </div>
              </div>
            )}
          </>
        )}
      </section>

      <section className="aph-card overflow-hidden" aria-labelledby="logs-title">
        <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
          <div className="flex items-center gap-2">
            <h2
              id="logs-title"
              className="flex items-center gap-2 text-sm font-semibold text-ink"
            >
              <Terminal size={15} className="text-accent" aria-hidden />
              内核日志
            </h2>
            {logs.length > 0 && (
              <span
                className={
                  logLevel !== "all" || trimmedLogQuery
                    ? "aph-badge aph-badge-accent aph-tabular"
                    : "aph-badge aph-badge-neutral aph-tabular"
                }
              >
                {logLevel !== "all" || trimmedLogQuery
                  ? `${filteredLogs.length} / ${formatCount(logs.length, "条")}`
                  : formatCount(logs.length, "条")}
              </span>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <div className="aph-segmented" role="group" aria-label="日志级别筛选">
              {LOG_LEVEL_OPTIONS.map((option) => (
                <button
                  key={option.value}
                  type="button"
                  className="aph-segmented-btn"
                  aria-pressed={logLevel === option.value}
                  onClick={() => setLogLevel(option.value)}
                >
                  {option.label}
                </button>
              ))}
            </div>

            <div className="relative w-full sm:w-52">
              <Search
                size={14}
                className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-muted"
                aria-hidden
              />
              <input
                type="text"
                className="aph-input pr-8! pl-8!"
                placeholder="筛选日志内容"
                aria-label="筛选内核日志"
                value={logQuery}
                onChange={(e) => setLogQuery(e.target.value)}
              />
              {logQuery && (
                <button
                  type="button"
                  className="absolute top-1/2 right-1.5 inline-flex size-6 -translate-y-1/2 cursor-pointer items-center justify-center rounded-[var(--radius-sm)] text-muted transition-colors hover:bg-[var(--bg-hover)] hover:text-ink focus-visible:outline-2 focus-visible:outline-[var(--border-focus)]"
                  aria-label="清除日志筛选"
                  onClick={() => setLogQuery("")}
                >
                  <X size={13} aria-hidden />
                </button>
              )}
            </div>
          </div>
        </div>

        {filteredLogs.length === 0 ? (
          <p className="border-t border-line px-4 py-6 text-sm text-muted">
            {logs.length === 0
              ? coreRunning
                ? "等待新日志…"
                : "启动 mihomo 后可以查看日志。"
              : "没有匹配筛选条件的日志。"}
          </p>
        ) : (
          <ol className="aph-scroll max-h-72 overflow-y-auto border-t border-line bg-[var(--bg-canvas)] px-4 py-2 font-mono text-xs">
            {filteredLogs.map(({ type, time, payload }, index) => (
              <li
                key={time + "-" + index}
                className="flex gap-3 border-b border-line-subtle py-1.5 last:border-0"
              >
                <time className="aph-tabular shrink-0 text-muted">
                  {new Date(time).toLocaleTimeString("zh-CN", { hour12: false })}
                </time>
                <span className={"w-14 shrink-0 font-medium uppercase " + logLevelClass(type)}>
                  {type}
                </span>
                <span className="wrap-anywhere text-ink">{payload}</span>
              </li>
            ))}
          </ol>
        )}
      </section>
    </div>
  );
}

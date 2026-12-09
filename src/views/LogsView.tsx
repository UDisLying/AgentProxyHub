import { Activity, ArrowDown, ArrowUp, List, Terminal } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { subscribeMonitor, type Connection, type Feed, type KernelLog, type Traffic } from "../api/monitor";

const windowMs = 60_000;
const pageSize = 30;
const upColor = "#4338ca";
const downColor = "#0f766e";

interface Sample extends Traffic {
  time: number;
}

function bytes(value: number) {
  if (value < 1024) return Math.round(value) + " B";
  if (value < 1024 ** 2) return (value / 1024).toFixed(1) + " KiB";
  if (value < 1024 ** 3) return (value / 1024 ** 2).toFixed(1) + " MiB";
  return (value / 1024 ** 3).toFixed(1) + " GiB";
}

function TrafficChart({ samples }: { samples: Sample[] }) {
  const canvas = useRef<HTMLCanvasElement>(null);

  useLayoutEffect(() => {
    const element = canvas.current;
    const context = element?.getContext("2d");
    if (!element || !context) return;

    function draw() {
      if (!element || !context) return;
      const { width, height } = element.getBoundingClientRect();
      if (!width || !height) return;
      const ratio = window.devicePixelRatio;
      element.width = Math.round(width * ratio);
      element.height = Math.round(height * ratio);
      context.scale(ratio, ratio);
      const left = 76;
      const top = 14;
      const bottom = height - 23;
      const right = width - 16;
      const newest = samples.at(-1)?.time ?? performance.now();
      const oldest = newest - windowMs;
      const peak = samples.reduce((max, { up, down }) => Math.max(max, up, down), 1);
      const magnitude = 10 ** Math.floor(Math.log10(peak));
      const ceiling = Math.ceil(peak / magnitude) * magnitude;
      context.font = '11px "Segoe UI", sans-serif';
      context.strokeStyle = "#e3e9f2";
      context.fillStyle = "#475569";
      context.textAlign = "right";
      context.textBaseline = "middle";
      for (let i = 0; i <= 4; i++) {
        const y = top + (bottom - top) * i / 4;
        context.beginPath();
        context.moveTo(left, y);
        context.lineTo(right, y);
        context.stroke();
        const level = ceiling * (1 - i / 4);
        if (level >= 1 || i === 4) context.fillText(bytes(level) + "/s", left - 7, y);
      }
      context.textAlign = "left";
      context.fillText("60 秒前", left, height - 9);
      context.textAlign = "right";
      context.fillText("现在", right, height - 9);

      for (const [field, color] of [["up", upColor], ["down", downColor]] as const) {
        context.beginPath();
        context.lineWidth = 2;
        context.strokeStyle = color;
        context.setLineDash(field === "down" ? [6, 4] : []);
        let previous = -Infinity;
        for (const sample of samples) {
          const x = left + (right - left) * (sample.time - oldest) / windowMs;
          const y = bottom - (bottom - top) * sample[field] / ceiling;
          if (sample.time - previous > 3_000) context.moveTo(x, y);
          else context.lineTo(x, y);
          previous = sample.time;
        }
        context.stroke();
      }
    }

    const observer = new ResizeObserver(draw);
    observer.observe(element);
    draw();
    return () => observer.disconnect();
  }, [samples]);

  return <canvas ref={canvas} className="block h-48 w-full" role="img" aria-label="最近 60 秒的上传和下载速率折线图" />;
}

function address(host: string, port: string) {
  if (!host) return "—";
  if (!port || port === "0") return host;
  return (host.includes(":") ? "[" + host + "]" : host) + ":" + port;
}

export default function LogsView({ coreRunning }: { coreRunning: boolean }) {
  const [streams, setStreams] = useState<Partial<Record<Feed, boolean>>>({});
  const [samples, setSamples] = useState<Sample[]>([]);
  const [connections, setConnections] = useState<Connection[]>([]);
  const [logs, setLogs] = useState<KernelLog[]>([]);
  const [page, setPage] = useState(0);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);

  useEffect(() => {
    if (!coreRunning) return;
    let active = true;
    const subscription = subscribeMonitor((event) => {
      if (!active) return;
      switch (event.kind) {
        case "traffic": {
          const time = performance.now();
          setSamples((previous) => [...previous.filter((sample) => sample.time > time - windowMs), { ...event.data, time }]);
          break;
        }
        case "connections":
          setConnections(event.data.connections ?? []);
          break;
        case "log":
          setLogs((previous) => [...previous.slice(-99), event.data]);
          break;
        case "connectionState":
          setStreams((previous) => ({ ...previous, [event.data.feed]: event.data.online }));
          break;
      }
    });
    void subscription.catch((cause) => { if (active) setError(String(cause)); });
    return () => {
      active = false;
      void subscription.then((stop) => stop()).catch(() => {});
    };
  }, [coreRunning, retry]);

  const latest = streams.traffic ? samples.at(-1) : undefined;
  const pages = Math.max(1, Math.ceil(connections.length / pageSize));
  const currentPage = Math.min(page, pages - 1);
  const rows = [...connections].sort((a, b) => b.start.localeCompare(a.start) || a.id.localeCompare(b.id))
    .slice(currentPage * pageSize, (currentPage + 1) * pageSize);
  const connected = streams.traffic && streams.connections && streams.logs;
  const reconnecting = Object.values(streams).includes(false);
  const status = error ? "监控连接失败" : !coreRunning ? "内核已停止" : connected ? "实时连接" :
    reconnecting ? "正在重连" : "正在连接";

  return (
    <>
      <div className="mb-6 flex flex-wrap items-center justify-between gap-4">
        <h1 className="text-3xl font-semibold tracking-tight">实时监控</h1>
        <span className="flex items-center gap-2 text-sm text-muted" role="status">
          <span className={"size-2 rounded-full " + (connected ? "bg-emerald-500" : "bg-slate-400")} />
          {status}
        </span>
      </div>
      {error && (
        <div className="mb-4 flex items-center justify-between gap-3 rounded-lg bg-red-50 px-3 py-2 text-sm text-red-800" role="alert">
          {error}
          <button type="button" className="cursor-pointer underline" onClick={() => {
            setError("");
            setStreams({});
            setRetry((value) => value + 1);
          }}>重试</button>
        </div>
      )}
      <section className="rounded-2xl border border-line bg-panel p-5 shadow-sm" aria-labelledby="traffic-title">
        <h2 id="traffic-title" className="flex items-center gap-2 font-semibold"><Activity size={18} className="text-accent" aria-hidden />实时速率</h2>
        <dl className="my-3 grid grid-cols-2 gap-3 border-b border-line pb-3 sm:max-w-sm">
          <div className="rounded-lg bg-tint px-3 py-2">
            <dt className="flex items-center gap-1 text-sm text-accent"><ArrowUp size={15} aria-hidden /> 上传</dt>
            <dd className="font-mono font-semibold" data-rate="up">{latest ? bytes(latest.up) + "/s" : "—"}</dd>
          </div>
          <div className="rounded-lg bg-teal-50 px-3 py-2">
            <dt className="flex items-center gap-1 text-sm text-teal-700"><ArrowDown size={15} aria-hidden /> 下载</dt>
            <dd className="font-mono font-semibold" data-rate="down">{latest ? bytes(latest.down) + "/s" : "—"}</dd>
          </div>
        </dl>
        <TrafficChart samples={samples} />
      </section>

      <section className="mt-5 overflow-hidden rounded-2xl border border-line bg-panel shadow-sm" aria-labelledby="connections-title">
        <div className="flex flex-wrap items-center justify-between gap-2 p-5">
          <h2 id="connections-title" className="flex items-center gap-2 font-semibold"><List size={18} className="text-accent" aria-hidden />活动连接</h2>
          {streams.connections && <span className="text-sm text-muted">{connections.length} 条</span>}
        </div>
        {!streams.connections || rows.length === 0 ? (
          <p className="border-t border-line p-5 text-sm text-muted">
            {streams.connections ? "暂无活动连接。" : coreRunning ? "等待连接数据…" : "启动 mihomo 后可以查看连接。"}
          </p>
        ) : (
          <>
            <div className="overflow-x-auto">
              <table className="w-full min-w-[620px] border-t border-line text-sm">
                <thead className="bg-slate-50 text-left text-muted">
                  <tr>{["目标", "来源", "路由", "上传", "下载"].map((label) => <th key={label} scope="col" className="px-4 py-2 font-medium">{label}</th>)}</tr>
                </thead>
                <tbody>
                  {rows.map(({ id, metadata, upload, download, start, chains }) => (
                    <tr key={id} className="border-t border-line align-top" title={new Date(start).toLocaleString()}>
                      <th scope="row" className="max-w-56 wrap-anywhere px-4 py-2.5 text-left font-medium">
                        {address(metadata.host || metadata.destinationIP, metadata.destinationPort)}
                        <span className="block text-xs uppercase text-muted">{metadata.network}</span>
                      </th>
                      <td className="max-w-48 wrap-anywhere px-4 py-2.5 text-muted">
                        {address(metadata.sourceIP, metadata.sourcePort)}
                        {metadata.process && <span className="block text-xs">{metadata.process}</span>}
                      </td>
                      <td className="max-w-48 wrap-anywhere px-4 py-2.5 text-muted">{chains?.slice().reverse().join(" → ") || "—"}</td>
                      <td className="whitespace-nowrap px-4 py-2.5 font-mono">{bytes(upload)}</td>
                      <td className="whitespace-nowrap px-4 py-2.5 font-mono">{bytes(download)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            {pages > 1 && (
              <div className="flex items-center justify-end gap-4 border-t border-line px-5 py-3 text-sm text-muted">
                <button className="cursor-pointer underline disabled:cursor-default disabled:opacity-50" disabled={currentPage === 0} onClick={() => setPage(currentPage - 1)}>上一页</button>
                {currentPage + 1} / {pages}
                <button className="cursor-pointer underline disabled:cursor-default disabled:opacity-50" disabled={currentPage === pages - 1} onClick={() => setPage(currentPage + 1)}>下一页</button>
              </div>
            )}
          </>
        )}
      </section>

      <section className="mt-5 overflow-hidden rounded-2xl border border-line bg-panel shadow-sm" aria-labelledby="logs-title">
        <h2 id="logs-title" className="flex items-center gap-2 p-5 font-semibold"><Terminal size={18} className="text-accent" aria-hidden />内核日志</h2>
        {logs.length === 0 ? (
          <p className="border-t border-line p-5 text-sm text-muted">{coreRunning ? "等待新日志…" : "启动 mihomo 后可以查看日志。"}</p>
        ) : (
          <ol className="max-h-72 overflow-y-auto border-t border-line bg-slate-50 px-5 py-2 font-mono text-xs">
            {logs.slice().reverse().map(({ type, time, payload }, index) => (
              <li key={time + "-" + index} className="flex gap-3 border-b border-line py-2 last:border-0">
                <time className="shrink-0 text-muted">{new Date(time).toLocaleTimeString("zh-CN", { hour12: false })}</time>
                <span className={"shrink-0 uppercase " + (type === "error" || type === "warning" ? "text-amber-800" : "text-accent")}>{type}</span>
                <span className="wrap-anywhere">{payload}</span>
              </li>
            ))}
          </ol>
        )}
      </section>
    </>
  );
}

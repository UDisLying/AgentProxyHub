import {
  Activity,
  AlertTriangle,
  AppWindow,
  ArrowDown,
  ArrowUp,
  ArrowUpRight,
  Check,
  CheckCircle2,
  ChevronRight,
  CircleStop,
  Copy,
  Download,
  ExternalLink,
  Globe,
  Loader2,
  Play,
  Radio,
  RefreshCw,
  Route,
  Settings2,
  ShieldCheck,
  Sparkles,
  Square,
  Stethoscope,
  XCircle,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { getMonitorSnapshot, subscribeMonitorStore, type TrafficSample } from "../../monitor/store";
import type { CoreStatus, ProxySelfTestResult } from "../../core/api";
import type { RoutingMode } from "../../settings/api";
import type { UpdateMetadata, UpdatePhase, UpdateState } from "../../updates/api";
import type { UiThemePreset } from "../../../app/appearance";
import {
  dangerBtn,
  formatBytes,
  formatRate,
  ghostBtn,
  primaryBtn,
  secondaryBtn,
  type NavView,
  type SettingsSection,
} from "../../../shared/ui";

export interface OverviewViewProps {
  uiPreset: UiThemePreset;
  status?: CoreStatus;
  pending?: "start" | "stop" | "testing" | "savingSettings";
  error: string;
  portWarning: string;
  selfTest: ProxySelfTestResult | null;
  routingMode: RoutingMode;
  directRuleCount: number;
  activeNode: string | null;
  geminiAutoNode?: string | null;
  runningAgentsCount: number;
  hasVisibleUpdate: boolean;
  activeUpdate: UpdateMetadata | null;
  updatePhase: UpdatePhase;
  updateState: UpdateState | null;
  onToggleCore: () => void;
  onRunSelfTest: () => void;
  onNavigate: (view: NavView, section?: SettingsSection) => void;
  onDownloadUpdate: () => void;
  onSkipUpdate: (version: string) => void;
  onOpenRelease: (url: string) => void;
  onToggleInstallOnExit: (enabled: boolean) => void;
  onInstallUpdate: () => void;
}

function formatCount(count: number, unit: string): string {
  return `${count}\u00A0${unit}`;
}

function buildSparklinePoints(
  samples: TrafficSample[],
  field: "up" | "down",
  ceiling: number,
  width: number,
  height: number,
): string {
  if (samples.length < 2) return "";
  const padY = 2;
  const plotH = height - padY * 2;
  return samples
    .map((sample, index) => {
      const x = (index / (samples.length - 1)) * width;
      const y = height - padY - (Math.min(sample[field], ceiling) / ceiling) * plotH;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
}

function MiniSparkline({ samples }: { samples: TrafficSample[] }) {
  const { upPoints, downPoints } = useMemo(() => {
    const recent = samples.slice(-30);
    if (recent.length < 2) return { upPoints: "", downPoints: "" };
    const peak = recent.reduce((max, s) => Math.max(max, s.up, s.down), 1);
    return {
      upPoints: buildSparklinePoints(recent, "up", peak, 160, 28),
      downPoints: buildSparklinePoints(recent, "down", peak, 160, 28),
    };
  }, [samples]);

  if (!upPoints) {
    return (
      <div className="flex h-7 items-center rounded-[var(--radius-sm)] border border-line-subtle bg-[var(--bg-canvas)] px-2.5 text-[11px] text-muted">
        暂无吞吐采样
      </div>
    );
  }

  return (
    <svg
      viewBox="0 0 160 28"
      preserveAspectRatio="none"
      className="block h-7 w-full rounded-[var(--radius-sm)] border border-line-subtle bg-[var(--bg-canvas)]"
      role="img"
      aria-label="近期上传与下载趋势"
    >
      <polyline
        fill="none"
        stroke="var(--status-success)"
        strokeWidth="1.5"
        strokeDasharray="3 2"
        points={downPoints}
      />
      <polyline fill="none" stroke="var(--accent)" strokeWidth="1.6" points={upPoints} />
    </svg>
  );
}

export default function OverviewView({
  uiPreset,
  status,
  pending,
  error,
  portWarning,
  selfTest,
  routingMode,
  directRuleCount,
  activeNode,
  geminiAutoNode,
  runningAgentsCount,
  hasVisibleUpdate,
  activeUpdate,
  updatePhase,
  updateState,
  onToggleCore,
  onRunSelfTest,
  onNavigate,
  onDownloadUpdate,
  onSkipUpdate,
  onOpenRelease,
  onToggleInstallOnExit,
  onInstallUpdate,
}: OverviewViewProps) {
  const monitor = useSyncExternalStore(subscribeMonitorStore, getMonitorSnapshot);
  const [copied, setCopied] = useState(false);
  const copyTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const running = status?.running === true;
  const starting = status?.starting === true || pending === "start";
  const stopping = status?.stopping === true || pending === "stop";

  let statusLabel = "待连接";
  let statusBadgeClass = "aph-badge aph-badge-neutral";
  if (starting) {
    statusLabel = "正在启动";
    statusBadgeClass = "aph-badge aph-badge-warning";
  } else if (stopping) {
    statusLabel = "正在停止";
    statusBadgeClass = "aph-badge aph-badge-warning";
  } else if (running) {
    statusLabel = "运行中";
    statusBadgeClass = "aph-badge aph-badge-success";
  } else if (status?.desiredRunning) {
    statusLabel = "等待重启";
    statusBadgeClass = "aph-badge aph-badge-warning";
  } else if (status?.watchdogError) {
    statusLabel = "启动失败";
    statusBadgeClass = "aph-badge aph-badge-warning";
  } else if (status) {
    statusLabel = "已停止";
    statusBadgeClass = "aph-badge aph-badge-neutral";
  }

  const mixedAddress = status?.mixedPort ? `127.0.0.1:${status.mixedPort}` : "";
  const latestSample = monitor.samples[monitor.samples.length - 1];
  const upRate = running && latestSample ? formatRate(latestSample.up) : "—";
  const downRate = running && latestSample ? formatRate(latestSample.down) : "—";

  const downloadPercent =
    updateState?.totalBytes && updateState.totalBytes > 0
      ? Math.min(100, Math.round((updateState.downloadedBytes / updateState.totalBytes) * 100))
      : null;

  const selfTestOk = Boolean(
    selfTest &&
      selfTest.localPortOk &&
      selfTest.delayMs !== null &&
      (selfTest.geminiNode == null || selfTest.geminiDelayMs !== null),
  );

  async function handleCopyPort() {
    if (!mixedAddress) return;
    try {
      await navigator.clipboard.writeText(mixedAddress);
      setCopied(true);
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        setCopied(false);
        copyTimerRef.current = null;
      }, 1800);
    } catch {
      // Clipboard API may be unavailable in restricted contexts.
    }
  }

  function renderStatusIcon(size = 12) {
    if (starting || stopping) {
      return (
        <Loader2 size={size} className="animate-spin motion-reduce:animate-none" aria-hidden />
      );
    }
    if (running) {
      return <CheckCircle2 size={size} strokeWidth={2.1} aria-hidden />;
    }
    return <Square size={Math.max(10, size - 2)} strokeWidth={2.2} aria-hidden />;
  }

  function renderUpdateBanner(compact = false) {
    if (!hasVisibleUpdate || !activeUpdate) return null;
    const btnCls = compact ? " h-7 min-h-0 px-2.5 text-xs" : "";
    return (
      <section
        aria-label="应用更新提示"
        className={`aph-banner-accent ${compact ? "p-3" : "p-4"}`}
      >
        <div className="flex flex-wrap items-start justify-between gap-2.5">
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <Sparkles size={compact ? 14 : 15} className="shrink-0 text-accent" aria-hidden />
              <span className="text-sm font-semibold text-ink">
                发现新版本 v{activeUpdate.version}
              </span>
              <span className="aph-badge aph-badge-neutral aph-tabular font-mono">
                当前 v{activeUpdate.currentVersion}
              </span>
              <span className="aph-badge aph-badge-neutral">
                {activeUpdate.networkRoute === "localProxy" ? "经本地代理检测" : "直连检测"}
              </span>
            </div>
            {activeUpdate.notes.trim() && (
              <details className="mt-2 text-xs text-muted">
                <summary className="cursor-pointer select-none font-medium text-accent-text hover:underline">
                  查看更新内容
                </summary>
                <pre className="aph-card-inset aph-scroll mt-1.5 max-h-36 overflow-y-auto whitespace-pre-wrap p-2.5 font-sans text-xs leading-relaxed text-muted">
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
                  className={`${primaryBtn}${btnCls}`}
                  onClick={onDownloadUpdate}
                >
                  <Download size={compact ? 13 : 14} aria-hidden />
                  <span>下载更新</span>
                </button>
                <button
                  type="button"
                  className={`${secondaryBtn}${btnCls}`}
                  onClick={() => onSkipUpdate(activeUpdate.version)}
                >
                  跳过此版本
                </button>
              </>
            )}
            {updatePhase === "available" && !updateState?.updaterSupported && (
              <>
                <button
                  type="button"
                  className={`${primaryBtn}${btnCls}`}
                  onClick={() => onOpenRelease(activeUpdate.releaseUrl)}
                >
                  <ExternalLink size={compact ? 13 : 14} aria-hidden />
                  <span>前往 Release 下载</span>
                </button>
                <button
                  type="button"
                  className={`${secondaryBtn}${btnCls}`}
                  onClick={() => onSkipUpdate(activeUpdate.version)}
                >
                  跳过此版本
                </button>
              </>
            )}
            {updatePhase === "readyToInstall" && (
              <>
                <button
                  type="button"
                  className={`${secondaryBtn}${btnCls}`}
                  onClick={() => onToggleInstallOnExit(!updateState?.installOnExit)}
                >
                  {updateState?.installOnExit ? "已设为退出时安装" : "退出时自动安装"}
                </button>
                <button
                  type="button"
                  className={`${primaryBtn}${btnCls}`}
                  onClick={onInstallUpdate}
                >
                  <RefreshCw size={compact ? 13 : 14} aria-hidden />
                  <span>立即重启并更新</span>
                </button>
              </>
            )}
            {updatePhase === "installing" && (
              <span
                className="inline-flex items-center gap-1.5 text-xs font-medium text-accent-text"
                role="status"
              >
                <Loader2
                  size={13}
                  className="animate-spin motion-reduce:animate-none"
                  aria-hidden
                />
                正在停止内核并拉起安装程序…
              </span>
            )}
          </div>
        </div>

        {updatePhase === "downloading" && (
          <div className="mt-2.5 grid gap-1.5">
            <div className="flex items-center justify-between text-xs text-muted" role="status">
              <span>正在下载并准备验签…</span>
              <span className="aph-tabular font-mono">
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
    );
  }

  function renderStatusAlerts(includeSelfTest = true, textSize = "text-sm") {
    return (
      <>
        {status?.watchdogError && (
          <div
            className={`aph-banner-warning flex items-start gap-2 px-3.5 py-2.5 ${textSize}`}
            role="alert"
          >
            <AlertTriangle size={15} className="mt-0.5 shrink-0" aria-hidden />
            <span>{status.watchdogError}</span>
          </div>
        )}

        {portWarning && (
          <div
            className={`aph-banner-warning flex items-start gap-2 px-3.5 py-2.5 ${textSize}`}
            role="status"
          >
            <AlertTriangle size={15} className="mt-0.5 shrink-0" aria-hidden />
            <span>{portWarning}</span>
          </div>
        )}

        {error && (
          <div
            className={`aph-banner-danger flex items-start gap-2 px-3.5 py-2.5 ${textSize}`}
            role="alert"
          >
            <XCircle size={15} className="mt-0.5 shrink-0" aria-hidden />
            <span>{error}</span>
          </div>
        )}

        {includeSelfTest && selfTest && (
          <div
            className={`${selfTestOk ? "aph-banner-success" : "aph-banner-warning"} flex items-start gap-2 px-3.5 py-2.5 ${textSize}`}
            role="status"
          >
            {selfTestOk ? (
              <CheckCircle2 size={15} className="mt-0.5 shrink-0" aria-hidden />
            ) : (
              <AlertTriangle size={15} className="mt-0.5 shrink-0" aria-hidden />
            )}
            <span>{selfTest.message}</span>
          </div>
        )}
      </>
    );
  }

  function renderCopyPortButton(compact = false) {
    return (
      <button
        type="button"
        className={`${ghostBtn} ${compact ? "h-6 min-h-0 px-1.5 text-[11px]" : "h-6 px-2 text-xs"}`}
        disabled={!mixedAddress}
        onClick={() => void handleCopyPort()}
        aria-label={copied ? "已复制混合代理地址" : "一键复制混合代理地址"}
      >
        {copied ? (
          <>
            <Check size={compact ? 11 : 12} className="text-[var(--status-success)]" aria-hidden />
            <span>已复制</span>
          </>
        ) : (
          <>
            <Copy size={compact ? 11 : 12} aria-hidden />
            <span>一键复制</span>
          </>
        )}
      </button>
    );
  }

  /* ==================== Option B: matte-rail (Asymmetric Master-Detail Split) ==================== */
  if (uiPreset === "matte-rail") {
    return (
      <div className="aph-split">
        <div className="aph-split-main aph-scroll">
          <div className="flex flex-col gap-4">
            <section
              aria-labelledby="mihomo-title"
              className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border-subtle)] pb-4"
            >
              <div className="flex min-w-0 items-center gap-3">
                <span
                  className={
                    running
                      ? "grid size-10 shrink-0 place-items-center rounded-[var(--radius-md)] border border-[var(--status-success-border)] bg-[var(--status-success-bg)] text-[var(--status-success)]"
                      : "grid size-10 shrink-0 place-items-center rounded-[var(--radius-md)] border border-line bg-surface text-muted"
                  }
                  aria-hidden
                >
                  <Activity size={19} strokeWidth={1.9} />
                </span>
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <h1
                      id="mihomo-title"
                      className="text-[var(--text-xl)] font-semibold tracking-tight text-ink"
                    >
                      mihomo
                    </h1>
                    <span className={statusBadgeClass} role="status">
                      {renderStatusIcon(12)}
                      <span>{statusLabel}</span>
                    </span>
                    {running && status?.pid && (
                      <span className="aph-badge aph-badge-neutral aph-tabular font-mono">
                        PID{"\u00A0"}
                        {status.pid}
                      </span>
                    )}
                  </div>
                  <p className="mt-0.5 text-xs text-muted">本地回环代理内核 · 按需注入托管应用</p>
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  className={secondaryBtn}
                  disabled={!running || !!pending}
                  onClick={onRunSelfTest}
                >
                  <Stethoscope size={15} aria-hidden />
                  <span>{pending === "testing" ? "正在自检…" : "链路自检"}</span>
                </button>
                <button
                  type="button"
                  className={running ? dangerBtn : primaryBtn}
                  disabled={!status || !!pending || status.starting || stopping}
                  onClick={onToggleCore}
                >
                  {starting || stopping ? (
                    <Loader2
                      size={14}
                      className="animate-spin motion-reduce:animate-none"
                      aria-hidden
                    />
                  ) : running ? (
                    <Square size={12} strokeWidth={2.2} aria-hidden />
                  ) : (
                    <Play size={14} strokeWidth={2} aria-hidden />
                  )}
                  <span>{starting || stopping ? statusLabel : running ? "停止内核" : "启动内核"}</span>
                </button>
              </div>
            </section>

            {renderUpdateBanner(true)}
            {renderStatusAlerts(true, "text-sm")}

            <section className="aph-card p-4" aria-labelledby="routing-summary-title">
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="min-w-0">
                  <div className="flex items-center gap-2 text-xs font-medium text-muted">
                    <Route size={14} className="text-accent" aria-hidden />
                    <h2 id="routing-summary-title" className="text-xs font-medium text-muted">
                      分流策略
                    </h2>
                  </div>
                  <p className="mt-1.5 text-base font-semibold tracking-tight text-ink">
                    {routingMode === "global" ? "全局代理" : "绕过中国大陆"}
                  </p>
                  <p className="mt-0.5 text-xs text-muted">
                    自定义直连{"\u00A0"}
                    <span className="aph-tabular font-mono text-ink">
                      {formatCount(directRuleCount, "条")}
                    </span>
                    {" · "}内网网段（WSL2、Tailscale、.local/.lan）默认直连保护
                  </p>
                </div>
                <button
                  type="button"
                  className={`${secondaryBtn} h-7 min-h-0 px-2.5 text-xs`}
                  onClick={() => onNavigate("settings", "proxy")}
                >
                  <Settings2 size={13} aria-hidden />
                  <span>代理与分流</span>
                </button>
              </div>
            </section>

            <section aria-labelledby="quick-ops-title">
              <h2 id="quick-ops-title" className="mb-2 text-xs font-medium text-muted">
                快捷操作
              </h2>
              <div className="aph-card divide-y divide-[var(--border-subtle)] overflow-hidden">
                <button
                  type="button"
                  className="flex w-full cursor-pointer items-center justify-between gap-3 px-4 py-3 text-left transition-colors hover:bg-[var(--surface-row-hover)] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--border-focus)]"
                  onClick={() => onNavigate("nodes")}
                >
                  <span className="flex min-w-0 items-center gap-3">
                    <Globe size={16} className="shrink-0 text-accent" aria-hidden />
                    <span className="min-w-0">
                      <span className="block text-sm font-medium text-ink">切换出口节点</span>
                      <span className="block truncate text-xs text-muted">
                        {activeNode
                          ? `当前：${activeNode}`
                          : running
                            ? "等待同步节点…"
                            : "启动内核后自动同步"}
                      </span>
                    </span>
                  </span>
                  <ChevronRight size={15} className="shrink-0 text-muted" aria-hidden />
                </button>

                <button
                  type="button"
                  className="flex w-full cursor-pointer items-center justify-between gap-3 px-4 py-3 text-left transition-colors hover:bg-[var(--surface-row-hover)] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--border-focus)]"
                  onClick={() => onNavigate("agents")}
                >
                  <span className="flex min-w-0 items-center gap-3">
                    <AppWindow size={16} className="shrink-0 text-accent" aria-hidden />
                    <span className="min-w-0">
                      <span className="block text-sm font-medium text-ink">管理托管应用</span>
                      <span className="aph-tabular block text-xs text-muted">
                        {formatCount(runningAgentsCount, "个")}应用正在运行 · 支持 UWP 与浏览器独立配置
                      </span>
                    </span>
                  </span>
                  <ChevronRight size={15} className="shrink-0 text-muted" aria-hidden />
                </button>

                <button
                  type="button"
                  className="flex w-full cursor-pointer items-center justify-between gap-3 px-4 py-3 text-left transition-colors hover:bg-[var(--surface-row-hover)] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--border-focus)]"
                  onClick={() => onNavigate("logs")}
                >
                  <span className="flex min-w-0 items-center gap-3">
                    <Activity size={16} className="shrink-0 text-accent" aria-hidden />
                    <span className="min-w-0">
                      <span className="block text-sm font-medium text-ink">查看实时监控</span>
                      <span className="aph-tabular block font-mono text-xs text-muted">
                        ↑ {upRate} · ↓ {downRate}
                      </span>
                    </span>
                  </span>
                  <ChevronRight size={15} className="shrink-0 text-muted" aria-hidden />
                </button>
              </div>
            </section>
          </div>
        </div>

        <aside aria-labelledby="inspector-title" className="aph-inspector aph-scroll">
          <div className="border-b border-[var(--border-subtle)] px-4 py-2.5">
            <h2 id="inspector-title" className="text-xs font-semibold tracking-wide text-muted">
              端点与运行态
            </h2>
          </div>

          <dl className="divide-y divide-[var(--border-subtle)] px-4 text-xs">
            <div className="flex flex-col gap-1.5 py-2.5">
              <dt className="text-muted">混合代理端口</dt>
              <dd className="flex items-center justify-between gap-2">
                <span className="aph-tabular font-mono text-sm font-semibold text-ink">
                  127.0.0.1:{status?.mixedPort ?? "—"}
                </span>
                {renderCopyPortButton(false)}
              </dd>
            </div>

            <div className="flex items-center justify-between gap-2 py-2.5">
              <dt className="shrink-0 text-muted">内核状态</dt>
              <dd className="min-w-0">
                <span className={statusBadgeClass}>
                  {renderStatusIcon(11)}
                  <span>{statusLabel}</span>
                </span>
              </dd>
            </div>

            <div className="flex items-center justify-between gap-2 py-2.5">
              <dt className="shrink-0 text-muted">当前节点</dt>
              <dd className="min-w-0 text-right">
                <button
                  type="button"
                  className="max-w-full cursor-pointer truncate font-medium text-accent hover:underline focus-visible:outline-2 focus-visible:outline-[var(--border-focus)]"
                  title={activeNode ?? "前往节点页"}
                  onClick={() => onNavigate("nodes")}
                >
                  {activeNode || (running ? "等待同步…" : "内核未启动")}
                </button>
              </dd>
            </div>

            <div className="flex items-center justify-between gap-2 py-2.5">
              <dt className="shrink-0 text-muted">控制器端口</dt>
              <dd className="aph-tabular min-w-0 truncate font-mono text-ink">
                {running && status?.controllerPort
                  ? `127.0.0.1:${status.controllerPort}`
                  : "自动避让\u00A09090"}
              </dd>
            </div>

            <div className="flex items-center justify-between gap-2 py-2.5">
              <dt className="shrink-0 text-muted">上传速率</dt>
              <dd className="aph-tabular font-mono text-ink">{upRate}</dd>
            </div>

            <div className="flex items-center justify-between gap-2 py-2.5">
              <dt className="shrink-0 text-muted">下载速率</dt>
              <dd className="aph-tabular font-mono text-ink">{downRate}</dd>
            </div>

            <div className="flex items-center justify-between gap-2 py-2.5">
              <dt className="shrink-0 text-muted">运行中应用</dt>
              <dd className="aph-tabular font-mono text-ink">
                {formatCount(runningAgentsCount, "个")}
              </dd>
            </div>

            <div className="flex items-center justify-between gap-2 py-2.5">
              <dt className="shrink-0 text-muted">网络隔离</dt>
              <dd className="inline-flex items-center gap-1 font-medium text-[var(--status-success)]">
                <ShieldCheck size={12} aria-hidden />
                <span>回环安全 · TUN{"\u00A0"}关</span>
              </dd>
            </div>
          </dl>

          <p className="border-t border-[var(--border-subtle)] px-4 py-3 text-[11px] leading-relaxed text-muted">
            仅监听回环地址 · Windows 系统代理保持原样 · 内核异常退出自动守护重拉。
          </p>
        </aside>
      </div>
    );
  }

  /* ==================== Option A: matte-topbar (2-Column Operational Workbench) ==================== */
  if (uiPreset === "matte-topbar") {
    return (
      <div className="space-y-3">
        <header className="flex flex-wrap items-baseline justify-between gap-2">
          <h1 className="text-[var(--text-xl)] font-semibold tracking-tight text-ink">运行概览</h1>
          <p className="text-xs text-muted">本地回环代理控制台 · 仅接管已配置托管应用</p>
        </header>

        {renderUpdateBanner(true)}
        {renderStatusAlerts(true, "text-sm")}

        <div className="grid grid-cols-1 gap-3 md:grid-cols-[1.15fr_1fr]">
          <section className="aph-card flex flex-col overflow-hidden" aria-labelledby="workbench-title">
            <div className="flex items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-4 py-2.5">
              <h2 id="workbench-title" className="text-sm font-semibold text-ink">
                代理与路由工作台
              </h2>
              <span className={statusBadgeClass} role="status">
                {renderStatusIcon(12)}
                <span>{statusLabel}</span>
              </span>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border-subtle)] px-4 py-3">
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="font-mono text-base font-semibold text-ink">mihomo</span>
                  {running && status?.pid ? (
                    <span className="aph-badge aph-badge-neutral aph-tabular font-mono">
                      PID{"\u00A0"}
                      {status.pid}
                    </span>
                  ) : (
                    <span className="text-xs text-muted">
                      {running ? "核心服务已就绪" : "点击右侧启动本地代理内核"}
                    </span>
                  )}
                </div>
                <p className="mt-0.5 text-xs text-muted">
                  异常退出自动守护重拉 · 不改动 Windows 系统代理
                </p>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  className={`${secondaryBtn} h-7 min-h-0 px-2.5 text-xs`}
                  disabled={!running || !!pending}
                  onClick={onRunSelfTest}
                >
                  <Stethoscope size={13} aria-hidden />
                  <span>{pending === "testing" ? "正在自检…" : "链路自检"}</span>
                </button>
                <button
                  type="button"
                  className={`${running ? dangerBtn : primaryBtn} h-7 min-h-0 px-2.5 text-xs`}
                  disabled={!status || !!pending || status.starting || stopping}
                  onClick={onToggleCore}
                >
                  {starting || stopping ? (
                    <Loader2
                      size={13}
                      className="animate-spin motion-reduce:animate-none"
                      aria-hidden
                    />
                  ) : running ? (
                    <CircleStop size={13} aria-hidden />
                  ) : (
                    <Play size={13} aria-hidden />
                  )}
                  <span>{starting || stopping ? statusLabel : running ? "停止内核" : "启动内核"}</span>
                </button>
              </div>
            </div>

            <dl className="m-0 flex-1 divide-y divide-[var(--border-subtle)]">
              <div className="flex items-center justify-between gap-3 px-4 py-2.5 text-sm">
                <dt className="shrink-0 text-xs text-muted">混合代理入口</dt>
                <dd className="m-0 flex min-w-0 items-center gap-2">
                  <span className="aph-tabular font-mono text-sm font-medium text-ink">
                    {mixedAddress || "127.0.0.1:—"}
                  </span>
                  {renderCopyPortButton(false)}
                </dd>
              </div>

              <div className="flex items-center justify-between gap-3 px-4 py-2.5 text-sm">
                <dt className="shrink-0 text-xs text-muted">分流模式</dt>
                <dd className="m-0 flex items-center gap-2">
                  <span className="font-medium text-ink">
                    {routingMode === "global" ? "全局代理" : "绕过中国大陆"}
                  </span>
                  <button
                    type="button"
                    className={`${ghostBtn} h-6 px-2 text-xs text-accent`}
                    onClick={() => onNavigate("settings", "proxy")}
                  >
                    去调整
                    <ArrowUpRight size={12} aria-hidden />
                  </button>
                </dd>
              </div>

              <div className="flex items-center justify-between gap-3 px-4 py-2.5 text-sm">
                <dt className="shrink-0 text-xs text-muted">自定义直连规则</dt>
                <dd className="aph-tabular m-0 font-mono text-xs text-ink">
                  {formatCount(directRuleCount, "条")}（含内网保护）
                </dd>
              </div>

              <div className="flex items-center justify-between gap-3 px-4 py-2.5 text-sm">
                <dt className="shrink-0 text-xs text-muted">控制器端口</dt>
                <dd className="aph-tabular m-0 font-mono text-xs text-ink">
                  {running && status?.controllerPort
                    ? `127.0.0.1:${status.controllerPort}`
                    : "自动避让\u00A09090"}
                </dd>
              </div>
            </dl>

            <div className="flex items-center gap-2 border-t border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-4 py-2 text-xs text-muted">
              <ShieldCheck size={13} className="shrink-0 text-[var(--status-success)]" aria-hidden />
              <span>仅监听回环地址 · TUN{"\u00A0"}已关闭 · Windows 系统代理保持原样</span>
            </div>
          </section>

          <section
            className="aph-card flex flex-col overflow-hidden"
            aria-labelledby="quick-lookup-title"
          >
            <div className="flex items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-4 py-2.5">
              <h2 id="quick-lookup-title" className="text-sm font-semibold text-ink">
                出口节点与托管应用速查
              </h2>
            </div>

            <div className="flex flex-1 flex-col divide-y divide-[var(--border-subtle)]">
              <div className="flex flex-col gap-2 px-4 py-3.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-1.5 text-xs font-medium text-muted">
                    <Globe size={13} className="text-accent" aria-hidden />
                    当前出口节点
                  </span>
                  <button
                    type="button"
                    className={`${ghostBtn} h-6 px-2 text-xs text-accent`}
                    onClick={() => onNavigate("nodes")}
                  >
                    管理节点
                    <ArrowUpRight size={12} aria-hidden />
                  </button>
                </div>
                <p
                  className="truncate rounded-[var(--radius-sm)] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-3 py-2 font-mono text-sm font-semibold text-ink"
                  title={activeNode ?? undefined}
                >
                  {activeNode || (running ? "等待同步…" : "内核未启动")}
                </p>
                {geminiAutoNode !== undefined && (
                  <p className="text-xs text-muted">
                    Gemini 优选出口：
                    <span className="font-mono text-ink">
                      {geminiAutoNode || (running ? "探测中…" : "—")}
                    </span>
                  </p>
                )}
              </div>

              <div className="flex items-center justify-between gap-3 px-4 py-3.5">
                <div className="min-w-0">
                  <span className="inline-flex items-center gap-1.5 text-xs font-medium text-muted">
                    <AppWindow size={13} className="text-accent" aria-hidden />
                    托管应用
                  </span>
                  <p className="aph-tabular mt-1 text-base font-semibold text-ink">
                    {formatCount(runningAgentsCount, "个")}运行中
                  </p>
                </div>
                <button
                  type="button"
                  className={`${secondaryBtn} h-7 min-h-0 shrink-0 px-2.5 text-xs`}
                  onClick={() => onNavigate("agents")}
                >
                  打开应用页
                  <ArrowUpRight size={12} aria-hidden />
                </button>
              </div>

              <div className="mt-auto flex flex-col gap-2 px-4 py-3.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-1.5 text-xs font-medium text-muted">
                    <Activity size={13} className="text-accent" aria-hidden />
                    实时速率
                  </span>
                  <button
                    type="button"
                    className={`${ghostBtn} h-6 px-2 text-xs text-accent`}
                    onClick={() => onNavigate("logs")}
                  >
                    实时监控
                    <ArrowUpRight size={12} aria-hidden />
                  </button>
                </div>
                <div className="grid grid-cols-2 gap-2">
                  <div className="aph-card-inset flex items-center justify-between px-3 py-2">
                    <span className="inline-flex items-center gap-1 text-xs text-muted">
                      <ArrowUp size={12} className="text-accent" aria-hidden />
                      上传
                    </span>
                    <span className="aph-tabular font-mono text-xs font-semibold text-ink">
                      {upRate}
                    </span>
                  </div>
                  <div className="aph-card-inset flex items-center justify-between px-3 py-2">
                    <span className="inline-flex items-center gap-1 text-xs text-muted">
                      <ArrowDown size={12} className="text-[var(--status-success)]" aria-hidden />
                      下载
                    </span>
                    <span className="aph-tabular font-mono text-xs font-semibold text-ink">
                      {downRate}
                    </span>
                  </div>
                </div>
              </div>
            </div>
          </section>
        </div>
      </div>
    );
  }

  /* ==================== Option C: matte-dock (Unified Compact Triage Stack) ==================== */
  if (uiPreset === "matte-dock") {
    return (
      <div className="flex flex-col gap-3">
        <header className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="text-[var(--text-lg)] font-semibold tracking-tight text-ink">
              运行概览
            </h1>
            <span className={statusBadgeClass} role="status">
              {renderStatusIcon(11)}
              <span>{statusLabel}</span>
            </span>
            {running && status?.pid && (
              <span className="aph-badge aph-badge-neutral aph-tabular font-mono">
                PID{"\u00A0"}
                {status.pid}
              </span>
            )}
          </div>
          <span className="flex items-center gap-1.5 text-xs text-muted">
            <ShieldCheck size={14} className="shrink-0 text-accent" aria-hidden />
            仅监听回环地址 · TUN{"\u00A0"}已关闭
          </span>
        </header>

        {/* Band 1: Hairline-divided 2x2 / 1x4 Ledger */}
        <section aria-label="代理端点与分流账本" className="aph-card overflow-hidden">
          <div className="grid grid-cols-2 md:grid-cols-4">
            <div className="flex min-w-0 flex-col justify-between gap-1.5 border-r border-b border-[var(--border-subtle)] p-3 md:border-b-0">
              <div className="flex items-center justify-between gap-1.5">
                <span className="flex items-center gap-1.5 text-xs font-medium text-muted">
                  <Radio size={13} className="shrink-0 text-accent" aria-hidden />
                  <span className="truncate">混合代理端口</span>
                </span>
                {renderCopyPortButton(true)}
              </div>
              <p className="aph-tabular truncate font-mono text-sm font-semibold text-ink">
                127.0.0.1:{status?.mixedPort ?? "—"}
              </p>
              <p className="text-[11px] text-muted">HTTP / SOCKS5 本地入口</p>
            </div>

            <div className="flex min-w-0 flex-col justify-between gap-1.5 border-b border-[var(--border-subtle)] p-3 md:border-r md:border-b-0">
              <div className="flex items-center justify-between gap-1.5">
                <span className="flex items-center gap-1.5 text-xs font-medium text-muted">
                  <Route size={13} className="shrink-0 text-accent" aria-hidden />
                  <span className="truncate">分流模式</span>
                </span>
                <button
                  type="button"
                  className={`${ghostBtn} h-5 min-h-0 px-1.5 text-[11px] text-accent`}
                  onClick={() => onNavigate("settings", "proxy")}
                >
                  去设置
                  <ArrowUpRight size={11} aria-hidden />
                </button>
              </div>
              <p className="truncate text-sm font-semibold text-ink">
                {routingMode === "global" ? "全局代理" : "绕过中国大陆"}
              </p>
              <p className="aph-tabular text-[11px] text-muted">
                自定义直连 {formatCount(directRuleCount, "条")}
              </p>
            </div>

            <button
              type="button"
              className="flex min-w-0 cursor-pointer flex-col justify-between gap-1.5 border-r border-[var(--border-subtle)] p-3 text-left transition-colors hover:bg-[var(--surface-row-hover)] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--border-focus)]"
              onClick={() => onNavigate("nodes")}
            >
              <div className="flex w-full items-center justify-between gap-1.5">
                <span className="flex items-center gap-1.5 text-xs font-medium text-muted">
                  <Globe size={13} className="shrink-0 text-accent" aria-hidden />
                  <span className="truncate">当前出口节点</span>
                </span>
                <ArrowUpRight size={12} className="shrink-0 text-muted" aria-hidden />
              </div>
              <p
                className="truncate text-sm font-semibold text-ink"
                title={activeNode ?? undefined}
              >
                {activeNode || (running ? "等待同步…" : "内核未启动")}
              </p>
              <p className="text-[11px] text-muted">
                {running ? "点击切换节点或测速" : "启动内核后自动同步"}
              </p>
            </button>

            <div className="flex min-w-0 flex-col justify-between gap-1.5 p-3">
              <span className="flex items-center gap-1.5 text-xs font-medium text-muted">
                <ShieldCheck size={13} className="shrink-0 text-accent" aria-hidden />
                <span className="truncate">控制器与隔离</span>
              </span>
              <p className="aph-tabular truncate font-mono text-sm font-semibold text-ink">
                {running && status?.controllerPort
                  ? `${status.controllerPort} · 回环安全`
                  : "自动避让\u00A09090"}
              </p>
              <p className="text-[11px] text-muted">系统代理保持原样</p>
            </div>
          </div>
        </section>

        {/* Band 2: Triage Status Rows + Inline Self-Test */}
        <section aria-label="诊断与状态通知" className="flex flex-col gap-2">
          {renderUpdateBanner(true)}
          {renderStatusAlerts(false, "text-xs leading-relaxed")}

          {selfTest ? (
            <div
              className={`${selfTestOk ? "aph-banner-success" : "aph-banner-warning"} flex flex-wrap items-center justify-between gap-2 px-3 py-2.5 text-xs`}
              role="status"
            >
              <span className="flex min-w-0 items-start gap-2">
                {selfTestOk ? (
                  <CheckCircle2 size={15} className="mt-0.5 shrink-0" aria-hidden />
                ) : (
                  <AlertTriangle size={15} className="mt-0.5 shrink-0" aria-hidden />
                )}
                <span className="wrap-anywhere leading-relaxed">{selfTest.message}</span>
              </span>
              <button
                type="button"
                className={`${secondaryBtn} h-7 min-h-0 shrink-0 px-2.5 text-xs`}
                disabled={!running || !!pending}
                onClick={onRunSelfTest}
              >
                {pending === "testing" ? (
                  <Loader2
                    size={12}
                    className="animate-spin motion-reduce:animate-none"
                    aria-hidden
                  />
                ) : (
                  <Stethoscope size={12} aria-hidden />
                )}
                <span>{pending === "testing" ? "正在自检…" : "重新自检"}</span>
              </button>
            </div>
          ) : (
            <div className="aph-card flex flex-wrap items-center justify-between gap-2.5 px-3 py-2.5">
              <div className="flex min-w-0 items-center gap-2 text-xs text-muted">
                <Stethoscope size={15} className="shrink-0 text-accent" aria-hidden />
                <span className="truncate">
                  {running
                    ? "诊断代理端口连通性、节点出口与 Gemini 链路延迟。"
                    : "请先通过底部主控坞启动内核，再执行链路自检。"}
                </span>
              </div>
              <button
                type="button"
                className={`${secondaryBtn} h-7 min-h-0 shrink-0 px-2.5 text-xs`}
                disabled={!running || !!pending}
                onClick={onRunSelfTest}
              >
                {pending === "testing" ? (
                  <Loader2
                    size={12}
                    className="animate-spin motion-reduce:animate-none"
                    aria-hidden
                  />
                ) : (
                  <Stethoscope size={12} aria-hidden />
                )}
                <span>{pending === "testing" ? "正在自检…" : "立即执行链路自检"}</span>
              </button>
            </div>
          )}
        </section>

        {/* Band 3: 2-Column Agents Summary & Live Throughput Sparkline */}
        <section aria-label="实时吞吐与托管应用概览" className="aph-card overflow-hidden">
          <div className="grid grid-cols-1 divide-y divide-[var(--border-subtle)] sm:grid-cols-2 sm:divide-x sm:divide-y-0">
            <div className="flex min-w-0 flex-col justify-between gap-3 p-3.5">
              <div className="flex items-center justify-between gap-2">
                <span className="flex items-center gap-1.5 text-xs font-medium text-muted">
                  <AppWindow size={14} className="text-accent" aria-hidden />
                  托管应用运行摘要
                </span>
                <button
                  type="button"
                  className={`${ghostBtn} h-6 min-h-0 px-1.5 text-accent`}
                  onClick={() => onNavigate("agents")}
                >
                  管理应用
                  <ArrowUpRight size={12} aria-hidden />
                </button>
              </div>

              <div className="flex flex-wrap items-baseline justify-between gap-2">
                <p className="aph-tabular text-lg font-semibold tracking-tight text-ink">
                  {formatCount(runningAgentsCount, "个")}运行中
                </p>
                <span
                  className={
                    runningAgentsCount > 0
                      ? "aph-badge aph-badge-success"
                      : "aph-badge aph-badge-neutral"
                  }
                >
                  {runningAgentsCount > 0 ? (
                    <CheckCircle2 size={11} aria-hidden />
                  ) : (
                    <Square size={9} strokeWidth={2.2} aria-hidden />
                  )}
                  <span>{runningAgentsCount > 0 ? "受控代理中" : "暂无托管进程"}</span>
                </span>
              </div>

              <p className="text-xs leading-relaxed text-muted">
                通过「应用」页代理启动的程序及其子进程将自动接入回环端口，不改动系统全局代理。
              </p>
            </div>

            <div className="flex min-w-0 flex-col justify-between gap-2.5 p-3.5">
              <div className="flex items-center justify-between gap-2">
                <span className="flex items-center gap-1.5 text-xs font-medium text-muted">
                  <Activity size={14} className="text-accent" aria-hidden />
                  实时上传 / 下载
                </span>
                <button
                  type="button"
                  className={`${ghostBtn} h-6 min-h-0 px-1.5 text-accent`}
                  onClick={() => onNavigate("logs")}
                >
                  查看监控
                  <ArrowUpRight size={12} aria-hidden />
                </button>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div className="flex items-center gap-1.5">
                  <ArrowUp size={13} className="shrink-0 text-accent" aria-hidden />
                  <div className="min-w-0">
                    <div className="text-[11px] text-muted">上传</div>
                    <div className="aph-tabular truncate font-mono text-sm font-semibold text-ink">
                      {upRate}
                    </div>
                  </div>
                </div>
                <div className="flex items-center gap-1.5">
                  <ArrowDown
                    size={13}
                    className="shrink-0 text-[var(--status-success)]"
                    aria-hidden
                  />
                  <div className="min-w-0">
                    <div className="text-[11px] text-muted">下载</div>
                    <div className="aph-tabular truncate font-mono text-sm font-semibold text-ink">
                      {downRate}
                    </div>
                  </div>
                </div>
              </div>

              <MiniSparkline samples={running ? monitor.samples : []} />
            </div>
          </div>
        </section>
      </div>
    );
  }

  /* ==================== Style B: glass-island (Classic Glass Hero + 2x2 Stat Cards) ==================== */
  return (
    <div className="mx-auto max-w-4xl">
      {hasVisibleUpdate && activeUpdate && (
        <div className="mb-5">{renderUpdateBanner(false)}</div>
      )}

      <div className="mb-4 flex flex-col gap-3 empty:hidden">
        {renderStatusAlerts(false, "text-sm")}
      </div>

      <section className="aph-hero-card p-6" aria-labelledby="mihomo-title">
        <div className="flex flex-wrap items-center justify-between gap-5">
          <div className="flex items-center gap-4">
            <span
              className={
                running
                  ? "aph-brand-mark size-12 shrink-0"
                  : "grid size-12 shrink-0 place-items-center rounded-xl border border-line bg-tint text-accent"
              }
              aria-hidden
            >
              <Activity size={22} />
            </span>
            <div>
              <h1 id="mihomo-title" className="text-xl font-semibold tracking-tight text-ink">
                mihomo
              </h1>
              <div className="mt-1 flex flex-wrap items-center gap-2 text-sm text-muted" role="status">
                <span className={statusBadgeClass}>
                  {renderStatusIcon(12)}
                  <span>{statusLabel}</span>
                </span>
                {running && status?.pid && (
                  <span className="aph-badge aph-badge-neutral aph-tabular font-mono">
                    PID{"\u00A0"}
                    {status.pid}
                  </span>
                )}
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2.5">
            <button
              type="button"
              className={secondaryBtn}
              disabled={!running || !!pending}
              onClick={onRunSelfTest}
            >
              <Stethoscope size={16} aria-hidden />
              <span>{pending === "testing" ? "正在自检…" : "链路自检"}</span>
            </button>
            <button
              type="button"
              className={`${running ? dangerBtn : primaryBtn} min-w-28`}
              disabled={!status || !!pending || status.starting || stopping}
              onClick={onToggleCore}
            >
              {starting || stopping ? (
                <Loader2
                  size={15}
                  className="animate-spin motion-reduce:animate-none"
                  aria-hidden
                />
              ) : running ? (
                <CircleStop size={16} aria-hidden />
              ) : (
                <Play size={16} aria-hidden />
              )}
              <span>{starting || stopping ? statusLabel : running ? "停止内核" : "启动内核"}</span>
            </button>
          </div>
        </div>

        {selfTest && (
          <div
            className={`${selfTestOk ? "aph-banner-success" : "aph-banner-warning"} mt-5 flex items-start gap-2.5 px-3.5 py-2.5 text-sm`}
            role="status"
          >
            {selfTestOk ? (
              <CheckCircle2 size={17} className="mt-0.5 shrink-0" aria-hidden />
            ) : (
              <AlertTriangle size={17} className="mt-0.5 shrink-0" aria-hidden />
            )}
            <span>{selfTest.message}</span>
          </div>
        )}
      </section>

      <div className="mt-5 grid gap-3.5 sm:grid-cols-2">
        <div className="aph-card flex flex-col justify-between gap-2.5 p-4">
          <div className="flex items-center justify-between gap-2">
            <span className="flex items-center gap-2 text-xs font-medium text-muted">
              <Radio size={14} className="text-accent" aria-hidden />
              混合代理端口
            </span>
            {renderCopyPortButton(false)}
          </div>
          <p className="aph-tabular font-mono text-base font-semibold tracking-tight text-ink">
            127.0.0.1:{status?.mixedPort ?? "—"}
          </p>
          <p className="text-xs text-tertiary">HTTP / SOCKS5 本地回环入口</p>
        </div>

        <button
          type="button"
          className="aph-card-interactive flex w-full cursor-pointer flex-col justify-between gap-2.5 p-4 text-left focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
          onClick={() => onNavigate("settings", "proxy")}
        >
          <div className="flex w-full items-center justify-between gap-2">
            <span className="flex items-center gap-2 text-xs font-medium text-muted">
              <Route size={14} className="text-accent" aria-hidden />
              分流模式
            </span>
            <ArrowUpRight size={14} className="shrink-0 text-tertiary" aria-hidden />
          </div>
          <p className="text-base font-semibold tracking-tight text-ink">
            {routingMode === "global" ? "全局代理" : "绕过中国大陆"}
          </p>
          <p className="aph-tabular text-xs text-tertiary">
            自定义直连 {formatCount(directRuleCount, "条")} + 内网保护
          </p>
        </button>

        <button
          type="button"
          className="aph-card-interactive flex w-full cursor-pointer flex-col justify-between gap-2.5 p-4 text-left focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
          onClick={() => onNavigate("nodes")}
        >
          <div className="flex w-full items-center justify-between gap-2">
            <span className="flex items-center gap-2 text-xs font-medium text-muted">
              <Globe size={14} className="text-accent" aria-hidden />
              当前出口节点
            </span>
            <ArrowUpRight size={14} className="shrink-0 text-tertiary" aria-hidden />
          </div>
          <p
            className="truncate text-base font-semibold tracking-tight text-ink"
            title={activeNode ?? undefined}
          >
            {activeNode || (running ? "等待同步…" : "内核未启动")}
          </p>
          <p className="text-xs text-tertiary">
            {running ? "点击切换节点或执行延迟测速" : "启动内核后自动同步当前出口"}
          </p>
        </button>

        <div className="aph-card-interactive flex flex-col justify-between gap-2.5 p-4">
          <button
            type="button"
            className="flex w-full cursor-pointer flex-col gap-2 rounded-md text-left focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
            onClick={() => onNavigate("agents")}
          >
            <div className="flex w-full items-center justify-between gap-2">
              <span className="flex items-center gap-2 text-xs font-medium text-muted">
                <AppWindow size={14} className="text-accent" aria-hidden />
                托管应用与速率
              </span>
              <ArrowUpRight size={14} className="shrink-0 text-tertiary" aria-hidden />
            </div>
            <p className="aph-tabular text-base font-semibold tracking-tight text-ink">
              {formatCount(runningAgentsCount, "个")}运行中
            </p>
          </button>

          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line-subtle pt-2">
            <span className="aph-tabular flex items-center gap-3 font-mono text-xs text-muted">
              <span>↑ {upRate}</span>
              <span>↓ {downRate}</span>
            </span>
            <button
              type="button"
              className={`${ghostBtn} text-xs`}
              onClick={() => onNavigate("logs")}
            >
              实时监控
              <ArrowUpRight size={13} aria-hidden />
            </button>
          </div>
        </div>
      </div>

      <footer className="aph-card-inset mt-5 flex flex-wrap items-center justify-between gap-x-4 gap-y-1.5 px-4 py-3 text-xs text-tertiary">
        <span className="flex items-center gap-2">
          <ShieldCheck size={15} className="shrink-0 text-muted" aria-hidden />
          仅监听回环地址 · TUN{"\u00A0"}已关闭 · Windows 系统代理保持原样 · 内核异常退出自动守护重拉
        </span>
        <span className="aph-tabular font-mono text-muted">
          控制器{" "}
          {running && status?.controllerPort
            ? `127.0.0.1:${status.controllerPort}`
            : "自动避让\u00A09090"}
        </span>
      </footer>
    </div>
  );
}

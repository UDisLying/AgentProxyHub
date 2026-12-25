import {
  Activity,
  AlertTriangle,
  AppWindow,
  ArrowUpRight,
  Check,
  CheckCircle2,
  CircleStop,
  Copy,
  Download,
  ExternalLink,
  Globe,
  Play,
  Radio,
  RefreshCw,
  Route,
  ShieldCheck,
  Sparkles,
  Stethoscope,
} from "lucide-react";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { getMonitorSnapshot, subscribeMonitorStore } from "../api/monitorStore";
import type { CoreStatus, ProxySelfTestResult, RoutingMode } from "../api/tauri";
import type { UpdateMetadata, UpdatePhase, UpdateState } from "../api/updater";
import {
  dangerBtn,
  formatBytes,
  formatRate,
  ghostBtn,
  primaryBtn,
  secondaryBtn,
  type NavView,
  type SettingsSection,
} from "../components/ui";

export interface OverviewViewProps {
  status?: CoreStatus;
  pending?: "start" | "stop" | "testing" | "savingSettings";
  error: string;
  portWarning: string;
  selfTest: ProxySelfTestResult | null;
  routingMode: RoutingMode;
  directRuleCount: number;
  activeNode: string | null;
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

export default function OverviewView({
  status,
  pending,
  error,
  portWarning,
  selfTest,
  routingMode,
  directRuleCount,
  activeNode,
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
  const stopping = pending === "stop";

  const statusLabel = starting
    ? "正在启动"
    : stopping
      ? "正在停止"
      : running
        ? "运行中"
        : status
          ? "已停止"
          : "待连接";

  const dotClass =
    starting || stopping
      ? "aph-dot-starting"
      : running
        ? "aph-dot-running"
        : "aph-dot-stopped";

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

  return (
    <div className="mx-auto max-w-4xl">
      {hasVisibleUpdate && activeUpdate && (
        <section aria-label="应用更新提示" className="aph-banner-accent mb-5 p-4">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-2">
                <Sparkles size={16} className="shrink-0 text-accent" aria-hidden />
                <span className="text-sm font-semibold text-ink">
                  发现新版本 v{activeUpdate.version}
                </span>
                <span className="aph-badge aph-badge-neutral font-mono">
                  当前 v{activeUpdate.currentVersion}
                </span>
                <span className="aph-badge aph-badge-neutral">
                  {activeUpdate.networkRoute === "localProxy" ? "经本地代理检测" : "直连检测"}
                </span>
              </div>
              {activeUpdate.notes.trim() && (
                <details className="mt-2.5 text-xs text-muted">
                  <summary className="cursor-pointer select-none font-medium text-accent hover:underline">
                    查看更新内容
                  </summary>
                  <pre className="aph-card-inset aph-scroll mt-2 max-h-40 overflow-y-auto whitespace-pre-wrap p-3 font-sans text-xs leading-relaxed text-muted">
                    {activeUpdate.notes.trim()}
                  </pre>
                </details>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-2">
              {updatePhase === "available" && updateState?.updaterSupported && (
                <>
                  <button type="button" className={primaryBtn} onClick={onDownloadUpdate}>
                    <Download size={15} aria-hidden />
                    下载更新
                  </button>
                  <button
                    type="button"
                    className={secondaryBtn}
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
                    className={primaryBtn}
                    onClick={() => onOpenRelease(activeUpdate.releaseUrl)}
                  >
                    <ExternalLink size={15} aria-hidden />
                    前往 Release 下载
                  </button>
                  <button
                    type="button"
                    className={secondaryBtn}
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
                    className={secondaryBtn}
                    onClick={() => onToggleInstallOnExit(!updateState?.installOnExit)}
                  >
                    {updateState?.installOnExit ? "已设为退出时安装" : "退出时自动安装"}
                  </button>
                  <button type="button" className={primaryBtn} onClick={onInstallUpdate}>
                    <RefreshCw size={15} aria-hidden />
                    立即重启并更新
                  </button>
                </>
              )}
              {updatePhase === "installing" && (
                <span className="text-sm font-medium text-accent" role="status">
                  正在停止内核并拉起安装程序…
                </span>
              )}
            </div>
          </div>

          {updatePhase === "downloading" && (
            <div className="mt-3 grid gap-1.5">
              <div className="flex items-center justify-between text-xs text-muted" role="status">
                <span>正在下载并准备验签…</span>
                <span className="font-mono tabular-nums">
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
      )}

      {status?.watchdogError && (
        <div
          className="aph-banner-warning mb-4 flex items-start gap-2.5 px-4 py-3 text-sm"
          role="alert"
        >
          <AlertTriangle size={17} className="mt-0.5 shrink-0" aria-hidden />
          <span>{status.watchdogError}</span>
        </div>
      )}

      {portWarning && (
        <div
          className="aph-banner-warning mb-4 flex items-start gap-2.5 px-4 py-3 text-sm"
          role="status"
        >
          <AlertTriangle size={17} className="mt-0.5 shrink-0" aria-hidden />
          <span>{portWarning}</span>
        </div>
      )}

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
                <span className={`aph-dot ${dotClass}`} aria-hidden />
                <span>{statusLabel}</span>
                {running && status?.pid && (
                  <span className="aph-badge aph-badge-neutral font-mono">PID {status.pid}</span>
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
              {pending === "testing" ? "正在自检…" : "链路自检"}
            </button>
            <button
              type="button"
              className={`${running ? dangerBtn : primaryBtn} min-w-28`}
              disabled={!status || !!pending || status.starting}
              onClick={onToggleCore}
            >
              {running ? <CircleStop size={16} aria-hidden /> : <Play size={16} aria-hidden />}
              {starting || stopping ? statusLabel : running ? "停止内核" : "启动内核"}
            </button>
          </div>
        </div>

        {error && (
          <div
            className="aph-banner-danger mt-5 flex items-start gap-2.5 px-3.5 py-2.5 text-sm"
            role="alert"
          >
            <AlertTriangle size={16} className="mt-0.5 shrink-0" aria-hidden />
            <span>{error}</span>
          </div>
        )}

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
            <button
              type="button"
              className={`${ghostBtn} text-xs`}
              disabled={!mixedAddress}
              onClick={() => void handleCopyPort()}
              aria-label="复制混合代理地址"
            >
              {copied ? (
                <>
                  <Check size={13} className="text-accent" aria-hidden />
                  已复制
                </>
              ) : (
                <>
                  <Copy size={13} aria-hidden />
                  一键复制
                </>
              )}
            </button>
          </div>
          <p className="font-mono text-base font-semibold tracking-tight text-ink tabular-nums">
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
          <p className="text-xs text-tertiary">自定义直连 {directRuleCount} 条 + 内网保护</p>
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
            <p className="text-base font-semibold tracking-tight text-ink tabular-nums">
              {runningAgentsCount} 个运行中
            </p>
          </button>

          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line-subtle pt-2">
            <span className="flex items-center gap-3 font-mono text-xs text-muted tabular-nums">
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
          仅监听回环地址 · TUN 已关闭 · Windows 系统代理保持原样 · 内核异常退出自动守护重拉
        </span>
        <span className="font-mono text-muted tabular-nums">
          控制器 {running && status?.controllerPort ? `127.0.0.1:${status.controllerPort}` : "自动避让 9090"}
        </span>
      </footer>
    </div>
  );
}

import { getCurrentWindow } from "@tauri-apps/api/window";
import { AlertTriangle, X } from "lucide-react";
import { useCallback, useEffect, useId, useRef, useState, type FormEvent } from "react";
import { getRunningAgents, onAgentsChanged } from "./api/agents";
import { listNodes } from "./api/mihomo";
import { stopMonitorSession, syncMonitor } from "./api/monitorStore";
import {
  confirmAppExit,
  coreStart,
  coreStatus,
  coreStop,
  getRunningAgentSummaries,
  getSettings,
  onCoreChanged,
  onExitRequestedWithAgents,
  saveSettings,
  testProxyChain,
  type CoreStatus,
  type ProxySelfTestResult,
  type RoutingMode,
  type RunningAgentSummary,
  type ShutdownMode,
} from "./api/tauri";
import {
  checkForUpdates,
  downloadUpdate,
  getUpdateState,
  installDownloadedUpdate,
  onTrayOpenUpdate,
  onUpdateStateChanged,
  openReleasePage,
  setInstallOnExit,
  skipUpdateVersion,
  type UpdateState,
} from "./api/updater";
import {
  applyAppearanceToDocument,
  isTauriRuntime,
  loadAppearance,
  resolveTheme,
  saveAppearance,
  subscribeSystemTheme,
  type AppearanceConfig,
} from "./appearance";
import BottomDock from "./components/BottomDock";
import IconRail from "./components/IconRail";
import Sidebar from "./components/Sidebar";
import StatusBar from "./components/StatusBar";
import TabStrip from "./components/TabStrip";
import TitleBar from "./components/TitleBar";
import TopControlDeck from "./components/TopControlDeck";
import {
  dangerBtn,
  primaryBtn,
  secondaryBtn,
  type NavView,
  type SettingsSection,
} from "./components/ui";
import AgentsView from "./views/AgentsView";
import LogsView from "./views/LogsView";
import NodesView from "./views/NodesView";
import OverviewView from "./views/OverviewView";
import SettingsView from "./views/SettingsView";

const NARROW_QUERY = "(max-width: 759px)";

function syncTauriWindowTheme(resolved: "dark" | "light") {
  if (!isTauriRuntime()) return;
  void getCurrentWindow()
    .setTheme(resolved)
    .catch(() => {});
}

export default function App() {
  const [appearance, setAppearance] = useState<AppearanceConfig>(() => loadAppearance());
  const [resolvedTheme, setResolvedTheme] = useState<"dark" | "light">(() =>
    resolveTheme(loadAppearance().theme),
  );

  const [isNarrow, setIsNarrow] = useState<boolean>(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return false;
    return window.matchMedia(NARROW_QUERY).matches;
  });
  const [sidebarOpen, setSidebarOpen] = useState(false);

  const [status, setStatus] = useState<CoreStatus>();
  const [view, setView] = useState<NavView>("overview");
  const [settingsSection, setSettingsSection] = useState<SettingsSection>("appearance");
  const [pending, setPending] = useState<"start" | "stop" | "testing" | "savingSettings">();
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [portWarning, setPortWarning] = useState("");
  const [selfTest, setSelfTest] = useState<ProxySelfTestResult | null>(null);

  const [mixedPortInput, setMixedPortInput] = useState("10818");
  const [routingMode, setRoutingMode] = useState<RoutingMode>("global");
  const [directRulesText, setDirectRulesText] = useState("");
  const [directRuleCount, setDirectRuleCount] = useState(0);
  const [autoStartOnBoot, setAutoStartOnBoot] = useState(false);
  const [autoStartCore, setAutoStartCore] = useState(false);
  const [autoCheckUpdates, setAutoCheckUpdates] = useState(true);
  const [activeNode, setActiveNode] = useState<string | null>(null);
  const [geminiAutoNode, setGeminiAutoNode] = useState<string | null>(null);
  const [runningAgentsCount, setRunningAgentsCount] = useState(0);

  const [updateState, setUpdateState] = useState<UpdateState | null>(null);
  const [updateError, setUpdateError] = useState("");
  const [installAgents, setInstallAgents] = useState<RunningAgentSummary[]>([]);
  const [installingMode, setInstallingMode] = useState<ShutdownMode | null>(null);
  const installDialogRef = useRef<HTMLDialogElement>(null);
  const installDialogTitleId = useId();

  const [exitAgents, setExitAgents] = useState<RunningAgentSummary[]>([]);
  const [exitingMode, setExitingMode] = useState<ShutdownMode | null>(null);
  const exitDialogRef = useRef<HTMLDialogElement>(null);
  const exitDialogTitleId = useId();
  const mainScrollRef = useRef<HTMLDivElement>(null);
  const operation = useRef(0);

  const inTauri = isTauriRuntime();

  // Apply appearance tokens and sync native window theme whenever config changes.
  useEffect(() => {
    const resolved = applyAppearanceToDocument(appearance);
    setResolvedTheme(resolved);
    saveAppearance(appearance);
    syncTauriWindowTheme(resolved);
  }, [appearance]);

  // Listen for OS light/dark changes when theme mode is "system".
  useEffect(() => {
    return subscribeSystemTheme((isDark) => {
      if (appearance.theme === "system") {
        const resolved = applyAppearanceToDocument(appearance, isDark);
        setResolvedTheme(resolved);
        syncTauriWindowTheme(resolved);
      }
    });
  }, [appearance]);

  // Responsive narrow-window breakpoint for sidebar drawer.
  useEffect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return;
    const mq = window.matchMedia(NARROW_QUERY);
    const onChange = (event: MediaQueryListEvent) => {
      setIsNarrow(event.matches);
      if (!event.matches) setSidebarOpen(false);
    };
    setIsNarrow(mq.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  // Close drawer on Escape key.
  useEffect(() => {
    if (!sidebarOpen) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setSidebarOpen(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [sidebarOpen]);

  // Close glass-island sidebar drawer when switching to another preset.
  useEffect(() => {
    if (appearance.uiPreset !== "glass-island") {
      setSidebarOpen(false);
    }
  }, [appearance.uiPreset]);

  // Scroll main content back to top when switching views.
  useEffect(() => {
    mainScrollRef.current?.scrollTo({ top: 0 });
  }, [view]);

  const navigate = useCallback((nextView: NavView, section?: SettingsSection) => {
    setView(nextView);
    if (nextView === "settings" && section) {
      setSettingsSection(section);
    }
    setSidebarOpen(false);
  }, []);

  const handleToggleTheme = useCallback(() => {
    setAppearance((prev) => {
      const current = resolveTheme(prev.theme);
      return { ...prev, theme: current === "dark" ? "light" : "dark" };
    });
  }, []);

  // Core status, settings, updater, and agent summary subscriptions.
  useEffect(() => {
    if (!inTauri) return;

    let cancelled = false;
    let unlistenCore: (() => void) | undefined;
    let unlistenExit: (() => void) | undefined;
    let unlistenUpdate: (() => void) | undefined;
    let unlistenTrayUpdate: (() => void) | undefined;
    let unlistenAgents: (() => void) | undefined;

    async function refresh() {
      const revision = operation.current;
      try {
        const next = await coreStatus();
        if (!cancelled && revision === operation.current) setStatus(next);
      } catch (cause) {
        if (!cancelled && revision === operation.current) setError(String(cause));
      }
    }

    async function refreshAgentsCount() {
      try {
        const list = await getRunningAgents();
        if (!cancelled) setRunningAgentsCount(list.length);
      } catch {
        // Non-fatal in background poll.
      }
    }

    async function init() {
      try {
        const cfg = await getSettings();
        if (!cancelled) {
          setMixedPortInput(String(cfg.mixedPort));
          setRoutingMode(cfg.routingMode);
          setDirectRulesText(cfg.directRules.join("\n"));
          setDirectRuleCount(cfg.directRules.length);
          setAutoStartOnBoot(cfg.autoStartOnBoot);
          setAutoStartCore(cfg.autoStartCore);
          setAutoCheckUpdates(cfg.autoCheckUpdates);
          if (cfg.selectedNode) setActiveNode(cfg.selectedNode);
        }
      } catch (cause) {
        if (!cancelled) setError(String(cause));
      }

      try {
        const initialUpdate = await getUpdateState();
        if (!cancelled) setUpdateState(initialUpdate);
      } catch {
        // Non-fatal: updater status can be retried manually.
      }

      void refreshAgentsCount();

      const stopCore = await onCoreChanged((next) => {
        if (!cancelled) setStatus(next);
      });
      if (cancelled) {
        stopCore();
        return;
      }
      unlistenCore = stopCore;

      const stopAgents = await onAgentsChanged(() => {
        void refreshAgentsCount();
      });
      if (cancelled) {
        stopAgents();
        return;
      }
      unlistenAgents = stopAgents;

      const stopExit = await onExitRequestedWithAgents((agents) => {
        if (cancelled) return;
        setExitingMode(null);
        setExitAgents(agents);
        const dialog = exitDialogRef.current;
        if (dialog && !dialog.open) {
          dialog.showModal();
        }
      });
      if (cancelled) {
        stopExit();
        return;
      }
      unlistenExit = stopExit;

      const stopUpdate = await onUpdateStateChanged((next) => {
        if (cancelled) return;
        setUpdateState(next);
        if (next.error) {
          setUpdateError(next.error);
        } else if (next.phase !== "error") {
          setUpdateError("");
        }
      });
      if (cancelled) {
        stopUpdate();
        return;
      }
      unlistenUpdate = stopUpdate;

      const stopTrayUpdate = await onTrayOpenUpdate(() => {
        if (cancelled) return;
        setView("settings");
        setSettingsSection("update");
        setSidebarOpen(false);
        void checkForUpdates(true)
          .then((next) => {
            if (!cancelled) {
              setUpdateState(next);
              setUpdateError("");
            }
          })
          .catch((cause) => {
            if (!cancelled) setUpdateError(String(cause));
          });
      });
      if (cancelled) {
        stopTrayUpdate();
        return;
      }
      unlistenTrayUpdate = stopTrayUpdate;
    }

    void refresh();
    void init();
    const timer = window.setInterval(refresh, 2000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
      unlistenCore?.();
      unlistenExit?.();
      unlistenUpdate?.();
      unlistenTrayUpdate?.();
      unlistenAgents?.();
    };
  }, [inTauri]);

  const running = status?.running === true;
  const corePid = status?.pid ?? null;

  useEffect(() => {
    if (!inTauri) return;
    syncMonitor(running, corePid);
  }, [inTauri, running, corePid]);

  useEffect(() => () => stopMonitorSession(), []);

  // Sync active node from mihomo whenever core starts or PID changes.
  useEffect(() => {
    if (!inTauri || !running || corePid === null) return;
    let cancelled = false;
    void listNodes()
      .then((res) => {
        if (!cancelled) {
          if (res.selected) {
            setActiveNode(res.selected);
          }
          if (res.geminiAutoNode !== undefined) {
            setGeminiAutoNode(res.geminiAutoNode);
          }
        }
      })
      .catch(() => {
        // Non-fatal; NodesView surfaces explicit errors if opened.
      });
    return () => {
      cancelled = true;
    };
  }, [inTauri, running, corePid]);

  async function toggleCore() {
    const stopping = status?.running === true;
    operation.current++;
    setPending(stopping ? "stop" : "start");
    setError("");
    setNotice("");
    setSelfTest(null);
    try {
      if (stopping) {
        const activeAgents = await getRunningAgents().catch(() => []);
        await coreStop();
        setStatus(await coreStatus());
        if (activeAgents.length > 0) {
          setPortWarning(
            `内核已停止；当前仍有 ${activeAgents.length} 个托管应用在运行，重新启动内核后它们将自动恢复代理联网。`,
          );
        }
      } else {
        setPortWarning("");
        setStatus(await coreStart());
      }
    } catch (cause) {
      setError(String(cause));
    } finally {
      operation.current++;
      setPending(undefined);
    }
  }

  async function runSelfTest() {
    setPending("testing");
    setError("");
    setSelfTest(null);
    try {
      setSelfTest(await testProxyChain());
    } catch (cause) {
      setError(String(cause));
    } finally {
      setPending(undefined);
    }
  }

  async function submitSettings(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const parsedPort = Number.parseInt(mixedPortInput.trim(), 10);
    if (!Number.isInteger(parsedPort) || parsedPort < 1024 || parsedPort > 65535) {
      setError("混合代理端口必须是 1024 到 65535 之间的整数。");
      return;
    }

    operation.current++;
    setPending("savingSettings");
    setError("");
    setNotice("");
    setPortWarning("");
    setSelfTest(null);
    try {
      const directRules = directRulesText
        .split(/\r?\n/)
        .map((line) => line.trim())
        .filter((line) => line.length > 0 && !line.startsWith("#"));
      const result = await saveSettings({
        mixedPort: parsedPort,
        routingMode,
        directRules,
        autoStartOnBoot,
        autoStartCore,
        autoCheckUpdates,
      });
      setStatus(result.coreStatus);
      setMixedPortInput(String(result.settings.mixedPort));
      setRoutingMode(result.settings.routingMode);
      setDirectRulesText(result.settings.directRules.join("\n"));
      setDirectRuleCount(result.settings.directRules.length);
      setAutoStartOnBoot(result.settings.autoStartOnBoot);
      setAutoStartCore(result.settings.autoStartCore);
      setAutoCheckUpdates(result.settings.autoCheckUpdates);
      setNotice(
        result.coreStatus.running
          ? "代理与分流设置已保存并实时生效。"
          : "代理与分流设置已保存，将在启动内核时生效。",
      );
      if (result.portChangedWithRunningAgents > 0) {
        setPortWarning(
          `混合端口已切换为 ${result.settings.mixedPort}；当前有 ${result.portChangedWithRunningAgents} 个已运行的托管应用仍指向旧端口，请在「应用」页重新代理启动以切换到新端口。`,
        );
      }
    } catch (cause) {
      setError(String(cause));
    } finally {
      operation.current++;
      setPending(undefined);
    }
  }

  function handleExitChoice(mode: ShutdownMode) {
    setExitingMode(mode);
    void confirmAppExit(mode);
  }

  async function handleCheckUpdates() {
    setUpdateError("");
    try {
      const next = await checkForUpdates(true);
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
      const refreshed = await getUpdateState().catch(() => null);
      if (refreshed) setUpdateState(refreshed);
    }
  }

  async function handleDownloadUpdate() {
    setUpdateError("");
    try {
      const next = await downloadUpdate((progress) => {
        setUpdateState((prev) =>
          prev
            ? {
                ...prev,
                phase: progress.finished ? "readyToInstall" : "downloading",
                downloadedBytes: progress.downloadedBytes,
                totalBytes: progress.totalBytes,
              }
            : prev,
        );
      });
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
      const refreshed = await getUpdateState().catch(() => null);
      if (refreshed) setUpdateState(refreshed);
    }
  }

  async function handleInstallUpdateClick() {
    setUpdateError("");
    try {
      const agents = await getRunningAgentSummaries();
      if (agents.length > 0) {
        setInstallingMode(null);
        setInstallAgents(agents);
        const dialog = installDialogRef.current;
        if (dialog && !dialog.open) {
          dialog.showModal();
        }
        return;
      }
      await executeInstall("proxyOnly");
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  async function executeInstall(mode: ShutdownMode) {
    setInstallingMode(mode);
    setUpdateError("");
    try {
      await installDownloadedUpdate(mode);
    } catch (cause) {
      setInstallingMode(null);
      installDialogRef.current?.close();
      setUpdateError(String(cause));
      const refreshed = await getUpdateState().catch(() => null);
      if (refreshed) setUpdateState(refreshed);
    }
  }

  async function handleSkipVersion(version: string) {
    setUpdateError("");
    try {
      const next = await skipUpdateVersion(version);
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  async function handleToggleInstallOnExit(enabled: boolean) {
    setUpdateError("");
    try {
      const next = await setInstallOnExit(enabled);
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  async function handleOpenRelease(url: string) {
    try {
      await openReleasePage(url);
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  const updatePhase = updateState?.phase ?? "idle";
  const activeUpdate = updateState?.update ?? null;
  const isUpdateSkipped = Boolean(
    activeUpdate && updateState?.skippedVersion === activeUpdate.version,
  );
  const hasVisibleUpdate = Boolean(
    activeUpdate &&
      !isUpdateSkipped &&
      (updatePhase === "available" ||
        updatePhase === "downloading" ||
        updatePhase === "readyToInstall" ||
        updatePhase === "installing"),
  );

  const uiPreset = appearance.uiPreset;
  const isSplitView = uiPreset === "matte-rail" && (view === "overview" || view === "nodes");

  const activeViewContent =
    view === "overview" ? (
      <OverviewView
        uiPreset={uiPreset}
        status={status}
        pending={pending}
        error={error}
        portWarning={portWarning}
        selfTest={selfTest}
        routingMode={routingMode}
        directRuleCount={directRuleCount}
        activeNode={activeNode}
        geminiAutoNode={geminiAutoNode}
        runningAgentsCount={runningAgentsCount}
        hasVisibleUpdate={hasVisibleUpdate}
        activeUpdate={activeUpdate}
        updatePhase={updatePhase}
        updateState={updateState}
        onToggleCore={() => void toggleCore()}
        onRunSelfTest={() => void runSelfTest()}
        onNavigate={navigate}
        onDownloadUpdate={() => void handleDownloadUpdate()}
        onSkipUpdate={(version) => void handleSkipVersion(version)}
        onOpenRelease={(url) => void handleOpenRelease(url)}
        onToggleInstallOnExit={(enabled) => void handleToggleInstallOnExit(enabled)}
        onInstallUpdate={() => void handleInstallUpdateClick()}
      />
    ) : view === "nodes" ? (
      <NodesView
        key={corePid ?? "offline"}
        uiPreset={uiPreset}
        corePid={corePid}
        onSelectedNodeChange={(node) => setActiveNode(node)}
      />
    ) : view === "agents" ? (
      <AgentsView
        uiPreset={uiPreset}
        coreRunning={running}
        onRunningCountChange={(count) => setRunningAgentsCount(count)}
      />
    ) : view === "logs" ? (
      <LogsView key={corePid ?? "offline"} coreRunning={running} />
    ) : (
      <SettingsView
        section={settingsSection}
        onSectionChange={setSettingsSection}
        appearance={appearance}
        resolvedTheme={resolvedTheme}
        onAppearanceChange={setAppearance}
        mixedPortInput={mixedPortInput}
        routingMode={routingMode}
        directRulesText={directRulesText}
        autoStartOnBoot={autoStartOnBoot}
        autoStartCore={autoStartCore}
        autoCheckUpdates={autoCheckUpdates}
        pending={pending}
        error={error}
        notice={notice}
        onMixedPortChange={setMixedPortInput}
        onRoutingModeChange={setRoutingMode}
        onDirectRulesChange={setDirectRulesText}
        onAutoStartOnBootChange={setAutoStartOnBoot}
        onAutoStartCoreChange={setAutoStartCore}
        onAutoCheckUpdatesChange={setAutoCheckUpdates}
        onSubmitSettings={(e) => void submitSettings(e)}
        updateState={updateState}
        updateError={updateError}
        onCheckUpdates={() => void handleCheckUpdates()}
        onDownloadUpdate={() => void handleDownloadUpdate()}
        onInstallUpdate={() => void handleInstallUpdateClick()}
        onToggleInstallOnExit={(enabled) => void handleToggleInstallOnExit(enabled)}
        onSkipVersion={(version) => void handleSkipVersion(version)}
        onOpenRelease={(url) => void handleOpenRelease(url)}
      />
    );

  const mainContent = isSplitView ? (
    activeViewContent
  ) : (
    <div ref={mainScrollRef} className="aph-main-scroll aph-scroll">
      <div className="mx-auto max-w-5xl">{activeViewContent}</div>
    </div>
  );

  return (
    <div className="aph-viewport">
      {uiPreset === "glass-island" && <div className="aph-ambient" aria-hidden="true" />}

      <TitleBar
        uiPreset={uiPreset}
        view={view}
        onSelectView={(next) => navigate(next)}
        runningAgentsCount={runningAgentsCount}
        hasVisibleUpdate={hasVisibleUpdate}
        currentVersion={updateState?.currentVersion}
        activeUpdateVersion={activeUpdate?.version}
        resolvedTheme={resolvedTheme}
        isNarrow={isNarrow}
        sidebarOpen={sidebarOpen}
        onToggleSidebar={() => setSidebarOpen((open) => !open)}
        onJumpToUpdate={() => navigate("settings", "update")}
        onToggleTheme={handleToggleTheme}
      />

      {uiPreset === "matte-rail" && (
        <>
          <div className="aph-shell-body">
            <IconRail
              view={view}
              onSelectView={(next) => navigate(next)}
              runningAgentsCount={runningAgentsCount}
              hasVisibleUpdate={hasVisibleUpdate}
              status={status}
              pending={pending}
              onToggleCore={() => void toggleCore()}
            />
            <main className="aph-main">{mainContent}</main>
          </div>
          <StatusBar
            uiPreset={uiPreset}
            status={status}
            activeNode={activeNode}
            routingMode={routingMode}
            runningAgentsCount={runningAgentsCount}
            currentVersion={updateState?.currentVersion}
          />
        </>
      )}

      {uiPreset === "matte-topbar" && (
        <>
          <TopControlDeck
            view={view}
            onSelectView={(next) => navigate(next)}
            runningAgentsCount={runningAgentsCount}
            hasVisibleUpdate={hasVisibleUpdate}
            status={status}
            activeNode={activeNode}
            pending={pending}
            onToggleCore={() => void toggleCore()}
            onRunSelfTest={() => void runSelfTest()}
          />
          <main className="aph-main">{mainContent}</main>
          <StatusBar
            uiPreset={uiPreset}
            status={status}
            activeNode={activeNode}
            routingMode={routingMode}
            runningAgentsCount={runningAgentsCount}
            currentVersion={updateState?.currentVersion}
          />
        </>
      )}

      {uiPreset === "matte-dock" && (
        <>
          <main className="aph-main">{mainContent}</main>
          <TabStrip
            view={view}
            onSelectView={(next) => navigate(next)}
            runningAgentsCount={runningAgentsCount}
            hasVisibleUpdate={hasVisibleUpdate}
          />
          <BottomDock
            status={status}
            activeNode={activeNode}
            runningAgentsCount={runningAgentsCount}
            pending={pending}
            onToggleCore={() => void toggleCore()}
            onRunSelfTest={() => void runSelfTest()}
            onNavigate={navigate}
          />
        </>
      )}

      {uiPreset === "glass-island" && (
        <>
          <div className="aph-shell-body">
            {!isNarrow && (
              <Sidebar
                view={view}
                onSelectView={(next) => navigate(next)}
                runningAgentsCount={runningAgentsCount}
                hasVisibleUpdate={hasVisibleUpdate}
                status={status}
                pending={pending}
                onToggleCore={() => void toggleCore()}
              />
            )}

            {isNarrow && sidebarOpen && (
              <>
                <button
                  type="button"
                  aria-label="关闭导航菜单"
                  className="aph-drawer-backdrop border-0 p-0"
                  onClick={() => setSidebarOpen(false)}
                />
                <Sidebar
                  view={view}
                  onSelectView={(next) => navigate(next)}
                  runningAgentsCount={runningAgentsCount}
                  hasVisibleUpdate={hasVisibleUpdate}
                  status={status}
                  pending={pending}
                  onToggleCore={() => void toggleCore()}
                  className="aph-sidebar-drawer"
                />
              </>
            )}

            <main className="aph-island aph-main-island">{mainContent}</main>
          </div>

          <StatusBar
            uiPreset="glass-island"
            status={status}
            activeNode={activeNode}
            routingMode={routingMode}
            runningAgentsCount={runningAgentsCount}
            currentVersion={updateState?.currentVersion}
          />
        </>
      )}

      {/* Exit confirmation modal */}
      <dialog
        ref={exitDialogRef}
        aria-labelledby={exitDialogTitleId}
        className="aph-dialog"
        onClose={(e) => {
          e.currentTarget.returnValue = "";
          if (!exitingMode) {
            setExitAgents([]);
          }
        }}
      >
        <div className="flex items-start gap-3 border-b border-[var(--border-subtle)] px-5 py-4">
          <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-[var(--status-warning-bg)] text-[var(--status-warning)]">
            <AlertTriangle size={18} aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <h2 id={exitDialogTitleId} className="text-base font-semibold text-ink">
              检测到托管应用仍在运行
            </h2>
            <p className="mt-0.5 text-xs text-muted">
              当前有 {exitAgents.length} 个由 AgentProxyHub 启动的应用正在运行
            </p>
          </div>
          <form method="dialog">
            <button
              type="submit"
              value="cancel"
              disabled={!!exitingMode}
              aria-label="关闭"
              className="aph-btn-ghost size-7 p-0!"
            >
              <X size={16} aria-hidden />
            </button>
          </form>
        </div>

        <div className="aph-scroll max-h-[55vh] overflow-y-auto px-5 py-4">
          {exitAgents.length > 0 && (
            <ul className="aph-card-inset divide-y divide-[var(--border-subtle)] px-3.5 py-1 text-sm">
              {exitAgents.map((item) => (
                <li key={item.id} className="flex items-center justify-between gap-2 py-2">
                  <span className="font-medium text-ink">{item.name}</span>
                  <span className="font-mono text-xs text-tertiary">PID {item.pid}</span>
                </li>
              ))}
            </ul>
          )}
          <p className="aph-banner-warning mt-3 px-3.5 py-2.5 text-xs leading-relaxed">
            若选择「仅退出代理」，已打开的应用不会被关闭，但其现有代理连接会中断，且后续网络请求可能退回直连或系统代理。建议先保存应用内的工作。
          </p>
        </div>

        <div className="flex flex-wrap justify-end gap-2 border-t border-[var(--border-subtle)] px-5 py-3.5">
          <form method="dialog">
            <button
              type="submit"
              value="cancel"
              autoFocus
              disabled={!!exitingMode}
              className={secondaryBtn}
            >
              取消
            </button>
          </form>
          <button
            type="button"
            disabled={!!exitingMode}
            className={secondaryBtn}
            onClick={() => handleExitChoice("proxyOnly")}
          >
            {exitingMode === "proxyOnly" ? "正在退出代理…" : "仅退出代理（保留应用）"}
          </button>
          <button
            type="button"
            disabled={!!exitingMode}
            className={dangerBtn}
            onClick={() => handleExitChoice("gracefulCloseAll")}
          >
            {exitingMode === "gracefulCloseAll" ? "正在关闭应用…" : "优雅关闭应用并退出"}
          </button>
        </div>
      </dialog>

      {/* Update install confirmation modal */}
      <dialog
        ref={installDialogRef}
        aria-labelledby={installDialogTitleId}
        className="aph-dialog"
        onClose={(e) => {
          e.currentTarget.returnValue = "";
          if (!installingMode) {
            setInstallAgents([]);
          }
        }}
      >
        <div className="flex items-start gap-3 border-b border-[var(--border-subtle)] px-5 py-4">
          <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-[var(--status-warning-bg)] text-[var(--status-warning)]">
            <AlertTriangle size={18} aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <h2 id={installDialogTitleId} className="text-base font-semibold text-ink">
              安装更新前检测到托管应用仍在运行
            </h2>
            <p className="mt-0.5 text-xs text-muted">
              当前有 {installAgents.length} 个由 AgentProxyHub 启动的应用正在运行
            </p>
          </div>
          <form method="dialog">
            <button
              type="submit"
              value="cancel"
              disabled={!!installingMode}
              aria-label="关闭"
              className="aph-btn-ghost size-7 p-0!"
            >
              <X size={16} aria-hidden />
            </button>
          </form>
        </div>

        <div className="aph-scroll max-h-[55vh] overflow-y-auto px-5 py-4">
          {installAgents.length > 0 && (
            <ul className="aph-card-inset divide-y divide-[var(--border-subtle)] px-3.5 py-1 text-sm">
              {installAgents.map((item) => (
                <li key={item.id} className="flex items-center justify-between gap-2 py-2">
                  <span className="font-medium text-ink">{item.name}</span>
                  <span className="font-mono text-xs text-tertiary">PID {item.pid}</span>
                </li>
              ))}
            </ul>
          )}
          <p className="aph-banner-warning mt-3 px-3.5 py-2.5 text-xs leading-relaxed">
            AgentProxyHub 将自动退出并完成无锁升级。选择「保留已启动的 Agent
            并更新」不会关闭已打开的 IDE 或浏览器，仅代理短暂中断数秒并在新版重启后自动恢复；若新版更新了
            ProxyLane 组件，建议选择「关闭已启动的 Agent 并更新」。
          </p>
        </div>

        <div className="flex flex-wrap justify-end gap-2 border-t border-[var(--border-subtle)] px-5 py-3.5">
          <form method="dialog">
            <button
              type="submit"
              value="cancel"
              autoFocus
              disabled={!!installingMode}
              className={secondaryBtn}
            >
              取消
            </button>
          </form>
          <button
            type="button"
            disabled={!!installingMode}
            className={secondaryBtn}
            onClick={() => void executeInstall("gracefulCloseAll")}
          >
            {installingMode === "gracefulCloseAll" ? "正在关闭 Agent…" : "关闭已启动的 Agent 并更新"}
          </button>
          <button
            type="button"
            disabled={!!installingMode}
            className={primaryBtn}
            onClick={() => void executeInstall("proxyOnly")}
          >
            {installingMode === "proxyOnly"
              ? "正在退出并移交更新器…"
              : "保留已启动的 Agent 并更新（推荐）"}
          </button>
        </div>
      </dialog>
    </div>
  );
}

import { useCore } from "../features/core/useCore";
import { listenerScope } from "../shared/ipc";
import { useRunningAgents } from "../features/agents/store";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ShutdownDialogs } from "./lifecycle/ShutdownDialogs";
import { useCallback, useEffect, useId, useRef, useState } from "react";
import {
  confirmAppExit,
  onExitRequestedWithAgents,
  type RunningAgentSummary,
  type ShutdownMode,
} from "./lifecycle/api";
import { onTrayOpenUpdate } from "../features/updates/api";
import { useUpdates } from "../features/updates/useUpdates";
import {
  applyAppearanceToDocument,
  isTauriRuntime,
  loadAppearance,
  resolveTheme,
  saveAppearance,
  subscribeSystemTheme,
  type AppearanceConfig,
} from "./appearance";
import BottomDock from "./shell/BottomDock";
import IconRail from "./shell/IconRail";
import Sidebar from "./shell/Sidebar";
import StatusBar from "./shell/StatusBar";
import TabStrip from "./shell/TabStrip";
import TitleBar from "./shell/TitleBar";
import TopControlDeck from "./shell/TopControlDeck";
import { type NavView, type SettingsSection } from "../shared/ui";
import AgentsView from "../features/agents/ui/AgentsView";
import LogsView from "../features/monitor/ui/LogsView";
import NodesView from "../features/nodes/ui/NodesView";
import OverviewView from "../features/overview/ui/OverviewView";
import SettingsView from "../features/settings/ui/SettingsView";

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

  const [view, setView] = useState<NavView>("overview");
  const [settingsSection, setSettingsSection] = useState<SettingsSection>("appearance");
  const runningAgentsCount = useRunningAgents().length;

  const {
    updateState, updateError, installAgents, setInstallAgents,
    installingMode, installDialogRef, installDialogTitleId, handleCheckUpdates,
    handleDownloadUpdate, handleInstallUpdateClick, executeInstall, handleSkipVersion,
    handleToggleInstallOnExit, handleOpenRelease, updatePhase, activeUpdate,
    hasVisibleUpdate,
  } = useUpdates(isTauriRuntime());

  const [exitAgents, setExitAgents] = useState<RunningAgentSummary[]>([]);
  const [exitingMode, setExitingMode] = useState<ShutdownMode | null>(null);
  const exitDialogRef = useRef<HTMLDialogElement>(null);
  const exitDialogTitleId = useId();
  const mainScrollRef = useRef<HTMLDivElement>(null);

  const inTauri = isTauriRuntime();
  const {
    status, pending, error, setError,
    notice, portWarning, selfTest, activeNode,
    setActiveNode, geminiAutoNode, running, corePid,
    toggleCore, runSelfTest, submitSettings, mixedPortInput,
    setMixedPortInput, routingMode, setRoutingMode, directRulesText,
    setDirectRulesText, directRuleCount, autoStartOnBoot, setAutoStartOnBoot,
    autoStartCore, setAutoStartCore, autoCheckUpdates, setAutoCheckUpdates,
  } = useCore(inTauri);

  const firstAppearance = useRef(appearance);
  // Apply appearance tokens and sync native window theme whenever config changes.
  useEffect(() => {
    const resolved = applyAppearanceToDocument(appearance);
    setResolvedTheme(resolved);
    saveAppearance(appearance, firstAppearance.current !== appearance);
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

  useEffect(() => {
    if (!inTauri) return;
    let cancelled = false;
    const listeners = listenerScope((cause) => setError(String(cause)));
    void listeners.add(onExitRequestedWithAgents((agents) => {
      if (cancelled) return;
      setExitingMode(null);
      setExitAgents(agents);
      const dialog = exitDialogRef.current;
      if (dialog && !dialog.open) dialog.showModal();
    }));
    void listeners.add(onTrayOpenUpdate(() => {
      if (cancelled) return;
      navigate("settings", "update");
      void handleCheckUpdates();
    }));
    return () => {
      cancelled = true;
      listeners.close();
    };
  }, [inTauri, navigate]);

  function handleExitChoice(mode: ShutdownMode) {
    setExitingMode(mode);
    void confirmAppExit(mode);
  }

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

      <ShutdownDialogs
        exitDialogRef={exitDialogRef}
        exitDialogTitleId={exitDialogTitleId}
        exitAgents={exitAgents}
        exitingMode={exitingMode}
        handleExitChoice={handleExitChoice}
        setExitAgents={setExitAgents}
        installDialogRef={installDialogRef}
        installDialogTitleId={installDialogTitleId}
        installAgents={installAgents}
        installingMode={installingMode}
        executeInstall={executeInstall}
        setInstallAgents={setInstallAgents}
      />
    </div>
  );
}

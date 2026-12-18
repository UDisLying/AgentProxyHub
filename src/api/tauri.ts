import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface CoreStatus {
  running: boolean;
  starting: boolean;
  pid: number | null;
  mixedPort: number;
  controllerPort: number;
  watchdogError: string | null;
}

export type RoutingMode = "global" | "bypassCn";

export interface SettingsPublic {
  mixedPort: number;
  hasSubscription: boolean;
  subscriptionHost: string | null;
  selectedNode: string | null;
  routingMode: RoutingMode;
  directRules: string[];
  autoStartOnBoot: boolean;
  autoStartCore: boolean;
  autoCheckUpdates: boolean;
}

export interface SettingsPatch {
  mixedPort: number;
  routingMode: RoutingMode;
  directRules: string[];
  autoStartOnBoot: boolean;
  autoStartCore: boolean;
  autoCheckUpdates: boolean;
}

export interface SettingsSaveResult {
  settings: SettingsPublic;
  coreStatus: CoreStatus;
  portChangedWithRunningAgents: number;
}

export interface ProxySelfTestResult {
  mixedPort: number;
  localPortOk: boolean;
  activeNode: string;
  delayMs: number | null;
  geminiNode?: string | null;
  geminiDelayMs?: number | null;
  message: string;
}

export interface RunningAgentSummary {
  id: string;
  name: string;
  pid: number;
}

export type ShutdownMode = "gracefulCloseAll" | "proxyOnly";

export const coreStatus = () => invoke<CoreStatus>("core_status");
export const coreStart = () => invoke<CoreStatus>("core_start");
export const coreStop = () => invoke<void>("core_stop");
export const testProxyChain = () => invoke<ProxySelfTestResult>("test_proxy_chain");
export const getSettings = () => invoke<SettingsPublic>("get_settings");
export const saveSettings = (patch: SettingsPatch) =>
  invoke<SettingsSaveResult>("save_settings", { patch });
export const confirmAppExit = (mode: ShutdownMode) =>
  invoke<void>("confirm_app_exit", { mode });
export const getRunningAgentSummaries = () =>
  invoke<RunningAgentSummary[]>("get_running_agent_summaries");

export const onCoreChanged = (handler: (status: CoreStatus) => void) =>
  listen<CoreStatus>("core-changed", (event) => handler(event.payload));

export const onExitRequestedWithAgents = (
  handler: (agents: RunningAgentSummary[]) => void,
) =>
  listen<RunningAgentSummary[]>("exit-requested-with-agents", (event) =>
    handler(event.payload),
  );

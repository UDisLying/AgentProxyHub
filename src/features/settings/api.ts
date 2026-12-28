import type { AgentStatus } from "../agents/api";
import type { CoreStatus } from "../core/api";
import { invoke } from "../../shared/ipc";

export type RoutingMode = "global" | "bypassCn";

export interface SettingsPublic {
  revision: number;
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
  expectedRevision: number;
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
  requiresRelaunch: AgentStatus[];
  portChangedWithRunningAgents: number;
}

export const getSettings = () => invoke<SettingsPublic>("get_settings");
export const saveSettings = (patch: SettingsPatch) =>
  invoke<SettingsSaveResult>("save_settings", { patch });

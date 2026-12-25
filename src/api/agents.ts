import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface AgentConfig {
  id: string;
  name: string;
  exePath: string;
  args: string[];
  proxyChildren: boolean;
  isUwp: boolean;
  uwpPackageName: string;
  uwpAumid?: string;
  isolatedProfile?: boolean | null;
}

export interface DetectedAgent extends AgentConfig {
  source: string;
}

export interface InstalledUwpApp {
  displayName: string;
  packageFamilyName: string;
  packageFullName: string;
  aumid: string;
  installLocation: string;
  executablePath: string;
  aliasPath: string | null;
  launchPath: string;
}

export interface AgentStatus {
  id: string;
  pid: number;
  activeConnections: number;
  totalConnections: number;
}

export interface AgentIconRequest {
  key: string;
  exePath: string;
  isUwp: boolean;
  uwpPackageName: string;
  uwpAumid: string;
}

const UNMANAGED_CONFLICT_PREFIX = "[UNMANAGED_CONFLICT]";
const TAKEOVER_TIMEOUT_PREFIX = "[TAKEOVER_TIMEOUT]";

export function parseAgentLaunchError(cause: unknown): {
  kind: "conflict" | "timeout" | "other";
  message: string;
} {
  const text = String(cause);
  if (text.startsWith(UNMANAGED_CONFLICT_PREFIX)) {
    return {
      kind: "conflict",
      message: text.slice(UNMANAGED_CONFLICT_PREFIX.length),
    };
  }
  if (text.startsWith(TAKEOVER_TIMEOUT_PREFIX)) {
    return {
      kind: "timeout",
      message: text.slice(TAKEOVER_TIMEOUT_PREFIX.length),
    };
  }
  return { kind: "other", message: text };
}

export function isBrowserExecutable(exePath: string): boolean {
  const normalized = exePath.trim().replace(/\//g, "\\").toLowerCase();
  const base = normalized.split("\\").pop() ?? "";
  return base === "chrome.exe" || base === "msedge.exe" || base === "brave.exe";
}

export const getAgents = () => invoke<AgentConfig[]>("get_agents");
export const saveAgent = (agent: AgentConfig) => invoke<void>("save_agent", { agent });
export const deleteAgent = (id: string) => invoke<void>("delete_agent", { id });
export const getRunningAgents = () => invoke<AgentStatus[]>("get_running_agents");
export const getAgentIcons = (requests: AgentIconRequest[]) =>
  invoke<Record<string, string>>("get_agent_icons", { requests });
export const pickAgentExe = () => invoke<string | null>("pick_agent_exe");
export const launchAgent = (id: string) => invoke<number>("launch_agent", { id });
export const relaunchAgentTakeover = (id: string, force: boolean) =>
  invoke<number>("relaunch_agent_takeover", { id, force });
export const killAgent = (pid: number) => invoke<void>("kill_agent", { pid });
export const fixUwpLoopback = (packageName: string) =>
  invoke<string>("fix_uwp_loopback", { packageName });
export const detectAgents = () => invoke<DetectedAgent[]>("detect_agents");
export const listUwpApps = () => invoke<InstalledUwpApp[]>("list_uwp_apps");

export async function onAgentsChanged(handler: () => void) {
  const stopListeningToExit = await listen<AgentStatus>("agent-exited", handler);
  try {
    const stopListeningToStart = await listen<AgentStatus>("agent-started", handler);
    return () => {
      stopListeningToExit();
      stopListeningToStart();
    };
  } catch (error) {
    stopListeningToExit();
    throw error;
  }
}

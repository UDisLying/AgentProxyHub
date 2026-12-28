import { invoke, listen } from "../../shared/ipc";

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
  status: "new" | "update" | "configured";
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
  launchPort: number;
  instanceId: number;
  launchMode: "browser" | "packaged" | "proxyLane";
  proxyOverride: boolean;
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

export function parseAgentLaunchError(cause: unknown) {
  if (typeof cause === "object" && cause !== null && "message" in cause) {
    const message = String(cause.message);
    if ("code" in cause && "conflictId" in cause && typeof cause.conflictId === "number") {
      if (cause.code === "unmanagedConflict") return { kind: "conflict" as const, message, conflictId: cause.conflictId };
      if (cause.code === "takeoverTimeout") return { kind: "timeout" as const, message, conflictId: cause.conflictId };
    }
    return { kind: "other" as const, message };
  }
  return { kind: "other" as const, message: String(cause) };
}

export const browserExecutables = () => invoke<string[]>("browser_executables");
export const importAgents = (selected: DetectedAgent[]) => invoke<void>("import_agents", { selected });

export const getAgents = () => invoke<AgentConfig[]>("get_agents");
export const saveAgent = (agent: AgentConfig) => invoke<void>("save_agent", { agent });
export const deleteAgent = (id: string) => invoke<void>("delete_agent", { id });
export const getRunningAgents = () => invoke<AgentStatus[]>("get_running_agents");
export const getAgentIcons = (requests: AgentIconRequest[]) =>
  invoke<Record<string, string>>("get_agent_icons", { requests });
export const pickAgentExe = () => invoke<string | null>("pick_agent_exe");
export const launchAgent = (id: string) => invoke<AgentStatus>("launch_agent", { id });
export const relaunchAgentTakeover = (id: string, conflictId: number, force: boolean) =>
  invoke<AgentStatus>("relaunch_agent_takeover", { id, conflictId, force });
export const killAgent = (pid: number, instanceId: number) => invoke<void>("kill_agent", { pid, instanceId });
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

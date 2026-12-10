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
}

export interface DetectedAgent extends AgentConfig {
  source: string;
}

export interface InstalledUwpApp {
  displayName: string;
  packageFamilyName: string;
  packageFullName: string;
  installLocation: string;
  executablePath: string;
  aliasPath: string | null;
  launchPath: string;
}

export interface AgentStatus {
  id: string;
  pid: number;
}

export const getAgents = () => invoke<AgentConfig[]>("get_agents");
export const saveAgent = (agent: AgentConfig) => invoke<void>("save_agent", { agent });
export const deleteAgent = (id: string) => invoke<void>("delete_agent", { id });
export const getRunningAgents = () => invoke<AgentStatus[]>("get_running_agents");
export const pickAgentExe = () => invoke<string | null>("pick_agent_exe");
export const launchAgent = (id: string) => invoke<number>("launch_agent", { id });
export const killAgent = (pid: number) => invoke<void>("kill_agent", { pid });
export const fixUwpLoopback = (packageName: string) => invoke<string>("fix_uwp_loopback", { packageName });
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

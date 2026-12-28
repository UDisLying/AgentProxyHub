import { invoke, listen } from "../../shared/ipc";

export interface RunningAgentSummary {
  id: string;
  name: string;
  pid: number;
}

export type ShutdownMode = "gracefulCloseAll" | "proxyOnly";

export const confirmAppExit = (mode: ShutdownMode) =>
  invoke<void>("confirm_app_exit", { mode });
export const getRunningAgentSummaries = () =>
  invoke<RunningAgentSummary[]>("get_running_agent_summaries");

export const onExitRequestedWithAgents = (
  handler: (agents: RunningAgentSummary[]) => void,
) =>
  listen<RunningAgentSummary[]>("exit-requested-with-agents", (event) =>
    handler(event.payload),
  );

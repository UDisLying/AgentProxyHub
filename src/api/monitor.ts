import { Channel, invoke } from "@tauri-apps/api/core";

export interface Traffic {
  up: number;
  down: number;
}

export interface Connection {
  id: string;
  metadata: {
    host: string;
    sourceIP: string;
    destinationIP: string;
    sourcePort: string;
    destinationPort: string;
    network: string;
    process: string;
    processPath?: string;
  };
  upload: number;
  download: number;
  start: string;
  chains: string[] | null;
}

export interface KernelLog {
  type: string;
  payload: string;
  time: number;
}

export type Feed = "traffic" | "connections" | "logs";

export type MonitorEvent =
  | { kind: "traffic"; data: Traffic }
  | { kind: "connections"; data: { connections: Connection[] | null } }
  | { kind: "log"; data: KernelLog }
  | { kind: "connectionState"; data: { feed: Feed; online: boolean } };

export async function subscribeMonitor(handle: (event: MonitorEvent) => void) {
  const id = crypto.randomUUID();
  const events = new Channel<MonitorEvent>(handle);
  await invoke("start_monitor", { id, events });
  return () => invoke<void>("stop_monitor", { id });
}

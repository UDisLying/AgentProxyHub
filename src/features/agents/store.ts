import { useSyncExternalStore } from "react";
import { isTauriRuntime } from "../../app/appearance";
import { getRunningAgents, onAgentsChanged, type AgentStatus } from "./api";

let snapshot: AgentStatus[] = [];
const listeners = new Set<() => void>();
let generation = 0;
let request = 0;
let dispose: (() => void) | undefined;

export async function refreshRunning() {
  const id = ++request;
  const current = await getRunningAgents();
  if (id !== request || !listeners.size) return;
  snapshot = current;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (listeners.size === 1 && isTauriRuntime()) {
    const session = ++generation;
    const refresh = () => {
      if (generation === session) void refreshRunning().catch(() => {});
    };
    void onAgentsChanged(refresh).then((stop) => {
      if (session !== generation) return stop();
      dispose = stop;
      refresh();
    }, refresh);
  }
  return () => {
    listeners.delete(listener);
    if (!listeners.size) {
      generation++;
      request++;
      dispose?.();
      dispose = undefined;
      snapshot = [];
    }
  };
}

export function useRunningAgents() {
  return useSyncExternalStore(subscribe, () => snapshot);
}

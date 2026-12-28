import { subscribeMonitor, type Connection, type Feed, type KernelLog, type Traffic } from "./api";

export const MONITOR_WINDOW_MS = 60_000;

export interface TrafficSample extends Traffic {
  time: number;
}

export interface MonitorSnapshot {
  streams: Partial<Record<Feed, boolean>>;
  samples: TrafficSample[];
  connections: Connection[];
  logs: KernelLog[];
  error: string;
}

const EMPTY_SNAPSHOT: MonitorSnapshot = {
  streams: {},
  samples: [],
  connections: [],
  logs: [],
  error: "",
};

let snapshot: MonitorSnapshot = EMPTY_SNAPSHOT;
let activeSession: string | null = null;
let generation = 0;
let stopCurrent: (() => Promise<void>) | null = null;
const listeners = new Set<() => void>();

function emit(next: MonitorSnapshot) {
  snapshot = next;
  for (const listener of listeners) {
    listener();
  }
}

function teardown() {
  generation += 1;
  const stop = stopCurrent;
  stopCurrent = null;
  if (stop) {
    void stop().catch(() => {});
  }
}

function startSubscription() {
  teardown();
  const currentGeneration = generation;
  const subscription = subscribeMonitor((event) => {
    if (currentGeneration !== generation) return;
    switch (event.kind) {
      case "traffic": {
        const time = performance.now();
        const samples = [
          ...snapshot.samples.filter((sample) => sample.time > time - MONITOR_WINDOW_MS),
          { ...event.data, time },
        ];
        emit({ ...snapshot, samples });
        break;
      }
      case "connections":
        emit({ ...snapshot, connections: event.data.connections ?? [] });
        break;
      case "log":
        emit({ ...snapshot, logs: [...snapshot.logs.slice(-99), event.data] });
        break;
      case "connectionState":
        emit({
          ...snapshot,
          connections: event.data.feed === "connections" && !event.data.online ? [] : snapshot.connections,
          streams: { ...snapshot.streams, [event.data.feed]: event.data.online },
        });
        break;
    }
  });

  void subscription.then(
    (stop) => {
      if (currentGeneration !== generation) {
        void stop().catch(() => {});
        return;
      }
      stopCurrent = stop;
    },
    (cause) => {
      if (currentGeneration !== generation) return;
      emit({ ...snapshot, error: String(cause) });
    },
  );
}

export function syncMonitor(coreRunning: boolean, corePid: number | null) {
  const nextSession = coreRunning ? String(corePid ?? "running") : null;
  if (nextSession === activeSession) return;
  activeSession = nextSession;

  if (!nextSession) {
    teardown();
    emit(EMPTY_SNAPSHOT);
    return;
  }

  emit(EMPTY_SNAPSHOT);
  startSubscription();
}

export function retryMonitor() {
  if (!activeSession) return;
  emit({ ...snapshot, error: "", streams: {}, connections: [] });
  startSubscription();
}

export function stopMonitorSession() {
  activeSession = null;
  teardown();
  emit(EMPTY_SNAPSHOT);
}

export function subscribeMonitorStore(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function getMonitorSnapshot() {
  return snapshot;
}

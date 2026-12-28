import { invoke, listen } from "../../shared/ipc";

export interface CoreStatus {
  running: boolean;
  desiredRunning: boolean;
  stopping: boolean;
  starting: boolean;
  pid: number | null;
  mixedPort: number;
  controllerPort: number;
  watchdogError: string | null;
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

export const coreStatus = () => invoke<CoreStatus>("core_status");
export const coreStart = () => invoke<CoreStatus>("core_start");
export const coreStop = () => invoke<void>("core_stop");
export const testProxyChain = () => invoke<ProxySelfTestResult>("test_proxy_chain");
export const onCoreChanged = (handler: (status: CoreStatus) => void) =>
  listen<CoreStatus>("core-changed", (event) => handler(event.payload));

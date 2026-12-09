import { invoke } from "@tauri-apps/api/core";

export interface CoreStatus {
  running: boolean;
  pid: number | null;
  mixedPort: number;
  controllerPort: number;
}

export const coreStatus = () => invoke<CoreStatus>("core_status");
export const coreStart = () => invoke<CoreStatus>("core_start");
export const coreStop = () => invoke<void>("core_stop");

import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ShutdownMode } from "./tauri";

export type UpdateNetworkRoute = "localProxy" | "direct";

export type UpdatePhase =
  | "idle"
  | "checking"
  | "upToDate"
  | "available"
  | "downloading"
  | "readyToInstall"
  | "installing"
  | "error";

export interface UpdateMetadata {
  version: string;
  currentVersion: string;
  pubDate: string | null;
  notes: string;
  networkRoute: UpdateNetworkRoute;
  releaseUrl: string;
}

export interface UpdateState {
  phase: UpdatePhase;
  currentVersion: string;
  updaterSupported: boolean;
  pubkeyConfigured: boolean;
  lastCheckedAt: number | null;
  update: UpdateMetadata | null;
  downloadedBytes: number;
  totalBytes: number | null;
  installOnExit: boolean;
  error: string | null;
  skippedVersion: string | null;
  releasesUrl: string;
}

export interface UpdateProgressEvent {
  downloadedBytes: number;
  totalBytes: number | null;
  finished: boolean;
}

export const getUpdateState = () => invoke<UpdateState>("get_update_state");

export const checkForUpdates = (manual: boolean) =>
  invoke<UpdateState>("check_for_updates", { manual });

export async function downloadUpdate(onProgress: (event: UpdateProgressEvent) => void) {
  const events = new Channel<UpdateProgressEvent>(onProgress);
  return invoke<UpdateState>("download_update", { events });
}

export const installDownloadedUpdate = (mode: ShutdownMode) =>
  invoke<void>("install_downloaded_update", { mode });

export const setInstallOnExit = (enabled: boolean) =>
  invoke<UpdateState>("set_install_on_exit", { enabled });

export const skipUpdateVersion = (version: string) =>
  invoke<UpdateState>("skip_update_version", { version });

export const openReleasePage = (url: string) =>
  invoke<void>("open_release_page", { url });

export const onUpdateStateChanged = (handler: (state: UpdateState) => void) =>
  listen<UpdateState>("update-state-changed", (event) => handler(event.payload));

export const onTrayOpenUpdate = (handler: () => void) =>
  listen<void>("tray-open-update", () => handler());

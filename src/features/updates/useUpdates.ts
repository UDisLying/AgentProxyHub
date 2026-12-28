import { useEffect, useId, useRef, useState } from "react";
import {
  getRunningAgentSummaries,
  type RunningAgentSummary,
  type ShutdownMode,
} from "../../app/lifecycle/api";
import { listenerScope } from "../../shared/ipc";
import {
  checkForUpdates,
  downloadUpdate,
  getUpdateState,
  installDownloadedUpdate,
  onUpdateStateChanged,
  openReleasePage,
  setInstallOnExit,
  skipUpdateVersion,
  type UpdateState,
} from "./api";

export function useUpdates(inTauri: boolean) {
  const [updateState, setUpdateState] = useState<UpdateState | null>(null);
  const [updateError, setUpdateError] = useState("");
  const [installAgents, setInstallAgents] = useState<RunningAgentSummary[]>([]);
  const [installingMode, setInstallingMode] = useState<ShutdownMode | null>(null);
  const installDialogRef = useRef<HTMLDialogElement>(null);
  const installDialogTitleId = useId();

  useEffect(() => {
    if (!inTauri) return;
    let cancelled = false;
    let received = false;
    const scope = listenerScope((cause) => setUpdateError(String(cause)));
    void scope.add(onUpdateStateChanged((next) => {
      if (cancelled) return;
      received = true;
      setUpdateState(next);
      setUpdateError(next.error ?? "");
    })).then(async () => {
      if (cancelled || received) return;
      const initial = await getUpdateState().catch(() => null);
      if (!cancelled && !received && initial) setUpdateState(initial);
    });
    return () => {
      cancelled = true;
      scope.close();
    };
  }, [inTauri]);

  async function handleCheckUpdates() {
    setUpdateError("");
    try {
      const next = await checkForUpdates(true);
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
      const refreshed = await getUpdateState().catch(() => null);
      if (refreshed) setUpdateState(refreshed);
    }
  }

  async function handleDownloadUpdate() {
    setUpdateError("");
    try {
      const next = await downloadUpdate((progress) => {
        setUpdateState((prev) =>
          prev
            ? {
                ...prev,
                phase: progress.finished ? "readyToInstall" : "downloading",
                downloadedBytes: progress.downloadedBytes,
                totalBytes: progress.totalBytes,
              }
            : prev,
        );
      });
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
      const refreshed = await getUpdateState().catch(() => null);
      if (refreshed) setUpdateState(refreshed);
    }
  }

  async function handleInstallUpdateClick() {
    setUpdateError("");
    try {
      const agents = await getRunningAgentSummaries();
      if (agents.length > 0) {
        setInstallingMode(null);
        setInstallAgents(agents);
        const dialog = installDialogRef.current;
        if (dialog && !dialog.open) {
          dialog.showModal();
        }
        return;
      }
      await executeInstall("proxyOnly");
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  async function executeInstall(mode: ShutdownMode) {
    setInstallingMode(mode);
    setUpdateError("");
    try {
      await installDownloadedUpdate(mode);
    } catch (cause) {
      setInstallingMode(null);
      installDialogRef.current?.close();
      setUpdateError(String(cause));
      const refreshed = await getUpdateState().catch(() => null);
      if (refreshed) setUpdateState(refreshed);
    }
  }

  async function handleSkipVersion(version: string) {
    setUpdateError("");
    try {
      const next = await skipUpdateVersion(version);
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  async function handleToggleInstallOnExit(enabled: boolean) {
    setUpdateError("");
    try {
      const next = await setInstallOnExit(enabled);
      setUpdateState(next);
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  async function handleOpenRelease(url: string) {
    try {
      await openReleasePage(url);
    } catch (cause) {
      setUpdateError(String(cause));
    }
  }

  const updatePhase = updateState?.phase ?? "idle";
  const activeUpdate = updateState?.update ?? null;
  const isUpdateSkipped = Boolean(
    activeUpdate && updateState?.skippedVersion === activeUpdate.version,
  );
  const hasVisibleUpdate = Boolean(
    activeUpdate &&
      !isUpdateSkipped &&
      (updatePhase === "available" ||
        updatePhase === "downloading" ||
        updatePhase === "readyToInstall" ||
        updatePhase === "installing"),
  );

  return {
    updateState, updateError, installAgents, setInstallAgents,
    installingMode, installDialogRef, installDialogTitleId, handleCheckUpdates,
    handleDownloadUpdate, handleInstallUpdateClick, executeInstall, handleSkipVersion,
    handleToggleInstallOnExit, handleOpenRelease, updatePhase, activeUpdate,
    hasVisibleUpdate,
  };
}

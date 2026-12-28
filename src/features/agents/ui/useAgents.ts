import { refreshRunning, useRunningAgents } from "../store";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import {
  detectAgents,
  getAgentIcons,
  getAgents,
  browserExecutables,
  importAgents,
  launchAgent,
  listUwpApps,
  parseAgentLaunchError,
  relaunchAgentTakeover,
  saveAgent,
  type AgentConfig,
  type DetectedAgent,
  type InstalledUwpApp,
} from "../api";
import { iconCacheKey } from "./AgentIcon";
import { isTauriRuntime } from "../../../app/appearance";


interface ConflictPrompt {
  conflictId: number;
  agentId: string;
  agentName: string;
  message: string;
  timedOut: boolean;
}

export function useAgents() {
  const [agents, setAgents] = useState<AgentConfig[]>([]);
  const running = useRunningAgents();
  const [iconUrls, setIconUrls] = useState<Record<string, string>>({});
  const [browsers, setBrowsers] = useState<string[]>([]);
  const isBrowserExecutable = (path: string) =>
    browsers.includes(path.trim().split(/[\\/]/).pop()?.toLowerCase() ?? "");
  useEffect(() => {
    let active = true;
    void browserExecutables().then(names => {
      if (active && Array.isArray(names)) setBrowsers(names.map(name => name.toLowerCase()));
    }).catch(() => {});
    return () => { active = false; };
  }, []);
  const [draft, setDraft] = useState<AgentConfig>();
  const [detected, setDetected] = useState<DetectedAgent[] | null>(null);
  const [selectedDetected, setSelectedDetected] = useState<Record<string, boolean>>({});
  const [uwpApps, setUwpApps] = useState<InstalledUwpApp[] | null>(null);
  const [uwpQuery, setUwpQuery] = useState("");
  const [busy, setBusy] = useState<string>("loading");
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");

  const [conflict, setConflict] = useState<ConflictPrompt | null>(null);
  const [takeoverBusy, setTakeoverBusy] = useState(false);

  const editorDialogRef = useRef<HTMLDialogElement>(null);
  const editorNameInputRef = useRef<HTMLInputElement>(null);
  const detectDialogRef = useRef<HTMLDialogElement>(null);
  const conflictDialogRef = useRef<HTMLDialogElement>(null);
  const conflictCancelBtnRef = useRef<HTMLButtonElement>(null);

  const editorTitleId = useId();
  const detectTitleId = useId();
  const conflictTitleId = useId();
  const requestedIconKeys = useRef<Set<string>>(new Set());

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const pool = [...agents, ...(detected ?? [])];
    if (pool.length === 0) return;
    const pendingRequests = pool
      .filter(
        (item) =>
          Boolean(item.exePath.trim()) || (item.isUwp && Boolean(item.uwpPackageName.trim())),
      )
      .map((item) => ({
        key: iconCacheKey(item),
        exePath: item.exePath,
        isUwp: item.isUwp,
        uwpPackageName: item.uwpPackageName,
        uwpAumid: item.uwpAumid ?? "",
      }))
      .filter((req, index, list) => list.findIndex((other) => other.key === req.key) === index)
      .filter((req) => !requestedIconKeys.current.has(req.key));

    if (pendingRequests.length === 0) return;
    for (const req of pendingRequests) {
      requestedIconKeys.current.add(req.key);
    }
    let cancelled = false;
    void getAgentIcons(pendingRequests)
      .then((resolved) => {
        if (cancelled || Object.keys(resolved).length === 0) return;
        setIconUrls((prev) => ({ ...prev, ...resolved }));
      })
      .catch(() => {
        for (const req of pendingRequests) {
          requestedIconKeys.current.delete(req.key);
        }
      });
    return () => {
      cancelled = true;
      for (const req of pendingRequests) requestedIconKeys.current.delete(req.key);
    };
  }, [agents, detected]);

  useEffect(() => {
    const dialog = editorDialogRef.current;
    if (!dialog) return;
    if (draft) {
      if (!dialog.open) {
        dialog.showModal();
        editorNameInputRef.current?.focus();
      }
    } else if (dialog.open) {
      dialog.close();
    }
  }, [draft]);

  const hasDetected = Boolean(detected && detected.length > 0);
  useEffect(() => {
    const dialog = detectDialogRef.current;
    if (!dialog) return;
    if (hasDetected) {
      if (!dialog.open) {
        dialog.showModal();
      }
    } else if (dialog.open) {
      dialog.close();
    }
  }, [hasDetected]);

  useEffect(() => {
    let active = true;
    if (!isTauriRuntime()) {
      setBusy("");
      return;
    }
    async function load() {
      try {
        const saved = await getAgents();
        if (active) setAgents(saved);
        if (active) await refreshRunning();
      } catch (cause) {
        if (active) setError(String(cause));
      } finally {
        if (active) setBusy("");
      }
    }
    void load();
    const poll = window.setInterval(() => {
      void refreshRunning().catch(() => {});
    }, 2000);
    return () => {
      active = false;
      window.clearInterval(poll);
    };
  }, []);

  async function run(label: string, work: () => Promise<void>) {
    setBusy(label);
    setNotice("");
    setError("");
    try {
      await work();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setBusy("");
    }
  }

  async function handleLaunch(agent: AgentConfig) {
    setBusy("launch-" + agent.id);
    setNotice("");
    setError("");
    try {
      await launchAgent(agent.id);
      await refreshRunning();
    } catch (cause) {
      const parsed = parseAgentLaunchError(cause);
      if (parsed.kind === "conflict") {
        setConflict({
          conflictId: parsed.conflictId,
          agentId: agent.id,
          agentName: agent.name,
          message: parsed.message,
          timedOut: false,
        });
        const dialog = conflictDialogRef.current;
        if (dialog && !dialog.open) {
          dialog.showModal();
          conflictCancelBtnRef.current?.focus();
        }
      } else {
        setError(parsed.message);
      }
    } finally {
      setBusy("");
    }
  }

  async function handleTakeover(force: boolean) {
    if (!conflict) return;
    setTakeoverBusy(true);
    setError("");
    try {
      await relaunchAgentTakeover(conflict.agentId, conflict.conflictId, force);
      conflictDialogRef.current?.close();
      setConflict(null);
      await refreshRunning();
      setNotice(`已关闭旧实例并通过代理由受控通道重启「${conflict.agentName}」。`);
    } catch (cause) {
      const parsed = parseAgentLaunchError(cause);
      if (parsed.kind === "timeout") {
        setConflict((prev) =>
          prev
            ? {
                ...prev,
                message: parsed.message,
                conflictId: parsed.conflictId,
                timedOut: true,
              }
            : null,
        );
      } else {
        conflictDialogRef.current?.close();
        setConflict(null);
        setError(parsed.message);
      }
    } finally {
      setTakeoverBusy(false);
    }
  }

  function add() {
    setNotice("");
    setError("");
    setDetected(null);
    setUwpApps(null);
    setUwpQuery("");
    setDraft({
      id: crypto.randomUUID(),
      name: "",
      exePath: "",
      args: [],
      proxyChildren: true,
      isUwp: false,
      uwpPackageName: "",
      uwpAumid: "",
      isolatedProfile: null,
    });
  }

  function edit(agent: AgentConfig) {
    setNotice("");
    setError("");
    setDetected(null);
    setUwpApps(null);
    setUwpQuery("");
    setDraft({
      ...agent,
      uwpAumid: agent.uwpAumid ?? "",
      isolatedProfile:
        agent.isolatedProfile ?? (isBrowserExecutable(agent.exePath) ? false : null),
    });
  }

  function scan() {
    void run("detecting", async () => {
      const found = await detectAgents();
      setDraft(undefined);
      setUwpApps(null);
      setDetected(found);
      const initial: Record<string, boolean> = {};
      for (const item of found) {
        initial[item.id] = item.status !== "configured";
      }
      setSelectedDetected(initial);
      if (found.length === 0) {
        setNotice("未在本机检测到常见 AI Agent，可手动新建或选择 UWP 应用。");
      }
    });
  }

  function importDetected() {
    if (!detected) return;
    const chosen = detected.filter((item) => selectedDetected[item.id]);
    if (chosen.length === 0) return;
    void run("importing", async () => {
      await importAgents(chosen);
      setAgents(await getAgents());
      detectDialogRef.current?.close();
      setDetected(null);
      setNotice(`已导入/更新 ${chosen.length + "\u00a0个"} Agent 配置。`);
    });
  }

  function openUwpPicker() {
    if (uwpApps) {
      setUwpApps(null);
      return;
    }
    void run("uwp-list", async () => {
      const apps = await listUwpApps();
      setUwpApps(apps);
      setUwpQuery("");
    });
  }

  function selectUwpApp(app: InstalledUwpApp) {
    setDraft(
      (current) =>
        current && {
          ...current,
          name: current.name.trim() ? current.name : app.displayName,
          exePath: app.launchPath,
          isUwp: true,
          uwpPackageName: app.packageFamilyName,
          uwpAumid: app.aumid,
        },
    );
    setUwpApps(null);
  }

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft) return;
    void run("saving", async () => {
      await saveAgent({ ...draft, proxyChildren: true });
      setAgents(await getAgents());
      editorDialogRef.current?.close();
      setDraft(undefined);
      setUwpApps(null);
      setUwpQuery("");
      setNotice("Agent 配置已保存。");
    });
  }

  const selectedCount = detected ? detected.filter((item) => selectedDetected[item.id]).length : 0;
  const filteredUwp = uwpApps?.filter((app) => {
    const q = uwpQuery.trim().toLowerCase();
    if (!q) return true;
    return (
      app.displayName.toLowerCase().includes(q) ||
      app.packageFamilyName.toLowerCase().includes(q)
    );
  });

  const draftIsBrowser = draft ? isBrowserExecutable(draft.exePath) : false;
  const isEditingExisting = draft ? agents.some(({ id }) => id === draft.id) : false;
  return {
    agents, setAgents, running, iconUrls,
    isBrowserExecutable, draft, setDraft, detected,
    setDetected, selectedDetected, setSelectedDetected, setUwpApps,
    uwpQuery, setUwpQuery, busy, notice,
    setNotice, error, conflict, setConflict,
    takeoverBusy, editorDialogRef, editorNameInputRef, detectDialogRef,
    conflictDialogRef, conflictCancelBtnRef, editorTitleId, detectTitleId,
    conflictTitleId, hasDetected, run, handleLaunch,
    handleTakeover, add, edit, scan,
    importDetected, openUwpPicker, selectUwpApp, save,
    selectedCount, filteredUwp, draftIsBrowser, isEditingExisting,
  };
}

export type AgentModel = ReturnType<typeof useAgents>;

import { useSettingsForm } from "../settings/useSettingsForm";
import { listenerScope } from "../../shared/ipc";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { getAgents, getRunningAgents } from "../agents/api";
import { listNodes } from "../nodes/api";
import { stopMonitorSession, syncMonitor } from "../monitor/store";
import {
  coreStart,
  coreStatus,
  coreStop,
  onCoreChanged,
  testProxyChain,
  type CoreStatus,
  type ProxySelfTestResult,
} from "./api";
import { getSettings } from "../settings/api";

export function useCore(inTauri: boolean) {
  const [status, setStatus] = useState<CoreStatus>();
  const [pending, setPending] = useState<"start" | "stop" | "testing" | "savingSettings">();
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [portWarning, setPortWarning] = useState("");
  const [selfTest, setSelfTest] = useState<ProxySelfTestResult | null>(null);

  const [activeNode, setActiveNode] = useState<string | null>(null);
  const [geminiAutoNode, setGeminiAutoNode] = useState<string | null>(null);
  const operation = useRef(0);
  const form = useSettingsForm();

  useEffect(() => {
    if (!inTauri) return;
    let cancelled = false;
    let request = 0;
    const listeners = listenerScope((cause) => setError(String(cause)));
    async function refresh() {
      const revision = operation.current;
      const id = ++request;
      try {
        const next = await coreStatus();
        if (!cancelled && id === request && revision === operation.current) setStatus(next);
      } catch (cause) {
        if (!cancelled && id === request && revision === operation.current) setError(String(cause));
      }
    }
    void listeners.add(onCoreChanged((next) => {
      request++;
      if (!cancelled) setStatus(next);
    })).then(() => { if (!cancelled) void refresh(); });
    async function loadSettings() {
      try {
        const cfg = await getSettings();
        if (!cancelled) {
          form.accept(cfg);
          if (cfg.selectedNode) setActiveNode(cfg.selectedNode);
        }
      } catch (cause) {
        if (!cancelled) setError(String(cause));
      }
    }
    void loadSettings();
    const timer = window.setInterval(refresh, 2000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
      listeners.close();
    };
  }, [inTauri]);

  const running = status?.running === true;
  const corePid = status?.pid ?? null;

  useEffect(() => {
    if (!inTauri) return;
    syncMonitor(running, corePid);
  }, [inTauri, running, corePid]);

  useEffect(() => () => stopMonitorSession(), []);

  // Sync active node from mihomo whenever core starts or PID changes.
  useEffect(() => {
    if (!inTauri || !running || corePid === null) return;
    let cancelled = false;
    void listNodes()
      .then((res) => {
        if (!cancelled) {
          if (res.selected) {
            setActiveNode(res.selected);
          }
          if (res.geminiAutoNode !== undefined) {
            setGeminiAutoNode(res.geminiAutoNode);
          }
        }
      })
      .catch(() => {
        // Non-fatal; NodesView surfaces explicit errors if opened.
      });
    return () => {
      cancelled = true;
    };
  }, [inTauri, running, corePid]);

  async function toggleCore() {
    const stopping = status?.running === true;
    operation.current++;
    setPending(stopping ? "stop" : "start");
    setError("");
    setNotice("");
    setSelfTest(null);
    try {
      if (stopping) {
        const activeAgents = await getRunningAgents().catch(() => []);
        await coreStop();
        setStatus(await coreStatus());
        if (activeAgents.length > 0) {
          setPortWarning(
            `内核已停止；当前仍有 ${activeAgents.length} 个托管应用在运行，重新启动内核后它们将自动恢复代理联网。`,
          );
        }
      } else {
        setPortWarning("");
        setStatus(await coreStart());
      }
    } catch (cause) {
      setError(String(cause));
    } finally {
      operation.current++;
      setPending(undefined);
    }
  }

  async function runSelfTest() {
    setPending("testing");
    setError("");
    setSelfTest(null);
    try {
      setSelfTest(await testProxyChain());
    } catch (cause) {
      setError(String(cause));
    } finally {
      setPending(undefined);
    }
  }

  async function submitSettings(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    operation.current++;
    setPending("savingSettings");
    setError("");
    setNotice("");
    setPortWarning("");
    setSelfTest(null);
    try {
      const result = await form.save();
      setStatus(result.coreStatus);
      setNotice(
        result.coreStatus.running
          ? "代理与分流设置已保存并实时生效。"
          : "代理与分流设置已保存，将在启动内核时生效。",
      );
      if (result.requiresRelaunch?.length) {
        const configs = await getAgents().catch(() => []);
        const names = result.requiresRelaunch.map(({ id, launchPort }) =>
          (configs.find((agent) => agent.id === id)?.name ?? id) + " (" + launchPort + ")"
        );
        setPortWarning("仍使用旧端口的应用有 " + names.join("、") + "。请在「应用」页重新代理启动。");
      }
    } catch (cause) {
      const failure = cause as { code?: string; message?: string; actualPort?: number | null };
      const actual = failure?.actualPort ? " 当前内核端口为 " + failure.actualPort + "。" : "";
      setError((failure?.message ?? String(cause)) + actual);
    } finally {
      operation.current++;
      setPending(undefined);
    }
  }

  return {
    ...form,
    status, pending, error, setError,
    notice, portWarning, selfTest, activeNode,
    setActiveNode, geminiAutoNode, running, corePid,
    toggleCore, runSelfTest, submitSettings,
  };
}

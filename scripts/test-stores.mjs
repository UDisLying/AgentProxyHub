import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import ts from "typescript";

// Exercise the real stores without opening a WebView or starting the proxy.
function loadStore(feature, modules) {
  return loadModule("src/features/" + feature + "/store.ts", modules);
}

function loadModule(file, modules, globals = {}) {
  const { outputText } = ts.transpileModule(readFileSync(file, "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  });
  const exports = {};
  runInNewContext(outputText, {
    exports, performance, ...globals,
    require(name) {
      assert.ok(Object.hasOwn(modules, name), "unexpected dependency " + name);
      return modules[name];
    },
  }, { filename: file });
  return exports;
}

const tick = () => new Promise((done) => setImmediate(done));

test("appearance imports v1 once and never overwrites unreadable storage on mount", () => {
  const old = "agentproxyhub:appearance:v1";
  const entries = new Map([[old, JSON.stringify({ uiPreset: "matte-dock", theme: "dark" })]]);
  const localStorage = {
    getItem: (key) => entries.get(key) ?? null,
    setItem: (key, value) => entries.set(key, value),
  };
  const { APPEARANCE_STORAGE_KEY: key, loadAppearance, saveAppearance } =
    loadModule("src/app/appearance/index.ts", {}, { localStorage });
  saveAppearance(loadAppearance(), false);
  assert.equal(JSON.parse(entries.get(key)).uiPreset, "matte-dock");
  entries.set(old, "{}");
  assert.equal(loadAppearance().uiPreset, "matte-dock");
  entries.set(key, "{invalid");
  saveAppearance(loadAppearance(), false);
  assert.equal(entries.get(key), "{invalid");
  entries.delete(key);
  entries.set(old, "{invalid");
  saveAppearance(loadAppearance(), false);
  assert.equal(entries.has(key), false);
  saveAppearance(loadAppearance(), true);
  assert.equal(entries.has(key), true);
});

test("shared agent snapshot ignores a late listener and stale reads", async () => {
  const registrations = [];
  const reads = [];
  const store = loadStore("agents", {
    react: { useSyncExternalStore: (subscribe, snapshot) => ({ subscribe, snapshot }) },
    "../../app/appearance": { isTauriRuntime: () => true },
    "./api": {
      onAgentsChanged: () => new Promise((resolve) => registrations.push(resolve)),
      getRunningAgents: () => new Promise((resolve) => reads.push(resolve)),
    },
  });
  const { subscribe, snapshot } = store.useRunningAgents();
  let stops = 0;
  subscribe(() => {})();
  const shell = subscribe(() => {});
  const view = subscribe(() => {});
  assert.equal(registrations.length, 2);
  for (const resolve of registrations) resolve(() => { stops++; });
  await tick();
  assert.equal(stops, 1);
  assert.equal(reads.length, 1);
  const latest = store.refreshRunning();
  reads[1]([{ instanceId: 2 }]);
  await latest;
  reads[0]([{ instanceId: 1 }]);
  await tick();
  assert.equal(snapshot()[0].instanceId, 2);
  view();
  assert.equal(stops, 1);
  shell();
  assert.equal(stops, 2);
  assert.equal(snapshot().length, 0);
});

test("monitor owns a single session, drops stale callbacks and clears offline connections", async () => {
  const feeds = [];
  let stopped = 0;
  const store = loadStore("monitor", {
    "./api": {
      subscribeMonitor: async (send) => {
        feeds.push(send);
        return async () => { stopped++; };
      },
    },
  });
  store.syncMonitor(true, 1);
  store.syncMonitor(true, 1);
  store.syncMonitor(true, 2);
  await tick();
  assert.equal(feeds.length, 2);
  assert.equal(stopped, 1);
  const event = { kind: "connections", data: { connections: [{ id: "sample" }] } };
  feeds[0](event);
  assert.equal(store.getMonitorSnapshot().connections.length, 0);
  feeds[1](event);
  assert.equal(store.getMonitorSnapshot().connections.length, 1);
  feeds[1]({ kind: "connectionState", data: { feed: "connections", online: false } });
  assert.equal(store.getMonitorSnapshot().connections.length, 0);
  for (let i = 0; i < 103; i++) feeds[1]({ kind: "log", data: { time: i } });
  assert.equal(store.getMonitorSnapshot().logs.length, 100);
  assert.equal(store.getMonitorSnapshot().logs[0].time, 3);
  store.stopMonitorSession();
  feeds[1](event);
  assert.equal(store.getMonitorSnapshot().connections.length, 0);
  assert.equal(stopped, 2);
});

// Name-level checks only. Runtime payloads are exercised by the desktop tests.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

function sources(root, suffix) {
  return readdirSync(root, { recursive: true })
    .filter((file) => file.endsWith(suffix))
    .map((file) => readFileSync(join(root, file), "utf8"))
    .join("\n");
}

const desktop = sources("src-tauri/src/desktop", ".rs");
const registration = readFileSync("src-tauri/src/lib.rs", "utf8");
const apis = sources("src", "api.ts");
const names = (text, re) => [...text.matchAll(re)].map((match) => match[1]).sort();
const commands = names(registration, /desktop::commands::\w+::(\w+),/g);
const handlers = names(desktop, /#\[tauri::command\]\s+pub\(crate\)\s+(?:async\s+)?fn\s+(\w+)/g);
const invokes = names(apis, /\binvoke(?:<[^;\n]+?>)?\(\s*"(\w+)"/g);
assert.ok(commands.length > 0);
assert.equal(commands.length, new Set(commands).size, "duplicate registration");
assert.deepEqual(handlers, commands, "Rust command vs registration");
assert.deepEqual(invokes, commands, "frontend vs registration");

const events = names(apis, /\blisten(?:<[^;\n]+?>)?\(\s*"([\w-]+)"/g);
const emitted = new Set(names(desktop, /\.emit\(\s*"([\w-]+)"/g));
assert.deepEqual(events, [...emitted].sort(), "listeners vs emitters");
assert.equal(events.length, 6);
const channels = names(apis, /new Channel<(\w+)>/g);
assert.deepEqual(channels, ["MonitorEvent", "UpdateProgressEvent"]);
assert.deepEqual(names(desktop, /events:\s*Channel<([\w:]+)>/g), [
  "monitor::Event", "updater::UpdateProgressEvent",
]);
console.log("IPC names match", { commands: commands.length, events: events.length, channels });

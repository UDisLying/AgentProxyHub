export type NavView = "overview" | "nodes" | "agents" | "logs" | "settings";
export type SettingsSection = "appearance" | "proxy" | "update";

const NBSP = "\u00A0";

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${Math.round(bytes)}${NBSP}B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)}${NBSP}KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)}${NBSP}MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)}${NBSP}GB`;
}

export function formatRate(bytesPerSec: number): string {
  if (bytesPerSec < 1024) return `${Math.round(bytesPerSec)}${NBSP}B/s`;
  if (bytesPerSec < 1024 * 1024) return `${(bytesPerSec / 1024).toFixed(1)}${NBSP}KiB/s`;
  if (bytesPerSec < 1024 * 1024 * 1024) return `${(bytesPerSec / (1024 * 1024)).toFixed(1)}${NBSP}MiB/s`;
  return `${(bytesPerSec / (1024 * 1024 * 1024)).toFixed(1)}${NBSP}GiB/s`;
}

export function formatCount(count: number, unit: string): string {
  return `${count}${NBSP}${unit}`;
}

export function formatMs(ms: number): string {
  return `${ms}${NBSP}ms`;
}

export function formatCheckedAt(unixSecs: number | null): string {
  if (!unixSecs) return "尚未检查";
  try {
    return new Intl.DateTimeFormat("zh-CN", {
      dateStyle: "short",
      timeStyle: "short",
    }).format(new Date(unixSecs * 1000));
  } catch {
    return new Date(unixSecs * 1000).toLocaleString();
  }
}

export const primaryBtn = "aph-btn-primary";
export const secondaryBtn = "aph-btn-secondary";
export const ghostBtn = "aph-btn-ghost";
export const dangerBtn = "aph-btn-danger";
export const textInput = "aph-input";

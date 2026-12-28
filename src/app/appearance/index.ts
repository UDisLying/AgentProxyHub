export type UiThemePreset = "matte-rail" | "matte-topbar" | "matte-dock" | "glass-island";
export type ThemeMode = "dark" | "light" | "system";
export type AtmospherePreset = "aurora" | "nebula" | "obsidian" | "mist";
export type DensityMode = "compact" | "default" | "comfortable";

export interface AppearanceConfig {
  uiPreset: UiThemePreset;
  theme: ThemeMode;
  density: DensityMode;
  atmosphere: AtmospherePreset;
  glassOpacity: number;
}

export interface UiThemePresetMeta {
  id: UiThemePreset;
  label: string;
  shortLabel: string;
  description: string;
  group: "matte" | "glass";
}

export interface AtmospherePresetMeta {
  id: AtmospherePreset;
  label: string;
  description: string;
  swatchClass: string;
  swatches: {
    dark: [string, string, string];
    light: [string, string, string];
  };
}

const LEGACY_APPEARANCE_KEY = "agentproxyhub:appearance:v1";
export const APPEARANCE_STORAGE_KEY = "agentproxyhub:appearance:v3";

export const UI_THEME_PRESETS: readonly UiThemePresetMeta[] = [
  {
    id: "matte-rail",
    label: "哑光 · 图标轨工作台",
    shortLabel: "图标轨",
    description: "左侧紧凑图标轨 + 双栏检查器，适合桌面常驻与高效运维",
    group: "matte",
  },
  {
    id: "matte-topbar",
    label: "哑光 · 顶部控制带",
    shortLabel: "顶部控制带",
    description: "全宽顶部导航与常驻代理控制条，表格与日志视野更宽",
    group: "matte",
  },
  {
    id: "matte-dock",
    label: "哑光 · 底部主控坞",
    shortLabel: "底部主控坞",
    description: "全幅控制台 + 底部主控操作坞，窄窗与托盘场景友好",
    group: "matte",
  },
  {
    id: "glass-island",
    label: "经典 · 悬浮玻璃岛",
    shortLabel: "悬浮玻璃岛",
    description: "半透明毛玻璃岛屿与氛围光晕，支持四套氛围色与透明度调节",
    group: "glass",
  },
] as const;

export const ATMOSPHERE_PRESETS: readonly AtmospherePresetMeta[] = [
  {
    id: "aurora",
    label: "极光青蓝",
    description: "深海蓝灰与青碧、宝石蓝柔和光晕",
    swatchClass: "swatch-aurora",
    swatches: {
      dark: ["#0b101b", "#5ce6cc", "#5ea2ff"],
      light: ["#edf3f9", "#0f7a6a", "#3b82f6"],
    },
  },
  {
    id: "nebula",
    label: "午夜星云",
    description: "暮光靛紫与冷青星雾层次",
    swatchClass: "swatch-nebula",
    swatches: {
      dark: ["#0d0e1a", "#a78bfa", "#5eead4"],
      light: ["#f3f1fa", "#6d4aff", "#0d9488"],
    },
  },
  {
    id: "obsidian",
    label: "曜石薄荷",
    description: "克制中性炭黑与经典薄荷青强调色",
    swatchClass: "swatch-obsidian",
    swatches: {
      dark: ["#0c0f14", "#6fdfbf", "#64748b"],
      light: ["#f2f5f7", "#157f66", "#475569"],
    },
  },
  {
    id: "mist",
    label: "晨雾暖白",
    description: "温润纸感与松绿、琥珀陶土暖调",
    swatchClass: "swatch-mist",
    swatches: {
      dark: ["#131110", "#e6ad63", "#56c9ae"],
      light: ["#f6f2ea", "#1f7a68", "#c86d4a"],
    },
  },
] as const;

export const DEFAULT_APPEARANCE: Readonly<AppearanceConfig> = Object.freeze({
  uiPreset: "matte-rail",
  theme: "dark",
  density: "default",
  atmosphere: "aurora",
  glassOpacity: 74,
});

const UI_PRESET_IDS = new Set<string>([
  "matte-rail",
  "matte-topbar",
  "matte-dock",
  "glass-island",
]);
const THEME_MODES = new Set<string>(["dark", "light", "system"]);
const ATMOSPHERE_IDS = new Set<string>(["aurora", "nebula", "obsidian", "mist"]);
const DENSITY_MODES = new Set<string>(["compact", "default", "comfortable"]);

function clampNumber(value: unknown, min: number, max: number, fallback: number): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return fallback;
  return Math.max(min, Math.min(max, Math.round(value)));
}

export function normalizeAppearance(
  raw: unknown,
  base: AppearanceConfig = DEFAULT_APPEARANCE,
): AppearanceConfig {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return { ...base };
  }
  const obj = raw as Record<string, unknown>;
  const uiPreset: UiThemePreset =
    typeof obj.uiPreset === "string" && UI_PRESET_IDS.has(obj.uiPreset)
      ? (obj.uiPreset as UiThemePreset)
      : base.uiPreset;
  const theme: ThemeMode =
    typeof obj.theme === "string" && THEME_MODES.has(obj.theme)
      ? (obj.theme as ThemeMode)
      : base.theme;
  const atmosphere: AtmospherePreset =
    typeof obj.atmosphere === "string" && ATMOSPHERE_IDS.has(obj.atmosphere)
      ? (obj.atmosphere as AtmospherePreset)
      : base.atmosphere;
  const density: DensityMode =
    typeof obj.density === "string" && DENSITY_MODES.has(obj.density)
      ? (obj.density as DensityMode)
      : base.density;
  return {
    uiPreset,
    theme,
    density,
    atmosphere,
    glassOpacity: clampNumber(obj.glassOpacity, 55, 96, base.glassOpacity),
  };
}

export function resolveTheme(theme: ThemeMode, systemDark?: boolean): "dark" | "light" {
  if (theme === "dark" || theme === "light") return theme;
  if (typeof systemDark === "boolean") return systemDark ? "dark" : "light";
  if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
    try {
      return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
    } catch {
      return "dark";
    }
  }
  return "dark";
}

export function loadAppearance(): AppearanceConfig {
  if (typeof localStorage === "undefined") return { ...DEFAULT_APPEARANCE };
  try {
    const raw = localStorage.getItem(APPEARANCE_STORAGE_KEY) ?? localStorage.getItem(LEGACY_APPEARANCE_KEY);
    if (!raw) return { ...DEFAULT_APPEARANCE };
    return normalizeAppearance(JSON.parse(raw), DEFAULT_APPEARANCE);
  } catch {
    return { ...DEFAULT_APPEARANCE };
  }
}

export function saveAppearance(cfg: AppearanceConfig, changed = true): void {
  if (typeof localStorage === "undefined") return;
  try {
    if (!changed) {
      // Preserve an unreadable document for repair. Only a user edit may replace it.
      const current = localStorage.getItem(APPEARANCE_STORAGE_KEY);
      if (current !== null) return;
      const legacy = localStorage.getItem(LEGACY_APPEARANCE_KEY);
      if (legacy !== null) JSON.parse(legacy);
    }
    localStorage.setItem(APPEARANCE_STORAGE_KEY, JSON.stringify(cfg));
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

export function applyAppearanceToDocument(
  cfg: AppearanceConfig,
  systemDark?: boolean,
): "dark" | "light" {
  const resolved = resolveTheme(cfg.theme, systemDark);
  if (typeof document === "undefined" || !document.documentElement) return resolved;
  const root = document.documentElement;
  root.dataset.theme = resolved;
  root.dataset.ui = cfg.uiPreset === "glass-island" ? "glass" : "matte";
  root.dataset.layout = cfg.uiPreset;
  root.dataset.density = cfg.density;
  if (cfg.uiPreset === "glass-island") {
    root.dataset.atmosphere = cfg.atmosphere;
    root.style.setProperty("--glass-alpha", `${(cfg.glassOpacity / 100).toFixed(2)}`);
  } else {
    delete root.dataset.atmosphere;
    root.style.removeProperty("--glass-alpha");
  }
  const meta = document.querySelector('meta[name="color-scheme"]');
  if (meta) {
    meta.setAttribute("content", cfg.theme === "system" ? "dark light" : cfg.theme);
  }
  return resolved;
}

export function subscribeSystemTheme(callback: (isDark: boolean) => void): () => void {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return () => {};
  }
  const mq = window.matchMedia("(prefers-color-scheme: dark)");
  const handler = (event: MediaQueryListEvent) => callback(event.matches);
  mq.addEventListener("change", handler);
  return () => mq.removeEventListener("change", handler);
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

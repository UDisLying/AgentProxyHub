export type ThemeMode = "dark" | "light" | "system";
export type AtmospherePreset = "aurora" | "nebula" | "obsidian" | "mist";
export type DensityMode = "compact" | "default" | "comfortable";

export interface AppearanceConfig {
  theme: ThemeMode;
  atmosphere: AtmospherePreset;
  density: DensityMode;
  glassOpacity: number;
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

export const APPEARANCE_STORAGE_KEY = "agentproxyhub:appearance:v1";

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
  theme: "dark",
  atmosphere: "aurora",
  density: "default",
  glassOpacity: 74,
});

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
    theme,
    atmosphere,
    density,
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
    const raw = localStorage.getItem(APPEARANCE_STORAGE_KEY);
    if (!raw) return { ...DEFAULT_APPEARANCE };
    return normalizeAppearance(JSON.parse(raw), DEFAULT_APPEARANCE);
  } catch {
    return { ...DEFAULT_APPEARANCE };
  }
}

export function saveAppearance(cfg: AppearanceConfig): void {
  if (typeof localStorage === "undefined") return;
  try {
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
  root.dataset.atmosphere = cfg.atmosphere;
  root.dataset.density = cfg.density;
  root.style.setProperty("--glass-alpha", `${(cfg.glassOpacity / 100).toFixed(2)}`);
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

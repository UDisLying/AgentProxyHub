import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Download,
  ExternalLink,
  Info,
  Loader2,
  Monitor,
  Moon,
  Palette,
  RefreshCw,
  RotateCcw,
  Settings2,
  ShieldCheck,
  Sun,
  XCircle,
} from "lucide-react";
import { useId, type FormEvent, type KeyboardEvent } from "react";
import type { RoutingMode } from "../api";
import type { UpdateState } from "../../updates/api";
import {
  ATMOSPHERE_PRESETS,
  DEFAULT_APPEARANCE,
  UI_THEME_PRESETS,
  type AppearanceConfig,
  type DensityMode,
  type ThemeMode,
  type UiThemePreset,
} from "../../../app/appearance";
import {
  formatBytes,
  formatCheckedAt,
  ghostBtn,
  primaryBtn,
  secondaryBtn,
  textInput,
  type SettingsSection,
} from "../../../shared/ui";

export interface SettingsViewProps {
  section: SettingsSection;
  onSectionChange: (section: SettingsSection) => void;
  // Appearance
  appearance: AppearanceConfig;
  resolvedTheme: "dark" | "light";
  onAppearanceChange: (next: AppearanceConfig) => void;
  // Proxy & routing form
  mixedPortInput: string;
  routingMode: RoutingMode;
  directRulesText: string;
  autoStartOnBoot: boolean;
  autoStartCore: boolean;
  autoCheckUpdates: boolean;
  pending?: "start" | "stop" | "testing" | "savingSettings";
  error: string;
  notice: string;
  onMixedPortChange: (value: string) => void;
  onRoutingModeChange: (mode: RoutingMode) => void;
  onDirectRulesChange: (value: string) => void;
  onAutoStartOnBootChange: (checked: boolean) => void;
  onAutoStartCoreChange: (checked: boolean) => void;
  onAutoCheckUpdatesChange: (checked: boolean) => void;
  onSubmitSettings: (event: FormEvent<HTMLFormElement>) => void;
  // Updates
  updateState: UpdateState | null;
  updateError: string;
  onCheckUpdates: () => void;
  onDownloadUpdate: () => void;
  onInstallUpdate: () => void;
  onToggleInstallOnExit: (enabled: boolean) => void;
  onSkipVersion: (version: string) => void;
  onOpenRelease: (url: string) => void;
}

const SECTION_TABS: readonly { id: SettingsSection; label: string }[] = [
  { id: "appearance", label: "外观与主题" },
  { id: "proxy", label: "代理与分流" },
  { id: "update", label: "应用更新" },
];

const THEME_OPTIONS: readonly { id: ThemeMode; label: string; hint: string }[] = [
  { id: "dark", label: "深色", hint: "沉浸低眩光" },
  { id: "light", label: "浅色", hint: "清晰高通透" },
  { id: "system", label: "跟随系统", hint: "自动切换" },
];

const DENSITY_OPTIONS: readonly { id: DensityMode; label: string; hint: string }[] = [
  { id: "compact", label: "紧凑", hint: "高信息密度" },
  { id: "default", label: "标准", hint: "均衡留白" },
  { id: "comfortable", label: "舒展", hint: "宽松字号" },
];

const PRESET_PREVIEW_CLASS: Record<UiThemePreset, string> = {
  "matte-rail": "aph-preset-rail",
  "matte-topbar": "aph-preset-topbar",
  "matte-dock": "aph-preset-dock",
  "glass-island": "aph-preset-glass",
};

const DEFAULT_RELEASES_URL = "https://github.com/UDisLying/AgentProxyHub/releases";

export default function SettingsView({
  section,
  onSectionChange,
  appearance,
  resolvedTheme,
  onAppearanceChange,
  mixedPortInput,
  routingMode,
  directRulesText,
  autoStartOnBoot,
  autoStartCore,
  autoCheckUpdates,
  pending,
  error,
  notice,
  onMixedPortChange,
  onRoutingModeChange,
  onDirectRulesChange,
  onAutoStartOnBootChange,
  onAutoStartCoreChange,
  onAutoCheckUpdatesChange,
  onSubmitSettings,
  updateState,
  updateError,
  onCheckUpdates,
  onDownloadUpdate,
  onInstallUpdate,
  onToggleInstallOnExit,
  onSkipVersion,
  onOpenRelease,
}: SettingsViewProps) {
  const baseId = useId();
  const opacityInputId = `${baseId}-glass-opacity`;
  const portInputId = `${baseId}-mixed-port`;
  const routingSelectId = `${baseId}-routing-mode`;
  const directRulesId = `${baseId}-direct-rules`;

  const updatePhase = updateState?.phase ?? "idle";
  const activeUpdate = updateState?.update ?? null;
  const updateBusy =
    updatePhase === "checking" || updatePhase === "downloading" || updatePhase === "installing";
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
  const downloadPercent =
    updateState?.totalBytes && updateState.totalBytes > 0
      ? Math.min(100, Math.round((updateState.downloadedBytes / updateState.totalBytes) * 100))
      : null;
  const isGlassPreset = appearance.uiPreset === "glass-island";

  function handleTabKeyDown(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    let nextIndex = -1;
    if (event.key === "ArrowRight") {
      nextIndex = (index + 1) % SECTION_TABS.length;
    } else if (event.key === "ArrowLeft") {
      nextIndex = (index - 1 + SECTION_TABS.length) % SECTION_TABS.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = SECTION_TABS.length - 1;
    }
    if (nextIndex >= 0) {
      event.preventDefault();
      const target = SECTION_TABS[nextIndex];
      onSectionChange(target.id);
      const nextBtn = document.getElementById(`${baseId}-tab-${target.id}`);
      nextBtn?.focus();
    }
  }

  return (
    <div className="grid gap-5">
      <header className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h1 className="text-[var(--text-xl)] font-semibold tracking-tight text-ink">
            设置与外观
          </h1>
          <p className="mt-1 text-xs text-muted">
            切换界面布局预设、明暗色阶、密度、代理分流策略与应用更新。
          </p>
        </div>

        <div role="tablist" aria-label="设置分类" className="aph-segmented">
          {SECTION_TABS.map((tab, index) => {
            const active = section === tab.id;
            return (
              <button
                key={tab.id}
                id={`${baseId}-tab-${tab.id}`}
                type="button"
                role="tab"
                aria-selected={active}
                aria-controls={`${baseId}-panel-${tab.id}`}
                tabIndex={active ? 0 : -1}
                className="aph-segmented-btn"
                onClick={() => onSectionChange(tab.id)}
                onKeyDown={(e) => handleTabKeyDown(e, index)}
              >
                {tab.id === "appearance" ? (
                  <Palette size={13} aria-hidden />
                ) : tab.id === "proxy" ? (
                  <Settings2 size={13} aria-hidden />
                ) : (
                  <Download size={13} aria-hidden />
                )}
                <span>{tab.label}</span>
                {tab.id === "update" && hasVisibleUpdate && (
                  <span className="aph-dot aph-dot-accent" aria-hidden />
                )}
              </button>
            );
          })}
        </div>
      </header>

      {section === "appearance" && (
        <div
          id={`${baseId}-panel-appearance`}
          role="tabpanel"
          aria-labelledby={`${baseId}-tab-appearance`}
          className="grid gap-4"
        >
          {/* 1. UI Theme & Layout Presets (2x2 wireframe selector cards) */}
          <section className="aph-card p-5" aria-labelledby={`${baseId}-preset-title`}>
            <div className="mb-3.5">
              <h2 id={`${baseId}-preset-title`} className="text-sm font-semibold text-ink">
                界面主题与布局
              </h2>
              <p className="mt-0.5 text-xs text-tertiary">
                在 3 套 Studio Matte 哑光工作台与经典 Glass 浮岛之间即时切换，导航结构与概览排版同步变化。
              </p>
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              {UI_THEME_PRESETS.map((preset) => {
                const selected = appearance.uiPreset === preset.id;
                const previewClass = PRESET_PREVIEW_CLASS[preset.id];
                return (
                  <button
                    key={preset.id}
                    type="button"
                    data-ui-preset={preset.id}
                    aria-pressed={selected}
                    onClick={() => onAppearanceChange({ ...appearance, uiPreset: preset.id })}
                    className={
                      "grid cursor-pointer gap-2.5 rounded-[var(--radius-lg)] border p-3 text-left transition-colors focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--border-focus)] " +
                      (selected
                        ? "border-[var(--accent-border)] bg-[var(--bg-selected)]"
                        : "border-line bg-[var(--surface-control)] hover:border-line-strong hover:bg-[var(--bg-hover)]")
                    }
                  >
                    <div className={`aph-preset-preview ${previewClass}`} aria-hidden>
                      {preset.id === "matte-rail" && <span />}
                    </div>
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="text-sm font-semibold text-ink">{preset.label}</div>
                        <p className="mt-0.5 text-xs text-muted">{preset.description}</p>
                      </div>
                      {selected && (
                        <span className="aph-badge aph-badge-accent shrink-0">
                          <Check size={12} aria-hidden />
                          <span>当前</span>
                        </span>
                      )}
                    </div>
                  </button>
                );
              })}
            </div>
          </section>

          {/* 2. Theme Mode & Density */}
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
            <section className="aph-card p-5" aria-labelledby={`${baseId}-theme-title`}>
              <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h2 id={`${baseId}-theme-title`} className="text-sm font-semibold text-ink">
                    明暗模式
                  </h2>
                  <p className="mt-0.5 text-xs text-tertiary">
                    切换界面基础明暗色阶，立即作用于所有面板与弹窗。
                  </p>
                </div>
                {appearance.theme === "system" && (
                  <span className="aph-badge aph-badge-accent">
                    当前解析为：{resolvedTheme === "dark" ? "深色" : "浅色"}
                  </span>
                )}
              </div>

              <div className="grid grid-cols-3 gap-2">
                {THEME_OPTIONS.map((opt) => {
                  const selected = appearance.theme === opt.id;
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      aria-pressed={selected}
                      onClick={() => onAppearanceChange({ ...appearance, theme: opt.id })}
                      className={
                        "flex cursor-pointer flex-col items-center justify-center gap-1 rounded-[var(--radius-md)] border px-2.5 py-2.5 text-center transition-colors focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--border-focus)] " +
                        (selected
                          ? "border-[var(--accent-border)] bg-[var(--bg-selected)] text-ink"
                          : "border-line bg-[var(--surface-control)] text-muted hover:border-line-strong hover:bg-[var(--bg-hover)] hover:text-ink")
                      }
                    >
                      <span className={selected ? "text-accent" : "text-muted"}>
                        {opt.id === "dark" ? (
                          <Moon size={15} aria-hidden />
                        ) : opt.id === "light" ? (
                          <Sun size={15} aria-hidden />
                        ) : (
                          <Monitor size={15} aria-hidden />
                        )}
                      </span>
                      <span className="text-sm font-medium text-ink">{opt.label}</span>
                      <span className="text-[11px] text-tertiary">{opt.hint}</span>
                    </button>
                  );
                })}
              </div>
            </section>

            <section className="aph-card p-5" aria-labelledby={`${baseId}-density-title`}>
              <div className="mb-3">
                <h2 id={`${baseId}-density-title`} className="text-sm font-semibold text-ink">
                  界面密度
                </h2>
                <p className="mt-0.5 text-xs text-tertiary">
                  字号、控件高度与间距会即时自适应调整。
                </p>
              </div>

              <div className="grid grid-cols-3 gap-2">
                {DENSITY_OPTIONS.map((opt) => {
                  const selected = appearance.density === opt.id;
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      aria-pressed={selected}
                      onClick={() => onAppearanceChange({ ...appearance, density: opt.id })}
                      className={
                        "grid cursor-pointer gap-0.5 rounded-[var(--radius-md)] border px-3 py-2.5 text-center transition-colors focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--border-focus)] " +
                        (selected
                          ? "border-[var(--accent-border)] bg-[var(--bg-selected)] text-ink"
                          : "border-line bg-[var(--surface-control)] text-muted hover:border-line-strong hover:bg-[var(--bg-hover)] hover:text-ink")
                      }
                    >
                      <span className="text-sm font-medium text-ink">{opt.label}</span>
                      <span className="text-[11px] text-tertiary">{opt.hint}</span>
                    </button>
                  );
                })}
              </div>
            </section>
          </div>

          {/* 3. Conditional Style B (glass-island) controls vs Matte info note */}
          {isGlassPreset ? (
            <>
              <section className="aph-card p-5" aria-labelledby={`${baseId}-atmosphere-title`}>
                <div className="mb-3.5">
                  <h2 id={`${baseId}-atmosphere-title`} className="text-sm font-semibold text-ink">
                    光感氛围预设
                  </h2>
                  <p className="mt-0.5 text-xs text-tertiary">
                    与 AgentDeck 共享 4 套环境光晕配色方案，实时预览当前明暗下的氛围层次。
                  </p>
                </div>

                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  {ATMOSPHERE_PRESETS.map((preset) => {
                    const selected = appearance.atmosphere === preset.id;
                    return (
                      <button
                        key={preset.id}
                        type="button"
                        aria-pressed={selected}
                        onClick={() =>
                          onAppearanceChange({ ...appearance, atmosphere: preset.id })
                        }
                        className={
                          "grid cursor-pointer gap-2.5 rounded-[var(--radius-lg)] border p-3 text-left transition-colors focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[var(--border-focus)] " +
                          (selected
                            ? "border-[var(--accent-border)] bg-[var(--bg-selected)]"
                            : "border-line bg-[var(--surface-control)] hover:border-line-strong hover:bg-[var(--bg-hover)]")
                        }
                      >
                        <div className={`aph-swatch ${preset.swatchClass}`} aria-hidden />
                        <div className="flex items-start justify-between gap-2">
                          <div className="min-w-0">
                            <div className="text-sm font-semibold text-ink">{preset.label}</div>
                            <p className="mt-0.5 text-xs text-muted">{preset.description}</p>
                          </div>
                          {selected && (
                            <span className="aph-badge aph-badge-accent shrink-0">
                              <Check size={12} aria-hidden />
                              <span>当前</span>
                            </span>
                          )}
                        </div>
                      </button>
                    );
                  })}
                </div>
              </section>

              <section className="aph-card p-5" aria-labelledby={`${baseId}-opacity-title`}>
                <div className="flex items-center justify-between gap-2">
                  <label
                    id={`${baseId}-opacity-title`}
                    htmlFor={opacityInputId}
                    className="text-sm font-semibold text-ink"
                  >
                    玻璃面板通透度
                  </label>
                  <div className="flex items-center gap-2">
                    <span className="aph-badge aph-badge-neutral aph-tabular font-mono">
                      {appearance.glassOpacity}%
                    </span>
                    <button
                      type="button"
                      className={ghostBtn}
                      disabled={appearance.glassOpacity === DEFAULT_APPEARANCE.glassOpacity}
                      onClick={() =>
                        onAppearanceChange({
                          ...appearance,
                          glassOpacity: DEFAULT_APPEARANCE.glassOpacity,
                        })
                      }
                      title={`重置通透度为默认值（${DEFAULT_APPEARANCE.glassOpacity}%）`}
                    >
                      <RotateCcw size={13} aria-hidden />
                      <span>重置默认</span>
                    </button>
                  </div>
                </div>

                <div className="mt-4">
                  <input
                    id={opacityInputId}
                    type="range"
                    min={55}
                    max={96}
                    step={1}
                    value={appearance.glassOpacity}
                    className="aph-range"
                    onChange={(e) =>
                      onAppearanceChange({
                        ...appearance,
                        glassOpacity: Number.parseInt(e.target.value, 10),
                      })
                    }
                  />
                  <div className="aph-tabular mt-2 flex items-center justify-between text-xs text-tertiary">
                    <span className="font-mono">55%</span>
                    <span>较低更通透 · 较高更护眼</span>
                    <span className="font-mono">96%</span>
                  </div>
                </div>
              </section>
            </>
          ) : (
            <div className="aph-card-inset flex items-start gap-2.5 px-4 py-3 text-xs leading-relaxed text-muted">
              <Info size={15} className="mt-0.5 shrink-0 text-accent" aria-hidden />
              <p>
                当前使用 Studio Matte 哑光工作台风格，采用纯平面 1px 描边分区且不启用背景毛玻璃模糊；如需调整光感氛围预设与面板通透度，可切换至「经典玻璃浮岛」。
              </p>
            </div>
          )}

          <div className="aph-card-inset flex items-start gap-2.5 px-4 py-3 text-xs leading-relaxed text-muted">
            <Info size={15} className="mt-0.5 shrink-0 text-accent" aria-hidden />
            <p>
              外观变更即时生效并自动保存在本地，且遵循系统的「降低透明度」与「减弱动态效果」辅助功能偏好。
            </p>
          </div>
        </div>
      )}

      {section === "proxy" && (
        <div
          id={`${baseId}-panel-proxy`}
          role="tabpanel"
          aria-labelledby={`${baseId}-tab-proxy`}
        >
          <section className="aph-card p-6" aria-labelledby={`${baseId}-proxy-title`}>
            <div className="mb-5 flex items-center gap-3">
              <span className="grid size-9 shrink-0 place-items-center rounded-[var(--radius-md)] border border-[var(--accent-border)] bg-tint text-accent">
                <Settings2 size={18} aria-hidden />
              </span>
              <div>
                <h2
                  id={`${baseId}-proxy-title`}
                  className="text-[var(--text-md)] font-semibold text-ink"
                >
                  端口、分流与常驻设置
                </h2>
                <p className="mt-0.5 text-xs text-tertiary">
                  内网网段（含 WSL2 172.16/12、Tailscale 100.64/10、IPv6 私网与 .local/.lan）已默认直连保护。
                </p>
              </div>
            </div>

            {notice && (
              <p
                className="aph-banner-success mb-4 flex items-center gap-2 px-3.5 py-2.5 text-sm"
                role="status"
              >
                <CheckCircle2 size={16} className="shrink-0" aria-hidden />
                <span>{notice}</span>
              </p>
            )}

            {error && (
              <p
                className="aph-banner-danger mb-4 flex items-start gap-2 px-3.5 py-2.5 text-sm"
                role="alert"
              >
                <XCircle size={16} className="mt-0.5 shrink-0" aria-hidden />
                <span>{error}</span>
              </p>
            )}

            <form onSubmit={onSubmitSettings} className="grid gap-5">
              <div className="grid gap-4 sm:grid-cols-2">
                <div className="grid gap-1.5">
                  <label htmlFor={portInputId} className="text-sm font-medium text-muted">
                    混合代理端口（1024–65535）
                  </label>
                  <input
                    id={portInputId}
                    type="number"
                    min={1024}
                    max={65535}
                    required
                    className={`${textInput} aph-tabular font-mono`}
                    value={mixedPortInput}
                    onChange={(e) => onMixedPortChange(e.target.value)}
                  />
                </div>

                <div className="grid gap-1.5">
                  <label htmlFor={routingSelectId} className="text-sm font-medium text-muted">
                    托管应用分流模式
                  </label>
                  <select
                    id={routingSelectId}
                    className="aph-select"
                    value={routingMode}
                    onChange={(e) => onRoutingModeChange(e.target.value as RoutingMode)}
                  >
                    <option value="global">全局代理（仅内网与下方白名单直连）</option>
                    <option value="bypassCn">绕过中国大陆域名与 IP（适合国内镜像/开发）</option>
                  </select>
                </div>
              </div>

              <div className="grid gap-1.5">
                <label htmlFor={directRulesId} className="text-sm font-medium text-muted">
                  自定义直连域名 / IP 白名单（每行一条，支持域名后缀如 gitlab.corp.com、网段如 172.20.0.0/16 或 keyword:词条）
                </label>
                <textarea
                  id={directRulesId}
                  rows={4}
                  spellCheck={false}
                  placeholder={"gitlab.corp.internal\n172.20.0.0/16"}
                  className="aph-textarea aph-scroll font-mono text-xs"
                  value={directRulesText}
                  onChange={(e) => onDirectRulesChange(e.target.value)}
                />
              </div>

              <div className="aph-card-inset grid gap-3 p-4 text-sm text-ink sm:flex sm:flex-wrap sm:gap-6">
                <label className="flex cursor-pointer items-center gap-2">
                  <input
                    type="checkbox"
                    className="aph-checkbox"
                    checked={autoStartOnBoot}
                    onChange={(e) => onAutoStartOnBootChange(e.target.checked)}
                  />
                  <span>开机静默自启到系统托盘</span>
                </label>
                <label className="flex cursor-pointer items-center gap-2">
                  <input
                    type="checkbox"
                    className="aph-checkbox"
                    checked={autoStartCore}
                    onChange={(e) => onAutoStartCoreChange(e.target.checked)}
                  />
                  <span>打开软件时自动启动代理内核</span>
                </label>
                <label className="flex cursor-pointer items-center gap-2">
                  <input
                    type="checkbox"
                    className="aph-checkbox"
                    checked={autoCheckUpdates}
                    onChange={(e) => onAutoCheckUpdatesChange(e.target.checked)}
                  />
                  <span>启动时静默检查应用更新（每 24{"\u00A0"}小时一次）</span>
                </label>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-3">
                <p className="flex items-center gap-2 text-xs text-tertiary">
                  <ShieldCheck size={15} className="shrink-0 text-accent" aria-hidden />
                  仅监听回环地址 · TUN{"\u00A0"}已关闭 · Windows 系统代理保持原样
                </p>
                <button type="submit" className={primaryBtn} disabled={!!pending}>
                  {pending === "savingSettings" ? "正在保存…" : "保存设置"}
                </button>
              </div>
            </form>
          </section>
        </div>
      )}

      {section === "update" && (
        <div
          id={`${baseId}-panel-update`}
          role="tabpanel"
          aria-labelledby={`${baseId}-tab-update`}
        >
          <section className="aph-card p-6" aria-labelledby={`${baseId}-update-title`}>
            <div className="flex flex-wrap items-center justify-between gap-4">
              <div className="flex items-center gap-3">
                <span className="grid size-9 shrink-0 place-items-center rounded-[var(--radius-md)] border border-[var(--accent-border)] bg-tint text-accent">
                  <Download size={18} aria-hidden />
                </span>
                <div>
                  <h2
                    id={`${baseId}-update-title`}
                    className="text-[var(--text-md)] font-semibold text-ink"
                  >
                    应用更新
                  </h2>
                  <div className="mt-1 flex flex-wrap items-center gap-2 text-xs text-muted">
                    <span>
                      当前版本{" "}
                      <span className="aph-tabular font-mono text-ink">
                        v{updateState?.currentVersion ?? "—"}
                      </span>
                    </span>
                    <span aria-hidden>·</span>
                    <span>上次检查：{formatCheckedAt(updateState?.lastCheckedAt ?? null)}</span>
                    {activeUpdate && (
                      <span className="aph-badge aph-badge-info">
                        {activeUpdate.networkRoute === "localProxy" ? "本地代理通道" : "直连通道"}
                      </span>
                    )}
                  </div>
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  className={secondaryBtn}
                  onClick={() =>
                    onOpenRelease(
                      activeUpdate?.releaseUrl ?? updateState?.releasesUrl ?? DEFAULT_RELEASES_URL,
                    )
                  }
                >
                  <ExternalLink size={15} aria-hidden />
                  <span>Releases</span>
                </button>
                <button
                  type="button"
                  className={secondaryBtn}
                  disabled={updateBusy}
                  onClick={onCheckUpdates}
                >
                  <RefreshCw
                    size={15}
                    className={
                      updatePhase === "checking"
                        ? "animate-spin motion-reduce:animate-none"
                        : undefined
                    }
                    aria-hidden
                  />
                  <span>{updatePhase === "checking" ? "正在检查…" : "检查更新"}</span>
                </button>
                {updatePhase === "available" && activeUpdate && updateState?.updaterSupported && (
                  <button type="button" className={primaryBtn} onClick={onDownloadUpdate}>
                    <Download size={15} aria-hidden />
                    <span>下载 v{activeUpdate.version}</span>
                  </button>
                )}
                {updatePhase === "available" && activeUpdate && !updateState?.updaterSupported && (
                  <button
                    type="button"
                    className={primaryBtn}
                    onClick={() => onOpenRelease(activeUpdate.releaseUrl)}
                  >
                    <ExternalLink size={15} aria-hidden />
                    <span>前往 Release 下载</span>
                  </button>
                )}
                {updatePhase === "available" && activeUpdate && (
                  <button
                    type="button"
                    className={secondaryBtn}
                    disabled={isUpdateSkipped}
                    onClick={() => onSkipVersion(activeUpdate.version)}
                  >
                    {isUpdateSkipped ? "已跳过此版本" : "跳过此版本"}
                  </button>
                )}
                {updatePhase === "readyToInstall" && activeUpdate && (
                  <>
                    <button
                      type="button"
                      className={secondaryBtn}
                      onClick={() => onToggleInstallOnExit(!updateState?.installOnExit)}
                    >
                      {updateState?.installOnExit ? "已设为退出时安装" : "退出时自动安装"}
                    </button>
                    <button type="button" className={primaryBtn} onClick={onInstallUpdate}>
                      <RefreshCw size={15} aria-hidden />
                      <span>立即重启并更新 v{activeUpdate.version}</span>
                    </button>
                  </>
                )}
              </div>
            </div>

            {updatePhase === "upToDate" && (
              <p
                className="aph-banner-success mt-4 flex items-center gap-2 px-3.5 py-2.5 text-sm"
                role="status"
              >
                <CheckCircle2 size={16} className="shrink-0" aria-hidden />
                <span>当前已是最新版本（v{updateState?.currentVersion}）。</span>
              </p>
            )}

            {updatePhase === "available" && activeUpdate && (
              <div className="aph-banner-accent mt-4 px-4 py-3.5 text-sm" role="status">
                <p className="flex flex-wrap items-center gap-2 font-medium text-ink">
                  <AlertTriangle size={15} className="shrink-0 text-accent" aria-hidden />
                  <span>
                    检测到新版本 <span className="aph-tabular font-mono">v{activeUpdate.version}</span>
                  </span>
                  {!updateState?.updaterSupported && (
                    <span className="text-xs font-normal text-[var(--status-warning)]">
                      （当前为开发构建或尚未配置验签公钥，请前往 Releases 页面下载安装）
                    </span>
                  )}
                </p>
                {activeUpdate.notes.trim() && (
                  <pre className="aph-scroll mt-2.5 max-h-44 overflow-y-auto whitespace-pre-wrap rounded-[var(--radius-md)] border border-line bg-[var(--bg-code)] p-3 font-sans text-xs leading-relaxed text-ink">
                    {activeUpdate.notes.trim()}
                  </pre>
                )}
              </div>
            )}

            {updatePhase === "downloading" && (
              <div className="aph-card-inset mt-4 grid gap-2 p-4">
                <div
                  className="flex items-center justify-between gap-2 text-xs text-muted"
                  role="status"
                >
                  <span>正在下载更新包并进行 Minisign 签名校验…</span>
                  <span className="aph-tabular font-mono text-ink">
                    {formatBytes(updateState?.downloadedBytes ?? 0)}
                    {updateState?.totalBytes ? ` / ${formatBytes(updateState.totalBytes)}` : ""}
                    {downloadPercent !== null ? ` (${downloadPercent}%)` : ""}
                  </span>
                </div>
                {updateState?.totalBytes && updateState.totalBytes > 0 ? (
                  <progress
                    className="update-progress"
                    max={updateState.totalBytes}
                    value={updateState.downloadedBytes}
                    aria-label="更新包下载进度"
                  />
                ) : (
                  <progress className="update-progress" aria-label="更新包下载进度" />
                )}
              </div>
            )}

            {updatePhase === "readyToInstall" && activeUpdate && (
              <p
                className="aph-banner-success mt-4 flex items-center gap-2 px-3.5 py-2.5 text-sm"
                role="status"
              >
                <CheckCircle2 size={16} className="shrink-0" aria-hidden />
                <span>
                  {updateState?.installOnExit
                    ? `v${activeUpdate.version} 已下载并验签，已安排在彻底退出 AgentProxyHub 时后台静默安装（也可随时点击「立即重启并更新」）。`
                    : `v${activeUpdate.version} 已下载并通过数字签名校验。点击「立即重启并更新」将自动退出并完成无锁升级，无需手动关闭应用。`}
                </span>
              </p>
            )}

            {updatePhase === "installing" && (
              <p
                className="aph-banner-accent mt-4 flex items-center gap-2 px-3.5 py-2.5 text-sm font-medium text-accent-text"
                role="status"
              >
                <Loader2
                  size={15}
                  className="shrink-0 animate-spin motion-reduce:animate-none"
                  aria-hidden
                />
                <span>正在停止内核并拉起安装程序…</span>
              </p>
            )}

            {(updateError || updateState?.error) && (
              <div
                className="aph-banner-danger mt-4 flex items-start gap-2 px-3.5 py-2.5 text-sm"
                role="alert"
              >
                <XCircle size={16} className="mt-0.5 shrink-0" aria-hidden />
                <span>{updateError || updateState?.error}</span>
              </div>
            )}

            {updateState && !updateState.pubkeyConfigured && (
              <p className="mt-4 text-xs text-tertiary">
                提示：发布正式版本前，请先生成 Minisign 密钥并将公钥写入{" "}
                <code className="font-mono text-muted">src-tauri/tauri.conf.json</code> 的{" "}
                <code className="font-mono text-muted">plugins.updater.pubkey</code>。
              </p>
            )}
          </section>
        </div>
      )}
    </div>
  );
}

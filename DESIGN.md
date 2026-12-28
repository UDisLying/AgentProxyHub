# DESIGN.md · AgentProxyHub

> 工程向单一可信源设计规范，面向桌面代理与受控应用启动器 `AgentProxyHub`（Tauri 2 + React + Tailwind v4）。
> 决策背景与被放弃方案见 [DECISIONS.md](./DECISIONS.md)。

- **状态**：`已确认`（待实机 Tauri 窗口签收项见文末「验证边界」）
- **适用版本**：`v2.4.0+`（Studio Matte 集成版，4 套界面预设实时可切）
- **目标平台**：Windows 桌面端（Tauri 2 无边框窗口，默认 `1000×640`，最小 `520×420`）
- **单一可信源**：[src/shared/styles/tokens.css](./src/shared/styles/tokens.css) → [src/shared/styles/styles.css](./src/shared/styles/styles.css)（Tailwind v4 `@theme` 映射，禁止散落裸色值）

---

## 1. 单一 Token 源与 `@theme` 映射

- 所有语义色彩、字阶、间距、圆角、壳体尺寸与动效时长集中定义在 [src/shared/styles/tokens.css](./src/shared/styles/tokens.css)。
- [src/shared/styles/styles.css](./src/shared/styles/styles.css) 的 `@theme` 块只做 `var(--...)` 转发（如 `--color-canvas: var(--bg-canvas)`、`--color-on-accent: var(--text-on-accent)`、`--font-sans: var(--font-sans)`），**零裸色值**。
- 外观切换通过 `document.documentElement.dataset`（`data-theme`、`data-ui` / 预设、`data-atmosphere`、`data-density`）驱动；偏好写入 `agentproxyhub:appearance:v3`，仅在新键缺失时导入旧的 `v1` 偏好。

---

## 2. Studio Matte 调色板与 WCAG AA 对比度 Token

默认视觉基调为 **Studio Matte（哑光工作台）**：平实无装饰光晕、低对比度边框分层、`1px` 细线分隔，避免玻璃拟态与大面积发光喧宾夺主。

| 语义角色 | CSS Variable | Dark (`data-theme="dark"`) | Light (`data-theme="light"`) | 对比度与用途 |
|---|---|---|---|---|
| 画布底色 | `--bg-canvas` | `#141518` | `#f6f7f9` | 窗口底层与嵌入式输入底 |
| 内容表面 | `--surface` (`--bg-surface`) | `#1c1e22` | `#ffffff` | 卡片、列表容器、主工作区 |
| 抬升表面 | `--surface-elevated` (`--bg-elevated`) | `#24272d` | `#eef0f4` | 控件底、激活分段、浮层 |
| 主边框 / 弱 / 强 | `--border` / `--border-subtle` / `--border-strong` | `#2f333b` / `#252931` / `#3f4550` | `#d8dde6` / `#e5e9f0` / `#bcc4d3` | 区域分隔、交互边界 |
| 主文字 | `--text` (`--text-primary`) | `#eceef2` | `#18202c` | 正文、标题、核心指标 |
| 次要文字 | `--text-muted` (`--text-secondary`) | `#9aa3b2` | `#556070` | 元数据、辅助说明、表头 |
| 禁用文字 | `--text-disabled` | `#6b7485` | `#7d8796` | 禁用态（需配禁用原因提示） |
| 强调色 / 悬停 | `--accent` / `--accent-hover` | `#4f8ef7` / `#6aa1ff` | `#1d4ed8` / `#1e40af` | 主按钮填充、激活边线 |
| 强调色上的文字 | `--text-on-accent` | `#0b1018` | `#ffffff` | 实心强调按钮前景色（WCAG AA ≥ 4.5:1） |
| 强调语义文字 | `--accent-text` | `#8ab4ff` | `var(--accent)` (`#1d4ed8`) | 浅底/透明底上的强调文字与链接 |
| 状态：成功 | `--status-success` / `--status-success-text` | `#34d399` / `#34d399` | `#047857` / `#065f46` | 运行中 / 在线 / 低延迟 |
| 状态：警告 | `--status-warning` | `#f59e0b` | `#b45309` | 启动中 / 延迟偏高 / 注意 |
| 状态：危险 | `--status-danger` / `--status-danger-text` | `#f87171` / `#f87171` | `#dc2626` / `#b91c1c` | 失败 / 超时 / 危险操作按钮 |
| 状态：信息 | `--status-info` / `--status-info-text` | `#60a5fa` / `#8cc2ff` | `#1d4ed8` / `var(--status-info)` | 提示徽章与只读状态说明 |

> [!NOTE]
> 所有带文字的状态徽章、危险按钮与链接必须优先使用 `*-text` Token（如 `--status-success-text`、`--status-danger-text`、`--status-info-text`、`--accent-text`），确保暗色与浅色半透明底色上均满足 WCAG AA。

---

## 3. Classic Glass Island（`[data-ui="glass"]`）作用域与 4 套氛围

经典浮岛玻璃风格保留在 `[data-ui="glass"]` 作用域内，仅当用户选择 `glass-island` 预设时启用，不污染默认哑光主题。

- **4 套氛围预设**（`data-atmosphere`）：

| 氛围 ID | 名称 | Dark (`bg-canvas` / `accent` / `accent-2`) | Light (`bg-canvas` / `accent` / `accent-2`) |
|---|---|---|---|
| `aurora` | 极光青蓝 | `#0b101b` / `#5ce6cc` / `#5ea2ff` | `#edf3f9` / `#0f7a6a` / `#3b82f6` |
| `nebula` | 午夜星云 | `#0d0e1a` / `#a78bfa` / `#5eead4` | `#f3f1fa` / `#6d4aff` / `#0d9488` |
| `obsidian` | 曜石薄荷 | `#0c0f14` / `#6fdfbf` / `#64748b` | `#f2f5f7` / `#157f66` / `#475569` |
| `mist` | 晨雾暖白 | `#131110` / `#e6ad63` / `#56c9ae` | `#f6f2ea` / `#1f7a68` / `#c86d4a` |

- **玻璃透明度控制**：仅在 `glass-island` 设置区展示氛围色板与透明度滑块（`--glass-alpha`，范围 `55%–96%`，默认 `74%`）。
- **浅色模式对比度覆盖**：浅色 `glass-island` 显式覆盖 `--text-primary: #121b28`、`--text-secondary: #3b4b61`、`--text-tertiary: #526279`，语义状态色切至深色系（`#0d7a52` / `#9a5d07` / `#b92d34` / `#1d5fa7`），并增强 `--island-border` 与 `--island-highlight`，避免毛玻璃背景冲淡前景文字。
- **可访问性兜底**：`@media (prefers-reduced-transparency: reduce), (forced-colors: active)` 时强制 `--glass-alpha: 1`、`--backdrop-blur: 0px`。

---

## 4. 四套集成界面预设与响应式策略

在「设置与外观」中以 `2×2` 网格提供实时切换，按钮选择器为 `[data-ui-preset="<id>"]`。

| 预设 ID | 结构特征 | 适用场景 | `520×420` 极窄视口行为 |
|---|---|---|---|
| `matte-rail`（默认） | 左侧窄图标栏（`56px`，窄屏收缩至 `48px`）+ 主从详情检视器，平齐无浮岛壳体 | 长期挂机、高频切换视图与并排检视节点/应用详情 | 图标栏收至 `48px`；主区单列堆叠无横向溢出 |
| `matte-topbar` | 顶部工具栏导航（Utility Deck）+ 通栏工作区 | 偏好最大化横向列表宽度（节点/日志/连接表） | 顶部导航紧凑排列并可完整点击，主区保持单列可读 |
| `matte-dock` | 标题栏页签 + 底部动作 Dock（含本地端口按钮 `127.0.0.1:10818`） | 类 IDE / 终端控台习惯，单手快速触发常用动作与端口复制 | `< 640px` 隐藏非核心节点芯片，保证 `127.0.0.1:10818` 端口按钮完整可见、不截断（`scrollWidth <= clientWidth + 1`） |
| `glass-island` | 侧栏 + 主区 + 状态栏三段式浮岛玻璃（`16px` 圆角、`8px` 间距、可调毛玻璃透明度） | 偏好氛围光晕与与 AgentDeck 保持视觉呼应的用户 | `< 760px` 收起为抽屉导航；节点页 `切换` 按钮不裁切 |

---

## 5. 中文排版、圆角、数据格式与双编码契约

- **语言与字体栈**：根节点声明 `lang="zh-CN"`。拉丁与数字使用本地打包的 `Inter Variable` / `JetBrains Mono Variable`（`@fontsource-variable/*`），中文回退至系统栈，**零 CDN / 在线字体**：
  - `--font-sans`: `"Inter Variable", "PingFang SC", "Microsoft YaHei UI", "Microsoft YaHei", "Noto Sans CJK SC", "Source Han Sans SC", "Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, sans-serif`
  - `--font-mono`: `"JetBrains Mono Variable", "Cascadia Mono", "SFMono-Regular", Consolas, "Microsoft YaHei UI", monospace`
- **等宽数字与不可断行单位**：所有延迟、速率、端口、计数启用 `font-variant-numeric: tabular-nums`；数值与单位使用不间断空格 `\u00A0` 绑定（如 `42\u00A0ms`、`1.36\u00A0MB/s`）。
- **圆角体系**：
  - Studio Matte：`--radius-sm: 6px` / `--radius-md: 8px` / `--radius-lg: 10px`（`pill: 999px`）
  - Classic Glass Island：`--island-radius: 16px`（内卡 `12px` / `9px` / `6px`）
- **状态双编码契约**：禁止仅靠颜色或小圆点区分状态；关键状态必须同时具备「语义色 + 符号/形状 + 中文文本」（如 `● 运行中`、`◐ 启动中`、`○ 已停止`、`! 超时`、`✓ 链路正常`）。
- **动效边界**：过渡时长 `100ms–200ms`，遵守 `@media (prefers-reduced-motion: reduce)` 归零。

---

## 6. 无边框窗口与安全约束

- **窗口壳体**：[src-tauri/tauri.conf.json](./src-tauri/tauri.conf.json) 启用 `decorations: false`、`shadow: true`、`minWidth: 520`、`minHeight: 420`。
- **拖拽区**：4 套预设在所有视口与状态下均必须保留 `[data-tauri-drag-region]`，否则视为回归故障。
- **严格 CSP**：`default-src 'self'; style-src 'self'; img-src 'self' data:; connect-src ipc: http://ipc.localhost`。禁止运行时内联 `<style>`、禁止外链字体/图标/CDN（外部请求计数须为 `0`）。
- **DPI 弹性**：`125%`（等效 `800×512`）与 `150%`（等效 `667×427`）下不得出现横向溢出或按钮裁切。

---

## 7. 验证边界

| 层级 | 验证方式 | 覆盖内容 | 限制 |
|---|---|---|---|
| 静态与构建 | `tsc --noEmit && vite build`、`node --check` | 类型、打包、脚本语法 | 不验证视觉对比与交互布局 |
| 浏览器 Mock IPC 审计 | 本地 `scripts/ui-integrated-audit.mjs`（`playwright-core` + `axe-core`） | 4 套预设 14 张截图、WCAG 对比度、横向溢出、`520×420` 端口与按钮完整性、`125%/150%` DPI 缩放、零外部请求、零控制台错误 | 使用内存态 Tauri IPC Mock，不替代原生窗口合成 |
| 实机 Tauri 窗口签收 | 运行真实 `AgentProxyHub` 桌面端 | Windows 圆角阴影、系统缩放、拖拽双击最大化、WebView2 真实 CJK 字重与毛玻璃帧率 | 需在交付前由人工实机确认 |

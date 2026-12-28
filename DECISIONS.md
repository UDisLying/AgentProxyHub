# DECISIONS.md · AgentProxyHub

> 项目级 UI/UX 与工程决策记录（ADR）。区分「已确认」与历史探索分支，保留取舍理由、被放弃方案与复核触发条件。
> 配套单一可信源规范见 [DESIGN.md](./DESIGN.md)。

## 决策总表

| Decision ID | 日期 | 状态 | 适用范围 | 选定方向（摘要） | 关联文件 |
|---|---|---|---|---|---|
| `D-001` | `2026-12-25` | `已确认` | 默认主题与主壳体 | 采用 Studio Matte 哑光 `matte-rail`（Option B）为默认主题与布局 | `DESIGN.md`、`src/shared/styles/tokens.css` |
| `D-002` | `2026-12-25` | `已确认` | 外观预设架构 | 保留并集成全部 4 套预设（`matte-rail`、`matte-topbar`、`matte-dock`、`glass-island`），兼容旧 `localStorage` | `src/app/appearance/index.ts`、`src/features/settings/ui/SettingsView.tsx` |
| `D-003` | `2026-12-25` | `已确认` | 中文字体策略 | 保留系统 CJK 字体回退栈，不内嵌 `@fontsource-variable/noto-sans-sc` | `src/shared/styles/tokens.css`、`package.json` |
| `D-004` | `2026-12-25` | `已确认` | 无障碍与极窄视口修复 | 强化 WCAG AA 语义文字 Token（`#0b1018` / `*-text`），`matte-dock` 在 `< 640px` 隐藏节点芯片保端口完整 | `src/shared/styles/tokens.css`、`scripts/ui-integrated-audit.mjs` |
| `D-005` | `2026-12-25` | `已废弃`（参考保留） | 探索分支处置 | 不直接合并独立探索分支，保留 `ui/matte-opt-a`/`b`/`c` 作为历史对照 | Git 分支与 worktree |
| `D-006` | `2026-12-28` | `已确认` | 架构与升级 | Cargo Workspace、内置模块扩展、配置单向迁移 | [架构说明](docs/architecture.md) |

---

### `D-001` · 采用 Studio Matte `matte-rail`（Option B）作为默认主题与布局

- **日期**：`2026-12-25`
- **状态**：`已确认`
- **适用范围**：`AgentProxyHub` 桌面端首次启动默认界面与主壳体（`1000×640` 至 `520×420`）
- **选定方向**：
  - 默认切换至 **Studio Matte** 哑光工作台，采用 `matte-rail`（Option B：左侧窄图标栏 `56px`/`48px` + 主从详情检视器），跳出原有 Style B 浮岛玻璃壳体。
- **选择理由与证据**：
  - 浮岛玻璃（圆角 `16px` + `8px` 外边距 + 双光晕背景）在小窗口（`520×420`）下浪费有效像素，且容易在复杂列表上造成视觉噪音与文字对比度波动。
  - `matte-rail` 的平齐壳体（`#141518` / `#1c1e22` / `#2f333b`）在默认与极窄视口下均提供最高的信息密度、清晰的焦点层次与低疲劳度长时间阅读体验。
- **被放弃作为默认项的方案**：
  - `glass-island`（原 Style B）：视觉辨识度高，但默认空间利用率与对比度稳定性不如哑光方案；降级为可选预设而非删除。
  - `matte-topbar` 与 `matte-dock`：横向空间或单手动作便捷性各有优势，但作为默认布局时在 `520×420` 极窄场景不如固定窄图标栏直观稳定；同样保留为可选预设。
- **反例 / 禁用模式**：
  - 不得在未获明确指令时将默认主题退回带背景光晕与毛玻璃的浮岛壳体，也不得去掉 `[data-tauri-drag-region]`。
- **复核触发条件**：
  - 新增超过 6 个一级导航入口，或实机反馈显示窄图标栏识别成本过高时重新评估。

---

### `D-002` · 集成全部 4 套界面预设并保持 `localStorage` 向后兼容

- **日期**：`2026-12-25`
- **状态**：`已确认`
- **确认人 / 来源**：用户明确指令（“将这几个主题全部加入并构建”）
- **适用范围**：`src/app/appearance/index.ts`、`src/features/settings/ui/SettingsView.tsx`、`src/shared/styles/tokens.css`、全局壳体
- **选定方向**：
  - 同时保留并实时可切 4 套预设：`matte-rail`（默认）、`matte-topbar`、`matte-dock`、`glass-island`。
  - 设置页以 `2×2` 网格呈现 `[data-ui-preset="<id>"]` 选择器；仅在选择 `glass-island` 时展开氛围色板（`aurora` / `nebula` / `obsidian` / `mist`）与透明度滑块。
  - 初版持久化使用 `localStorage` 键 `agentproxyhub:appearance:v1`，通过归一化函数向后兼容旧配置（缺省预设字段时回退到默认值 `matte-rail`）。
- **选择理由与证据**：
  - 兼顾默认界面的工程克制与存量用户对原有 Style B 浮岛玻璃、顶部工具栏和底部 Dock 习惯的偏好，零迁移成本、不丢失历史主题/氛围/密度设置。
- **被放弃方案**：
  - 仅保留 Option B 并删除其余分支实现：违背用户“全部加入并构建”的指令，也失去现场对比体验能力。
- **反例 / 禁用模式**：
  - 不得为新增预设而另起不兼容的 `localStorage` 键导致用户旧配置失效，也不得把玻璃氛围 Token 泄漏到 Studio Matte 预设中。
- **复核触发条件**：
  - 后续若出现预设间维护成本显著增加或某个预设长期无人使用，可再决定精简。

---

### `D-003` · 保留系统 CJK 字体回退栈而非打包 Noto Sans SC

- **日期**：`2026-12-25`
- **状态**：`已确认`
- **适用范围**：`src/shared/styles/tokens.css`、`package.json`、前端打包体积
- **选定方向**：
  - 仅本地打包拉丁/等宽变量字体（`@fontsource-variable/inter`、`@fontsource-variable/jetbrains-mono`），中文使用系统回退栈：`"PingFang SC", "Microsoft YaHei UI", "Microsoft YaHei", "Noto Sans CJK SC", "Source Han Sans SC", system-ui`。
  - 严禁引入 CDN 在线字体，确保完全符合 `style-src 'self'` CSP 与离线可用要求。
- **选择理由与权衡**：
  - **收益**：相比内嵌 `@fontsource-variable/noto-sans-sc` 减少数 MB 至十数 MB 静态资源与构建/加载开销（**0 MB 包体积增量**），且保持 Windows 上原生 ClearType 锐利渲染。
  - **代价**：跨操作系统（macOS / Windows / Linux）中文字重、字高与标点挤压存在轻微差异，需依赖 `min-height` 与弹性行高兜底。
- **被放弃方案**：
  - 打包 `@fontsource-variable/noto-sans-sc`：显著膨胀安装包体积，对当前以 Windows 为主的桌面端收益有限。
- **复核触发条件**：
  - 当扩展至多平台桌面分发（如 macOS/Linux）且出现不可接受的中文字形缺字或排版错位时，重新评估子集化或内嵌变量字体方案。

---

### `D-004` · WCAG AA 对比度加固与 `matte-dock` `520×420` 端口完整性修复

- **日期**：`2026-12-25`
- **状态**：`已确认`
- **适用范围**：语义文字色、强调按钮前景色、`matte-dock` 底部动作 Dock
- **选定方向**：
  - Dark Studio Matte 强调按钮文字采用 `--text-on-accent: #0b1018` 配 `--accent: #4f8ef7`；浅底/透明底语义文字使用独立 `*-text` Token（`--accent-text`、`--status-success-text`、`--status-danger-text`、`--status-info-text`），Light 模式下加深至 `#065f46` / `#b91c1c` 等高对比色阶。
  - `matte-dock` 在视口宽度 `< 640px` 时隐藏非核心节点芯片，确保底部 Dock 中 `127.0.0.1:10818` 端口按钮完整展示且不被水平裁切或省略（`scrollWidth <= clientWidth + 1`）。
  - 以上规则已固化为本地 `scripts/ui-integrated-audit.mjs` 的自动化断言（同时覆盖 `glass-island` 节点页 `520×420` 下 `切换` 按钮零裁切及 `125%/150%` DPI 溢出检查）。
- **选择理由与证据**：
  - 探索阶段各分支提交记录显示均已实测暴露并修复语义徽章/危险按钮对比度问题（`9c8ca1d`、`0dffd4e`、`1a587e0`）；极窄窗口下端口与节点切换按钮属于核心可操作信息，必须优先保完整。
- **反例 / 禁用模式**：
  - 不得在 `#4f8ef7` 上重新使用白色前景字；不得在 `< 640px` 时用 `ellipsis` 截断本地代理端口地址 `127.0.0.1:10818`。
- **复核触发条件**：
  - 新增任何语义徽章、危险动作按钮、端口格式变更（如 IPv6）或调整最小窗口尺寸时须重跑集成审计脚本。

---

### `D-005` · 探索分支（`ui/matte-opt-a` / `b` / `c`）仅作参考保留

- **日期**：`2026-12-25`
- **状态**：`已废弃`（作为独立合入路径废弃；分支保留作历史参考）
- **适用范围**：Git 探索分支与关联 worktree
- **涉及分支**：
  - `ui/matte-opt-a`（`9c8ca1d`）：Option A Studio Matte 顶部工具栏探索分支（`AgentProxyHub-wt-opt-a`）
  - `ui/matte-opt-b`（`0dffd4e`）：Option B Studio Matte 窄图标栏 + 检视器探索分支（`AgentProxyHub-wt-opt-b`）
  - `ui/matte-opt-c`（`1a587e0`）：Option C Studio Matte 标题栏页签 + 底部 Dock 探索分支（`AgentProxyHub-wt-opt-c`）
- **处置说明**：
  - 3 个方案的设计与对比度修复已统一集成到主分支的 4 预设架构中，不再单独合并上述探索分支；现阶段保留分支指针与 worktree 仅作视觉与代码差异对照，后续确认集成版稳定并获用户批准后再行清理。
- **复核触发条件**：
  - 集成版通过本地 `scripts/ui-integrated-audit.mjs` 审计与实机 Tauri 窗口签收后，询问用户是否删除临时 worktree 与分支。

### `D-006` · 内置扩展与单向升级

- 独立的 `aph-rules` 包定义内置客户端、参数策略和纯校验。桌面包保留系统能力、进程所有权与更新助手。扩展随主程序编译发布。
- 业务配置启用 v3 目录，升级成功后不再写旧格式，也不支持降级。设置保存失败时，只恢复本次操作改变的运行状态。
- 本决策更新 D-002 的写入规则。外观键改为 `agentproxyhub:appearance:v3`，仅在新键缺失时读取 v1。首次挂载保留无法解析的数据，明确编辑后才允许覆盖。
- 四套布局、默认预设及 D-004 的 640 像素断点保持不变。版本号与正式发布单独处理。

# AgentProxyHub

[![Latest Release](https://img.shields.io/github/v/release/UDisLying/AgentProxyHub?style=flat-square)](https://github.com/UDisLying/AgentProxyHub/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078D6?style=flat-square)](#快速上手)
[![Stack](https://img.shields.io/badge/Tauri%20v2-Rust%20%2B%20React-24C8DB?style=flat-square)](#从源码构建)
[![License: MIT](https://img.shields.io/badge/license-MIT-emerald?style=flat-square)](LICENSE)

> **面向 Windows 本地 AI Agent（Antigravity、Claude Desktop、Codex UWP、Gemini Desktop、Chrome / AI CLI）的轻量级进程级代理管理器。**  
> **不开 TUN、无需管理员权限、不修改 Windows 系统代理**，只把你指定的 AI 工具精准接入本地 `mihomo` 代理链路，不影响宿主机日常直连、公司内网、WSL2 与 Tailscale。

[下载最新版安装包 (GitHub Releases)](https://github.com/UDisLying/AgentProxyHub/releases/latest) · [项目介绍页 (udislying.com)](https://udislying.com/zh/projects/agent-proxy-hub) · [反馈问题](https://github.com/UDisLying/AgentProxyHub/issues)

---

## 为什么做 AgentProxyHub

在 Windows 上同时使用多个 AI 桌面端、UWP 应用与命令行工具时，传统全局代理通常有三类痛点：

- **TUN / 系统代理污染面大**：一开全局代理，公司内网、Docker / WSL2、Tailscale、国内开发镜像与普通办公软件全受牵连。
- **不同 AI 客户端代理机制割裂**：Chromium/Electron 系、UWP/Store 打包应用（如 Codex）、拒绝 `--proxy-server` 参数的应用（如 Gemini Desktop）、以及需要原生账号登录与沙箱保护的 Chrome，单一注入方案很难全部兼容。
- **自动测速假阳性**：普通 `gstatic/generate_204` 测速无法识别“通用能通、但对 `gemini.google.com` 超时黑洞”的上游节点，导致反复断连。

AgentProxyHub 将 **本地受控 `mihomo` 内核** 与 **按应用分型的进程级代理调度（`ProxyLane` / 原生浏览器参数 / UWP AUMID 激活）** 封装为一个独立桌面应用，把代理边界严格收敛到受控进程树内。

---

## 架构总览

代码按内置客户端规则、应用用例和系统适配器组织。参见[目录与扩展指南](docs/architecture.md)和[分阶段验收记录](docs/refactor-validation.md)。

```mermaid
flowchart LR
    UI["AgentProxyHub\n(Tauri v2 · Rust + React)"]
    CORE["mihomo 内核\n混合代理 127.0.0.1:10818\n随机高位控制端口 (避让 9090)"]
    PL["ProxyLane64 共享宿主\n(SILENT_BREAKAWAY_OK)"]

    UI -->|"守护自愈 / 热重载 / 实时监控"| CORE
    UI -->|"按应用类型调度启动"| PL
    UI -->|"原生直启 (--proxy-server)"| CHROME["Chrome / Edge / Brave"]

    PL -->|"Hook 子进程 + SOCKS5"| APPS["Antigravity / Claude / Gemini\nCodex (UWP AUMID) / PowerShell"]

    CHROME -->|"HTTP/SOCKS5"| CORE
    APPS -->|"SOCKS5 + 远程 DNS"| CORE
    CORE -->|"私网 / WSL2 / Tailscale / 白名单"| DIRECT["DIRECT 直连"]
    CORE -->|"UDP/443 QUIC"| REJECT["REJECT (回退 TCP/HTTP2)"]
    CORE -->|"统一出口 Agent-Select\n(Agent-Auto 按 Gemini 探测)"| SUB["订阅节点"]
```

---

## 核心特性

- **零侵入系统环境**：`TUN` 默认关闭，不修改 Windows 系统代理，仅监听回环地址 `127.0.0.1:10818`（支持自定义并持久化）；控制接口自动分配本机空闲高位端口，避免与本机已有 Clash / Mihomo 默认 `9090` 冲突。
- **统一出口 IP 的 Gemini 感知自动选路**：`Agent-Auto` 主动以 `https://gemini.google.com/robots.txt`（`expected-status: 200`、`lazy: false`）测速，自动淘汰对 Gemini 黑洞的上游节点，同时保持 `accounts.google.com`、`www.google.com` 与 `gemini.google.com` 共用同一出口 IP，避免触发 Google 跨子域名 IP 不一致风控（`/sorry/index`）。
- **双维度节点测速与链路自检**：节点页同时展示 **通用延迟（`gstatic`）** 与 **Gemini 延迟**；内核页一键「链路自检」验证 `本地 SOCKS5 握手 → 当前生效节点 → 通用 & Gemini 双探测`。
- **双模式分流与完整私网保护**：内置放行私网段（含 WSL2 / Docker `172.16.0.0/12`、Tailscale `100.64.0.0/10`、IPv6 私网及 `.local`/`.lan`/`.internal`），支持在 **全局代理（仅内网与白名单直连）** 与 **绕过中国大陆域名与 IP** 之间切换，并支持自定义直连域名/网段。
- **防连坐生命周期保护**：
  - `ProxyLane` 宿主启用 `JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK`，管理器意外退出绝不强杀正在编辑的 IDE；
  - 停止应用优先发送 `WM_CLOSE` 优雅关闭；
  - 托盘「彻底退出」时若仍有托管应用在运行，提供「优雅关闭应用并退出」或「仅退出代理（保留应用）」二选一确认；
  - `mihomo` 意外退出时后台看门狗按指数退避自动拉起并恢复原端口与记忆节点。

---

## 应用兼容策略

| 目标应用 | 启动与代理方式 | 关键适配细节 |
| :--- | :--- | :--- |
| **Antigravity / Claude / VS Code 等 Electron 应用** | `ProxyLane` 共享宿主 + `--proxy-server` | 自动代理子进程树（覆盖语言服务器与终端子命令），并清理遗留系统 `ALL_PROXY` 干扰 |
| **Gemini Desktop** | `ProxyLane` 共享宿主 + `--disable-quic` | 不注入 Gemini 拒绝的 `--proxy-server` 参数；配合 `UDP/443 REJECT` 规避 QUIC 超时 |
| **Codex Desktop (UWP / Store)** | `ProxyLane --packaged --run <AUMID>` | 自动解析 AppX Manifest 与 `AUMID`，内置一键添加 UWP 回环豁免辅助 |
| **Chrome / Edge / Brave** | 原生直启（`--proxy-server` + `--disable-quic`） | 避免 DLL 注入破坏新版 Chrome 沙箱与 App-Bound Encryption 登录；可选开启独立 `--user-data-dir` 与直连浏览器多开共存 |
| **AI CLI 终端 (PowerShell / wt)** | `ProxyLane` + 环境变量注入 | 允许同时多开多个独立代理终端窗口 |

---

## 快速上手

### 1. 下载安装（推荐普通用户）

1. 前往 [GitHub Releases](https://github.com/UDisLying/AgentProxyHub/releases/latest) 下载 `AgentProxyHub_<version>_x64-setup.exe` 与同名 `.sha256` 校验文件。
2. （可选）在 PowerShell 中校验安装包完整性：
   ```powershell
   Get-FileHash .\AgentProxyHub_2.1.2_x64-setup.exe -Algorithm SHA256
   Get-Content .\AgentProxyHub_2.1.2_x64-setup.exe.sha256
   ```
3. 运行安装程序（内置已校验 SHA-256 的 `mihomo` 与 `ProxyLane` 组件，无需额外下载内核）。

### 2. 三步启用

1. 打开 **节点** 页，粘贴你的 Mihomo / Clash 订阅链接并点击 **保存订阅**。
2. 在 **内核** 页点击 **启动内核**，可点 **链路自检** 确认通用链路与 Gemini 链路均畅通。
3. 在 **应用** 页自动扫描本机已安装的 AI Agent（或手动添加 `.exe` / UWP 应用），点击 **代理启动** 即可在实时监控中看到该应用的代理命中连接数。

> 首次启动会将旧配置单向导入 `%APPDATA%\AgentProxyHub\v3\config\`。运行时生成的 `config.yaml` 位于 `v3\runtime\`。迁移完成后只写新格式，**不支持回退到旧版本**。如启动时提示修复，请检查提示中的文件和目录权限后重试，避免用旧文件覆盖当前配置。

---

## 从源码构建

环境要求：Windows 10/11 x64、Node.js 20.19+ 或 22.12+、Rust MSVC 工具链、Visual Studio C++ Build Tools 与 WebView2。

1. 安装依赖：
   ```powershell
   npm ci
   ```
2. 按 [src-tauri/binaries/README.md](src-tauri/binaries/README.md) 放置对应版本与 SHA-256 的 `mihomo` 和 `ProxyLane` Windows x64 二进制。
3. 常用开发与验证命令：
   ```powershell
   # 开发模式启动
   npm run tauri -- dev

   # 前端类型检查与构建
   npm run build

   # 前端订阅与 IPC 注册检查
   node --test scripts/test-stores.mjs
   node scripts/check-ipc.mjs

   # 纯规则测试与整个工作区
   cargo test --locked --manifest-path src-tauri/Cargo.toml -p aph-rules
   cargo test --workspace --locked --manifest-path src-tauri/Cargo.toml

   # 首次发版前初始化应用内更新签名密钥（仅需执行一次，私钥严禁入库）
   ./scripts/release.ps1 -InitSigningKey

   # 构建带 sidecar、数字签名与 latest.json 的 Windows x64 NSIS 安装包
   ./scripts/release.ps1
   ```

### 应用内更新与发布说明

- 应用内置基于 `tauri-plugin-updater` 的应用内更新机制：启动 15 秒后每 24 小时静默检查一次（可在 **内核** 页关闭或手动点击 **检查更新**，托盘菜单亦提供入口）。
- 检查与下载优先复用运行中的本地 `mihomo` 混合代理，失败或内核未启动时自动回退直连；安装包必须通过硬编码公钥的 Minisign（Ed25519）验签后才会以 NSIS `passive` 模式原地覆盖升级，重启后自动恢复原代理内核。
- 首次发版请执行 `./scripts/release.ps1 -InitSigningKey`，将输出公钥填入 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`，并离线备份私钥；发版时同步更新 `package.json`、`package-lock.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock` 与 `src-tauri/tauri.conf.json` 后运行 `./scripts/release.ps1 -Publish`（若私钥设置了口令，请先设置 `$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD`）。

---

## 安全与隐私说明

- 代理混合端口与内部控制接口均绑定 `127.0.0.1`，不向局域网暴露；控制接口使用每次启动随机生成的 256-bit Bearer Secret。
- 监控页与错误提示会对订阅 URL、凭据与敏感查询参数自动脱敏。
- 本地运行数据保存在用户目录 `%APPDATA%\AgentProxyHub\`，不上传任何遥测数据。

---

## 开源协议与致谢

- 本项目自身源代码采用 [MIT License](LICENSE) 开源。
- 预构建 Windows 安装包以独立外部可执行文件形式随附以下上游组件（详见 [src-tauri/licenses/THIRD-PARTY-NOTICES.txt](src-tauri/licenses/THIRD-PARTY-NOTICES.txt)）：
  - [MetaCubeX/mihomo](https://github.com/MetaCubeX/mihomo)（GPL-3.0）
  - [threatexpert/ProxyLane](https://github.com/threatexpert/ProxyLane)（MIT）

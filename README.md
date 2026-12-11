# AgentProxyHub

Windows 桌面端的本地 AI Agent 代理管理器。支持 Agent 受控代理启动、mihomo 内核守护与自愈、单订阅管理、节点测速/记忆和热切换。混合代理端口默认监听 `127.0.0.1:10818`（支持自定义并持久化），控制接口自动绑定本机空闲高位回环端口（彻底避免与本机 Clash / Mihomo 默认的 `9090` 冲突）。TUN 关闭，主应用无需管理员权限，也不修改 Windows 系统代理。

## 开发

环境需要 Node.js 20.19+ 或 22.12+、Rust MSVC 工具链、Visual Studio C++ Build Tools 和 WebView2。Tauri CLI 随 npm 依赖安装。

1. 运行 `npm ci`。
2. 按 [sidecar 说明](src-tauri/binaries/README.md) 放置 mihomo 和 ProxyLane 的 Windows x64 二进制。
3. 运行 `npm run tauri -- dev`，可在 **内核** 页点击 **启动内核**，或在 **应用** 页直接点击任一应用的 **代理启动**（按需自动拉起内核）。

## 内核、分流与常驻设置

应用级配置独立保存在 `%APPDATA%\AgentProxyHub\settings.json`（旧版 `config.yaml` 中的订阅链接会在首次升级时自动迁移）：

- **端口与链路自检**：可在 **内核** 页修改混合代理端口并点击 **链路自检** 验证 `本地 SOCKS5 端口 → 当前生效节点 → 外网探测` 全链路连通性。
- **双模式分流与直连白名单**：
  - 内置放行全部私网段（含 WSL2/Docker `172.16.0.0/12`、Tailscale `100.64.0.0/10`、IPv6 内网及 `.local`/`.lan`/`.internal`），采用无污染 DNS 与 HTTP/TLS Sniffer，内核重启不会污染已打开应用的 DNS 缓存。
  - 支持在 **全局代理（仅内网与白名单直连）** 与 **绕过中国大陆域名与 IP**（内置离线开发镜像规则 + 本地种子 `rule-providers`）之间切换，并可按行配置自定义直连域名或 IP 段。
- **守护自愈与自启**：内核运行期若意外退出，后台看门狗会自动按指数退避重启并恢复原混合端口与选中节点；可选开启 **开机静默自启到系统托盘** 与 **打开软件时自动启动代理内核**（默认均关闭）。

## 订阅与节点

在 **节点** 页粘贴 Mihomo 订阅链接并点击 **保存订阅**。内核运行时会立即热重载，停止时则等下次启动加载。手动切换具体节点或切回 **Agent-Auto** 后，所选节点会自动持久化并在下次启动或热重载后恢复。

## Agent 控制台与生命周期保护

配置保存在 `%APPDATA%\AgentProxyHub\agents.json`，所有受控应用共享单一 `ProxyLane` 宿主（自动开启子进程代理以覆盖 Electron 网络服务与 CLI 子命令）：

- **浏览器独立配置共存**：Chrome / Edge / Brave 默认启用独立 `--user-data-dir`（位于 `%APPDATA%\AgentProxyHub\browser-profiles\<id>`），无需关闭日常直连浏览器即可同时多开受控代理浏览器。
- **单实例冲突接管**：单实例桌面应用若已有非托管进程在运行，点击启动会弹窗支持一键发送 `WM_CLOSE` 优雅关闭旧实例并由代理重启。
- **UWP 原生打包注入**：UWP / Microsoft Store 应用自动解析 `AUMID` 并通过 `ProxyLane --packaged --run <AUMID>` 激活注入，可配合 **添加 UWP 回环豁免** 使用。
- **实时代理命中状态**：运行中的应用卡片实时关联进程树连接流，展示 **代理已命中 · 活跃 / 累计连接数**。
- **防连坐与安全退出**：`ProxyLane` 宿主启用 `JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK`，管理器意外崩溃绝不强杀用户正在编辑的 IDE；停止应用优先发送 `WM_CLOSE` 优雅关闭；点击托盘 **彻底退出** 若仍有托管应用在跑，会弹窗供用户选择「优雅关闭应用并退出」或「仅退出代理（保留应用）」。二次双击桌面图标会自动唤醒托盘中的已有主窗口。

## 验证与打包

- `npm run build` 检查 TypeScript 并构建前端生产资源。
- `cargo test --manifest-path src-tauri/Cargo.toml` 运行 Rust 单元测试。
- `npm run tauri -- build --debug --no-bundle` 构建可独立运行的调试程序。
- `npm run tauri -- build --config src-tauri/tauri.bundle.conf.json` 构建带 mihomo 和 ProxyLane 的 Windows x64 安装包。

## GitHub 发布

按 [sidecar 说明](src-tauri/binaries/README.md) 准备二进制。在 Windows PowerShell 运行 `./scripts/release.ps1` 构建 Windows x64 NSIS 安装包和 `.sha256` 校验文件；发版时同步更新 `package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` 及锁文件后执行 `./scripts/release.ps1 -Publish`。

# AgentProxyHub

Windows 桌面端的本地 AI Agent 代理管理器。应用支持 Agent 代理启动、mihomo 启停、JMS 订阅更新、节点测速和热切换。代理监听 `127.0.0.1:10808`，控制接口监听 `127.0.0.1:9090`。TUN 关闭，主应用无需管理员权限或 Windows 系统代理配置。

## 开发

环境需要 Node.js 20.19+ 或 22.12+、Rust MSVC 工具链、Visual Studio C++ Build Tools 和 WebView2。Tauri CLI 随 npm 依赖安装。

1. 运行 `npm ci`。
2. 按 [sidecar 说明](src-tauri/binaries/README.md) 放置 mihomo 和 ProxyLane 的 Windows x64 二进制。
3. 运行 `npm run tauri -- dev`，在应用里点击 **启动内核**。如果端口已被占用，启动会提示端口号。

## JMS 订阅与节点

在 **节点** 中粘贴 JMS 的 Mihomo 订阅链接并点击 **保存订阅**。内核运行时会立即热重载，内核停止时则等下次启动再加载。链接保存在 `%APPDATA%\AgentProxyHub\config.yaml`，输入框会遮盖内容。

**更新订阅** 重新下载节点列表，**全部测速** 通过 mihomo 测量各节点访问 `https://www.gstatic.com/generate_204` 的延迟。选择具体节点可以手动切换，选择 **Agent-Auto** 可以恢复自动选择。切换后的新连接使用新节点，已经建立的连接沿用原节点。

mihomo v1.19.34 会在重新加载同名 provider 时关闭它的连接。内核启动时使用 `jms`，运行中重新保存订阅时使用新的 provider 名称，节点面板会自动跟随当前 provider。

控制接口使用启动时生成的令牌。未配置订阅时，配置中的私有网段按规则直连，其余请求由 `Agent-Select` 拒绝。

## Agent 控制台

在 **Agent** 页选择一个预置模板或新建配置，选取应用的 `.exe` 并逐项填写启动参数。配置保存在 `%APPDATA%\AgentProxyHub\agents.json`。mihomo 启动后点击 **代理启动**，ProxyLane 会使用本次启动的独立便携配置，通过本机 SOCKS5 转发和远程解析。**代理子进程** 控制是否为后代进程应用同一代理。**停止 Agent** 结束这次启动所托管的进程树。

打包应用可填写 Windows 的 `PackageFamilyName`，通过 **添加 UWP 回环豁免** 单独请求 Windows 管理员授权。EXE 启动与回环豁免是两个独立操作。Agent 运行状态只显示本次启动实际托管的进程。

## 监控与托盘

**监控** 页显示最近 60 秒的上传和下载速率、活动连接及最近 100 条 mihomo 日志。离开该页会停止订阅。日志在传入窗口前会隐藏 URL 和控制接口令牌。

关闭主窗口可将应用保留在 Windows 托盘，以便现有代理继续运行。左键点击托盘图标可恢复窗口。右键菜单可打开窗口、代理启动已配置的 Agent，或选择 **彻底退出** 停止托管的 Agent 进程树和 mihomo。通过托盘启动 Agent 时，应用会按需启动内核。

## 验证与打包

- `npm run build` 检查 TypeScript 并构建前端。
- `cargo test --manifest-path src-tauri/Cargo.toml` 运行配置生成测试。
- `npm run tauri -- build --debug --no-bundle` 构建可独立运行的调试程序。
- `npm run tauri -- build --config src-tauri/tauri.bundle.conf.json` 构建带 mihomo 和 ProxyLane 的 Windows x64 安装包。

在桌面窗口中启动内核后，记下界面显示的 mihomo PID。点击 **停止内核**，确认该 PID 已退出。再次启动后，在任务管理器的 **详细信息** 中结束 `agent-proxy-hub.exe`，确认新显示的 mihomo PID 也已退出。

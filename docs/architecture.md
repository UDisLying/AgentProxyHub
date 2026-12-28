# AgentProxyHub 目录与扩展指南

桌面程序继续使用 Tauri 2、React 和 Windows 进程管理。Cargo Workspace 位于 `src-tauri/`。桌面包 `agent-proxy-hub` 依赖纯 Rust 库 `aph-rules`，两个包共用一份锁文件。主程序和 `aph-updater` 仍由桌面包构建。

## 找到改动入口

| 变更 | React（相对 `src/`） | Rust（相对 `src-tauri/`） |
|---|---|---|
| 内置定义、同目标识别、启动参数 | `features/agents/` | `crates/aph-rules/src/agents/{catalog,import,launch}.rs` |
| 端口与直连规则 | `features/settings/useSettingsForm.ts` | `crates/aph-rules/src/settings.rs` |
| 窗口、导航、外观与退出确认 | `app/{App.tsx,appearance,shell,lifecycle}` | `src/desktop/{tray,events}.rs`、`src/application/lifecycle.rs` |
| 进程发现、启动与接管 | `features/agents/{api.ts,store.ts,ui/}` | `src/application/agents/`、`src/adapters/{windows,proxylane}/` |
| 内核、节点、监控 | `features/{core,nodes,overview,monitor}/` | `src/application/core/`、`src/application/monitor.rs`、`src/adapters/mihomo/` |
| 首启、迁移与保存设置 | `features/settings/` | `src/application/{bootstrap.rs,config.rs,settings/apply.rs}`、`src/adapters/storage/` |
| 更新与安装交接 | `features/updates/` | `src/application/updates/`、`src/adapters/updates/`、`src/update_handoff.rs`、`src/bin/aph_updater.rs` |

`src-tauri/src/lib.rs` 装配托管状态和命令。命令分组位于 `desktop/commands/`，业务动作在 `application/` 协调，文件、网络、注册表和进程调用归入 `adapters/`。桌面包内部仍共用部分类型和 Tauri 运行时。独立规则库没有桌面依赖，可单独测试。

## 增加内置客户端

1. 在 [catalog.rs](../src-tauri/crates/aph-rules/src/agents/catalog.rs) 的 `CLIENTS` 注册稳定的类型 ID、名称、程序文件名、`Probe`、`Behavior` 和可选的模板序号。检测列表和首次安装模板分别计算。新增探测项不会自动补回用户删除的实例。
2. 安装位置与现有 IDE 相同的应用使用 `Probe::Ide`。新安装机制在 [discovery.rs](../src-tauri/src/adapters/windows/discovery.rs) 增加探测逻辑。参照 `same_family_ide_only_needs_a_definition_and_fixture` 用临时路径测试。首启模板有变化时同步更新模板顺序测试。
3. 复用现有启动策略。需要新策略时，在 [launch.rs](../src-tauri/crates/aph-rules/src/agents/launch.rs) 为输入事实和输出计划补测试，再由桌面适配器执行。用户明确提供的参数优先。Chrome 首启模板默认隔离，手动和扫描导入保留各自选项。
4. 用扫描、导入和启动样本核实行为。内置扩展随程序构建，无外部插件加载器。应用实例 ID、单次启动的 `instanceId`、系统 PID 和冲突确认票据分别使用。

## 并发与失败处理

- 窗口和托盘通过同一个 `Launcher` 启动。取得配置写锁后重新读取实际端口，必要时拉起内核。退出开始后拒绝启动。接管票据最多有效五分钟，超时后再次确认，操作前复核目标路径、PID 与进程创建时间。退出观察只移除同一实例。
- 设置、客户端配置、节点选择、订阅与更新偏好的写入先取得 `application::config::lock()`，再取管理器内部锁。不要带着同步锁跨越 `await`。后台字段从最新快照更新，设置表单用 `expectedRevision` 防止旧编辑覆盖。
- 设置切换先检查端口，使用候选配置等待控制端和混合端口就绪，再协调已有宿主和自启动，最后提交 JSON。内核已停止时只保存下一次启动需要的配置。失败时按原状态恢复，恢复不完整返回 `recoveryRequired` 和可确认的实际端口。操作可能短暂中断连接。
- 返回的 `requiresRelaunch` 依据各实例的启动端口计算，排除用户显式覆盖代理参数的实例。此信息不能证明应用的实际流量路径。旧客户端由用户决定何时重启。
- 监控按内核 PID 切换。后端退役旧任务，前端忽略过期回调。连接流离线清空当前连接，保留 60 秒流量窗口和最近 100 条日志。应用列表与外壳共享一份运行快照，应用页挂载期间每两秒查询连接统计。
- 普通退出允许仅停止代理或关闭托管应用。安装前停机失败会取消交接。助手启动成功后才释放单实例锁。更新目标必须是严格更高的三段数字正式版本。缓存恢复、预约、立即安装、交接和助手都检查版本，保留下载验签与本地文件完整性检查。

## 配置与修复

以 `%APPDATA%\AgentProxyHub\` 为根目录。初次升级只读导入旧 JSON，缺少旧 `settings.json` 才检查旧 YAML。缺少应用文件时初始化模板，空数组保持为空。浏览器资料与更新记录沿用原路径。

| 路径 | 用途 |
|---|---|
| `v3/schema`、`.initialized-v3` | 格式版本和初始化完成标记 |
| `v3/config/{settings,agents}.json` | 用户设置、节点选择与应用配置，每份文件单独替换 |
| `v3/runtime/` | mihomo 配置与运行缓存、ProxyLane 运行目录 |
| `browser-profiles/` | 既有隔离浏览器资料 |
| `updates/`、`update-resume.json` | 安装包、交接结果和一次性恢复标记 |

同卷临时目录写入并回读后，整目录改名启用。若改名成功但标记缺失，启动时先验证现有 v3 再补标记。已启用的数据损坏时，修复对话框提供重试和退出选项。应按提示检查文件、格式与权限。升级后不再写旧配置，不支持降级或反向迁移。

前端外观独立保存在 `agentproxyhub:appearance:v3`。新键缺失时才读取 v1，初次挂载不会覆盖解析失败的文档。运行数据、完整订阅、控制端密钥和日志不应进入版本库。

## IPC 对照

基线 36 个命令全部保留，新增 `import_agents` 和 `browser_executables`。下表列出最终归属，涉及参数与结果变更的调用者须同步升级。

| 命令模块 | 注册名 | 契约要点 |
|---|---|---|
| core | `core_status`、`core_start`、`core_stop`、`test_proxy_chain` | 状态包含运行意图、启动中、停止中、存活 PID、端口与看门狗错误 |
| settings | `get_settings`、`save_settings` | 只返回脱敏设置。保存接收带版本的 patch，返回实际状态与待重启列表。错误含 code、message、actualPort |
| nodes | `has_subscription`、`save_subscription`、`list_nodes`、`update_jms`、`select_node`、`measure_node`、`measure_node_gemini` | 保留原订阅、节点和两类测速调用 |
| agents | `get_agents`、`save_agent`、`delete_agent`、`get_running_agents`、`get_running_agent_summaries`、`get_agent_icons`、`pick_agent_exe` | 运行快照新增 instanceId、launchPort、launchMode、proxyOverride |
| agents | `detect_agents`、`import_agents`、`browser_executables`、`list_uwp_apps`、`fix_uwp_loopback` | 扫描返回候选状态，导入时复查 selected 并保存用户选项 |
| agents | `launch_agent`、`relaunch_agent_takeover`、`kill_agent` | 启动返回 AgentStatus。接管使用 id、conflictId、force，失败返回结构化错误。停止需要 pid 与 instanceId |
| monitor | `start_monitor`、`stop_monitor` | 以 id 标识会话，MonitorEvent Channel 承载流量、连接与日志 |
| lifecycle | `confirm_app_exit` | gracefulCloseAll 或 proxyOnly |
| updates | `get_update_state`、`check_for_updates`、`download_update`、`install_downloaded_update`、`set_install_on_exit`、`skip_update_version`、`open_release_page` | 下载进度使用 UpdateProgressEvent Channel |

业务事件为 `core-changed`、`agent-started`、`agent-exited`、`exit-requested-with-agents`、`tray-open-update`、`update-state-changed`。其余未改造的命令沿用原字符串错误或无返回值约定。名称检查见 [check-ipc.mjs](../scripts/check-ipc.mjs)，行为测试与未覆盖项见[验收记录](refactor-validation.md)。

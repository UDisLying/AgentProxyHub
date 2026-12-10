# Sidecar

| 发行包 | 本目录的文件名 |
| --- | --- |
| [mihomo-windows-amd64-v1-v1.19.34.zip](https://github.com/MetaCubeX/mihomo/releases/download/v1.19.34/mihomo-windows-amd64-v1-v1.19.34.zip) | 将 `mihomo-windows-amd64-v1.exe` 存为 `mihomo-x86_64-pc-windows-msvc.exe` |
| [ProxyLane-1.6.0-Windows.zip](https://github.com/threatexpert/ProxyLane/releases/download/v1.6.0/ProxyLane-1.6.0-Windows.zip) | 将 `ProxyLane64.exe` 存为 `proxylane-x86_64-pc-windows-msvc.exe`，保留同版的 `ProxyLaneHook32.dll` 和 `ProxyLaneHook64.dll` |

发布脚本校验这四个文件的 SHA-256。更新随安装包分发的 sidecar 时，同步更新 `scripts/release.ps1` 和 `src-tauri/licenses/`。

Windows x64 安装包会把两个 EXE 安装为 `mihomo.exe` 和 `proxylane.exe`，并把 Hook DLL 放在同一目录。ARM64 开发构建使用原生 `ProxyLaneARM64.exe`，按 `proxylane-aarch64-pc-windows-msvc.exe` 命名，并额外放入同版的 `ProxyLaneHookARM64.dll`。

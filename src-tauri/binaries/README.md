# Sidecar

| 发行包 | 本目录的文件名 |
| --- | --- |
| [mihomo Windows x64](https://github.com/MetaCubeX/mihomo/releases) | `mihomo-x86_64-pc-windows-msvc.exe` |
| [ProxyLane v1.6.0 Windows x64](https://github.com/threatexpert/ProxyLane/releases/tag/v1.6.0) | 将 `ProxyLane64.exe` 存为 `proxylane-x86_64-pc-windows-msvc.exe`，保留同版的 `ProxyLaneHook32.dll` 和 `ProxyLaneHook64.dll` |

Windows x64 安装包会把两个 EXE 安装为 `mihomo.exe` 和 `proxylane.exe`，并把 Hook DLL 放在同一目录。ARM64 开发构建使用原生 `ProxyLaneARM64.exe`，按 `proxylane-aarch64-pc-windows-msvc.exe` 命名，并额外放入同版的 `ProxyLaneHookARM64.dll`。

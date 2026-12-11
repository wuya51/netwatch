# Netwatch 网络监控 · Windows 中文版

原生 GUI + TUI 的 Windows 中文网络诊断工具：实时连接、接口流量、抓包解码、拓扑、时间线和出站监控。

- 当前版本：**1.1.5**
- 作者：**wuya51**
- 基于 [matthart1983/netwatch](https://github.com/matthart1983/netwatch) 二次开发，MIT 许可
- 本仓库只保留 Windows 源码与中文界面

## 界面预览

| 仪表盘 | 网络拓扑 |
|---|---|
| ![仪表盘](docs/media/gui-dashboard.png) | ![网络拓扑](docs/media/gui-topology.png) |

| 数据包 | 出站（浅色主题） |
|---|---|
| ![数据包](docs/media/gui-packets.png) | ![出站](docs/media/gui-egress-light.png) |

## 下载

到 [Releases](https://github.com/wuya51/netwatch/releases) 下载对应版本安装包：

- `netwatch-gui.exe`：原生 Windows 图形窗口版（推荐）
- `netwatch.exe`：中文 TUI 终端版
- `SHA256.txt` / `SHA256-GUI.txt`：校验值

抓包需要 [Npcap](https://npcap.com/#download)。安装时不要勾选 “restrict to administrators”。

## 使用说明

完整中文说明见 [使用说明.md](使用说明.md)，包括启动方式、十个标签页、命令行模式、压测门槛和版本信息。

## 源码构建

```powershell
.\build-win.ps1     # 构建 netwatch.exe
.\build-gui.ps1     # 构建 netwatch-gui.exe
```

需要 Rust MSVC 工具链、Windows SDK 与 Npcap SDK。图标资源在 `resources/`。

## 许可

MIT。上游项目版权与署名见 [NOTICE](NOTICE)。

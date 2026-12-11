# Netwatch 网络监控 · Windows 中文版

原生 GUI + TUI 的 Windows 中文网络诊断工具：实时连接、接口流量、抓包解码、拓扑、时间线和出站监控。

- 当前版本：**1.1.6**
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

到 [Releases](https://github.com/wuya51/netwatch/releases) 下载安装包：

- **`Netwatch-Setup-1.1.6.exe`**（推荐）：一键安装，自动配置 VC++ 运行库与 Npcap 抓包驱动，创建桌面快捷方式和开始菜单项
- `SHA256-Setup.txt`：安装包校验值

安装包使用 NSIS 制作，源码见 `installer/netwatch-setup.nsi`。Npcap 免费版需在安装过程中弹出的向导里点「安装」，无法完全静默。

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

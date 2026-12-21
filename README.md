# EasyTier Pro

[English](README_EN.md) · [安装](docs/PRO_INSTALL.md) · [参与维护](CONTRIBUTING.md) · [维护路线图](docs/ROADMAP.md) · [全部文档](docs/README.md)

[![Pro packages](https://github.com/yinpengfei/easytier-pro/actions/workflows/pro-release.yml/badge.svg)](https://github.com/yinpengfei/easytier-pro/actions/workflows/pro-release.yml)
[![Release](https://img.shields.io/github/v/release/yinpengfei/easytier-pro)](https://github.com/yinpengfei/easytier-pro/releases)

基于 [EasyTier](https://github.com/EasyTier/EasyTier) 的社区二次开发分支，面向多节点组网的集中管理、链路策略和批量运维。
本仓库是独立维护的 Pro 分支，不是上游官方发行版。欢迎通过复现问题、补测试、改文档和提交 PR 一起维护。

## 做了什么

| 能力 | 说明 |
| --- | --- |
| 设备总览 | 虚拟 IP、公网 IP、NAT 类型、备注、标签、流量和实例状态 |
| 网络模板 | 统一组网参数，为新设备分配模板和虚拟 IP |
| 链路策略 | 默认选路、质量优先、按顺序指定中转节点，以及失败回退 |
| 中继白名单 | 根据受保护规则生成允许中继的源、目的地址集合 |
| 策略热更新 | 仅修改策略或白名单时保留实例、TUN 和监听端口 |
| 批量安装 | 从 Windows 通过 SSH 逐台安装 Linux 节点，支持离线包、备份和失败回滚 |

基础版本来自 EasyTier 2.6.4，上游基点为 `8428a89d2dabc94c97d370ec607c6ca142473626`。
当前 Pro 包的程序版本可能仍显示 `2.6.4`，请同时提供 Release 标签和包内 `BUILD_COMMIT`，不要只凭版本号判断是否包含某次修复。

## 下载与安装

从本仓库的 [Releases](https://github.com/yinpengfei/easytier-pro/releases) 下载。
Pro 发布流程构建 **Linux x86_64 / ARM64、Windows x86_64 和 macOS Apple Silicon** 的核心与 CLI。macOS 安装与开机启动说明见 [安装指南](docs/PRO_INSTALL.md#macos-apple-silicon)。
PowerShell 脚本是 Linux 节点的批量安装控制端。

已有 Linux 节点升级：

```sh
curl -fL https://raw.githubusercontent.com/yinpengfei/easytier-pro/main/script/install-pro.sh -o install-pro.sh
sudo sh install-pro.sh --check
sudo sh install-pro.sh --version pro-v2.6.4-1
```

全新托管节点通过参数指定控制台，不写死服务地址：

```sh
sudo sh install-pro.sh --version pro-v2.6.4-1 \
  --web-url 'wss://controller.example/ws/user' --hostname node-01
```

新节点注册到控制台后，还需分配网络模板和虚拟 IP。已有节点沿用原来的服务参数和配置。
十多台机器批量安装、CSV 清单格式、SSH 要求和离线包使用见 [安装指南](docs/PRO_INSTALL.md)。
本分支使用 `install-pro.sh` / `install-pro-fleet.ps1`；保留的上游 `script/install.sh`、`install.ps1`、`install.cmd` 仍指向官方原版。

## WebUI 与兼容性

WebUI 位于 `easytier-web`，可构建为内嵌前端的独立程序，由 systemd 等管理。
当前 Pro Release 没有专用 WebUI Docker 镜像；自行构建方式见 [开发指南](docs/DEVELOPMENT.md)。

- 原版节点可参与基础组网，但不会执行新增的 Pro 路由策略。
- 指定路径需要源、目标和中转节点支持 Pro 策略、收到配置，且相邻跳点已建立连接。
- `best_quality` 不是强制经由 `via` 的路径模式。
- 白名单是允许地址的集合，不是逐对源/目的 ACL；空名单表示不施加该限制。详见 [策略说明](PRO_README.md)。

## 当前状态

| 范围 | 状态 |
| --- | --- |
| Linux x86_64 / ARM64 包 | `pro-v2.6.4-1` 已由 GitHub Actions 构建并发布 |
| Pro 核心与 Web 针对性测试 | 有历史通过记录，见 [验证范围与对应源码](docs/PRO_VERIFICATION.md) |
| 安装器 | 8 项隔离测试覆盖配置保留、校验、回滚和重复安装 |
| 完整 TUN/真实停机回退/未授权中继验证 | 尚未完成完整端到端验收 |
| 实例级自动恢复 | 存在已确认的恢复盲区，列为 [优先维护项](docs/ROADMAP.md) |

CI 绿色不代表所有网络场景均已验证。上传源码、发布安装包、升级线上节点是三个独立步骤。

## 一起维护

可以从以下工作开始：

- **Rust**：实例停止后的识别与恢复、配置下发失败处理、有序路径及回退测试。
- **Vue / TypeScript**：总览真实状态、配置下发结果反馈、模板和表单校验。
- **运维与测试**：不同系统的安装验证、独立维护通道下的停机回退测试、复现脚本。
- **文档**：修正命令、补充可复现示例、英文翻译和已验证的平台记录。

先看 [贡献指南](CONTRIBUTING.md) 和 [路线图](docs/ROADMAP.md)，然后在
[Issues](https://github.com/yinpengfei/easytier-pro/issues) 提交复现或认领任务。
PR 请描述实际问题、修改后行为和已执行的检查，明确哪些验证尚未完成。
发布、合并及生产部署由仓库维护者决定；提交 PR 不需要生产服务器访问权限。

## 上游与许可

保留上游 [英文说明](README_UPSTREAM.md)、[中文说明](README_UPSTREAM_CN.md) 及贡献指南。
本分支遵循仓库 [LICENSE](LICENSE) 和各目录现有许可，保留原作者署名及许可证文件。
基础组网功能和通用修复可以在确认复现边界后向上游反馈；Pro 管理、策略和安装问题请先在本仓库讨论。

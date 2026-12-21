# 一键安装与批量升级

脚本管理 Linux 节点的 Pro 核心和 CLI，支持 x86_64、ARM64，以及 systemd、OpenRC、OpenWrt procd。
Web 控制台程序和数据库不在节点安装脚本的替换范围内。
其他 CPU（例如部分 OpenWrt 的 MIPS/ARMv7）会在修改前报告不支持，需要为对应架构另外构建包。

## 十多台机器，从 Windows 批量执行

在同一个目录准备：

```text
install-all.ps1
install-pro-fleet.ps1
install-pro.sh
nodes.csv
packages/                         # 可选：离线包；存在时不依赖节点访问 GitHub
  easytier-pro-linux-x86_64.tar.gz
  easytier-pro-linux-x86_64.tar.gz.sha256
  easytier-pro-linux-aarch64.tar.gz
  easytier-pro-linux-aarch64.tar.gz.sha256
```

三个脚本均位于仓库的 `script/` 目录。将 `pro-nodes.example.csv` 复制为 `nodes.csv`，填写每台机器。
新节点的控制台地址作为参数传入，不写死在脚本中；已有节点沿用原来的服务参数。

先检查整份清单（不替换程序、不重启服务）：

```powershell
powershell -ExecutionPolicy Bypass -File .\install-all.ps1 -Check -ContinueOnError
```

清单确认无误后，一条命令逐台安装/升级：

```powershell
powershell -ExecutionPolicy Bypass -File .\install-all.ps1 -WebUrl 'wss://controller.example/ws/user'
```

只升级已有节点时，可以不传 `-WebUrl`。它不会覆盖已有服务中的控制台地址、主机名、
配置文件或 Web 数据库。新机器必须传入控制台地址；也可以在 CSV 的 `WebUrl` 列单独指定。
新机器启动的是托管客户端，仍需在控制台为其分配网络模板和虚拟 IP，才能开始组网。
命令执行成功只代表安装及本地服务检查通过，不代表控制台可达或所有节点之间已连通。

CSV 字段：

| 列 | 含义 |
| --- | --- |
| `Name` | 日志里显示的设备名 |
| `Host` | SSH 主机地址或本机 `~/.ssh/config` 中的别名 |
| `User` / `Port` | 留空沿用 SSH 配置，否则覆盖 |
| `Service` | 已有服务名；留空自动检测，新机器必须留空 |
| `BinDir` | 程序目录；通常留空自动检测 |
| `HostName` | 新节点向控制台报告的名称；已有节点不改变 |
| `WebUrl` | 该新节点专用控制台地址；留空使用全局 `-WebUrl` |
| `ProxyJump` | 可选 SSH 跳板，如 `admin@jump.example.com:22` |
| `HostKeyAlias` | 可选的现有 known_hosts 主机标识；非默认端口可用 `[host]:318` 等形式 |

执行机需要 OpenSSH 的 `ssh`、`scp`，无需在各节点安装编译工具。
使用 SSH 密钥认证；非 root 用户需要可用的 `sudo -n`。首次连接新主机应先手动 SSH，
核验主机密钥并写入 known_hosts。脚本不会关闭主机密钥检查，也不收集密码或私钥。

默认遇到第一台失败即停止，结果保存在清单旁的 `install-results-*.csv`。
如需继续处理其他节点，传 `-ContinueOnError`。不要同时对同一批节点运行多个安装任务。
优先使用公网或其他独立维护入口；如果 SSH 自身依赖正在升级的 EasyTier 链路，重启时连接可能中断。

## 单台 Linux

从源码仓库下载脚本，在已有节点升级：

```sh
curl -fL https://raw.githubusercontent.com/yinpengfei/easytier-pro/main/script/install-pro.sh -o install-pro.sh
sudo sh install-pro.sh --check
sudo sh install-pro.sh --version pro-v2.6.4-1
```

安装全新托管节点：

```sh
sudo sh install-pro.sh --version pro-v2.6.4-1 \
  --web-url 'wss://controller.example/ws/user' --hostname node-01
```

使用已经下载的包（不会访问 GitHub）：

```sh
sudo sh install-pro.sh --package-dir ./packages
```

可以用 `--service easytier@default` 选择已有服务，或用 `--bin-dir /opt/easytier` 指定程序目录。
已有服务处于停止状态时保持停止；若服务状态与实际存活进程矛盾，脚本会拒绝升级，
应先修正服务管理器/PID 文件，避免启动重复进程。
核心和 CLI 都与目标包一致时，重复执行会跳过替换和重启，保留当前服务状态。

## macOS Apple Silicon

从 [Releases](https://github.com/yinpengfei/easytier-pro/releases) 选择包含
`easytier-pro-macos-aarch64.tar.gz` 的版本。下面以 `macos-v3-1` 为例，
可将 `RELEASE_TAG` 改为所需版本。此包提供核心与 CLI，支持 M 系列芯片。

```bash
RELEASE_TAG='macos-v3-1'
WORK_DIR="$(mktemp -d)"
cd "$WORK_DIR" || exit 1

BASE_URL="https://github.com/yinpengfei/easytier-pro/releases/download/$RELEASE_TAG"
curl -fLO "$BASE_URL/easytier-pro-macos-aarch64.tar.gz"
curl -fLO "$BASE_URL/easytier-pro-macos-aarch64.tar.gz.sha256"
shasum -a 256 -c easytier-pro-macos-aarch64.tar.gz.sha256 || exit 1
tar -xzf easytier-pro-macos-aarch64.tar.gz

sudo install -d /usr/local/lib/easytier-pro
sudo install -m 755 easytier-core easytier-cli /usr/local/lib/easytier-pro/
```

注册系统服务时，将控制台地址替换为自己的地址：

```bash
sudo /usr/local/lib/easytier-pro/easytier-cli \
  service --name com.easytier.pro install \
  --core-path /usr/local/lib/easytier-pro/easytier-core \
  --service-work-dir /usr/local/lib/easytier-pro \
  -- -w 'wss://controller.example/ws/user' \
  --hostname "$(hostname -s)" \
  --disable-env-parsing
```

服务注册后立即启动，系统开机时由 `launchd` 自动加载，异常退出时自动重启。
新设备上线后还需在控制台分配网络模板和虚拟 IP。

```bash
# 查看服务状态
sudo /usr/local/lib/easytier-pro/easytier-cli service --name com.easytier.pro status

# 查看节点和实际路径
/usr/local/lib/easytier-pro/easytier-cli peer
/usr/local/lib/easytier-pro/easytier-cli route trace 172.30.12.3

# 停止、启动或卸载系统服务
sudo /usr/local/lib/easytier-pro/easytier-cli service --name com.easytier.pro stop
sudo /usr/local/lib/easytier-pro/easytier-cli service --name com.easytier.pro start
sudo /usr/local/lib/easytier-pro/easytier-cli service --name com.easytier.pro uninstall
```

Apple Silicon GitHub Actions 已检查服务注册、运行和异常重启；真实设备重启、
与控制台入网及实际网络路径仍应在目标 Mac 上检查。

## 备份、健康检查与回滚

替换前验证 SHA-256、压缩包成员以及程序能否在本机执行。拒绝路径穿越和归档中的链接。
备份默认保存在 `/var/lib/easytier-pro-installer/backups/<时间>-<PID>/`，仅 root 可读。
其中包含旧核心、旧 CLI（若原本存在）及服务定义快照。已有配置和数据库不会被写入。

安装器按顺序停止旧服务、原子替换程序并启动，检查服务状态及此前的 TUN 地址是否恢复。
失败时尝试恢复旧程序和原运行状态；若回滚本身失败，会明确输出备份路径。
安装后仍应确认控制台在线状态和实际网络连通性。

## 自动构建与包来源

`.github/workflows/pro-release.yml` 为 Linux x86_64/ARM64、Windows x86_64 和 macOS Apple Silicon 构建核心与 CLI。
推送 `pro-v*` 标签会构建并发布带 SHA-256 的 Release 包；手动运行只生成 Actions artifacts。
需要仓库允许 GitHub Actions 运行。安装脚本不会退回下载 EasyTier 官方原版。
若 Release 尚未生成，可使用离线包目录；未找到目标包时会在替换程序前失败。

源代码中的脚本和示例清单不包含真实控制台地址、网络密钥、SSH 密钥或实际节点清单。

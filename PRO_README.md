# EasyTier Pro 二次开发

[项目首页](README.md) · [开发与测试](docs/DEVELOPMENT.md) · [架构](docs/ARCHITECTURE.md) · [参与维护](CONTRIBUTING.md)

基于上游 EasyTier `8428a89d2dabc94c97d370ec607c6ca142473626`（2.6.4）。
上游使用说明和许可证保持在原有 README、LICENSE 文件中。

## 功能

- 设备总览：虚拟 IP、公网 IP、NAT 类型、备注、标签、流量和实例运行状态。
- 网络模板：统一配置网络名称、密钥、监听地址和默认行为，为设备分配虚拟 IP 后入网。
- 链路策略：默认选路、质量优先、按顺序指定中转节点，并支持链路失败回退。
- 中继白名单：从启用策略的源、目标地址生成中继许可地址集合。
- 策略和白名单通过管理 RPC 热更新，避免重建实例导致网卡和监听端口中断。

## 使用中继白名单

在 Web 控制台打开“链路策略”，编辑规则，填写中转节点并启用“中继节点防蹭白名单”。
保存后，服务端将所有启用且受保护的相关规则的源、目标地址合并去重，
下发至对应中继；设备总览的“白名单(N)”显示地址条目数。

白名单非空时，转发业务数据的原始源和目的地址都必须匹配名单。
它不限制访问中继节点自身，也不是逐条源/目的配对的访问控制规则：名单中的任意两端都可能获准中继。
空名单表示不施加此项限制；`disable_relay_data` 则是独立的禁止中继业务流量开关。
服务端会重新生成白名单，托管实例应通过链路策略维护，而不是手动修改下发配置。
多条策略共享中继时，仅关闭其中一条的保护开关不等于开放该中继，其他受保护规则仍可能使名单非空。

指定路径需要源节点、目标节点及各中转节点运行支持策略的 Pro 核心，接收相应策略，
且相邻跳点已建立连接。原版节点可以参与基础组网，但不会执行新增的 Pro 选路规则。
`best_quality` 不是强制使用 `via` 的指定路径模式。

## 构建

工具链版本见 `rust-toolchain.toml`。准备 Rust、Protobuf 编译器以及平台所需的构建依赖。
前端使用 Node.js 22 或更新的兼容版本以及 pnpm，以满足当前锁文件中的依赖要求。

在仓库根目录安装依赖并构建 Web 前端：

```sh
pnpm install --frozen-lockfile
pnpm --dir easytier-web/frontend build
```

构建核心、CLI 和嵌入前端的 Web 控制台：

```sh
cargo build --locked --release -p easytier --bin easytier-core --bin easytier-cli
cargo build --locked --release -p easytier-web --features embed
```

核心和 CLI 都属于 `easytier` 包。交叉编译需要额外安装目标和相应工具链；
Linux musl 构建在本次验证中使用 cargo-zigbuild 和 Zig。
Windows 用户可按本机 Visual Studio、Protobuf 安装位置调整 `build_win.bat`。

## 验证与部署

单台安装、Windows 批量安装、离线包及回滚说明见 [安装指南](docs/PRO_INSTALL.md)。

测试范围、结果与限制见 [Pro 验证记录](docs/PRO_VERIFICATION.md)。
生产配置、数据库、节点密钥、客户端分发包及完整运维日志保存在部署环境中，不随源码提交。
升级时保留数据库和原配置，并备份运行中的可执行文件。

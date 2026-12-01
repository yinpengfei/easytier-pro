# 参与维护 EasyTier Pro

欢迎提交复现、测试、代码、安装兼容性记录和文档修正。English issues and PRs are welcome.
本指南针对 `yinpengfei/easytier-pro`；上游原指南保存在 [CONTRIBUTING_UPSTREAM.md](CONTRIBUTING_UPSTREAM.md) 和 [中文版](CONTRIBUTING_UPSTREAM_zh.md)。

## 选择工作

先查 [已有 Issues](https://github.com/yinpengfei/easytier-pro/issues) 与 [路线图](docs/ROADMAP.md)。
较大的行为变更先开 Issue，说明问题、涉及模块、预期行为和验证方法；认领已有任务时在 Issue 留言即可。
小型文档、拼写或明确的局部修正可以直接提交 PR。
路线图中的待办不代表功能已经实现，也不要求贡献者一次完成整个方向。

## 本地开发

1. Fork 本仓库并克隆自己的 fork，基于本仓库 `main` 创建工作分支。
2. 按 [开发指南](docs/DEVELOPMENT.md) 安装工具并完成相关模块的构建。
3. 在测试网络复现问题，做范围明确的修改，补能够发现该问题的检查。
4. 向本仓库 `main` 提交 PR，并说明结果与限制。

```sh
git clone https://github.com/YOUR_ACCOUNT/easytier-pro.git
cd easytier-pro
git remote add upstream https://github.com/yinpengfei/easytier-pro.git
git switch -c fix/instance-recovery
```

需要了解代码入口时看 [架构说明](docs/ARCHITECTURE.md)。无需申请生产 SSH、数据库或用户密钥来开始贡献。

## 修改约定

- 一次 PR 解决一个明确问题，避免混入依赖批量升级、全仓格式化或无关重构。
- 前后端字段变更同时核对 Rust DTO、TypeScript 类型、表单和持久化默认值。
- 路由或中继变更考虑正反向、有序跳点、未知统计、失败回退及原版混部。
- 生命周期变更检查端口释放、API 旧引用、停用实例、只读配置和并发更新。
- 不把“进程存活”“控制端在线”“网络实例运行”“业务可达”当作同一状态。
- 保留上游许可证及署名；新增依赖说明用途和许可。

## 验证要求

按改动选择必要检查，不需要为文档改动运行全量网络测试。

| 改动 | 至少说明的检查 |
| --- | --- |
| Markdown / Issue 模板 | 相对链接、命令准确性、YAML 表单结构 |
| Web 前端 | `pnpm --dir easytier-web/frontend build`；相关界面实际操作 |
| Web API / 下发 | `cargo check --locked -p easytier-web --features embed`；相关请求及持久化回归 |
| 核心选路 / 生命周期 | 对应 Rust 回归、原行为是否保留；需要 TUN 时说明执行环境 |
| 安装 / 发布 | 语法检查、隔离安装器测试、校验/备份/回滚与产物清单 |

具体命令见 [开发指南](docs/DEVELOPMENT.md)。PR 中列出实际执行的命令和结果。
环境不支持的检查写“未执行及原因”，不要将编译通过写成全场景测试通过。
需要修改运行实例的探针只用于测试节点，避免与其他配置写入同时进行。

## 反馈问题

使用 [Bug 表单](https://github.com/yinpengfei/easytier-pro/issues/new?template=bug_report.yml)，提供：

- Release 标签、`BUILD_COMMIT`、所有相关节点的 Pro/原版版本。
- 系统、架构、服务管理器、部署方式，以及简化后的网络拓扑。
- 最小复现步骤、预期/实际结果、带时区的发生时间。
- 经脱敏的错误行与相关策略。实例停止时区分服务状态和实例状态。

日志不要包含网络密钥、控制端 token、Cookie、SSH 私钥或完整生产数据库。
可用节点 A/B/C 和测试网段代替真实地址，并保持拓扑关系。
排查顺序见 [故障排查](docs/TROUBLESHOOTING.md)。

## PR 与发布

PR 标题描述问题或行为变化，正文按模板写明原因、实现、验证和兼容性。
标记可能需要重启、配置迁移或回滚的变化。维护者可能要求补复现或测试；范围大的工作可先开 Draft PR。
不要把自己的部署地址、真实清单、分发程序或本地缓存提交到源码仓库。

发布权限和生产部署由仓库维护者掌握。贡献者通常只需要提交代码和验证结果。
发布流程、标签及产物边界见 [维护手册](docs/MAINTENANCE.md)。

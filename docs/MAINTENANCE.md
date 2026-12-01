# 维护与发布手册

## 版本和来源

- 本分支的主开发分支为 `main`，上游基点及定位见 [首页](../README.md)。
- Pro 发布标签使用 `pro-v*`，如 `pro-v2.6.4-1`；已发布标签不应改指向其他提交。
- 程序内的基础版本号不能唯一标识 Pro 修复。记录标签、Git 提交、包内 `BUILD_COMMIT` 和 SHA-256。
- 源码合并、包构建、Release 发布和服务器升级分别记录，不互相替代。

## 合并 PR

1. 确认问题可理解、修改范围明确，涉及的代码与文档一致。
2. 查看实际测试结果和未执行项；对生命周期、路由及持久化变更重点检查失败路径。
3. 涉及上游继承代码时尽量保留清楚的补丁边界，便于后续同步。
4. 文档任务不要求跑完整网络测试；运行时变更不能只用文档或编译证明行为正确。

## Linux Pro 发布流程

工作流：[`.github/workflows/pro-release.yml`](../.github/workflows/pro-release.yml)。
手动运行只生成 Actions artifacts；推送 `pro-v*` 标签才会生成公开 Release。
两种架构构建都成功后进入发布步骤。

在准备好的、已验证的提交上，由有权限的维护者执行：

```sh
git switch main
git pull --ff-only
git tag -a pro-vX.Y.Z-N -m 'Describe this release'
git push origin pro-vX.Y.Z-N
```

把示例标签替换为实际版本。发布前确认仓库允许 Actions 运行，检查变更、验证范围和包内容。
不要通过移动旧标签重发不同程序。

当前预期的主要资产：

```text
easytier-pro-linux-x86_64.tar.gz
easytier-pro-linux-x86_64.tar.gz.sha256
easytier-pro-linux-aarch64.tar.gz
easytier-pro-linux-aarch64.tar.gz.sha256
install-pro.sh
install-pro-fleet.ps1
install-all.ps1
pro-nodes.example.csv
INSTALL.md
```

每个包内包含 `easytier-core`、`easytier-cli`、`LICENSE`、`VERSION` 和 `BUILD_COMMIT`。
现有工作流复用了仓库 `assets/` 目录，Release 还可能包含继承的图片；目录隔离已列入 [待办](ROADMAP.md)。
图片不是安装所需文件。不要把实际节点清单、生产日志或密钥放进发布目录。

发布后检查：

- Actions 的两个架构任务与发布任务是否成功。
- 下载文件的 SHA-256 是否与旁边的校验文件一致。
- 包中的提交和版本是否对应标签；核心、CLI 能在目标平台执行。
- 安装器能识别包名、架构和现有服务；更新发布说明中的实际验证范围。

当前发布工作流不执行全部 Pro Rust、TUN 和真实故障回退测试。
`pro-v2.6.4-1` 已构建发布，不应因此把全部网络场景标记为已验收。

## 升级与故障处理

优先在有独立 SSH 管理入口的测试节点验证，再逐台升级。
安装脚本保留已有服务参数和配置，备份旧程序，失败时尝试恢复。
升级后分别检查服务、网络实例、控制端连接和业务链路。

WebUI 单独构建部署，节点安装脚本不会替换 Web 程序或数据库。
Web 升级前应备份程序和一致的数据库副本，并保留服务启动参数。
当前 Web 重启可能使登录失效；不要通过清库或重置账号解决重新登录问题。

## 同步上游

先在独立分支检查上游差异，保留本分支的策略、管理字段、生命周期和安装补丁。
涉及协议字段时检查编号与兼容性；涉及数据库时核对持久化和配置来源语义。
按修改范围重跑回归，更新路线图和验证记录。没有实际执行的测试不得沿用旧结果标记通过。

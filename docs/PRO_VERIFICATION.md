# Pro 验证记录

日期：2026-12-01（北京时间）。以下核心/Web 结果对应首次修复源码快照（`ad482a1`），
不表示后续所有提交、全量上游测试或所有平台验收完成。后续变更须单独核对测试记录。

同日核对：`pro-v2.6.4-1`（`8d4515b`）的 Linux x86_64/ARM64 发布工作流已成功完成，
该 workflow 包含安装器隔离测试，但没有执行下表的全部 Pro Rust 或 TUN 测试。
[构建记录](https://github.com/yinpengfei/easytier-pro/actions/runs/46605569743)与
[Release](https://github.com/yinpengfei/easytier-pro/releases/tag/pro-v2.6.4-1)可用于核对产物来源。

## 修复范围

- 接口支持局部策略更新，单独切换启用状态不会覆盖其他字段。
- 同步保留实例停用状态，使用持久化的实例 ID，并跳过未发生变化的配置。
- 指定路径向源、目的及路径中的中继分发正反向规则，按顺序经过中转节点。
- 丢包率从 0～1 换算为百分比后比较阈值；没有实际相邻连接或统计时不视为零丢包。
- 白名单变化后保留正确的中继能力通告。
- 网络模板字段在前后端保持一致，处理尚未保存模板的空响应。
- 仅修改策略和白名单时热更新运行上下文，保留 Peer ID、TUN 和监听端口。
- 必须重建实例时，串行执行管理变更并等待旧监听和运行时清理。
- 管理 RPC 等待实例启动就绪，并将端口占用等启动错误返回调用方。

## 已通过的检查

| 范围 | 结果 |
| --- | --- |
| 前端类型检查及 Vite 生产构建 | 通过 |
| `cargo check --locked -p easytier-web --features embed` | 通过 |
| 修改的 Rust 文件格式及 Git 差异空白检查 | 通过 |
| Pro 核心回归 | 5 项通过 |
| 原有收发计数回归 | 6 项通过 |
| 中继业务流量限制回归 | 7 项通过，不包含需要 TUN 的三节点用例 |
| Web Pro 回归 | 2 项通过 |
| x86_64 / aarch64 Linux musl 核心 Release 构建 | 通过 |
| aarch64 Linux musl 嵌入前端 Web Release 构建 | 通过 |

Pro 核心回归覆盖白名单通告、有序路径与回退、端口占用时返回启动失败、
策略更新保持实例及监听存活，以及保留旧 API 句柄时重复重载后释放端口。
Web 回归覆盖局部 JSON 更新、停用配置保留、正反向策略分发及中继白名单生成。

在具备相应构建依赖的 Linux 环境中，可运行针对性测试：

```sh
cargo test --locked -p easytier --lib pro_
cargo test --locked -p easytier --lib send_msg_internal_
cargo test --locked -p easytier --lib disable_relay_data -- --skip config_patch_disable_relay_data_test
cargo test --locked -p easytier-web pro_
```

资源有限的构建机可设置 `CARGO_BUILD_JOBS=1`、`CARGO_INCREMENTAL=0`，并通过
`--config profile.test.package.easytier.debug=0` 降低测试构建资源需求。

## 线上验证

修复后的核心已在三个实际 Linux 节点部署：两个 x86_64 节点及一个 aarch64 节点。
三个节点均通过与控制台相同的本地管理 RPC 添加无匹配业务流量的规则，然后恢复原配置，
确认 Peer ID 和 TUN 网卡编号保持不变，策略及白名单恢复一致。

在持续 ping 期间，对中继执行三轮规则添加和恢复，共六次热更新。
40 个 ICMP 请求全部收到，平均 RTT 为 86.876 ms，范围为 54.869～480.844 ms。
仍有偶发高延迟，不能据此宣称网络抖动已完全消除。

另一个仍运行原版核心的节点出现网络实例停止，日志记录 TCP 监听端口占用；
管理进程仍存活。重启服务后虚拟网卡、监听及节点连接恢复，随后 5 次 ping 全部收到。
该原版节点未升级，恢复可用不代表包含本次重载修复。
历史端口冲突瞬间的占用者及触发操作尚未确定。

本地 RPC 探针源码见 `easytier/examples/pro_policy_probe.rs`：

```sh
cargo run --locked -p easytier --example pro_policy_probe -- <existing-instance-uuid>
```

探针默认连接 `127.0.0.1:15888`，会暂时修改指定实例的策略并尝试恢复。
选择与探针测试地址无业务匹配的测试实例，避免与控制台或其他配置写入操作同时执行。

## 验证限制

- LXC 构建机没有可用 TUN，创建设备被宿主权限拒绝，三节点 TUN 测试未通过，未计入通过项。
- 未完成真实中继停机回退、未授权节点中继拒绝的完整端到端测试。
- Web 抽屉完整交互、加载耗时指标及 Windows UAC/Wintun 实机运行尚未验收。
- 两套 VPN 可能相互选择虚拟地址作为传输端点；已观察到此种依赖，但尚无完整抓包解释所有延迟峰值。
- Web 服务重启会重新生成会话签名密钥，现有登录可能失效。
- Web 同步中的实时 RPC 下发失败目前记录日志，不能将接口保存成功等同于所有设备下发成功。

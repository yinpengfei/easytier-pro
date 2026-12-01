# 架构与代码入口

## 控制面与数据面

```mermaid
flowchart LR
  UI[Vue WebUI] -->|HTTP API| Web[easytier-web]
  Web <--> DB[(SQLite)]
  Web <-->|管理 RPC / 心跳| Core[easytier-core 管理器]
  Core --> A[网络实例 A]
  Core --> B[网络实例 B]
  A <-->|业务隧道| Peer[其他节点 / 中继]
```

控制台在线说明管理通道可用，不代表所有网络实例或业务链路正常。
Web 不承担节点之间的数据转发。策略计算/下发属于控制面，实际选路和白名单执行位于核心。

## 常用入口

| 模块 | 入口 | 维护内容 |
| --- | --- | --- |
| Pro 总览与表单 | [`ProOverview.vue`](../easytier-web/frontend/src/components/ProOverview.vue)、[`RoutePolicies.vue`](../easytier-web/frontend/src/components/RoutePolicies.vue)、[`NetworkTemplate.vue`](../easytier-web/frontend/src/components/NetworkTemplate.vue) | 展示、交互及请求字段 |
| 前端接口类型 | [`api.ts`](../easytier-web/frontend/src/modules/api.ts) | DTO 对齐、局部更新、空响应 |
| Pro HTTP 与同步 | [`pro.rs`](../easytier-web/src/restful/pro.rs) | 按用户持久化、配置分发、白名单合并 |
| 数据库初始化 | [`db/mod.rs`](../easytier-web/src/db/mod.rs) | 元数据、策略和模板相关表 |
| 控制台会话 | [`client_manager/session.rs`](../easytier-web/src/client_manager/session.rs) | 心跳、配置来源和实例补拉 |
| 客户端心跳 | [`web_client/session.rs`](../easytier/src/web_client/session.rs)、[`controller.rs`](../easytier/src/web_client/controller.rs) | 运行实例 ID 上报 |
| 实例管理 RPC | [`instance_manage.rs`](../easytier/src/rpc_service/instance_manage.rs) | 热更新、替换实例、启动结果 |
| 实例生命周期 | [`instance_manager.rs`](../easytier/src/instance_manager.rs)、[`launcher.rs`](../easytier/src/launcher.rs)、[`listeners.rs`](../easytier/src/instance/listeners.rs) | 串行变更、运行状态、清理监听 |
| 运行配置 | [`config.rs`](../easytier/src/common/config.rs)、[`global_ctx.rs`](../easytier/src/common/global_ctx.rs) | 路由策略、白名单及能力通告 |
| 数据面 | [`peer_manager.rs`](../easytier/src/peers/peer_manager.rs)、[`peer_map.rs`](../easytier/src/peers/peer_map.rs) | 路径选择、转发与连接统计 |
| 管理协议 | [`api_manage.proto`](../easytier/src/proto/api_manage.proto)、[`web.proto`](../easytier/src/proto/web.proto) | 管理配置与心跳字段 |

## 策略下发流程

1. WebUI 发起策略创建或部分更新，后端保存用户策略。
2. 同步逻辑读取相关实例的持久化配置，保留停用状态及实例 ID。
3. 为源、目标和指定路径上的中继生成适用的正反向规则。
4. 将受保护规则的源、目标地址合并去重，生成对应中继白名单。
5. 跳过未变化的配置；对启用实例调用管理 RPC。
6. 仅策略/白名单变化时更新运行上下文；其他变化可能重建实例。

数据库保存成功不等于所有节点成功应用。当前实时下发失败仍可能只记录日志，属于维护重点。
白名单的具体语义和模式边界见 [功能说明](../PRO_README.md)。

## Pro HTTP 入口

以下接口使用现有 Web 登录会话和用户范围，字段以 `pro.rs` 与 `api.ts` 为准。

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| GET | `/api/v1/pro/overview` | 设备总览 |
| PUT | `/api/v1/pro/metadata/:machine-id` | 备注、标签 |
| GET / POST | `/api/v1/pro/policies` | 查询、创建策略 |
| PUT / DELETE | `/api/v1/pro/policies/:id` | 部分更新、删除策略 |
| GET / PUT | `/api/v1/pro/template` | 查询、保存模板 |
| POST | `/api/v1/pro/template/join/:machine-id` | 套用模板入网 |

## 恢复逻辑的已知边界

管理器中保留一个实例 ID，不等于实例仍在运行。
当前客户端心跳调用管理器的实例 ID 列表，服务端在该 ID 已上报时可能跳过重新启动。
因此“管理连接正常、实例已停止”存在补拉盲区。待办是按实际状态对账并加入受控重试，
同时保留主动停用、只读配置和配置来源的语义，见 [路线图](ROADMAP.md)。

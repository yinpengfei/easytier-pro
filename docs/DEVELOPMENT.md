# 开发与测试

先阅读 [贡献指南](../CONTRIBUTING.md)。下面的命令面向开发机和测试节点，不要求生产环境权限。

## 工具和依赖

| 工具 | 当前仓库要求 |
| --- | --- |
| Rust | `rust-toolchain.toml` 固定为 1.95，edition 2024 |
| Node.js / pnpm | Node.js 22、pnpm 10，与当前发布环境一致 |
| Protobuf | `protoc` 可在 PATH 中找到 |
| Linux | C/C++ 工具链、pkg-config、OpenSSL/Clang 开发依赖；GNU 目标配置使用 mold |
| TUN 集成测试 | 可用的 `/dev/net/tun`、所需权限与网络命名空间工具 |

Ubuntu/Debian 开发机的基础依赖示例：

```sh
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libssl-dev clang llvm libclang-dev protobuf-compiler mold musl-tools
rustup toolchain install 1.95 --profile minimal --component rustfmt
pnpm install --frozen-lockfile
```

其他平台按目标补齐工具链；不要为了做 Pro Web 或核心修改而安装整套 Android/GUI SDK。
GUI、移动端的历史构建说明保存在 [上游贡献指南](../CONTRIBUTING_UPSTREAM.md)，具体版本以相关 workflow 为准。

## 构建核心与 WebUI

在仓库根目录执行：

```sh
cargo build --locked -p easytier --bin easytier-core --bin easytier-cli
pnpm --dir easytier-web/frontend build
cargo check --locked -p easytier-web --features embed
cargo build --locked -p easytier-web --features embed
```

前端构建包含 `vue-tsc` 类型检查。内嵌 Web 构建前必须先生成前端 `dist/`。
调试产物在 `target/debug/`；增加 `--release` 后为 `target/release/`。
核心和 CLI 都属于 `easytier` 包，不存在名为 `easytier-core` 的 Cargo package。

本地启动独立测试控制台：

```sh
cargo run --locked -p easytier-web --features embed -- \
  --db /tmp/easytier-pro-dev.db \
  --api-server-addr 127.0.0.1 --api-server-port 11211 \
  --config-server-port 22020 --config-server-protocol tcp
```

打开 `http://127.0.0.1:11211`，使用测试账号与测试数据库。
测试客户端连接地址形如 `tcp://127.0.0.1:22020/YOUR_TEST_TOKEN`，实际 token 从自己的测试控制台取得。
需要创建设备和虚拟网卡的操作使用独立测试节点。

前端热开发可以单独运行：

```sh
pnpm --dir easytier-web/frontend dev
```

Vite 默认将 API 请求代理至 `http://localhost:11211`，可通过 `API_BASE_URL` 调整。

## 针对性测试

```sh
cargo test --locked -p easytier --lib pro_
cargo test --locked -p easytier --lib send_msg_internal_
cargo test --locked -p easytier --lib disable_relay_data -- --skip config_patch_disable_relay_data_test
cargo test --locked -p easytier-web pro_
```

第三条命令明确跳过需要 TUN 环境的三节点用例，不等价于全部中继测试通过。
在具备 TUN、命名空间等条件的独立 Linux 测试机中，可单独运行该用例：

```sh
cargo test --locked -p easytier --lib config_patch_disable_relay_data_test
```

系统级网络测试可能创建网卡、命名空间并修改路由，须按用例要求选择测试环境和权限。
LXC 中能运行编译不代表容器具备创建 TUN 的权限。

安装器的隔离测试在 Linux systemd 开发机执行：

```sh
sh -n script/install-pro.sh
sudo python3 script/test-pro-installer.py
```

测试使用临时目录和模拟的服务命令，覆盖保留配置、重复安装、失败回滚及归档校验。
这不替代真实 systemd/OpenRC/procd 的安装验收。

资源有限时使用 `CARGO_BUILD_JOBS=1`、`CARGO_INCREMENTAL=0`，必要时给测试命令增加
`--config profile.test.package.easytier.debug=0`。不要把环境限制导致的跳过记录成通过。

## 提交前

- 对改动的 Rust 文件使用匹配版本的 rustfmt；避免对继承的上游代码做无关全仓格式化。
- 执行 `git diff --check`，检查修改范围和意外文件。
- 修改 DTO 时同步核对前端 API 类型；部分更新请求不能覆盖未传字段。
- 修改策略下发或生命周期时补失败路径测试，包括停用实例和只读配置。
- 文档或模板改动只做必要的链接、命令与 YAML 检查，无需重跑全部网络测试。

历史测试范围见 [验证记录](PRO_VERIFICATION.md)，发布检查见 [维护手册](MAINTENANCE.md)。

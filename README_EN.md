# EasyTier Pro

[中文](README.md) · [Installation](docs/PRO_INSTALL.md) · [Contributing](CONTRIBUTING.md) · [Roadmap](docs/ROADMAP.md)

An independently maintained community fork of [EasyTier](https://github.com/EasyTier/EasyTier), focused on managing multiple VPN nodes, relay policies and fleet operations. This is not an official upstream release.

## Features

- Device overview with addresses, NAT information, aliases, tags and instance status.
- Network templates and centrally assigned virtual addresses.
- Default, quality-based and ordered relay routing policies, with fallback.
- Relay address whitelists derived from protected policies.
- Policy-only runtime updates that preserve the instance and its listeners.
- Sequential SSH fleet installation from PowerShell, with offline packages, backups and rollback attempts.

The upstream baseline is EasyTier 2.6.4, commit `8428a89d2dabc94c97d370ec607c6ca142473626`.
Executables may still report `2.6.4`; include the Pro release tag and the package's `BUILD_COMMIT` when reporting bugs.

## Download

[Pro releases](https://github.com/yinpengfei/easytier-pro/releases) currently contain Linux x86_64 and ARM64 **core/CLI** packages.
The PowerShell installer manages Linux servers; it is not a Windows node package. These releases do not contain a WebUI server or a dedicated Pro WebUI Docker image.

```sh
curl -fL https://raw.githubusercontent.com/yinpengfei/easytier-pro/main/script/install-pro.sh -o install-pro.sh
sudo sh install-pro.sh --check
sudo sh install-pro.sh --version pro-v2.6.4-1
```

For a new managed node:

```sh
sudo sh install-pro.sh --version pro-v2.6.4-1 \
  --web-url 'wss://controller.example/ws/user' --hostname node-01
```

Existing service arguments and configurations are retained. New nodes still need a network template and virtual IP assigned in the console.
See [installation and fleet deployment](docs/PRO_INSTALL.md). The retained upstream `script/install.sh`, `install.ps1` and `install.cmd` download official upstream binaries instead of this fork.

## Compatibility and validation

Upstream nodes can participate in basic networking but do not execute Pro routing policies.
Ordered paths require supporting source, destination and relay nodes, distributed policies and connected adjacent hops.
Relay whitelists are address sets, not source/destination pair ACLs. An empty list does not deny all relay traffic.

Historical focused tests and their limits are recorded in [verification](docs/PRO_VERIFICATION.md).
The Linux release workflow builds both architectures and runs isolated installer tests; a green release build is not full network acceptance testing.
Instance recovery still has a known blind spot when a failed instance remains in heartbeat ID reports. It is a priority in the [roadmap](docs/ROADMAP.md), not an implemented watchdog.

## Help maintain this fork

Useful contributions include instance recovery, configuration delivery reporting, routing regression tests, UI validation, installation testing and translations.
Use this repository's [issues](https://github.com/yinpengfei/easytier-pro/issues) and [pull requests](https://github.com/yinpengfei/easytier-pro/pulls).
English reports and PRs are welcome; the detailed development and maintenance documents are currently mainly in Chinese.
Include reproduction steps, relevant versions, tests actually run and any missing validation. No production access is required to contribute.

See [development](docs/DEVELOPMENT.md), [architecture](docs/ARCHITECTURE.md) and [contribution guidelines](CONTRIBUTING.md).
Upstream documentation is preserved in [README_UPSTREAM.md](README_UPSTREAM.md) and [README_UPSTREAM_CN.md](README_UPSTREAM_CN.md).
Existing [LICENSE](LICENSE) files and attribution apply.

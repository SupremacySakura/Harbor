<div align="center">

<img src="./assets/icons/icon.png" width="96" alt="Harbor 应用图标" />

# Harbor

**本地优先的纯 Rust SSH 桌面运维台。以服务器为唯一工作上下文，基于 GPUI 原生渲染，在同一工作区内完成终端、文件、监控与 Docker 操作，并提供本机用户隔离的 `harbor` CLI 控制面。**

[![Release](https://img.shields.io/github/v/release/SupremacySakura/Harbor?style=flat-square&color=E85D04&label=release)](https://github.com/SupremacySakura/Harbor/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/SupremacySakura/Harbor/ci.yml?branch=master&style=flat-square&label=ci)](https://github.com/SupremacySakura/Harbor/actions/workflows/ci.yml)
[![macOS](https://img.shields.io/badge/macOS-Metal-111111?style=flat-square&logo=apple&logoColor=white)](#下载预编译版本)
[![Windows](https://img.shields.io/badge/Windows-DirectX%2011-0078D6?style=flat-square&logo=windows&logoColor=white)](#下载预编译版本)
[![Rust](https://img.shields.io/badge/Rust-GPUI-5E6AD2?style=flat-square&logo=rust&logoColor=white)](#系统架构)
[![License](https://img.shields.io/badge/license-MIT-2D7D5B?style=flat-square)](./LICENSE)

简体中文 | [English](./README.en.md)

</div>

---

## 为什么是 Harbor？

日常维护多台 Linux 服务器时，终端、文件传输、资源监控和容器管理通常散落在多个工具里。Harbor 把服务器当作唯一一等公民：左侧选定服务器，右侧在同一个原生 GPUI 工作区中通过标签或无边距可拖拽分栏完成终端、SFTP/配置编辑、监控与 Docker 操作。

Harbor v0.2 彻底移除了 WebView、Tauri 与 Node.js 工具链，采用**纯 Rust 工作区**（GPUI + `alacritty_terminal` + `russh` + `sqlx`）：

- 不依赖云账户或团队服务，数据目录沿用 `com.harbor.desktop`（`harbor.sqlite3` 与 `known_host_keys`）。
- 密码、私钥与口令只进入操作系统凭据库，数据库仅保存可空 `secret_ref`。
- 随包提供独立伴生 **`harbor` CLI**，让外部 AI 编程助手（如 Claude Code、Codex）可以在**用户实时可见的终端**里协作排查，同时支持随时键入接管与底部状态栏一键熔断。

界面遵循 **Obsidian** 现代暗色工程台设计系统：深灰黑无边距分栏、Indigo/Cyan/Violet 语义层级与等宽表格数字。视觉权威规范见 [`docs/DESIGN.md`](./docs/DESIGN.md)，参考原型见 [`design/v2-demos/03-modern-dark.html`](./design/v2-demos/03-modern-dark.html)。

<sub><i>历史版本 v0.1 监控界面截图（合成数据）保留于 [`docs/assets/harbor-monitor.png`](./docs/assets/harbor-monitor.png)。</i></sub>

---

## 核心特性

| 能力 | 说明 |
| --- | --- |
| **服务器目录与导入** | 按分组浏览、搜索、收藏置顶与最近连接排序；支持从 `~/.ssh/config` 安全预览并批量导入明确 `Host` 条目，不复制私钥、不自动信任主机指纹。 |
| **原生多标签终端** | 基于 `alacritty_terminal` 与 GPUI 渲染；每台服务器最多 8 个并发 Session，支持 CJK 中文 IME、粘贴保护、OSC-7 工作目录跟踪与内存命令历史。 |
| **无边距可拖拽分栏** | 同一工作区内支持单栏或双栏布局（终端 + 文件/编辑器、终端 + 监控、终端 + Docker），拖拽 5px 分割条即时调整比例，不销毁任何视图状态。 |
| **SFTP 与 Tree-sitter 编辑器** | 目录浏览、上传、下载、新建、重命名、删除与在线文本编辑；上传与文件重命名使用无覆盖原子提交，CLI 写文件支持 `expected_sha256` 校验；内置 Tree-sitter 语法高亮（Bash、YAML、TOML、SQL、Markdown、JS/TS）。 |
| **实时系统监控** | CPU、内存、磁盘、负载与运行时间概览及 Top 10 进程；每 2 秒采样，近 5 分钟（约 150 个点）仅保存在内存中。 |
| **Docker 管理** | 容器列表、日志查看、`start` / `stop` / `restart` 与 `exec` 跳转终端。 |
| **伴生 `harbor` CLI** | 本机用户隔离的 NDJSON IPC 控制面（零 TCP 端口、零凭据暴露）；外部 Agent 会话在 UI 中以紫色脉冲徽章 `● AI · <agent>` 醒目标识。 |
| **键盘优先** | `Cmd+K` / `Ctrl+K` 命令面板快速切换服务器、新增主机或导入 SSH Config；底部 28px 状态栏内置 CLI IPC 总开关与一键熔断按钮。 |

---

## 系统架构

```text
┌────────────────────────────────────────────────────────────────┐
│ apps/harbor-gpui (harbor-desktop)   │  apps/harbor-cli (harbor)│
│ GPUI (gpui-kit 1.1) · Obsidian UI   │  clap · --json · --launch│
│ harbor-terminal (alacritty_terminal)│                          │
└──────────────────┬──────────────────┴────────────┬─────────────┘
                   │                               │ UDS (0o600) /
                   │                               │ Named Pipe (local)
                   │      crates/harbor-ipc        │ NDJSON v1
                   │◄──────────────────────────────┘
                   │ CliControlGate (总开关 / 一键熔断)
┌──────────────────▼─────────────────────────────────────────────┐
│ crates/app-core (harbor-app-core) — UI 无关的应用层编排         │
├────────────────────────────────────────────────────────────────┤
│  domain           Server/Group 领域模型与 CoreError             │
│  ssh-core         russh / russh-sftp / known_hosts / RemotePath│
│  remote-adapters  Linux / systemd / Docker 适配器               │
│  persistence      SQLite + sqlx 迁移与仓储                      │
│  secrets          macOS Keychain / Windows Credential Manager  │
└──────────────────┬─────────────────────────────────────────────┘
                   │ SSH / SFTP
            ┌──────▼───────┐
            │ Linux Server │
            └──────────────┘
```

架构决策详情见 [`docs/adr/0005-gpui-pure-rust-and-cli-control-plane.md`](./docs/adr/0005-gpui-pure-rust-and-cli-control-plane.md) 与 [`docs/architecture/security-boundaries.md`](./docs/architecture/security-boundaries.md)。

---

## 快速开始

### 下载预编译版本

前往 [**GitHub Releases**](https://github.com/SupremacySakura/Harbor/releases/latest) 下载对应平台的安装包（包含 `harbor-desktop` 桌面应用与伴生 `harbor` CLI）：

| 平台 | 安装包 |
| --- | --- |
| macOS Apple Silicon | `Harbor_*_aarch64.dmg` / `Harbor-aarch64-apple-darwin.app.zip` |
| macOS Intel | `Harbor_*_x64.dmg` / `Harbor-x86_64-apple-darwin.app.zip` |
| Windows x64 | `Harbor_*_x64-setup.exe`（NSIS）或 `Harbor_*_x64_*.msi`（WiX） |

每个 Release 同时提供 `SHA256SUMS.txt`。安装前可校验完整性：

```bash
shasum -a 256 -c SHA256SUMS.txt
```

当前安装包尚未接入 Apple Developer ID 公证与 Windows 代码签名：

- **macOS**：如遇 Gatekeeper 阻止，请在 Finder 中右键 `Harbor.app` 选择“打开”，或在确认校验和后移除隔离属性：

  ```bash
  xattr -dr com.apple.quarantine /Applications/Harbor.app
  ```

- **Windows**：如出现 SmartScreen 提示，请确认文件来自本仓库 Release 且 SHA-256 校验通过，再选择“更多信息 → 仍要运行”。

### 从源码运行

环境要求：

- Rust `stable`（`rustup` 会读取 `rust-toolchain.toml` 并安装 `rustfmt`、`clippy`）
- macOS：Xcode Command Line Tools
- Windows：Microsoft C++ Build Tools（MSVC 工具链）

```bash
git clone https://github.com/SupremacySakura/Harbor.git
cd Harbor

# 启动 GPUI 桌面工作台
cargo run -p harbor-gpui --bin harbor-desktop

# 另开终端查看伴生 CLI 帮助
cargo run -p harbor-cli --bin harbor -- --help
```

### 使用 `cargo-packager` 构建安装包

```bash
cargo install cargo-packager --locked
cargo build --release --locked -p harbor-gpui -p harbor-cli
cargo packager --release
```

打包配置位于 [`Packager.toml`](./Packager.toml)，产物默认输出到 `dist/`。

---

## `harbor` CLI 控制面示例

所有子命令均支持全局参数 `--json`（输出结构化 JSON，便于脚本与外部 Agent 解析）、`--endpoint <PATH_OR_PIPE>`（覆盖默认本机 IPC 端点）以及 `--launch`（桌面端未运行时自动拉起并等待就绪）：

```bash
# 查看桌面端 IPC 与运行状态（若未运行则自动启动）
harbor --launch status

# 列出分组并新增服务器元数据（凭据仅在桌面端系统凭据库中配置，CLI 不接收密码或私钥）
harbor group list --json
harbor group add Production --sort-order 10
harbor server add --name prod-web-01 --host 10.0.0.10 --user deploy --auth-type key --group Production

# 列出已配置的服务器（绝不返回密码、私钥或 Keychain 内容）
harbor server list --json

# 打开一个标记为外部 Agent 的终端会话并分栏展示
harbor term open prod-web-01 --agent-name claude-code --split --json

# 向终端发送命令、等待输出空闲并读取最近 40 行
harbor term send <session-id> "systemctl status nginx --no-pager" --json
harbor term wait <session-id> --idle-ms 800 --timeout-ms 10000 --json
harbor term read <session-id> --lines 40 --json
```

外部 Agent 打开的会话会在 Harbor 终端标签上显示 **`● AI · <agent>`** 紫色脉冲徽章，用户可以随时直接键入或按 `Ctrl+C` 接管，也可以在底部 28px 状态栏切换 **CLI IPC 总开关** 或点击 **一键熔断** 立即断开所有 IPC 连接。

---

## 安全模型

| 边界 | 约束 |
| --- | --- |
| **系统凭据库** | 密码、私钥内容与口令只写入 macOS Keychain / Windows Credential Manager；SQLite 只保存可空 `secret_ref`。 |
| **主机身份** | 未知主机指纹阻断连接并要求显式确认；指纹变化默认阻断，确认后以条件更新替换 `known_host_keys` 记录。 |
| **本机隔离 IPC** | Unix Domain Socket `<data_dir>/com.harbor.desktop/harbor.sock`（权限 `0o600`）与 Windows Named Pipe `\\.\pipe\harbor-desktop-<user>`（`reject_remote_clients(true)`）；**永不监听 TCP 端口**，单帧上限 `4 MiB`。 |
| **零凭据暴露** | IPC 协议与 DTO 严禁读取或返回任何密码、私钥、口令或 Keychain 内容。 |
| **CLI 控制闸门** | `CliControlGate` 提供原子世代计数器的总开关与一键熔断，触发后立即断开活跃连接并拒绝后续请求返回 `permission_denied`。 |
| **远程路径与原子提交** | 所有 SFTP 路径经 `RemotePath::try_new` 校验；上传与重命名采用无覆盖提交并支持失败回滚，CLI 写文件支持 `expected_sha256` 乐观并发校验。 |
| **纯工具边界** | 遵循 [ADR 0001](./docs/adr/0001-remove-ai-and-task-engine.md)，不嵌入任何 LLM、模型配置、任务审批流或审计数据库。 |

---

## 测试与验证

| 命令 | 覆盖范围 |
| --- | --- |
| `cargo fmt --check` | 全工作区 Rust 格式检查 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 全工作区静态检查（零告警） |
| `cargo test --workspace` | 域模型、SSH/SFTP、SQLite、适配器、IPC、CLI 与桌面端测试 |
| `cargo build --workspace` | 构建桌面端、CLI 及全部核心 crate |

CI（[`.github/workflows/ci.yml`](./.github/workflows/ci.yml)）在 `macos-15` 与 `windows-2025` 上执行以上检查。自动化测试不替代真实 SSH/SFTP、系统凭据库与原生桌面窗口的人工验收。

---

## 项目结构

```text
Harbor/
├── apps/
│   ├── harbor-gpui/          # 纯 Rust GPUI 桌面应用（harbor-desktop）
│   └── harbor-cli/           # 独立伴生 CLI 控制面（harbor）
├── crates/
│   ├── domain/               # Server/Group 领域模型、错误类型
│   ├── ssh-core/             # SSH/SFTP/连接管理/known_hosts
│   ├── remote-adapters/      # Linux/systemd/Docker 适配器
│   ├── persistence/          # SQLite、迁移与仓储
│   ├── secrets/              # Keychain / Credential Manager 适配器
│   ├── app-core/             # UI 无关的应用层编排
│   ├── harbor-ipc/           # 本机隔离 NDJSON IPC 与 CliControlGate
│   └── harbor-terminal/      # alacritty_terminal 封装
├── assets/icons/             # 跨平台应用图标
├── design/                   # 参考原型（含 v2-demos/03-modern-dark.html）
├── docs/                     # DESIGN.md、PRODUCT.md、架构、ADR、QA 与发布文档
├── Packager.toml             # cargo-packager 打包配置
├── GLOSSARY.md
├── CHANGELOG.md
└── LICENSE
```

---

## 常见问题

**macOS 提示应用已损坏或无法验证开发者？**

当前 DMG 与 `.app.zip` 尚未经过 Apple 公证。先核对 `SHA256SUMS.txt`，再右键应用选择“打开”，或按上文移除 quarantine 属性。

**Windows SmartScreen 阻止启动？**

确认安装包来自本仓库 Release 且 SHA-256 校验通过，然后选择“更多信息 → 仍要运行”。

**`harbor` CLI 会开放网络端口或泄露 SSH 密码吗？**

不会。IPC 仅使用本机当前 OS 用户隔离的 Unix Domain Socket（`0o600`）或 Windows Named Pipe（`reject_remote_clients(true)`），绝不绑定 TCP 端口，协议层也不提供任何凭据读取接口。

**如何立即阻止外部 Agent 继续操作终端？**

可在 Harbor 底部 28px 状态栏关闭 **CLI IPC 总开关** 或点击 **一键熔断**，所有活跃 IPC 连接会立即断开，后续请求返回 `permission_denied`；当前终端可随时由用户键入或按 `Ctrl+C` 接管。

**主机指纹变化后为什么无法连接？**

Harbor 不会静默信任变化的主机指纹。请先确认服务器确实重装或更换了主机密钥，再在连接流程中显式核对并更新信任。

---

## 参与贡献

欢迎提交 Issue 与 Pull Request。开始前请阅读 [`AGENTS.md`](./AGENTS.md) 中的仓库约定：

- 提交信息遵循 Conventional Commits，`scope` 使用英文小写 kebab-case，默认使用中文描述。
- 新增或修改 IPC 命令时，同步更新 `crates/harbor-ipc`、`apps/harbor-gpui/src/ipc_bridge.rs`、`apps/harbor-cli` 及对应单元测试。
- 安全相关问题不要在公开 Issue 中粘贴密码、私钥、Token、服务器地址或日志中的敏感字段。

更多文档：

- [Obsidian 视觉规范](./docs/DESIGN.md)
- [产品规范](./docs/PRODUCT.md)
- [ADR 0005：纯 Rust GPUI 与 CLI 控制面](./docs/adr/0005-gpui-pure-rust-and-cli-control-plane.md)
- [系统架构与安全边界](./docs/architecture/security-boundaries.md)
- [SSH 兼容边界](./docs/architecture/ssh-compatibility.md)
- [发布流程](./docs/releasing.md)
- [领域术语表](./GLOSSARY.md)

---

## 许可证

本项目采用 [MIT License](./LICENSE)。

Copyright (c) 2026 SupremacySakura

# AGENTS.md

面向 AI 编码代理与人类开发者的仓库指南。与 `README.md`、`docs/` 冲突时，以本文件为当前约定。

## 项目概览

Harbor 是一款本地优先的纯 Rust SSH 桌面运维台：基于 **GPUI（`gpui-kit = "1.1.0"`）** 原生渲染桌面端（`harbor-desktop`），并通过伴生 **`harbor` CLI** 与 **`crates/harbor-ipc`** 提供本机用户隔离的 CLI 控制面。产品以服务器为唯一一等公民，在同一工作区内通过标签或无边距可拖拽分栏提供终端、文件、监控与 Docker 四个视图。

应用层编排位于 `crates/app-core`（`harbor-app-core`），与 UI 框架解耦，复用既有的 `domain`、`ssh-core`、`remote-adapters`、`persistence` 与 `secrets` crate；继续兼容 `com.harbor.desktop` 数据目录、`harbor.sqlite3`、`known_host_keys` 与系统凭据库中的 `secret_ref`。旧 Tauri/React/Node 栈已按 [ADR 0005](docs/adr/0005-gpui-pure-rust-and-cli-control-plane.md) 完成切离；旧 OpsPilot 已删除的内置 AI/任务/审计子系统见 [ADR 0001](docs/adr/0001-remove-ai-and-task-engine.md)，不得恢复。

## 技术栈

| 层级 | 技术 |
|---|---|
| 语言与工具链 | Rust（`stable`，见 `rust-toolchain.toml`，edition 2024） |
| 桌面 UI | `gpui-kit` `1.1.0`（`gpui 0.3` + `gpui-component 1.1`），macOS Metal / Windows DirectX 11 |
| 终端与配置编辑器 | `alacritty_terminal`（`crates/harbor-terminal`）+ `gpui-kit` 内置 Tree-sitter 语法高亮 |
| CLI 控制面与 IPC | `clap`（`apps/harbor-cli`）+ `harbor-ipc`（Unix Domain Socket / Windows Named Pipe，NDJSON v1） |
| 核心运行时 | Tokio + `russh` / `russh-sftp` |
| 数据库 | SQLite + `sqlx`（`crates/persistence`） |
| 敏感信息 | 系统凭据库（`keyring`：macOS Keychain / Windows Credential Manager），数据库只存 `secret_ref` |
| 打包分发 | `cargo-packager`（`Packager.toml`：macOS `.dmg`/`.app`、Windows `.msi`/NSIS） |
| 测试 | `cargo test --workspace`（含 IPC、CLI、域模型、SSH/SFTP、持久化与适配器测试） |

## 仓库结构

```text
apps/
  harbor-gpui/          # 纯 Rust GPUI 桌面应用（二进制：harbor-desktop）
  harbor-cli/           # 独立伴生 CLI 控制面（二进制：harbor）
crates/
  domain/               # Server/Group 领域模型、错误类型（opspilot-domain）
  ssh-core/             # SSH/SFTP/连接管理/known_hosts（RemotePath 校验在此）
  remote-adapters/      # Linux/systemd/Docker 适配器
  persistence/          # SQLite 与迁移
  secrets/              # 系统凭据库适配器
  app-core/             # 与 UI 解耦的应用层编排（harbor-app-core）
  harbor-ipc/           # 本机用户隔离 NDJSON IPC 协议、服务端、客户端与 CliControlGate
  harbor-terminal/      # alacritty_terminal 封装与终端状态/回放
assets/
  icons/                # 跨平台应用图标（svg/icns/ico/png）
design/
  v2-demos/             # Obsidian 暗色原型（03-modern-dark.html）等设计稿
docs/                   # DESIGN.md、PRODUCT.md、架构、ADR、QA 与发布文档
Packager.toml           # cargo-packager 桌面端与伴生 CLI 打包配置
.github/workflows/      # 纯 Rust CI 与 Release 工作流
```

## 常用命令

```bash
cargo check --workspace                                 # 工作区编译检查
cargo fmt --check                                       # Rust 格式检查
cargo clippy --workspace --all-targets -- -D warnings   # Rust 静态检查（零告警）
cargo test --workspace                                  # 运行全工作区测试
cargo run -p harbor-gpui --bin harbor-desktop           # 启动 GPUI 桌面端
cargo run -p harbor-cli --bin harbor -- --help          # 运行伴生 CLI
cargo packager --release                                # 打包桌面应用与 harbor CLI（需先 release 构建）
```

提交前至少通过：`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。CI（`.github/workflows/ci.yml`）在 macOS 与 Windows 上显式执行上述检查与 `cargo build --workspace`。单元测试与本地模拟传输不替代真实 Keychain / Credential Manager、真实 SSH/SFTP 与平台 GUI 的人工验收。

## 代码规范

- **提交信息**：Conventional Commits；`type` 用英文关键字，`scope` 用英文小写 kebab-case；`subject`/`body` 默认中文（除非用户本次明确要求英文）。示例：`feat(harbor-gpui): 终端分栏支持快捷键切换`。
- **Rust**：`rustfmt` + `clippy`（`-D warnings`，零告警）；错误统一用 `CoreError`（携带 code/retryable）；远程路径一律经 `RemotePath::try_new` 校验；新增库模块优先保持 `#![forbid(unsafe_code)]`。
- **IPC 与 CLI 一致性**：新增或修改 `ControlCommand` / 响应 DTO 时，必须同步更新 `crates/harbor-ipc`、`apps/harbor-gpui/src/ipc_bridge.rs`、`apps/harbor-cli` 的子命令与输出格式，并补充单元测试；严禁通过 IPC 返回或日志打印任何敏感凭据。
- **数据模型**：Server 字段遵循 `GLOSSARY.md`；不增加 tags、notes、自定义颜色或旧任务/审计字段。
- **主题集中管理**：颜色、字体与间距 token 统一定义在 `apps/harbor-gpui/src/theme.rs`，不在业务视图中散落硬编码 hex。

## UI 风格

产品名 **Harbor**，UI 方向固定为 **Obsidian**（现代暗色工程台）。任何桌面端界面、组件或主题改动都必须遵循：

- `docs/DESIGN.md`：视觉系统唯一权威（色板、字体、间距、GPUI `ThemeColor` 映射、组件、状态）。
- `docs/PRODUCT.md`：产品事实、能力边界与使用场景。
- `design/v2-demos/03-modern-dark.html`：Obsidian 暗色工作台参考原型（布局与配色基准，不是逐像素复制目标）。

核心规则：深灰黑无边距可拖拽分栏（`#0B0C0F` / `#111318` / `#090A0D`）、紧凑 248px 侧栏与 38px Tab/分栏工具栏、等宽表格数字（`tabular-nums`）、1px 半透明发丝线、Indigo/Cyan/Violet 三色语义层级。签名特征包括零边距分栏、**实时 Agent 会话紫色脉冲徽章**（`● AI · <agent>`）以及底部 28px **CLI 控制面状态栏**（含 IPC 总开关与一键熔断按钮）。

## 安全边界（不可违反）

- 密码、私钥口令、Token 等敏感信息**绝不**写入 SQLite、日志、测试快照、IPC 响应或提交进 Git；只进系统凭据库，数据库只保存 `secret_ref`。
- 不提交 `.env`、密钥文件、构建产物（`target/`、`dist/`）与日志文件。
- UI 视图不直接执行 Shell / 本地文件系统越权操作；SSH/SFTP/数据库/凭据库访问经 `crates/app-core` 与 `crates/ssh-core` 统一收口。
- 主机指纹未知或变化时阻断连接，不得静默信任；已信任指纹存入内部 `known_host_keys` 表，不写入服务器明文凭据。
- 所有远程路径一律经 `RemotePath::try_new` 校验；文件上传/重命名等“冲突校验”语义必须无覆盖提交（如 `hardlink@openssh.com` 原子提交），失败时回滚已提交部分；CLI 写文件支持 `expected_sha256` 乐观并发校验。
- **CLI IPC 安全边界（ADR 0005）**：
  - 仅使用本机当前 OS 用户隔离传输：Unix Domain Socket（`<data_dir>/com.harbor.desktop/harbor.sock`，权限 `0o600`）与 Windows Named Pipe（`\\.\pipe\harbor-desktop-<user>`，强制 `reject_remote_clients(true)`）。
  - **零 TCP / 网络端口监听**；单帧受 `MAX_FRAME_BYTES`（4 MiB）限制。
  - **零凭据暴露**：协议与 DTO 严禁读取、返回或传输密码、私钥、口令或 Keychain 内容。
  - **总开关与一键熔断**：通过 `CliControlGate` 原子世代计数器支持实时关闭与熔断，立即断开活跃连接并拒绝后续请求返回 `permission_denied`。
- 旧 OpsPilot 的已删除子系统见 `docs/adr/0001-remove-ai-and-task-engine.md`；不得在活动代码中重新引入。

## Agent 工作守则

- 只根据实际 `git diff` 描述与审查变更，不臆造未读到的内容；大型 Diff 要分批读完再下结论。
- 不擅自修改 `Cargo.lock` 或格式化整个仓库；依赖变化导致的 `Cargo.lock` 更新除外。
- 修改代码前先读目标文件；改完必须运行相关检查（`cargo fmt --check` / `cargo clippy` / `cargo test`），并在回复中报告结果。
- 涉及安全、权限、并发、数据库、IPC 协议、公共 API 的改动，需说明影响与验证方式。
- 发现问题按等级汇报（P0 阻塞 / P1 高优先 / P2 中 / P3 建议），给出文件与行号，不为凑数制造问题。

## Agent skills

### Issue tracker

议题保存在 GitHub Issues（`SupremacySakura/Harbor`），通过 `gh` CLI 读写。参见 `docs/agents/issue-tracker.md`。

### Triage labels

使用默认五个规范标签：`needs-triage`、`needs-info`、`ready-for-agent`、`ready-for-human`、`wontfix`。参见 `docs/agents/triage-labels.md`。

### Domain docs

单上下文布局：根目录一个 `GLOSSARY.md` 和 `docs/adr/`，桌面端、CLI 与核心 crate 共享同一套领域词汇。参见 `docs/agents/domain.md`。

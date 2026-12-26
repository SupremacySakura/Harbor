# 更新日志

本文件记录 Harbor 每个公开版本的差异。安装包、校验和与升级说明以对应的 GitHub Release 为准。

## [v0.2.0] - 2026-12-26

Harbor 架构重构里程碑版本（见 [ADR 0005](docs/adr/0005-gpui-pure-rust-and-cli-control-plane.md)）。彻底切离旧 Tauri 2 / React / WebView / Node.js 双栈，全面迁移至纯 Rust GPUI 原生桌面工作台与 **Obsidian** 现代暗色设计系统，并引入本机 OS 用户隔离的伴生 `harbor` CLI 控制面，让外部 AI Agent 可在用户实时可见的终端中安全协作。

### 架构与 UI 重构

- **纯 Rust GPUI 原生桌面端**：使用 `gpui-kit`（GPUI + `gpui-component`，macOS Metal / Windows DirectX 11）替代 Tauri 2 + React 19 + WebView，彻底移除 Node.js / pnpm / Vite / xterm.js / Monaco 依赖。
- **Obsidian 现代暗色设计系统**：由旧 Calibrated Panel 浅色风全面切换为 Obsidian 暗色工程台（`#0B0C0F` / `#111318` / `#090A0D`），配备紧凑 248px 侧栏、38px Tab/分栏工具栏、等宽表格数字（`tabular-nums`）与 Indigo / Cyan / Violet 三色语义层级。
- **UI 无关的应用层编排**：新增 `crates/app-core`（`harbor-app-core`），完整复用 `domain`、`ssh-core`、`remote-adapters`、`persistence` 与 `secrets` 核心 crate，继续兼容 `com.harbor.desktop` 数据目录、`harbor.sqlite3`、`known_host_keys` 与系统凭据库中的 `secret_ref`。

### 核心能力

- **无边距可拖拽分栏工作区**：在同一服务器上下文内支持单栏或双栏布局（终端 + 文件/编辑器、终端 + 监控、终端 + Docker），可即时调整分栏比例且切换不销毁视图状态。
- **`alacritty_terminal` 原生 GPU 终端**：独立封装于 `crates/harbor-terminal`，替代 `xterm.js`；支持每台服务器最多 8 个并发会话、CJK 中文 IME、粘贴保护、OSC-7 工作目录跟踪与内存命令历史。
- **SFTP 与 Tree-sitter 远程配置编辑器**：替代 Monaco Editor，基于 `gpui-kit` 内置 Tree-sitter 提供 Bash/Shell、YAML、TOML、SQL、Markdown、JavaScript/TypeScript 与 JSON 语法高亮；上传与文件重命名延续无覆盖原子提交与失败回滚，CLI 写文件支持 `expected_sha256` 乐观并发校验。
- **系统监控、Docker 与键盘工作流**：保留实时系统监控（CPU、内存、磁盘、负载、Top 10 进程）、Docker 容器管理与日志 / exec 跳转、`~/.ssh/config` 预览导入及 `Cmd+K` / `Ctrl+K` 命令面板。

### 伴生 `harbor` CLI 控制面与实时 Agent 可观测性

- **本机用户隔离 IPC**：新增 `crates/harbor-ipc` 与 `apps/harbor-cli`（伴生二进制 `harbor`），通过 NDJSON v1 协议（单帧上限 `4 MiB`）提供 `status`、`group`、`server`、`term`、`file`、`monitor` 与 `docker` 控制指令；支持 `--json`、`--endpoint` 与 `--launch` 自动拉起桌面端。
- **严格安全隔离**：macOS / Unix 仅使用 Unix Domain Socket（`<data_dir>/com.harbor.desktop/harbor.sock`，权限 `0o600`），Windows 仅使用 Named Pipe（`\\.\pipe\harbor-desktop-<user>`，强制 `reject_remote_clients(true)`）；**零 TCP 端口监听**、**零凭据暴露**（严禁读取或返回密码、私钥、口令或 Keychain 内容）。
- **实时 Agent 标识与人工接管**：外部 Agent（如 Claude Code、Codex）打开的终端会话支持 `is_agent` / `agent_name` 标记与分栏打开，在界面中以紫色脉冲徽章 `● AI · <agent>` 醒目展示，用户随时可直接键入或按 `Ctrl+C` 无阻塞接管。
- **总开关与一键熔断**：底部 28px CLI 控制面状态栏内置基于 `CliControlGate` 原子世代计数器的 IPC 总开关与一键熔断按钮，触发后立即断开全部活跃连接并拒绝后续请求返回 `permission_denied`。
- **保持纯工具边界**：继续遵循 [ADR 0001](docs/adr/0001-remove-ai-and-task-engine.md)，不重新引入任何内置 LLM、模型配置、任务审批引擎或审计数据库。

### 发布与打包

- **纯 Rust 打包链路**：切换至 `cargo-packager`（固定版本 `0.11.8`）统一打包 `harbor-desktop` 桌面应用与伴生 `harbor` CLI（macOS Apple Silicon / Intel `.dmg` 与 `.app.zip`，Windows x64 WiX `.msi` 与 NSIS `-setup.exe`）。
- **打包配置修复**：修正 `Packager.toml` 中 `[wix]` 的 `languages` 与 `[nsis]` 的 `installMode` 字段名，消除 `deny_unknown_fields` 解析失败。
- **校验和与 Release 流程**：每个安装包随 GitHub Release 发布并附带 `SHA256SUMS.txt`；CI 与 Release 工作流已在 macOS 与 Windows 上切换至纯 Rust 检查与构建。

## [v0.1.0] - 2026-11-30

Harbor 首个公开版本。以服务器为唯一工作上下文，在同一个桌面工作区内完成服务器目录、终端、文件、监控与 Docker 操作。

### 核心能力

- **服务器目录与 SSH Config 导入**：支持分组、搜索、收藏与最近连接排序；可预览并批量导入 `~/.ssh/config` 中明确的 Host，不复制私钥、不隐式信任主机指纹。
- **SSH 终端**：基于 russh 建立连接；支持多标签、终端 resize、重连、粘贴确认与按服务器隔离的命令历史。每台服务器最多 8 个并发会话。
- **SFTP 文件管理**：目录树、上传、下载、新建目录、文件与目录重命名、删除，以及 Monaco 文本编辑。上传与文件重命名使用无覆盖提交，部分失败时回滚已提交内容。
- **系统监控**：CPU、内存、磁盘、负载与运行时间概览，近 5 分钟曲线，以及可按 CPU 或内存排序的 Top 10 进程。
- **Docker 管理**：容器列表、日志、start、stop、restart 与 exec 终端；exec 复用当前连接的终端会话边界。
- **工作区状态保持**：终端、文件、监控与 Docker 四个 Tab 始终挂载，切换 Tab 或服务器不会销毁终端、文件草稿或监控采样状态。
- **命令面板**：通过 `⌘K` / `Ctrl+K` 搜索服务器、添加服务器或打开 SSH Config 导入。

### 安全与可靠性

- 密码、私钥口令与 Token 只写入 macOS Keychain 或 Windows Credential Manager；SQLite 仅保存可空的 `secret_ref`。
- 未知主机指纹阻断连接，指纹变化必须显式确认；已信任指纹保存在本地 `known_host_keys` 表。
- WebView 只获得当前 33 个 Tauri command 及事件监听所需的最小 capability；前端不直接执行 Shell 或文件系统操作。
- 所有远程路径经过 Rust 侧校验；文件写入、删除、重命名与 Docker 操作均有明确的状态与错误边界。

### 发布与验证

- 发布工作流构建 macOS Apple Silicon / Intel DMG，以及 Windows NSIS 与 MSI 安装包。
- 每个安装包通过 GitHub Release 发布，并附带 `SHA256SUMS.txt` 校验和。
- CI 覆盖 TypeScript、渲染进程 E2E、Rust、跨边界契约与 debug Tauri 构建；真实 SSH、系统凭据库与平台 WebView 仍需人工验收。

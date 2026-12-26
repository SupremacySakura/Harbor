# Harbor Product Specification

> **权威状态**：本文档定义 Harbor v0.2.0（纯 Rust GPUI 桌面端 + `harbor` CLI 控制面）的产品定位与能力边界。
>
> **视觉规范**：[docs/DESIGN.md](./DESIGN.md)（Obsidian 暗色工程台）
>
> **术语权威**：[GLOSSARY.md](../GLOSSARY.md)
>
> **架构决策**：[ADR 0001](./adr/0001-remove-ai-and-task-engine.md)、[ADR 0005](./adr/0005-gpui-pure-rust-and-cli-control-plane.md)
>
> **历史文档**：旧版 Tauri/WebView 产品说明（`apps/desktop/PRODUCT.md`）仅在最终切换前作为历史参考保留。

---

## Platform

- **原生纯 Rust GPUI 桌面应用**（`apps/harbor-gpui`，二进制 `harbor-desktop`）：
  - **macOS**：Metal 原生渲染（Apple Silicon `aarch64-apple-darwin` 与 Intel `x86_64-apple-darwin`）。
  - **Windows**：DirectX 11 原生渲染（`x86_64-pc-windows-msvc`），**Day-1 对等支持**。
- **独立伴生命令行工具**（`apps/harbor-cli`，二进制 `harbor`）：随安装包一并分发，通过本机用户隔离 IPC 与桌面端通信。

无 WebView、无 Node.js 运行时、无内置浏览器或嵌入 LLM Sidecar。

---

## Users & Purpose

面向日常维护 5–20 台 Linux 主机（个人 VPS、项目服务器、少量生产环境）的个人开发者。核心目标：

- 打开即连、单机上下文集中：在 5 秒内完成选服、开终端、改配置、看监控与重启容器。
- 在需要借助外部 AI 编程助手（如 Claude Code、Codex）协助运维时，提供**透明可见、可随时接管、可一键熔断**的终端协作通道。

---

## Positioning

**服务器是唯一一等公民的本地优先纯 SSH 运维台**。左侧选服务器，右侧在同一 Workspace 中以标签或无边距分栏完成终端、文件、监控与 Docker 操作；外部 AI 协作通过本地 `harbor` CLI 驱动实时可见终端实现，而非在应用内重建重型 Agent 平台、审批链或审计库。

---

## Operating Context

- **本地数据目录**：`com.harbor.desktop`（与 v1 完全兼容，包含 `harbor.sqlite3` 与已信任主机指纹表 `known_host_keys`）。
- **凭据安全**：密码、私钥与口令只存入 OS Keychain / Windows Credential Manager，SQLite 仅保存 `secret_ref`（允许 `NULL` 表示“凭据待配置”）。
- **语言与交互**：中文界面（v1/v0.2 仅中文）；键盘优先（`Cmd+K` / `Ctrl+K` 命令面板、Tab/分栏/Session 快捷键），鼠标操作完整可用。
- **主机指纹安全**：未知或变更的主机指纹一律阻断连接，须由用户显式确认，不得静默信任。

---

## Core Capabilities & Constraints

### 1. 服务器目录与 SSH Config 导入
- 按 **Group**（单层级）组织服务器，支持搜索、**Favorite** 置顶、`LastConnectedAt` 倒序排列。
- 支持从 `~/.ssh/config` 安全解析明确 `Host` / `HostName` / `Port` / `User` 条目并批量导入，不复制私钥、不自动信任主机指纹。

### 2. 多标签原生 SSH 终端
- 基于 **`alacritty_terminal`** 与 GPUI 渲染，单个 Workspace 最多支持 **8 个并发 Session**（支持 SSH 连接多路复用）。
- 完整支持 **CJK 中文 IME 输入**、多行/危险命令**粘贴保护（paste guard）**、**OSC-7** 当前工作目录跟踪，以及按服务器隔离的**内存命令历史**（Ctrl+R 模糊检索，不落盘）。
- 切换服务器或切换视图 Tab 时，活跃终端会话保持挂载不销毁。

### 3. 工作区内可拖拽分栏（Split Pane）
- 在同一 Workspace 内支持**零边距、可拖拽调节比例**的双栏视图，例如：
  - 终端 + SFTP 文件/配置编辑器并排
  - 终端 + 实时系统监控并排
  - 终端 + Docker 容器管理并排
- 可随时切换单栏或双栏布局，不丢失任一视图的状态或未保存草稿。

### 4. SFTP 文件管理与 Tree-sitter 远程配置编辑器
- 支持目录浏览、上传（含冲突无覆盖原子提交）、下载、新建、重命名、删除与在线文本编辑。
- 所有远程路径经 `RemotePath::try_new` 校验；写操作在文件变更时支持 `expected_sha256` 校验，避免静默覆盖。
- 内置轻量级 **Tree-sitter 远程配置编辑器**，覆盖 **Shell/Bash、YAML、TOML、JSON、SQL、Markdown、JavaScript/TypeScript** 语法高亮（与 `Cargo.toml` 中 `gpui-kit` 语法特性对齐；JSON 可视情况通过内置/扩展高亮支持）。

### 5. 5 分钟内存系统监控
- 实时采集 CPU%、内存%、磁盘%、负载 1m、运行时间与 Top 10 进程。
- **仅在内存中保留最近 5 分钟**（约 150 个采样点，2 秒间隔），不持久化到磁盘。

### 6. Docker 容器管理
- 提供六类高频操作：**列出 / 查看日志 / start / stop / restart / exec 跳终端**。
- 不管理镜像构建、网络、卷或 Compose 编排。

### 7. 外部 AI Agent CLI 可观测与人工接管
- 伴生 **`harbor` CLI** 通过 `crates/harbor-ipc`（macOS Unix Domain Socket `0o600` / Windows Named Pipe `reject_remote_clients(true)`，绝不开放 TCP）向桌面端发起受控请求。
- 外部 Agent 打开的终端标记为 **Agent Session**（界面展示紫色脉冲徽章 `● AI · <agent>`），全部命令与输出**实时对用户可见**。
- **无阻塞人工接管**：用户在任意时刻可直接向该终端输入或按 `Ctrl+C` 中断当前命令。
- **总开关与一键熔断**：底部 28px 状态栏提供 **CLI IPC 总开关** 与 **一键熔断**按钮，触发后立即断开所有活跃 IPC 连接并拒绝后续 CLI 请求（`permission_denied`）。
- 协议严禁读取或传输任何密码、私钥、口令或 Keychain 凭据。

---

## Product Principles

1. **服务器即上下文**：所有操作锚定在当前选中的服务器，不引入脱离主机的全局功能岛。
2. **原生速度与零阻力**：消除 WebView 冗余，确保终端滚动、文件浏览、配置编辑与分栏拖拽顺滑无感。
3. **高密度且克制**：以 Obsidian 暗色工程台呈现必要信息，不做装饰性渐变或与单机 SSH 运维无关的功能。
4. **安全与可控优先**：凭据仅存系统凭据库、主机指纹强制校验、外部 CLI 只走本机用户隔离 IPC 且可一键熔断。
5. **与 ADR 0001 保持一致**：不嵌入任何 LLM、模型配置、任务审批流或审计数据库。

---

## Accessibility & Inclusion

- 所有核心流程均具备完整键盘路径（`Cmd+K` / `Ctrl+K` 命令面板、Tab/Session/分栏切换）。
- 文本与控件对比度兼顾长时间暗色环境阅读；终端区域以可读性与等宽对齐为第一优先级。
- 状态反馈（已连接 / 断开 / 警告 / Agent 活跃）均同时使用文字/标签与形状指示，不依赖颜色单独表达。

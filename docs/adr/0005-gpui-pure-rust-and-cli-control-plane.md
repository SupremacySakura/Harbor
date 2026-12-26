# 0005 — 迁移至纯 Rust GPUI 桌面端、Obsidian 设计系统与本地 CLI 控制面

## Status

**Accepted** — 2026-12-26

## Context

Harbor v1（参见 [ADR 0001](./0001-remove-ai-and-task-engine.md)）已移除旧 OpsPilot 的内置 AI Agent Runtime、Task Engine 与 Audit 子系统，并基于 Tauri 2 + React 19 + WebView + xterm.js + Monaco Editor 跑通了纯 SSH 运维台的核心闭环。

在日常长期使用与面向下一阶段的演进评估中，当前双栈架构暴露出三个结构性约束：

1. **WebView 双运行时开销与跨边界维护成本**：前端依赖 React/TypeScript/Vite/pnpm/Playwright/xterm.js/Monaco，后端为 Rust + Tokio + `russh`，两者之间需要维护 Tauri command manifest、Zod 契约与权限 schema；终端渲染、中文 IME、大文件高亮与分栏布局受制于 WebView 边界与序列化开销。
2. **Calibrated Panel 浅色工业风与高密度多窗格运维场景的张力**：旧版暖灰浅色外壳与 300px 侧栏 + 30px 竖排书脊适合单视图仪器感展示，但在同时开启终端、SFTP/编辑器、监控与 Docker 分栏时，空间利用率与深色终端衔接不如一体化暗色工程台。
3. **外部 AI 编程助手协作缺少安全、可见的终端通道**：开发者日常同时使用 Claude Code、Codex 等外部终端 Agent，但在纯 GUI SSH 工具中，外部 Agent 无法在用户实时可见的终端里协同排查问题。而直接把 LLM / 审批引擎重新塞回桌面应用，会违背 ADR 0001 的纯工具定位。

## Decision

采用以下三项耦合决策，将 Harbor 演进为原生纯 Rust 桌面工作台（**v0.2.0**）：

### 1. 纯 Rust GPUI 桌面端架构

- 使用 **GPUI（`gpui-kit = "1.1.0"`）** 取代 Tauri 2 + React 19 + WebView，实现 macOS（Metal）与 Windows（DirectX 11）Day-1 原生对等体验。
- 使用 **`alacritty_terminal`（`0.26.0`）** 替代 `xterm.js`，独立封装在 `crates/harbor-terminal`；使用 `gpui-kit` 内置 **Tree-sitter** 语法能力替代 Monaco Editor（支持 Bash/Shell、YAML、TOML、SQL、Markdown、JavaScript、TypeScript，并配合 JSON 语法高亮）。
- **100% 复用既有核心 crate**：`crates/domain`、`crates/ssh-core`、`crates/remote-adapters`、`crates/persistence`、`crates/secrets` 保持单一领域模型、安全边界与 SQLite/Keychain 逻辑不变。
- 新增应用层编排 crate **`crates/app-core`（`harbor-app-core`）**，承载与 UI 框架解耦的会话管理、连接协调、剪贴板与持久化入口；新桌面壳位于 **`apps/harbor-gpui`**（二进制 `harbor-desktop`）。
- **完全保留既有数据与凭据兼容性**：继续使用 `com.harbor.desktop` 数据目录、`harbor.sqlite3` 数据库、`known_host_keys` 指纹表以及 OS Keychain / Windows Credential Manager 中的 `secret_ref`。

### 2. 切换至 Obsidian 现代暗色设计系统

- 废止旧 **Calibrated Panel** 浅色工业风作为主视觉规范，全面切换为 **Obsidian**（Modern Dark Workbench）。
- 以 `design/v2-demos/03-modern-dark.html` 为布局与配色参考，以根目录 [docs/DESIGN.md](../DESIGN.md) 为唯一权威视觉规范。
- 核心特征：深灰黑无边距分栏（`#0B0C0F` / `#111318` / `#090A0D`）、紧凑 248px 侧栏与 38px Tab/分栏工具栏、等宽表格数字排版（`JetBrains Mono` / `IBM Plex Mono` + `tabular-nums`）、Indigo/Cyan/Violet 三色语义层级（`#5E6AD2` / `#38BDF8` / `#A78BFA`）。

### 3. 新增外部本地 CLI 控制面（`harbor-ipc` + `harbor` CLI）

- 新增 **`crates/harbor-ipc`** 与 **`apps/harbor-cli`**（伴生二进制 `harbor`），提供本地 NDJSON RPC 控制面（协议版本 `v1`，单帧上限 `MAX_FRAME_BYTES = 4 MiB`）。
- **传输层严格隔离于本机当前 OS 用户**：
  - macOS / Unix：Unix Domain Socket `<data_dir>/com.harbor.desktop/harbor.sock`，目录与套接字权限 `0o600`。
  - Windows：Named Pipe `\\.\pipe\harbor-desktop-<user>`，强制 `reject_remote_clients(true)`。
  - **永不监听 TCP 或任何网络端口**；协议与 DTO **永不暴露密码、私钥、口令或 Keychain 内容**；可通过环境变量 `HARBOR_IPC_ENDPOINT` 覆盖默认端点（仅限本地路径或命名管道）。
- 能力范围限定在可观测的运维动作：`status`、`server_*`、`terminal_*`（支持 `is_agent` 与 `agent_name` 标记及 `split` 分栏打开）、`file_list`/`file_read`/`file_write`（支持 `expected_sha256` 防覆盖校验）、`monitor_snapshot`、`docker_list`/`docker_logs`/`docker_action`。
- **与 ADR 0001 的明确边界**：
  - ADR 0001 删除的内置 `apps/agent-runtime`、`crates/agent-bridge`、`crates/task-engine`、`crates/audit`、`packages/agent-core`、`packages/model-providers` **保持永久删除，不得恢复**。
  - Harbor 自身依然是**零内置 LLM、零模型配置、零侧车运行时、零审批网关、零审计数据库**的纯 SSH 运维台。
  - 外部 AI Agent（如 Claude Code、Codex）仅通过 `harbor` CLI 在**用户实时可见的终端 Session** 上操作（界面以紫色脉冲标识 `● AI · <agent>` 标出），用户随时可直接键入或按 `Ctrl+C` 无阻塞人工接管。
  - 底部 28px 状态栏内置 **CLI IPC 总开关** 与 **一键熔断**（基于 `CliControlGate` 原子世代计数器，立即断开所有活跃 IPC 连接并拒绝后续请求返回 `permission_denied`）。

## Consequences

### 正面

- 单一语言（Rust）贯穿核心、SSH、IPC、CLI、终端与 GPU 渲染层，消除 WebView 与 Node/pnpm 工具链依赖。
- 打包体积、冷启动速度、内存占用与高密度分栏流畅度显著改善；Windows 与 macOS 共享同一渲染栈与主题映射。
- `crates/harbor-ipc` 与 `harbor` CLI 以最小受控面为外部 AI Agent 提供“透明协作 + 一键熔断”的终端通道，而不污染核心产品复杂度。
- `com.harbor.desktop` / `harbor.sqlite3` / Keychain 完全兼容，既有用户配置与已信任主机指纹可平滑迁移。

### 负面 / 代价

- 过渡期间仓库内暂时并存 `src-tauri/`、`apps/desktop/` 与新的 `apps/harbor-gpui/`、`apps/harbor-cli/`，直至最终切换（cutover）时移除旧前端与 Tauri 壳。
- Tree-sitter 配置编辑器相比 Monaco 缺少完整的 LSP/IntelliSense 体验，但在远程配置文件编辑场景下满足轻量、快速与零 WebView 依赖的目标。
- CI 与发布流程从 Node+Tauri 切换为纯 Rust + `cargo-packager`（macOS `.dmg`/`.app`、Windows `.msi`/NSIS）。

## 后续动作

- 维护权威文档：[docs/DESIGN.md](../DESIGN.md)、[docs/PRODUCT.md](../PRODUCT.md) 与 [GLOSSARY.md](../../GLOSSARY.md)。
- 启用 `Packager.toml` 与纯 Rust macOS + Windows CI/Release 工作流（`.github/workflows/ci.yml`、`.github/workflows/release.yml`）。
- 完成 `apps/harbor-gpui` 功能与验收对等后，执行最终 cutover：移除 `src-tauri/`、`apps/desktop/`、`packages/`、`scripts/release-notes.mjs` 并同步更新根目录 `Cargo.toml`、`AGENTS.md` 与 `docs/releasing.md`。

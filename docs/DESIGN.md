# Harbor Design System — Obsidian

> **权威状态**：本文档是 Harbor GPUI 桌面端（`apps/harbor-gpui`）视觉系统的**唯一权威规范**。
>
> **产品事实**：[docs/PRODUCT.md](./PRODUCT.md)
>
> **参考原型**：[`design/v2-demos/03-modern-dark.html`](../design/v2-demos/03-modern-dark.html)
>
> **历史文档**：旧版浅色工业风 *Calibrated Panel*（`apps/desktop/DESIGN.md`）已被 [ADR 0005](./adr/0005-gpui-pure-rust-and-cli-control-plane.md) 替代，仅在最终切换前作为历史参考保留。

---

## Direction

**Obsidian（现代暗色工程台）** — 对齐 Zed / Linear 等原生工程工具的视觉密度与克制感：深邃暖冷平衡的暗灰底层、零边距无缝分栏、极细半透明白边分隔线、清晰的等宽表格数字，以及在终端与分栏之间完全消除“卡片套卡片”的视觉噪音。

核心原则：

1. **零边距工作区**：终端、文件列表、代码编辑器、监控与 Docker 直接铺满各自 Pane，靠 1px 细边与色阶对比建立层级，不使用外边距卡片堆叠。
2. **语义克制**：结构强调使用 Indigo（`#5E6AD2`），活动终端与技术指标使用 Cyan（`#38BDF8`），外部 Agent 会话独占 Violet（`#A78BFA`）。
3. **状态可读**：状态色必须同时搭配文字、标签或圆点形态传达，不依赖颜色单独表达语义。

---

## Color Tokens

所有色值直接对齐 `design/v2-demos/03-modern-dark.html` 的 `:root` 变量。

### Surfaces & Borders

| Token | Value | Use |
|---|---|---|
| `--bg-app` | `#0B0C0F` | 主工作区、Tab 工具栏、表格底色 |
| `--bg-sidebar` | `#111318` | 左侧 248px 服务器导航栏 |
| `--bg-elevated` | `#14171D` | 激活 Tab、次级按钮、KPI 卡片 |
| `--bg-subtle` | `#0F1116` | 工作区顶栏、Pane 工具栏、空状态背景 |
| `--bg-hover` | `rgba(255, 255, 255, 0.045)` | 列表行、Tab、按钮悬停填充 |
| `--bg-active` | `rgba(94, 106, 210, 0.17)` | 侧栏选中服务器行底色 |
| `--border` | `rgba(255, 255, 255, 0.08)` | 常规 1px 发丝线、面板分隔 |
| `--border-strong` | `rgba(255, 255, 255, 0.14)` | 激活 Tab 描边、次级按钮边框、模态框边框 |
| `--term-bg` | `#090A0D` | 终端内容区与 Tree-sitter 编辑器底色 |
| `--term-bar` | `#101218` | 终端内部 Session 标签栏 |
| `status-bar / input-bar` | `#0E1015` | 底部 28px 状态栏、终端底部输入条 |
| `palette-surface` | `#14171F` | 命令面板（Cmd/Ctrl+K）弹层底色 |
| `toast-surface` | `#1E222D` | Toast 提示底色 |

### Typography Colors

| Token | Value | Use |
|---|---|---|
| `--text-primary` | `#ECEFF4` | 主文本、服务器名、关键数值 |
| `--text-secondary` | `#A6AFBF` | 次级文本、非激活 Tab、状态栏文字 |
| `--text-muted` | `#6A7285` | 分组标题、主机元信息、快捷键提示、表头 |
| `--term-fg` | `#E6EAF2` | 终端正文前景色 |
| `--term-muted` | `#6E768A` | 终端非激活标签、弱提示文字 |

### Accent & Semantic Colors

| Token | Hex | Soft Tint | Use |
|---|---|---|---|
| `--accent` / `--accent-bright` | `#5E6AD2` / `#7C87F2` | `rgba(94, 106, 210, 0.18)` | 主按钮、焦点框、分栏拖拽条悬停、选中分栏标签 |
| `--cyan` | `#38BDF8` | `rgba(56, 189, 248, 0.12)` | 终端提示符/光标、指标进度条、语言标签、面包屑根徽章 |
| `--agent` | `#A78BFA` | `rgba(167, 139, 250, 0.16)` | 外部 AI Agent 会话徽章、脉冲圆点、终端元数据边线、代码关键字高亮 |
| `--ok` | `#34D399` | `rgba(52, 211, 153, 0.13)` | 已连接状态、运行中容器、CLI IPC 开启开关、字符串高亮 |
| `--warn` | `#FBBF24` | `rgba(251, 191, 36, 0.14)` | 告警/降级、未保存标记、已停止容器 |
| `--danger` | `#F87171` | `rgba(248, 113, 113, 0.15)` | 断线/错误、删除操作、一键熔断按钮 |

### Syntax Highlighting (Tree-sitter Editor)

| Token | Hex | Use |
|---|---|---|
| Comment | `#5C6578`（斜体） | 注释 |
| Keyword | `#A78BFA`（加粗） | 关键字 / 指令名 |
| String | `#34D399` | 字符串字面量 |
| Number | `#38BDF8` | 数字与端口 |
| Default | `#ECEFF4` | 常规代码与键名 |

---

## Typography

- **UI 字体栈**：`Inter`, `-apple-system`, `BlinkMacSystemFont`, `"PingFang SC"`, `"Segoe UI"`, `sans-serif`。
- **等宽字体栈**：`JetBrains Mono`, `"IBM Plex Mono"`, `"SF Mono"`, `ui-monospace`, `monospace`，默认开启 **`tabular-nums`**（等宽数字对齐，避免监控、文件大小、时间列抖动）。
- **字号层级**：
  - `9–9.5px`：紧凑徽章（`AI` 小胶囊、品牌标签）
  - `10–10.5px`：分组标题（`letter-spacing: 0.05em`）、表头、主机元信息、KPI 标签、键盘提示
  - `11–11.5px`：状态栏、副标题、小按钮、终端标签、路径面包屑
  - `12–12.5px`：常规 UI 正文、表格单元格、终端正文（行高 `1.65`）、代码编辑器（行高 `1.65`）
  - `13px`：品牌名
  - `15.5px`：工作区顶部服务器标题
  - `19px`：监控 KPI 主数值

---

## Layout & Dimensions

```text
┌──────────┬──────────────────────────────────────────────────────────┐
│          │ Workspace Topbar (#0F1116, title / metrics / actions)   │
│ Sidebar  ├──────────────────────────────────────────────────────────┤
│  248px   │ Workspace Tabs & Split Toolbar (38px, #0B0C0F)          │
│ #111318  ├───────────────────────────────┬──────────────────────────┤
│          │ Primary Pane (Terminal etc.)  │ Split Pane (optional)    │
│          │ (zero-margin, #090A0D/#0B0C0F)│ resizer: 5px             │
│          ├───────────────────────────────┴──────────────────────────┤
│          │ Status Bar (28px, #0E1015, IPC switch & kill switch)     │
└──────────┴──────────────────────────────────────────────────────────┘
```

- **Sidebar（固定 248px）**：
  - 顶部区域包含窗口控制占位与 Harbor 品牌标识（`19×19` 圆角 `4px`，`#5E6AD2 → #38BDF8` 标识块或单色应用图标）。
  - 搜索框（高 `30px`，底色 `#0B0C0F`，焦点边框 `#7C87F2`）与 `⌘K` / `Ctrl+K` 命令面板按钮。
  - 分组服务器列表：每行圆点状态指示（`6px`）+ 服务器名（可选紫色 `AI` 迷你胶囊）+ 等宽 `user@host:port` + 最近连接事实。
  - 底部操作条：`+ 添加服务器`、`导入 SSH Config`。
- **Workspace Topbar（`#0F1116`）**：
  - 左侧：服务器名称（`15.5px`）、连接状态胶囊（`已连接` / `未连接` / `● AI · <agent>`）、等宽地址与系统信息副标题。
  - 右侧：紧凑型实时指标条（CPU / 内存 / 磁盘，`82px` 宽，`4px` 高进度条）+ 快捷连接/断开/刷新动作。
- **Tab / Split 工具栏（固定 38px）**：
  - 左侧四个视图 Tab：**终端 / 文件 / 监控 / Docker**（`26px` 高，激活项 `#14171D` 背景 + `--border-strong` 描边 + `#FFFFFF` 文字）。
  - 右侧分栏选择器（单栏 / `终端+文件` / `终端+监控` / `终端+Docker` 等快捷切换 Chip）。
- **零边距可拖拽分栏**：
  - 主副 Pane 之间无卡片外边距，仅使用 `5px` 分割拖拽条（`split-resizer`），默认显示 `1px` 细线（`--border`），悬停时高亮为 `--accent`（`#5E6AD2`）。
- **终端与内部标签栏**：
  - `34px` 终端标签栏（`#101218`），支持多达 8 个并发 Session 标签与 `+` 新建按钮。
  - **Agent 实时终端徽章**：当某个 Session 由 `harbor` CLI 打开并标记 `is_agent = true` 时，标签激活态采用 `--agent-soft` 背景与 `rgba(167,139,250,0.45)` 边框，展示带呼吸脉冲的 `6px` 紫色圆点及 **`● AI · <agent>`** 标签；侧栏对应服务器同步显示紧凑 `AI` 胶囊；终端内 Agent 元信息提示条左侧使用 `2px solid #A78BFA` 强调线。
  - 底部可选 `34px` 快速命令输入条（`#0E1015`），常规交互直接写入 `alacritty_terminal` PTY；用户可随时键入或按 `Ctrl+C` 无阻塞接管。
- **底部状态栏（固定 28px，`#0E1015`）**：
  - 左侧：当前服务器连接状态点 + 延迟/会话计数 + 活跃 Agent 会话指示。
  - 右侧：**CLI 控制面状态指示**、**CLI IPC 总开关**（`26×14px` 胶囊开关，开启为 `--ok` `#34D399`）、**一键熔断** 危险操作按钮（`--danger-soft` 底色 + `--danger` 文字与描边）。

---

## Radii & Borders

- `--radius-sm`：`5px`（按钮、输入框、侧栏行、Tab、Palette 列表项）
- `--radius-md`：`7px`（KPI 卡片）
- 弹层容器：命令面板 `9px`，Toast `6px`，徽章/标签 `3–4px`，圆点与 Switch 轨道为全圆角（`999px`）。
- 所有容器优先使用 1px 半透明白边（`rgba(255,255,255,0.08)` 或 `0.14`），仅浮层（命令面板、Toast）允许投影。

---

## GPUI（`gpui-kit` / `gpui-component`）Theme Mapping

在 `apps/harbor-gpui` 中，应将本规范色值集中定义在单一主题模块中（禁止在业务视图散落硬编码 hex），并映射到 `gpui-kit` / `gpui-component` 的 `ThemeColor` 与自定义 Obsidian token 结构体：

| GPUI / ThemeColor 字段 | Obsidian 值 | 说明 |
|---|---|---|
| `background` | `rgb(0x0B0C0F)` | 主工作区底色（`--bg-app`） |
| `sidebar` | `rgb(0x111318)` | 侧栏底色（`--bg-sidebar`） |
| `secondary` / `popover` | `rgb(0x14171D)` | 激活 Tab、按钮、KPI 卡片（`--bg-elevated`） |
| `title_bar` / `muted` | `rgb(0x0F1116)` | 顶栏、Pane 工具栏（`--bg-subtle`） |
| `foreground` | `rgb(0xECEFF4)` | 主文字（`--text-primary`） |
| `muted_foreground` | `rgb(0xA6AFBF)` / `rgb(0x6A7285)` | 次级文字与弱提示文字 |
| `border` | `rgba(0xFFFFFF14)` | 约 `8%` 白边（`--border`） |
| `input` | `rgba(0xFFFFFF24)` | 约 `14%` 白边（`--border-strong`） |
| `primary` | `rgb(0x5E6AD2)` | Indigo 主强调（`--accent`） |
| `accent` | `rgba(0x5E6AD22B)` | 约 `17%` Indigo 选中填充（`--bg-active`） |
| `ring` | `rgb(0x7C87F2)` | 键盘焦点环（`--accent-bright`） |
| `info` | `rgb(0x38BDF8)` | Cyan 指标与提示（`--cyan`） |
| `success` | `rgb(0x34D399)` | Emerald 健康与 IPC 开启（`--ok`） |
| `warning` | `rgb(0xFBBF24)` | Amber 警告与未保存（`--warn`） |
| `danger` | `rgb(0xF87171)` | Coral 危险与一键熔断（`--danger`） |
| 自定义 `agent` / `agent_soft` | `rgb(0xA78BFA)` / `rgba(0xA78BFA29)` | Agent 会话专用紫色通道 |
| 自定义 `terminal_bg` / `terminal_bar` / `terminal_fg` | `rgb(0x090A0D)` / `rgb(0x101218)` / `rgb(0xE6EAF2)` | `alacritty_terminal` 画布与标签栏 |
| 自定义 `status_bar` | `rgb(0x0E1015)` | 底部 28px 状态栏与终端输入条 |

实现约束：

- 分栏、侧栏与终端区域使用 flex 布局 + `min_h_0` / `min_w_0` 裁剪，避免外层滚动条。
- 数值类 Text 元素统一启用等宽字体与 tabular figures；CJK 回退字体必须保证中文输入法预编辑文本（IME preedit）清晰可见。
- 动画仅限极克制的微交互（如 Agent 脉冲圆点、hover 背景过渡 `<= 150ms`），禁止弹跳与大面积模糊滤镜。
- **App Icon**：复用 `assets/icons/app-icon.svg`、`icon.icns`、`icon.ico` 及各尺寸 PNG，供 `Packager.toml` 打包 macOS 与 Windows 应用图标。

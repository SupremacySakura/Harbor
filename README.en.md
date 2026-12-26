<div align="center">

<img src="./assets/icons/icon.png" width="96" alt="Harbor application icon" />

# Harbor

**A local-first pure-Rust SSH desktop operations workbench. Built natively with GPUI, treating each server as the single source of context for terminal, files, monitoring, and Docker, paired with an OS-user-isolated `harbor` CLI control plane.**

[![Release](https://img.shields.io/github/v/release/SupremacySakura/Harbor?style=flat-square&color=E85D04&label=release)](https://github.com/SupremacySakura/Harbor/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/SupremacySakura/Harbor/ci.yml?branch=master&style=flat-square&label=ci)](https://github.com/SupremacySakura/Harbor/actions/workflows/ci.yml)
[![macOS](https://img.shields.io/badge/macOS-Metal-111111?style=flat-square&logo=apple&logoColor=white)](#download-prebuilt-releases)
[![Windows](https://img.shields.io/badge/Windows-DirectX%2011-0078D6?style=flat-square&logo=windows&logoColor=white)](#download-prebuilt-releases)
[![Rust](https://img.shields.io/badge/Rust-GPUI-5E6AD2?style=flat-square&logo=rust&logoColor=white)](#architecture)
[![License](https://img.shields.io/badge/license-MIT-2D7D5B?style=flat-square)](./LICENSE)

[简体中文](./README.md) | English

</div>

---

## Why Harbor?

Managing multiple Linux servers usually scatters terminal, SFTP, resource monitoring, and Docker workflows across separate tools. Harbor makes the server the sole first-class entity: pick a host on the left and work inside one native GPUI workspace with tabs or zero-margin resizable split panes on the right.

Starting with v0.2, Harbor replaces its WebView/Tauri/Node toolchain with a **100% pure-Rust Cargo workspace** (GPUI + `alacritty_terminal` + `russh` + `sqlx`):

- No cloud account or team server required; keeps the existing `com.harbor.desktop` data directory (`harbor.sqlite3` and `known_host_keys`).
- Passwords, private keys, and passphrases live exclusively in the OS credential store; SQLite stores only a nullable `secret_ref`.
- Ships with a companion **`harbor` CLI** so external AI coding assistants (such as Claude Code or Codex) can collaborate inside **live, visible terminal sessions** with instant human takeover and a one-click kill switch.

The interface follows the **Obsidian** modern dark workbench design system: zero-margin dark split panes, Indigo/Cyan/Violet semantic hierarchy, and tabular numerals. See [`docs/DESIGN.md`](./docs/DESIGN.md) for the authoritative visual spec and [`design/v2-demos/03-modern-dark.html`](./design/v2-demos/03-modern-dark.html) for the reference mockup.

<sub><i>The historical v0.1 monitoring screenshot (synthetic data) remains archived at [`docs/assets/harbor-monitor.png`](./docs/assets/harbor-monitor.png).</i></sub>

---

## Features

| Capability | Description |
| --- | --- |
| **Server catalog & import** | Browse by group, search, pin favorites, and sort by recent connections. Safely preview and batch-import explicit `Host` entries from `~/.ssh/config` without copying private keys or trusting host keys automatically. |
| **Native multi-tab terminal** | Powered by `alacritty_terminal` and rendered with GPUI. Up to 8 concurrent sessions per server, CJK IME support, paste guard, OSC-7 working directory tracking, and in-memory command history. |
| **Zero-margin split panes** | Switch seamlessly between single-pane and resizable dual-pane layouts (Terminal + Files/Editor, Terminal + Monitor, Terminal + Docker) via a 5px divider without tearing down view state. |
| **SFTP & Tree-sitter editor** | Browse, upload, download, create, rename, delete, and edit text files in place. Uploads and file renames use no-overwrite atomic commits; CLI writes support `expected_sha256`. Built-in Tree-sitter highlighting for Bash, YAML, TOML, SQL, Markdown, and JS/TS. |
| **System monitoring** | Live CPU, memory, disk, load, uptime, and Top 10 processes. Sampled every 2 seconds and kept in memory only (last 5 minutes / ~150 points). |
| **Docker management** | List containers, inspect logs, `start` / `stop` / `restart`, and `exec` directly into a terminal session. |
| **Companion `harbor` CLI** | Local OS-user-isolated NDJSON IPC control plane (zero TCP ports, zero secret exposure). External agent terminals render with a pulsing violet `● AI · <agent>` badge. |
| **Keyboard-first control** | `Cmd+K` / `Ctrl+K` command palette for quick switching, adding hosts, or importing SSH Config; bottom 28px status bar hosts the **CLI IPC master toggle** and **kill switch**. |

---

## Architecture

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
                   │ CliControlGate (master toggle / kill switch)
┌──────────────────▼─────────────────────────────────────────────┐
│ crates/app-core (harbor-app-core) — UI-agnostic orchestration  │
├────────────────────────────────────────────────────────────────┤
│  domain           Server/Group domain models and CoreError     │
│  ssh-core         russh / russh-sftp / known_hosts / RemotePath│
│  remote-adapters  Linux / systemd / Docker adapters            │
│  persistence      SQLite + sqlx migrations and repositories    │
│  secrets          macOS Keychain / Windows Credential Manager  │
└──────────────────┬─────────────────────────────────────────────┘
                   │ SSH / SFTP
            ┌──────▼───────┐
            │ Linux Server │
            └──────────────┘
```

See [`docs/adr/0005-gpui-pure-rust-and-cli-control-plane.md`](./docs/adr/0005-gpui-pure-rust-and-cli-control-plane.md) and [`docs/architecture/security-boundaries.md`](./docs/architecture/security-boundaries.md) for architectural decisions and trust boundaries.

---

## Quick Start

### Download prebuilt releases

Open [**GitHub Releases**](https://github.com/SupremacySakura/Harbor/releases/latest) and download the installer for your platform (each package bundles both `harbor-desktop` and the companion `harbor` CLI):

| Platform | Asset |
| --- | --- |
| macOS Apple Silicon | `Harbor_*_aarch64.dmg` / `Harbor-aarch64-apple-darwin.app.zip` |
| macOS Intel | `Harbor_*_x64.dmg` / `Harbor-x86_64-apple-darwin.app.zip` |
| Windows x64 | `Harbor_*_x64-setup.exe` (NSIS) or `Harbor_*_x64_*.msi` (WiX) |

Every release includes `SHA256SUMS.txt`. Verify integrity before installing:

```bash
shasum -a 256 -c SHA256SUMS.txt
```

Release binaries are not yet Apple-notarized or Windows code-signed:

- **macOS** — if Gatekeeper blocks the app, right-click `Harbor.app` in Finder and choose **Open**, or remove the quarantine attribute after verifying the checksum:

  ```bash
  xattr -dr com.apple.quarantine /Applications/Harbor.app
  ```

- **Windows** — if SmartScreen appears, confirm the file came from this repository and passes SHA-256 verification, then choose **More info → Run anyway**.

### Build and run from source

Requirements:

- Rust `stable` (`rustup` reads `rust-toolchain.toml` and installs `rustfmt` and `clippy`)
- macOS: Xcode Command Line Tools
- Windows: Microsoft C++ Build Tools (MSVC toolchain)

```bash
git clone https://github.com/SupremacySakura/Harbor.git
cd Harbor

# Launch the GPUI desktop workbench
cargo run -p harbor-gpui --bin harbor-desktop

# In another terminal, inspect the companion CLI
cargo run -p harbor-cli --bin harbor -- --help
```

### Package installers with `cargo-packager`

```bash
cargo install cargo-packager --locked
cargo build --release --locked -p harbor-gpui -p harbor-cli
cargo packager --release
```

Packaging is configured in [`Packager.toml`](./Packager.toml); bundles are written to `dist/`.

---

## `harbor` CLI Examples

Every subcommand supports the global flags `--json` (structured JSON output), `--endpoint <PATH_OR_PIPE>` (override default local IPC endpoint), and `--launch` (start Harbor desktop automatically if it is not running and wait until ready):

```bash
# Check IPC and runtime status (auto-launching Harbor desktop if needed)
harbor --launch status

# List groups and add server metadata (secrets are configured only in the desktop OS credential store)
harbor group list --json
harbor group add Production --sort-order 10
harbor server add --name prod-web-01 --host 10.0.0.10 --user deploy --auth-type key --group Production

# List configured servers (never exposes passwords, keys, or Keychain secrets)
harbor server list --json

# Open a visible Agent-labeled terminal session in a split pane
harbor term open prod-web-01 --agent-name claude-code --split --json

# Send a command, wait for output to settle, and read the last 40 lines
harbor term send <session-id> "systemctl status nginx --no-pager" --json
harbor term wait <session-id> --idle-ms 800 --timeout-ms 10000 --json
harbor term read <session-id> --lines 40 --json
```

Agent-opened terminals show a pulsing violet **`● AI · <agent>`** badge. You can type directly or press `Ctrl+C` to take over at any moment, and use the bottom 28px status bar to toggle **CLI IPC** or trigger the **kill switch**.

---

## Security Model

| Boundary | Constraint |
| --- | --- |
| **System credential store** | Passwords, private-key material, and passphrases are written only to macOS Keychain or Windows Credential Manager. SQLite stores only a nullable `secret_ref`. |
| **Host identity** | Unknown host keys block the connection until explicitly trusted; changed keys block by default and require explicit confirmation bound to the previous fingerprint. |
| **OS-user-isolated IPC** | Unix Domain Socket `<data_dir>/com.harbor.desktop/harbor.sock` (`0o600`) on Unix and Windows Named Pipe `\\.\pipe\harbor-desktop-<user>` (`reject_remote_clients(true)`). **Zero TCP listeners**; frame size capped at `4 MiB`. |
| **Zero secret exposure** | IPC commands and DTOs never read or return passwords, private keys, passphrases, or Keychain contents. |
| **CLI control gate** | `CliControlGate` provides an atomic-generation master toggle and kill switch that immediately aborts live IPC connections and rejects subsequent calls with `permission_denied`. |
| **Remote paths & atomic commits** | All SFTP paths pass through `RemotePath::try_new`. Uploads and file renames use no-overwrite commits with rollback on failure; CLI file writes support `expected_sha256`. |
| **Pure tool boundary** | Per [ADR 0001](./docs/adr/0001-remove-ai-and-task-engine.md), Harbor embeds no LLM, model settings, approval workflows, or audit database. |

---

## Testing & Verification

| Command | Scope |
| --- | --- |
| `cargo fmt --check` | Workspace Rust formatting check |
| `cargo clippy --workspace --all-targets -- -D warnings` | Static analysis with warnings denied |
| `cargo test --workspace` | Domain, SSH/SFTP, SQLite, adapters, IPC, CLI, and desktop tests |
| `cargo build --workspace` | Full workspace build |

CI ([`.github/workflows/ci.yml`](./.github/workflows/ci.yml)) runs these checks on both `macos-15` and `windows-2025`. Automated tests do not replace manual verification against real SSH/SFTP hosts, OS credential stores, and native desktop windows.

---

## Project Layout

```text
Harbor/
├── apps/
│   ├── harbor-gpui/          # Pure-Rust GPUI desktop app (harbor-desktop)
│   └── harbor-cli/           # Companion CLI control plane (harbor)
├── crates/
│   ├── domain/               # Server/Group domain models and errors
│   ├── ssh-core/             # SSH/SFTP/connection management/known_hosts
│   ├── remote-adapters/      # Linux/systemd/Docker adapters
│   ├── persistence/          # SQLite, migrations, and repositories
│   ├── secrets/              # Keychain / Credential Manager adapters
│   ├── app-core/             # UI-agnostic orchestration layer
│   ├── harbor-ipc/           # Local OS-user NDJSON IPC & CliControlGate
│   └── harbor-terminal/      # alacritty_terminal wrapper
├── assets/icons/             # Cross-platform app icons
├── design/                   # Reference mockups (incl. v2-demos/03-modern-dark.html)
├── docs/                     # DESIGN.md, PRODUCT.md, architecture, ADRs, QA, release docs
├── Packager.toml             # cargo-packager bundling configuration
├── GLOSSARY.md
├── CHANGELOG.md
└── LICENSE
```

---

## Troubleshooting

**macOS says the app is damaged or cannot verify the developer.**

The DMG and `.app.zip` are not notarized by Apple yet. Verify `SHA256SUMS.txt`, right-click the app and choose **Open**, or remove the quarantine attribute as shown above.

**Windows SmartScreen blocks the app.**

Confirm the installer came from this repository and matches `SHA256SUMS.txt`, then select **More info → Run anyway**.

**Does `harbor` CLI open a network port or expose SSH credentials?**

No. IPC uses only OS-user-isolated Unix Domain Sockets (`0o600`) or Windows Named Pipes (`reject_remote_clients(true)`), never binds TCP ports, and never exposes credential-store secrets.

**How do I immediately stop an external agent from controlling terminals?**

Toggle off **CLI IPC** or click the **kill switch** in the bottom 28px status bar. Active IPC connections abort immediately and subsequent requests fail with `permission_denied`. You can also type or press `Ctrl+C` inside any terminal to take over directly.

**Why does a changed host key block the connection?**

Harbor never silently trusts a changed host key. Confirm that the server was reinstalled or rotated its key, then review and explicitly update trust in the connection flow.

---

## Contributing

Issues and pull requests are welcome. Please read [`AGENTS.md`](./AGENTS.md) before contributing:

- Use Conventional Commits with a lowercase English kebab-case scope; Chinese subjects and bodies are the repository default.
- When adding or changing an IPC command, update `crates/harbor-ipc`, `apps/harbor-gpui/src/ipc_bridge.rs`, `apps/harbor-cli`, and their unit tests together.
- Do not paste passwords, private keys, tokens, server addresses, or sensitive logs into public issues.

More documentation:

- [Obsidian design system](./docs/DESIGN.md)
- [Product specification](./docs/PRODUCT.md)
- [ADR 0005: Pure-Rust GPUI & CLI control plane](./docs/adr/0005-gpui-pure-rust-and-cli-control-plane.md)
- [Security boundaries](./docs/architecture/security-boundaries.md)
- [SSH compatibility](./docs/architecture/ssh-compatibility.md)
- [Release process](./docs/releasing.md)
- [Domain glossary](./GLOSSARY.md)

---

## License

Harbor is licensed under the [MIT License](./LICENSE).

Copyright (c) 2026 SupremacySakura

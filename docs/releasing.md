# Harbor 发布流程

Harbor 使用 GitHub Actions 的 tag 工作流与 `cargo-packager` 发布纯 Rust 桌面安装包（内含 `harbor-desktop` 桌面应用与伴生 `harbor` CLI）。发布由 `vX.Y.Z` 标签触发，不依赖本地打包产物。

## 发布前

1. 同步更新以下版本号（须与标签 `vX.Y.Z` 去除 `v` 前缀后完全一致，CI 会自动校验）：
   - `apps/harbor-gpui/Cargo.toml` 的 `[package].version`
   - `apps/harbor-cli/Cargo.toml` 的 `[package].version`
   - `Packager.toml` 的 `version`
2. 在 `CHANGELOG.md` 添加 `## [vX.Y.Z] - YYYY-MM-DD` 段落，说明相对上一版本的差异。
3. 运行提交前检查：

   ```bash
   cargo fmt --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo build --release --locked -p harbor-gpui -p harbor-cli
   ```

4. （可选）本地验证打包配置：

   ```bash
   cargo install cargo-packager --locked
   cargo packager --release
   ```

   打包配置文件为 [`Packager.toml`](../Packager.toml)，产物输出到 `dist/`。

## 创建标签与 Release

提交改动后创建附注标签并推送：

```bash
git tag -a vX.Y.Z -m "Harbor vX.Y.Z"
git push origin master
git push origin vX.Y.Z
```

标签推送会触发 `.github/workflows/release.yml`：

- 校验标签 `vX.Y.Z` 与 `apps/harbor-gpui/Cargo.toml`、`apps/harbor-cli/Cargo.toml`、`Packager.toml` 版本一致
- 使用 `cargo build --release --locked` 构建 `harbor-gpui`（`harbor-desktop`）与 `harbor-cli`（`harbor`）
- 调用 `cargo packager --release` 打包：
  - macOS Apple Silicon（`aarch64-apple-darwin`）：`.dmg` 与 `.app.zip`
  - macOS Intel（`x86_64-apple-darwin`）：`.dmg` 与 `.app.zip`
  - Windows x64（`x86_64-pc-windows-msvc`）：WiX `.msi` 与 NSIS `.exe`
- 校验产物数量（2 个 DMG、2 个 `.app.zip`、1 个 MSI、1 个 EXE）并生成 `SHA256SUMS.txt`
- 从 `CHANGELOG.md` 提取对应版本段落，创建或更新 GitHub Release

工作流也可在标签已存在后手动重跑：

```bash
gh workflow run release.yml -f tag=vX.Y.Z
```

## 签名与凭据

当前发布工作流不读取 Apple 签名证书、公证凭据或 Windows 代码签名密钥，生成的安装包未签名。首次启动时的 Gatekeeper / SmartScreen 提示属于预期行为，README 提供了对应说明。

如后续接入平台签名，应通过 GitHub Actions Secrets 注入证书，并保持工作流权限为 `contents: read`；只有发布 job 获得 `contents: write`。不得把证书、密码或 Token 提交到仓库。

## 发布后检查

- Release 包含 2 个 macOS DMG、2 个 macOS `.app.zip`、1 个 Windows MSI、1 个 Windows NSIS 安装器与 `SHA256SUMS.txt`。
- Release Notes 与 `CHANGELOG.md` 对应版本一致。
- 下载安装包后校验：

  ```bash
  shasum -a 256 -c SHA256SUMS.txt
  ```

- 在 macOS 与 Windows 各执行一次安装、首次启动、Keychain / Credential Manager 读写、真实 SSH 连接，以及伴生 `harbor status` / `harbor term` CLI 控制面与一键熔断验收。

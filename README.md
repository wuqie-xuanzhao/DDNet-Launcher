# DDNet Launcher

[中文](#中文) | [English](#english)

## 中文

DDNet Launcher 是面向 DDNet 玩家的第三方桌面启动器与客户端管理器。

纯 Rust 桌面应用：界面基于 `nsh`

### 核心能力

- 客户端管理：识别本机 QmClient、DDNet Vanilla、QmClient Nightly 和其他兼容客户端，支持常见安装位置、QmClient 安装特征文件、Windows 卸载注册表目录扫描与手动目录登记。
- 启动管理：保存默认客户端、校验启动路径、启动客户端并检测运行状态。
- 更新下载：通过自维护 manifest、官网或显式配置的镜像检查更新。
- 安装管理：下载任务、sha256 校验、解压、安装事务、安装历史与回滚、失败恢复。
- 设置与引导：首次引导、网络路由、更新源、个人资料与快捷方式创建。
- Windows 优先：优先适配 Windows 路径、进程和无边框窗口行为。

### 技术栈

- 语言：Rust 2021（workspace，MSRV 1.97）
- 桌面 UI：`nsh`（纯 Rust，`nsh-platform-windows`，GPU/CPU 原生渲染）
- 运行时：Tokio、Reqwest、Serde、SQLite（`rusqlite`）
- 其他：`walkdir`（常见目录浅层扫描）、`pelite`（PE 版本信息解析）、`rfd`（Windows 原生文件夹选择器）
- 任务入口：`Makefile`（PowerShell 7；`check-lint` 通过 Git Bash 运行统一门禁）

### 目录结构

```text
DDNet-Launcher/
├── src/
│   ├── main.rs              # 二进制入口（Windows GUI 子系统，无控制台）
│   ├── lib.rs               # 库入口与模块导出
│   ├── ui/                  # nsh 界面：页面、状态、主题、弹窗、标题栏
│   ├── service/             # 应用服务：扫描、下载、安装、系统操作
│   ├── registry/            # SQLite 注册表、设置、历史与任务恢复
│   ├── download/            # 下载、校验、解压、竞速与安装事务
│   └── test/                # 单元 / 集成 / e2e 测试与 fixture
├── assets/                  # 应用图标
├── nsh.json                 # nsh 应用元数据
├── theme.json               # 设计令牌参考
├── scripts/check_lint.sh    # 统一质量门禁
├── Makefile                 # 统一命令入口
└── docs/superpowers/        # 历史 PRD、调研与计划
```

### 开发命令

```powershell
make build          # cargo build --workspace
make build-release  # cargo build --workspace --release
make installer      # 构建 release 后生成 dist/ddnet-launcher-<ver>-windows-x64-setup.exe（需要 Inno Setup 6.5+ / 7）
make run            # 启动桌面应用（等价 make dev）
make check          # cargo check --workspace --all-targets
make fmt            # cargo fmt --all
make test           # cargo test --workspace
make check-lint     # 完整门禁：fmt + clippy + test + audit + 结构扫描

make version-show   # 查看 Cargo.toml、nsh.json、Cargo.lock 中的当前版本
make version-check  # 校验版本一致；可加 TAG=vX.Y.Z 校验发布 tag
make bump-version PART=patch  # 同步递增版本；也支持 VERSION=x.y.z、BUILD=N、DRY_RUN=1
make deps-check     # 查看可用的兼容依赖更新；可加 OFFLINE=1
make deps-upgrade   # 升级兼容依赖并默认运行 cargo check；可加 SKIP_CHECK=1
make deps-bump PKG=serde VER=1.0.229  # 同步更新指定直接依赖声明与锁文件
```

`make check-lint` 需要可用的 Bash（Git Bash、WSL Bash 或 PATH 中的 `bash`）以及 PowerShell 7（`pwsh`）。`cargo audit` 为可选步骤，缺失时会给出 WARN 并跳过。

`make bump-version` 需要指定 `PART=patch|minor|major` 或 `VERSION=x.y.z`；默认自动将 `nsh.json` 的 `build` 加 1，可用 `BUILD=N` 指定，`DRY_RUN=1` 只预览。`make deps-bump` 只接受 `Cargo.toml` 中直接声明的依赖；`nsh-*` 依赖存在本地 vendor 补丁时，不会自动跨 breaking 版本升级。

### 验证

默认验收入口为：

```powershell
make check-lint
```

该命令统一运行 Rust 格式检查、Clippy、Rust 测试、依赖安全审计（可选）、结构扫描、公共 API 文档检查与占位符扫描。只要汇总中 `FAIL: 0`，即视为门禁通过；新增的 WARN 应在提交前处理或说明。

## English

DDNet Launcher is a third-party desktop launcher and client manager for DDNet players.

A pure Rust desktop application: the UI is built on `nsh`.

### Core Capabilities

- Client management: detects local QmClient, DDNet Vanilla, QmClient Nightly, and other compatible clients via common install locations, QmClient installation markers, Windows uninstall registry entries, and manual directory registration.

### Tech Stack

- Language: Rust 2021 (workspace, MSRV 1.97)
- Desktop UI: `nsh` (pure Rust, `nsh-platform-windows`, GPU/CPU native rendering)
- Runtime: Tokio, Reqwest, Serde, SQLite (`rusqlite`)
- Other: `walkdir` (common-directory shallow scan), `pelite` (PE version info parsing), `rfd` (native Windows folder picker)
- Task runner: `Makefile` (PowerShell 7; `check-lint` runs through Git Bash)

### Development Commands

```powershell
make build
make build-release
make installer
make run
make check
make fmt
make test
make check-lint

make version-show
make version-check
make version-check TAG=v0.1.0
make bump-version PART=patch
make bump-version VERSION=0.2.0 BUILD=5
make bump-version PART=minor DRY_RUN=1
make deps-check OFFLINE=1
make deps-upgrade
make deps-upgrade SKIP_CHECK=1
make deps-bump PKG=serde VER=1.0.229
```

`make bump-version` accepts either `PART=patch|minor|major` or `VERSION=x.y.z`; `BUILD=N` overrides the automatic build increment and `DRY_RUN=1` previews without writing. `make deps-bump` updates declared direct dependencies and the lockfile; `nsh-*` dependencies with a vendored patch are not automatically moved across breaking versions.

### Verification

```powershell
make check-lint
```

It runs Rust formatting, Clippy, Rust tests, optional dependency audit, structural scans, public API documentation checks, and placeholder scans. The gate passes when the summary reports `FAIL: 0`; newly introduced WARN items should be addressed or explained.

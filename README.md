# DDNet Launcher

[中文](#中文) | [English](#english)

## 中文

DDNet Launcher 是面向 DDNet / QmClient 玩家的第三方桌面启动器与客户端管理器。项目不替代 QmClient 的开发、构建或发布流程，而是为最终用户提供客户端发现、注册、启动、更新下载、安装与回滚管理。

当前已迁移为纯 Rust 桌面应用：界面基于 `nsh`（`nsh-core` / `nsh-base` / `nsh-platform-windows` 0.10.1），业务层继续复用原有 Rust 服务、注册表与下载安装事务，不再依赖 Tauri、React、TypeScript、Bun 或系统 WebView。

### 核心能力

- 客户端管理：识别本机 QmClient、DDNet Vanilla、QmClient Nightly 和其他兼容客户端，支持全盘扫描与手动目录登记。
- 启动管理：保存默认客户端、校验启动路径、启动客户端并检测运行状态。
- 更新下载：通过自维护 manifest、官网或显式配置的镜像检查更新。
- 安装管理：下载任务、sha256 校验、解压、安装事务、安装历史与回滚、失败恢复。
- 设置与引导：首次引导、网络路由、扫描参数、更新源、个人资料与快捷方式创建。
- Windows 优先：优先适配 Windows 路径、进程和无边框窗口行为。

### 技术栈

- 语言：Rust 2021（workspace，MSRV 1.97）
- 桌面 UI：`nsh`（纯 Rust，`nsh-platform-windows`，GPU/CPU 原生渲染）
- 运行时：Tokio、Reqwest、Serde、SQLite（`rusqlite`）
- 其他：`ntfs-search`（本地路径 crate，MFT / USN / WalkDir 扫描）
- 任务入口：`Makefile`（PowerShell；`check-lint` 通过 Git Bash 运行统一门禁）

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
├── crates/ntfs-search/      # 本地文件系统扫描 crate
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
make run            # 启动桌面应用（等价 make dev）
make check          # cargo check --workspace --all-targets
make fmt            # cargo fmt --all
make test           # cargo test --workspace
make check-lint     # 完整门禁：fmt + clippy + test + audit + 结构扫描
```

`make check-lint` 需要可用的 Bash（Git Bash、WSL Bash 或 PATH 中的 `bash`）。`cargo audit` 为可选步骤，缺失时会给出 WARN 并跳过。

### 验证

默认验收入口为：

```powershell
make check-lint
```

该命令统一运行 Rust 格式检查、Clippy、Rust 测试、依赖安全审计（可选）、结构扫描、公共 API 文档检查与占位符扫描。只要汇总中 `FAIL: 0`，即视为门禁通过；新增的 WARN 应在提交前处理或说明。

### 设计与流程文档

- UI 设计规范：`docs/DESIGN_SYSTEM.md`
- 启动器使用流程与恢复路径：`docs/UX_FLOWS.md`

### 数据迁移

首次启动新命名版本时，如果数据目录存在旧版 `ddnet-manager.sqlite` 且尚无 `ddnet-launcher.sqlite`，启动器会先复制到临时文件再原子迁移，并保留旧数据库作为备份；安装残留目录的 `.ddnet-manager-rollback-*` 等历史标记继续兼容识别。

### 关联项目

- QmClient 源码独立维护，不作为启动器的发布源。

## English

DDNet Launcher is a third-party desktop launcher and client manager for DDNet / QmClient players. It does not replace the QmClient development, build, or release workflow. It provides end-user client discovery, registration, launch, update downloads, installation, and rollback management.

The application has been migrated to pure Rust: the UI is built on `nsh` (`nsh-core` / `nsh-base` / `nsh-platform-windows` 0.10.1), while the existing Rust service, registry, download, and installation layers are reused. Tauri, React, TypeScript, Bun, and system WebView are no longer required.

### Tech Stack

- Language: Rust 2021 (workspace, MSRV 1.97)
- Desktop UI: `nsh` (pure Rust, `nsh-platform-windows`)
- Runtime: Tokio, Reqwest, Serde, SQLite (`rusqlite`)
- Scanner crate: `ntfs-search` (MFT / USN / WalkDir fallback)
- Task runner: `Makefile` (PowerShell; `check-lint` runs through Git Bash)

### Development Commands

```powershell
make build
make build-release
make run
make check
make fmt
make test
make check-lint
```

### Verification

```powershell
make check-lint
```

It runs Rust formatting, Clippy, Rust tests, optional dependency audit, structural scans, public API documentation checks, and placeholder scans. The gate passes when the summary reports `FAIL: 0`; newly introduced WARN items should be addressed or explained.

### Related Projects

- QmClient is maintained independently and is not used as a launcher release source.

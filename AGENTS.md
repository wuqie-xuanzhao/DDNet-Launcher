# 项目代理指南

本文件是仓库规则唯一来源；`CLAUDE.md` 仅通过 `@AGENTS.md` 引用本文件。修改规则只改 `AGENTS.md`，不要在两份文件里维护重复内容。

## 项目定位

DDNet Launcher 是面向 DDNet / QmClient 玩家的第三方游戏启动器与管理器。第一版以 QmClient 为主线，但架构预留多第三方客户端。

核心职责：

- 发现和注册本机 DDNet / QmClient 客户端。
- 通过自维护 manifest 管理 QmClient 下载、更新、校验和回滚。
- 提供客户端启动、默认客户端选择、安装记录和更新历史管理。
- 管理下载任务、安装事务、失败恢复和必要的回滚信息。
- 提供纯 Rust 原生桌面界面（nsh），不再依赖 WebView。

非目标：

- 不把 QmClient 开发仓库的 Release 目录当成用户更新源。
- 不替代 QmClient 的 CMake / 发布流程。
- 不默认修改系统 hosts。
- 不对接 DDNet / QmClient Binds 配置分析或写入。
- 不接入资源管理或 Workshop 数据，包括 `https://ddrace.cn/bind`。

## 技术栈

- **语言**：Rust 2021（workspace，MSRV 1.97）
- **桌面 UI**：`nsh` 0.11.0（`nsh-core`、`nsh-base`、`nsh-platform-windows`）
- **运行时**：Tokio、Reqwest、Serde、rusqlite、thiserror、tracing/log
- **常见目录扫描**：`walkdir` 限深扫描常见安装位置（Steam、Games、用户目录与已登记目录），不做全盘枚举
- **命令编排**：`Makefile`（Windows 下使用 PowerShell）
- **统一门禁**：`make check-lint` → `bash scripts/check_lint.sh`
- **目标平台**：Windows 优先；二进制使用 `windows_subsystem = "windows"`，调试构建也不弹控制台。

已移除旧栈：不得重新引入 Tauri、React、TypeScript、Vite、Tailwind、Bun、Node 前端构建链或系统 WebView。

## 命令规则

仓库内的检查、构建、启动、预览命令统一通过 `make` 调用。不要在文档或脚本中把底层包管理器/编译器命令作为日常入口；新增命令先加到 `Makefile` 再在文档中引用。

```powershell
make build          # cargo build --workspace
make build-release  # cargo build --workspace --release
make run            # 启动桌面应用（make dev 等价）
make check          # cargo check --workspace --all-targets
make fmt            # cargo fmt --all
make test           # cargo test --workspace
make check-lint     # 默认验收入口
make check-lint-fix # 自动执行 cargo fmt 后运行门禁
make clean          # cargo clean，并清理 .nsh
```

Windows 环境需要可用的 Bash（Git Bash、WSL Bash 或 PATH 中的 `bash`）以及 PowerShell 7（`pwsh`）来运行 `check-lint`。`Makefile` 使用 `pwsh.exe` 作为 shell，这是 Windows 优先项目的明确约束。

### 默认验收入口

任务完成前默认运行：

```powershell
make check-lint
```

小型文档改动可只运行与改动相关的检查，但汇报时必须明确说明没有运行完整门禁。涉及 Rust、UI、下载/安装/扫描、Makefile 或门禁脚本的改动，必须运行 `make check-lint`。

`scripts/check_lint.sh` 当前覆盖：

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- 可选 `cargo audit`（不可用时 WARN 跳过）
- Rust 单文件/单函数/参数数量扫描
- 非测试 Rust `unwrap` / `expect` 告警
- `mod.rs` 禁用
- `super::super::` 告警
- 公共 API 文档注释告警
- `unsafe` SAFETY 注释告警
- TODO / FIXME / TBD / 占位实现扫描

`FAIL` 必须修复后才能标记完成。`WARN` 若为本次改动引入，应处理；存量告警必须在汇报中说明。

## 架构概览

```text
DDNet-Launcher/
├── src/
│   ├── main.rs              # 二进制入口：装配 nsh 应用
│   ├── lib.rs               # 库入口与模块导出
│   ├── ui.rs                # 界面模块根：mod 声明与 run()
│   ├── ui/                  # 页面、状态、主题、弹窗、标题栏、窗口操作
│   ├── service/             # 业务服务：扫描、下载、安装、系统操作
│   ├── registry/            # SQLite 注册表、设置、历史、任务恢复
│   ├── download/            # 下载、校验、解压、竞速、安装事务
│   ├── client_scan.rs       # 客户端扫描编排
│   ├── models.rs            # 领域模型
│   ├── paths.rs             # 本地路径解析
│   └── test/                # 单元/集成/e2e 测试与 fixture
├── assets/                  # 应用图标
├── nsh.json                 # nsh 应用元数据
├── theme.json               # 设计令牌参考
├── scripts/check_lint.sh    # 统一工程门禁
├── Makefile                 # 统一命令入口
├── docs/DESIGN_SYSTEM.md    # UI 设计规范与 token 约束
├── docs/UX_FLOWS.md         # PCL 类启动器流程规范
└── docs/superpowers/        # 历史 PRD、调研与计划（旧命名归档）
```

模块组织不要使用 `mod.rs`：使用 `name.rs` + `name/` 子目录模式。测试模块按现有 `#[path = "test/..."]` / `src/test/` 布局维护。

## 核心架构模式

### UI 与后端桥接

- `src/ui/backend_bridge.rs` 在独立线程运行 Tokio 后端，通过标准库 channel 收发 `BackendRequest` / `BackendEvent`。
- UI 线程不得直接持有 SQLite 连接或直接发起阻塞网络请求；所有业务动作通过 `UiCtx::request(...)` 发送请求。
- 快照刷新、扫描进度、下载任务更新、安装/回滚结果通过事件回传，`UiCtx::handle_event` 统一更新信号状态。
- UI 状态使用 `nsh` 的 `Signal` / `Stored` / `dynamic`；不要把业务状态藏进全局可变单例。

### nsh 界面约束

- 开发或修改 nsh 界面前必须使用全局技能 `nsh` 与 `nsh-design-guides`（位于 `~/.agents/skills/`，不维护项目内副本），并按其中的设计指南、编码指南与完成检查执行。
- 主窗口在 `AppRoot` 中以 `window()` 元素声明，使用 `WindowFrameStyle::None`、`TitleBarStyle::Hidden`、`TitleBarControls::App` 和自定义标题栏。
- 标题栏拖拽：根节点 `window_drag(false)`，仅左侧菜单栏（外层容器 `window_drag(true)`）与右侧面板顶部 28pt 热区（`titlebar::panel_drag_region`）允许拖动；语义控件（`nsh_base` 的 Button / Switch / Input）使用自身交互语义，拖拽区域内自定义点击区域必须显式 `window_drag(false)`；右上角控制胶囊为浅深色切换、最小化、关闭，不提供最大化；缩放热区使用 `window_resize(ResizeEdge::...)`；窗口控制悬浮在内容面板右上角，页面顶部留白 `PAGE_TOP_PADDING = 48pt` 用于避开胶囊，防止与保存/取消等操作按钮重叠。
- 托盘与后台：nsh 托盘仅提供原生菜单，无自定义样式能力；因此右键菜单通过子类化主窗口过程截获 `WM_NSH_TRAY` 的上下文消息，用 nsh `WindowKind::Popup` 自绘紧凑圆角菜单（需 `nsh.json` 的 `capabilities.windows`）；「最小化到托盘」隐藏主窗口（`SW_HIDE`）只留托盘图标，主窗口句柄需缓存，避免误选 nsh 隐形宿主窗口。
- 主题色、边框、字体、通用控件与动效常量集中在 `src/ui/theme.rs`，页面不要散落魔法色值；标准边框 `BORDER_WIDTH = 1.5pt`，开关 `TOGGLE_BORDER_WIDTH = 2pt`；图标统一使用 `src/ui/icons.rs` 的圆角粗线 SVG（24 视口、约 2.2 描边、圆头圆角），不要回退到字体符号。
- 界面风格：暗黑工作台（参考 PCL-Living-Fork）；透明窗口不铺整窗外层底色，左右两块独立圆角 `SURFACE_BASE #2a2d34` 面板（系统 host backdrop 模糊 + 三种背景模式与各自不透明度）悬浮在桌面之上，卡片 `#32363e`、次级层 `#3a3f48`，强调色统一为近白 `#e9e9ec`（主按钮、选中项、开关、进度与状态强调），仅成功/警告/错误保留绿黄红语义色；字体族优先 Bahnschrift / Segoe UI / Cascadia Mono。
- 动效规范：仅保留悬停/按压 140ms ease-out、开关与分段滑块 200ms ease-out 的状态过渡；关闭/最小化/隐藏到托盘时 200ms 以 `cubic-bezier(0.25, 0.46, 0.45, 0.94)`（先快后慢）向窗口中心等比收缩到 0（关闭 DWM 原生过渡，拦截任务栏 `SC_MINIMIZE`；退出应用额外淡出，最小化/隐藏不淡出以避免透明窗口透出桌面闪屏）；任务栏/托盘恢复以同样时长与贝塞尔从 0 反向展开到 100%；动画可打断：同目标重复触发不重启，反向打断从当前进度按剩余距离缩短时长（最短 60ms），旧帧/旧回调按代次失效；主页面切换只允许 220ms 交叉淡入淡出（`cubic-bezier(0.4, 0.0, 0.6, 1.0)`，外框与侧栏静止）：新页立即挂载到顶层 `z_index(2)` 淡入并接管输入；旧页在底层 `z_index(0)` 禁用指针并淡出；`z_index(1)` 全幅拦截层阻断空区点击，禁止旧页视觉或输入覆盖新页；快速连点时旧页叠层按当前混合权重折算并归一化，最多保留 2 层旧页，新页从 0 淡入、旧层共同淡出，首帧不跳变且不累积绘制层；引导步骤、弹窗、Toast、托盘菜单与启动首帧一律即时呈现，禁止新增或恢复面板位移弹簧、卷轴裁剪、粒子、缩放弹出、Toast 上移等弹跳动画。动效不提供应用内设置，只跟随系统「减少动态效果」。
- 启动不设启动画面或进度 HUD：首次引导或主界面在首帧直接呈现，后端快照到达后增量刷新；主窗口通过 `restore_bounds(true)` 记住上次位置与尺寸。
- 窗口默认内容尺寸 1280×720，最小 1024×640；保持无边框自定义标题栏和全局交互反馈。
- 修改 `AppRoot`、窗口属性、弹窗层、标题栏或事件循环时，必须实际启动应用验证窗口可见、可交互、可关闭/最小化，并且不弹终端。
- 系统集成（文件对话框、通知、托盘、Shell、注册表、DPI 等）优先使用成熟 crate 或系统正式 API；禁止用 PowerShell/WinForms 脚本、临时进程或手写底层包装代替，除非确实没有可用封装并注明原因。
- 平台集成必须在真实 Windows 上验证外观、系统主题、高 DPI 与中文标签；修改 manifest、窗口或 Shell 调用后需实际触发并确认主进程存活。

### 领域与服务层

- `models.rs` 定义前后端共享领域类型；UI 不重复定义与后端不一致的模型。
- `registry/` 负责 SQLite 持久化：设置、客户端安装记录、安装历史、下载任务恢复、客户端指纹。
- `download/` 与 `service/install.rs` 负责下载任务、sha256/大小校验、解压、staging、安装事务、备份/回滚和失败恢复。
- `client_scan.rs` / `service/scan.rs` 负责扫描编排与识别；扫描只覆盖常见位置、已登记目录和 Windows 卸载注册表中的客户端安装目录，并限制递归深度，不进行全盘扫描。
- `service/system.rs` 负责进程启动、运行状态检测、磁盘探测、快捷方式与自更新检查。
- 所有文件系统写入必须考虑路径边界、临时文件、原子替换、失败恢复和已有安装不被破坏。
- 所有下载必须考虑校验、断点/临时文件、取消、失败恢复和镜像/代理路由。

## Rust 编码规约

- 新增 Rust 代码默认先写测试，除非是纯配置或生成文件。
- 公共 API、导出类型、模块入口必须写中文 `///` 文档注释。
- 非测试代码避免 `.unwrap()` / `.expect()`，优先使用 `?`、`map_err`、自定义错误类型 `ManagerError`。
- `unsafe` 必须有中文 `// SAFETY:` 注释，说明具体安全前提。
- 避免过深 `super::super::`，通过清晰 `use` 导入或模块边界解决。
- 单文件超过 600 行需要警惕，超过 1000 行属于门禁失败。
- 单函数超过 80 行需要拆分或解释，函数参数超过 4 个优先封装为结构体。
- 禁止 `todo!()`、`unimplemented!()`、空假实现和无期限占位。
- 临时目录统一落到项目 `tmp/`；不要在源码目录生成 `.log`、`.out`、`.diff` 等临时文件。

## 注释约束

- 不删除原有注释；只有注释与本次代码改动直接冲突时，才做最小同步修正。
- 新增或改写的注释默认使用中文。
- 修改带注释的代码时，必须检查注释是否仍然为真。
- 临时 workaround 注释必须写清触发条件、退出条件或后续清理位置。
- 坏注释禁止新增：逐行翻译代码、空话、过期解释、无期限“先这样”。

## 测试与验证

实现功能或修 bug 默认使用 TDD：

1. 先写失败测试。
2. 运行并确认因预期原因失败。
3. 写最少实现。
4. 运行测试确认通过。
5. 重构并保持测试通过。

任务完成前至少运行与改动相关的检查。涉及核心逻辑、UI 窗口、IPC 桥接、下载/安装、扫描、注册表、Makefile 或门禁脚本时运行：

```powershell
make check-lint
```

### UI 验证

桌面 UI 没有浏览器预览；验证方式为实际运行应用：

- 通过 `make run` 或后台启动 `target\debug\ddnet-launcher.exe`，确认无控制台窗口弹出。
- 新增交互控件必须复用 `theme.rs` 语义组件（基于 `nsh_base` 的 Button / Switch / Input，具备键盘激活、可见焦点环与可访问名称），弹窗保存/危险操作需等待后端结果或禁止遮罩误关闭。
- 使用窗口句柄/截图或人工交互检查实际界面；涉及高 DPI 时注意系统缩放（应用按逻辑点布局）。
- 原生系统对话框、托盘或 Shell 等交互需实际点开并截图/目视确认外观、DPI、中文标签，以及取消/确认后主窗口仍正常存活。
- 验证后如需保留应用给用户查看，可后台常驻启动；不要无故关闭用户正在查看的窗口。

## Git 与提交

- 可能存在用户或脚本产生的未提交改动。不要随意回退你没有计划动的文件。
- 不要使用 `git reset --hard` 或 `git checkout --` 回退文件，除非用户明确要求。
- 多主题改动尽量拆分提交。
- 提交文案默认遵循中文 Conventional Commits：

```text
<type>(<scope>): <中文动宾短语>
```

常用 type：`feat`、`fix`、`docs`、`refactor`、`perf`、`test`、`chore`、`ci`、`build`、`revert`。

示例：

```bash
git commit -m "build(lint): 迁移 Rust 工程门禁脚本"
git commit -m "docs(agent): 同步纯 Rust 项目代理规则"
```

## 子代理规则

注意：如果当前上下文干净且较短，可以不派发子代理；但以下情况完成后必须派只读子代理审查：

- 修改 UI 窗口声明、界面事件循环或 `backend_bridge` 契约。
- 修改 Rust 下载、更新、文件写入、进程检测等核心逻辑。
- 修改客户端扫描、默认客户端选择、注册表或安装历史逻辑。
- 修改 `Makefile`、`scripts/check_lint.sh`、CI/release workflow、门禁策略或代理规则。

子代理要求：

- 只读审查，不修改文件，不得再派发子代理。
- 任务描述必须给足上下文并要求直接产出报告。
- 子代理未返回最终报告前，不能声称审查完成。
- 审查应使用相关 Skills，例如 `/code-review`；发现问题按严重度列出文件与行号。

## 工作方式

- 动手前先说清楚理解、假设和第一步。
- 有多种合理方案时，给出权衡和推荐，不要悄悄替用户做高风险选择。
- 外科手术式改动：每一行改动都应能追溯到任务目标。
- 不要顺手重构无关代码；发现无关问题可以说明，但不要擅自修。
- 不要为了“未来可能需要”添加抽象、配置或依赖。
- 输出保持直接、具体、中文优先，不写空泛总结。

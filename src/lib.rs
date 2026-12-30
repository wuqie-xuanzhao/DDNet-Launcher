//! DDNet Launcher 纯 Rust 应用库。
//!
//! 领域与服务层统一放在库里，二进制入口只负责装配界面与运行时。

/// 启动器自更新事务与 CLI apply helper。
pub mod app_update;
/// 内置与第三方客户端目录。
pub mod client_catalog;
/// 本机客户端扫描编排。
pub mod client_scan;
/// DDNet 官方下载源解析。
pub mod ddnet_source;
/// 下载、校验、解压、竞速与安装事务。
pub mod download;
/// 统一错误类型。
pub mod error;
/// GitHub Release 元数据解析。
pub mod github_release;
/// 本地 smoke 验收辅助。
pub mod local_smoke;
/// 持久日志与诊断日志读取。
pub mod logging;
/// 更新 manifest 解析与校验。
pub mod manifest;
/// 镜像前缀与网络路由辅助。
pub mod mirror;
/// 领域模型。
pub mod models;
/// 网络路由配置与探测。
pub mod network_route;
/// 官方客户端发布资产审核校验表。
pub mod official_checksums;
/// 官方历史版本中文摘要。
pub mod official_notes_zh;
/// 官方 DDNet / Teeworlds 历史版本索引。
pub mod official_releases;
/// 首次引导状态机。
pub mod onboarding;
/// 面板外观设置模型。
pub mod panel_appearance;
/// 本地路径解析。
pub mod paths;
/// PE VS_VERSION_INFO 资源解析。
pub mod pe;
/// 客户端启动与运行状态检测。
pub mod process;
/// SQLite 注册表与持久化。
pub mod registry;
/// 应用服务层。
pub mod service;
/// nsh 纯 Rust 桌面界面。
pub mod ui;
/// 更新源选择与更新判断。
pub mod update_source;
/// 版本比较与校验。
pub mod version;

/// 端到端测试模块：覆盖完整业务流程。
#[cfg(test)]
#[path = "test/e2e.rs"]
mod e2e;

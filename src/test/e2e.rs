//! 端到端测试模块：覆盖完整业务流程。
//!
//! ## 测试范围
//!
//! - `scan_e2e`：客户端扫描完整流程（目录扫描 → 注册表写入）
//! - `update_e2e`：更新检查完整流程（manifest/catalog 双通道）
//! - `download_e2e`：下载安装完整流程（任务创建 → 校验 → 安装事务）
//! - `launch_e2e`：启动客户端完整流程（进程启动 → 运行状态检测）
//!
//! ## 设计原则
//!
//! - 使用 fixture 模拟真实环境，不依赖外部网络。
//! - 测试 IPC 命令的完整调用链，而非单个函数。
//! - 验证跨模块协作的正确性。

#[path = "e2e/download_e2e.rs"]
mod download_e2e;
#[path = "e2e/features_e2e.rs"]
mod features_e2e;
#[path = "e2e/launch_e2e.rs"]
mod launch_e2e;
#[path = "e2e/scan_e2e.rs"]
mod scan_e2e;
#[path = "e2e/update_e2e.rs"]
mod update_e2e;

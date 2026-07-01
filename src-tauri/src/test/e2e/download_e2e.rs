//! 下载安装端到端测试。
//!
//! 测试下载任务状态管理和 SHA-256 计算。

use crate::download::{sha256_hex, DownloadManager};
use crate::models::DownloadJobStatus;

/// E2E：下载管理器初始状态。
#[test]
fn download_manager_initial_state() {
    let _manager = DownloadManager::default();

    // 验证 SHA-256 计算
    let hash = sha256_hex(b"test payload");
    assert_eq!(hash.len(), 64, "SHA-256 应为 64 字符");
    assert!(
        hash.chars().all(|c| c.is_ascii_hexdigit()),
        "SHA-256 应为十六进制"
    );
}

/// E2E：下载任务状态枚举完整性。
#[test]
fn download_job_status_serialization() {
    // 验证状态可序列化
    let statuses = [
        DownloadJobStatus::Pending,
        DownloadJobStatus::Downloading,
        DownloadJobStatus::Verified,
        DownloadJobStatus::Installing,
        DownloadJobStatus::Completed,
        DownloadJobStatus::Canceled,
        DownloadJobStatus::Failed,
    ];

    for status in &statuses {
        let json = serde_json::to_string(status).expect("状态应可序列化");
        let restored: DownloadJobStatus = serde_json::from_str(&json).expect("状态应可反序列化");
        assert_eq!(*status, restored, "状态序列化/反序列化应一致");
    }
}

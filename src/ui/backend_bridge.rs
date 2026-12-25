//! UI 与后端 Worker 之间的桥接。
//!
//! 后端在独立线程的 tokio runtime 上运行，通过标准库 channel 把事件送回
//! nsh 引擎线程；UI 不直接持有数据库或网络连接。

use crate::error::ManagerError;
use crate::models::playtime::PlaytimeHistory;
use crate::models::{
    AppSettings, CheckClientUpdateRequest, ClientInstallation, ClientUpdateCheck,
    ConfigBackupEntry, ConfigProfile, DownloadJob, DownloadJobRecovery, InstallHistoryRecord,
    StartUpdateDownloadRequest, SteamOverrideInspection,
};
use crate::official_releases::OfficialRelease;
use crate::paths;
use crate::service::events::AppEvent;
use crate::service::{AppUpdateCheck, Backend, CreateShortcutsRequest, DiskProbe, StorageOutcome};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};

mod profiles;
use profiles::build_snapshot;

/// UI 持有的完整快照，用于一次刷新所有列表。
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AppSnapshot {
    /// 全部客户端安装记录。
    pub clients: Vec<ClientInstallation>,
    /// 默认客户端。
    pub default_client: Option<ClientInstallation>,
    /// 应用设置。
    pub settings: AppSettings,
    /// 全部安装历史（按完成时间倒序）。
    pub history: Vec<InstallHistoryRecord>,
    /// 可恢复的下载任务摘要。
    pub recoveries: Vec<DownloadJobRecovery>,
    /// 默认客户端当前是否正在运行。
    pub default_running: bool,
    /// 首页游玩历史聚合数据。
    pub playtime: PlaytimeHistory,
    /// 配置方案（账号式配置档案）列表。
    pub config_profiles: Vec<ConfigProfile>,
    /// 自动配置备份列表（按时间倒序汇总）。
    pub config_backups: Vec<ConfigBackupEntry>,
}

/// `UpsertClient` 请求来源，用于结果返回后决定关闭弹窗还是推进引导。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpsertClientTarget {
    /// 客户端管理页的“添加客户端”弹窗。
    AddDialog,
    /// 首次引导的 Locate 页。
    Locate,
}

/// UI 发给后端的请求。
pub(crate) enum BackendRequest {
    /// 重新读取注册表快照。
    RefreshSnapshot,
    /// 扫描本机常见位置的客户端。
    ScanClients,
    /// 取消当前扫描。
    CancelScan,
    /// 校验并临时读取一个客户端目录。
    ValidateDir {
        /// 待校验目录。
        path: String,
    },
    /// 保存客户端目录。
    UpsertClient {
        /// 客户端目录。
        path: String,
        /// 是否设为默认。
        is_default: bool,
        /// 可选自定义展示名称。
        custom_name: Option<String>,
        /// 请求来源。
        target: UpsertClientTarget,
    },
    /// 重命名已登记客户端。
    RenameClient {
        /// 安装记录 ID。
        id: String,
        /// 新的展示名称。
        name: String,
    },
    /// 移除客户端记录（不删除磁盘文件）。
    RemoveClient {
        /// 安装记录 ID。
        id: String,
    },
    /// 导入拖入的客户端目录或已识别的客户端可执行文件。
    ImportDroppedClient {
        /// 拖入的本地路径列表（一次请求串行处理，避免并发快照乱序）。
        paths: Vec<String>,
    },
    /// 删除受管版本实例：移除记录并删除受管程序目录，保留配置与备份。
    DeleteManagedInstance {
        /// 安装记录 ID。
        id: String,
    },
    /// 设置默认客户端。
    SetDefaultClient {
        /// 安装记录 ID。
        id: String,
    },
    /// 启动指定可执行文件。
    LaunchClient {
        /// 可执行文件路径。
        path: String,
    },
    /// 启动默认客户端。
    LaunchDefaultClient,
    /// 保存应用设置。
    SaveSettings {
        /// 新设置。
        settings: AppSettings,
    },
    /// 检查客户端更新。
    CheckClientUpdate {
        /// 更新检查请求。
        request: CheckClientUpdateRequest,
        /// 请求序号，用于丢弃过期响应。
        request_id: u64,
    },
    /// 查询官方 DDNet / Teeworlds 当前平台历史版本列表。
    ListOfficialReleases {
        /// 客户端标识。
        client_id: String,
    },
    /// 下载并安装指定官方历史版本到受管实例目录。
    InstallOfficialRelease {
        /// 客户端标识。
        client_id: String,
        /// 目标版本号。
        version: String,
        /// 安装完成后是否切换为默认实例（更新当前默认实例时使用）。
        activate: bool,
    },
    /// 检查启动器自身更新。
    CheckAppUpdate,
    /// 开始下载客户端更新。
    StartUpdateDownload {
        /// 下载请求。
        request: StartUpdateDownloadRequest,
    },
    /// 取消下载任务。
    CancelDownload {
        /// 下载任务 ID。
        job_id: String,
    },
    /// 安装已验证的下载缓存。
    InstallDownloadedUpdate {
        /// 下载任务 ID。
        job_id: String,
    },
    /// 回滚一次安装。
    RollbackInstall {
        /// 安装历史 ID。
        history_id: String,
    },
    /// 首次引导：下载并安装最新 DDNet 到指定目录。
    StartPrepare {
        /// 目标目录。
        target_dir: String,
    },
    /// 取消首次准备任务。
    CancelPrepare,
    /// 探测磁盘空间与介质。
    ProbeDisk {
        /// 目标路径。
        path: String,
    },
    /// 创建桌面或开始菜单快捷方式。
    CreateShortcuts {
        /// 快捷方式请求。
        request: CreateShortcutsRequest,
    },
    /// 读取数据目录、缓存与备份仓库的存储概览。
    LoadStorage {
        /// 当前生效的备份仓库目录。
        backup_dir: String,
    },
    /// 创建一份数据库与启动器配置备份。
    CreateBackup {
        /// 当前生效的备份仓库目录。
        backup_dir: String,
    },
    /// 从指定备份恢复数据库与启动器配置。
    RestoreBackup {
        /// 当前生效的备份仓库目录。
        backup_dir: String,
        /// 备份目录标识。
        backup_id: String,
    },
    /// 删除指定备份目录。
    DeleteBackup {
        /// 当前生效的备份仓库目录。
        backup_dir: String,
        /// 备份目录标识。
        backup_id: String,
    },
    /// 清理超过保留期的下载缓存文件。
    ClearExpiredCache {
        /// 当前生效的备份仓库目录。
        backup_dir: String,
    },
    /// 新建配置并立即设为当前生效配置。
    CreateConfigProfile {
        /// 客户端类型（ddnet / teeworlds）。
        client_id: String,
        /// 配置显示名。
        name: String,
    },
    /// 重命名配置（只改启动器记录）。
    RenameConfigProfile {
        /// 配置方案 ID。
        profile_id: String,
        /// 新名称。
        name: String,
    },
    /// 复制配置。
    DuplicateConfigProfile {
        /// 配置方案 ID。
        profile_id: String,
    },
    /// 应用配置方案到共享配置目录。
    ApplyConfigProfile {
        /// 方案稳定 ID。
        profile_id: String,
    },
    /// 把当前配置保存回指定方案。
    SaveConfigProfile {
        /// 方案稳定 ID。
        profile_id: String,
    },
    /// 删除非活动配置方案。
    DeleteConfigProfile {
        /// 方案稳定 ID。
        profile_id: String,
    },
    /// 导出配置方案到 zip 配置包。
    ExportConfigProfile {
        /// 方案稳定 ID。
        profile_id: String,
    },
    /// 从 zip 配置包导入新配置方案。
    ImportConfigProfile {
        /// 配置包路径。
        path: String,
    },
    /// 恢复指定客户端的一份自动配置备份。
    RestoreConfigBackup {
        /// 客户端类型（ddnet / teeworlds）。
        client_id: String,
        /// 备份 ID。
        backup_id: String,
    },
    /// 启动客户端前临时选择配置方案；不持久绑定到实例。
    LaunchClientWithProfile {
        /// 可执行文件路径。
        path: String,
        /// 启动前应用的配置方案 ID；`None` 表示沿用当前活动配置。
        profile_id: Option<String>,
    },
    /// 检查 Steam 目录第三方覆盖状态。
    InspectSteamOverride {
        /// Steam 客户端安装目录。
        install_dir: String,
    },
    /// 从已有客户端目录覆盖到 Steam DDNet 目录。
    InstallSteamOverride {
        /// Steam 客户端安装目录。
        install_dir: String,
        /// 第三方客户端目录。
        package_dir: String,
    },
    /// 恢复 Steam 官方文件。
    RestoreSteamOfficial {
        /// Steam 客户端安装目录。
        install_dir: String,
    },
    /// 设置 Steam 更新后自动重新覆盖开关。
    SetSteamAutoReapply {
        /// Steam 客户端安装目录。
        install_dir: String,
        /// 是否开启自动重新覆盖。
        enabled: bool,
    },
    /// 手动重新应用缓存的 Steam 第三方覆盖。
    ReapplySteamOverride {
        /// Steam 客户端安装目录。
        install_dir: String,
    },
}

/// 后端送回 UI 的事件。
pub(crate) enum BackendEvent {
    /// 业务事件总线转发的实时事件。
    App(AppEvent),
    /// 完整快照刷新。
    Snapshot(Box<AppSnapshot>),
    /// 客户端扫描结束。
    ScanFinished {
        /// 成功时为发现的客户端数量。
        result: Result<usize, String>,
    },
    /// 目录校验结果。
    ValidateFinished {
        /// 成功时返回解析出的客户端记录。
        result: Result<ClientInstallation, String>,
    },
    /// 保存客户端目录结果。
    UpsertClientFinished {
        /// 请求来源。
        target: UpsertClientTarget,
        /// 成功时返回保存后的客户端记录。
        result: Result<ClientInstallation, String>,
    },
    /// 设置保存结果。
    SettingsSaved {
        /// 成功或错误信息。
        result: Result<(), String>,
    },
    /// 客户端更新检查结果。
    ClientUpdateFinished {
        /// 对应请求序号。
        request_id: u64,
        /// 检查结果或错误。
        result: Result<ClientUpdateCheck, String>,
    },
    /// 官方历史版本列表结果。
    OfficialReleasesFinished {
        /// 对应客户端。
        client_id: String,
        /// 版本列表或错误。
        result: Result<Vec<OfficialRelease>, String>,
    },
    /// 官方历史版本安装结果。
    OfficialInstallFinished {
        /// 客户端标识。
        client_id: String,
        /// 目标版本号。
        version: String,
        /// 安装后的客户端记录或错误。
        result: Result<ClientInstallation, String>,
    },
    /// 启动器自身更新检查结果。
    AppUpdateFinished {
        /// 检查结果或错误。
        result: Result<AppUpdateCheck, String>,
    },
    /// 磁盘探测结果。
    DiskProbeFinished {
        /// 探测结果或错误。
        result: Result<DiskProbe, String>,
    },
    /// 存储概览或备份/恢复操作结果。
    StorageUpdated {
        /// 存储操作结果或错误。
        result: Result<StorageOutcome, String>,
    },
    /// 启动客户端动作完成。
    LaunchFinished {
        /// 成功时为客户端展示名。
        result: Result<String, String>,
    },
    /// Steam 第三方覆盖检查或操作结果。
    SteamOverrideUpdated {
        /// Steam 客户端安装目录。
        install_dir: String,
        /// 最新覆盖检查结果。
        result: Result<SteamOverrideInspection, String>,
    },
    /// 下载任务已创建。
    DownloadStarted(DownloadJob),
    /// 下载任务状态更新（取消/安装等直接返回值）。
    JobUpdated(DownloadJob),
    /// 首次准备任务完成。
    PrepareFinished {
        /// 成功或错误信息。
        result: Result<(), String>,
    },
    /// 提示性成功消息。
    OperationSucceeded {
        /// 展示给用户的文案。
        message: String,
    },
    /// 操作失败消息。
    OperationFailed {
        /// 展示给用户的文案。
        message: String,
    },
    /// 后端初始化失败，UI 只能展示错误页。
    Fatal(String),
}

/// 启动后台 worker，返回请求发送端与事件接收端。
pub(crate) fn spawn_backend_worker() -> (Sender<BackendRequest>, Receiver<BackendEvent>) {
    let (request_tx, request_rx) = mpsc::channel::<BackendRequest>();
    let (event_tx, event_rx) = mpsc::channel::<BackendEvent>();
    let spawn_result = std::thread::Builder::new()
        .name("ddnet-backend".to_string())
        .spawn(move || run_worker(request_rx, event_tx));
    if let Err(error) = spawn_result {
        eprintln!("failed to spawn backend worker thread: {error}");
    }
    (request_tx, event_rx)
}

/// 后台线程入口：构建 tokio runtime 并循环分派请求。
fn run_worker(request_rx: Receiver<BackendRequest>, out: Sender<BackendEvent>) {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = out.send(BackendEvent::Fatal(format!("无法创建后台运行时：{error}")));
            return;
        }
    };
    let data_root = paths::data_root();
    let cache_root = paths::cache_root();
    let backend = match Backend::open(&data_root, &cache_root) {
        Ok(backend) => backend,
        Err(error) => {
            let _ = out.send(BackendEvent::Fatal(format!(
                "无法打开客户端数据库：{error}"
            )));
            return;
        }
    };
    {
        let backend_resume = backend.clone();
        runtime.spawn(async move {
            backend_resume.resume_running_play_sessions();
        });
    }
    // 实时事件转发任务：broadcast -> 标准库 mpsc。
    {
        let backend_events = backend.clone();
        let out_events = out.clone();
        runtime.spawn(async move {
            let mut receiver = backend_events.subscribe();
            loop {
                match receiver.recv().await {
                    Ok(event) => {
                        if out_events.send(BackendEvent::App(event)).is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        let _ = out_events.send(BackendEvent::OperationFailed {
                            message: format!("后端事件过快，丢弃了 {skipped} 条旧进度。"),
                        });
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }
    // 初始快照。
    if out
        .send(BackendEvent::Snapshot(Box::new(build_snapshot(&backend))))
        .is_err()
    {
        return;
    }
    while let Ok(request) = request_rx.recv() {
        dispatch(&runtime, &backend, &out, request);
    }
}

/// 发送事件，忽略 UI 已关闭的情况。
fn send(out: &Sender<BackendEvent>, event: BackendEvent) {
    let _ = out.send(event);
}

/// 构造错误提示文案。
fn error_text(error: &ManagerError) -> String {
    error.to_string()
}
/// 根据请求类型启动异步或 blocking 任务。
fn dispatch(
    runtime: &tokio::runtime::Runtime,
    backend: &Backend,
    out: &Sender<BackendEvent>,
    request: BackendRequest,
) {
    let Some(request) = profiles::dispatch_profile_request(runtime, backend, out, request) else {
        return;
    };
    match request {
        BackendRequest::RefreshSnapshot => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                send(
                    &out,
                    BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                );
            });
        }
        BackendRequest::ScanClients => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn(async move {
                let result = match backend.scan_clients().await {
                    Ok(clients) => Ok(clients.len()),
                    Err(error) => Err(error_text(&error)),
                };
                send(&out, BackendEvent::ScanFinished { result });
                let snapshot = build_snapshot(&backend);
                send(&out, BackendEvent::Snapshot(Box::new(snapshot)));
            });
        }
        BackendRequest::CancelScan => {
            if !backend.cancel_scan_clients() {
                send(
                    out,
                    BackendEvent::OperationFailed {
                        message: "当前没有正在进行的扫描。".to_string(),
                    },
                );
            }
        }
        BackendRequest::ValidateDir { path } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .validate_client_dir(Path::new(&path))
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::ValidateFinished { result });
            });
        }
        BackendRequest::UpsertClient {
            path,
            is_default,
            custom_name,
            target,
        } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                match backend.upsert_client_installation(&path, is_default, custom_name.as_deref())
                {
                    Ok(client) => {
                        send(
                            &out,
                            BackendEvent::UpsertClientFinished {
                                target,
                                result: Ok(client),
                            },
                        );
                        send(
                            &out,
                            BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                        );
                    }
                    Err(error) => send(
                        &out,
                        BackendEvent::UpsertClientFinished {
                            target,
                            result: Err(error_text(&error)),
                        },
                    ),
                }
            });
        }
        BackendRequest::ImportDroppedClient { paths } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let mut imported = Vec::new();
                let mut errors = Vec::new();
                for path in paths {
                    match backend.import_dropped_client_path(&path) {
                        Ok(client) => imported.push(client),
                        Err(error) => errors.push(format!(
                            "{}：{}",
                            std::path::Path::new(&path)
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or(path.as_str()),
                            error_text(&error)
                        )),
                    }
                }
                if !imported.is_empty() {
                    let summary = imported
                        .iter()
                        .map(|client| {
                            format!(
                                "{} v{}",
                                client.display_name,
                                client.version.as_deref().unwrap_or("未知")
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("、");
                    send(
                        &out,
                        BackendEvent::OperationSucceeded {
                            message: format!("已导入 {summary}。"),
                        },
                    );
                }
                if !errors.is_empty() {
                    send(
                        &out,
                        BackendEvent::OperationFailed {
                            message: format!("部分拖入项目未导入：{}", errors.join("；")),
                        },
                    );
                }
                if !imported.is_empty() {
                    send(
                        &out,
                        BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                    );
                }
            });
        }
        BackendRequest::RenameClient { id, name } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(
                move || match backend.rename_client_installation(&id, &name) {
                    Ok(client) => {
                        send(
                            &out,
                            BackendEvent::OperationSucceeded {
                                message: format!("已重命名为 {}。", client.display_name),
                            },
                        );
                        send(
                            &out,
                            BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                        );
                    }
                    Err(error) => send(
                        &out,
                        BackendEvent::OperationFailed {
                            message: format!("重命名客户端失败：{}", error_text(&error)),
                        },
                    ),
                },
            );
        }
        BackendRequest::RemoveClient { id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || match backend.remove_client_installation(&id) {
                Ok(()) => {
                    send(
                        &out,
                        BackendEvent::OperationSucceeded {
                            message: "已移除客户端记录，磁盘文件未改动。".to_string(),
                        },
                    );
                    send(
                        &out,
                        BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                    );
                }
                Err(error) => send(
                    &out,
                    BackendEvent::OperationFailed {
                        message: format!("移除客户端失败：{}", error_text(&error)),
                    },
                ),
            });
        }
        BackendRequest::DeleteManagedInstance { id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || match backend.delete_managed_client_instance(&id) {
                Ok(()) => {
                    send(
                        &out,
                        BackendEvent::OperationSucceeded {
                            message: "已删除受管实例程序目录；配置方案、账号与自动备份已保留。"
                                .to_string(),
                        },
                    );
                    send(
                        &out,
                        BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                    );
                }
                Err(error) => send(
                    &out,
                    BackendEvent::OperationFailed {
                        message: format!("删除受管实例失败：{}", error_text(&error)),
                    },
                ),
            });
        }
        BackendRequest::SetDefaultClient { id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || match backend.set_default_client(&id) {
                Ok(()) => {
                    send(
                        &out,
                        BackendEvent::OperationSucceeded {
                            message: "已切换默认启动客户端。".to_string(),
                        },
                    );
                    send(
                        &out,
                        BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                    );
                }
                Err(error) => send(
                    &out,
                    BackendEvent::OperationFailed {
                        message: format!("切换默认客户端失败：{}", error_text(&error)),
                    },
                ),
            });
        }
        BackendRequest::LaunchClient { path } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let display_name = Path::new(&path)
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("DDNet")
                    .to_string();
                let result = backend
                    .launch_client(&path)
                    .map(|()| display_name)
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::LaunchFinished { result });
            });
        }
        BackendRequest::LaunchClientWithProfile { path, profile_id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let display_name = Path::new(&path)
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("DDNet")
                    .to_string();
                let result = backend
                    .launch_client_with_profile(&path, profile_id.as_deref())
                    .map(|()| display_name)
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::LaunchFinished { result });
            });
        }
        BackendRequest::LaunchDefaultClient => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .launch_default_client()
                    .map(|client| client.display_name)
                    .map_err(|error| error_text(&error));
                if result.is_ok() {
                    send(
                        &out,
                        BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                    );
                }
                send(&out, BackendEvent::LaunchFinished { result });
            });
        }
        BackendRequest::SaveSettings { settings } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || match backend.save_settings(&settings) {
                Ok(_) => {
                    send(&out, BackendEvent::SettingsSaved { result: Ok(()) });
                    send(
                        &out,
                        BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                    );
                }
                Err(error) => send(
                    &out,
                    BackendEvent::SettingsSaved {
                        result: Err(error_text(&error)),
                    },
                ),
            });
        }
        BackendRequest::ListOfficialReleases { client_id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn(async move {
                let result = backend
                    .list_official_releases(&client_id)
                    .await
                    .map_err(|error| error_text(&error));
                send(
                    &out,
                    BackendEvent::OfficialReleasesFinished { client_id, result },
                );
            });
        }
        BackendRequest::InstallOfficialRelease {
            client_id,
            version,
            activate,
        } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn(async move {
                let mut activate_error = None;
                let result = match backend.install_official_release(&client_id, &version).await {
                    Ok(installed) => {
                        if activate && !installed.is_default {
                            if let Err(error) = backend.set_default_client(&installed.id) {
                                activate_error = Some(error_text(&error));
                            }
                        }
                        Ok(installed)
                    }
                    Err(error) => Err(error_text(&error)),
                };
                let installed = result.is_ok();
                send(
                    &out,
                    BackendEvent::OfficialInstallFinished {
                        client_id,
                        version: version.clone(),
                        result,
                    },
                );
                if installed {
                    send(
                        &out,
                        BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                    );
                }
                if let Some(error) = activate_error {
                    send(
                        &out,
                        BackendEvent::OperationFailed {
                            message: format!(
                                "官方版本 {version} 已安装，但切换为默认版本失败：{error}"
                            ),
                        },
                    );
                }
            });
        }
        BackendRequest::CheckClientUpdate {
            request,
            request_id,
        } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn(async move {
                let result = backend
                    .check_client_update(request)
                    .await
                    .map_err(|error| error_text(&error));
                send(
                    &out,
                    BackendEvent::ClientUpdateFinished { request_id, result },
                );
            });
        }
        BackendRequest::CheckAppUpdate => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn(async move {
                let result = backend
                    .check_app_update()
                    .await
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::AppUpdateFinished { result });
            });
        }
        BackendRequest::StartUpdateDownload { request } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn(async move {
                match backend.start_update_download(request).await {
                    Ok(job) => send(&out, BackendEvent::DownloadStarted(job)),
                    Err(error) => send(
                        &out,
                        BackendEvent::OperationFailed {
                            message: format!("无法开始下载：{}", error_text(&error)),
                        },
                    ),
                }
            });
        }
        BackendRequest::CancelDownload { job_id } => match backend.cancel_download(&job_id) {
            Ok(job) => send(out, BackendEvent::JobUpdated(job)),
            Err(error) => send(
                out,
                BackendEvent::OperationFailed {
                    message: format!("取消下载失败：{}", error_text(&error)),
                },
            ),
        },
        BackendRequest::InstallDownloadedUpdate { job_id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn(async move {
                match backend.install_downloaded_update(&job_id).await {
                    Ok(job) => {
                        let failed = job.status == crate::models::DownloadJobStatus::Failed;
                        let message = if failed {
                            job.error
                                .clone()
                                .unwrap_or_else(|| "安装失败。".to_string())
                        } else {
                            format!("已安装 {} {}", job.client_id, job.version)
                        };
                        send(&out, BackendEvent::JobUpdated(job));
                        send(
                            &out,
                            BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                        );
                        if failed {
                            send(
                                &out,
                                BackendEvent::OperationFailed {
                                    message: format!("安装失败：{message}"),
                                },
                            );
                        } else {
                            send(&out, BackendEvent::OperationSucceeded { message });
                        }
                    }
                    Err(error) => {
                        send(
                            &out,
                            BackendEvent::OperationFailed {
                                message: format!("无法安装更新：{}", error_text(&error)),
                            },
                        );
                        send(
                            &out,
                            BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                        );
                    }
                }
            });
        }
        BackendRequest::RollbackInstall { history_id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn(async move {
                match backend.rollback_client_installation(&history_id).await {
                    Ok(client) => {
                        send(
                            &out,
                            BackendEvent::OperationSucceeded {
                                message: format!("已回滚到 {} 的上一版本。", client.display_name),
                            },
                        );
                        send(
                            &out,
                            BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                        );
                    }
                    Err(error) => {
                        send(
                            &out,
                            BackendEvent::OperationFailed {
                                message: format!("回滚失败：{}", error_text(&error)),
                            },
                        );
                    }
                }
            });
        }
        BackendRequest::StartPrepare { target_dir } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn(async move {
                let result = backend
                    .install_latest_ddnet(Path::new(&target_dir))
                    .await
                    .map(|_| ())
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::PrepareFinished { result });
                send(
                    &out,
                    BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                );
            });
        }
        BackendRequest::CancelPrepare => {
            let _ = backend.cancel_prepare();
        }
        BackendRequest::ProbeDisk { path } => {
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = crate::service::probe_disk(path).map_err(|error| error_text(&error));
                send(&out, BackendEvent::DiskProbeFinished { result });
            });
        }
        BackendRequest::CreateShortcuts { request } => {
            let out = out.clone();
            runtime.spawn_blocking(move || match crate::service::create_shortcuts(request) {
                Ok(()) => send(
                    &out,
                    BackendEvent::OperationSucceeded {
                        message: "快捷方式已创建。".to_string(),
                    },
                ),
                Err(error) => send(
                    &out,
                    BackendEvent::OperationFailed {
                        message: format!("创建快捷方式失败：{}", error_text(&error)),
                    },
                ),
            });
        }
        BackendRequest::LoadStorage { backup_dir } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .storage_overview(&backup_dir)
                    .map(|overview| StorageOutcome {
                        overview,
                        message: None,
                        restored_launcher_state: None,
                        warnings: Vec::new(),
                        data_restored: false,
                    })
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::StorageUpdated { result });
            });
        }
        BackendRequest::CreateBackup { backup_dir } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .create_backup(&backup_dir)
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::StorageUpdated { result });
            });
        }
        BackendRequest::RestoreBackup {
            backup_dir,
            backup_id,
        } => {
            let backend = backend.clone();
            let out = out.clone();
            let handle = runtime.handle().clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .restore_backup(&backup_dir, &backup_id)
                    .map_err(|error| error_text(&error));
                let restored = result.is_ok();
                send(&out, BackendEvent::StorageUpdated { result });
                if restored {
                    send(
                        &out,
                        BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                    );
                    // 备份中若保留了外部仍在运行客户端的打开会话，恢复后继续监控其退出。
                    let resume_backend = backend.clone();
                    handle.spawn(async move {
                        resume_backend.resume_running_play_sessions();
                    });
                }
            });
        }
        BackendRequest::DeleteBackup {
            backup_dir,
            backup_id,
        } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .delete_backup(&backup_dir, &backup_id)
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::StorageUpdated { result });
            });
        }
        BackendRequest::ClearExpiredCache { backup_dir } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .clear_expired_cache(&backup_dir)
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::StorageUpdated { result });
            });
        }
        _ => {}
    }
}

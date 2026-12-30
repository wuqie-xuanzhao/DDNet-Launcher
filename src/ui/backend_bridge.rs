//! UI 与后端 Worker 之间的桥接。
//!
//! 后端在独立线程的 tokio runtime 上运行，通过标准库 channel 把事件送回
//! nsh 引擎线程；UI 不直接持有数据库或网络连接。

use crate::service::{Backend, StorageOutcome};
use std::path::Path;
use std::sync::mpsc::Sender;

mod model;
mod profiles;
mod protocol;
mod worker;
pub(crate) use model::{AppSnapshot, UpsertClientTarget};
use profiles::build_snapshot;
pub(crate) use protocol::{BackendEvent, BackendRequest};
pub(crate) use worker::{error_text, send, spawn_backend_worker};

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
        BackendRequest::UpdateClientUpdatePolicy { id, policy } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                match backend.update_client_update_policy(&id, policy) {
                    Ok(_) => {
                        send(
                            &out,
                            BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                        );
                        send(
                            &out,
                            BackendEvent::OperationSucceeded {
                                message: "更新策略已保存。".to_string(),
                            },
                        );
                    }
                    Err(error) => send(
                        &out,
                        BackendEvent::OperationFailed {
                            message: format!("保存更新策略失败：{}", error_text(&error)),
                        },
                    ),
                }
            });
        }
        BackendRequest::UpdateClientLaunchOptions { id, options } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .update_client_launch_options(&id, options)
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::LaunchOptionsSaved { result });
                send(
                    &out,
                    BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                );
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
        BackendRequest::InstallQmClientSetup => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn(async move {
                match backend.install_latest_qmclient_setup().await {
                    Ok(client) => {
                        send(
                            &out,
                            BackendEvent::OperationSucceeded {
                                message: format!(
                                    "已安装 QmClient {}，目录：{}",
                                    client.version.as_deref().unwrap_or("未知"),
                                    client.install_dir
                                ),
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
                                message: format!("安装 QmClient Setup 失败：{error}"),
                            },
                        );
                    }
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
        BackendRequest::LoadAppUpdateState => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .load_app_update_state()
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::AppUpdateFinished { result });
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
        BackendRequest::DownloadAppUpdate => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn(async move {
                let result = backend
                    .download_app_update()
                    .await
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::AppUpdateFinished { result });
            });
        }
        BackendRequest::ApplyAppUpdate => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .apply_app_update()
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
                send(
                    &out,
                    BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                );
                if restored {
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
        BackendRequest::ExportPlaytimeStats => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || match backend.export_playtime_stats(None) {
                Ok(path) => send(
                    &out,
                    BackendEvent::OperationSucceeded {
                        message: format!("游玩统计已导出：{path}"),
                    },
                ),
                Err(error) => send(
                    &out,
                    BackendEvent::OperationFailed {
                        message: format!("导出游玩统计失败：{}", error_text(&error)),
                    },
                ),
            });
        }
        BackendRequest::ExportDiagnostics => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || match backend.export_diagnostics(None) {
                Ok(path) => send(
                    &out,
                    BackendEvent::OperationSucceeded {
                        message: format!("诊断信息已导出：{path}"),
                    },
                ),
                Err(error) => send(
                    &out,
                    BackendEvent::OperationFailed {
                        message: format!("导出诊断信息失败：{}", error_text(&error)),
                    },
                ),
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
        BackendRequest::VerifyBackups { backup_dir } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .verify_backups(&backup_dir)
                    .map_err(|error| error_text(&error));
                send(&out, BackendEvent::StorageUpdated { result });
            });
        }
        _ => {}
    }
}

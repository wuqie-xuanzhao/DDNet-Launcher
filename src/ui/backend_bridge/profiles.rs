//! 配置方案与 Steam 覆盖相关的后台请求分派。

use super::{error_text, send, AppSnapshot, BackendEvent, BackendRequest};
use crate::models::InstallHistoryRecord;
use crate::service::Backend;
use std::path::Path;
use std::sync::mpsc::Sender;

/// 读取当前 UI 完整快照。
pub(super) fn build_snapshot(backend: &Backend) -> AppSnapshot {
    let clients = backend.list_clients().unwrap_or_default();
    let default_client = backend.default_client().ok().flatten();
    let settings = backend.load_settings().unwrap_or_default();
    let mut history: Vec<InstallHistoryRecord> =
        backend.list_all_install_history().unwrap_or_default();
    history.sort_by(|left, right| right.completed_at.cmp(&left.completed_at));
    let recoveries = backend
        .list_download_job_recoveries(None)
        .unwrap_or_default();
    let playtime = backend.playtime_history().unwrap_or_default();
    let default_running = default_client
        .as_ref()
        .and_then(|client| {
            backend
                .is_client_running(Path::new(&client.executable_path))
                .ok()
        })
        .unwrap_or(false);
    let config_profiles = backend.list_config_profiles().unwrap_or_default();
    let mut config_backups = Vec::new();
    for client_id in ["ddnet", "teeworlds"] {
        if let Ok(backups) = backend.list_config_backups(client_id) {
            config_backups.extend(backups);
        }
    }
    config_backups.sort_by(|left, right| right.id.cmp(&left.id));
    AppSnapshot {
        clients,
        default_client,
        settings,
        history,
        recoveries,
        default_running,
        playtime,
        config_profiles,
        config_backups,
    }
}

pub(super) fn dispatch_profile_request(
    runtime: &tokio::runtime::Runtime,
    backend: &Backend,
    out: &Sender<BackendEvent>,
    request: BackendRequest,
) -> Option<BackendRequest> {
    match request {
        BackendRequest::CreateConfigProfile { client_id, name } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .create_and_activate_config_profile(&client_id, &name)
                    .map(|profile| format!("已新建并切换到配置：{}", profile.display_name))
                    .map_err(|error| error_text(&error));
                send_profile_operation(&backend, &out, result);
            });
            None
        }
        BackendRequest::RenameConfigProfile { profile_id, name } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .rename_config_profile(&profile_id, &name)
                    .map(|profile| format!("已重命名配置：{}", profile.display_name))
                    .map_err(|error| error_text(&error));
                send_profile_operation(&backend, &out, result);
            });
            None
        }
        BackendRequest::DuplicateConfigProfile { profile_id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .duplicate_config_profile(&profile_id, None)
                    .map(|profile| format!("已复制配置：{}", profile.display_name))
                    .map_err(|error| error_text(&error));
                send_profile_operation(&backend, &out, result);
            });
            None
        }
        BackendRequest::ApplyConfigProfile { profile_id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .apply_config_profile(&profile_id)
                    .map(|profile| format!("已应用配置方案：{}", profile.display_name))
                    .map_err(|error| error_text(&error));
                send_profile_operation(&backend, &out, result);
            });
            None
        }
        BackendRequest::SaveConfigProfile { profile_id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .save_current_config_profile(&profile_id)
                    .map(|profile| format!("已更新配置方案：{}", profile.display_name))
                    .map_err(|error| error_text(&error));
                send_profile_operation(&backend, &out, result);
            });
            None
        }
        BackendRequest::DeleteConfigProfile { profile_id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .delete_config_profile(&profile_id)
                    .map(|()| "已删除配置方案，并自动解除受管实例的默认配置绑定。".to_string())
                    .map_err(|error| error_text(&error));
                send_profile_operation(&backend, &out, result);
            });
            None
        }
        BackendRequest::ExportConfigProfile { profile_id } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .export_config_profile(&profile_id, None)
                    .map(|path| format!("配置方案已导出：{path}"))
                    .map_err(|error| error_text(&error));
                send_operation(&out, result);
            });
            None
        }
        BackendRequest::ImportConfigProfile { path } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .import_config_profile(&path, None)
                    .map(|profile| format!("已导入配置方案：{}", profile.display_name))
                    .map_err(|error| error_text(&error));
                send_profile_operation(&backend, &out, result);
            });
            None
        }
        BackendRequest::RestoreConfigBackup {
            client_id,
            backup_id,
        } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .restore_config_backup(&client_id, &backup_id)
                    .map(|()| "已恢复配置备份，并自动备份恢复前配置。".to_string())
                    .map_err(|error| error_text(&error));
                send_profile_operation(&backend, &out, result);
            });
            None
        }
        BackendRequest::SetClientConfigProfile {
            installation_id,
            profile_id,
        } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .set_client_config_profile(&installation_id, profile_id.as_deref())
                    .map(|client| {
                        if client.config_profile_id.is_some() {
                            format!("已为 {} 绑定默认账号。", client.display_name)
                        } else {
                            format!("{} 已改为沿用当前账号。", client.display_name)
                        }
                    })
                    .map_err(|error| error_text(&error));
                send_profile_operation(&backend, &out, result);
            });
            None
        }
        BackendRequest::InspectSteamOverride { install_dir } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .steam_override_inspection(&install_dir)
                    .map_err(|error| error_text(&error));
                send(
                    &out,
                    BackendEvent::SteamOverrideUpdated {
                        install_dir,
                        result,
                    },
                );
            });
            None
        }
        BackendRequest::InstallSteamOverride {
            install_dir,
            package_dir,
        } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .install_steam_third_party_override(&install_dir, &package_dir)
                    .map_err(|error| error_text(&error));
                send(
                    &out,
                    BackendEvent::SteamOverrideUpdated {
                        install_dir,
                        result,
                    },
                );
                send(
                    &out,
                    BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                );
            });
            None
        }
        BackendRequest::RestoreSteamOfficial { install_dir } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .restore_steam_official_override(&install_dir)
                    .map_err(|error| error_text(&error));
                send(
                    &out,
                    BackendEvent::SteamOverrideUpdated {
                        install_dir,
                        result,
                    },
                );
                send(
                    &out,
                    BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                );
            });
            None
        }
        BackendRequest::SetSteamAutoReapply {
            install_dir,
            enabled,
        } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .set_steam_override_auto_reapply(&install_dir, enabled)
                    .map_err(|error| error_text(&error));
                send(
                    &out,
                    BackendEvent::SteamOverrideUpdated {
                        install_dir,
                        result,
                    },
                );
            });
            None
        }
        BackendRequest::ReapplySteamOverride { install_dir } => {
            let backend = backend.clone();
            let out = out.clone();
            runtime.spawn_blocking(move || {
                let result = backend
                    .reapply_steam_override(&install_dir)
                    .map_err(|error| error_text(&error));
                send(
                    &out,
                    BackendEvent::SteamOverrideUpdated {
                        install_dir,
                        result,
                    },
                );
                send(
                    &out,
                    BackendEvent::Snapshot(Box::new(build_snapshot(&backend))),
                );
            });
            None
        }
        other => Some(other),
    }
}

/// 发送配置方案操作结果并按成功与否刷新快照。
fn send_profile_operation(
    backend: &Backend,
    out: &Sender<BackendEvent>,
    result: Result<String, String>,
) {
    match result {
        Ok(message) => {
            send(out, BackendEvent::OperationSucceeded { message });
            send(
                out,
                BackendEvent::Snapshot(Box::new(build_snapshot(backend))),
            );
        }
        Err(message) => send(out, BackendEvent::OperationFailed { message }),
    }
}

/// 发送无快照刷新的操作结果。
fn send_operation(out: &Sender<BackendEvent>, result: Result<String, String>) {
    match result {
        Ok(message) => send(out, BackendEvent::OperationSucceeded { message }),
        Err(message) => send(out, BackendEvent::OperationFailed { message }),
    }
}

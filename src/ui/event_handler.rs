//! UI 顶层事件与业务事件处理。

use super::backend_bridge::{BackendEvent, UpsertClientTarget};
use super::state::{AppUpdateUi, DiskUi, OfficialProgressUi, PrepareUi, ToastTone, UiCtx, UiPhase};
use crate::service::events::AppEvent;
use crate::service::StorageOutcome;
use nsh_core::prelude::{set_color_scheme, Appearance};

impl UiCtx {
    /// 处理一条后台事件。
    pub fn handle_event(&self, event: BackendEvent) {
        match event {
            BackendEvent::App(event) => self.handle_app_event(event),
            BackendEvent::Snapshot(snapshot) => self.apply_snapshot(*snapshot),
            BackendEvent::ScanFinished { result } => {
                let cancelled = result.as_ref().is_err_and(|error| {
                    error.to_ascii_lowercase().contains("cancel") || error.contains("取消")
                });
                self.scan.update(|scan| {
                    scan.running = false;
                    scan.note = if cancelled {
                        "已取消扫描。".to_string()
                    } else {
                        match &result {
                            Ok(count) => format!("扫描完成，发现 {count} 个完整客户端。"),
                            Err(error) => format!("扫描失败：{error}"),
                        }
                    };
                });
                match result {
                    Ok(count) => self.notify(
                        ToastTone::Success,
                        format!("扫描完成，发现 {count} 个完整客户端。"),
                    ),
                    Err(_) if cancelled => self.notify(ToastTone::Info, "已取消扫描。".to_string()),
                    Err(error) => self.notify(ToastTone::Error, format!("扫描失败：{error}")),
                }
            }
            BackendEvent::ValidateFinished { result } => {
                if !self.validating.get_untracked() {
                    return;
                }
                self.validating.set(false);
                self.validate_result.set(Some(result.clone()));
                if let Err(error) = result {
                    self.notify(ToastTone::Error, format!("目录校验未通过：{error}"));
                }
            }
            BackendEvent::UpsertClientFinished { target, result } => {
                self.upsert_pending.set(None);
                self.validating.set(false);
                match result {
                    Ok(client) => {
                        self.notify(
                            ToastTone::Success,
                            format!("已保存客户端：{}", client.display_name),
                        );
                        match target {
                            UpsertClientTarget::AddDialog => {
                                self.show_add_dialog.set(false);
                                self.validate_result.set(None);
                                self.add_dialog_name.set(String::new());
                            }
                            UpsertClientTarget::Locate => {
                                self.validate_result.set(Some(Ok(client)));
                                let state = self.launcher.get_untracked();
                                if state.onboarding_step
                                    == crate::onboarding::OnboardingStep::Locate
                                {
                                    self.update_launcher(|state| state.advance());
                                    self.enter_tour_page();
                                }
                            }
                        }
                    }
                    Err(error) => {
                        self.notify(ToastTone::Error, format!("保存客户端失败：{error}"));
                        self.validate_result.set(Some(Err(error)));
                    }
                }
            }
            BackendEvent::SettingsSaved { result } => {
                self.settings_saving.set(false);
                match result {
                    Ok(()) => {
                        self.settings_dirty.set(false);
                        let draft = self.settings_draft.get_untracked();
                        let name = draft.player_name.trim().to_string();
                        self.profile_name.set(name.clone());
                        let use_manifest_source = draft.use_manifest_source;
                        let manifest_url = draft.manifest_url.trim().to_string();
                        self.update_launcher(|state| {
                            state.player_name = name;
                            state.use_manifest_source = use_manifest_source;
                            state.manifest_url = manifest_url;
                        });
                        self.notify(ToastTone::Success, "设置已保存。".to_string());
                    }
                    Err(error) => {
                        self.notify(ToastTone::Error, format!("保存设置失败：{error}"));
                    }
                }
            }
            BackendEvent::ClientUpdateFinished { request_id, result } => {
                if self.client_update_seq.with(|seq| *seq) != request_id {
                    return;
                }
                let Some((target_client_id, target_channel)) =
                    self.pending_update_target.get_untracked()
                else {
                    // 用户已切换客户端/渠道，旧请求结果直接丢弃。
                    return;
                };
                let current_client_id = self
                    .snapshot
                    .get_untracked()
                    .default_client
                    .map(|client| client.id);
                if current_client_id.as_deref() != Some(target_client_id.as_str())
                    || self.channel.get_untracked() != target_channel
                {
                    self.pending_update_target.set(None);
                    self.update_checking.set(false);
                    return;
                }
                self.pending_update_target.set(None);
                self.update_checking.set(false);
                match &result {
                    Ok(check) => {
                        if check.needs_update {
                            self.notify(
                                ToastTone::Info,
                                format!(
                                    "发现新版本 {}（当前 {}）。",
                                    check.latest_version,
                                    check.current_version.as_deref().unwrap_or("未知")
                                ),
                            );
                        } else if check.is_up_to_date() {
                            self.notify(ToastTone::Success, "当前已是最新版本。".to_string());
                        } else if let Some(message) = &check.message {
                            self.notify(ToastTone::Info, message.clone());
                        } else {
                            self.notify(
                                ToastTone::Info,
                                "无法自动更新，请查看检查结果。".to_string(),
                            );
                        }
                    }
                    Err(error) => self.notify(ToastTone::Error, format!("检查更新失败：{error}")),
                }
                self.update_result.set(Some(result));
            }
            BackendEvent::OfficialReleasesFinished { client_id, result } => {
                if self.official_loading.get_untracked().as_deref() == Some(client_id.as_str()) {
                    self.official_loading.set(None);
                }
                if let Err(error) = &result {
                    self.notify(ToastTone::Error, format!("获取官方历史版本失败：{error}"));
                }
                let selected_client_id = self
                    .selected_updates_client()
                    .map(|client| client.client_id);
                if selected_client_id.as_deref() == Some(client_id.as_str()) {
                    self.official_releases.set(Some((client_id, result)));
                }
            }
            BackendEvent::OfficialInstallFinished {
                client_id,
                version,
                result,
            } => {
                let matches_current = self.official_installing.get_untracked().as_ref()
                    == Some(&(client_id.clone(), version.clone()));
                if matches_current {
                    self.official_installing.set(None);
                    self.official_progress.set(None);
                }
                match result {
                    Ok(client) => self.notify(
                        ToastTone::Success,
                        format!(
                            "已安装 {} v{}，目录：{}",
                            client.display_name, version, client.install_dir
                        ),
                    ),
                    Err(error) => self.notify(
                        ToastTone::Error,
                        format!("安装 {} v{} 失败：{error}", client_id, version),
                    ),
                }
            }
            BackendEvent::AppUpdateFinished { result } => {
                self.app_update_checking.set(false);
                let mapped = result.map(|check| AppUpdateUi {
                    current_version: check.current_version,
                    latest_version: check.latest_version,
                    has_update: check.has_update,
                    release_url: check.release_url,
                    release_notes: check.release_notes,
                });
                match &mapped {
                    Ok(check) if check.has_update => self.notify(
                        ToastTone::Info,
                        format!("启动器有新版本 {}。", check.latest_version),
                    ),
                    Ok(_) => self.notify(ToastTone::Success, "启动器已是最新版本。".to_string()),
                    Err(error) => {
                        self.notify(ToastTone::Error, format!("检查启动器更新失败：{error}"))
                    }
                }
                self.app_update.set(Some(mapped));
            }
            BackendEvent::DiskProbeFinished { result } => {
                if let Ok(probe) = result {
                    self.disk_info.set(Some(DiskUi {
                        free_bytes: probe.free_bytes,
                        total_bytes: probe.total_bytes,
                        is_ssd: probe.is_ssd,
                        mount_point: probe.mount_point,
                    }));
                }
            }
            BackendEvent::StorageUpdated { result } => self.handle_storage_updated(result),
            BackendEvent::LaunchFinished { result } => {
                self.launching.set(false);
                match result {
                    Ok(name) => {
                        self.notify(ToastTone::Success, format!("已启动 {name}。"));
                        self.refresh();
                        let settings = self.snapshot.get_untracked().settings;
                        if settings.close_panel_after_launch {
                            self.hide_to_tray_with_animation();
                        }
                    }
                    Err(error) => {
                        self.notify(ToastTone::Error, format!("启动失败：{error}"));
                        // 启动前可能已切换共享配置方案；失败后刷新快照保持活动状态一致。
                        self.refresh();
                    }
                }
            }
            BackendEvent::SteamOverrideUpdated {
                install_dir,
                result,
            } => match result {
                Ok(inspection) => {
                    let message = inspection.message.clone();
                    self.steam_overrides.update(|items| {
                        if let Some(entry) = items
                            .iter_mut()
                            .find(|(path, _)| path.eq_ignore_ascii_case(&install_dir))
                        {
                            entry.1 = inspection;
                        } else {
                            items.push((install_dir, inspection));
                        }
                    });
                    self.notify(ToastTone::Info, message);
                }
                Err(error) => {
                    self.notify(ToastTone::Error, format!("Steam 覆盖操作失败：{error}"));
                }
            },
            BackendEvent::DownloadStarted(job) => {
                self.download_starting.set(false);
                self.verify_progress.set(None);
                self.download.set(Some(job));
            }
            BackendEvent::JobUpdated(job) => {
                self.download.set(Some(job));
            }
            BackendEvent::PrepareFinished { result } => {
                if let Err(error) = result {
                    let already_shown = self
                        .prepare
                        .get_untracked()
                        .is_some_and(|prepare| prepare.error.is_some());
                    if !already_shown {
                        self.notify(ToastTone::Error, format!("没有准备好 DDNet：{error}"));
                    }
                }
            }
            BackendEvent::OperationSucceeded { message } => {
                self.notify(ToastTone::Success, message);
            }
            BackendEvent::OperationFailed { message } => {
                if message.starts_with("无法开始下载") {
                    self.download_starting.set(false);
                }
                // 安装请求在进入 blocking 之前被拒绝时，把本地临时 Installing 卡片复位为失败。
                if (message.starts_with("无法安装更新") || message.starts_with("安装失败"))
                    && self.download.get_untracked().is_some_and(|job| {
                        job.status == crate::models::DownloadJobStatus::Installing
                    })
                {
                    self.download.update(|slot| {
                        if let Some(job) = slot {
                            if job.status == crate::models::DownloadJobStatus::Installing {
                                job.status = crate::models::DownloadJobStatus::Failed;
                                job.error = Some(message.clone());
                            }
                        }
                    });
                }
                self.notify(ToastTone::Error, message);
            }
            BackendEvent::Fatal(message) => {
                self.fatal.set(Some(message));
                self.phase.set(UiPhase::Fatal);
            }
        }
    }

    /// 处理存储概览读取、备份创建/恢复/删除与缓存清理结果。
    fn handle_storage_updated(&self, result: Result<StorageOutcome, String>) {
        self.storage_busy.set(None);
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => {
                self.notify(ToastTone::Error, format!("存储操作失败：{error}"));
                self.storage_error.set(Some(error));
                return;
            }
        };
        self.storage_error.set(None);
        let overview_backup_dir = outcome.overview.backup_dir.clone();
        self.storage.set(Some(outcome.overview));
        if outcome.data_restored {
            // 恢复会替换整套持久化数据，旧的内存下载卡片与未保存草稿不再有效。
            self.download.set(None);
            self.verify_progress.set(None);
            self.update_result.set(None);
            self.update_checking.set(false);
            self.pending_update_target.set(None);
            self.settings_dirty.set(false);
        }
        if let Some(state) = outcome.restored_launcher_state {
            set_color_scheme(if state.light_mode {
                Appearance::Light
            } else {
                Appearance::Dark
            });
            self.profile_name.set(state.player_name.clone());
            self.launcher.set(state);
        }
        if let Some(message) = outcome.message {
            self.notify(ToastTone::Success, message);
        }
        if !outcome.warnings.is_empty() {
            self.notify(ToastTone::Error, outcome.warnings.join("；"));
        }
        // 恢复的启动器配置可能带有其他备份位置，切到该位置重新读取概览保持界面一致。
        if outcome.data_restored && !overview_backup_dir.eq_ignore_ascii_case(&self.backup_dir()) {
            self.load_storage();
        }
    }

    /// 处理业务事件总线事件。
    fn handle_app_event(&self, event: AppEvent) {
        match event {
            AppEvent::ScanProgress(progress) => self.apply_scan_progress(progress),
            AppEvent::DownloadProgress(job) => {
                if self.accept_job_event(&job.id) {
                    self.download.set(Some(job));
                }
            }
            AppEvent::DownloadCompleted(job) => {
                if self.accept_job_event(&job.id) {
                    self.verify_progress.set(None);
                    self.download.set(Some(job));
                    self.notify(
                        ToastTone::Success,
                        "下载与校验完成，可以安装更新。".to_string(),
                    );
                }
            }
            AppEvent::DownloadFailed(job) => {
                if !self.accept_job_event(&job.id) {
                    return;
                }
                self.verify_progress.set(None);
                let canceled = job.status == crate::models::DownloadJobStatus::Canceled;
                let message = if canceled {
                    "已取消下载，临时文件已清理。".to_string()
                } else {
                    format!(
                        "下载失败：{}",
                        job.error.as_deref().unwrap_or("未知网络错误")
                    )
                };
                self.download.set(Some(job));
                self.notify(
                    if canceled {
                        ToastTone::Info
                    } else {
                        ToastTone::Error
                    },
                    message,
                );
            }
            AppEvent::VerifyProgress {
                client_installation_id,
                bytes_read,
                total,
            } => {
                self.verify_progress
                    .set(Some((client_installation_id, bytes_read, total)));
            }
            AppEvent::InstallProgress(job_id) => {
                self.verify_progress.set(None);
                if self
                    .download
                    .get_untracked()
                    .is_some_and(|job| job.id == job_id)
                {
                    self.download.update(|slot| {
                        if let Some(job) = slot {
                            job.status = crate::models::DownloadJobStatus::Installing;
                        }
                    });
                }
            }
            AppEvent::InstallCompleted(job) => {
                self.verify_progress.set(None);
                self.download.set(Some(job));
                self.refresh();
            }
            AppEvent::InstallFailed(job) => {
                self.verify_progress.set(None);
                self.download.set(Some(job));
                self.refresh();
            }
            AppEvent::PrepareProgress(progress) => {
                let ui = PrepareUi::from(*progress);
                if ui.done {
                    if let Some(error) = &ui.error {
                        self.notify(ToastTone::Error, error.clone());
                    } else if ui.client_ready {
                        self.notify(
                            ToastTone::Success,
                            "DDNet 已就绪，进入主界面后就能启动。".to_string(),
                        );
                    }
                }
                self.prepare.set(Some(ui));
            }
            AppEvent::OfficialInstallProgress(event) => {
                if self.official_installing.get_untracked().as_ref()
                    != Some(&(event.client_id.clone(), event.version.clone()))
                {
                    return;
                }
                let progress = event.progress;
                self.official_progress.set(Some(OfficialProgressUi {
                    client_id: event.client_id,
                    version: event.version,
                    stage: progress.stage,
                    progress: progress.progress,
                    detail: progress.detail,
                    done: progress.done,
                }));
            }
            AppEvent::ClientExited {
                client_installation_id,
            } => {
                self.refresh();
                let settings = self.snapshot.get_untracked().settings;
                if settings.exit_game_show_launcher {
                    self.restore_window();
                }
                let name = client_installation_id
                    .as_deref()
                    .and_then(|id| {
                        self.snapshot
                            .get_untracked()
                            .clients
                            .into_iter()
                            .find(|client| client.id == id)
                    })
                    .map(|client| client.display_name)
                    .unwrap_or_else(|| "游戏".to_string());
                self.notify(ToastTone::Info, format!("{name} 已退出。"));
            }
            AppEvent::PlaytimeChanged => {
                self.refresh();
            }
        }
    }
}

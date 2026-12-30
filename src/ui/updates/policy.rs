//! 更新页的逐客户端自动更新策略面板。

use crate::models::{
    ClientAutoUpdatePolicy, UpdateCheckPolicy, UpdateDownloadPolicy, UpdateInstallPolicy,
};
use crate::ui::backend_bridge::BackendRequest;
use crate::ui::state::UiCtx;
use crate::ui::theme::*;
use nsh_core::prelude::*;

type PolicyControl = (&'static str, bool, Box<dyn Fn() + 'static>);

/// 所选客户端的自动检查 / 下载 / 安装策略。
pub(super) fn update_policy_panel(ctx: &UiCtx, client_id: &str) -> View {
    let ctx_panel = ctx.clone();
    let client_id = client_id.to_string();
    view().w_full().child(
        dynamic(move || -> Vec<AnyElement> {
            let Some(client) = ctx_panel
                .snapshot
                .get()
                .clients
                .into_iter()
                .find(|client| client.id == client_id)
            else {
                return vec![];
            };
            vec![policy_panel(&ctx_panel, &client)]
        })
        .into_element(),
    )
}

fn policy_panel(ctx: &UiCtx, client: &crate::models::ClientInstallation) -> AnyElement {
    let policy = client.auto_update_policy.clone();
    let id = client.id.as_str();
    let mut children: Vec<AnyElement> = vec![policy_title(client)];
    children.extend([
        policy_check_row(ctx, id, &policy),
        policy_download_row(ctx, id, &policy),
        policy_install_row(ctx, id, &policy),
    ]);
    if !client.manager_owned {
        children.push(
            t_dim(
                "外部实例不会自动下载或安装更新；需要启动器托管更新时请先由启动器安装到受管实例目录。",
                11.0,
            )
            .into_element(),
        );
    }
    view()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .p(px(12.0))
        .rounded_xl()
        .bg(TINT_06)
        .children(children)
        .into_element()
}

fn policy_title(client: &crate::models::ClientInstallation) -> AnyElement {
    t_body(
        format!(
            "更新策略 · {}（{}）",
            client.display_name,
            if client.manager_owned {
                "受管实例"
            } else {
                "外部实例，仅提示，不自动写入程序目录"
            }
        ),
        12.0,
    )
    .text_color(TEXT_SOFT)
    .into_element()
}

fn policy_check_row(ctx: &UiCtx, client_id: &str, policy: &ClientAutoUpdatePolicy) -> AnyElement {
    let mut options = Vec::new();
    for (label, value) in [
        ("启动时", UpdateCheckPolicy::OnStartup),
        ("定时", UpdateCheckPolicy::Scheduled),
        ("手动", UpdateCheckPolicy::Manual),
    ] {
        let selected = policy.check == value;
        let mut next = policy.clone();
        next.check = value;
        options.push((label, selected, next));
    }
    policy_row(ctx, client_id, "自动检查", options, 250.0).into_element()
}

fn policy_download_row(
    ctx: &UiCtx,
    client_id: &str,
    policy: &ClientAutoUpdatePolicy,
) -> AnyElement {
    let mut options = Vec::new();
    for (label, value) in [
        ("自动下载", UpdateDownloadPolicy::Automatic),
        ("询问", UpdateDownloadPolicy::Ask),
        ("从不", UpdateDownloadPolicy::Never),
    ] {
        let selected = policy.download == value;
        let mut next = policy.clone();
        next.download = value;
        options.push((label, selected, next));
    }
    policy_row(ctx, client_id, "下载方式", options, 250.0).into_element()
}

fn policy_install_row(ctx: &UiCtx, client_id: &str, policy: &ClientAutoUpdatePolicy) -> AnyElement {
    let mut options = Vec::new();
    for (label, value) in [
        ("提示安装", UpdateInstallPolicy::Prompt),
        ("退出后安装", UpdateInstallPolicy::OnExit),
        ("自动安装", UpdateInstallPolicy::Silent),
        ("仅提示", UpdateInstallPolicy::NotifyOnly),
    ] {
        let selected = policy.install == value;
        let mut next = policy.clone();
        next.install = value;
        options.push((label, selected, next));
    }
    policy_row(ctx, client_id, "安装方式", options, 320.0).into_element()
}

/// 单行策略选择器；选项回调提交新的策略快照。
fn policy_row(
    ctx: &UiCtx,
    client_id: &str,
    label: &'static str,
    options: Vec<(&'static str, bool, ClientAutoUpdatePolicy)>,
    width: f32,
) -> View {
    let mut controls: Vec<PolicyControl> = Vec::new();
    for (label, selected, next_policy) in options {
        let ctx_click = ctx.clone();
        let id = client_id.to_string();
        controls.push((
            label,
            selected,
            Box::new(move || {
                // 先乐观更新本地快照，避免连续点击不同策略行时用旧整份策略覆盖。
                let optimistic = next_policy.clone();
                ctx_click.snapshot.update(|snapshot| {
                    if let Some(client) = snapshot.clients.iter_mut().find(|c| c.id == id) {
                        client.auto_update_policy = optimistic.clone();
                    }
                });
                ctx_click.request(BackendRequest::UpdateClientUpdatePolicy {
                    id: id.clone(),
                    policy: next_policy.clone(),
                });
            }),
        ));
    }
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .gap_3()
        .child(t_dim(label, 11.5))
        .child(segmented_control(width, controls))
}

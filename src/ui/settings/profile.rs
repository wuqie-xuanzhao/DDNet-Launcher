//! 设置页「玩家与引导」分区：昵称与重新播放首次引导。

use super::{
    draft_changed, draft_input, setting_label_marked, setting_note, setting_row,
    setting_row_layout, settings_group, SETTINGS_INLINE_INPUT_WIDTH,
};
use crate::ui::backend_bridge::BackendRequest;
use crate::ui::state::{LocateTab, Page, UiCtx, UiPhase};
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 设置页「玩家与引导」分区。
pub(super) fn profile_section(ctx: &UiCtx) -> View {
    let ctx_guide = ctx.clone();
    let rows = vec![
        setting_row_layout(
            setting_label_marked(
                "启动器昵称",
                "1–15 个字符，显示在启动台问候与告别页。",
                draft_changed(ctx, |draft, saved| draft.player_name != saved.player_name),
            ),
            draft_input(
                ctx,
                "例如：DDNet Player",
                |draft| draft.player_name.clone(),
                |draft, value| draft.player_name = value,
            )
            .max_length(15u32)
            .w(px(SETTINGS_INLINE_INPUT_WIDTH)),
        ),
        setting_row(
            "重新打开首次引导",
            "重新打开引导不会清除已登记的客户端，只会从头展示介绍、昵称、定位与导览。",
            btn_secondary(text("重新打开首次引导"), move || {
                let draft = ctx_guide.settings_draft.get_untracked();
                let name = draft.player_name.trim().to_string();
                ctx_guide.profile_name.set(name.clone());
                ctx_guide.update_launcher(|state| {
                    state.player_name = name;
                    state.use_manifest_source = draft.use_manifest_source;
                    state.manifest_url = draft.manifest_url.trim().to_string();
                    state.restart_onboarding();
                });
                ctx_guide.locate_tab.set(LocateTab::Download);
                ctx_guide.validate_result.set(None);
                ctx_guide.prepare.set(None);
                ctx_guide.prepare_target_touched.set(false);
                ctx_guide.phase.set(UiPhase::Onboarding);
                ctx_guide.go_to_page(Page::Home);
                let target = ctx_guide.prepare_target.get_untracked();
                ctx_guide.request(BackendRequest::ProbeDisk { path: target });
            }),
        ),
    ];
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .child(settings_group("玩家昵称与首次引导", rows))
        .child(setting_note(
            "昵称只保存在本机启动器状态文件中；可以随时重新播放首次引导。",
        ))
}

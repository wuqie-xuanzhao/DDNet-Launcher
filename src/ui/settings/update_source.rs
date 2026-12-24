//! 设置页「更新源」分区。

use super::{
    draft_changed, draft_input, draft_toggle_row, setting_label_marked, setting_note,
    setting_row_layout, settings_group, SETTINGS_INLINE_INPUT_WIDTH,
};
use crate::ui::state::UiCtx;
use nsh_core::prelude::*;

/// 设置页「更新源」分区。
pub(super) fn update_source_section(ctx: &UiCtx) -> View {
    let rows = vec![
        draft_toggle_row(
            ctx,
            "使用自维护 manifest 更新源",
            "默认按客户端内置来源检查更新；开启后检查更新与下载会强制读取 manifest。",
            |draft| draft.use_manifest_source,
            |draft, value| draft.use_manifest_source = value,
        ),
        setting_row_layout(
            setting_label_marked(
                "manifest 地址",
                "仅在上方开关开启时使用；必须为 HTTPS 地址。",
                draft_changed(ctx, |draft, saved| draft.manifest_url != saved.manifest_url),
            ),
            draft_input(
                ctx,
                "https://example.com/manifest.json",
                |draft| draft.manifest_url.clone(),
                |draft, value| draft.manifest_url = value,
            )
            .w(px(SETTINGS_INLINE_INPUT_WIDTH)),
        ),
    ];
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w_full()
        .child(settings_group("高级更新源", rows))
        .child(setting_note(
            "给需要自定义更新清单的玩家使用；普通流程保持默认即可。",
        ))
}

//! 设置页共享的设置行组件与草稿辅助。

use crate::models::NetworkRouteMode;
use crate::ui::state::{SettingsDraft, UiCtx};
use crate::ui::theme::*;
use nsh_core::prelude::*;

/// 设置行左右内边距。
pub(crate) const SETTINGS_ROW_PADDING_X: f32 = 22.0;
/// 设置行上下内边距。
const SETTINGS_ROW_PADDING_Y: f32 = 16.0;
/// 行内单行输入框宽度。
pub(crate) const SETTINGS_INLINE_INPUT_WIDTH: f32 = 320.0;

/// 根据已保存的设置与启动器状态构造当前基线草稿。
pub(crate) fn saved_draft(ctx: &UiCtx) -> SettingsDraft {
    SettingsDraft::from_parts(
        &ctx.snapshot.get_untracked().settings,
        &ctx.launcher.get_untracked(),
    )
}

/// 草稿与已保存设置是否存在有效差异。
fn drafts_differ(draft: &SettingsDraft, saved: &SettingsDraft) -> bool {
    let mut comparable = draft.clone();
    if comparable.route_mode != NetworkRouteMode::LocalProxy {
        comparable.proxy_url = saved.proxy_url.clone();
    }
    comparable != *saved
}

/// 每次编辑草稿后重新计算未保存状态，改动回退到基线时自动隐藏保存入口。
fn refresh_dirty(ctx: &UiCtx) {
    let draft = ctx.settings_draft.get_untracked();
    let saved = saved_draft(ctx);
    ctx.settings_dirty.set(drafts_differ(&draft, &saved));
}

/// 响应式判定草稿字段是否与已保存设置不同。
pub(crate) fn draft_changed(
    ctx: &UiCtx,
    changed: impl Fn(&SettingsDraft, &SettingsDraft) -> bool + 'static,
) -> impl Fn() -> bool + 'static {
    let ctx = ctx.clone();
    move || {
        if !ctx.settings_dirty.get() {
            return false;
        }
        let draft = ctx.settings_draft.get();
        let saved = SettingsDraft::from_parts(&ctx.snapshot.get().settings, &ctx.launcher.get());
        changed(&draft, &saved)
    }
}

/// 响应式判定草稿字段是否与已保存设置不同（按字段读取器比较）。
pub(crate) fn field_dirty<T: PartialEq + 'static>(
    ctx: &UiCtx,
    getter: fn(&SettingsDraft) -> T,
) -> impl Fn() -> bool + 'static {
    draft_changed(ctx, move |draft, saved| getter(draft) != getter(saved))
}

/// 设置分组标题（位于卡片外上方的小号弱化文字）。
pub(crate) fn t_group(title: &'static str) -> Text {
    text(title)
        .font_family(FONT_BODY)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(12.5))
        .text_color(MUTED)
}

/// 行间细分隔线，左右与行内文字对齐。
pub(crate) fn setting_divider() -> View {
    view()
        .w_full()
        .px(px(SETTINGS_ROW_PADDING_X))
        .child(view().w_full().h(px(1.0)).bg(BORDER))
}

/// 设置行左侧的标签与说明。
pub(crate) fn setting_label(label: &'static str, hint: &'static str) -> View {
    view()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            t_body(label, 14.0)
                .text_color(TEXT)
                .font_weight(FontWeight::MEDIUM),
        )
        .child(t_dim(hint, 11.5))
}

/// 设置行左侧的标签与说明；`dirty` 为真时在标题右侧显示青色圆点。
pub(crate) fn setting_label_marked(
    label: &'static str,
    hint: &'static str,
    dirty: impl Fn() -> bool + 'static,
) -> View {
    view()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .child(
                    t_body(label, 14.0)
                        .text_color(TEXT)
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(dynamic(move || -> Vec<AnyElement> {
                    if dirty() {
                        vec![view()
                            .size(px(6.0))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(ACCENT)
                            .into_element()]
                    } else {
                        Vec::new()
                    }
                })),
        )
        .child(t_dim(hint, 11.5))
}

/// 左标签、右控件的设置行布局。
pub(crate) fn setting_row_layout(label: View, control: impl IntoElement) -> View {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .gap(px(24.0))
        .px(px(SETTINGS_ROW_PADDING_X))
        .py(px(SETTINGS_ROW_PADDING_Y))
        .child(view().flex_1().min_w(px(0.0)).child(label))
        .child(view().flex_shrink_0().child(control))
}

/// 左标签、右控件的设置行。
pub(crate) fn setting_row(
    label: &'static str,
    hint: &'static str,
    control: impl IntoElement,
) -> View {
    setting_row_layout(setting_label(label, hint), control)
}

/// 标签在上、控件铺满的设置行布局（多行输入、列表信息等）。
pub(crate) fn setting_stack_row_layout(label: View, control: impl IntoElement) -> View {
    view()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .w_full()
        .px(px(SETTINGS_ROW_PADDING_X))
        .py(px(SETTINGS_ROW_PADDING_Y))
        .child(label)
        .child(control)
}

/// 标签在上、控件铺满的设置行（多行输入、列表信息等）。
pub(crate) fn setting_stack_row(
    label: &'static str,
    hint: &'static str,
    control: impl IntoElement,
) -> View {
    setting_stack_row_layout(setting_label(label, hint), control)
}

/// 设置分组：卡片外小标题 + 内部自动插入分隔线的行列表。
pub(crate) fn settings_group(title: &'static str, rows: Vec<View>) -> View {
    let mut card = panel().w_full();
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            card = card.child(setting_divider());
        }
        card = card.child(row);
    }
    view()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .w_full()
        .child(t_group(title))
        .child(card)
}

/// 卡片下方的补充说明。
pub(crate) fn setting_note(hint: &'static str) -> View {
    view().w_full().px(px(4.0)).child(t_dim(hint, 11.0))
}

/// 绑定到 `SettingsDraft` 布尔字段的开关行。
pub(crate) fn draft_toggle_row(
    ctx: &UiCtx,
    label: &'static str,
    hint: &'static str,
    getter: fn(&SettingsDraft) -> bool,
    setter: fn(&mut SettingsDraft, bool),
) -> View {
    let ctx_toggle = ctx.clone();
    view().w_full().child(dynamic(move || -> Vec<AnyElement> {
        let checked = getter(&ctx_toggle.settings_draft.get());
        let ctx_click = ctx_toggle.clone();
        let control = toggle_switch(checked, label, move || {
            let next = !getter(&ctx_click.settings_draft.get_untracked());
            update_draft(&ctx_click, |draft| setter(draft, next));
        });
        let dirty = field_dirty(&ctx_toggle, getter);
        vec![setting_row_layout(setting_label_marked(label, hint, dirty), control).into_element()]
    }))
}

/// 绑定到 `SettingsDraft` 字符串字段的单行输入框。
pub(crate) fn draft_input(
    ctx: &UiCtx,
    placeholder: &'static str,
    getter: fn(&SettingsDraft) -> String,
    setter: fn(&mut SettingsDraft, String),
) -> Input {
    let draft_value = ctx.settings_draft;
    let ctx_change = ctx.clone();
    text_input(
        move || draft_value.with(getter),
        placeholder,
        move |value| {
            ctx_change
                .settings_draft
                .update(|draft| setter(draft, value));
            refresh_dirty(&ctx_change);
        },
    )
}

/// 绑定到 `SettingsDraft` 字符串字段的多行输入框。
pub(crate) fn draft_area(
    ctx: &UiCtx,
    placeholder: &'static str,
    height: f32,
    getter: fn(&SettingsDraft) -> String,
    setter: fn(&mut SettingsDraft, String),
) -> Input {
    let draft_value = ctx.settings_draft;
    let ctx_change = ctx.clone();
    text_area(
        move || draft_value.with(getter),
        placeholder,
        height,
        move |value| {
            ctx_change
                .settings_draft
                .update(|draft| setter(draft, value));
            refresh_dirty(&ctx_change);
        },
    )
}

/// 更新设置草稿并刷新未保存状态。
pub(crate) fn update_draft(ctx: &UiCtx, update: impl FnOnce(&mut SettingsDraft)) {
    ctx.settings_draft.update(update);
    refresh_dirty(ctx);
}

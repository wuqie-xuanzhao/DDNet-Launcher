//! 游玩历史选择状态与快照日期的同步。

use super::UiCtx;

/// 首次快照时初始化游玩历史月份与选中日；跨天后仅在用户仍停留在“今天”时跟随滚动。
pub(super) fn sync_selection(ctx: &UiCtx, previous_today: &str, next_today: &str) {
    if next_today.is_empty() {
        return;
    }
    let next_month = next_today.get(0..7).unwrap_or_default();
    if previous_today.is_empty() {
        ctx.playtime_month.set(next_month.to_string());
        ctx.playtime_selected_day.set(next_today.to_string());
        return;
    }
    if previous_today == next_today {
        return;
    }
    if ctx.playtime_selected_day.get_untracked() != previous_today {
        return;
    }
    ctx.playtime_selected_day.set(next_today.to_string());
    let previous_month = previous_today.get(0..7).unwrap_or_default();
    if ctx.playtime_month.get_untracked() == previous_month {
        ctx.playtime_month.set(next_month.to_string());
    }
}

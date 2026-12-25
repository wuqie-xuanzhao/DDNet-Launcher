//! 选中日期的游玩详情卡片。

use super::helpers::*;
use super::PlaytimeView;
use crate::models::playtime::{ActivePlaySession, PlaytimeDay};
use crate::ui::home::weekday_cn;
use crate::ui::theme::*;
use nsh_core::prelude::*;

impl PlaytimeView<'_> {
    pub(super) fn selected_detail(&self) -> View {
        let record = self.day_map.get(self.selected_key.as_str()).copied();
        let seconds = record.map(|day| day.total_seconds).unwrap_or(0);
        let active = self
            .history
            .active
            .as_ref()
            .filter(|_| self.selected_key == self.today_key);
        let title = format!(
            "{} {}",
            date_label(self.selected_date),
            weekday_cn(self.selected_date.weekday())
        );
        let mut card = view()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(3.0))
            .p(px(10.0))
            .rounded_xl()
            .bg(TINT_06)
            .border(px(BORDER_WIDTH))
            .border_color(BORDER)
            .child(
                t_body(title, 12.5)
                    .text_color(TEXT)
                    .font_weight(FontWeight::SEMIBOLD),
            );
        let summary = if let Some(active) = active {
            format!(
                "正在游玩 {} · 今日累计 {}",
                active.client_name,
                format_duration_long(seconds)
            )
        } else if seconds == 0 {
            "这一天没有游玩记录。".to_string()
        } else {
            format!(
                "{} · {} 次启动",
                format_duration_long(seconds),
                record.map(|day| day.session_count).unwrap_or(0)
            )
        };
        card = card.child(t_dim(summary, 11.0).number_of_lines(1u32).truncate());
        if let Some(detail) = self.selected_detail_hint(record, active) {
            card = card.child(t_dim(detail, 10.5).number_of_lines(1u32).truncate());
        }
        card
    }

    fn selected_detail_hint(
        &self,
        record: Option<&PlaytimeDay>,
        active: Option<&ActivePlaySession>,
    ) -> Option<String> {
        if active.is_some() {
            return None;
        }
        if let Some(day) = record {
            if let Some(client) = day.clients.first() {
                return Some(format!("主要：{}", client_label(client)));
            }
        }
        if record.is_none() && self.history.days.is_empty() {
            return Some("通过启动台启动客户端后会自动计时。".to_string());
        }
        None
    }
}

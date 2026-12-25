//! 启动台日期文案：节日、时段问候与相对时间。

use time::{Date, Month, OffsetDateTime, UtcOffset, Weekday};

/// 解析快照日期；无效时退回当前本地日期。
pub(super) fn today_date(today_key: &str, now: OffsetDateTime) -> Date {
    let mut parts = today_key.split('-');
    let parsed = (|| {
        let year = parts.next()?.parse::<i32>().ok()?;
        let month = parts.next()?.parse::<u8>().ok()?;
        let day = parts.next()?.parse::<u8>().ok()?;
        Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()
    })();
    parsed.unwrap_or_else(|| now.date())
}

/// 首页日期标题，如 `12月25日 星期五 · 圣诞节`。
pub(super) fn date_heading(date: Date) -> String {
    let base = format!(
        "{}月{}日 {}",
        u8::from(date.month()),
        date.day(),
        weekday_cn(date.weekday())
    );
    match holiday_name(u8::from(date.month()), date.day()) {
        Some(holiday) => format!("{base} · {holiday}"),
        None => base,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holiday {
    NewYear,
    Valentines,
    WomensDay,
    AprilFools,
    LaborDay,
    YouthDay,
    ChildrensDay,
    PartyDay,
    ArmyDay,
    TeachersDay,
    NationalDay,
    Halloween,
    ChristmasEve,
    Christmas,
    NewYearsEve,
}

impl Holiday {
    fn from_date(month: u8, day: u8) -> Option<Self> {
        Some(match (month, day) {
            (1, 1) => Self::NewYear,
            (2, 14) => Self::Valentines,
            (3, 8) => Self::WomensDay,
            (4, 1) => Self::AprilFools,
            (5, 1) => Self::LaborDay,
            (5, 4) => Self::YouthDay,
            (6, 1) => Self::ChildrensDay,
            (7, 1) => Self::PartyDay,
            (8, 1) => Self::ArmyDay,
            (9, 10) => Self::TeachersDay,
            (10, 1) => Self::NationalDay,
            (10, 31) => Self::Halloween,
            (12, 24) => Self::ChristmasEve,
            (12, 25) => Self::Christmas,
            (12, 31) => Self::NewYearsEve,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::NewYear => "元旦",
            Self::Valentines => "情人节",
            Self::WomensDay => "妇女节",
            Self::AprilFools => "愚人节",
            Self::LaborDay => "劳动节",
            Self::YouthDay => "青年节",
            Self::ChildrensDay => "儿童节",
            Self::PartyDay => "建党节",
            Self::ArmyDay => "建军节",
            Self::TeachersDay => "教师节",
            Self::NationalDay => "国庆节",
            Self::Halloween => "万圣夜",
            Self::ChristmasEve => "平安夜",
            Self::Christmas => "圣诞节",
            Self::NewYearsEve => "跨年夜",
        }
    }

    fn phrase(self) -> String {
        match self {
            Self::Christmas => "圣诞快乐，钩钩命中。".to_string(),
            Self::ChristmasEve => "平安夜，愿每一钩都准。".to_string(),
            Self::NewYear => "新年快乐，愿钩钩命中。".to_string(),
            Self::NewYearsEve => "跨年夜，跑完最后一张图。".to_string(),
            Self::NationalDay | Self::LaborDay | Self::ChildrensDay => {
                format!("{}快乐，去跑张图吧。", self.name())
            }
            _ => format!("今天是{}，去跑张图吧。", self.name()),
        }
    }
}

/// 当天对应的公历节日。
pub(super) fn holiday_name(month: u8, day: u8) -> Option<&'static str> {
    Holiday::from_date(month, day).map(Holiday::name)
}

/// 跟随节日或时段的 DDNet 短句。
pub(super) fn flavor_phrase(month: u8, day: u8, hour: u8) -> String {
    if let Some(holiday) = Holiday::from_date(month, day) {
        return holiday.phrase();
    }
    match hour {
        0..=4 => "夜深了，矿洞还很安静。".to_string(),
        5..=8 => "清晨先来一张图热热身。".to_string(),
        9..=11 => "上午手感正好，去跑张图。".to_string(),
        12..=13 => "午休时间，来一局 DDNet。".to_string(),
        14..=17 => "午后闲暇，练两把钩锁。".to_string(),
        18..=21 => "夜色渐浓，正是开黑时。".to_string(),
        _ => "夜深了，最后一张就收工。".to_string(),
    }
}

/// 把最近游玩时间格式化为相对描述；按本地日历日区分昨天与更早。
pub(super) fn relative_time(timestamp: i64, now: OffsetDateTime) -> String {
    relative_time_with_offset(timestamp, now, &|timestamp| {
        local_offset_for(timestamp, now.offset())
    })
}

fn relative_time_with_offset(
    timestamp: i64,
    now: OffsetDateTime,
    offset_at: &dyn Fn(i64) -> UtcOffset,
) -> String {
    let Some(utc) = OffsetDateTime::from_unix_timestamp(timestamp).ok() else {
        return "时间未知".to_string();
    };
    let datetime = utc.to_offset(offset_at(timestamp));
    let day_diff = now.date().to_julian_day() - datetime.date().to_julian_day();
    if day_diff <= 0 {
        let seconds = now.unix_timestamp().saturating_sub(timestamp).max(0);
        if seconds < 60 {
            "刚刚".to_string()
        } else if seconds < 3600 {
            format!("{} 分钟前", seconds / 60)
        } else {
            format!("{} 小时前", seconds / 3600)
        }
    } else if day_diff == 1 {
        "昨天".to_string()
    } else {
        format!("{day_diff} 天前")
    }
}

/// 按该时间戳所在时区的本地偏移显示时间：今天/昨天/几月几日 + 时分。
pub(super) fn timestamp_label(timestamp: i64, now: OffsetDateTime) -> String {
    timestamp_label_with_offset(timestamp, now, &|timestamp| {
        local_offset_for(timestamp, now.offset())
    })
}

fn local_offset_for(timestamp: i64, fallback: UtcOffset) -> UtcOffset {
    OffsetDateTime::from_unix_timestamp(timestamp)
        .ok()
        .and_then(|datetime| UtcOffset::local_offset_at(datetime).ok())
        .unwrap_or(fallback)
}

fn timestamp_label_with_offset(
    timestamp: i64,
    now: OffsetDateTime,
    offset_at: &dyn Fn(i64) -> UtcOffset,
) -> String {
    let Some(utc) = OffsetDateTime::from_unix_timestamp(timestamp).ok() else {
        return "时间未知".to_string();
    };
    let datetime = utc.to_offset(offset_at(timestamp));
    let date = datetime.date();
    let prefix = if date == now.date() {
        "今天".to_string()
    } else if now.date().previous_day() == Some(date) {
        "昨天".to_string()
    } else {
        format!("{}月{}日", u8::from(date.month()), date.day())
    };
    format!("{prefix} {:02}:{:02}", datetime.hour(), datetime.minute())
}

/// 星期中文全称。
pub(crate) fn weekday_cn(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Monday => "星期一",
        Weekday::Tuesday => "星期二",
        Weekday::Wednesday => "星期三",
        Weekday::Thursday => "星期四",
        Weekday::Friday => "星期五",
        Weekday::Saturday => "星期六",
        Weekday::Sunday => "星期日",
    }
}

#[cfg(test)]
#[path = "../../test/home_date.rs"]
mod tests;

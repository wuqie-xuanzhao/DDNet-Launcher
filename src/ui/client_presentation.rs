//! 客户端公共展示：实际图标资源与展示标题。

use crate::models::ClientInstallation;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

/// 客户端图标 RGBA（128×128，由官方 ddnet.exe 图标资源提取）。
pub(crate) const CLIENT_ICON_RGBA: &[u8] = include_bytes!("../../assets/ddnet_icon.rgba");
/// 客户端图标源边长（像素）。
pub(crate) const CLIENT_ICON_SIDE: u32 = 128;

/// 渲染指定边长的客户端实际图标，保持比例居中。
pub(crate) fn client_icon(size: f32) -> View {
    view().flex().items_center().justify_center().child(
        image(ImageSrc::rgba(
            CLIENT_ICON_SIDE,
            CLIENT_ICON_SIDE,
            CLIENT_ICON_RGBA,
        ))
        .w(px(size))
        .h(px(size))
        .object_fit(ResizeMode::Contain),
    )
}

/// 客户端展示标题：存在有效且不同于显示名称的版本号时追加版本。
pub(crate) fn client_display_title(client: &ClientInstallation) -> String {
    match client
        .version
        .as_deref()
        .map(str::trim)
        .filter(|version| !version.is_empty() && *version != client.display_name)
    {
        Some(version) => format!("{} {version}", client.display_name),
        None => client.display_name.clone(),
    }
}

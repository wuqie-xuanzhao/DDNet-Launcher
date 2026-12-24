//! 官方历史版本更新说明的中文摘要。
//!
//! 官方更新说明原文保留在 `OfficialRelease::release_notes`，这里只补充维护者整理的
//! 中文摘要；未收录的版本仍显示官方英文原文，不伪造翻译。

/// 返回指定官方客户端版本的中文摘要。
pub fn official_notes_summary(client_id: &str, version: &str) -> Option<&'static str> {
    let version = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .trim_end_matches("-release");
    match crate::client_catalog::normalize_client_id(client_id) {
        "ddnet" => ddnet_summary(version),
        "teeworlds" => teeworlds_summary(version),
        _ => None,
    }
}

fn ddnet_summary(version: &str) -> Option<&'static str> {
    Some(match version {
        "20.3" => "为冻结条使用预测冻结时间；单人服务器死亡后保留多视角；服务器新增传送武器练习与 RCon 命令；包含多项客户端渲染、服务器浏览器优化及预测/崩溃修复。",
        "20.2.1" => "新增传送假人到光标的练习绑定 tp_dummy_to_cursor 与“练习”控制分区；服务器/录像浏览器和自定义绑定支持截断文本提示；带时间标记的自动录像保留在 demos/auto/marked，避免被自动清理。",
        "20.1.1" => "无需反延迟预测即可预测静态激光门；新增 map_render 工具；增加 iOS 支持（尚未发布）；包含多项客户端与服务器修复。",
        "20.0" => "服务器支持最多 128 名玩家；客户端提供网页版；编辑器支持多标签页同时打开多张地图；另有大量界面与稳定性改进。",
        "19.9" => "服务器浏览器支持按收藏排序；无缓冲图形后端支持四边形裁剪；Discord 活动显示当前地图；包含多项客户端体验改进。",
        "19.8.2" => "预测更多实体包络；预测全部声音与粒子效果；计分板与 HUD 显示百分之一秒；包含性能与稳定性改进。",
        "19.7.1" => "支持 Android 15/16；提供已签名的 macOS 二进制；包含大量 CI 与基础设施改进。",
        "19.6.1" => "新增可交互计分板；改进控制设置界面；加入 Weblate 协作翻译；包含多项客户端修复。",
        "19.5.1" => "设置页皮肤预览加入可交互 Tee；改进录像编码时的色彩空间转换；录像浏览器恢复带图标的标记列。",
        "19.4" => "新增触控操作编辑器；支持边录制边回放录像；新增 preinputs 以改进反延迟玩家预测。",
        "19.3" => "新增炮塔预测；冻激光视觉更新并为激光统一描边；客户端与服务器支持武器旋转和翻转。",
        "19.2.1" => "改进皮肤重新着色；更新 Discord Rich Presence；支持皮肤动态加载与卸载。",
        "19.1" => "重写玩家名牌；编辑器新增速度方块；重构皮肤加载与刷新并改进 0.7 皮肤支持。",
        "19.0" => "HUD 新增旁观人数；新增自动同步玩家视角选项；新增传送钩线（仅一端出口）。",
        "18.9.1" => "重做玩家名牌；服务器可在 Android 上运行；支持读取大于 2 GiB 的录像文件。",
        "18.8.2" => "新增 Android 支持；新增 cl_hook_coll_size_other 与界面钩碰撞按钮；重做控制台背景并提高对比度。",
        "18.7" => "为平滑镜头加入指数缓动；新增钩碰撞预览；新增名牌预览。",
        "18.6" => "平滑旁观切换；旁观模式支持鼠标点击锁定/释放视角；聊天命令支持自动补全提示。",
        "18.5.1" => "支持连接 Teeworlds 0.7 服务器；HUD 按速度增减着色；新增 ARM64 Windows 支持。",
        "18.4" => "新增队伍人数指示；游戏内玩家列表显示皮肤名称提示；HUD 将 Spectate 改为 Following 玩家名。",
        "18.3.1" => "通关时新增彩纸粒子；新增 team0mode 指示；更新乌克兰语翻译。",
        "18.2" => "投票发起者可以取消投票；网络/收藏标签页分别记录国家与类型筛选；新增“无需登录”筛选。",
        "18.1" => "新增收藏社区标签页并拆分国家/类型筛选；编辑器地图设置输入支持补全与校验；投票和 RCon 命令显示加载提示。",
        "18.0.3" => "以社区服务器筛选替代 DDNet/KoG 标签；新增通关信息提示；聊天框大小与宽度可编辑。",
        "17.4.2" => "图形缩放不再卡顿；新增主播模式避免信息泄露；好友列表与信息页显示离开状态。",
        _ => return None,
    })
}

fn teeworlds_summary(version: &str) -> Option<&'static str> {
    Some(match version {
        "0.7.5" => "更多信息请访问 Teeworlds 官方论坛公告：https://www.teeworlds.com/forum/viewtopic.php?id=14785",
        "0.7.4" => "更多信息请访问 Teeworlds 官方论坛公告：https://www.teeworlds.com/forum/viewtopic.php?id=13349",
        "0.7.3.1" => "修复放置蛋形装饰物时的数组测量错误；修复录像录制器按 SHA-256 哈希下载地图的问题。",
        "0.7.3" => "更多信息请访问 Teeworlds 官方论坛公告：https://www.teeworlds.com/forum/viewtopic.php?id=12807",
        "0.7.2" => "更多信息请访问 Teeworlds 官方论坛公告：https://www.teeworlds.com/forum/viewtopic.php?id=12643",
        "0.7.1" => "更多信息请访问 Teeworlds 官方论坛公告：https://www.teeworlds.com/forum/viewtopic.php?id=12605",
        _ => return None,
    })
}

#[cfg(test)]
#[path = "test/official_notes_zh.rs"]
mod tests;

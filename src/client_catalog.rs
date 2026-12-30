use std::path::Path;

/// 表示 catalog 中按平台分组的可执行文件候选。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PlatformExecutableCandidates {
    /// Windows 可执行文件候选。
    pub windows: &'static [&'static str],
    /// macOS bundle 内可执行文件候选。
    pub macos: &'static [&'static str],
    /// Linux 可执行文件候选。
    pub linux: &'static [&'static str],
}

/// 表示客户端更新来源配置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdateSourceDescriptor {
    /// GitHub Release 更新源。
    GithubRelease {
        /// GitHub owner。
        owner: &'static str,
        /// GitHub repo。
        repo: &'static str,
        /// Windows 资产名模式（按优先顺序匹配）。
        windows_assets: &'static [&'static str],
        /// Windows ARM64 资产名模式（按优先顺序匹配）。
        windows_arm64_assets: &'static [&'static str],
        /// macOS 资产名模式。
        macos_assets: &'static [&'static str],
        /// Linux 资产名模式。
        linux_assets: &'static [&'static str],
        /// 是否支持 `preview` 预览渠道。
        ///
        /// `true` 表示该客户端支持从 GitHub `/releases?per_page=100` 中选择
        /// 符合 QmClient 版本规则的 prerelease；`false` 表示不支持，前端选择
        /// preview 时返回无可用更新。
        supports_preview: bool,
    },
    /// DDNet 官方下载页更新源。
    DdnetOfficial,
    /// 仅提供官网入口的网站型来源。
    Website {
        /// 官方网站 URL。
        url: &'static str,
    },
    /// 不支持自动更新。
    None,
}

/// 表示 DDNet Launcher 内置客户端目录中的一个客户端定义。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ClientCatalogEntry {
    /// 客户端类型标识。
    pub client_id: &'static str,
    /// 展示名称。
    pub display_name: &'static str,
    /// 用于路径和目录名匹配的别名。
    pub aliases: &'static [&'static str],
    /// 各平台可执行文件候选。
    pub executable_candidates: PlatformExecutableCandidates,
    /// 必须存在的客户端结构标记。
    pub required_markers: &'static [&'static str],
    /// PE VS_VERSION_INFO 中 CompanyName 字段的候选值（忽略大小写匹配）。
    ///
    /// 来源：客户端上游 GitHub repo owner / DDNet fork 元数据。**推断值**，
    /// 实际请用 `pelite` / ResourceHacker 检查真实 PE 文件后修正。
    /// 空 `&[]` 表示该客户端 PE 元信息未知，扫描时只能依赖路径匹配。
    pub pe_company_names: &'static [&'static str],
    /// PE VS_VERSION_INFO 中 ProductName 字段的候选值（忽略大小写匹配）。
    pub pe_product_names: &'static [&'static str],
    /// 目录内用于确认客户端身份的特征文件名（命中数达到 `min(2, 标记总数)` 才计为命中）。
    ///
    /// 用于安装目录被重命名或路径不含客户端名时仍能识别客户端。只填写安装包或
    /// 客户端独有的文件名；空 `&[]` 表示该客户端没有目录特征文件。
    pub identity_markers: &'static [&'static str],
    /// 已知 release sha256 列表：(version, sha256_hex) 元组。
    ///
    /// 用于扫描时识别"用户自己装过的"或"内置 known-good"客户端。
    /// 比路径匹配和 PE 元信息更可靠（不可伪造）。初始留空，后续随 release 补充。
    pub known_hashes: &'static [(&'static str, &'static str)],
    /// 更新来源。
    pub update_source: UpdateSourceDescriptor,
    /// 上游主页、Release 页或管理入口。
    pub upstream_url: Option<&'static str>,
}

const DDNET_EXECUTABLES_WINDOWS: &[&str] = &["DDNet.exe", "ddnet.exe"];
const DDNET_EXECUTABLES_MACOS: &[&str] = &["DDNet", "ddnet"];
const DDNET_EXECUTABLES_LINUX: &[&str] = &["DDNet", "ddnet"];

const COMMON_EXECUTABLES: PlatformExecutableCandidates = PlatformExecutableCandidates {
    windows: DDNET_EXECUTABLES_WINDOWS,
    macos: DDNET_EXECUTABLES_MACOS,
    linux: DDNET_EXECUTABLES_LINUX,
};

const TEEWORLDS_EXECUTABLES_WINDOWS: &[&str] = &["teeworlds.exe", "Teeworlds.exe"];
const TEEWORLDS_EXECUTABLES_MACOS: &[&str] = &["teeworlds", "Teeworlds"];
const TEEWORLDS_EXECUTABLES_LINUX: &[&str] = &["teeworlds", "Teeworlds"];

const TEEWORLDS_EXECUTABLES: PlatformExecutableCandidates = PlatformExecutableCandidates {
    windows: TEEWORLDS_EXECUTABLES_WINDOWS,
    macos: TEEWORLDS_EXECUTABLES_MACOS,
    linux: TEEWORLDS_EXECUTABLES_LINUX,
};

const REQUIRED_MARKERS: &[&str] = &["storage.cfg", "data"];

const CATALOG: &[ClientCatalogEntry] = &[
    ClientCatalogEntry {
        client_id: "ddnet",
        display_name: "DDNet",
        aliases: &["ddnet", "ddnet vanilla", "ddnet-vanilla"],
        executable_candidates: COMMON_EXECUTABLES,
        required_markers: REQUIRED_MARKERS,
        // 上游 DDNet 的 VS_VERSION_INFO；部分衍生客户端仍继承这组值，
        // 这些 PE 无法互相区分，match_catalog_by_pe 返回 None，识别走路径 + sha256。
        pe_company_names: &["DDNet Team", "ddnet-team", "ddnet team"],
        pe_product_names: &["DDNet", "DDNet Client"],
        identity_markers: &[],
        known_hashes: &[],
        update_source: UpdateSourceDescriptor::DdnetOfficial,
        upstream_url: Some("https://ddnet.org/downloads/"),
    },
    ClientCatalogEntry {
        client_id: "qmclient",
        display_name: "QmClient",
        aliases: &["qmclient", "qm-client"],
        executable_candidates: COMMON_EXECUTABLES,
        required_markers: REQUIRED_MARKERS,
        // QmClient 已使用独立 VS_VERSION_INFO：
        // CompanyName=QmClient，ProductName=QmClient（预览版 QmClient Nightly）。
        // 旧版本仍通过目录特征文件、路径别名和 sha256 识别，不依赖 LegalCopyright。
        pe_company_names: &["QmClient"],
        pe_product_names: &["QmClient", "QmClient Nightly"],
        // QmClient setup 安装目录独有文件；即使目录被改名也能据此确认身份。
        identity_markers: &[
            "QmClient-Setup.ini",
            "QmClient-Updater.exe",
            "QmClient-Uninstaller.exe",
            "qm-nmt-helper.exe",
            "qm-music-helper.exe",
            "qm-soda-helper.exe",
            "qm-nmt-bootstrap.dll",
            "qm-nmt-hook64.dll",
        ],
        known_hashes: &[],
        update_source: UpdateSourceDescriptor::GithubRelease {
            owner: "wxj881027",
            repo: "QmClient",
            windows_assets: &[
                "QmClient-windows.7z",
                "QmClient-windows.zip",
                "QmClient-Setup.exe",
            ],
            windows_arm64_assets: &["QmClient-Setup-arm64.exe"],
            macos_assets: &["QmClient-macOS.dmg"],
            linux_assets: &["QmClient-ubuntu-24.04.tar.xz", "QmClient-ubuntu.tar.xz"],
            supports_preview: true,
        },
        upstream_url: Some("https://github.com/wxj881027/QmClient/releases"),
    },
    ClientCatalogEntry {
        client_id: "taterclient",
        display_name: "TaterClient",
        aliases: &["taterclient", "tclient", "t-client"],
        executable_candidates: COMMON_EXECUTABLES,
        required_markers: REQUIRED_MARKERS,
        // 实测值（E:\个人资料\Game\DDnet\客户端\TClient\DDNet.exe）：
        // CompanyName="DDNet Team", ProductName="DDNet"。继承 DDNet 上游硬编码。
        // PE 元信息无法区分衍生客户端，仅用于识别"DDNet 家族"。
        pe_company_names: &["DDNet Team"],
        pe_product_names: &["DDNet"],
        identity_markers: &[],
        known_hashes: &[],
        update_source: UpdateSourceDescriptor::GithubRelease {
            owner: "TaterClient",
            repo: "TClient",
            windows_assets: &["TClient-windows.zip"],
            windows_arm64_assets: &[],
            macos_assets: &["TClient-macOS.dmg"],
            linux_assets: &["TClient-ubuntu.tar.xz"],
            supports_preview: false,
        },
        upstream_url: Some("https://github.com/TaterClient/TClient/releases"),
    },
    ClientCatalogEntry {
        client_id: "teeworlds",
        display_name: "Teeworlds",
        aliases: &["teeworlds", "teeworlds vanilla"],
        executable_candidates: TEEWORLDS_EXECUTABLES,
        required_markers: REQUIRED_MARKERS,
        pe_company_names: &[],
        pe_product_names: &[],
        identity_markers: &[],
        known_hashes: &[],
        update_source: UpdateSourceDescriptor::Website {
            url: "https://github.com/teeworlds/teeworlds/releases",
        },
        upstream_url: Some("https://github.com/teeworlds/teeworlds/releases"),
    },
];

/// 返回所有内置客户端（全平台）的可执行文件候选名。
pub(crate) fn executable_candidates() -> Vec<&'static str> {
    let mut names = Vec::new();
    for entry in CATALOG {
        for candidates in [
            entry.executable_candidates.windows,
            entry.executable_candidates.macos,
            entry.executable_candidates.linux,
        ] {
            for candidate in candidates {
                if !names.contains(candidate) {
                    names.push(*candidate);
                }
            }
        }
    }
    names
}

/// 判断文件名是否为内置客户端（任意平台）支持的可执行文件名，大小写敏感。
pub(crate) fn is_known_client_executable_name(name: &str) -> bool {
    CATALOG.iter().any(|entry| {
        [
            entry.executable_candidates.windows,
            entry.executable_candidates.macos,
            entry.executable_candidates.linux,
        ]
        .into_iter()
        .any(|candidates| candidates.contains(&name))
    })
}

/// 返回内置客户端 catalog。
pub fn catalog_entries() -> &'static [ClientCatalogEntry] {
    CATALOG
}

/// 返回第三方兼容客户端 fallback entry。
/// 不在 CATALOG 里（不在 gallery 显示），仅作为 infer_client_identity 兜底用。
pub fn third_party_entry() -> ClientCatalogEntry {
    ClientCatalogEntry {
        client_id: "third_party",
        display_name: "DDNet 兼容客户端",
        aliases: &["third_party"],
        executable_candidates: COMMON_EXECUTABLES,
        required_markers: REQUIRED_MARKERS,
        pe_company_names: &[],
        pe_product_names: &[],
        identity_markers: &[],
        known_hashes: &[],
        update_source: UpdateSourceDescriptor::None,
        upstream_url: None,
    }
}

/// 按客户端 ID 查找 catalog entry。
pub fn catalog_entry_by_id(client_id: &str) -> Option<&'static ClientCatalogEntry> {
    let normalized = normalize_client_id(client_id);
    CATALOG.iter().find(|entry| entry.client_id == normalized)
}

/// 根据路径文本匹配最可能的 catalog entry。
///
/// 选择命中的最长 alias，避免宽泛的 `ddnet` 父目录名把 `QmClient` 等衍生客户端
/// 误识别成官方 DDNet。
pub fn match_catalog_entry(path_text: &str) -> Option<&'static ClientCatalogEntry> {
    let haystack = path_text.to_ascii_lowercase();
    CATALOG
        .iter()
        .filter(|entry| entry.client_id != "third_party")
        .filter_map(|entry| {
            let best_alias = entry
                .aliases
                .iter()
                .map(|alias| alias.to_ascii_lowercase())
                .filter(|alias| path_contains_alias(&haystack, alias))
                .max_by_key(String::len)?;
            Some((best_alias.len(), entry))
        })
        .max_by_key(|(alias_len, _)| *alias_len)
        .map(|(_, entry)| entry)
}

/// 判断路径文本是否包含别名，且别名两侧不是 ASCII 字母数字，避免 `tclient`
/// 误命中 `bestclient` 这类更长的目录名。
fn path_contains_alias(haystack: &str, alias: &str) -> bool {
    if alias.is_empty() {
        return false;
    }
    haystack.match_indices(alias).any(|(start, matched)| {
        let before = haystack[..start].chars().next_back();
        let after = haystack[start + matched.len()..].chars().next();
        !before.is_some_and(|ch| ch.is_ascii_alphanumeric())
            && !after.is_some_and(|ch| ch.is_ascii_alphanumeric())
    })
}

/// 根据安装目录内的特征文件匹配 catalog entry。
///
/// 用于 QmClient 等安装器部署的客户端：路径文本没有客户端名或用户重命名目录后，
/// 仍可通过安装器/辅助工具文件名确认身份。要求至少命中两个特征文件；目录名本身
/// 通过目录特征文件匹配客户端；若目录名明确指向其它客户端则忽略残留特征。
pub fn match_catalog_by_directory_markers(path: &Path) -> Option<&'static ClientCatalogEntry> {
    match_catalog_by_directory_markers_impl(path, true)
}

/// 通过目录特征文件匹配客户端，不参考目录名。
///
/// 用于 Steam 固定安装目录（如 `steamapps/common/ddnet`）：目录名由 Steam 决定，
/// 不能阻止识别被替换进去的第三方客户端。
pub fn match_catalog_by_directory_markers_ignoring_dir_name(
    path: &Path,
) -> Option<&'static ClientCatalogEntry> {
    match_catalog_by_directory_markers_impl(path, false)
}

fn match_catalog_by_directory_markers_impl(
    path: &Path,
    honor_dir_name: bool,
) -> Option<&'static ClientCatalogEntry> {
    let explicit_dir_id = honor_dir_name
        .then(|| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(match_catalog_entry)
                .map(|entry| entry.client_id)
        })
        .flatten();
    let mut best: Option<(usize, &'static ClientCatalogEntry)> = None;
    let mut tied = false;
    for entry in CATALOG
        .iter()
        .filter(|entry| entry.client_id != "third_party" && !entry.identity_markers.is_empty())
    {
        if explicit_dir_id.is_some_and(|client_id| client_id != entry.client_id) {
            continue;
        }
        let hits = entry
            .identity_markers
            .iter()
            .filter(|name| path.join(name).is_file())
            .count();
        let required = entry.identity_markers.len().min(2);
        if hits < required {
            continue;
        }
        match best {
            None => {
                best = Some((hits, entry));
                tied = false;
            }
            Some((best_hits, _)) if hits > best_hits => {
                best = Some((hits, entry));
                tied = false;
            }
            Some((best_hits, _)) if hits == best_hits => tied = true,
            Some(_) => {}
        }
    }
    if tied {
        None
    } else {
        best.map(|(_, entry)| entry)
    }
}

/// PE 元信息匹配强度。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeMatchStrength {
    /// CompanyName + ProductName 都匹配（最高置信度）。
    Strong,
    /// 只匹配 CompanyName 或 ProductName 之一。
    Weak,
}

/// 根据 PE VS_VERSION_INFO 字段匹配 catalog entry。
///
/// **关键设计**：当 ≥ 2 个 catalog entry 都匹配同一组 PE 值时（即 PE 元信息无法
/// 区分这些客户端，典型场景：DDNet / TaterClient 及部分衍生客户端都使用
/// "DDNet Team"/"DDNet"），返回 `None`，让识别走到路径匹配 + sha256 指纹。
/// 这是为了避免把多客户端共享的 PE 误识别为某个具体客户端。
///
/// 唯一匹配单个 entry 时返回该 entry：CompanyName + ProductName 都匹配为
/// `Strong`，仅单字段匹配为 `Weak`。`None` 表示 PE 元信息不可用或无法区分，
/// 应 fallback 到路径匹配。
pub fn match_catalog_by_pe(
    company_name: Option<&str>,
    product_name: Option<&str>,
) -> Option<(&'static ClientCatalogEntry, PeMatchStrength)> {
    let company_lower = company_name.map(|s| s.to_ascii_lowercase());
    let product_lower = product_name.map(|s| s.to_ascii_lowercase());

    let mut matches: Vec<(&'static ClientCatalogEntry, bool, bool)> = Vec::new();
    for entry in CATALOG.iter().filter(|e| e.client_id != "third_party") {
        // 跳过没有 PE 元信息规则的客户端（避免空候选误匹配）
        if entry.pe_company_names.is_empty() && entry.pe_product_names.is_empty() {
            continue;
        }
        let company_match = company_lower.as_ref().is_some_and(|c| {
            entry
                .pe_company_names
                .iter()
                .any(|n| n.to_ascii_lowercase() == *c)
        });
        let product_match = product_lower.as_ref().is_some_and(|p| {
            entry
                .pe_product_names
                .iter()
                .any(|n| n.to_ascii_lowercase() == *p)
        });
        if company_match || product_match {
            matches.push((entry, company_match, product_match));
        }
    }

    // 关键：≥2 个 entry 匹配意味着 PE 元信息无法区分这些客户端
    // （如 DDNet 与多个衍生客户端共享 "DDNet Team"/"DDNet"），返回 None。
    if matches.len() == 1 {
        let (entry, company_match, product_match) = matches[0];
        let strength = if company_match && product_match {
            PeMatchStrength::Strong
        } else {
            PeMatchStrength::Weak
        };
        Some((entry, strength))
    } else {
        None
    }
}

/// 根据 exe 的 sha256 匹配 catalog entry（known_hashes 内置指纹库）。
///
/// 返回 (entry, version)。`None` 表示 catalog 里没有这个 hash（应查 registry
/// 的用户下载指纹库）。
pub fn match_catalog_by_hash(
    sha256_hex: &str,
) -> Option<(&'static ClientCatalogEntry, &'static str)> {
    let lower = sha256_hex.to_ascii_lowercase();
    for entry in CATALOG.iter().filter(|e| e.client_id != "third_party") {
        if let Some((version, _hash)) = entry
            .known_hashes
            .iter()
            .find(|(_, hash)| hash.to_ascii_lowercase() == lower)
        {
            return Some((entry, *version));
        }
    }
    None
}

/// 将历史客户端 ID 归一化为 MVP 使用的 ID。
///
/// 维护的客户端仅包括官方 DDNet、QmClient 和 TaterClient；旧版本曾单独登记的
/// BestClient / Cactus 现统一归入通用 `third_party`。
pub fn normalize_client_id(client_id: &str) -> &str {
    match client_id {
        "ddnet_vanilla" => "ddnet",
        "bestclient" | "cactusclient" => "third_party",
        _ => client_id,
    }
}

/// 返回 Steam DDNet 管理入口 URL。
pub fn ddnet_steam_url() -> &'static str {
    "https://store.steampowered.com/app/412220/DDNet/"
}

#[cfg(test)]
#[path = "test/client_catalog.rs"]
mod tests;

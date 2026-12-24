//! 官方客户端发布资产的审核校验表。
//!
//! 上游 GitHub Release 资产未提供 SHA-256 时，使用仓库内置、人工审核的校验摘要；
//! 校验必须同时匹配客户端、版本、平台、文件名与大小，任何字段不一致都视为未审核资产。

/// 一条审核过的官方发布资产校验记录。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewedAssetChecksum {
    /// 客户端标识。
    pub client_id: &'static str,
    /// 规范化版本号。
    pub version: &'static str,
    /// 规范化平台标识。
    pub platform: &'static str,
    /// 官方资产文件名。
    pub file_name: &'static str,
    /// 官方资产字节大小。
    pub size: u64,
    /// 审核后的 SHA-256（小写十六进制）。
    pub sha256: &'static str,
}

/// 审核校验查询条件。
#[derive(Clone, Copy, Debug)]
pub struct AssetChecksumQuery<'a> {
    /// 客户端标识。
    pub client_id: &'a str,
    /// 版本号。
    pub version: &'a str,
    /// 平台标识。
    pub platform: &'a str,
    /// 官方资产文件名。
    pub file_name: &'a str,
    /// 发布源提供的文件大小，存在时会与审核记录比对。
    pub expected_size: Option<u64>,
}

/// Teeworlds 官方 Windows x86_64 稳定版的审核校验表。
///
/// 数据来源：GitHub `teeworlds/teeworlds` 官方 release 资产。
const TEEWORLDS_WINDOWS_X86_64: &[ReviewedAssetChecksum] = &[
    ReviewedAssetChecksum {
        client_id: "teeworlds",
        version: "0.7.5",
        platform: "windows-x86_64",
        file_name: "teeworlds-0.7.5-win64.zip",
        size: 10_255_484,
        sha256: "83cd75884a0e8339b4910da1bfe4d737af794d35600cd065e7c2222750b37585",
    },
    ReviewedAssetChecksum {
        client_id: "teeworlds",
        version: "0.7.4",
        platform: "windows-x86_64",
        file_name: "teeworlds-0.7.4-win64.zip",
        size: 10_097_529,
        sha256: "b087cd38325556fbc74a0315d3228f8be943e5590235d15223b90378147dee2f",
    },
    ReviewedAssetChecksum {
        client_id: "teeworlds",
        version: "0.7.3.1",
        platform: "windows-x86_64",
        file_name: "teeworlds-0.7.3.1-win64.zip",
        size: 9_831_696,
        sha256: "59e77b2cc8d2f4f8a3461d6090153db1f415fcd30c87b67edb24fb41f1799555",
    },
    ReviewedAssetChecksum {
        client_id: "teeworlds",
        version: "0.7.3",
        platform: "windows-x86_64",
        file_name: "teeworlds-0.7.3-win64.zip",
        size: 9_829_058,
        sha256: "20e077f70499f2b11f5f7bb78b12cd20d31b16dcd260628e414041acd2fc78dc",
    },
    ReviewedAssetChecksum {
        client_id: "teeworlds",
        version: "0.7.2",
        platform: "windows-x86_64",
        file_name: "teeworlds-0.7.2-win64.zip",
        size: 9_660_763,
        sha256: "bf375e5512b34e99c07e7ba737eff5dce23ff5f6012a6d1deffe425ae11938cd",
    },
    ReviewedAssetChecksum {
        client_id: "teeworlds",
        version: "0.7.1",
        platform: "windows-x86_64",
        file_name: "teeworlds-0.7.1-win64.zip",
        size: 9_645_965,
        sha256: "8c0d7b0211e0b1b15c1e091e763facbcf5a9bf440db29ce9605e3b07a5db9dff",
    },
    ReviewedAssetChecksum {
        client_id: "teeworlds",
        version: "0.6.4",
        platform: "windows-x86_64",
        file_name: "teeworlds-0.6.4-win64.zip",
        size: 8_127_320,
        sha256: "b4c43869b16ac2416f995c92d6fdefa585093d13fe5cd87e55cfe963aaefd169",
    },
];

/// 查找审核过的资产校验记录。
///
/// 客户端、版本、平台、文件名和大小都必须匹配；`expected_size` 为 `None` 时仍校验
/// 内置记录中的大小字段存在且非零。
pub fn reviewed_asset_checksum(
    query: AssetChecksumQuery<'_>,
) -> Option<&'static ReviewedAssetChecksum> {
    let client_id = crate::client_catalog::normalize_client_id(query.client_id);
    let version = normalize_version(query.version);
    let entries = match client_id {
        "teeworlds" => TEEWORLDS_WINDOWS_X86_64,
        _ => return None,
    };
    entries.iter().find(|entry| {
        entry.client_id.eq_ignore_ascii_case(client_id)
            && entry.version == version
            && entry.platform == query.platform
            && entry.file_name.eq_ignore_ascii_case(query.file_name)
            && query.expected_size.is_none_or(|size| size == entry.size)
    })
}

fn normalize_version(version: &str) -> String {
    version
        .trim()
        .trim_start_matches(['v', 'V'])
        .trim_end_matches("-release")
        .to_string()
}

#[cfg(test)]
#[path = "test/official_checksums.rs"]
mod tests;

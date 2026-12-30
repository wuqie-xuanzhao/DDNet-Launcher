//! 启动器更新包的 Authenticode 签名校验。

use crate::error::ManagerError;
use std::path::Path;

/// 校验更新资产的 Authenticode 签名。
///
/// Windows 使用系统 `WinVerifyTrust` 校验嵌入式签名链与哈希；非 Windows 暂不做
/// 平台签名校验，返回 `Ok(())` 供后续平台适配。
#[cfg(windows)]
pub fn verify_update_asset_signature(path: &Path) -> Result<(), ManagerError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Security::WinTrust::{
        WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO,
        WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE,
        WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    };

    if !path.is_file() {
        return Err(ManagerError::Internal(format!(
            "update asset does not exist for signature verification: {}",
            path.display()
        )));
    }
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut file_info = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(wide.as_ptr()),
        hFile: Default::default(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE,
        ..Default::default()
    };
    data.Anonymous.pFile = &mut file_info;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `wide` 以 NUL 结尾并在调用期间存活；`file_info` 与 `data` 按 Win32
    // WINTRUST 结构布局初始化，`pFile` 指向栈上仍存活的 `file_info`；调用返回后
    // 再用同一 `data` 发送 CLOSE 释放状态数据。
    let status = unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        )
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: 同上，CLOSE 操作只释放 VERIFY 创建的状态句柄，不访问已失效指针。
    let _ = unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        )
    };
    if status != 0 {
        return Err(ManagerError::Internal(format!(
            "update asset Authenticode signature verification failed (0x{:08x}): {}",
            status as u32,
            path.display()
        )));
    }
    Ok(())
}

/// 校验更新资产的平台签名；当前非 Windows 平台不做平台签名校验。
#[cfg(not(windows))]
pub fn verify_update_asset_signature(path: &Path) -> Result<(), ManagerError> {
    if !path.is_file() {
        return Err(ManagerError::Internal(format!(
            "update asset does not exist for signature verification: {}",
            path.display()
        )));
    }
    Ok(())
}

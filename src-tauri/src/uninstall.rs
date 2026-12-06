use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UninstallTarget {
    Nsis(PathBuf),
    Msi(String),
    WindowsSettings,
    Unsupported,
}

/// Validates a Windows Installer ProductCode GUID in exact `{8-4-4-4-12}` format.
pub fn is_valid_msi_guid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 38 || bytes[0] != b'{' || bytes[37] != b'}' {
        return false;
    }
    for (idx, &b) in bytes.iter().enumerate() {
        if idx == 0 || idx == 37 {
            continue;
        }
        if matches!(idx, 9 | 14 | 19 | 24) {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

/// Extracts the first valid `{GUID}` ProductCode from a string such as
/// `MsiExec.exe /X{...}`, `MsiExec.exe /I{...}`, or a bare `{GUID}` subkey name.
pub fn parse_msi_product_code(raw: &str) -> Option<String> {
    let start = raw.find('{')?;
    let rest = &raw[start..];
    if rest.len() < 38 {
        return None;
    }
    let candidate = &rest[..38];
    if is_valid_msi_guid(candidate) {
        Some(candidate.to_string())
    } else {
        None
    }
}

const EXPECTED_APP_NAME: &str = "Packing Cam";
const EXPECTED_PUBLISHER: &str = "Korraphol Dararattanasilp";

pub fn is_matching_uninstall_entry(display_name: Option<&str>, publisher: Option<&str>) -> bool {
    let Some(name) = display_name else {
        return false;
    };
    let Some(pub_name) = publisher else {
        return false;
    };
    name.trim() == EXPECTED_APP_NAME && pub_name.trim() == EXPECTED_PUBLISHER
}

#[cfg(target_os = "windows")]
fn is_contained_uninstaller(exe_dir: &std::path::Path, candidate: &std::path::Path) -> Option<PathBuf> {
    let meta = std::fs::symlink_metadata(candidate).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let canon_dir = std::fs::canonicalize(exe_dir).ok()?;
    let canon_cand = std::fs::canonicalize(candidate).ok()?;
    if canon_cand.starts_with(&canon_dir) {
        Some(canon_cand)
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
fn find_nsis_uninstaller() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let candidate = dir.join("uninstall.exe");
    is_contained_uninstaller(dir, &candidate)
}

#[cfg(target_os = "windows")]
mod win_reg {
    use super::parse_msi_product_code;
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_EXPAND_SZ, REG_SZ,
        REG_VALUE_TYPE,
    };

    struct RegKeyGuard(HKEY);
    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn read_reg_string(key: HKEY, value_name: &str) -> Option<String> {
        let wide_name = to_wide(value_name);
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut buf_bytes: u32 = 0;

        let err = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(&mut reg_type),
                None,
                Some(&mut buf_bytes),
            )
        };
        if err != ERROR_SUCCESS || buf_bytes == 0 || buf_bytes > 16 * 1024 {
            return None;
        }
        if reg_type != REG_SZ && reg_type != REG_EXPAND_SZ {
            return None;
        }

        let mut buf: Vec<u16> = vec![0; (buf_bytes as usize).div_ceil(2)];
        let mut actual_bytes = (buf.len() * 2) as u32;
        let err = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(&mut reg_type),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut actual_bytes),
            )
        };
        if err != ERROR_SUCCESS {
            return None;
        }

        let char_len = (actual_bytes as usize) / 2;
        let slice = &buf[..char_len.min(buf.len())];
        let trimmed_len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let s = OsString::from_wide(&slice[..trimmed_len])
            .to_string_lossy()
            .into_owned();
        Some(s)
    }

    pub fn find_msi_product_code() -> Option<String> {
        const SUBKEY: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
        let wide_subkey = to_wide(SUBKEY);

        for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            for view_flag in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
                let mut hkey = HKEY::default();
                let err = unsafe {
                    RegOpenKeyExW(
                        root,
                        PCWSTR(wide_subkey.as_ptr()),
                        0,
                        KEY_READ | view_flag,
                        &mut hkey,
                    )
                };
                if err != ERROR_SUCCESS {
                    continue;
                }
                let _guard = RegKeyGuard(hkey);

                let mut index: u32 = 0;
                loop {
                    let mut name_buf = [0u16; 256];
                    let mut name_len = name_buf.len() as u32;
                    let enum_err = unsafe {
                        RegEnumKeyExW(
                            hkey,
                            index,
                            windows::core::PWSTR(name_buf.as_mut_ptr()),
                            &mut name_len,
                            None,
                            windows::core::PWSTR::null(),
                            None,
                            None,
                        )
                    };
                    if enum_err != ERROR_SUCCESS {
                        break;
                    }
                    index += 1;

                    let sub_name = OsString::from_wide(&name_buf[..name_len as usize])
                        .to_string_lossy()
                        .into_owned();
                    let wide_child = to_wide(&sub_name);
                    let mut child_key = HKEY::default();
                    let open_child = unsafe {
                        RegOpenKeyExW(
                            hkey,
                            PCWSTR(wide_child.as_ptr()),
                            0,
                            KEY_READ | view_flag,
                            &mut child_key,
                        )
                    };
                    if open_child != ERROR_SUCCESS {
                        continue;
                    }
                    let _child_guard = RegKeyGuard(child_key);

                    let display_name = read_reg_string(child_key, "DisplayName");
                    let publisher = read_reg_string(child_key, "Publisher");
                    if !super::is_matching_uninstall_entry(
                        display_name.as_deref(),
                        publisher.as_deref(),
                    ) {
                        continue;
                    }

                    if let Some(guid) = parse_msi_product_code(&sub_name) {
                        return Some(guid);
                    }
                    if let Some(uninst) = read_reg_string(child_key, "UninstallString") {
                        if let Some(guid) = parse_msi_product_code(&uninst) {
                            return Some(guid);
                        }
                    }
                }
            }
        }
        None
    }
}

pub fn detect_uninstall_target() -> UninstallTarget {
    #[cfg(target_os = "windows")]
    {
        if let Some(nsis_path) = find_nsis_uninstaller() {
            return UninstallTarget::Nsis(nsis_path);
        }
        if let Some(guid) = win_reg::find_msi_product_code() {
            return UninstallTarget::Msi(guid);
        }
        UninstallTarget::WindowsSettings
    }

    #[cfg(not(target_os = "windows"))]
    {
        UninstallTarget::Unsupported
    }
}

pub fn uninstall_method_name() -> &'static str {
    match detect_uninstall_target() {
        UninstallTarget::Nsis(_) => "nsis",
        UninstallTarget::Msi(_) => "msi",
        UninstallTarget::WindowsSettings => "windows-settings",
        UninstallTarget::Unsupported => "unsupported",
    }
}

#[cfg(target_os = "windows")]
pub(crate) mod win_shell {
    use std::fs::{self, OpenOptions};
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_CANCELLED,
        ERROR_ELEVATION_REQUIRED, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, WaitForSingleObject, INFINITE,
    };
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    pub enum ShellExecError {
        Cancelled,
        NeedsElevation,
        Other(String),
    }

    pub struct OwnedProcessHandle(HANDLE);

    // SAFETY: Win32 process handles are kernel handles safe to transfer to a waiter thread.
    unsafe impl Send for OwnedProcessHandle {}

    impl Drop for OwnedProcessHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() && !self.0 .0.is_null() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    impl OwnedProcessHandle {
        pub fn wait_with_timeout(&self, timeout_ms: u32) -> Result<Option<u32>, String> {
            let status = unsafe { WaitForSingleObject(self.0, timeout_ms) };
            if status == WAIT_OBJECT_0 {
                let mut exit_code: u32 = 0;
                unsafe {
                    GetExitCodeProcess(self.0, &mut exit_code).map_err(|e| {
                        format!("ไม่สามารถอ่านสถานะการทำงานของตัวติดตั้ง: {e}")
                    })?;
                }
                Ok(Some(exit_code))
            } else if status == WAIT_TIMEOUT {
                Ok(None)
            } else {
                Err(format!(
                    "WaitForSingleObject ล้มเหลวระหว่างรอตัวติดตั้ง (status=0x{:08x})",
                    status.0
                ))
            }
        }

        pub fn wait_forever(self) {
            unsafe {
                let _ = WaitForSingleObject(self.0, INFINITE);
            }
            drop(self);
        }
    }

    struct StaComGuard {
        should_uninit: bool,
    }

    impl StaComGuard {
        fn init() -> Self {
            let hr = unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
            };
            Self {
                should_uninit: hr.is_ok(),
            }
        }
    }

    impl Drop for StaComGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn is_dir_writable(dir: &Path) -> bool {
        let probe = dir.join(format!(".pcam-uninst-probe-{}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&probe) {
            Ok(file) => {
                drop(file);
                let _ = fs::remove_file(&probe);
                true
            }
            Err(_) => false,
        }
    }

    pub fn msiexec_executable() -> String {
        if let Some(root) = std::env::var_os("SystemRoot").or_else(|| std::env::var_os("WINDIR")) {
            let candidate = PathBuf::from(root).join("System32").join("msiexec.exe");
            if candidate.is_file() {
                return candidate.to_string_lossy().into_owned();
            }
        }
        "msiexec.exe".to_string()
    }

    pub fn shell_execute_capturing(
        verb: &str,
        file: &str,
        params: Option<&str>,
    ) -> Result<Option<OwnedProcessHandle>, ShellExecError> {
        let _com = StaComGuard::init();
        let temp_dir = std::env::temp_dir();
        let temp_str = temp_dir.to_string_lossy();
        let clean_temp = temp_str.strip_prefix("\\\\?\\").unwrap_or(&temp_str);

        let verb_w = to_wide(verb);
        let file_w = to_wide(file);
        let params_w = params.map(to_wide);
        let dir_w = to_wide(clean_temp);

        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb_w.as_ptr()),
            lpFile: PCWSTR(file_w.as_ptr()),
            lpParameters: params_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            lpDirectory: PCWSTR(dir_w.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };

        let res = unsafe { ShellExecuteExW(&mut info) };
        if res.is_ok() {
            if !info.hProcess.is_invalid() && !info.hProcess.0.is_null() {
                return Ok(Some(OwnedProcessHandle(info.hProcess)));
            }
            return Ok(None);
        }

        let err = unsafe { GetLastError() };
        if err == ERROR_CANCELLED {
            Err(ShellExecError::Cancelled)
        } else if err == ERROR_ACCESS_DENIED || err == ERROR_ELEVATION_REQUIRED {
            Err(ShellExecError::NeedsElevation)
        } else {
            Err(ShellExecError::Other(format!(
                "ShellExecuteExW ล้มเหลว (Win32 error {})",
                err.0
            )))
        }
    }

    pub fn launch_with_elevation_capturing(
        prefer_runas: bool,
        file: &str,
        params: Option<&str>,
        context_label: &str,
        cancel_message: &str,
    ) -> Result<Option<OwnedProcessHandle>, String> {
        let first_verb = if prefer_runas { "runas" } else { "open" };
        match shell_execute_capturing(first_verb, file, params) {
            Ok(proc_handle) => Ok(proc_handle),
            Err(ShellExecError::Cancelled) => Err(cancel_message.to_string()),
            Err(ShellExecError::NeedsElevation) if !prefer_runas => {
                match shell_execute_capturing("runas", file, params) {
                    Ok(proc_handle) => Ok(proc_handle),
                    Err(ShellExecError::Cancelled) => Err(cancel_message.to_string()),
                    Err(ShellExecError::NeedsElevation) => Err(format!(
                        "{context_label}ไม่สำเร็จ: ต้องการสิทธิ์ผู้ดูแลระบบ (Administrator)"
                    )),
                    Err(ShellExecError::Other(msg)) => Err(format!("{context_label}ไม่สำเร็จ: {msg}")),
                }
            }
            Err(ShellExecError::NeedsElevation) => Err(format!(
                "{context_label}ไม่สำเร็จ: ต้องการสิทธิ์ผู้ดูแลระบบ (Administrator)"
            )),
            Err(ShellExecError::Other(msg)) => Err(format!("{context_label}ไม่สำเร็จ: {msg}")),
        }
    }

    pub fn launch_with_elevation_fallback(
        prefer_runas: bool,
        file: &str,
        params: Option<&str>,
        context_label: &str,
        cancel_message: &str,
    ) -> Result<(), String> {
        let _proc_handle = launch_with_elevation_capturing(
            prefer_runas,
            file,
            params,
            context_label,
            cancel_message,
        )?;
        Ok(())
    }
}

/// Removes updater token, stale temporary token files, and cached update installers
/// from `data_dir` during MSI uninstall, matching NSIS `NSIS_HOOK_POSTUNINSTALL` while
/// preserving SQLite DB, recorded videos, and record signing keys.
pub fn cleanup_updater_artifacts_in(data_dir: &std::path::Path) {
    let token_path = data_dir.join("update-token.bin");
    if let Ok(meta) = std::fs::symlink_metadata(&token_path) {
        if !meta.file_type().is_symlink() && meta.is_file() {
            let _ = std::fs::remove_file(&token_path);
        }
    }

    if let Ok(entries) = std::fs::read_dir(data_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with(".update-token.") && name.ends_with(".tmp") {
                if let Ok(meta) = std::fs::symlink_metadata(&path) {
                    if !meta.file_type().is_symlink() && meta.is_file() {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
        }
    }

    let updates_path = data_dir.join("updates");
    if let Ok(meta) = std::fs::symlink_metadata(&updates_path) {
        if !meta.file_type().is_symlink() && meta.is_dir() {
            let _ = std::fs::remove_dir_all(&updates_path);
        }
    }
}

/// Spawns the platform uninstaller. Returns `Ok(true)` if the caller should exit
/// the app so the uninstaller can replace/remove files, or `Ok(false)` if only
/// Windows Settings was opened.
pub fn spawn_uninstaller(target: &UninstallTarget) -> Result<bool, String> {
    match target {
        UninstallTarget::Nsis(path) => {
            #[cfg(target_os = "windows")]
            {
                let exe = std::env::current_exe()
                    .map_err(|_| "ไม่สามารถระบุตำแหน่งโปรแกรมได้".to_string())?;
                let exe_dir = exe
                    .parent()
                    .ok_or_else(|| "ไม่สามารถระบุโฟลเดอร์โปรแกรมได้".to_string())?;
                let verified = is_contained_uninstaller(exe_dir, path)
                    .ok_or_else(|| "ไฟล์ถอนการติดตั้งไม่ถูกต้อง".to_string())?;
                let display = verified.to_string_lossy();
                let clean_str = display.strip_prefix("\\\\?\\").unwrap_or(&display);
                let prefer_runas = !win_shell::is_dir_writable(exe_dir);
                win_shell::launch_with_elevation_fallback(
                    prefer_runas,
                    clean_str,
                    None,
                    "เปิดโปรแกรมถอนการติดตั้ง",
                    "ยกเลิกการถอนการติดตั้ง (ไม่ได้ยืนยันสิทธิ์ผู้ดูแลระบบ UAC)",
                )?;
                Ok(true)
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = path;
                Err("การถอนการติดตั้งรองรับบน Windows เท่านั้น".to_string())
            }
        }
        UninstallTarget::Msi(guid) => {
            if !is_valid_msi_guid(guid) {
                return Err("รหัส MSI ProductCode ไม่ถูกต้อง".to_string());
            }
            #[cfg(target_os = "windows")]
            {
                let msiexec = win_shell::msiexec_executable();
                let params = format!("/x {guid} /norestart");
                win_shell::launch_with_elevation_fallback(
                    false,
                    &msiexec,
                    Some(&params),
                    "เปิด Windows Installer (msiexec)",
                    "ยกเลิกการถอนการติดตั้ง (ไม่ได้ยืนยันสิทธิ์ผู้ดูแลระบบ UAC)",
                )?;
                cleanup_updater_artifacts_in(&crate::config::app_data_dir());
                Ok(true)
            }
            #[cfg(not(target_os = "windows"))]
            {
                Err("การถอนการติดตั้งรองรับบน Windows เท่านั้น".to_string())
            }
        }
        UninstallTarget::WindowsSettings => {
            #[cfg(target_os = "windows")]
            {
                win_shell::launch_with_elevation_fallback(
                    false,
                    "ms-settings:appsfeatures",
                    None,
                    "เปิดหน้าต่าง Windows Apps & Features",
                    "ยกเลิกการถอนการติดตั้ง (ไม่ได้ยืนยันสิทธิ์ผู้ดูแลระบบ UAC)",
                )?;
                Ok(false)
            }
            #[cfg(not(target_os = "windows"))]
            {
                Err("การถอนการติดตั้งรองรับบน Windows เท่านั้น".to_string())
            }
        }
        UninstallTarget::Unsupported => {
            Err("การถอนการติดตั้งอัตโนมัติรองรับบน Windows 10/11 เท่านั้น".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        cleanup_updater_artifacts_in, is_matching_uninstall_entry, is_valid_msi_guid,
        parse_msi_product_code,
    };

    #[test]
    fn uninstall_entry_requires_exact_name_and_publisher() {
        assert!(is_matching_uninstall_entry(
            Some("Packing Cam"),
            Some("Korraphol Dararattanasilp")
        ));
        assert!(!is_matching_uninstall_entry(Some("Packing Cam"), None));
        assert!(!is_matching_uninstall_entry(Some("Packing Cam"), Some("")));
        assert!(!is_matching_uninstall_entry(
            Some("Packing Cam"),
            Some("Other Publisher")
        ));
        assert!(!is_matching_uninstall_entry(
            Some("Other App"),
            Some("Korraphol Dararattanasilp")
        ));
    }

    #[test]
    fn valid_msi_guids_are_accepted() {
        assert!(is_valid_msi_guid("{12345678-1234-ABCD-EF01-1234567890AB}"));
        assert!(is_valid_msi_guid("{abcdef01-2345-6789-abcd-ef0123456789}"));
    }

    #[test]
    fn invalid_msi_guids_are_rejected() {
        assert!(!is_valid_msi_guid(""));
        assert!(!is_valid_msi_guid("12345678-1234-1234-1234-123456789012"));
        assert!(!is_valid_msi_guid("{12345678-1234-1234-1234-12345678901}"));
        assert!(!is_valid_msi_guid("{12345678-1234-1234-1234-1234567890123}"));
        assert!(!is_valid_msi_guid("{1234567G-1234-1234-1234-123456789012}"));
        assert!(!is_valid_msi_guid("{12345678_1234-1234-1234-123456789012}"));
        assert!(!is_valid_msi_guid("{12345678-1234-1234-1234-123456789012} && calc"));
    }

    #[test]
    fn parse_msi_product_code_extracts_guid_from_uninstall_strings() {
        assert_eq!(
            parse_msi_product_code("MsiExec.exe /X{A1B2C3D4-E5F6-1234-5678-90ABCDEF1234}"),
            Some("{A1B2C3D4-E5F6-1234-5678-90ABCDEF1234}".to_string())
        );
        assert_eq!(
            parse_msi_product_code("MsiExec.exe /I{a1b2c3d4-e5f6-1234-5678-90abcdef1234}"),
            Some("{a1b2c3d4-e5f6-1234-5678-90abcdef1234}".to_string())
        );
        assert_eq!(
            parse_msi_product_code("{A1B2C3D4-E5F6-1234-5678-90ABCDEF1234}"),
            Some("{A1B2C3D4-E5F6-1234-5678-90ABCDEF1234}".to_string())
        );
        assert_eq!(parse_msi_product_code("C:\\Program Files\\Packing Cam\\uninstall.exe"), None);
        assert_eq!(parse_msi_product_code("MsiExec.exe /X{invalid-guid}"), None);
    }

    #[test]
    fn cleanup_updater_artifacts_removes_tokens_and_updates_while_preserving_data() {
        let dir = std::env::temp_dir().join(format!(
            "packing-cam-uninst-cleanup-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("updates")).unwrap();
        std::fs::create_dir_all(dir.join("videos")).unwrap();

        std::fs::write(dir.join("update-token.bin"), b"secret-token").unwrap();
        std::fs::write(dir.join(".update-token.abc123.tmp"), b"stale-tmp").unwrap();
        std::fs::write(dir.join("updates").join("setup.msi"), b"msi").unwrap();
        std::fs::write(dir.join("updates").join(".pcam-update-1.tmp"), b"tmp").unwrap();

        std::fs::write(dir.join("packing-cam.db"), b"sqlite").unwrap();
        std::fs::write(dir.join("record-key.bin"), b"key").unwrap();
        std::fs::write(dir.join("record-keyring.bin"), b"keyring").unwrap();
        std::fs::write(dir.join("videos").join("clip.mp4"), b"mp4").unwrap();

        #[cfg(unix)]
        {
            let outside = dir.join("keep-target.txt");
            std::fs::write(&outside, b"keep").unwrap();
            std::os::unix::fs::symlink(&outside, dir.join("update-token.bin.bak")).unwrap();
        }

        cleanup_updater_artifacts_in(&dir);

        assert!(!dir.join("update-token.bin").exists());
        assert!(!dir.join(".update-token.abc123.tmp").exists());
        assert!(!dir.join("updates").exists());
        assert!(dir.join("packing-cam.db").exists());
        assert!(dir.join("record-key.bin").exists());
        assert!(dir.join("record-keyring.bin").exists());
        assert!(dir.join("videos").join("clip.mp4").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

const CREDENTIAL_TARGET: &str = "PackingCam/cctv";
#[cfg(target_os = "windows")]
const MAX_PASSWORD_BYTES: usize = 1024;

#[cfg(target_os = "windows")]
mod platform {
    use super::{CREDENTIAL_TARGET, MAX_PASSWORD_BYTES};
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_FLAGS,
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    struct CredPtrGuard(*mut CREDENTIALW);
    impl Drop for CredPtrGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CredFree(self.0 as *const c_void);
                }
            }
        }
    }

    pub fn save_cctv_password(username: &str, password: &str) -> Result<(), String> {
        if password.is_empty() {
            return delete_cctv_password();
        }
        let pw_bytes = password.as_bytes();
        if pw_bytes.len() > MAX_PASSWORD_BYTES {
            return Err(format!(
                "รหัสผ่านกล้อง CCTV ยาวเกิน {MAX_PASSWORD_BYTES} bytes"
            ));
        }

        let mut target_wide = to_wide(CREDENTIAL_TARGET);
        let effective_user = if username.trim().is_empty() {
            "cctv"
        } else {
            username.trim()
        };
        let mut user_wide = to_wide(effective_user);
        let mut blob = pw_bytes.to_vec();

        let cred = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target_wide.as_mut_ptr()),
            Comment: PWSTR::null(),
            LastWritten: Default::default(),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: PWSTR::null(),
            UserName: PWSTR(user_wide.as_mut_ptr()),
        };

        unsafe {
            CredWriteW(&cred, 0)
                .map_err(|e| format!("บันทึกรหัสผ่านกล้อง CCTV ลง Credential Manager ไม่สำเร็จ: {e}"))
        }
    }

    pub fn load_cctv_password() -> Option<String> {
        let target_wide = to_wide(CREDENTIAL_TARGET);
        let mut cred_ptr: *mut CREDENTIALW = std::ptr::null_mut();
        unsafe {
            CredReadW(
                PCWSTR(target_wide.as_ptr()),
                CRED_TYPE_GENERIC,
                0,
                &mut cred_ptr,
            )
            .ok()?;
            let _guard = CredPtrGuard(cred_ptr);
            if cred_ptr.is_null() {
                return None;
            }
            let cred = &*cred_ptr;
            if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 {
                return None;
            }
            let slice =
                std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize);
            String::from_utf8(slice.to_vec()).ok().filter(|s| !s.is_empty())
        }
    }

    pub fn delete_cctv_password() -> Result<(), String> {
        let target_wide = to_wide(CREDENTIAL_TARGET);
        unsafe {
            match CredDeleteW(PCWSTR(target_wide.as_ptr()), CRED_TYPE_GENERIC, 0) {
                Ok(()) => Ok(()),
                Err(e) => {
                    if GetLastError() == ERROR_NOT_FOUND {
                        Ok(())
                    } else {
                        Err(format!(
                            "ลบรหัสผ่านกล้อง CCTV จาก Credential Manager ไม่สำเร็จ: {e}"
                        ))
                    }
                }
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use std::sync::{Mutex, OnceLock};

    static MEM_PASSWORD: OnceLock<Mutex<Option<String>>> = OnceLock::new();

    fn store() -> &'static Mutex<Option<String>> {
        MEM_PASSWORD.get_or_init(|| Mutex::new(None))
    }

    pub fn save_cctv_password(_username: &str, password: &str) -> Result<(), String> {
        let mut guard = store()
            .lock()
            .map_err(|_| "credential store lock poisoned".to_string())?;
        if password.is_empty() {
            *guard = None;
        } else {
            *guard = Some(password.to_string());
        }
        Ok(())
    }

    pub fn load_cctv_password() -> Option<String> {
        store().lock().ok().and_then(|g| g.clone())
    }

    pub fn delete_cctv_password() -> Result<(), String> {
        let mut guard = store()
            .lock()
            .map_err(|_| "credential store lock poisoned".to_string())?;
        *guard = None;
        Ok(())
    }
}

pub fn save_cctv_password(username: &str, password: &str) -> Result<(), String> {
    let _ = CREDENTIAL_TARGET;
    platform::save_cctv_password(username, password)
}

pub fn load_cctv_password() -> Option<String> {
    platform::load_cctv_password()
}

pub fn delete_cctv_password() -> Result<(), String> {
    platform::delete_cctv_password()
}

pub fn has_cctv_password() -> bool {
    load_cctv_password().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_store_save_load_overwrite_and_delete() {
        let _ = delete_cctv_password();
        assert!(!has_cctv_password());
        assert_eq!(load_cctv_password(), None);

        save_cctv_password("admin", "secret-1").unwrap();
        assert!(has_cctv_password());
        assert_eq!(load_cctv_password(), Some("secret-1".to_string()));

        save_cctv_password("admin", "secret-2").unwrap();
        assert_eq!(load_cctv_password(), Some("secret-2".to_string()));

        delete_cctv_password().unwrap();
        assert!(!has_cctv_password());
        assert_eq!(load_cctv_password(), None);
    }
}

use chrono::{DateTime, Local};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::path::{Component, Path, PathBuf, Prefix};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub video_dir: PathBuf,
    pub retention_days: u32,
    pub db_file: PathBuf,
}

impl AppConfig {
    pub fn load() -> Self {
        let (config_dir, data_dir) = resolve_app_dirs();
        let config_path = config_dir.join("config.json");
        let defaults = Self {
            video_dir: data_dir.join("videos"),
            retention_days: 30,
            db_file: data_dir.join("packing-cam.db"),
        };

        if let Ok(raw) = fs::read_to_string(&config_path) {
            if let Ok(mut parsed) = serde_json::from_str::<AppConfig>(&raw) {
                if parsed.video_dir.as_os_str().is_empty()
                    || validate_video_dir(&parsed.video_dir).is_err()
                {
                    parsed.video_dir = defaults.video_dir.clone();
                }
                if parsed.db_file.as_os_str().is_empty() {
                    parsed.db_file = defaults.db_file.clone();
                }
                return parsed;
            }
        }

        let mut initial = defaults;
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(exe_dir) = exe_path.parent() {
                if let Some(installer_dir) = read_installer_video_dir(&exe_dir.join("video-dir.txt"))
                {
                    if validate_video_dir(&installer_dir).is_ok() {
                        initial.video_dir = installer_dir;
                        let _ = initial.save();
                    }
                }
            }
        }

        initial
    }

    pub fn save(&self) -> Result<(), String> {
        let (config_dir, _) = resolve_app_dirs();
        fs::create_dir_all(&config_dir)
            .map_err(|e| format!("สร้างโฟลเดอร์ config ไม่สำเร็จ: {e}"))?;
        let config_path = config_dir.join("config.json");
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("แปลง config ไม่สำเร็จ: {e}"))?;
        fs::write(config_path, json).map_err(|e| format!("บันทึก config ไม่สำเร็จ: {e}"))
    }
}

pub fn validate_video_dir(raw: &Path) -> Result<PathBuf, String> {
    let raw_str = raw.to_string_lossy();
    let trimmed = raw_str.trim();
    if trimmed.is_empty() {
        return Err("ต้องระบุโฟลเดอร์เก็บวิดีโอ".to_string());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("เส้นทางโฟลเดอร์มีอักขระควบคุมที่ไม่อนุญาต".to_string());
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return Err("ไม่อนุญาตให้ใช้โฟลเดอร์เครือข่าย (UNC path)".to_string());
    }

    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err("ต้องระบุเป็นเส้นทางแบบเต็ม (เช่น D:\\PackingCam\\videos)".to_string());
    }
    if path.parent().is_none() {
        return Err("ไม่อนุญาตให้ใช้โฟลเดอร์รากของไดรฟ์โดยตรง".to_string());
    }

    for comp in path.components() {
        match comp {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::UNC(_, _)
                | Prefix::VerbatimUNC(_, _)
                | Prefix::DeviceNS(_)
                | Prefix::Verbatim(_) => {
                    return Err("ไม่อนุญาตให้ใช้โฟลเดอร์เครือข่ายหรือ device namespace".to_string());
                }
                _ => {}
            },
            Component::ParentDir => {
                return Err("ไม่อนุญาตให้มี '..' ในเส้นทางโฟลเดอร์".to_string());
            }
            _ => {}
        }
    }

    if is_blocked_system_dir(trimmed) {
        return Err("ไม่อนุญาตให้เก็บวิดีโอในโฟลเดอร์ระบบ".to_string());
    }

    Ok(path.to_path_buf())
}

fn is_blocked_system_dir(trimmed: &str) -> bool {
    let normalized = trimmed.replace('\\', "/");
    let without_drive = if normalized.as_bytes().get(1) == Some(&b':') {
        &normalized[2..]
    } else {
        normalized.as_str()
    };
    let lower = without_drive.trim_end_matches('/').to_ascii_lowercase();

    const BLOCKED_PREFIXES: &[&str] = &[
        "/windows",
        "/program files",
        "/program files (x86)",
        "/programdata",
        "/recovery",
        "/system volume information",
        "/$recycle.bin",
        "/system",
        "/bin",
        "/sbin",
        "/usr",
        "/etc",
        "/library",
        "/applications",
    ];

    for prefix in BLOCKED_PREFIXES {
        if lower == *prefix || lower.starts_with(&format!("{prefix}/")) {
            return true;
        }
    }

    if lower == "/var" || lower == "/private/var" || lower == "/private/etc" || lower.starts_with("/private/etc/") {
        return true;
    }

    let full_lower = normalized.trim_end_matches('/').to_ascii_lowercase();
    for env_key in ["WINDIR", "SYSTEMROOT", "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMDATA"] {
        if let Some(val) = std::env::var_os(env_key) {
            let env_norm = val
                .to_string_lossy()
                .replace('\\', "/")
                .trim_end_matches('/')
                .to_ascii_lowercase();
            if !env_norm.is_empty()
                && (full_lower == env_norm || full_lower.starts_with(&format!("{env_norm}/")))
            {
                return true;
            }
        }
    }

    false
}

pub fn ensure_dir_writable(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("ไม่สามารถสร้าง/เข้าถึงโฟลเดอร์ปลายทาง: {e}"))?;
    let probe = dir.join(format!(".packing-cam-write-{}.tmp", uuid::Uuid::new_v4().simple()));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(|e| format!("ไม่มีสิทธิ์เขียนไฟล์ในโฟลเดอร์ปลายทาง: {e}"))?;
    let _ = fs::remove_file(probe);
    Ok(())
}

pub fn read_installer_video_dir(path: &Path) -> Option<PathBuf> {
    let bytes = fs::read(path).ok()?;
    let decoded = if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(&bytes[3..]).into_owned()
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };

    let trimmed = decoded.trim().trim_end_matches(['\r', '\n', '\0']).trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

fn resolve_app_dirs() -> (PathBuf, PathBuf) {
    if let Some(proj) = ProjectDirs::from("com", "PackingCam", "PackingCam") {
        return (
            proj.config_dir().to_path_buf(),
            proj.data_local_dir().to_path_buf(),
        );
    }
    let fallback = PathBuf::from(".");
    (fallback.clone(), fallback)
}

pub fn safe_order(order: &str) -> String {
    let mut out = String::with_capacity(order.len().min(48));
    let mut prev_dash = false;
    for ch in order.chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' || ch == '-' {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches(|c| c == '-' || c == '.');
    let truncated: String = trimmed.chars().take(48).collect();
    if truncated.is_empty() {
        "order".to_string()
    } else {
        truncated
    }
}

pub fn build_video_rel_path(order: &str, now: DateTime<Local>) -> String {
    let dir = now.format("%Y/%m/%d");
    let stamp = now.format("%Y%m%d-%H%M%S");
    let millis = now.timestamp_subsec_millis();
    let suffix = &uuid::Uuid::new_v4().simple().to_string()[..8];
    format!("{dir}/{}-{stamp}-{millis:03}-{suffix}.mp4", safe_order(order))
}

#[cfg(target_os = "windows")]
pub fn disk_free_bytes(path: &Path) -> Option<u64> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let target = if path.exists() {
        path.to_path_buf()
    } else {
        path.parent()?.to_path_buf()
    };
    let wide: Vec<u16> = OsStr::new(&target)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut free_bytes: u64 = 0;
    let res = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_bytes),
            None,
            None,
        )
    };
    if res.is_ok() {
        Some(free_bytes)
    } else {
        None
    }
}

#[cfg(not(target_os = "windows"))]
pub fn disk_free_bytes(_path: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn safe_order_sanitizes_and_limits_length() {
        assert_eq!(safe_order("ORD/123 456"), "ORD-123-456");
        assert_eq!(safe_order("...---"), "order");
        let long = "A".repeat(80);
        assert_eq!(safe_order(&long).len(), 48);
    }

    #[test]
    fn build_video_rel_path_formats_date_dirs_and_random_suffix() {
        let dt = Local.with_ymd_and_hms(2026, 11, 27, 15, 4, 5).unwrap();
        let rel1 = build_video_rel_path("ORD-999", dt);
        let rel2 = build_video_rel_path("ORD-999", dt);
        assert!(rel1.starts_with("2026/11/27/ORD-999-20261127-150405-000-"));
        assert!(rel1.ends_with(".mp4"));
        assert_ne!(rel1, rel2);
    }

    #[test]
    fn validate_video_dir_rejects_unsafe_paths() {
        assert!(validate_video_dir(Path::new("")).is_err());
        assert!(validate_video_dir(Path::new("relative/videos")).is_err());
        assert!(validate_video_dir(Path::new("\\\\fileserver\\share\\videos")).is_err());
        assert!(validate_video_dir(Path::new("//fileserver/share/videos")).is_err());

        #[cfg(target_os = "windows")]
        {
            assert!(validate_video_dir(Path::new("C:\\")).is_err());
            assert!(validate_video_dir(Path::new("C:\\Windows\\System32")).is_err());
            assert!(validate_video_dir(Path::new("C:\\Program Files\\PackingCam")).is_err());
            assert!(validate_video_dir(Path::new("D:\\PackingCam\\videos")).is_ok());
        }

        #[cfg(not(target_os = "windows"))]
        {
            assert!(validate_video_dir(Path::new("/")).is_err());
            assert!(validate_video_dir(Path::new("/etc/packing-cam")).is_err());
            assert!(validate_video_dir(Path::new("/System/Library")).is_err());
            assert!(validate_video_dir(Path::new("/tmp/packing-cam-videos")).is_ok());
        }
    }

    #[test]
    fn read_installer_video_dir_supports_utf16le_bom_and_utf8() {
        let dir = std::env::temp_dir().join(format!("packing-cam-cfg-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);

        let utf16_file = dir.join("video-dir-utf16.txt");
        let text = "D:\\PackingCam\\วิดีโอแพ็ก\r\n";
        let mut bytes = vec![0xFFu8, 0xFEu8];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        fs::write(&utf16_file, bytes).unwrap();
        assert_eq!(
            read_installer_video_dir(&utf16_file),
            Some(PathBuf::from("D:\\PackingCam\\วิดีโอแพ็ก"))
        );

        let utf8_file = dir.join("video-dir-utf8.txt");
        fs::write(&utf8_file, "D:\\Videos\n").unwrap();
        assert_eq!(
            read_installer_video_dir(&utf8_file),
            Some(PathBuf::from("D:\\Videos"))
        );

        let _ = fs::remove_dir_all(&dir);
    }
}

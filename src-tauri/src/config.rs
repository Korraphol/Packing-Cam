use chrono::{DateTime, Local};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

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
                if parsed.video_dir.as_os_str().is_empty() {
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
                    initial.video_dir = installer_dir;
                    let _ = initial.save();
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
    format!("{dir}/{}-{stamp}-{millis:03}.mp4", safe_order(order))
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
    fn build_video_rel_path_formats_date_dirs_and_filename() {
        let dt = Local.with_ymd_and_hms(2026, 11, 27, 15, 4, 5).unwrap();
        let rel = build_video_rel_path("ORD-999", dt);
        assert_eq!(rel, "2026/11/27/ORD-999-20261127-150405-000.mp4");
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

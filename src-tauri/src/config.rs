use chrono::{DateTime, Local};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::IpAddr;
use std::path::{Component, Path, PathBuf, Prefix};

pub const MAX_RETENTION_DAYS: u32 = 3650;
const MAX_CONFIG_BYTES: u64 = 256 * 1024;
const MAX_INSTALLER_DIR_BYTES: u64 = 4096;

pub fn default_allowed_work_hosts() -> Vec<String> {
    vec!["cloudapp.eflowsys.com".to_string()]
}

pub fn default_camera_source() -> String {
    "usb".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub video_dir: PathBuf,
    pub retention_days: u32,
    pub db_file: PathBuf,
    #[serde(default)]
    pub work_url: String,
    #[serde(default = "default_allowed_work_hosts")]
    pub allowed_work_hosts: Vec<String>,
    #[serde(default = "default_camera_source")]
    pub camera_source: String,
    #[serde(default)]
    pub cctv_url: String,
    #[serde(default)]
    pub cctv_username: String,
}

impl AppConfig {
    pub fn load() -> Self {
        let (config_dir, data_dir) = resolve_app_dirs();
        let config_path = config_dir.join("config.json");
        let defaults = Self {
            video_dir: data_dir.join("videos"),
            retention_days: 30,
            db_file: data_dir.join("packing-cam.db"),
            work_url: String::new(),
            allowed_work_hosts: default_allowed_work_hosts(),
            camera_source: default_camera_source(),
            cctv_url: String::new(),
            cctv_username: String::new(),
        };

        let can_read_config = fs::symlink_metadata(&config_path)
            .map(|m| !m.file_type().is_symlink() && m.is_file() && m.len() <= MAX_CONFIG_BYTES)
            .unwrap_or(false);

        if can_read_config {
            if let Ok(raw) = fs::read_to_string(&config_path) {
                if let Ok(mut parsed) = serde_json::from_str::<AppConfig>(&raw) {
                    parsed.retention_days = parsed.retention_days.min(MAX_RETENTION_DAYS);
                    if parsed.video_dir.as_os_str().is_empty()
                        || validate_video_dir(&parsed.video_dir).is_err()
                    {
                        parsed.video_dir = defaults.video_dir.clone();
                    }
                    if parsed.db_file.as_os_str().is_empty()
                        || validate_db_file(&parsed.db_file).is_err()
                    {
                        parsed.db_file = defaults.db_file.clone();
                    }
                    parsed.allowed_work_hosts = sanitize_allowed_hosts(&parsed.allowed_work_hosts);
                    if !parsed.work_url.trim().is_empty() {
                        if let Ok(valid_url) =
                            validate_work_url(&parsed.work_url, &parsed.allowed_work_hosts)
                        {
                            parsed.work_url = valid_url.to_string();
                        } else {
                            parsed.work_url = String::new();
                        }
                    } else {
                        parsed.work_url = String::new();
                    }
                    parsed.camera_source =
                        match parsed.camera_source.trim().to_ascii_lowercase().as_str() {
                            "cctv" => "cctv".to_string(),
                            _ => "usb".to_string(),
                        };
                    parsed.cctv_username = sanitize_cctv_username(&parsed.cctv_username);
                    let mut migrated_creds = false;
                    if !parsed.cctv_url.trim().is_empty() {
                        if let Ok(valid_cctv) = validate_cctv_url(&parsed.cctv_url) {
                            let (clean_url, legacy_user, legacy_pass) =
                                strip_cctv_url_credentials(&valid_cctv);
                            if !legacy_user.is_empty() && parsed.cctv_username.is_empty() {
                                parsed.cctv_username = sanitize_cctv_username(&legacy_user);
                                migrated_creds = true;
                            }
                            if let Some(pw) = legacy_pass {
                                if !pw.is_empty() {
                                    let _ = crate::credentials::save_cctv_password(
                                        &parsed.cctv_username,
                                        &pw,
                                    );
                                    migrated_creds = true;
                                }
                            }
                            if clean_url != parsed.cctv_url {
                                parsed.cctv_url = clean_url;
                                migrated_creds = true;
                            }
                        } else {
                            parsed.cctv_url = String::new();
                        }
                    } else {
                        parsed.cctv_url = String::new();
                    }
                    if migrated_creds {
                        let _ = parsed.save();
                    }
                    return parsed;
                }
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
        let tmp_path = config_dir.join(format!(
            ".config.json.{}.tmp",
            uuid::Uuid::new_v4().simple()
        ));

        let write_result = (|| -> std::io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
            drop(file);
            rename_with_retry(&tmp_path, &config_path)?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("บันทึก config ไม่สำเร็จ: {err}"));
        }
        Ok(())
    }
}

pub fn rename_with_retry(src: &Path, dst: &Path) -> std::io::Result<()> {
    let mut last_err = None;
    for attempt in 0..5 {
        match fs::rename(src, dst) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let retryable = matches!(
                    err.kind(),
                    std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::WouldBlock
                );
                last_err = Some(err);
                if !retryable || attempt == 4 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

pub fn sanitize_cctv_username(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(128)
        .collect()
}

fn is_valid_allowed_host(host: &str) -> bool {
    const PUBLIC_TWO_LABEL_SUFFIXES: &[&str] = &[
        "co.th", "or.th", "ac.th", "go.th", "in.th", "co.uk", "org.uk", "com.au", "co.jp",
        "com.cn", "com.sg", "co.id",
    ];
    if host.is_empty()
        || host.len() > 253
        || host.chars().any(|c| c.is_control() || c.is_whitespace())
        || host.contains('*')
        || host.contains('/')
        || host.contains(':')
    {
        return false;
    }
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return false;
    }
    let ip_candidate = host.trim_start_matches('[').trim_end_matches(']');
    if ip_candidate.parse::<IpAddr>().is_ok() {
        return false;
    }
    if !host.contains('.') || PUBLIC_TWO_LABEL_SUFFIXES.contains(&host) {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for label in &labels {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return false;
        }
    }
    let tld = labels.last().copied().unwrap_or("");
    tld.len() >= 2 && !tld.chars().all(|c| c.is_ascii_digit())
}

fn sanitize_allowed_hosts(hosts: &[String]) -> Vec<String> {
    let cleaned: Vec<String> = hosts
        .iter()
        .map(|h| {
            h.trim()
                .trim_start_matches('.')
                .trim_end_matches('.')
                .to_ascii_lowercase()
        })
        .filter(|h| is_valid_allowed_host(h))
        .collect();
    if cleaned.is_empty() {
        default_allowed_work_hosts()
    } else {
        cleaned
    }
}

pub fn validate_work_url(raw: &str, allowed_hosts: &[String]) -> Result<url::Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || raw.chars().any(|c| c.is_control()) {
        return Err("รูปแบบ URL ของเว็บงานไม่ถูกต้อง".to_string());
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| "รูปแบบ URL ของเว็บงานไม่ถูกต้อง".to_string())?;
    if parsed.scheme() != "https" {
        return Err("เว็บงานต้องเป็น https:// เท่านั้น".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("ไม่อนุญาตให้ใส่ username/password ใน URL".to_string());
    }
    let Some(host_raw) = parsed.host_str() else {
        return Err("URL ไม่มีชื่อโฮสต์".to_string());
    };
    let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
    {
        return Err("ไม่อนุญาตให้ใช้ localhost หรือโดเมนภายในในเว็บงาน".to_string());
    }
    let ip_candidate = host.trim_start_matches('[').trim_end_matches(']');
    if ip_candidate.parse::<IpAddr>().is_ok() {
        return Err("ไม่อนุญาตให้ใช้ IP address เป็น URL เว็บงาน".to_string());
    }

    let allowed = sanitize_allowed_hosts(allowed_hosts);
    let is_allowed = allowed
        .iter()
        .any(|pattern| host == *pattern || host.ends_with(&format!(".{pattern}")));
    if !is_allowed {
        return Err(format!(
            "โดเมน '{host}' ไม่อยู่ในรายการเว็บงานที่อนุญาต ({})",
            allowed.join(", ")
        ));
    }

    Ok(parsed)
}

fn is_blocked_ipv4(v4: std::net::Ipv4Addr) -> bool {
    v4.is_loopback() || v4.is_unspecified() || v4.is_link_local()
}

pub fn validate_cctv_url(raw: &str) -> Result<url::Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || raw.chars().any(|c| c.is_control()) || trimmed.len() > 512 {
        return Err("URL กล้อง CCTV ไม่ถูกต้อง หรือยาวเกิน 512 ตัวอักษร".to_string());
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| "รูปแบบ URL กล้อง CCTV ไม่ถูกต้อง".to_string())?;
    if !matches!(parsed.scheme(), "rtsp" | "rtsps" | "http" | "https") {
        return Err("URL กล้อง CCTV รองรับเฉพาะ rtsp://, rtsps://, http:// หรือ https:// เท่านั้น".to_string());
    }
    let Some(host_raw) = parsed.host_str() else {
        return Err("URL กล้อง CCTV ไม่มีชื่อโฮสต์หรือ IP".to_string());
    };
    let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host == "localhost" || host.ends_with(".localhost") {
        return Err("ไม่อนุญาตให้ใช้ localhost เป็น URL กล้อง CCTV".to_string());
    }
    let ip_candidate = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = ip_candidate.parse::<IpAddr>() {
        let is_blocked_ip = match ip {
            IpAddr::V4(v4) => is_blocked_ipv4(v4),
            IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
                    || v6
                        .to_ipv4_mapped()
                        .or_else(|| v6.to_ipv4())
                        .map(is_blocked_ipv4)
                        .unwrap_or(false)
            }
        };
        if is_blocked_ip {
            return Err("ไม่อนุญาตให้ใช้ loopback หรือ link-local IP เป็น URL กล้อง CCTV".to_string());
        }
    }
    Ok(parsed)
}

pub fn strip_cctv_url_credentials(parsed: &url::Url) -> (String, String, Option<String>) {
    let user = parsed.username().to_string();
    let pass = parsed.password().map(|p| p.to_string());
    let mut clean = parsed.clone();
    if !user.is_empty() || pass.is_some() {
        let _ = clean.set_username("");
        let _ = clean.set_password(None);
    }
    (clean.to_string(), user, pass)
}

pub fn build_cctv_connect_url(
    base_url: &str,
    username: &str,
    password: Option<&str>,
) -> Result<url::Url, String> {
    let mut parsed = validate_cctv_url(base_url)?;
    let clean_user = sanitize_cctv_username(username);
    if !clean_user.is_empty() {
        parsed
            .set_username(&clean_user)
            .map_err(|_| "ไม่สามารถกำหนดชื่อผู้ใช้ใน URL กล้อง CCTV ได้".to_string())?;
    }
    if let Some(pw) = password {
        if !pw.is_empty() {
            parsed
                .set_password(Some(pw))
                .map_err(|_| "ไม่สามารถกำหนดรหัสผ่านใน URL กล้อง CCTV ได้".to_string())?;
        }
    }
    Ok(parsed)
}

pub fn redact_url_credentials(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut cursor = 0;

    while let Some(rel_sep) = raw[cursor..].find("://") {
        let auth_start = cursor + rel_sep + 3;
        out.push_str(&raw[cursor..auth_start]);

        let rest = &raw[auth_start..];
        let auth_rel_end = rest
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '/' | '?' | '#' | '\'' | '"' | '<' | '>')
            })
            .unwrap_or(rest.len());
        let authority = &rest[..auth_rel_end];

        if let Some(at_rel) = authority.rfind('@') {
            out.push_str("***:***");
            out.push_str(&authority[at_rel..]);
        } else {
            out.push_str(authority);
        }

        cursor = auth_start + auth_rel_end;
    }

    out.push_str(&raw[cursor..]);
    out
}

fn validate_path_structure(raw: &Path, empty_msg: &str) -> Result<(String, PathBuf), String> {
    let raw_str = raw.to_string_lossy();
    let trimmed = raw_str.trim();
    if trimmed.is_empty() {
        return Err(empty_msg.to_string());
    }
    if raw_str.chars().any(|c| c.is_control()) {
        return Err("เส้นทางไฟล์มีอักขระควบคุมที่ไม่อนุญาต".to_string());
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return Err("ไม่อนุญาตให้ใช้โฟลเดอร์เครือข่าย (UNC path)".to_string());
    }

    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err("ต้องระบุเป็นเส้นทางแบบเต็ม (absolute path)".to_string());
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
                return Err("ไม่อนุญาตให้มี '..' ในเส้นทาง".to_string());
            }
            _ => {}
        }
    }

    Ok((trimmed.to_string(), path.to_path_buf()))
}

pub fn validate_video_dir(raw: &Path) -> Result<PathBuf, String> {
    let (trimmed, path) = validate_path_structure(raw, "ต้องระบุโฟลเดอร์เก็บวิดีโอ")?;
    if is_blocked_system_dir(&trimmed) {
        return Err("ไม่อนุญาตให้เก็บวิดีโอในโฟลเดอร์ระบบ".to_string());
    }
    Ok(path)
}

pub fn validate_db_file(raw: &Path) -> Result<PathBuf, String> {
    let (trimmed, path) = validate_path_structure(raw, "ต้องระบุที่เก็บฐานข้อมูล")?;
    let is_db_ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("db"))
        .unwrap_or(false);
    if !is_db_ext {
        return Err("ไฟล์ฐานข้อมูลต้องมีนามสกุล .db".to_string());
    }
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if meta.file_type().is_symlink() {
            return Err("ไม่อนุญาตให้ใช้ symlink เป็นไฟล์ฐานข้อมูล".to_string());
        }
    }
    if is_blocked_system_dir(&trimmed) {
        return Err("ไม่อนุญาตให้เก็บฐานข้อมูลในโฟลเดอร์ระบบ".to_string());
    }
    Ok(path)
}

pub fn resolve_safe_video_path(base_dir: &Path, clean_rel: &Path) -> Result<PathBuf, String> {
    validate_video_dir(base_dir)?;
    let canon_base = fs::canonicalize(base_dir)
        .map_err(|_| "ไม่พบโฟลเดอร์เก็บวิดีโอ".to_string())?;
    let candidate = canon_base.join(clean_rel);
    let sym_meta = fs::symlink_metadata(&candidate)
        .map_err(|_| "ไม่พบไฟล์วิดีโอในเครื่อง".to_string())?;
    if sym_meta.file_type().is_symlink() || !sym_meta.is_file() {
        return Err("ไฟล์วิดีโอไม่ถูกต้องหรือเป็น symlink".to_string());
    }
    let canon_file = fs::canonicalize(&candidate)
        .map_err(|_| "ไม่พบไฟล์วิดีโอในเครื่อง".to_string())?;
    if !canon_file.starts_with(&canon_base) {
        return Err("เส้นทางไฟล์อยู่นอกโฟลเดอร์วิดีโอที่อนุญาต".to_string());
    }
    Ok(canon_file)
}

fn strip_verbatim_prefix(raw: &str) -> &str {
    raw.strip_prefix("\\\\?\\").unwrap_or(raw)
}

fn normalize_for_system_check(raw: &str) -> (String, String) {
    let stripped = strip_verbatim_prefix(raw);
    let replaced = stripped.replace('\\', "/");
    let (drive_prefix, rest) = if replaced.as_bytes().get(1) == Some(&b':') {
        (replaced[..2].to_ascii_lowercase(), &replaced[2..])
    } else {
        (String::new(), replaced.as_str())
    };

    let cleaned_segments: Vec<String> = rest
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|seg| seg.trim_end_matches(['.', ' ']).to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let rel_lower = if cleaned_segments.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", cleaned_segments.join("/"))
    };
    let full_lower = if drive_prefix.is_empty() {
        rel_lower.clone()
    } else {
        format!("{drive_prefix}{rel_lower}")
    };
    (rel_lower, full_lower)
}

fn resolve_via_existing_ancestor(path: &Path) -> Option<String> {
    let mut remainder: Vec<String> = Vec::new();
    let mut cursor = path;
    loop {
        if cursor.exists() {
            let canon = fs::canonicalize(cursor).ok()?;
            let mut joined = canon;
            for seg in remainder.iter().rev() {
                joined.push(seg);
            }
            return Some(strip_verbatim_prefix(&joined.to_string_lossy()).to_string());
        }
        let name = cursor.file_name()?.to_string_lossy().into_owned();
        remainder.push(name);
        cursor = cursor.parent()?;
    }
}

fn is_blocked_normalized(rel_lower: &str, full_lower: &str) -> bool {
    const BLOCKED_PREFIXES: &[&str] = &[
        "/windows",
        "/program files",
        "/program files (x86)",
        "/programdata",
        "/progra~1",
        "/progra~2",
        "/progra~3",
        "/docume~1",
        "/documents and settings",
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
        if rel_lower == *prefix || rel_lower.starts_with(&format!("{prefix}/")) {
            return true;
        }
    }

    if rel_lower == "/var"
        || rel_lower == "/private/var"
        || rel_lower == "/private/etc"
        || rel_lower.starts_with("/private/etc/")
    {
        return true;
    }

    for env_key in [
        "WINDIR",
        "SYSTEMROOT",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMDATA",
    ] {
        if let Some(val) = std::env::var_os(env_key) {
            let val_str = val.to_string_lossy();
            let (_, env_full) = normalize_for_system_check(&val_str);
            if !env_full.is_empty()
                && env_full != "/"
                && (full_lower == env_full || full_lower.starts_with(&format!("{env_full}/")))
            {
                return true;
            }
            if let Ok(canon_env) = fs::canonicalize(Path::new(&*val_str)) {
                let (_, canon_env_full) =
                    normalize_for_system_check(&canon_env.to_string_lossy());
                if !canon_env_full.is_empty()
                    && canon_env_full != "/"
                    && (full_lower == canon_env_full
                        || full_lower.starts_with(&format!("{canon_env_full}/")))
                {
                    return true;
                }
            }
        }
    }

    false
}

fn is_blocked_system_dir(trimmed: &str) -> bool {
    let (rel_lower, full_lower) = normalize_for_system_check(trimmed);
    if is_blocked_normalized(&rel_lower, &full_lower) {
        return true;
    }
    if let Some(canon_str) = resolve_via_existing_ancestor(Path::new(trimmed)) {
        let (canon_rel, canon_full) = normalize_for_system_check(&canon_str);
        if is_blocked_normalized(&canon_rel, &canon_full) {
            return true;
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
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_INSTALLER_DIR_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let decoded = if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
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
    fn validate_video_dir_rejects_unsafe_and_obfuscated_system_paths() {
        assert!(validate_video_dir(Path::new("")).is_err());
        assert!(validate_video_dir(Path::new("relative/videos")).is_err());
        assert!(validate_video_dir(Path::new("\\\\fileserver\\share\\videos")).is_err());
        assert!(validate_video_dir(Path::new("//fileserver/share/videos")).is_err());

        #[cfg(target_os = "windows")]
        {
            assert!(validate_video_dir(Path::new("C:\\")).is_err());
            assert!(validate_video_dir(Path::new("C:\\Windows\\System32")).is_err());
            assert!(validate_video_dir(Path::new("C:\\Windows.\\Temp")).is_err());
            assert!(validate_video_dir(Path::new("C:\\PROGRA~1\\PackingCam")).is_err());
            assert!(validate_video_dir(Path::new("C:\\Program Files\\PackingCam")).is_err());
            assert!(validate_video_dir(Path::new("D:\\PackingCam\\videos")).is_ok());
        }

        #[cfg(not(target_os = "windows"))]
        {
            assert!(validate_video_dir(Path::new("/")).is_err());
            assert!(validate_video_dir(Path::new("/etc/packing-cam")).is_err());
            assert!(validate_video_dir(Path::new("/etc./packing-cam")).is_err());
            assert!(validate_video_dir(Path::new("/System/Library")).is_err());
            assert!(validate_video_dir(Path::new("/tmp/packing-cam-videos")).is_ok());
        }
    }

    #[test]
    fn validate_db_file_requires_db_extension_and_safe_path() {
        assert!(validate_db_file(Path::new("")).is_err());
        assert!(validate_db_file(Path::new("relative.db")).is_err());
        assert!(validate_db_file(Path::new("\\\\server\\share\\x.db")).is_err());
        #[cfg(not(target_os = "windows"))]
        {
            assert!(validate_db_file(Path::new("/tmp/packing-cam.txt")).is_err());
            assert!(validate_db_file(Path::new("/etc/packing-cam.db")).is_err());
            assert!(validate_db_file(Path::new("/tmp/packing-cam.db")).is_ok());
        }
        #[cfg(target_os = "windows")]
        {
            assert!(validate_db_file(Path::new("D:\\PackingCam\\data.txt")).is_err());
            assert!(validate_db_file(Path::new("C:\\Windows\\packing-cam.db")).is_err());
            assert!(validate_db_file(Path::new("D:\\PackingCam\\packing-cam.db")).is_ok());
        }
    }

    #[test]
    fn validate_work_url_enforces_https_allowlist_and_blocks_userinfo_and_ips() {
        let allowed = default_allowed_work_hosts();
        assert!(validate_work_url("https://cloudapp.eflowsys.com/cm_login/index", &allowed).is_ok());
        assert!(validate_work_url("https://sub.cloudapp.eflowsys.com/wms", &allowed).is_ok());
        assert!(validate_work_url("http://cloudapp.eflowsys.com", &allowed).is_err());
        assert!(validate_work_url("https://evil.example/phish", &allowed).is_err());
        assert!(validate_work_url("https://cloudapp.eflowsys.com@evil.example/", &allowed).is_err());
        assert!(validate_work_url("https://127.0.0.1:8443/", &allowed).is_err());
        assert!(validate_work_url("https://192.168.1.10/", &allowed).is_err());
        assert!(validate_work_url("https://localhost/app", &allowed).is_err());
    }

    #[test]
    fn validate_cctv_url_and_redact_credentials() {
        assert!(validate_cctv_url("rtsp://admin:pass123@192.168.1.100:554/Streaming/Channels/101").is_ok());
        assert!(validate_cctv_url("rtsps://cam.warehouse.local/live").is_ok());
        assert!(validate_cctv_url("http://10.0.0.50:8080/video").is_ok());
        assert!(validate_cctv_url("https://cam.example.com/mjpeg").is_ok());
        assert!(validate_cctv_url("rtsp://[::ffff:192.168.1.100]:554/stream").is_ok());

        assert!(validate_cctv_url("").is_err());
        assert!(validate_cctv_url("file:///C:/video.mp4").is_err());
        assert!(validate_cctv_url("concat:a|b").is_err());
        assert!(validate_cctv_url("rtsp://localhost:554/stream").is_err());
        assert!(validate_cctv_url("rtsp://127.0.0.1:554/stream").is_err());
        assert!(validate_cctv_url("http://169.254.1.10/stream").is_err());
        assert!(validate_cctv_url("rtsp://[::1]:554/stream").is_err());
        assert!(validate_cctv_url("rtsp://[::ffff:127.0.0.1]:554/stream").is_err());
        assert!(validate_cctv_url("http://[::ffff:169.254.169.254]/latest").is_err());
        assert!(validate_cctv_url("rtsp://[::ffff:0.0.0.0]:554/stream").is_err());
        assert!(validate_cctv_url("rtsp://[::127.0.0.1]:554/stream").is_err());

        let redacted = redact_url_credentials("rtsp://admin:supersecret@192.168.1.100:554/live");
        assert!(!redacted.contains("supersecret"));
        assert!(!redacted.contains("admin"));
        assert!(redacted.contains("192.168.1.100:554/live"));

        let stderr_log = "[rtsp @ 000001a2] rtsp://admin:supersecret@192.168.1.100:554/stream1: 401 Unauthorized";
        let redacted_stderr = redact_url_credentials(stderr_log);
        assert!(!redacted_stderr.contains("supersecret"));
        assert!(!redacted_stderr.contains("admin:"));
        assert!(redacted_stderr.contains("rtsp://***:***@192.168.1.100:554/stream1"));

        let multi = "input 'http://u1:p1@10.0.0.1/a' and \"rtsp://u2:p2@[::ffff:192.168.1.5]:554/b\" and http://10.0.0.2/c";
        let redacted_multi = redact_url_credentials(multi);
        assert!(!redacted_multi.contains("p1"));
        assert!(!redacted_multi.contains("p2"));
        assert!(redacted_multi.contains("http://***:***@10.0.0.1/a"));
        assert!(redacted_multi.contains("rtsp://***:***@[::ffff:192.168.1.5]:554/b"));
        assert!(redacted_multi.contains("http://10.0.0.2/c"));
    }

    #[test]
    fn sanitize_allowed_hosts_rejects_tlds_wildcards_and_ips() {
        let fallback = default_allowed_work_hosts();
        assert_eq!(
            sanitize_allowed_hosts(&["com".to_string(), "co.th".to_string()]),
            fallback
        );
        assert_eq!(
            sanitize_allowed_hosts(&[
                "*.example.com".to_string(),
                "localhost".to_string(),
                "127.0.0.1".to_string(),
                "app.local".to_string(),
            ]),
            fallback
        );
        assert_eq!(
            sanitize_allowed_hosts(&[
                "com".to_string(),
                "CloudApp.EflowSys.com".to_string(),
                "wms.company.co.th".to_string(),
            ]),
            vec![
                "cloudapp.eflowsys.com".to_string(),
                "wms.company.co.th".to_string(),
            ]
        );
    }

    #[test]
    fn strip_and_build_cctv_credentials_work() {
        let parsed =
            validate_cctv_url("rtsp://admin:s3cr3t@192.168.1.100:554/stream1").unwrap();
        let (clean, user, pass) = strip_cctv_url_credentials(&parsed);
        assert_eq!(clean, "rtsp://192.168.1.100:554/stream1");
        assert_eq!(user, "admin");
        assert_eq!(pass, Some("s3cr3t".to_string()));

        let built = build_cctv_connect_url(&clean, &user, pass.as_deref()).unwrap();
        assert_eq!(built.as_str(), "rtsp://admin:s3cr3t@192.168.1.100:554/stream1");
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

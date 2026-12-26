use chrono::{DateTime, Datelike, Local};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::IpAddr;
use std::path::{Component, Path, PathBuf, Prefix};

pub const MAX_RETENTION_DAYS: u32 = 3650;
pub const DEFAULT_MAX_RECORDING_MINUTES: u32 = 60;
pub const MAX_RECORDING_MINUTES_LIMIT: u32 = 480;
pub const MAX_AUTO_CLEANUP_MIN_FREE_GB: u32 = 500;
pub const DEFAULT_UPDATE_REPO: &str = "Korraphol/Packing-Cam";
pub const MAX_WORK_SITES: usize = 20;
pub const MAX_ALLOWED_WORK_HOSTS: usize = 50;
pub const MAX_WORK_SITE_NAME_CHARS: usize = 48;
pub const MAX_WORK_URL_CHARS: usize = 2048;
const MAX_CONFIG_BYTES: u64 = 256 * 1024;
const MAX_INSTALLER_DIR_BYTES: u64 = 4096;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkSite {
    pub id: String,
    pub name: String,
    pub url: String,
}

pub fn default_retention_days() -> u32 {
    30
}

pub fn default_allowed_work_hosts() -> Vec<String> {
    vec!["cloudapp.eflowsys.com".to_string()]
}

pub fn default_camera_source() -> String {
    "usb".to_string()
}

pub fn default_video_quality() -> String {
    "balanced".to_string()
}

pub fn default_camera_focus_mode() -> String {
    "auto".to_string()
}

pub fn normalize_video_quality(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "compact" => "compact".to_string(),
        "high" => "high".to_string(),
        _ => "balanced".to_string(),
    }
}

pub fn validate_video_quality(raw: &str) -> Result<String, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "compact" => Ok("compact".to_string()),
        "balanced" => Ok("balanced".to_string()),
        "high" => Ok("high".to_string()),
        _ => Err("คุณภาพวิดีโอต้องเป็น compact, balanced หรือ high เท่านั้น".to_string()),
    }
}

pub fn normalize_camera_focus_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "manual" => "manual".to_string(),
        _ => "auto".to_string(),
    }
}

pub fn validate_camera_focus_mode(raw: &str) -> Result<String, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" => Ok("auto".to_string()),
        "manual" => Ok("manual".to_string()),
        _ => Err("โหมดโฟกัสกล้องต้องเป็น auto หรือ manual เท่านั้น".to_string()),
    }
}

pub fn default_max_recording_minutes() -> u32 {
    DEFAULT_MAX_RECORDING_MINUTES
}

pub fn default_update_repo() -> String {
    DEFAULT_UPDATE_REPO.to_string()
}

pub fn default_issue_repo() -> String {
    DEFAULT_UPDATE_REPO.to_string()
}

pub fn default_issue_redact() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default)]
    pub video_dir: PathBuf,
    #[serde(default = "default_retention_days")]
    pub retention_days: u32,
    #[serde(default)]
    pub db_file: PathBuf,
    #[serde(default)]
    pub work_url: String,
    #[serde(default)]
    pub work_sites: Vec<WorkSite>,
    #[serde(default)]
    pub restrict_work_hosts: bool,
    #[serde(default = "default_allowed_work_hosts")]
    pub allowed_work_hosts: Vec<String>,
    #[serde(default = "default_camera_source")]
    pub camera_source: String,
    #[serde(default)]
    pub cctv_url: String,
    /// Video encoding quality preset: `compact`, `balanced` (default), or `high`.
    #[serde(default = "default_video_quality")]
    pub video_quality: String,
    /// Preferred USB camera focus mode: `auto` (default) or `manual`.
    #[serde(default = "default_camera_focus_mode")]
    pub camera_focus_mode: String,
    /// Saved manual focus value when `camera_focus_mode` is `manual`.
    #[serde(default)]
    pub camera_focus_value: Option<i32>,
    /// Auto-stop a clip after this many minutes (0 = no limit, max 480).
    #[serde(default = "default_max_recording_minutes")]
    pub max_recording_minutes: u32,
    /// Opt-in: delete oldest unpinned clips when free disk space drops below this GB threshold (0 = disabled).
    #[serde(default)]
    pub auto_cleanup_min_free_gb: u32,
    /// GitHub repository (`owner/repo`) used for in-app updates.
    #[serde(default = "default_update_repo")]
    pub update_repo: String,
    /// GitHub repository (`owner/repo`) that receives problem reports (GitHub Issues).
    #[serde(default = "default_issue_repo")]
    pub issue_repo: String,
    /// Optional custom HTTPS issue relay endpoint (overrides compile-time/env relay when set).
    #[serde(default)]
    pub issue_endpoint: String,
    /// Mask order codes, operator names and Windows user names before a report leaves the
    /// station (default on: the default repository is public).
    #[serde(default = "default_issue_redact")]
    pub issue_redact: bool,
    /// True when `config.json` existed (or could not be stated/read) due to a read/stat I/O error.
    /// While degraded, `save()` refuses to overwrite `config.json` to prevent losing user settings.
    #[serde(skip)]
    pub load_degraded: bool,
    /// Details of the read/stat failure when `load_degraded` is true.
    #[serde(skip)]
    pub load_error: Option<String>,
}

const CONFIG_IO_RETRY_ATTEMPTS: u32 = 5;
const CONFIG_IO_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(25);

pub(crate) fn is_retryable_io_error(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::PermissionDenied
            | std::io::ErrorKind::WouldBlock
            | std::io::ErrorKind::Interrupted
    ) || matches!(err.raw_os_error(), Some(32) | Some(33)) // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION
}

pub(crate) fn retry_io<T, F>(
    attempts: u32,
    delay: std::time::Duration,
    mut op: F,
) -> std::io::Result<T>
where
    F: FnMut() -> std::io::Result<T>,
{
    let attempts = attempts.max(1);
    let mut last_err = None;
    for attempt in 0..attempts {
        match op() {
            Ok(val) => return Ok(val),
            Err(err) => {
                let retryable = is_retryable_io_error(&err);
                last_err = Some(err);
                if !retryable || attempt + 1 == attempts {
                    break;
                }
                if !delay.is_zero() {
                    std::thread::sleep(delay);
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("io operation failed")))
}

fn backup_bad_config(config_path: &Path) {
    let bad_path = config_path.with_file_name("config.json.bad");
    if let Err(err) = fs::copy(config_path, &bad_path) {
        tracing::warn!("failed to back up broken config to {:?}: {err}", bad_path);
    } else {
        tracing::warn!("backed up broken config to {:?}", bad_path);
    }
}

impl AppConfig {
    /// Returns `true` when `config.json` could not be read or stated at startup and
    /// defaults are in effect (blocking `save()` and recording to prevent misrouting clips).
    pub fn is_load_degraded(&self) -> bool {
        self.load_degraded
    }

    /// Returns the read/stat failure details when [`Self::is_load_degraded`] is `true`.
    pub fn load_degraded_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    pub fn load() -> Self {
        let (config_dir, data_dir) = resolve_app_dirs();
        Self::load_from_paths(&config_dir, &data_dir)
    }

    pub fn load_from_paths(config_dir: &Path, data_dir: &Path) -> Self {
        Self::load_from(&config_dir.join("config.json"), data_dir)
    }

    pub fn load_from(config_path: &Path, data_dir: &Path) -> Self {
        Self::load_from_with_io(
            config_path,
            data_dir,
            CONFIG_IO_RETRY_ATTEMPTS,
            CONFIG_IO_RETRY_DELAY,
            |p| fs::symlink_metadata(p).map(|m| (m.file_type().is_symlink(), m.is_file(), m.len())),
            |p| fs::read(p),
        )
    }

    fn defaults_for(data_dir: &Path) -> Self {
        Self {
            video_dir: data_dir.join("videos"),
            retention_days: default_retention_days(),
            db_file: data_dir.join("packing-cam.db"),
            work_url: String::new(),
            work_sites: Vec::new(),
            restrict_work_hosts: false,
            allowed_work_hosts: default_allowed_work_hosts(),
            camera_source: default_camera_source(),
            cctv_url: String::new(),
            video_quality: default_video_quality(),
            camera_focus_mode: default_camera_focus_mode(),
            camera_focus_value: None,
            max_recording_minutes: DEFAULT_MAX_RECORDING_MINUTES,
            auto_cleanup_min_free_gb: 0,
            update_repo: default_update_repo(),
            issue_repo: default_issue_repo(),
            issue_endpoint: String::new(),
            issue_redact: default_issue_redact(),
            load_degraded: false,
            load_error: None,
        }
    }

    fn load_from_with_io<FStat, FRead>(
        config_path: &Path,
        data_dir: &Path,
        attempts: u32,
        delay: std::time::Duration,
        mut stat_fn: FStat,
        mut read_fn: FRead,
    ) -> Self
    where
        FStat: FnMut(&Path) -> std::io::Result<(bool, bool, u64)>,
        FRead: FnMut(&Path) -> std::io::Result<Vec<u8>>,
    {
        let mut defaults = Self::defaults_for(data_dir);

        match retry_io(attempts, delay, || stat_fn(config_path)) {
            Ok((is_symlink, is_file, len)) => {
                if is_symlink || !is_file || len > MAX_CONFIG_BYTES {
                    tracing::error!(
                        "config.json at {:?} is invalid (symlink={}, file={}, len={}); using defaults",
                        config_path,
                        is_symlink,
                        is_file,
                        len
                    );
                    if is_file && !is_symlink {
                        backup_bad_config(config_path);
                    }
                    return defaults;
                }

                match retry_io(attempts, delay, || read_fn(config_path)) {
                    Ok(bytes) => match String::from_utf8(bytes) {
                        Ok(raw) => match serde_json::from_str::<AppConfig>(&raw) {
                            Ok(mut parsed) => {
                                parsed.load_degraded = false;
                                parsed.load_error = None;
                                parsed.retention_days =
                                    parsed.retention_days.min(MAX_RETENTION_DAYS);
                                parsed.max_recording_minutes = parsed
                                    .max_recording_minutes
                                    .min(MAX_RECORDING_MINUTES_LIMIT);
                                parsed.auto_cleanup_min_free_gb = parsed
                                    .auto_cleanup_min_free_gb
                                    .min(MAX_AUTO_CLEANUP_MIN_FREE_GB);
                                if parsed.video_dir.as_os_str().is_empty()
                                    || validate_video_dir(&parsed.video_dir).is_err()
                                {
                                    if !parsed.video_dir.as_os_str().is_empty() {
                                        tracing::warn!(
                                            "config.json video_dir {:?} is invalid; falling back to default",
                                            parsed.video_dir
                                        );
                                    }
                                    parsed.video_dir = defaults.video_dir.clone();
                                }
                                if parsed.db_file.as_os_str().is_empty()
                                    || validate_db_file(&parsed.db_file).is_err()
                                {
                                    if !parsed.db_file.as_os_str().is_empty() {
                                        tracing::warn!(
                                            "config.json db_file {:?} is invalid; falling back to default",
                                            parsed.db_file
                                        );
                                    }
                                    parsed.db_file = defaults.db_file.clone();
                                }
                                parsed.allowed_work_hosts =
                                    clean_allowed_hosts(&parsed.allowed_work_hosts);
                                if parsed.allowed_work_hosts.is_empty()
                                    && parsed.restrict_work_hosts
                                {
                                    parsed.allowed_work_hosts = default_allowed_work_hosts();
                                }
                                let validated_work_url = if !parsed.work_url.trim().is_empty() {
                                    validate_work_url(
                                        &parsed.work_url,
                                        &parsed.allowed_work_hosts,
                                        parsed.restrict_work_hosts,
                                    )
                                    .ok()
                                } else {
                                    None
                                };
                                parsed.work_url = validated_work_url
                                    .as_ref()
                                    .map(url::Url::to_string)
                                    .unwrap_or_default();
                                parsed.work_sites = sanitize_work_sites_for_load(&parsed.work_sites);
                                if parsed.work_sites.is_empty() {
                                    if let Some(valid_url) = validated_work_url {
                                        let host_name = default_work_site_name_for_url(&valid_url);
                                        parsed.work_sites.push(WorkSite {
                                            id: "site-1".to_string(),
                                            name: host_name,
                                            url: parsed.work_url.clone(),
                                        });
                                    }
                                }
                                parsed.camera_source = match parsed
                                    .camera_source
                                    .trim()
                                    .to_ascii_lowercase()
                                    .as_str()
                                {
                                    "cctv" => "cctv".to_string(),
                                    _ => "usb".to_string(),
                                };
                                parsed.video_quality =
                                    normalize_video_quality(&parsed.video_quality);
                                parsed.camera_focus_mode =
                                    normalize_camera_focus_mode(&parsed.camera_focus_mode);
                                if !parsed.cctv_url.trim().is_empty() {
                                    if let Ok(valid_cctv) = validate_cctv_url(&parsed.cctv_url) {
                                        parsed.cctv_url = valid_cctv.to_string();
                                    } else {
                                        parsed.cctv_url = String::new();
                                    }
                                } else {
                                    parsed.cctv_url = String::new();
                                }
                                parsed.update_repo = validate_github_repo(&parsed.update_repo)
                                    .unwrap_or_else(|_| default_update_repo());
                                parsed.issue_repo = validate_github_repo(&parsed.issue_repo)
                                    .unwrap_or_else(|_| default_issue_repo());
                                if !parsed.issue_endpoint.trim().is_empty() {
                                    if let Ok(valid_ep) =
                                        validate_issue_endpoint(&parsed.issue_endpoint)
                                    {
                                        parsed.issue_endpoint = valid_ep;
                                    } else {
                                        tracing::warn!(
                                            "config.json issueEndpoint is invalid; ignoring"
                                        );
                                        parsed.issue_endpoint = String::new();
                                    }
                                } else {
                                    parsed.issue_endpoint = String::new();
                                }
                                return parsed;
                            }
                            Err(err) => {
                                tracing::error!(
                                    "failed to parse config.json {:?}: {err}",
                                    config_path
                                );
                                backup_bad_config(config_path);
                                return defaults;
                            }
                        },
                        Err(err) => {
                            tracing::error!(
                                "config.json {:?} contains invalid UTF-8: {err}",
                                config_path
                            );
                            backup_bad_config(config_path);
                            return defaults;
                        }
                    },
                    Err(err) => {
                        tracing::error!(
                            "failed to read config.json {:?} after retries: {err}",
                            config_path
                        );
                        defaults.load_degraded = true;
                        defaults.load_error = Some(format!("อ่านไฟล์ config.json ไม่สำเร็จ: {err}"));
                        return defaults;
                    }
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                tracing::error!(
                    "failed to stat config.json {:?} after retries: {err}",
                    config_path
                );
                defaults.load_degraded = true;
                defaults.load_error = Some(format!("ตรวจไฟล์ config.json ไม่สำเร็จ: {err}"));
                return defaults;
            }
        }

        let mut initial = defaults;
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(exe_dir) = exe_path.parent() {
                if let Some(installer_dir) = read_installer_video_dir(&exe_dir.join("video-dir.txt"))
                {
                    if validate_video_dir(&installer_dir).is_ok() {
                        initial.video_dir = installer_dir;
                        let _ = initial.save_to(config_path);
                    }
                }
            }
        }

        initial
    }

    pub fn save(&self) -> Result<(), String> {
        let (config_dir, _) = resolve_app_dirs();
        self.save_to(&config_dir.join("config.json"))
    }

    pub fn save_to(&self, config_path: &Path) -> Result<(), String> {
        if self.load_degraded {
            let detail = self
                .load_error
                .as_deref()
                .map(|e| format!(" ({e})"))
                .unwrap_or_default();
            return Err(format!(
                "ไม่สามารถบันทึกการตั้งค่าได้ เนื่องจากอ่านไฟล์ config.json เดิมไม่สำเร็จ{detail} — ระบบบล็อกการบันทึกเพื่อป้องกันการเขียนทับข้อมูลเดิม กรุณาตรวจสอบสิทธิ์ไฟล์แล้วเปิดโปรแกรมใหม่"
            ));
        }

        let config_dir = config_path
            .parent()
            .ok_or_else(|| "เส้นทางไฟล์ config ไม่ถูกต้อง".to_string())?;
        fs::create_dir_all(config_dir)
            .map_err(|e| format!("สร้างโฟลเดอร์ config ไม่สำเร็จ: {e}"))?;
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
            rename_with_retry(&tmp_path, config_path)?;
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
    rename_with_retry_for(src, dst, 5, std::time::Duration::from_millis(25))
}

/// Retries `fs::rename` while Windows reports a transient sharing/lock error (for
/// example Defender or Windows Search briefly holding a freshly written file).
pub fn rename_with_retry_for(
    src: &Path,
    dst: &Path,
    attempts: u32,
    delay: std::time::Duration,
) -> std::io::Result<()> {
    retry_io(attempts, delay, || fs::rename(src, dst))
}

/// Stored `base_dir` values written by older releases may hold a canonical
/// `\\?\C:\...` path, which `validate_video_dir` rejects. Strip the verbatim prefix for
/// plain drive paths only (never for `\\?\UNC\...`).
pub fn normalize_stored_base_dir(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("\\\\?\\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return PathBuf::from(rest);
        }
    }
    PathBuf::from(trimmed)
}

pub fn app_data_dir() -> PathBuf {
    resolve_app_dirs().1
}

pub fn logs_dir() -> PathBuf {
    app_data_dir().join("logs")
}

pub fn updates_dir() -> PathBuf {
    app_data_dir().join("updates")
}

pub fn record_key_path() -> PathBuf {
    app_data_dir().join("record-key.bin")
}

pub fn record_keyring_path() -> PathBuf {
    app_data_dir().join("record-keyring.bin")
}

pub fn update_token_path() -> PathBuf {
    app_data_dir().join("update-token.bin")
}

pub fn issue_token_path() -> PathBuf {
    app_data_dir().join("issue-token.bin")
}

/// Pending crash / hang / unclean-exit records waiting to be reported or dismissed.
pub fn incidents_dir() -> PathBuf {
    app_data_dir().join("incidents")
}

/// Local copies of problem reports (always written; the only copy when no token is set).
pub fn reports_dir() -> PathBuf {
    app_data_dir().join("reports")
}

/// Present while the app runs; left behind when the process dies without a clean exit.
pub fn session_marker_path() -> PathBuf {
    app_data_dir().join("session.json")
}

pub fn validate_github_repo(raw: &str) -> Result<String, String> {
    const ERR_MSG: &str =
        "รูปแบบชื่อ GitHub repository ไม่ถูกต้อง (ต้องเป็น owner/repo เช่น Korraphol/Packing-Cam)";
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ERR_MSG.to_string());
    }
    let Some((owner, repo)) = trimmed.split_once('/') else {
        return Err(ERR_MSG.to_string());
    };
    if repo.contains('/') {
        return Err(ERR_MSG.to_string());
    }
    if owner.is_empty()
        || owner.len() > 39
        || owner.starts_with('-')
        || owner.ends_with('-')
        || !owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(ERR_MSG.to_string());
    }
    if repo.is_empty()
        || repo.len() > 100
        || repo == "."
        || repo == ".."
        || repo.contains("..")
        || !repo
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(ERR_MSG.to_string());
    }
    Ok(format!("{owner}/{repo}"))
}

fn is_valid_public_hostname(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || !host.contains('.') {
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
    if PUBLIC_TWO_LABEL_SUFFIXES.contains(&host) {
        return false;
    }
    is_valid_public_hostname(host)
}

fn clean_allowed_hosts(hosts: &[String]) -> Vec<String> {
    let mut cleaned = Vec::new();
    for raw in hosts {
        let candidate = raw
            .trim()
            .trim_start_matches('.')
            .trim_end_matches('.')
            .to_ascii_lowercase();
        if is_valid_allowed_host(&candidate) && !cleaned.contains(&candidate) {
            cleaned.push(candidate);
            if cleaned.len() >= MAX_ALLOWED_WORK_HOSTS {
                break;
            }
        }
    }
    cleaned
}

fn sanitize_allowed_hosts(hosts: &[String]) -> Vec<String> {
    let cleaned = clean_allowed_hosts(hosts);
    if cleaned.is_empty() {
        default_allowed_work_hosts()
    } else {
        cleaned
    }
}

pub fn parse_allowed_host(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || raw.chars().any(|c| c.is_control()) {
        return Err("รูปแบบโดเมนที่อนุญาตไม่ถูกต้อง".to_string());
    }
    let lowered = trimmed.to_ascii_lowercase();
    let candidate = if lowered.contains("://") {
        if !lowered.starts_with("https://") {
            return Err("โดเมนที่อนุญาตต้องเป็นชื่อโดเมนหรือ https:// เท่านั้น".to_string());
        }
        let parsed = url::Url::parse(trimmed)
            .map_err(|_| format!("รูปแบบโดเมนหรือ URL ไม่ถูกต้อง: '{trimmed}'"))?;
        if parsed.scheme() != "https" {
            return Err("โดเมนที่อนุญาตต้องเป็นชื่อโดเมนหรือ https:// เท่านั้น".to_string());
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err("ไม่อนุญาตให้ใส่ username/password ในโดเมนที่อนุญาต".to_string());
        }
        let Some(host_raw) = parsed.host_str() else {
            return Err(format!("ไม่พบชื่อโฮสต์ใน '{trimmed}'"));
        };
        host_raw
            .trim()
            .trim_start_matches('.')
            .trim_end_matches('.')
            .to_ascii_lowercase()
    } else {
        lowered
            .trim_start_matches('.')
            .trim_end_matches('.')
            .to_string()
    };

    if !is_valid_allowed_host(&candidate) {
        return Err(format!(
            "โดเมน '{trimmed}' ไม่ถูกต้องหรือไม่ปลอดภัย (ห้ามใช้ wildcard, IP, localhost หรือ TLD สาธารณะ)"
        ));
    }
    Ok(candidate)
}

pub fn validate_allowed_hosts_list(hosts: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for raw in hosts {
        if raw.trim().is_empty() {
            continue;
        }
        let host = parse_allowed_host(raw)?;
        if !out.contains(&host) {
            if out.len() >= MAX_ALLOWED_WORK_HOSTS {
                return Err(format!(
                    "ระบุโดเมนที่อนุญาตได้สูงสุด {MAX_ALLOWED_WORK_HOSTS} รายการ"
                ));
            }
            out.push(host);
        }
    }
    Ok(out)
}

fn default_work_site_name_for_url(parsed: &url::Url) -> String {
    let host = parsed
        .host_str()
        .unwrap_or("work")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let capped: String = host.chars().take(MAX_WORK_SITE_NAME_CHARS).collect();
    if capped.is_empty() {
        "work".to_string()
    } else {
        capped
    }
}

fn normalize_work_site_id(
    raw: &str,
    used_ids: &mut std::collections::HashSet<String>,
) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    if !cleaned.is_empty() && used_ids.insert(cleaned.clone()) {
        return cleaned;
    }
    let mut counter = 1usize;
    loop {
        let candidate = format!("site-{counter}");
        if used_ids.insert(candidate.clone()) {
            return candidate;
        }
        counter += 1;
    }
}

fn normalize_work_site(
    site: &WorkSite,
    used_ids: &mut std::collections::HashSet<String>,
) -> Result<WorkSite, String> {
    let parsed = validate_work_url(&site.url, &[], false)?;
    let cleaned_name: String = site
        .name
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_WORK_SITE_NAME_CHARS)
        .collect();
    let name = if cleaned_name.is_empty() {
        default_work_site_name_for_url(&parsed)
    } else {
        cleaned_name
    };
    let id = normalize_work_site_id(&site.id, used_ids);
    Ok(WorkSite {
        id,
        name,
        url: parsed.to_string(),
    })
}

pub fn validate_work_sites(sites: &[WorkSite]) -> Result<Vec<WorkSite>, String> {
    if sites.len() > MAX_WORK_SITES {
        return Err(format!(
            "บันทึกเว็บงานได้สูงสุด {MAX_WORK_SITES} รายการ"
        ));
    }
    let mut out = Vec::with_capacity(sites.len());
    let mut used_ids = std::collections::HashSet::with_capacity(sites.len());
    for site in sites {
        out.push(normalize_work_site(site, &mut used_ids)?);
    }
    Ok(out)
}

fn sanitize_work_sites_for_load(sites: &[WorkSite]) -> Vec<WorkSite> {
    let mut out = Vec::new();
    let mut used_ids = std::collections::HashSet::new();
    for site in sites {
        if out.len() >= MAX_WORK_SITES {
            break;
        }
        if let Ok(valid) = normalize_work_site(site, &mut used_ids) {
            out.push(valid);
        }
    }
    out
}

pub fn validate_work_url(
    raw: &str,
    allowed_hosts: &[String],
    restrict_hosts: bool,
) -> Result<url::Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || raw.chars().any(|c| c.is_control()) {
        return Err("รูปแบบ URL ของเว็บงานไม่ถูกต้อง".to_string());
    }
    if raw.len() > MAX_WORK_URL_CHARS {
        return Err(format!(
            "URL ของเว็บงานยาวเกิน {MAX_WORK_URL_CHARS} ตัวอักษร"
        ));
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| "รูปแบบ URL ของเว็บงานไม่ถูกต้อง".to_string())?;
    if parsed.as_str().len() > MAX_WORK_URL_CHARS {
        return Err(format!(
            "URL ของเว็บงานยาวเกิน {MAX_WORK_URL_CHARS} ตัวอักษร"
        ));
    }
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
    if !is_valid_public_hostname(&host) {
        return Err("ชื่อโฮสต์ของเว็บงานไม่ถูกต้อง (ต้องเป็นโดเมนสาธารณะ)".to_string());
    }

    if restrict_hosts {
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
    }

    Ok(parsed)
}

fn is_blocked_ipv4(v4: std::net::Ipv4Addr) -> bool {
    v4.is_loopback() || v4.is_unspecified() || v4.is_link_local()
}

fn is_blocked_public_ipv4(v4: std::net::Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_documentation()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // CGNAT 100.64.0.0/10
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // benchmarking 198.18.0.0/15
        || o[0] >= 240 // reserved 240.0.0.0/4
}

fn is_blocked_public_ipv6(v6: std::net::Ipv6Addr) -> bool {
    let seg0 = v6.segments()[0];
    v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || (seg0 & 0xfe00) == 0xfc00 // unique local fc00::/7
        || (seg0 & 0xffc0) == 0xfe80 // link-local fe80::/10
        || (seg0 & 0xffc0) == 0xfec0 // deprecated site-local fec0::/10
        || v6
            .to_ipv4_mapped()
            .or_else(|| v6.to_ipv4())
            .map(is_blocked_public_ipv4)
            .unwrap_or(false)
}

pub(crate) fn validate_issue_endpoint_inner(
    raw: &str,
    allow_test_loopback: bool,
) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 || raw.chars().any(|c| c.is_control()) {
        return Err(
            "URL ตัวกลางส่งรายงานไม่ถูกต้อง (ต้องเป็น https:// และยาวไม่เกิน 256 ตัวอักษร)".to_string(),
        );
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| "รูปแบบ URL ตัวกลางส่งรายงานไม่ถูกต้อง".to_string())?;
    if parsed.fragment().is_some() {
        return Err("URL ตัวกลางส่งรายงานต้องไม่มีส่วน #fragment".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("ไม่อนุญาตให้ใส่ username/password ใน URL ตัวกลางส่งรายงาน".to_string());
    }
    let Some(host_raw) = parsed.host_str() else {
        return Err("URL ตัวกลางส่งรายงานไม่มีชื่อโฮสต์".to_string());
    };
    let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
    let is_test_loopback = cfg!(test) && allow_test_loopback && host == "127.0.0.1";
    if is_test_loopback {
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err("URL ตัวกลางส่งรายงานต้องเป็น https:// เท่านั้น".to_string());
        }
        return Ok(parsed.to_string());
    }
    if parsed.scheme() != "https" {
        return Err("URL ตัวกลางส่งรายงานต้องเป็น https:// เท่านั้น".to_string());
    }
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
    {
        return Err("ไม่อนุญาตให้ใช้ localhost หรือโดเมนภายในเป็น URL ตัวกลางส่งรายงาน".to_string());
    }
    let ip_candidate = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = ip_candidate.parse::<IpAddr>() {
        let blocked = match ip {
            IpAddr::V4(v4) => is_blocked_public_ipv4(v4),
            IpAddr::V6(v6) => is_blocked_public_ipv6(v6),
        };
        if blocked {
            return Err("ไม่อนุญาตให้ใช้ loopback หรือ IP ภายในเป็น URL ตัวกลางส่งรายงาน".to_string());
        }
    } else if !host.contains('.') {
        return Err("ชื่อโฮสต์ของ URL ตัวกลางส่งรายงานไม่ถูกต้อง".to_string());
    }
    Ok(parsed.to_string())
}

pub fn validate_issue_endpoint(raw: &str) -> Result<String, String> {
    validate_issue_endpoint_inner(raw, false)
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

/// Per-query cached checker verifying that a video file exists on disk while preserving
/// the same containment and non-symlink invariants as [`resolve_safe_video_path`].
///
/// Canonicalizing each distinct `base_dir` and parent date folder once per query avoids
/// opening file handles per clip (which on Windows avoids triggering Defender AV scans)
/// while still catching symlink escapes in any ancestor or leaf component.
#[derive(Debug, Default)]
pub struct VideoPathPresence {
    base_cache: HashMap<PathBuf, Option<PathBuf>>,
    parent_cache: HashMap<(PathBuf, PathBuf), Option<PathBuf>>,
}

impl VideoPathPresence {
    pub fn new() -> Self {
        Self::default()
    }

    fn resolve_base(&mut self, base_dir: &Path) -> Option<PathBuf> {
        if let Some(cached) = self.base_cache.get(base_dir) {
            return cached.clone();
        }
        let resolved = if validate_video_dir(base_dir).is_err() {
            None
        } else {
            fs::canonicalize(base_dir)
                .ok()
                .filter(|canon| fs::metadata(canon).map(|m| m.is_dir()).unwrap_or(false))
        };
        self.base_cache
            .insert(base_dir.to_path_buf(), resolved.clone());
        resolved
    }

    fn resolve_parent(&mut self, canon_base: &Path, parent_rel: &Path) -> Option<PathBuf> {
        if parent_rel.as_os_str().is_empty() {
            return Some(canon_base.to_path_buf());
        }
        let key = (canon_base.to_path_buf(), parent_rel.to_path_buf());
        if let Some(cached) = self.parent_cache.get(&key) {
            return cached.clone();
        }
        let candidate_parent = canon_base.join(parent_rel);
        let resolved = match fs::symlink_metadata(&candidate_parent) {
            Ok(meta) if !meta.file_type().is_symlink() && meta.is_dir() => {
                fs::canonicalize(&candidate_parent)
                    .ok()
                    .filter(|canon_parent| canon_parent.starts_with(canon_base))
            }
            _ => None,
        };
        self.parent_cache.insert(key, resolved.clone());
        resolved
    }

    /// Returns `true` iff `clean_rel` resolves to an existing regular, non-symlink file
    /// contained inside a validated `base_dir`.
    pub fn exists(&mut self, base_dir: &Path, clean_rel: &Path) -> bool {
        let mut has_component = false;
        for comp in clean_rel.components() {
            match comp {
                Component::Normal(_) => has_component = true,
                _ => return false,
            }
        }
        if !has_component {
            return false;
        }
        let Some(file_name) = clean_rel.file_name() else {
            return false;
        };
        let Some(canon_base) = self.resolve_base(base_dir) else {
            return false;
        };
        let parent_rel = clean_rel.parent().unwrap_or_else(|| Path::new(""));
        let Some(canon_parent) = self.resolve_parent(&canon_base, parent_rel) else {
            return false;
        };
        let candidate_file = canon_parent.join(file_name);
        match fs::symlink_metadata(&candidate_file) {
            Ok(meta) => !meta.file_type().is_symlink() && meta.is_file(),
            Err(_) => false,
        }
    }

    /// Checks a DB record's `(record_base, rel_path)` using `fallback_video_dir` when
    /// `record_base` is empty, matching `record_base_dir` + `sanitize_rel_video_path`.
    pub fn exists_for_record(
        &mut self,
        record_base: &str,
        rel_path: &str,
        fallback_video_dir: &Path,
    ) -> bool {
        let Some(clean_rel) = crate::media_server::sanitize_rel_video_path(rel_path) else {
            return false;
        };
        let base_dir = if record_base.trim().is_empty() {
            fallback_video_dir.to_path_buf()
        } else {
            normalize_stored_base_dir(record_base)
        };
        self.exists(&base_dir, &clean_rel)
    }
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
    is_blocked_normalized_for_os(rel_lower, full_lower, cfg!(target_os = "windows"))
}

fn is_blocked_normalized_for_os(rel_lower: &str, full_lower: &str, is_windows: bool) -> bool {
    const WINDOWS_PREFIXES: &[&str] = &[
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
    ];
    const UNIX_PREFIXES: &[&str] = &[
        "/system",
        "/bin",
        "/sbin",
        "/usr",
        "/etc",
        "/library",
        "/applications",
    ];

    let prefixes = if is_windows {
        WINDOWS_PREFIXES
    } else {
        UNIX_PREFIXES
    };

    for prefix in prefixes {
        if rel_lower == *prefix || rel_lower.starts_with(&format!("{prefix}/")) {
            return true;
        }
    }

    if !is_windows
        && (rel_lower == "/var"
            || rel_lower == "/private/var"
            || rel_lower == "/private/etc"
            || rel_lower.starts_with("/private/etc/"))
    {
        return true;
    }

    if is_windows {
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

pub const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub fn build_video_rel_path(order: &str, now: DateTime<Local>) -> String {
    let year = now.year();
    let month_idx = (now.month().clamp(1, 12) - 1) as usize;
    let month_name = MONTH_NAMES[month_idx];
    let month_dir = format!("{year}-{:02}_{month_name}", now.month());
    let day_dir = now.format("%Y-%m-%d");
    let stamp = now.format("%Y%m%d-%H%M%S");
    let millis = now.timestamp_subsec_millis();
    let suffix = &uuid::Uuid::new_v4().simple().to_string()[..8];
    format!(
        "{month_dir}/{day_dir}/{}-{stamp}-{millis:03}-{suffix}.mp4",
        safe_order(order)
    )
}

#[cfg(target_os = "windows")]
pub fn disk_space_bytes(path: &Path) -> Option<(u64, u64)> {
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
    let mut total_bytes: u64 = 0;
    let res = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_bytes),
            Some(&mut total_bytes),
            None,
        )
    };
    if res.is_ok() {
        Some((free_bytes, total_bytes))
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
pub fn disk_free_bytes(path: &Path) -> Option<u64> {
    disk_space_bytes(path).map(|(free, _)| free)
}

#[cfg(target_os = "windows")]
pub fn disk_total_bytes(path: &Path) -> Option<u64> {
    disk_space_bytes(path).map(|(_, total)| total)
}

#[cfg(not(target_os = "windows"))]
pub fn disk_free_bytes(_path: &Path) -> Option<u64> {
    None
}

#[cfg(not(target_os = "windows"))]
pub fn disk_total_bytes(_path: &Path) -> Option<u64> {
    None
}

fn existing_ancestor(path: &Path) -> Option<PathBuf> {
    let mut cursor = Some(path);
    while let Some(p) = cursor {
        if p.exists() {
            return Some(p.to_path_buf());
        }
        cursor = p.parent();
    }
    None
}

#[cfg(target_os = "windows")]
fn windows_volume_root(path: &Path) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetVolumePathNameW;

    let target = existing_ancestor(path)?;
    let wide: Vec<u16> = OsStr::new(&target)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut buf = vec![0u16; wide.len().max(260) + 16];
    let res = unsafe { GetVolumePathNameW(PCWSTR(wide.as_ptr()), &mut buf) };
    if res.is_ok() {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let root = String::from_utf16_lossy(&buf[..len]);
        if !root.is_empty() {
            return Some(root.to_ascii_lowercase());
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn windows_drive_prefix_key(path: &Path) -> Option<String> {
    let normalized = normalize_stored_base_dir(&path.to_string_lossy());
    for comp in normalized.components() {
        if let Component::Prefix(prefix) = comp {
            return match prefix.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                    Some(format!("{}:", (d as char).to_ascii_lowercase()))
                }
                _ => None,
            };
        }
    }
    None
}

/// Returns `true` when `a` and `b` reside on the same storage volume/drive.
/// Fails safe (`false`) when either volume cannot be determined.
#[cfg(target_os = "windows")]
pub fn is_same_volume(a: &Path, b: &Path) -> bool {
    match (windows_volume_root(a), windows_volume_root(b)) {
        (Some(va), Some(vb)) => va == vb,
        (None, None) => match (windows_drive_prefix_key(a), windows_drive_prefix_key(b)) {
            (Some(da), Some(db)) => da == db,
            _ => false,
        },
        _ => false,
    }
}

/// Returns `true` when `a` and `b` reside on the same storage volume/device.
/// Fails safe (`false`) when either volume cannot be determined.
#[cfg(unix)]
pub fn is_same_volume(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;

    let Some(anc_a) = existing_ancestor(a) else {
        return false;
    };
    let Some(anc_b) = existing_ancestor(b) else {
        return false;
    };
    match (fs::metadata(&anc_a), fs::metadata(&anc_b)) {
        (Ok(ma), Ok(mb)) => ma.dev() == mb.dev(),
        _ => false,
    }
}

#[cfg(not(any(target_os = "windows", unix)))]
pub fn is_same_volume(_a: &Path, _b: &Path) -> bool {
    false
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
        assert!(rel1.starts_with("2026-11_November/2026-11-27/ORD-999-20261127-150405-000-"));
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
        // Restrict mode ON: enforces allowlist.
        assert!(validate_work_url("https://cloudapp.eflowsys.com/cm_login/index", &allowed, true).is_ok());
        assert!(validate_work_url("https://sub.cloudapp.eflowsys.com/wms", &allowed, true).is_ok());
        assert!(validate_work_url("http://cloudapp.eflowsys.com", &allowed, true).is_err());
        assert!(validate_work_url("https://evil.example/phish", &allowed, true).is_err());
        assert!(validate_work_url("https://cloudapp.eflowsys.com@evil.example/", &allowed, true).is_err());
        assert!(validate_work_url("https://127.0.0.1:8443/", &allowed, true).is_err());
        assert!(validate_work_url("https://192.168.1.10/", &allowed, true).is_err());
        assert!(validate_work_url("https://localhost/app", &allowed, true).is_err());

        // Restrict mode OFF: allows any valid public https:// URL while preserving security invariants.
        assert!(validate_work_url("https://seller.shopee.co.th/portal/sale", &allowed, false).is_ok());
        assert!(validate_work_url("https://seller-th.tiktok.com/order", &[], false).is_ok());
        assert!(validate_work_url("https://cloudapp.eflowsys.com/app", &[], false).is_ok());
        assert!(validate_work_url("http://seller.shopee.co.th/portal", &[], false).is_err());
        assert!(validate_work_url("javascript:alert(1)", &[], false).is_err());
        assert!(validate_work_url("file:///C:/Windows/win.ini", &[], false).is_err());
        assert!(validate_work_url("https://user:pass@seller.shopee.co.th/", &[], false).is_err());
        assert!(validate_work_url("https://user@seller.shopee.co.th/", &[], false).is_err());
        assert!(validate_work_url("https://localhost/app", &[], false).is_err());
        assert!(validate_work_url("https://sub.localhost/app", &[], false).is_err());
        assert!(validate_work_url("https://printer.local/status", &[], false).is_err());
        assert!(validate_work_url("https://intranet/orders", &[], false).is_err());
        assert!(validate_work_url("https://127.0.0.1/app", &[], false).is_err());
        assert!(validate_work_url("https://192.168.1.10/app", &[], false).is_err());
        assert!(validate_work_url("https://[::1]/app", &[], false).is_err());
        assert!(validate_work_url("https://[2001:db8::1]/app", &[], false).is_err());
        assert!(validate_work_url("https://foo.123/app", &[], false).is_err());
        assert!(validate_work_url("https://foo.a/app", &[], false).is_err());
        assert!(validate_work_url("https://example.com/\nfoo", &[], false).is_err());
        let too_long = format!("https://example.com/{}", "a".repeat(MAX_WORK_URL_CHARS));
        assert!(validate_work_url(&too_long, &[], false).is_err());
        // Raw URL <= MAX_WORK_URL_CHARS bytes, but percent-encoded form exceeds MAX_WORK_URL_CHARS.
        let encoded_too_long = format!("https://example.com/{}", "ก".repeat(300));
        assert!(encoded_too_long.len() <= MAX_WORK_URL_CHARS);
        assert!(validate_work_url(&encoded_too_long, &[], false).is_err());
    }

    #[test]
    fn parse_allowed_host_and_list_validation() {
        assert_eq!(
            parse_allowed_host("  .CloudApp.EflowSys.com. ").unwrap(),
            "cloudapp.eflowsys.com"
        );
        assert_eq!(
            parse_allowed_host("https://Seller.Shopee.co.th/portal/order").unwrap(),
            "seller.shopee.co.th"
        );
        assert!(parse_allowed_host("").is_err());
        assert!(parse_allowed_host("http://seller.shopee.co.th").is_err());
        assert!(parse_allowed_host("ftp://example.com").is_err());
        assert!(parse_allowed_host("https://user:pass@example.com").is_err());
        assert!(parse_allowed_host("*.example.com").is_err());
        assert!(parse_allowed_host("co.th").is_err());
        assert!(parse_allowed_host("com").is_err());
        assert!(parse_allowed_host("localhost").is_err());
        assert!(parse_allowed_host("app.local").is_err());
        assert!(parse_allowed_host("192.168.1.1").is_err());
        assert!(parse_allowed_host("example.com\n").is_err());

        let list = validate_allowed_hosts_list(&[
            "  ".to_string(),
            "https://CloudApp.EflowSys.com/login".to_string(),
            "seller.shopee.co.th".to_string(),
            "cloudapp.eflowsys.com".to_string(),
        ])
        .unwrap();
        assert_eq!(
            list,
            vec![
                "cloudapp.eflowsys.com".to_string(),
                "seller.shopee.co.th".to_string(),
            ]
        );

        let too_many: Vec<String> = (0..=MAX_ALLOWED_WORK_HOSTS)
            .map(|i| format!("site{i}.example.com"))
            .collect();
        assert!(validate_allowed_hosts_list(&too_many).is_err());
    }

    #[test]
    fn validate_work_sites_normalizes_ids_names_urls_and_enforces_limits() {
        let sites = vec![
            WorkSite {
                id: " eflow!@# ".to_string(),
                name: "  EFLOW\nWMS  ".to_string(),
                url: "https://cloudapp.eflowsys.com/cm_login/index".to_string(),
            },
            WorkSite {
                id: "eflow".to_string(), // duplicate after cleaning -> gets site-1
                name: "   ".to_string(), // empty -> defaults to host
                url: "https://seller.shopee.co.th".to_string(),
            },
            WorkSite {
                id: String::new(),
                name: "ก".repeat(MAX_WORK_SITE_NAME_CHARS + 10),
                url: "https://seller-th.tiktok.com/order".to_string(),
            },
        ];

        let validated = validate_work_sites(&sites).unwrap();
        assert_eq!(validated.len(), 3);
        assert_eq!(validated[0].id, "eflow");
        assert_eq!(validated[0].name, "EFLOWWMS");
        assert_eq!(validated[0].url, "https://cloudapp.eflowsys.com/cm_login/index");
        assert_eq!(validated[1].id, "site-1");
        assert_eq!(validated[1].name, "seller.shopee.co.th");
        assert_eq!(validated[1].url, "https://seller.shopee.co.th/");
        assert_eq!(validated[2].id, "site-2");
        assert_eq!(validated[2].name.chars().count(), MAX_WORK_SITE_NAME_CHARS);
        assert_eq!(validated[2].url, "https://seller-th.tiktok.com/order");

        // Rejects invalid URL in work sites.
        assert!(validate_work_sites(&[WorkSite {
            id: "bad".to_string(),
            name: "Bad".to_string(),
            url: "http://example.com".to_string(),
        }])
        .is_err());

        // Rejects more than MAX_WORK_SITES.
        let too_many: Vec<WorkSite> = (0..=MAX_WORK_SITES)
            .map(|i| WorkSite {
                id: format!("s-{i}"),
                name: format!("Site {i}"),
                url: format!("https://site{i}.example.com/"),
            })
            .collect();
        assert!(validate_work_sites(&too_many).is_err());
    }

    #[test]
    fn load_from_paths_migrates_legacy_work_url_and_sanitizes_work_sites() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-cfg-work-mig-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let cfg_dir = root.join("config");
        let data_dir = root.join("data");
        fs::create_dir_all(&cfg_dir).unwrap();
        fs::create_dir_all(&data_dir).unwrap();
        let cfg_path = cfg_dir.join("config.json");

        // Legacy config with only workUrl: defaults restrictWorkHosts = false and auto-migrates into workSites.
        fs::write(
            &cfg_path,
            r#"{"workUrl":"https://cloudapp.eflowsys.com/app"}"#,
        )
        .unwrap();
        let legacy = AppConfig::load_from_paths(&cfg_dir, &data_dir);
        assert!(!legacy.restrict_work_hosts);
        assert_eq!(legacy.allowed_work_hosts, default_allowed_work_hosts());
        assert_eq!(legacy.work_url, "https://cloudapp.eflowsys.com/app");
        assert_eq!(
            legacy.work_sites,
            vec![WorkSite {
                id: "site-1".to_string(),
                name: "cloudapp.eflowsys.com".to_string(),
                url: "https://cloudapp.eflowsys.com/app".to_string(),
            }]
        );

        // Corrupt workSites entries are ignored safely; restrictWorkHosts=true with empty allowedWorkHosts falls back to defaults.
        fs::write(
            &cfg_path,
            r#"{
                "restrictWorkHosts": true,
                "allowedWorkHosts": ["com", "127.0.0.1"],
                "workUrl": "https://other.example.com/app",
                "workSites": [
                    {"id": "ok", "name": "Shopee", "url": "https://seller.shopee.co.th/"},
                    {"id": "bad", "name": "Bad", "url": "http://insecure.example.com/"}
                ]
            }"#,
        )
        .unwrap();
        let restricted = AppConfig::load_from_paths(&cfg_dir, &data_dir);
        assert!(restricted.restrict_work_hosts);
        assert_eq!(restricted.allowed_work_hosts, default_allowed_work_hosts());
        assert_eq!(restricted.work_url, ""); // cleared because not in default allowed_work_hosts
        assert_eq!(restricted.work_sites.len(), 1); // bookmarks kept via base HTTPS rules
        assert_eq!(restricted.work_sites[0].id, "ok");

        let _ = fs::remove_dir_all(&root);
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
    fn normalize_stored_base_dir_strips_only_drive_verbatim_prefix() {
        assert_eq!(
            normalize_stored_base_dir("\\\\?\\D:\\PackingCam\\videos"),
            PathBuf::from("D:\\PackingCam\\videos")
        );
        assert_eq!(
            normalize_stored_base_dir("\\\\?\\UNC\\server\\share"),
            PathBuf::from("\\\\?\\UNC\\server\\share")
        );
        assert_eq!(
            normalize_stored_base_dir(" D:\\Videos "),
            PathBuf::from("D:\\Videos")
        );
    }

    #[test]
    fn max_recording_minutes_defaults_when_missing_from_config() {
        let parsed: AppConfig = serde_json::from_str(
            r#"{"videoDir":"/tmp/v","retentionDays":30,"dbFile":"/tmp/p.db"}"#,
        )
        .unwrap();
        assert_eq!(parsed.max_recording_minutes, DEFAULT_MAX_RECORDING_MINUTES);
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

    #[test]
    fn load_from_paths_defaults_missing_fields_and_backs_up_corrupt_json() {
        let root = std::env::temp_dir().join(format!("packing-cam-cfg-load-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cfg_dir = root.join("config");
        let data_dir = root.join("data");
        fs::create_dir_all(&cfg_dir).unwrap();
        fs::create_dir_all(&data_dir).unwrap();

        let cfg_path = cfg_dir.join("config.json");
        fs::write(&cfg_path, r#"{"workUrl":"https://cloudapp.eflowsys.com/app"}"#).unwrap();
        let partial = AppConfig::load_from_paths(&cfg_dir, &data_dir);
        assert_eq!(partial.retention_days, 30);
        assert_eq!(partial.video_dir, data_dir.join("videos"));
        assert_eq!(partial.db_file, data_dir.join("packing-cam.db"));
        assert_eq!(partial.work_url, "https://cloudapp.eflowsys.com/app");
        assert_eq!(partial.auto_cleanup_min_free_gb, 0);

        fs::write(&cfg_path, "{broken json").unwrap();
        let recovered = AppConfig::load_from_paths(&cfg_dir, &data_dir);
        assert_eq!(recovered.retention_days, 30);
        assert_eq!(recovered.video_dir, data_dir.join("videos"));
        assert_eq!(
            fs::read_to_string(cfg_dir.join("config.json.bad")).unwrap(),
            "{broken json"
        );
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), "{broken json");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn blocked_prefixes_are_os_specific() {
        let (rel_apps, full_apps) = normalize_for_system_check("D:\\Applications\\PackingCam");
        assert!(!is_blocked_normalized_for_os(&rel_apps, &full_apps, true));
        assert!(is_blocked_normalized_for_os(&rel_apps, &full_apps, false));

        let (rel_lib, full_lib) = normalize_for_system_check("E:\\Library\\clips");
        assert!(!is_blocked_normalized_for_os(&rel_lib, &full_lib, true));
        assert!(is_blocked_normalized_for_os(&rel_lib, &full_lib, false));

        let (rel_win, full_win) = normalize_for_system_check("C:\\Windows\\System32");
        assert!(is_blocked_normalized_for_os(&rel_win, &full_win, true));
    }

    #[test]
    fn validate_github_repo_accepts_owner_repo_and_rejects_invalid_values() {
        assert_eq!(
            validate_github_repo("  Korraphol/Packing-Cam ").unwrap(),
            "Korraphol/Packing-Cam"
        );
        assert_eq!(
            validate_github_repo("org-1/my_repo.releases").unwrap(),
            "org-1/my_repo.releases"
        );
        assert!(validate_github_repo("").is_err());
        assert!(validate_github_repo("https://github.com/a/b").is_err());
        assert!(validate_github_repo("owner").is_err());
        assert!(validate_github_repo("owner/repo/extra").is_err());
        assert!(validate_github_repo("owner/..").is_err());
        assert!(validate_github_repo("-owner/repo").is_err());
        assert!(validate_github_repo("owner/repo name").is_err());
    }

    #[test]
    fn validate_issue_endpoint_enforces_https_and_rejects_local_or_private_hosts() {
        assert_eq!(
            validate_issue_endpoint("https://packing-cam-relay.example.workers.dev/v1/report")
                .unwrap(),
            "https://packing-cam-relay.example.workers.dev/v1/report"
        );
        assert!(validate_issue_endpoint("").is_err());
        assert!(validate_issue_endpoint("http://packing-cam-relay.example.workers.dev/").is_err());
        assert!(validate_issue_endpoint("https://user:pass@relay.example.com/").is_err());
        assert!(validate_issue_endpoint("https://relay.example.com/v1#frag").is_err());
        assert!(validate_issue_endpoint("https://localhost/v1/report").is_err());
        assert!(validate_issue_endpoint("https://sub.localhost/v1/report").is_err());
        assert!(validate_issue_endpoint("https://relay.local/v1/report").is_err());
        assert!(validate_issue_endpoint("https://127.0.0.1/v1/report").is_err());
        assert!(validate_issue_endpoint("https://10.0.0.5/v1/report").is_err());
        assert!(validate_issue_endpoint("https://192.168.1.10/v1/report").is_err());
        assert!(validate_issue_endpoint("https://172.16.0.5/v1/report").is_err());
        assert!(validate_issue_endpoint("https://169.254.169.254/latest").is_err());
        assert!(validate_issue_endpoint("https://[::1]/v1/report").is_err());
        assert!(validate_issue_endpoint("https://[fc00::1]/v1/report").is_err());
        assert!(validate_issue_endpoint("https://[::ffff:127.0.0.1]/v1/report").is_err());
        assert!(validate_issue_endpoint("https://intranet/v1/report").is_err());
        let too_long = format!("https://relay.example.com/{}", "a".repeat(250));
        assert!(validate_issue_endpoint(&too_long).is_err());

        // Test-only loopback helper allows http://127.0.0.1
        assert!(validate_issue_endpoint_inner("http://127.0.0.1:8787/v1/report", true).is_ok());
        assert!(validate_issue_endpoint_inner("http://127.0.0.1:8787/v1/report", false).is_err());
    }

    #[test]
    fn save_to_and_load_from_roundtrip_and_validate_update_repo() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-cfg-rt-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let cfg_path = root.join("config").join("config.json");
        let data_dir = root.join("data");
        fs::create_dir_all(&data_dir).unwrap();

        let mut cfg = AppConfig::load_from(&cfg_path, &data_dir);
        assert!(!cfg.load_degraded);
        assert!(cfg.load_error.is_none());
        cfg.retention_days = 45;
        cfg.auto_cleanup_min_free_gb = 20;
        cfg.update_repo = "Org-1/Packing-Cam".to_string();
        cfg.save_to(&cfg_path).unwrap();

        let loaded = AppConfig::load_from(&cfg_path, &data_dir);
        assert!(!loaded.load_degraded);
        assert!(loaded.load_error.is_none());
        assert_eq!(loaded.retention_days, 45);
        assert_eq!(loaded.auto_cleanup_min_free_gb, 20);
        assert_eq!(loaded.update_repo, "Org-1/Packing-Cam");

        // Invalid updateRepo falls back to default on load.
        fs::write(&cfg_path, r#"{"updateRepo":"https://evil.example/a/b"}"#).unwrap();
        let sanitized = AppConfig::load_from(&cfg_path, &data_dir);
        assert!(!sanitized.load_degraded);
        assert_eq!(sanitized.update_repo, DEFAULT_UPDATE_REPO);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn load_retries_transient_read_error_and_recovers() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-cfg-retry-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let cfg_path = root.join("config.json");
        let data_dir = root.join("data");

        let mut read_attempts = 0u32;
        let cfg = AppConfig::load_from_with_io(
            &cfg_path,
            &data_dir,
            5,
            std::time::Duration::ZERO,
            |_| Ok((false, true, 64)),
            |_| {
                read_attempts += 1;
                if read_attempts < 3 {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "sharing violation",
                    ))
                } else {
                    Ok(br#"{"retentionDays":90,"updateRepo":"MyOrg/MyRepo"}"#.to_vec())
                }
            },
        );
        assert_eq!(read_attempts, 3);
        assert!(!cfg.load_degraded);
        assert!(cfg.load_error.is_none());
        assert_eq!(cfg.retention_days, 90);
        assert_eq!(cfg.update_repo, "MyOrg/MyRepo");
    }

    #[test]
    fn load_degraded_blocks_save_and_preserves_existing_config_file() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-cfg-deg-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let cfg_path = root.join("config.json");
        let data_dir = root.join("data");
        let original = r#"{"retentionDays":180}"#;
        fs::write(&cfg_path, original).unwrap();

        let mut read_attempts = 0u32;
        let mut degraded = AppConfig::load_from_with_io(
            &cfg_path,
            &data_dir,
            4,
            std::time::Duration::ZERO,
            |_| Ok((false, true, original.len() as u64)),
            |_| {
                read_attempts += 1;
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "locked by AV",
                ))
            },
        );
        assert_eq!(read_attempts, 4);
        assert!(degraded.load_degraded);
        assert!(degraded.is_load_degraded());
        assert!(degraded.load_error.is_some());
        assert!(degraded.load_degraded_error().is_some());
        // Must NOT back up as corrupt JSON when read failed.
        assert!(!root.join("config.json.bad").exists());

        degraded.retention_days = 7;
        let err = degraded.save_to(&cfg_path).unwrap_err();
        assert!(err.contains("config.json"));
        // Original file on disk MUST remain untouched!
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), original);

        // Stat error also triggers load_degraded and blocks save.
        let mut stat_attempts = 0u32;
        let stat_degraded = AppConfig::load_from_with_io(
            &cfg_path,
            &data_dir,
            3,
            std::time::Duration::ZERO,
            |_| {
                stat_attempts += 1;
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "stat blocked",
                ))
            },
            |_| unreachable!("read should not be called when stat fails"),
        );
        assert_eq!(stat_attempts, 3);
        assert!(stat_degraded.load_degraded);
        assert!(stat_degraded.is_load_degraded());
        assert!(stat_degraded.load_degraded_error().is_some());
        assert!(stat_degraded.save_to(&cfg_path).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn corrupt_json_is_backed_up_and_not_degraded() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-cfg-bad-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let cfg_path = root.join("config.json");
        let data_dir = root.join("data");
        fs::write(&cfg_path, "{broken").unwrap();

        let mut cfg = AppConfig::load_from(&cfg_path, &data_dir);
        assert!(!cfg.load_degraded);
        assert!(!cfg.is_load_degraded());
        assert!(cfg.load_degraded_error().is_none());
        assert!(root.join("config.json.bad").exists());
        cfg.retention_days = 15;
        cfg.save_to(&cfg_path).unwrap();
        let reloaded = AppConfig::load_from(&cfg_path, &data_dir);
        assert_eq!(reloaded.retention_days, 15);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn video_path_presence_handles_existing_deleted_moved_restored_and_unsafe_paths() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-presence-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let base = root.join("videos");
        let day = base.join("2026-12_December").join("2026-12-04");
        let outside = root.join("outside");
        fs::create_dir_all(&day).unwrap();
        fs::create_dir_all(&outside).unwrap();

        let rel = "2026-12_December/2026-12-04/ORD-1.mp4";
        let clip = base.join(rel);
        fs::write(&clip, b"mp4-bytes").unwrap();

        // Depth-0 legacy clip directly inside base_dir.
        let legacy_rel = "legacy.mp4";
        fs::write(base.join(legacy_rel), b"legacy").unwrap();

        // Directory masquerading as an .mp4 file must be rejected.
        let dir_as_mp4_rel = "2026-12_December/2026-12-04/fake.mp4";
        fs::create_dir_all(base.join(dir_as_mp4_rel)).unwrap();

        let outside_clip = outside.join("secret.mp4");
        fs::write(&outside_clip, b"secret").unwrap();

        let mut checker = VideoPathPresence::new();
        assert!(checker.exists(&base, Path::new(rel)));
        assert!(checker.exists(&base, Path::new(legacy_rel)));
        assert!(checker.exists_for_record("", rel, &base));
        assert!(checker.exists_for_record(&base.to_string_lossy(), rel, &outside));

        // Reject directory masquerading as .mp4, traversal, non-mp4, and missing base_dir.
        assert!(!checker.exists(&base, Path::new(dir_as_mp4_rel)));
        assert!(!checker.exists(&base, Path::new("../outside/secret.mp4")));
        assert!(!checker.exists_for_record(&base.to_string_lossy(), "../outside/secret.mp4", &base));
        assert!(!checker.exists_for_record(&base.to_string_lossy(), "2026-12_December/2026-12-04/note.txt", &base));
        assert!(!checker.exists(&root.join("unplugged-drive"), Path::new(rel)));

        #[cfg(unix)]
        {
            let link_file = day.join("link.mp4");
            std::os::unix::fs::symlink(&outside_clip, &link_file).unwrap();
            assert!(!checker.exists(&base, Path::new("2026-12_December/2026-12-04/link.mp4")));

            let link_dir = base.join("2026-12_December").join("2026-12-05");
            std::os::unix::fs::symlink(&outside, &link_dir).unwrap();
            assert!(!checker.exists(&base, Path::new("2026-12_December/2026-12-05/secret.mp4")));
        }

        // Move clip away -> fresh checker reports false.
        let moved = outside.join("ORD-1.mp4");
        fs::rename(&clip, &moved).unwrap();
        let mut after_move = VideoPathPresence::new();
        assert!(!after_move.exists(&base, Path::new(rel)));

        // Move clip back -> fresh checker reports true again.
        fs::rename(&moved, &clip).unwrap();
        let mut after_restore = VideoPathPresence::new();
        assert!(after_restore.exists(&base, Path::new(rel)));

        // Delete whole day folder -> false.
        fs::remove_dir_all(&day).unwrap();
        let mut after_dir_del = VideoPathPresence::new();
        assert!(!after_dir_del.exists(&base, Path::new(rel)));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn video_quality_and_camera_focus_default_and_sanitize_on_load() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-cfg-qf-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let cfg_path = root.join("config").join("config.json");
        let data_dir = root.join("data");
        fs::create_dir_all(cfg_path.parent().unwrap()).unwrap();
        fs::create_dir_all(&data_dir).unwrap();

        // Missing fields fall back to defaults.
        let defaults = AppConfig::load_from(&cfg_path, &data_dir);
        assert_eq!(defaults.video_quality, "balanced");
        assert_eq!(defaults.camera_focus_mode, "auto");
        assert_eq!(defaults.camera_focus_value, None);

        // Invalid values sanitize cleanly on load.
        fs::write(
            &cfg_path,
            r#"{"videoQuality":"ultra","cameraFocusMode":"fixed","cameraFocusValue":75}"#,
        )
        .unwrap();
        let sanitized = AppConfig::load_from(&cfg_path, &data_dir);
        assert_eq!(sanitized.video_quality, "balanced");
        assert_eq!(sanitized.camera_focus_mode, "auto");
        assert_eq!(sanitized.camera_focus_value, Some(75));

        // Valid values (with whitespace/casing) normalize and roundtrip.
        fs::write(
            &cfg_path,
            r#"{"videoQuality":" HIGH ","cameraFocusMode":" Manual ","cameraFocusValue":120}"#,
        )
        .unwrap();
        let valid = AppConfig::load_from(&cfg_path, &data_dir);
        assert_eq!(valid.video_quality, "high");
        assert_eq!(valid.camera_focus_mode, "manual");
        assert_eq!(valid.camera_focus_value, Some(120));

        // Validation helpers accept only known presets/modes.
        assert_eq!(validate_video_quality(" Compact ").unwrap(), "compact");
        assert_eq!(validate_video_quality("balanced").unwrap(), "balanced");
        assert_eq!(validate_video_quality("HIGH").unwrap(), "high");
        assert!(validate_video_quality("ultra").is_err());

        assert_eq!(validate_camera_focus_mode(" Auto ").unwrap(), "auto");
        assert_eq!(validate_camera_focus_mode("MANUAL").unwrap(), "manual");
        assert!(validate_camera_focus_mode("unsupported").is_err());

        let _ = fs::remove_dir_all(&root);
    }
}

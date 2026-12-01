use crate::config::{rename_with_retry, update_token_path, validate_github_repo};
use crate::integrity::{protect, unprotect};
use crate::media_server::constant_time_eq;
use crate::recorder::compute_file_sha256;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

const ALLOWED_UPDATE_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MAX_CHECKSUMS_BYTES: usize = 64 * 1024;
const MAX_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;
const MAX_UPDATE_TOKEN_BYTES: u64 = 8192;
const MAX_RAW_TOKEN_LEN: usize = 512;
const PROGRESS_THROTTLE: Duration = Duration::from_millis(150);

pub fn releases_api_url(repo: &str) -> Result<String, String> {
    let normalized = validate_github_repo(repo)?;
    Ok(format!(
        "https://api.github.com/repos/{normalized}/releases?per_page=15"
    ))
}

fn clean_token_str(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > MAX_RAW_TOKEN_LEN
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("รูปแบบ GitHub Token ไม่ถูกต้อง (ต้องไม่มีช่องว่างหรืออักขระควบคุม และยาวไม่เกิน 512 ตัวอักษร)".to_string());
    }
    Ok(Some(trimmed.to_string()))
}

pub fn save_update_token_at(path: &Path, token: &str) -> Result<(), String> {
    let Some(clean) = clean_token_str(token)? else {
        return clear_update_token_at(path);
    };

    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err("ไม่สามารถบันทึกไฟล์ Token ลงใน symlink ได้".to_string());
        }
    }

    let protected = protect(clean.as_bytes())?;
    let parent = path
        .parent()
        .ok_or_else(|| "ไม่สามารถระบุโฟลเดอร์เก็บ Token ได้".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("สร้างโฟลเดอร์เก็บ Token ไม่สำเร็จ: {e}"))?;

    let tmp_path = parent.join(format!(
        ".update-token.{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));
    let write_res = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(&protected)?;
        file.sync_all()?;
        drop(file);
        rename_with_retry(&tmp_path, path)?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("บันทึก GitHub Token ไม่สำเร็จ: {err}"));
    }
    Ok(())
}

pub fn clear_update_token_at(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err("ไฟล์ Token เป็น symlink จึงไม่ถูกลบ".to_string());
            }
            fs::remove_file(path).map_err(|e| format!("ลบ GitHub Token ไม่สำเร็จ: {e}"))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("ตรวจสอบไฟล์ GitHub Token ไม่สำเร็จ: {err}")),
    }
}

pub fn load_update_token_at(path: &Path) -> Option<String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::warn!("failed to stat update token file: {err}");
            return None;
        }
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_UPDATE_TOKEN_BYTES {
        tracing::warn!("ignoring invalid update token file");
        return None;
    }
    let stored = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!("failed to read update token file: {err}");
            return None;
        }
    };
    let raw = match unprotect(&stored) {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!("failed to unwrap update token: {err}");
            return None;
        }
    };
    let text = match String::from_utf8(raw) {
        Ok(s) => s,
        Err(_) => {
            tracing::warn!("stored update token is not valid UTF-8");
            return None;
        }
    };
    clean_token_str(&text).ok().flatten()
}

pub fn save_update_token(token: &str) -> Result<(), String> {
    save_update_token_at(&update_token_path(), token)
}

pub fn clear_update_token() -> Result<(), String> {
    clear_update_token_at(&update_token_path())
}

pub fn load_update_token() -> Option<String> {
    if let Ok(env_val) = std::env::var("PACKING_CAM_UPDATE_TOKEN") {
        if let Ok(Some(clean)) = clean_token_str(&env_val) {
            return Some(clean);
        }
    }
    load_update_token_at(&update_token_path())
}

pub fn has_update_token() -> bool {
    load_update_token().is_some()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub published_at: String,
    pub installer_name: String,
    pub installer_size: u64,
    pub installer_kind: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressEvent {
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<u8>,
}

#[derive(Debug, Clone)]
pub struct VerifiedRelease {
    pub info: UpdateCheckResult,
    pub installer_url: String,
    pub installer_api_url: String,
    pub checksums_url: String,
    pub checksums_api_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GithubAsset {
    pub name: String,
    pub size: u64,
    #[serde(default)]
    pub url: String,
    pub browser_download_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GithubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<GithubAsset>,
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

pub fn is_allowed_update_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw.trim()) else {
        return false;
    };
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    ALLOWED_UPDATE_HOSTS.contains(&lower.as_str())
}

pub fn is_safe_installer_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return false;
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.chars().any(|c| c.is_control())
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.ends_with(".exe") || lower.ends_with(".msi")
}

pub fn parse_sha256sums(content: &str, filename: &str) -> Option<String> {
    let target = filename.trim();
    if target.is_empty() {
        return None;
    }
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let Some(hash_raw) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let hash = hash_raw.trim().to_ascii_lowercase();
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let cleaned_name = name_raw.trim().trim_start_matches('*');
        if cleaned_name == target {
            return Some(hash);
        }
    }
    None
}

pub fn select_best_release(
    releases: &[GithubRelease],
    current_version: &str,
    prefer_msi: bool,
) -> Option<VerifiedRelease> {
    let mut best: Option<((u64, u64, u64), VerifiedRelease)> = None;

    for rel in releases {
        if rel.draft || rel.prerelease {
            continue;
        }
        if !rel.tag_name.trim().starts_with('v') {
            continue;
        }
        let Some(ver) = parse_semver(&rel.tag_name) else {
            continue;
        };
        if !is_allowed_update_url(&rel.html_url) {
            continue;
        }

        let checksum_asset = rel.assets.iter().find(|a| {
            a.name.trim() == "SHA256SUMS.txt"
                && a.size > 0
                && a.size <= MAX_CHECKSUMS_BYTES as u64
                && is_allowed_update_url(&a.browser_download_url)
        });
        let Some(checksum_asset) = checksum_asset else {
            continue;
        };

        let nsis_asset = rel.assets.iter().find(|a| {
            is_safe_installer_name(&a.name)
                && a.name.to_ascii_lowercase().ends_with(".exe")
                && a.size > 0
                && a.size <= MAX_INSTALLER_BYTES
                && is_allowed_update_url(&a.browser_download_url)
        });
        let msi_asset = rel.assets.iter().find(|a| {
            is_safe_installer_name(&a.name)
                && a.name.to_ascii_lowercase().ends_with(".msi")
                && a.size > 0
                && a.size <= MAX_INSTALLER_BYTES
                && is_allowed_update_url(&a.browser_download_url)
        });

        let (installer_asset, installer_kind) = if prefer_msi {
            match (msi_asset, nsis_asset) {
                (Some(m), _) => (m, "msi"),
                (None, Some(n)) => (n, "nsis"),
                (None, None) => continue,
            }
        } else {
            match (nsis_asset, msi_asset) {
                (Some(n), _) => (n, "nsis"),
                (None, Some(m)) => (m, "msi"),
                (None, None) => continue,
            }
        };

        let installer_api_url = if is_allowed_update_url(&installer_asset.url) {
            installer_asset.url.clone()
        } else {
            String::new()
        };
        let checksums_api_url = if is_allowed_update_url(&checksum_asset.url) {
            checksum_asset.url.clone()
        } else {
            String::new()
        };

        let latest_version = format!("{}.{}.{}", ver.0, ver.1, ver.2);
        let candidate = VerifiedRelease {
            info: UpdateCheckResult {
                current_version: current_version.trim_start_matches('v').to_string(),
                latest_version: latest_version.clone(),
                update_available: is_newer_version(current_version, &latest_version),
                release_url: rel.html_url.clone(),
                release_notes: rel.body.clone().unwrap_or_default(),
                published_at: rel.published_at.clone().unwrap_or_default(),
                installer_name: installer_asset.name.clone(),
                installer_size: installer_asset.size,
                installer_kind: installer_kind.to_string(),
            },
            installer_url: installer_asset.browser_download_url.clone(),
            installer_api_url,
            checksums_url: checksum_asset.browser_download_url.clone(),
            checksums_api_url,
        };

        if best.as_ref().map(|(b_ver, _)| ver > *b_ver).unwrap_or(true) {
            best = Some((ver, candidate));
        }
    }

    best.map(|(_, rel)| rel)
}

fn build_http_client(timeout: Duration) -> Result<reqwest::Client, String> {
    let redirect = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            attempt.error("มีการ redirect มากเกินไป")
        } else if is_allowed_update_url(attempt.url().as_str()) {
            attempt.follow()
        } else {
            attempt.error("ไม่อนุญาตให้ redirect ไปยังโดเมนภายนอก")
        }
    });

    reqwest::Client::builder()
        .https_only(true)
        .user_agent(format!("PackingCam/{}", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout)
        .redirect(redirect)
        .build()
        .map_err(|e| format!("ไม่สามารถสร้างตัวเชื่อมต่อเครือข่ายสำหรับอัปเดต: {e}"))
}

pub async fn check_latest_release(
    repo: &str,
    token: Option<&str>,
    current_version: &str,
    prefer_msi: bool,
) -> Result<VerifiedRelease, String> {
    let api_url = releases_api_url(repo)?;
    let auth_token = token.map(str::trim).filter(|s| !s.is_empty());
    let client = build_http_client(Duration::from_secs(20))?;

    let mut req = client
        .get(&api_url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(tok) = auth_token {
        req = req.bearer_auth(tok);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("ไม่สามารถเชื่อมต่อ GitHub Releases เพื่อตรวจอัปเดต: {e}"))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            404 => {
                if auth_token.is_none() {
                    format!(
                        "ไม่พบ GitHub Releases สำหรับ {repo} (HTTP 404) — หาก repository เป็นแบบ Private กรุณาตั้งค่า GitHub Token (สิทธิ์อ่าน Releases) หรือระบุ public releases repository ในหน้าตั้งค่าอัปเดต"
                    )
                } else {
                    format!(
                        "ไม่พบ GitHub Releases สำหรับ {repo} (HTTP 404) — ตรวจสอบชื่อ repository และสิทธิ์ Contents: Read ของ Token"
                    )
                }
            }
            401 | 403 => format!(
                "GitHub ปฏิเสธการเข้าถึง (HTTP {status}) — ตรวจสอบความถูกต้อง/วันหมดอายุของ GitHub Token หรือโควตา API"
            ),
            _ => format!("GitHub Releases ตอบกลับสถานะผิดพลาด ({status})"),
        });
    }

    let releases: Vec<GithubRelease> = resp
        .json()
        .await
        .map_err(|e| format!("อ่านข้อมูลเวอร์ชันจาก GitHub ไม่สำเร็จ: {e}"))?;

    select_best_release(&releases, current_version, prefer_msi).ok_or_else(|| {
        "ไม่พบเวอร์ชันที่มีตัวติดตั้งและ SHA256SUMS.txt ที่รองรับบน GitHub Releases".to_string()
    })
}

fn cleanup_old_updates(dest_dir: &Path) {
    let Ok(entries) = fs::read_dir(dest_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if meta.is_file() {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

struct TempUpdateGuard(Option<PathBuf>);
impl Drop for TempUpdateGuard {
    fn drop(&mut self) {
        if let Some(ref p) = self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

fn build_asset_request(
    client: &reqwest::Client,
    browser_url: &str,
    api_url: &str,
    auth_token: Option<&str>,
) -> Result<reqwest::RequestBuilder, String> {
    if let Some(tok) = auth_token {
        if !api_url.is_empty() {
            if !is_allowed_update_url(api_url) {
                return Err("URL สำหรับดาวน์โหลดอัปเดตไม่อยู่ในรายการที่อนุญาต".to_string());
            }
            return Ok(client
                .get(api_url)
                .header(reqwest::header::ACCEPT, "application/octet-stream")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .bearer_auth(tok));
        }
    }
    if !is_allowed_update_url(browser_url) {
        return Err("URL สำหรับดาวน์โหลดอัปเดตไม่อยู่ในรายการที่อนุญาต".to_string());
    }
    Ok(client.get(browser_url))
}

pub async fn download_verified_installer<F>(
    release: &VerifiedRelease,
    token: Option<&str>,
    dest_dir: &Path,
    mut on_progress: F,
) -> Result<(PathBuf, String), String>
where
    F: FnMut(UpdateProgressEvent),
{
    let auth_token = token.map(str::trim).filter(|s| !s.is_empty());
    if !is_safe_installer_name(&release.info.installer_name) {
        return Err("ชื่อไฟล์ตัวติดตั้งไม่ปลอดภัย".to_string());
    }

    on_progress(UpdateProgressEvent {
        stage: "checksum".to_string(),
        downloaded_bytes: 0,
        total_bytes: None,
        percent: None,
    });

    let client = build_http_client(Duration::from_secs(300))?;
    let sums_resp = build_asset_request(
        &client,
        &release.checksums_url,
        &release.checksums_api_url,
        auth_token,
    )?
    .send()
    .await
    .map_err(|e| format!("ดาวน์โหลด SHA256SUMS.txt ไม่สำเร็จ: {e}"))?;
    if !sums_resp.status().is_success() {
        return Err(format!(
            "ดาวน์โหลด SHA256SUMS.txt ไม่สำเร็จ (HTTP {})",
            sums_resp.status()
        ));
    }
    let sums_bytes = sums_resp
        .bytes()
        .await
        .map_err(|e| format!("อ่าน SHA256SUMS.txt ไม่สำเร็จ: {e}"))?;
    if sums_bytes.len() > MAX_CHECKSUMS_BYTES {
        return Err("ไฟล์ SHA256SUMS.txt มีขนาดใหญ่เกินกำหนด".to_string());
    }
    let sums_text = String::from_utf8_lossy(&sums_bytes);
    let expected_sha = parse_sha256sums(&sums_text, &release.info.installer_name).ok_or_else(|| {
        format!(
            "ไม่พบค่า SHA-256 ของ {} ใน SHA256SUMS.txt",
            release.info.installer_name
        )
    })?;

    tokio::fs::create_dir_all(dest_dir)
        .await
        .map_err(|e| format!("สร้างโฟลเดอร์ดาวน์โหลดอัปเดตไม่สำเร็จ: {e}"))?;
    let cleanup_dir = dest_dir.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || cleanup_old_updates(&cleanup_dir)).await;

    let tmp_path = dest_dir.join(format!(
        ".pcam-update-{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));
    let mut guard = TempUpdateGuard(Some(tmp_path.clone()));
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)
        .await
        .map_err(|e| format!("สร้างไฟล์ชั่วคราวสำหรับอัปเดตไม่สำเร็จ: {e}"))?;

    let mut resp = build_asset_request(
        &client,
        &release.installer_url,
        &release.installer_api_url,
        auth_token,
    )?
    .send()
    .await
    .map_err(|e| format!("ดาวน์โหลดตัวติดตั้งไม่สำเร็จ: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "ดาวน์โหลดตัวติดตั้งไม่สำเร็จ (HTTP {})",
            resp.status()
        ));
    }

    let total_bytes = resp
        .content_length()
        .or((release.info.installer_size > 0).then_some(release.info.installer_size));
    if let Some(total) = total_bytes {
        if total > MAX_INSTALLER_BYTES {
            return Err("ขนาดตัวติดตั้งเกินขีดจำกัดที่อนุญาต".to_string());
        }
    }

    on_progress(UpdateProgressEvent {
        stage: "downloading".to_string(),
        downloaded_bytes: 0,
        total_bytes,
        percent: Some(0),
    });

    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now();

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("ดาวน์โหลดตัวติดตั้งขาดช่วง: {e}"))?
    {
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > MAX_INSTALLER_BYTES {
            return Err("ขนาดตัวติดตั้งเกินขีดจำกัดที่อนุญาต".to_string());
        }
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("เขียนไฟล์ตัวติดตั้งไม่สำเร็จ: {e}"))?;

        if last_emit.elapsed() >= PROGRESS_THROTTLE {
            let percent = total_bytes
                .filter(|&t| t > 0)
                .map(|t| ((downloaded.saturating_mul(100)) / t).min(100) as u8);
            on_progress(UpdateProgressEvent {
                stage: "downloading".to_string(),
                downloaded_bytes: downloaded,
                total_bytes,
                percent,
            });
            last_emit = Instant::now();
        }
    }

    file.flush()
        .await
        .map_err(|e| format!("เขียนไฟล์ตัวติดตั้งไม่สำเร็จ: {e}"))?;
    file.sync_all()
        .await
        .map_err(|e| format!("บันทึกไฟล์ตัวติดตั้งลงดิสก์ไม่สำเร็จ: {e}"))?;
    drop(file);

    on_progress(UpdateProgressEvent {
        stage: "verifying".to_string(),
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.or(Some(downloaded)),
        percent: Some(100),
    });

    let verify_path = tmp_path.clone();
    let actual_sha = tokio::task::spawn_blocking(move || compute_file_sha256(&verify_path))
        .await
        .map_err(|e| format!("ตรวจสอบค่า SHA-256 ของตัวติดตั้งไม่สำเร็จ: {e}"))??
        .to_ascii_lowercase();
    if !constant_time_eq(&actual_sha, &expected_sha) {
        return Err(
            "ค่า SHA-256 ของตัวติดตั้งไม่ตรงกับ SHA256SUMS.txt — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                .to_string(),
        );
    }

    let final_path = dest_dir.join(&release.info.installer_name);
    let rename_src = tmp_path.clone();
    let rename_dst = final_path.clone();
    tokio::task::spawn_blocking(move || rename_with_retry(&rename_src, &rename_dst))
        .await
        .map_err(|e| format!("จัดเตรียมไฟล์ตัวติดตั้งไม่สำเร็จ: {e}"))?
        .map_err(|e| format!("จัดเตรียมไฟล์ตัวติดตั้งไม่สำเร็จ: {e}"))?;
    guard.0 = None;

    Ok((final_path, actual_sha))
}

#[cfg(target_os = "windows")]
pub fn spawn_update_installer(path: &Path, installer_kind: &str) -> Result<(), String> {
    use crate::uninstall::win_shell::{
        is_dir_writable, launch_with_elevation_fallback, msiexec_executable,
    };

    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("ไม่พบไฟล์ตัวติดตั้งที่ดาวน์โหลดไว้: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("ไฟล์ตัวติดตั้งไม่ถูกต้อง".to_string());
    }
    let canon = fs::canonicalize(path)
        .map_err(|e| format!("ไม่สามารถยืนยันตำแหน่งตัวติดตั้ง: {e}"))?;
    let display = canon.to_string_lossy();
    let clean_path = display.strip_prefix("\\\\?\\").unwrap_or(&display);

    let (exe_str, params_str, prefer_runas) = if installer_kind == "msi" {
        (
            msiexec_executable(),
            format!("/i \"{clean_path}\" /passive"),
            false,
        )
    } else {
        let prefer_runas = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(is_dir_writable))
            .map(|writable| !writable)
            .unwrap_or(false);
        (
            clean_path.to_string(),
            "/P /UPDATE /R".to_string(),
            prefer_runas,
        )
    };

    launch_with_elevation_fallback(
        prefer_runas,
        &exe_str,
        Some(&params_str),
        "เปิดตัวติดตั้งอัปเดต",
        "ยกเลิกการอัปเดต (ไม่ได้ยืนยันสิทธิ์ผู้ดูแลระบบ UAC)",
    )
}

#[cfg(not(target_os = "windows"))]
pub fn spawn_update_installer(_path: &Path, _installer_kind: &str) -> Result<(), String> {
    Err("การติดตั้งอัปเดตอัตโนมัติรองรับบน Windows 64-bit เท่านั้น (ดาวน์โหลดและตรวจ SHA-256 เรียบร้อยแล้ว)".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_release(
        tag: &str,
        draft: bool,
        prerelease: bool,
        assets: Vec<(&str, u64)>,
    ) -> GithubRelease {
        GithubRelease {
            tag_name: tag.to_string(),
            draft,
            prerelease,
            html_url: format!("https://github.com/Korraphol/Packing-Cam/releases/tag/{tag}"),
            body: Some(format!("Notes for {tag}")),
            published_at: Some("2026-12-01T12:00:00Z".to_string()),
            assets: assets
                .into_iter()
                .enumerate()
                .map(|(idx, (name, size))| GithubAsset {
                    name: name.to_string(),
                    size,
                    url: format!(
                        "https://api.github.com/repos/Korraphol/Packing-Cam/releases/assets/{idx}"
                    ),
                    browser_download_url: format!(
                        "https://github.com/Korraphol/Packing-Cam/releases/download/{tag}/{name}"
                    ),
                })
                .collect(),
        }
    }

    #[test]
    fn parse_semver_and_is_newer_version_handle_tags_and_non_semver() {
        assert_eq!(parse_semver("v1.0.13"), Some((1, 0, 13)));
        assert_eq!(parse_semver("1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver("deps-ffmpeg-8.1.3"), None);
        assert_eq!(parse_semver("v1.0.13-rc1"), None);

        assert!(is_newer_version("1.0.12", "v1.0.13"));
        assert!(is_newer_version("1.0.12", "1.1.0"));
        assert!(!is_newer_version("1.0.13", "v1.0.13"));
        assert!(!is_newer_version("1.0.13", "v1.0.12"));
    }

    #[test]
    fn allowed_urls_and_installer_names_reject_unsafe_inputs() {
        assert!(is_allowed_update_url(
            "https://github.com/Korraphol/Packing-Cam/releases"
        ));
        assert!(is_allowed_update_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(!is_allowed_update_url("http://github.com/a/b"));
        assert!(!is_allowed_update_url("https://evil.example/setup.exe"));
        assert!(!is_allowed_update_url(
            "https://user:pass@github.com/Korraphol/Packing-Cam"
        ));

        assert!(is_safe_installer_name("Packing.Cam_1.0.14_x64-setup.exe"));
        assert!(is_safe_installer_name("Packing.Cam_1.0.14_x64_en-US.msi"));
        assert!(!is_safe_installer_name("../setup.exe"));
        assert!(!is_safe_installer_name("dir/setup.exe"));
        assert!(!is_safe_installer_name("setup.bat"));
    }

    #[test]
    fn parse_sha256sums_matches_exact_filename() {
        let hash_exe = "a".repeat(64);
        let hash_msi = "b".repeat(64);
        let text = format!(
            "{hash_exe}  Packing.Cam_1.0.14_x64-setup.exe\n{hash_msi} *Packing.Cam_1.0.14_x64_en-US.msi\n"
        );
        assert_eq!(
            parse_sha256sums(&text, "Packing.Cam_1.0.14_x64-setup.exe"),
            Some(hash_exe)
        );
        assert_eq!(
            parse_sha256sums(&text, "Packing.Cam_1.0.14_x64_en-US.msi"),
            Some(hash_msi)
        );
        assert_eq!(parse_sha256sums(&text, "other.exe"), None);
    }

    #[test]
    fn select_best_release_skips_non_semver_drafts_and_picks_preferred_installer() {
        let releases = vec![
            fake_release(
                "deps-ffmpeg-8.1.3",
                false,
                false,
                vec![("ffmpeg.zip", 1000)],
            ),
            fake_release(
                "v1.0.99",
                true,
                false,
                vec![
                    ("Packing.Cam_1.0.99_x64-setup.exe", 1000),
                    ("SHA256SUMS.txt", 128),
                ],
            ),
            fake_release(
                "v1.0.15",
                false,
                false,
                vec![("Packing.Cam_1.0.15_x64-setup.exe", 1000)], // missing SHA256SUMS.txt
            ),
            fake_release(
                "v1.0.14",
                false,
                false,
                vec![
                    ("Packing.Cam_1.0.14_x64-setup.exe", 50_000_000),
                    ("Packing.Cam_1.0.14_x64_en-US.msi", 52_000_000),
                    ("SHA256SUMS.txt", 256),
                ],
            ),
        ];

        let nsis = select_best_release(&releases, "1.0.13", false).unwrap();
        assert_eq!(nsis.info.latest_version, "1.0.14");
        assert!(nsis.info.update_available);
        assert_eq!(nsis.info.installer_kind, "nsis");
        assert_eq!(nsis.info.installer_name, "Packing.Cam_1.0.14_x64-setup.exe");
        assert!(nsis
            .installer_api_url
            .starts_with("https://api.github.com/repos/Korraphol/Packing-Cam/releases/assets/"));
        assert!(nsis
            .checksums_api_url
            .starts_with("https://api.github.com/repos/Korraphol/Packing-Cam/releases/assets/"));

        let msi = select_best_release(&releases, "1.0.14", true).unwrap();
        assert_eq!(msi.info.latest_version, "1.0.14");
        assert!(!msi.info.update_available);
        assert_eq!(msi.info.installer_kind, "msi");
        assert_eq!(msi.info.installer_name, "Packing.Cam_1.0.14_x64_en-US.msi");
    }

    #[test]
    fn releases_api_url_validates_repo_and_builds_endpoint() {
        assert_eq!(
            releases_api_url("Korraphol/Packing-Cam").unwrap(),
            "https://api.github.com/repos/Korraphol/Packing-Cam/releases?per_page=15"
        );
        assert!(releases_api_url("invalid-repo").is_err());
    }

    #[test]
    fn update_token_save_load_clear_round_trip_and_rejects_bad_inputs() {
        let dir = std::env::temp_dir().join(format!("packing-cam-utok-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let token_path = dir.join("update-token.bin");

        assert_eq!(load_update_token_at(&token_path), None);
        assert!(save_update_token_at(&token_path, "token with spaces").is_err());

        save_update_token_at(&token_path, "  github_pat_test_12345  ").unwrap();
        assert_eq!(
            load_update_token_at(&token_path).as_deref(),
            Some("github_pat_test_12345")
        );

        save_update_token_at(&token_path, "   ").unwrap();
        assert_eq!(load_update_token_at(&token_path), None);

        save_update_token_at(&token_path, "ghp_another_token").unwrap();
        assert!(load_update_token_at(&token_path).is_some());
        clear_update_token_at(&token_path).unwrap();
        assert_eq!(load_update_token_at(&token_path), None);

        #[cfg(unix)]
        {
            let target = dir.join("target.bin");
            fs::write(&target, b"ghp_target").unwrap();
            let link = dir.join("link.bin");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            assert!(save_update_token_at(&link, "ghp_new").is_err());
            assert_eq!(load_update_token_at(&link), None);
            assert!(clear_update_token_at(&link).is_err());
        }

        let _ = fs::remove_dir_all(&dir);
    }
}

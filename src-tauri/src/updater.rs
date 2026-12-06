use crate::config::{rename_with_retry, update_token_path, validate_github_repo};
use crate::integrity::{protect, unprotect};
use crate::media_server::constant_time_eq;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

const ALLOWED_UPDATE_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MAX_RELEASES_JSON_BYTES: usize = 2 * 1024 * 1024;
const MAX_CHECKSUMS_BYTES: usize = 64 * 1024;
const MAX_SIGNATURE_BYTES: usize = 4096;
const MANIFEST_SIGNING_DOMAIN: &[u8] = b"packing-cam-release-v1\n";
const MAX_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;
const MAX_UPDATE_TOKEN_BYTES: u64 = 8192;
const MAX_RAW_TOKEN_LEN: usize = 512;
const PROGRESS_THROTTLE: Duration = Duration::from_millis(150);

pub const IN_APP_UPDATE_DISABLED_ERR: &str =
    "ปิดการติดตั้งอัปเดตในโปรแกรมชั่วคราว เนื่องจากเวอร์ชันนี้ยังไม่ได้ผูกกุญแจหรือใบรับรองผู้เผยแพร่ — กรุณาดาวน์โหลดจากหน้า GitHub Release โดยตรง";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinnedThumbprint {
    /// 40 lowercase hex characters (SHA-1 certificate thumbprint).
    Sha1(String),
    /// 64 lowercase hex characters (SHA-256 certificate thumbprint).
    Sha256(String),
}

/// Normalizes and validates a certificate thumbprint string.
/// Strips ASCII whitespace, colons, and hyphens, lowercases hex digits, and accepts
/// only 40-char (SHA-1) or 64-char (SHA-256) hex thumbprints.
pub fn parse_pinned_thumbprint(raw: &str) -> Option<PinnedThumbprint> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != ':' && *c != '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if !cleaned.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match cleaned.len() {
        40 => Some(PinnedThumbprint::Sha1(cleaned)),
        64 => Some(PinnedThumbprint::Sha256(cleaned)),
        _ => None,
    }
}

/// Returns the compile-time pinned signer certificate thumbprint if configured
/// via `PACKING_CAM_SIGNER_THUMBPRINT` and valid.
pub fn pinned_signer_thumbprint() -> Option<PinnedThumbprint> {
    option_env!("PACKING_CAM_SIGNER_THUMBPRINT").and_then(parse_pinned_thumbprint)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_hex_exact<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let bytes = hex.as_bytes();
    if bytes.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (i, &[b0, b1]) in bytes.as_chunks::<2>().0.iter().enumerate() {
        let hi = hex_nibble(b0)?;
        let lo = hex_nibble(b1)?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

/// Parses a 32-byte raw Ed25519 public key encoded as 64 hex characters
/// (stripping ASCII whitespace and colons, normalizing lowercase) and rejects
/// weak/small-order keys.
pub fn parse_ed25519_public_key(raw: &str) -> Option<ed25519_dalek::VerifyingKey> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != ':')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if cleaned.len() != 64 || !cleaned.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let bytes: [u8; 32] = decode_hex_exact(&cleaned)?;
    let vk = ed25519_dalek::VerifyingKey::from_bytes(&bytes).ok()?;
    if vk.is_weak() {
        return None;
    }
    Some(vk)
}

/// Parses one or more comma/semicolon-separated Ed25519 public keys encoded as
/// 64 hex characters each, ignoring invalid/weak keys and deduplicating while
/// preserving order.
pub fn parse_ed25519_public_keys(raw: &str) -> Vec<ed25519_dalek::VerifyingKey> {
    let mut keys = Vec::new();
    for segment in raw.split([',', ';']) {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(vk) = parse_ed25519_public_key(trimmed) {
            if !keys.iter().any(|existing: &ed25519_dalek::VerifyingKey| existing.as_bytes() == vk.as_bytes()) {
                keys.push(vk);
            }
        }
    }
    keys
}

/// Collects deduplicated Ed25519 verifying keys from optional primary and backup
/// configuration strings (each accepting comma/semicolon-separated hex keys).
pub fn collect_pinned_update_public_keys(
    primary: Option<&str>,
    backup: Option<&str>,
) -> Vec<ed25519_dalek::VerifyingKey> {
    let mut keys = Vec::new();
    for source in [primary, backup].into_iter().flatten() {
        for vk in parse_ed25519_public_keys(source) {
            if !keys.iter().any(|existing: &ed25519_dalek::VerifyingKey| existing.as_bytes() == vk.as_bytes()) {
                keys.push(vk);
            }
        }
    }
    keys
}

/// Returns all compile-time pinned Ed25519 release manifest public keys from
/// `PACKING_CAM_UPDATE_PUBLIC_KEY` (comma/semicolon-separated) and optional
/// `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY`.
pub fn pinned_update_public_keys() -> Vec<ed25519_dalek::VerifyingKey> {
    collect_pinned_update_public_keys(
        option_env!("PACKING_CAM_UPDATE_PUBLIC_KEY"),
        option_env!("PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY"),
    )
}

/// Returns the primary compile-time pinned Ed25519 release manifest public key
/// if at least one valid key was configured.
pub fn pinned_update_public_key() -> Option<ed25519_dalek::VerifyingKey> {
    pinned_update_public_keys().into_iter().next()
}

#[derive(Debug, Clone)]
pub struct UpdateTrustPolicy {
    pub ed25519_keys: Vec<ed25519_dalek::VerifyingKey>,
    pub authenticode_thumbprint: Option<PinnedThumbprint>,
}

/// Returns the active compile-time trust policy if at least one verification
/// anchor (Ed25519 manifest key or Authenticode thumbprint) is pinned.
pub fn current_update_trust_policy() -> Option<UpdateTrustPolicy> {
    let ed25519_keys = pinned_update_public_keys();
    let authenticode_thumbprint = pinned_signer_thumbprint();
    if ed25519_keys.is_empty() && authenticode_thumbprint.is_none() {
        None
    } else {
        Some(UpdateTrustPolicy {
            ed25519_keys,
            authenticode_thumbprint,
        })
    }
}

/// In-app update installation is enabled ONLY when at least one valid trust
/// anchor (Ed25519 public key or Authenticode thumbprint) was compiled in.
pub fn in_app_update_enabled() -> bool {
    current_update_trust_policy().is_some()
}

pub fn require_update_trust_policy() -> Result<UpdateTrustPolicy, String> {
    current_update_trust_policy().ok_or_else(|| IN_APP_UPDATE_DISABLED_ERR.to_string())
}

pub fn require_pinned_signer_thumbprint() -> Result<PinnedThumbprint, String> {
    pinned_signer_thumbprint().ok_or_else(|| IN_APP_UPDATE_DISABLED_ERR.to_string())
}

/// Builds the canonical Ed25519 signing payload for `SHA256SUMS.txt`:
/// `b"packing-cam-release-v1\nversion=<semver>\n" + sums_bytes`.
pub fn build_manifest_signing_payload(version: &str, sums_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (major, minor, patch) = parse_semver(version)
        .ok_or_else(|| format!("เลขเวอร์ชันไม่ถูกต้องสำหรับการตรวจสอบลายเซ็น: {version}"))?;
    let header = format!("version={major}.{minor}.{patch}\n");
    let mut payload =
        Vec::with_capacity(MANIFEST_SIGNING_DOMAIN.len() + header.len() + sums_bytes.len());
    payload.extend_from_slice(MANIFEST_SIGNING_DOMAIN);
    payload.extend_from_slice(header.as_bytes());
    payload.extend_from_slice(sums_bytes);
    Ok(payload)
}

/// Parses a 64-byte raw Ed25519 signature encoded as 128 lowercase hex
/// characters with optional surrounding ASCII whitespace/newline.
pub fn parse_ed25519_signature_hex(raw: &str) -> Option<ed25519_dalek::Signature> {
    let trimmed = raw.trim();
    if trimmed.len() != 128
        || !trimmed
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    let bytes: [u8; 64] = decode_hex_exact(trimmed)?;
    Some(ed25519_dalek::Signature::from_bytes(&bytes))
}

/// Verifies `SHA256SUMS.txt` against `SHA256SUMS.txt.sig` using strict Ed25519
/// verification and the canonical `packing-cam-release-v1` payload, accepting a
/// valid signature from ANY key in `verifying_keys`.
pub fn verify_manifest_signature_any(
    verifying_keys: &[ed25519_dalek::VerifyingKey],
    version: &str,
    sums_bytes: &[u8],
    sig_bytes: &[u8],
) -> Result<(), String> {
    if verifying_keys.is_empty() {
        return Err(IN_APP_UPDATE_DISABLED_ERR.to_string());
    }
    if sig_bytes.len() > MAX_SIGNATURE_BYTES {
        return Err("ไฟล์ลายเซ็น SHA256SUMS.txt.sig มีขนาดใหญ่เกินกำหนด".to_string());
    }
    let sig_str = std::str::from_utf8(sig_bytes)
        .map_err(|_| "ไฟล์ลายเซ็น SHA256SUMS.txt.sig ไม่ใช่ UTF-8 ที่ถูกต้อง".to_string())?;
    let sig = parse_ed25519_signature_hex(sig_str).ok_or_else(|| {
        "รูปแบบลายเซ็น SHA256SUMS.txt.sig ไม่ถูกต้อง — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
            .to_string()
    })?;
    let payload = build_manifest_signing_payload(version, sums_bytes)?;
    if verifying_keys
        .iter()
        .any(|vk| vk.verify_strict(&payload, &sig).is_ok())
    {
        Ok(())
    } else {
        Err(
            "ลายเซ็นดิจิทัลของ SHA256SUMS.txt ไม่ถูกต้อง — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                .to_string(),
        )
    }
}

/// Verifies `SHA256SUMS.txt` against `SHA256SUMS.txt.sig` using strict Ed25519
/// verification and the canonical `packing-cam-release-v1` payload.
pub fn verify_manifest_signature(
    verifying_key: &ed25519_dalek::VerifyingKey,
    version: &str,
    sums_bytes: &[u8],
    sig_bytes: &[u8],
) -> Result<(), String> {
    verify_manifest_signature_any(
        std::slice::from_ref(verifying_key),
        version,
        sums_bytes,
        sig_bytes,
    )
}

/// Pure verification helper comparing an extracted signer certificate thumbprint
/// against the pinned thumbprint in constant time.
pub fn verify_thumbprint_match(
    pinned: Option<&PinnedThumbprint>,
    actual_sha1: Option<&str>,
    actual_sha256: Option<&str>,
) -> Result<(), String> {
    let Some(expected) = pinned else {
        return Err(IN_APP_UPDATE_DISABLED_ERR.to_string());
    };
    match expected {
        PinnedThumbprint::Sha1(expected_hex) => {
            let Some(PinnedThumbprint::Sha1(actual_hex)) =
                actual_sha1.and_then(parse_pinned_thumbprint)
            else {
                return Err(
                    "ไม่สามารถอ่านค่า thumbprint (SHA-1) ของใบรับรองผู้เผยแพร่ได้ — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                        .to_string(),
                );
            };
            if constant_time_eq(&actual_hex, expected_hex) {
                Ok(())
            } else {
                Err(
                    "ใบรับรองผู้เผยแพร่ของตัวติดตั้งไม่ตรงกับที่กำหนดไว้ (SHA-1) — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                        .to_string(),
                )
            }
        }
        PinnedThumbprint::Sha256(expected_hex) => {
            let Some(PinnedThumbprint::Sha256(actual_hex)) =
                actual_sha256.and_then(parse_pinned_thumbprint)
            else {
                return Err(
                    "ไม่สามารถอ่านค่า thumbprint (SHA-256) ของใบรับรองผู้เผยแพร่ได้ — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                        .to_string(),
                );
            };
            if constant_time_eq(&actual_hex, expected_hex) {
                Ok(())
            } else {
                Err(
                    "ใบรับรองผู้เผยแพร่ของตัวติดตั้งไม่ตรงกับที่กำหนดไว้ (SHA-256) — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                        .to_string(),
                )
            }
        }
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn bytes_to_lower_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Ensures an installer kind (`nsis` or `msi`) matches the currently installed
/// distribution type so NSIS and MSI installations are never mixed (R37), and
/// refuses unknown installation methods instead of falling back to NSIS (T40).
pub fn ensure_matching_installer_kind(
    uninstall_method: &str,
    installer_kind: &str,
) -> Result<(), String> {
    match (uninstall_method, installer_kind) {
        ("nsis", "nsis") | ("msi", "msi") => Ok(()),
        ("nsis", _) => Err(
            "ไม่อนุญาตให้ติดตั้งตัวติดตั้งแบบ MSI ทับโปรแกรมที่ติดตั้งแบบ NSIS — เพื่อป้องกันการติดตั้งซ้ำซ้อน"
                .to_string(),
        ),
        ("msi", _) => Err(
            "ไม่อนุญาตให้ติดตั้งตัวติดตั้งแบบ NSIS ทับโปรแกรมที่ติดตั้งแบบ MSI — เพื่อป้องกันการติดตั้งซ้ำซ้อน"
                .to_string(),
        ),
        _ => Err(
            "ไม่สามารถระบุรูปแบบการติดตั้งปัจจุบันของโปรแกรม (NSIS หรือ MSI) ได้ — ปฏิเสธการติดตั้งอัปเดตอัตโนมัติเพื่อป้องกันการติดตั้งซ้ำซ้อน"
                .to_string(),
        ),
    }
}

pub fn releases_api_url(repo: &str) -> Result<String, String> {
    let normalized = validate_github_repo(repo)?;
    Ok(format!(
        "https://api.github.com/repos/{normalized}/releases?per_page=15"
    ))
}

pub(crate) fn clean_token_str(raw: &str) -> Result<Option<String>, String> {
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
    let label = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("token");
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::warn!("failed to stat token file {label}: {err}");
            return None;
        }
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_UPDATE_TOKEN_BYTES {
        tracing::warn!("ignoring invalid token file {label}");
        return None;
    }
    let stored = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!("failed to read token file {label}: {err}");
            return None;
        }
    };
    let raw = match unprotect(&stored) {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!("failed to unwrap token file {label}: {err}");
            return None;
        }
    };
    let text = match String::from_utf8(raw) {
        Ok(s) => s,
        Err(_) => {
            tracing::warn!("stored token in {label} is not valid UTF-8");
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
    pub in_app_update_enabled: bool,
    pub update_repo_read_only: bool,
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
    pub checksums_sig_url: Option<String>,
    pub checksums_sig_api_url: Option<String>,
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

fn normalize_release_asset_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut in_ws = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_whitespace() {
            if !in_ws {
                out.push('.');
                in_ws = true;
            }
        } else {
            out.push(ch);
            in_ws = false;
        }
    }
    out
}

pub fn parse_sha256sums(content: &str, filename: &str) -> Option<String> {
    let target = filename.trim();
    if target.is_empty() {
        return None;
    }
    let normalized_target = normalize_release_asset_name(target);
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);

    let mut exact_match: Option<String> = None;
    let mut exact_conflict = false;
    let mut normalized_match: Option<String> = None;
    let mut normalized_conflict = false;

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
        if cleaned_name.is_empty() {
            continue;
        }
        if cleaned_name == target {
            match &exact_match {
                Some(prev) if prev != &hash => exact_conflict = true,
                None => exact_match = Some(hash.clone()),
                _ => {}
            }
        }
        if normalize_release_asset_name(cleaned_name) == normalized_target {
            match &normalized_match {
                Some(prev) if prev != &hash => normalized_conflict = true,
                None => normalized_match = Some(hash),
                _ => {}
            }
        }
    }

    if exact_conflict {
        return None;
    }
    if exact_match.is_some() {
        return exact_match;
    }
    if normalized_conflict {
        return None;
    }
    normalized_match
}

struct CandidateRelease<'a> {
    version: (u64, u64, u64),
    release: &'a GithubRelease,
    checksum_asset: &'a GithubAsset,
    checksum_sig_asset: Option<&'a GithubAsset>,
    nsis_asset: Option<&'a GithubAsset>,
    msi_asset: Option<&'a GithubAsset>,
}

pub fn select_best_release_for_method(
    releases: &[GithubRelease],
    current_version: &str,
    uninstall_method: &str,
) -> Result<VerifiedRelease, String> {
    let mut best: Option<CandidateRelease<'_>> = None;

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
        let checksum_sig_asset = rel.assets.iter().find(|a| {
            a.name.trim() == "SHA256SUMS.txt.sig"
                && a.size > 0
                && a.size <= MAX_SIGNATURE_BYTES as u64
                && is_allowed_update_url(&a.browser_download_url)
        });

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

        if nsis_asset.is_none() && msi_asset.is_none() {
            continue;
        }

        if best.as_ref().map(|b| ver > b.version).unwrap_or(true) {
            best = Some(CandidateRelease {
                version: ver,
                release: rel,
                checksum_asset,
                checksum_sig_asset,
                nsis_asset,
                msi_asset,
            });
        }
    }

    let Some(CandidateRelease {
        version: ver,
        release: rel,
        checksum_asset,
        checksum_sig_asset,
        nsis_asset,
        msi_asset,
    }) = best
    else {
        return Err(
            "ไม่พบเวอร์ชันที่มีตัวติดตั้งและ SHA256SUMS.txt ที่รองรับบน GitHub Releases".to_string(),
        );
    };

    let latest_version = format!("{}.{}.{}", ver.0, ver.1, ver.2);
    let (installer_asset, installer_kind) = match uninstall_method {
        "msi" => match msi_asset {
            Some(m) => (m, "msi"),
            None => {
                return Err(format!(
                    "เวอร์ชัน v{latest_version} ไม่มีตัวติดตั้งแบบ MSI ที่ตรงกับการติดตั้งปัจจุบัน — ไม่อนุญาตให้สลับไปใช้ตัวติดตั้ง NSIS เพื่อป้องกันการติดตั้งซ้ำซ้อน"
                ));
            }
        },
        "nsis" => match nsis_asset {
            Some(n) => (n, "nsis"),
            None => {
                return Err(format!(
                    "เวอร์ชัน v{latest_version} ไม่มีตัวติดตั้งแบบ NSIS (.exe) ที่ตรงกับการติดตั้งปัจจุบัน — ไม่อนุญาตให้สลับไปใช้ตัวติดตั้ง MSI เพื่อป้องกันการติดตั้งซ้ำซ้อน"
                ));
            }
        },
        _ => {
            return Err(
                "ไม่สามารถระบุรูปแบบการติดตั้งปัจจุบันของโปรแกรม (NSIS หรือ MSI) ได้ — ปฏิเสธการติดตั้งอัปเดตอัตโนมัติเพื่อป้องกันการติดตั้งซ้ำซ้อน"
                    .to_string(),
            );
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
    let (checksums_sig_url, checksums_sig_api_url) = match checksum_sig_asset {
        Some(sig_asset) => (
            Some(sig_asset.browser_download_url.clone()),
            if is_allowed_update_url(&sig_asset.url) {
                Some(sig_asset.url.clone())
            } else {
                None
            },
        ),
        None => (None, None),
    };

    Ok(VerifiedRelease {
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
            in_app_update_enabled: in_app_update_enabled(),
            update_repo_read_only: true,
        },
        installer_url: installer_asset.browser_download_url.clone(),
        installer_api_url,
        checksums_url: checksum_asset.browser_download_url.clone(),
        checksums_api_url,
        checksums_sig_url,
        checksums_sig_api_url,
    })
}

pub fn select_best_release(
    releases: &[GithubRelease],
    current_version: &str,
    prefer_msi: bool,
) -> Option<VerifiedRelease> {
    let method = if prefer_msi { "msi" } else { "nsis" };
    select_best_release_for_method(releases, current_version, method).ok()
}

fn format_reqwest_error(err: reqwest::Error) -> String {
    err.without_url().to_string()
}

fn build_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            attempt.error("มีการ redirect มากเกินไป")
        } else if is_allowed_update_url(attempt.url().as_str()) {
            attempt.follow()
        } else {
            attempt.error("ไม่อนุญาตให้ redirect ไปยังโดเมนภายนอก")
        }
    })
}

fn build_api_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .https_only(true)
        .user_agent(format!("PackingCam/{}", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(30))
        .redirect(build_redirect_policy())
        .build()
        .map_err(|e| {
            format!(
                "ไม่สามารถสร้างตัวเชื่อมต่อเครือข่ายสำหรับอัปเดต: {}",
                format_reqwest_error(e)
            )
        })
}

fn build_download_http_client() -> Result<reqwest::Client, String> {
    // R19: Use connect_timeout + per-read read_timeout (NO total request timeout)
    // so slow warehouse Wi-Fi links do not abort large installer transfers mid-stream.
    reqwest::Client::builder()
        .https_only(true)
        .user_agent(format!("PackingCam/{}", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60))
        .redirect(build_redirect_policy())
        .build()
        .map_err(|e| {
            format!(
                "ไม่สามารถสร้างตัวเชื่อมต่อเครือข่ายสำหรับดาวน์โหลดอัปเดต: {}",
                format_reqwest_error(e)
            )
        })
}

async fn read_response_capped(
    mut resp: reqwest::Response,
    max_bytes: usize,
    too_large_msg: &str,
    read_err_prefix: &str,
) -> Result<Vec<u8>, String> {
    if let Some(len) = resp.content_length() {
        if len > max_bytes as u64 {
            return Err(too_large_msg.to_string());
        }
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("{read_err_prefix}: {}", format_reqwest_error(e)))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(too_large_msg.to_string());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

pub async fn check_latest_release(
    repo: &str,
    token: Option<&str>,
    current_version: &str,
    uninstall_method: &str,
) -> Result<VerifiedRelease, String> {
    let api_url = releases_api_url(repo)?;
    let auth_token = token.map(str::trim).filter(|s| !s.is_empty());
    let client = build_api_http_client()?;

    let mut req = client
        .get(&api_url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(tok) = auth_token {
        req = req.bearer_auth(tok);
    }

    let resp = req.send().await.map_err(|e| {
        format!(
            "ไม่สามารถเชื่อมต่อ GitHub Releases เพื่อตรวจอัปเดต: {}",
            format_reqwest_error(e)
        )
    })?;

    let status = resp.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            404 => {
                if auth_token.is_none() {
                    format!(
                        "ไม่พบ GitHub Releases สำหรับ {repo} (HTTP 404) — หาก repository เป็นแบบ Private กรุณาตั้งค่า GitHub Token (สิทธิ์อ่าน Releases) ในหน้าตั้งค่าอัปเดต"
                    )
                } else {
                    format!(
                        "ไม่พบ GitHub Releases สำหรับ {repo} (HTTP 404) — ตรวจสอบชื่อ repository ใน config.json และสิทธิ์ Contents: Read ของ Token"
                    )
                }
            }
            401 | 403 => format!(
                "GitHub ปฏิเสธการเข้าถึง (HTTP {status}) — ตรวจสอบความถูกต้อง/วันหมดอายุของ GitHub Token หรือโควตา API"
            ),
            _ => format!("GitHub Releases ตอบกลับสถานะผิดพลาด ({status})"),
        });
    }

    let body = read_response_capped(
        resp,
        MAX_RELEASES_JSON_BYTES,
        "ข้อมูลรายการเวอร์ชันจาก GitHub มีขนาดใหญ่เกินกำหนด",
        "อ่านข้อมูลเวอร์ชันจาก GitHub ไม่สำเร็จ",
    )
    .await?;

    let releases: Vec<GithubRelease> = serde_json::from_slice(&body)
        .map_err(|e| format!("แปลงข้อมูลเวอร์ชันจาก GitHub ไม่สำเร็จ: {e}"))?;

    select_best_release_for_method(&releases, current_version, uninstall_method)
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

pub struct VerifiedInstaller {
    pub path: PathBuf,
    pub sha256: String,
    /// Held open with `FILE_SHARE_READ` only (no write/delete sharing) on Windows
    /// from before SHA-256 + Authenticode verification until after installer launch (R18).
    _read_lock: fs::File,
}

fn compute_sha256_from_file(file: &mut fs::File) -> Result<String, String> {
    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("ไม่สามารถรีเซ็ตตำแหน่งอ่านไฟล์ตัวติดตั้ง: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("อ่านไฟล์ตัวติดตั้งเพื่อตรวจ SHA-256 ไม่สำเร็จ: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(bytes_to_lower_hex(&hasher.finalize()))
}

#[cfg(target_os = "windows")]
fn open_read_locked(path: &Path) -> Result<fs::File, String> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_SHARE_READ = 0x1 only (deny FILE_SHARE_WRITE and FILE_SHARE_DELETE) so no
    // medium-integrity process can swap, modify, or delete the installer between
    // verification and elevated launch (R18).
    const FILE_SHARE_READ_ONLY: u32 = 1;
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ_ONLY)
        .open(path)
        .map_err(|e| format!("ไม่สามารถเปิดล็อกไฟล์ตัวติดตั้งเพื่อตรวจสอบ: {e}"))
}

#[cfg(not(target_os = "windows"))]
fn open_read_locked(path: &Path) -> Result<fs::File, String> {
    OpenOptions::new()
        .read(true)
        .open(path)
        .map_err(|e| format!("ไม่สามารถเปิดไฟล์ตัวติดตั้งเพื่อตรวจสอบ: {e}"))
}

#[cfg(target_os = "windows")]
mod win_authenticode {
    use super::{bytes_to_lower_hex, verify_thumbprint_match, PinnedThumbprint};
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::Security::Cryptography::{
        CertCloseStore, CertFindCertificateInStore, CertFreeCertificateContext,
        CertGetCertificateContextProperty, CryptMsgClose, CryptMsgGetParam, CryptQueryObject,
        CERT_CONTEXT, CERT_FIND_SUBJECT_CERT, CERT_INFO, CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
        CERT_QUERY_FORMAT_FLAG_BINARY, CERT_QUERY_OBJECT_FILE, CERT_SHA1_HASH_PROP_ID,
        CERT_SHA256_HASH_PROP_ID, CMSG_SIGNER_INFO, CMSG_SIGNER_INFO_PARAM, HCERTSTORE,
        PKCS_7_ASN_ENCODING, X509_ASN_ENCODING,
    };
    use windows::Win32::Security::WinTrust::{
        WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
        WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE,
        WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
        WTD_STATEACTION_VERIFY, WTD_UICONTEXT_EXECUTE, WTD_UI_NONE,
    };

    const MAX_SIGNER_INFO_BYTES: u32 = 1024 * 1024;

    struct CertStoreGuard(HCERTSTORE);
    impl Drop for CertStoreGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() && !self.0 .0.is_null() {
                unsafe {
                    let _ = CertCloseStore(self.0, 0);
                }
            }
        }
    }

    struct CryptMsgGuard(*mut c_void);
    impl Drop for CryptMsgGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = CryptMsgClose(Some(self.0 as *const c_void));
                }
            }
        }
    }

    struct CertContextGuard(*const CERT_CONTEXT);
    impl Drop for CertContextGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = CertFreeCertificateContext(Some(self.0));
                }
            }
        }
    }

    fn to_wide_path(path: &Path) -> Vec<u16> {
        let display = path.to_string_lossy();
        let clean = display.strip_prefix("\\\\?\\").unwrap_or(&display);
        std::ffi::OsStr::new(clean)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn query_cert_hash_hex(cert: *const CERT_CONTEXT, prop_id: u32) -> Result<String, String> {
        let mut len: u32 = 0;
        unsafe {
            CertGetCertificateContextProperty(cert, prop_id, None, &mut len).map_err(|e| {
                format!("ไม่สามารถอ่านขนาด hash ของใบรับรองผู้เผยแพร่ได้: {e}")
            })?;
        }
        if len == 0 || len > 128 {
            return Err("ขนาด hash ของใบรับรองผู้เผยแพร่ไม่ถูกต้อง".to_string());
        }
        let mut buf = vec![0u8; len as usize];
        unsafe {
            CertGetCertificateContextProperty(
                cert,
                prop_id,
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut len,
            )
            .map_err(|e| format!("ไม่สามารถอ่าน hash ของใบรับรองผู้เผยแพร่ได้: {e}"))?;
        }
        buf.truncate(len as usize);
        Ok(bytes_to_lower_hex(&buf))
    }

    fn extract_leaf_signer_thumbprints(
        wide_path: &[u16],
        pinned: &PinnedThumbprint,
    ) -> Result<(Option<String>, Option<String>), String> {
        let mut hstore = HCERTSTORE::default();
        let mut hmsg: *mut c_void = std::ptr::null_mut();

        unsafe {
            CryptQueryObject(
                CERT_QUERY_OBJECT_FILE,
                wide_path.as_ptr() as *const c_void,
                CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
                CERT_QUERY_FORMAT_FLAG_BINARY,
                0,
                None,
                None,
                None,
                Some(&mut hstore),
                Some(&mut hmsg),
                None,
            )
            .map_err(|e| {
                format!(
                    "ไม่พบลายเซ็นดิจิทัล (Authenticode) ในไฟล์ตัวติดตั้ง ({e}) — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                )
            })?;
        }

        let _store_guard = CertStoreGuard(hstore);
        let _msg_guard = CryptMsgGuard(hmsg);

        if hstore.is_invalid() || hstore.0.is_null() || hmsg.is_null() {
            return Err(
                "ไม่สามารถอ่านข้อมูลใบรับรองผู้เผยแพร่จากตัวติดตั้งได้ — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                    .to_string(),
            );
        }

        let mut signer_info_size: u32 = 0;
        unsafe {
            CryptMsgGetParam(
                hmsg as *const c_void,
                CMSG_SIGNER_INFO_PARAM,
                0,
                None,
                &mut signer_info_size,
            )
            .map_err(|e| format!("ไม่สามารถอ่านขนาดข้อมูลผู้ลงนามได้: {e}"))?;
        }
        if signer_info_size < std::mem::size_of::<CMSG_SIGNER_INFO>() as u32
            || signer_info_size > MAX_SIGNER_INFO_BYTES
        {
            return Err("ขนาดข้อมูลผู้ลงนามในตัวติดตั้งไม่ถูกต้อง".to_string());
        }

        // Align allocation to 8 bytes so casting to CMSG_SIGNER_INFO is properly aligned.
        let mut aligned_buf = vec![0u64; (signer_info_size as usize).div_ceil(8)];
        let mut actual_size = signer_info_size;
        unsafe {
            CryptMsgGetParam(
                hmsg as *const c_void,
                CMSG_SIGNER_INFO_PARAM,
                0,
                Some(aligned_buf.as_mut_ptr() as *mut c_void),
                &mut actual_size,
            )
            .map_err(|e| format!("ไม่สามารถอ่านข้อมูลผู้ลงนามจากตัวติดตั้งได้: {e}"))?;
        }

        let signer_info = unsafe { &*(aligned_buf.as_ptr() as *const CMSG_SIGNER_INFO) };
        let cert_search = CERT_INFO {
            Issuer: signer_info.Issuer,
            SerialNumber: signer_info.SerialNumber,
            ..Default::default()
        };

        let cert_ctx = unsafe {
            CertFindCertificateInStore(
                hstore,
                X509_ASN_ENCODING | PKCS_7_ASN_ENCODING,
                0,
                CERT_FIND_SUBJECT_CERT,
                Some(&cert_search as *const CERT_INFO as *const c_void),
                None,
            )
        };
        if cert_ctx.is_null() {
            return Err(
                "ไม่พบใบรับรองผู้ลงนามหลักในตัวติดตั้ง — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                    .to_string(),
            );
        }
        let _cert_guard = CertContextGuard(cert_ctx);

        match pinned {
            PinnedThumbprint::Sha1(_) => {
                let sha1 = query_cert_hash_hex(cert_ctx, CERT_SHA1_HASH_PROP_ID)?;
                Ok((Some(sha1), None))
            }
            PinnedThumbprint::Sha256(_) => {
                let sha256 = query_cert_hash_hex(cert_ctx, CERT_SHA256_HASH_PROP_ID)?;
                Ok((None, Some(sha256)))
            }
        }
    }

    pub fn verify_windows_authenticode(
        path: &Path,
        pinned: &PinnedThumbprint,
    ) -> Result<(), String> {
        let wide_path = to_wide_path(path);
        let mut file_info = WINTRUST_FILE_INFO {
            cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: PCWSTR(wide_path.as_ptr()),
            hFile: HANDLE::default(),
            pgKnownSubject: std::ptr::null_mut(),
        };
        let mut trust_data = WINTRUST_DATA {
            cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
            pPolicyCallbackData: std::ptr::null_mut(),
            pSIPClientData: std::ptr::null_mut(),
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 {
                pFile: &mut file_info,
            },
            dwStateAction: WTD_STATEACTION_VERIFY,
            hWVTStateData: HANDLE::default(),
            pwszURLReference: PWSTR::null(),
            dwProvFlags: WTD_REVOCATION_CHECK_NONE | WTD_CACHE_ONLY_URL_RETRIEVAL,
            dwUIContext: WTD_UICONTEXT_EXECUTE,
            pSignatureSettings: std::ptr::null_mut(),
        };

        let mut action_guid = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let hwnd = HWND((-1isize) as *mut c_void); // INVALID_HANDLE_VALUE for WTD_UI_NONE
        let status = unsafe {
            WinVerifyTrust(
                hwnd,
                &mut action_guid,
                (&mut trust_data) as *mut WINTRUST_DATA as *mut c_void,
            )
        };

        // Always close the WinVerifyTrust state handle to avoid leaking kernel/memory state.
        trust_data.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = unsafe {
            WinVerifyTrust(
                hwnd,
                &mut action_guid,
                (&mut trust_data) as *mut WINTRUST_DATA as *mut c_void,
            )
        };

        if status != 0 {
            return Err(format!(
                "ลายเซ็นดิจิทัล (Authenticode) ของตัวติดตั้งไม่ผ่านการตรวจสอบ (0x{:08x}) — ยกเลิกการติดตั้งเพื่อความปลอดภัย",
                status as u32
            ));
        }

        let (sha1, sha256) = extract_leaf_signer_thumbprints(&wide_path, pinned)?;
        verify_thumbprint_match(Some(pinned), sha1.as_deref(), sha256.as_deref())
    }
}

pub async fn download_verified_installer<F>(
    release: &VerifiedRelease,
    token: Option<&str>,
    dest_dir: &Path,
    mut on_progress: F,
) -> Result<VerifiedInstaller, String>
where
    F: FnMut(UpdateProgressEvent),
{
    let trust = require_update_trust_policy()?;
    if !trust.ed25519_keys.is_empty() && release.checksums_sig_url.is_none() {
        return Err(
            "ไม่พบไฟล์ลายเซ็น SHA256SUMS.txt.sig ใน Release นี้ — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                .to_string(),
        );
    }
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

    let client = build_download_http_client()?;
    let sums_resp = build_asset_request(
        &client,
        &release.checksums_url,
        &release.checksums_api_url,
        auth_token,
    )?
    .send()
    .await
    .map_err(|e| format!("ดาวน์โหลด SHA256SUMS.txt ไม่สำเร็จ: {}", format_reqwest_error(e)))?;
    if !sums_resp.status().is_success() {
        return Err(format!(
            "ดาวน์โหลด SHA256SUMS.txt ไม่สำเร็จ (HTTP {})",
            sums_resp.status()
        ));
    }
    let sums_bytes = read_response_capped(
        sums_resp,
        MAX_CHECKSUMS_BYTES,
        "ไฟล์ SHA256SUMS.txt มีขนาดใหญ่เกินกำหนด",
        "อ่าน SHA256SUMS.txt ไม่สำเร็จ",
    )
    .await?;

    if !trust.ed25519_keys.is_empty() {
        let sig_url = release.checksums_sig_url.as_deref().ok_or_else(|| {
            "ไม่พบไฟล์ลายเซ็น SHA256SUMS.txt.sig ใน Release นี้ — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                .to_string()
        })?;
        let sig_api_url = release.checksums_sig_api_url.as_deref().unwrap_or("");
        let sig_resp = build_asset_request(&client, sig_url, sig_api_url, auth_token)?
            .send()
            .await
            .map_err(|e| {
                format!(
                    "ดาวน์โหลด SHA256SUMS.txt.sig ไม่สำเร็จ: {}",
                    format_reqwest_error(e)
                )
            })?;
        if !sig_resp.status().is_success() {
            return Err(format!(
                "ดาวน์โหลด SHA256SUMS.txt.sig ไม่สำเร็จ (HTTP {})",
                sig_resp.status()
            ));
        }
        let sig_bytes = read_response_capped(
            sig_resp,
            MAX_SIGNATURE_BYTES,
            "ไฟล์ SHA256SUMS.txt.sig มีขนาดใหญ่เกินกำหนด",
            "อ่าน SHA256SUMS.txt.sig ไม่สำเร็จ",
        )
        .await?;
        verify_manifest_signature_any(
            &trust.ed25519_keys,
            &release.info.latest_version,
            &sums_bytes,
            &sig_bytes,
        )?;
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
    .map_err(|e| format!("ดาวน์โหลดตัวติดตั้งไม่สำเร็จ: {}", format_reqwest_error(e)))?;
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
        .map_err(|e| format!("ดาวน์โหลดตัวติดตั้งขาดช่วง: {}", format_reqwest_error(e)))?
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

    let final_path = dest_dir.join(&release.info.installer_name);
    let rename_src = tmp_path.clone();
    let rename_dst = final_path.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        if let Ok(meta) = fs::symlink_metadata(&rename_dst) {
            if meta.file_type().is_symlink() {
                return Err("ปลายทางไฟล์ตัวติดตั้งเป็น symlink จึงไม่อนุญาต".to_string());
            }
            let _ = fs::remove_file(&rename_dst);
        }
        rename_with_retry(&rename_src, &rename_dst)
            .map_err(|e| format!("จัดเตรียมไฟล์ตัวติดตั้งไม่สำเร็จ: {e}"))
    })
    .await
    .map_err(|e| format!("จัดเตรียมไฟล์ตัวติดตั้งไม่สำเร็จ: {e}"))??;
    // Now TempUpdateGuard owns final_path so any verification failure deletes it.
    guard.0 = Some(final_path.clone());

    let verify_path = final_path.clone();
    let expected_sha_clone = expected_sha.clone();
    let pinned_thumb = trust.authenticode_thumbprint.clone();
    let verified = tokio::task::spawn_blocking(move || -> Result<VerifiedInstaller, String> {
        let mut lock_file = open_read_locked(&verify_path)?;
        let meta = fs::symlink_metadata(&verify_path)
            .map_err(|e| format!("ไม่สามารถตรวจสอบไฟล์ตัวติดตั้ง: {e}"))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            drop(lock_file);
            return Err("ไฟล์ตัวติดตั้งไม่ถูกต้องหรือเป็น symlink".to_string());
        }

        let actual_sha = compute_sha256_from_file(&mut lock_file)?;
        if !constant_time_eq(&actual_sha, &expected_sha_clone) {
            drop(lock_file);
            return Err(
                "ค่า SHA-256 ของตัวติดตั้งไม่ตรงกับ SHA256SUMS.txt — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                    .to_string(),
            );
        }

        #[cfg(target_os = "windows")]
        {
            if let Some(ref pinned_thumb) = pinned_thumb {
                if let Err(err) =
                    win_authenticode::verify_windows_authenticode(&verify_path, pinned_thumb)
                {
                    // Release the read-lock handle before TempUpdateGuard deletes the file.
                    drop(lock_file);
                    return Err(err);
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = &pinned_thumb;
        }

        Ok(VerifiedInstaller {
            path: verify_path,
            sha256: actual_sha,
            _read_lock: lock_file,
        })
    })
    .await
    .map_err(|e| format!("ตรวจสอบความถูกต้องของตัวติดตั้งไม่สำเร็จ: {e}"))??;

    guard.0 = None;
    Ok(verified)
}

#[cfg(target_os = "windows")]
pub fn spawn_update_installer(
    installer: &VerifiedInstaller,
    installer_kind: &str,
) -> Result<(), String> {
    use crate::uninstall::win_shell::{
        is_dir_writable, launch_with_elevation_capturing, launch_with_elevation_fallback,
        msiexec_executable,
    };

    // Defense-in-depth: refuse to launch if this binary has no pinned trust anchor.
    let _trust = require_update_trust_policy()?;

    let path = &installer.path;
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("ไม่พบไฟล์ตัวติดตั้งที่ดาวน์โหลดไว้: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("ไฟล์ตัวติดตั้งไม่ถูกต้อง".to_string());
    }
    let canon = fs::canonicalize(path)
        .map_err(|e| format!("ไม่สามารถยืนยันตำแหน่งตัวติดตั้ง: {e}"))?;
    let display = canon.to_string_lossy();
    let clean_path = display.strip_prefix("\\\\?\\").unwrap_or(&display);

    match installer_kind {
        "msi" => {
            // T20 / R18: Clone the FILE_SHARE_READ-only lock handle, elevate msiexec
            // synchronously at ShellExecuteExW ("runas") time so UAC happens while
            // the lock is held, then keep the lock alive until msiexec finishes.
            const ERROR_SUCCESS_REBOOT_REQUIRED: u32 = 3010;
            const MSI_STARTUP_WAIT_MS: u32 = 1500;

            let lock_clone = installer
                ._read_lock
                .try_clone()
                .map_err(|e| format!("ไม่สามารถคงล็อกไฟล์ตัวติดตั้ง MSI: {e}"))?;
            let msiexec = msiexec_executable();
            let params_str = format!("/i \"{clean_path}\" /passive /norestart");

            let proc_opt = launch_with_elevation_capturing(
                true,
                &msiexec,
                Some(&params_str),
                "เปิดตัวติดตั้งอัปเดต",
                "ยกเลิกการอัปเดต (ไม่ได้ยืนยันสิทธิ์ผู้ดูแลระบบ UAC)",
            )?;

            if let Some(proc_handle) = proc_opt {
                match proc_handle.wait_with_timeout(MSI_STARTUP_WAIT_MS)? {
                    Some(code) => {
                        drop(proc_handle);
                        drop(lock_clone);
                        if code != 0 && code != ERROR_SUCCESS_REBOOT_REQUIRED {
                            return Err(format!(
                                "ตัวติดตั้ง Windows Installer (MSI) ปิดตัวลงผิดพลาด (รหัส {code})"
                            ));
                        }
                    }
                    None => {
                        if let Err(err) = std::thread::Builder::new()
                            .name("msi-lock-guard".to_string())
                            .spawn(move || {
                                proc_handle.wait_forever();
                                drop(lock_clone);
                            })
                        {
                            tracing::warn!(
                                "failed to spawn msi-lock-guard thread ({err}); holding lock briefly"
                            );
                        }
                    }
                }
            } else {
                drop(lock_clone);
            }
            Ok(())
        }
        "nsis" => {
            let prefer_runas = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(is_dir_writable))
                .map(|writable| !writable)
                .unwrap_or(false);

            // installer._read_lock remains held open across launch_with_elevation_fallback so the
            // verified binary cannot be swapped on disk before Windows launches it (R18).
            launch_with_elevation_fallback(
                prefer_runas,
                clean_path,
                Some("/P /UPDATE /R"),
                "เปิดตัวติดตั้งอัปเดต",
                "ยกเลิกการอัปเดต (ไม่ได้ยืนยันสิทธิ์ผู้ดูแลระบบ UAC)",
            )
        }
        _ => Err(
            "ไม่รู้จักชนิดของตัวติดตั้งที่ดาวน์โหลดมา — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
                .to_string(),
        ),
    }
}

#[cfg(not(target_os = "windows"))]
pub fn spawn_update_installer(
    _installer: &VerifiedInstaller,
    _installer_kind: &str,
) -> Result<(), String> {
    let _trust = require_update_trust_policy()?;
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
    fn parse_sha256sums_handles_bom_github_space_dot_fallback_and_rejects_conflicts() {
        let hash_exe = "a".repeat(64);
        let hash_msi = "b".repeat(64);
        let hash_alt = "c".repeat(64);

        // Leading UTF-8 BOM + spaces in SHA256SUMS.txt vs GitHub-sanitized dot in asset name.
        let with_bom_and_spaces = format!(
            "\u{feff}{hash_exe}  Packing Cam_1.0.17_x64-setup.exe\r\n{hash_msi} *Packing  Cam_1.0.17_x64_en-US.msi\r\n"
        );
        assert_eq!(
            parse_sha256sums(&with_bom_and_spaces, "Packing.Cam_1.0.17_x64-setup.exe"),
            Some(hash_exe.clone())
        );
        assert_eq!(
            parse_sha256sums(&with_bom_and_spaces, "Packing.Cam_1.0.17_x64_en-US.msi"),
            Some(hash_msi.clone())
        );

        // Exact match takes precedence even when another normalized variant exists.
        let exact_plus_space = format!(
            "{hash_alt}  Packing Cam_1.0.18_x64-setup.exe\n{hash_exe}  Packing.Cam_1.0.18_x64-setup.exe\n"
        );
        assert_eq!(
            parse_sha256sums(&exact_plus_space, "Packing.Cam_1.0.18_x64-setup.exe"),
            Some(hash_exe.clone())
        );

        // Duplicate exact entries with identical hash are fine; conflicting hashes MUST be rejected.
        let dup_same_exact = format!(
            "{hash_exe}  Packing.Cam_1.0.18_x64-setup.exe\n{hash_exe}  Packing.Cam_1.0.18_x64-setup.exe\n"
        );
        assert_eq!(
            parse_sha256sums(&dup_same_exact, "Packing.Cam_1.0.18_x64-setup.exe"),
            Some(hash_exe.clone())
        );

        let dup_conflict_exact = format!(
            "{hash_exe}  Packing.Cam_1.0.18_x64-setup.exe\n{hash_alt}  Packing.Cam_1.0.18_x64-setup.exe\n"
        );
        assert_eq!(
            parse_sha256sums(&dup_conflict_exact, "Packing.Cam_1.0.18_x64-setup.exe"),
            None
        );

        // Conflicting normalized fallback entries MUST be rejected.
        let dup_conflict_norm = format!(
            "{hash_exe}  Packing Cam_1.0.18_x64-setup.exe\n{hash_alt}  Packing  Cam_1.0.18_x64-setup.exe\n"
        );
        assert_eq!(
            parse_sha256sums(&dup_conflict_norm, "Packing.Cam_1.0.18_x64-setup.exe"),
            None
        );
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

    #[test]
    fn parse_pinned_thumbprint_normalizes_sha1_and_sha256_and_rejects_invalid() {
        let sha1_raw = " AB:CD:EF:01 23:45:67:89 AB:CD:EF:01 23:45:67:89 AB:CD:EF:01 ";
        assert_eq!(
            parse_pinned_thumbprint(sha1_raw),
            Some(PinnedThumbprint::Sha1(
                "abcdef0123456789abcdef0123456789abcdef01".to_string()
            ))
        );

        let sha1_dashed = "AB-CD-EF-01-23-45-67-89-AB-CD-EF-01-23-45-67-89-AB-CD-EF-01";
        assert_eq!(
            parse_pinned_thumbprint(sha1_dashed),
            Some(PinnedThumbprint::Sha1(
                "abcdef0123456789abcdef0123456789abcdef01".to_string()
            ))
        );

        let sha256_raw = "0123456789abcdef0123456789ABCDEF0123456789abcdef0123456789ABCDEF";
        assert_eq!(
            parse_pinned_thumbprint(sha256_raw),
            Some(PinnedThumbprint::Sha256(sha256_raw.to_ascii_lowercase()))
        );
        let sha256_dashed = "01234567-89abcdef-01234567-89ABCDEF-01234567-89abcdef-01234567-89ABCDEF";
        assert_eq!(
            parse_pinned_thumbprint(sha256_dashed),
            Some(PinnedThumbprint::Sha256(sha256_raw.to_ascii_lowercase()))
        );

        assert_eq!(parse_pinned_thumbprint(""), None);
        assert_eq!(parse_pinned_thumbprint("   "), None);
        assert_eq!(parse_pinned_thumbprint("abcdef"), None);
        assert_eq!(parse_pinned_thumbprint(&"a".repeat(39)), None);
        assert_eq!(parse_pinned_thumbprint(&"a".repeat(41)), None);
        assert_eq!(parse_pinned_thumbprint(&"a".repeat(63)), None);
        assert_eq!(parse_pinned_thumbprint(&"a".repeat(65)), None);
        assert_eq!(parse_pinned_thumbprint(&"g".repeat(40)), None);
        assert_eq!(parse_pinned_thumbprint(&"z".repeat(64)), None);
    }

    #[test]
    fn verify_thumbprint_match_rejects_unpinned_and_mismatch_and_accepts_exact() {
        let sha1 = "a1b2c3d4e5f60123456789abcdef0123456789ab";
        let other_sha1 = "0000000000000000000000000000000000000000";
        let sha256 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let other_sha256 = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

        // Unpinned refuses even if valid hashes are provided.
        let unpinned_err = verify_thumbprint_match(None, Some(sha1), Some(sha256)).unwrap_err();
        assert_eq!(unpinned_err, IN_APP_UPDATE_DISABLED_ERR);

        // SHA-1 pin: accepts case/colon variations, rejects mismatch or missing.
        let pin1 = parse_pinned_thumbprint(sha1).unwrap();
        assert!(verify_thumbprint_match(Some(&pin1), Some(&sha1.to_ascii_uppercase()), None).is_ok());
        assert!(verify_thumbprint_match(Some(&pin1), Some(other_sha1), None).is_err());
        assert!(verify_thumbprint_match(Some(&pin1), None, Some(sha256)).is_err());

        // SHA-256 pin: accepts exact match, rejects mismatch or missing.
        let pin256 = parse_pinned_thumbprint(sha256).unwrap();
        assert!(verify_thumbprint_match(Some(&pin256), None, Some(sha256)).is_ok());
        assert!(verify_thumbprint_match(Some(&pin256), None, Some(other_sha256)).is_err());
        assert!(verify_thumbprint_match(Some(&pin256), Some(sha1), None).is_err());
    }

    #[test]
    fn select_best_release_for_method_refuses_cross_installer_fallback() {
        let msi_only = vec![fake_release(
            "v1.0.15",
            false,
            false,
            vec![
                ("Packing.Cam_1.0.15_x64_en-US.msi", 50_000_000),
                ("SHA256SUMS.txt", 128),
            ],
        )];
        assert!(select_best_release_for_method(&msi_only, "1.0.14", "msi").is_ok());
        let err = select_best_release_for_method(&msi_only, "1.0.14", "nsis").unwrap_err();
        assert!(err.contains("NSIS"));

        let nsis_only = vec![fake_release(
            "v1.0.15",
            false,
            false,
            vec![
                ("Packing.Cam_1.0.15_x64-setup.exe", 50_000_000),
                ("SHA256SUMS.txt", 128),
            ],
        )];
        assert!(select_best_release_for_method(&nsis_only, "1.0.14", "nsis").is_ok());
        let err = select_best_release_for_method(&nsis_only, "1.0.14", "msi").unwrap_err();
        assert!(err.contains("MSI"));

        assert!(ensure_matching_installer_kind("nsis", "nsis").is_ok());
        assert!(ensure_matching_installer_kind("msi", "msi").is_ok());
        assert!(ensure_matching_installer_kind("nsis", "msi").is_err());
        assert!(ensure_matching_installer_kind("msi", "nsis").is_err());
        assert!(ensure_matching_installer_kind("windows-settings", "nsis").is_err());
        assert!(ensure_matching_installer_kind("unsupported", "nsis").is_err());
        assert!(ensure_matching_installer_kind("", "msi").is_err());
        assert!(ensure_matching_installer_kind("nsis", "unknown").is_err());

        assert!(select_best_release_for_method(&msi_only, "1.0.14", "windows-settings").is_err());
        assert!(select_best_release_for_method(&nsis_only, "1.0.14", "unsupported").is_err());
        assert!(select_best_release_for_method(&nsis_only, "1.0.14", "").is_err());
    }

    #[test]
    fn update_check_result_reports_in_app_update_and_repo_read_only_flags() {
        let releases = vec![fake_release(
            "v1.0.15",
            false,
            false,
            vec![
                ("Packing.Cam_1.0.15_x64-setup.exe", 50_000_000),
                ("SHA256SUMS.txt", 128),
            ],
        )];
        let rel = select_best_release_for_method(&releases, "1.0.14", "nsis").unwrap();
        assert_eq!(rel.info.in_app_update_enabled, in_app_update_enabled());
        assert!(rel.info.update_repo_read_only);
    }

    #[test]
    fn compute_sha256_from_file_hashes_open_handle() {
        let dir = std::env::temp_dir().join(format!("packing-cam-hash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file_path = dir.join("sample.bin");
        fs::write(&file_path, b"abc").unwrap();

        let mut f = open_read_locked(&file_path).unwrap();
        let digest = compute_sha256_from_file(&mut f).unwrap();
        // Known SHA-256 of "abc"
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        drop(f);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn download_verified_installer_refuses_when_unpinned() {
        if in_app_update_enabled() {
            return;
        }
        let releases = vec![fake_release(
            "v1.0.15",
            false,
            false,
            vec![
                ("Packing.Cam_1.0.15_x64-setup.exe", 1024),
                ("SHA256SUMS.txt", 128),
            ],
        )];
        let rel = select_best_release_for_method(&releases, "1.0.14", "nsis").unwrap();
        let dir = std::env::temp_dir().join(format!("packing-cam-unpinned-{}", std::process::id()));
        let res = download_verified_installer(&rel, None, &dir, |_| {}).await;
        let err = res.err().expect("must fail when unpinned");
        assert_eq!(err, IN_APP_UPDATE_DISABLED_ERR);
    }

    #[test]
    fn parse_ed25519_public_key_validates_format_and_rejects_weak_keys() {
        let valid_hex = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        let vk = parse_ed25519_public_key(valid_hex).expect("valid RFC 8032 key");

        // Accepts colons, ASCII whitespace, and uppercase hex.
        let formatted = " D7:5A:98:01 82:B1:0A:B7:D5:4B:FE:D3:C9:64:07:3A\n0E:E1:72:F3:DA:A6:23:25:AF:02:1A:68:F7:07:51:1A ";
        assert_eq!(parse_ed25519_public_key(formatted), Some(vk));

        // Rejects wrong lengths, non-hex, and all-zero weak/small-order key.
        assert_eq!(parse_ed25519_public_key(""), None);
        assert_eq!(parse_ed25519_public_key(&"a".repeat(63)), None);
        assert_eq!(parse_ed25519_public_key(&"a".repeat(65)), None);
        assert_eq!(parse_ed25519_public_key(&"g".repeat(64)), None);
        assert_eq!(parse_ed25519_public_key(&"0".repeat(64)), None);
    }

    #[test]
    fn verify_manifest_signature_matches_rfc8032_vector_and_rejects_tampering() {
        let pub_hex = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        let vk = parse_ed25519_public_key(pub_hex).unwrap();
        let version = "1.0.16";
        let sums = b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  Packing.Cam_1.0.16_x64-setup.exe\n";
        let sig_hex = b"9088f806e88656433f97df725ededcc42c65082f42e7d825e936482023901ce220adf44295793b036dad89f1212ae9535a835c3f1bab1ae10816760fe6a0200b\n";

        assert!(verify_manifest_signature(&vk, version, sums, sig_hex).is_ok());
        assert!(verify_manifest_signature(&vk, "v1.0.16", sums, sig_hex).is_ok());

        // Tampered sums
        let tampered_sums = b"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  Packing.Cam_1.0.16_x64-setup.exe\n";
        assert!(verify_manifest_signature(&vk, version, tampered_sums, sig_hex).is_err());

        // Wrong version
        assert!(verify_manifest_signature(&vk, "1.0.17", sums, sig_hex).is_err());

        // Wrong key (another valid Ed25519 public key)
        let wrong_vk = parse_ed25519_public_key(
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
        )
        .unwrap();
        assert!(verify_manifest_signature(&wrong_vk, version, sums, sig_hex).is_err());

        // Malformed / truncated / uppercase sig
        assert!(verify_manifest_signature(&vk, version, sums, &sig_hex[..127]).is_err());
        assert!(verify_manifest_signature(&vk, version, sums, b"not-hex").is_err());
        let upper_sig = std::str::from_utf8(sig_hex).unwrap().to_ascii_uppercase();
        assert!(verify_manifest_signature(&vk, version, sums, upper_sig.as_bytes()).is_err());
    }

    #[test]
    fn select_best_release_for_method_populates_optional_checksums_sig_url() {
        let with_sig = vec![fake_release(
            "v1.0.16",
            false,
            false,
            vec![
                ("Packing.Cam_1.0.16_x64-setup.exe", 50_000_000),
                ("SHA256SUMS.txt", 128),
                ("SHA256SUMS.txt.sig", 129),
            ],
        )];
        let rel_with_sig = select_best_release_for_method(&with_sig, "1.0.15", "nsis").unwrap();
        assert!(rel_with_sig
            .checksums_sig_url
            .as_deref()
            .is_some_and(|u| u.ends_with("/SHA256SUMS.txt.sig")));
        assert!(rel_with_sig.checksums_sig_api_url.is_some());

        let without_sig = vec![fake_release(
            "v1.0.16",
            false,
            false,
            vec![
                ("Packing.Cam_1.0.16_x64-setup.exe", 50_000_000),
                ("SHA256SUMS.txt", 128),
            ],
        )];
        let rel_without_sig =
            select_best_release_for_method(&without_sig, "1.0.15", "nsis").unwrap();
        assert_eq!(rel_without_sig.checksums_sig_url, None);
        assert_eq!(rel_without_sig.checksums_sig_api_url, None);
    }

    #[tokio::test]
    async fn download_verified_installer_fails_fast_when_ed25519_pinned_and_sig_missing() {
        if pinned_update_public_key().is_none() {
            return;
        }
        let releases = vec![fake_release(
            "v1.0.16",
            false,
            false,
            vec![
                ("Packing.Cam_1.0.16_x64-setup.exe", 1024),
                ("SHA256SUMS.txt", 128),
            ],
        )];
        let rel = select_best_release_for_method(&releases, "1.0.15", "nsis").unwrap();
        let dir = std::env::temp_dir().join(format!(
            "packing-cam-missing-sig-{}",
            std::process::id()
        ));
        let err = download_verified_installer(&rel, None, &dir, |_| {})
            .await
            .err()
            .expect("must fail fast when SHA256SUMS.txt.sig is missing");
        assert_eq!(
            err,
            "ไม่พบไฟล์ลายเซ็น SHA256SUMS.txt.sig ใน Release นี้ — ยกเลิกการติดตั้งเพื่อความปลอดภัย"
        );
    }

    #[test]
    fn parse_and_collect_multi_ed25519_keys_supports_comma_semicolon_backup_and_dedup() {
        let key1_hex = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        let key2_hex = "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c";
        let vk1 = parse_ed25519_public_key(key1_hex).unwrap();
        let vk2 = parse_ed25519_public_key(key2_hex).unwrap();

        let multi = format!(" {key1_hex} , ; {key2_hex} ; {key1_hex} ");
        assert_eq!(parse_ed25519_public_keys(&multi), vec![vk1, vk2]);

        let with_invalid = format!("{key1_hex}, not-a-key; {}, {key2_hex}", "0".repeat(64));
        assert_eq!(parse_ed25519_public_keys(&with_invalid), vec![vk1, vk2]);

        assert_eq!(
            collect_pinned_update_public_keys(Some(key1_hex), Some(key2_hex)),
            vec![vk1, vk2]
        );
        assert_eq!(
            collect_pinned_update_public_keys(Some(key1_hex), Some(key1_hex)),
            vec![vk1]
        );
        assert_eq!(
            collect_pinned_update_public_keys(None, Some(key2_hex)),
            vec![vk2]
        );
        assert!(collect_pinned_update_public_keys(None, None).is_empty());
    }

    #[test]
    fn verify_manifest_signature_any_accepts_primary_or_backup_and_rejects_untrusted() {
        let primary_hex = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        let backup_hex = "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c";
        let untrusted_hex = "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025";

        let primary_vk = parse_ed25519_public_key(primary_hex).unwrap();
        let backup_vk = parse_ed25519_public_key(backup_hex).unwrap();
        let untrusted_vk = parse_ed25519_public_key(untrusted_hex).unwrap();

        let version = "1.0.16";
        let sums = b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  Packing.Cam_1.0.16_x64-setup.exe\n";
        let sig_by_primary = b"9088f806e88656433f97df725ededcc42c65082f42e7d825e936482023901ce220adf44295793b036dad89f1212ae9535a835c3f1bab1ae10816760fe6a0200b\n";

        // Matches primary when primary is first or second in list.
        assert!(verify_manifest_signature_any(
            &[primary_vk, backup_vk],
            version,
            sums,
            sig_by_primary
        )
        .is_ok());
        assert!(verify_manifest_signature_any(
            &[backup_vk, primary_vk],
            version,
            sums,
            sig_by_primary
        )
        .is_ok());

        // Untrusted key set or empty key set rejects.
        assert!(verify_manifest_signature_any(
            &[backup_vk, untrusted_vk],
            version,
            sums,
            sig_by_primary
        )
        .is_err());
        assert!(verify_manifest_signature_any(&[], version, sums, sig_by_primary).is_err());
    }
}

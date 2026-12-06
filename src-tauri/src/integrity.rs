//! Tamper-evidence helpers: HMAC-SHA256 over clip records and audit-log entries.
//!
//! The 32-byte key lives next to the database (`record-key.bin`) alongside a keyring
//! (`record-keyring.bin`) retaining prior rotated keys so older records and audit
//! entries remain cryptographically verifiable. On Windows both files are wrapped
//! with DPAPI (`CryptProtectData`, current-user scope) so copying them to another
//! account or machine does not reveal them. This detects edits made to the SQLite file
//! or video files without the app; a process running as the same Windows user can
//! still unwrap the key, so stronger guarantees need an off-machine anchor (see
//! `docs/10-security-review.md`, G7).

use crate::config::{rename_with_retry, retry_io};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

const KEY_LEN: usize = 32;
const BLOCK_LEN: usize = 64;
const MAX_KEY_FILE_BYTES: u64 = 4096;
const MAX_KEYRING_FILE_BYTES: u64 = 64 * 1024;
const KEY_IO_RETRY_ATTEMPTS: u32 = 5;
const KEY_IO_RETRY_DELAY: Duration = Duration::from_millis(40);
const KEYRING_FORMAT_VERSION: u32 = 1;

pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut block = [0u8; BLOCK_LEN];
    if key.len() > BLOCK_LEN {
        let digest = Sha256::digest(key);
        block[..digest.len()].copy_from_slice(&digest);
    } else {
        block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_LEN];
    let mut opad = [0x5cu8; BLOCK_LEN];
    for ((i, o), b) in ipad.iter_mut().zip(opad.iter_mut()).zip(block.iter()) {
        *i ^= b;
        *o ^= b;
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    outer.finalize().into()
}

pub fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn from_hex_32(hex: &str) -> Option<[u8; KEY_LEN]> {
    let trimmed = hex.trim();
    if trimmed.len() != KEY_LEN * 2 || !trimmed.is_ascii() {
        return None;
    }
    let mut out = [0u8; KEY_LEN];
    for (i, chunk) in trimmed.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let s = std::str::from_utf8(chunk).ok()?;
        out[i] = u8::from_str_radix(s, 16).ok()?;
    }
    Some(out)
}

fn compute_key_id(key: &[u8; KEY_LEN]) -> String {
    to_hex(&Sha256::digest(key)[..4])
}

/// Extracts a valid 8-hex-character key ID from `<key_id>:<hex_mac>` or `v2:<key_id>:<hex_mac>`.
pub fn extract_key_id(tagged_mac: &str) -> Option<String> {
    let trimmed = tagged_mac.trim();
    let rest = trimmed
        .strip_prefix("v2:")
        .or_else(|| trimmed.strip_prefix("V2:"))
        .unwrap_or(trimmed);
    let (key_id, _) = rest.split_once(':')?;
    if key_id.len() == 8 && key_id.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(key_id.to_ascii_lowercase())
    } else {
        None
    }
}

fn constant_time_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct KeyringFile {
    version: u32,
    keys: Vec<KeyringEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct KeyringEntry {
    key_id: String,
    key_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyLoadError {
    NotFound,
    /// Transient or OS-level I/O error (e.g. AV sharing violation) after retries.
    /// Must NEVER trigger key rotation.
    TransientIo(String),
    /// Definitive corruption or DPAPI unprotect failure / wrong key length.
    /// Eligible for rotation while preserving prior keys in the keyring.
    Definitive(String),
}

impl KeyLoadError {
    fn into_message(self) -> String {
        match self {
            KeyLoadError::NotFound => "ไม่พบไฟล์กุญแจลงนามคลิป".to_string(),
            KeyLoadError::TransientIo(msg) | KeyLoadError::Definitive(msg) => msg,
        }
    }
}

pub fn keyring_path_for(key_path: &Path) -> PathBuf {
    key_path.with_file_name("record-keyring.bin")
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum KeyringLoadStatus {
    NotFound,
    Loaded(Vec<(String, [u8; KEY_LEN])>),
    TransientIo(String),
    Corrupt(String),
}

impl KeyringLoadStatus {
    fn prior_key_id(&self) -> Option<String> {
        match self {
            KeyringLoadStatus::Loaded(entries) => entries.last().map(|(id, _)| id.clone()),
            _ => None,
        }
    }
}

fn load_keyring_entries(
    keyring_path: &Path,
    attempts: u32,
    delay: Duration,
) -> KeyringLoadStatus {
    load_keyring_entries_with_io(
        keyring_path,
        attempts,
        delay,
        |p| fs::symlink_metadata(p).map(|m| (m.file_type().is_symlink(), m.is_file(), m.len())),
        |p| fs::read(p),
        unprotect,
    )
}

fn load_keyring_entries_with_io<FStat, FRead, FUnprotect>(
    keyring_path: &Path,
    attempts: u32,
    delay: Duration,
    mut stat_fn: FStat,
    mut read_fn: FRead,
    mut unprotect_fn: FUnprotect,
) -> KeyringLoadStatus
where
    FStat: FnMut(&Path) -> std::io::Result<(bool, bool, u64)>,
    FRead: FnMut(&Path) -> std::io::Result<Vec<u8>>,
    FUnprotect: FnMut(&[u8]) -> Result<Vec<u8>, String>,
{
    let (is_symlink, is_file, len) = match retry_io(attempts, delay, || stat_fn(keyring_path)) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return KeyringLoadStatus::NotFound;
        }
        Err(err) => {
            tracing::warn!("failed to stat keyring {:?}: {err}", keyring_path);
            return KeyringLoadStatus::TransientIo(format!(
                "ตรวจไฟล์ keyring ไม่สำเร็จ: {err}"
            ));
        }
    };
    if is_symlink || !is_file || len > MAX_KEYRING_FILE_BYTES {
        tracing::warn!("corrupt or invalid keyring file {:?}", keyring_path);
        return KeyringLoadStatus::Corrupt("ไฟล์ keyring ไม่ถูกต้อง".to_string());
    }
    let stored = match retry_io(attempts, delay, || read_fn(keyring_path)) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return KeyringLoadStatus::NotFound;
        }
        Err(err) => {
            tracing::warn!("failed to read keyring {:?}: {err}", keyring_path);
            return KeyringLoadStatus::TransientIo(format!(
                "อ่านไฟล์ keyring ไม่สำเร็จ: {err}"
            ));
        }
    };
    let raw = match unprotect_fn(&stored) {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!("failed to unprotect keyring {:?}: {err}", keyring_path);
            return KeyringLoadStatus::Corrupt(format!(
                "ถอดรหัสไฟล์ keyring ไม่สำเร็จ: {err}"
            ));
        }
    };
    let parsed: KeyringFile = match serde_json::from_slice(&raw) {
        Ok(kr) => kr,
        Err(err) => {
            tracing::warn!("failed to parse keyring {:?}: {err}", keyring_path);
            return KeyringLoadStatus::Corrupt(format!(
                "อ่านโครงสร้างไฟล์ keyring ไม่สำเร็จ: {err}"
            ));
        }
    };
    if parsed.version != KEYRING_FORMAT_VERSION {
        tracing::warn!(
            "unsupported keyring version {} in {:?}",
            parsed.version,
            keyring_path
        );
        return KeyringLoadStatus::Corrupt(format!(
            "เวอร์ชันไฟล์ keyring ไม่รองรับ ({})",
            parsed.version
        ));
    }

    let total_entries = parsed.keys.len();
    let mut out = Vec::new();
    let mut seen = BTreeMap::new();
    for entry in parsed.keys {
        let Some(bytes) = from_hex_32(&entry.key_hex) else {
            continue;
        };
        let derived_id = compute_key_id(&bytes);
        if derived_id != entry.key_id.trim().to_ascii_lowercase() {
            continue;
        }
        if seen.insert(derived_id.clone(), bytes).is_none() {
            out.push((derived_id, bytes));
        }
    }
    if total_entries > 0 && out.is_empty() {
        tracing::warn!("keyring {:?} contained no valid key entries", keyring_path);
        return KeyringLoadStatus::Corrupt("ไม่มีข้อมูลกุญแจที่ใช้งานได้ในไฟล์ keyring".to_string());
    }
    KeyringLoadStatus::Loaded(out)
}

fn corrupt_keyring_backup_path(keyring_path: &Path) -> PathBuf {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let candidate = keyring_path.with_file_name(format!("record-keyring.bin.corrupt.{ts}"));
    if !candidate.exists() {
        candidate
    } else {
        keyring_path.with_file_name(format!(
            "record-keyring.bin.corrupt.{ts}.{}",
            uuid::Uuid::new_v4().simple()
        ))
    }
}

fn save_keyring_entries(
    keyring_path: &Path,
    entries: &[(String, [u8; KEY_LEN])],
) -> Result<(), String> {
    if let Some(parent) = keyring_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("สร้างโฟลเดอร์ keyring ไม่สำเร็จ: {e}"))?;
    }
    let payload = KeyringFile {
        version: KEYRING_FORMAT_VERSION,
        keys: entries
            .iter()
            .map(|(id, bytes)| KeyringEntry {
                key_id: id.clone(),
                key_hex: to_hex(bytes),
            })
            .collect(),
    };
    let json = serde_json::to_vec(&payload)
        .map_err(|e| format!("แปลงข้อมูล keyring ไม่สำเร็จ: {e}"))?;
    let protected = protect(&json)?;
    let parent = keyring_path
        .parent()
        .ok_or_else(|| "เส้นทางไฟล์ keyring ไม่ถูกต้อง".to_string())?;
    let tmp_path = parent.join(format!(
        ".record-keyring.{}.tmp",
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
        rename_with_retry(&tmp_path, keyring_path)?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("บันทึกไฟล์ keyring ไม่สำเร็จ: {err}"));
    }
    Ok(())
}

fn write_new_key_file(path: &Path, key: &[u8; KEY_LEN]) -> Result<(), String> {
    let protected = protect(key)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("สร้างโฟลเดอร์กุญแจลงนามคลิปไม่สำเร็จ: {e}"))?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("สร้างไฟล์กุญแจลงนามคลิปไม่สำเร็จ: {e}"))?;
    file.write_all(&protected)
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("บันทึกไฟล์กุญแจลงนามคลิปไม่สำเร็จ: {e}"))?;
    Ok(())
}

fn read_key_with_io<FStat, FRead, FUnprotect>(
    path: &Path,
    attempts: u32,
    delay: Duration,
    mut stat_fn: FStat,
    mut read_fn: FRead,
    mut unprotect_fn: FUnprotect,
) -> Result<[u8; KEY_LEN], KeyLoadError>
where
    FStat: FnMut(&Path) -> std::io::Result<(bool, bool, u64)>,
    FRead: FnMut(&Path) -> std::io::Result<Vec<u8>>,
    FUnprotect: FnMut(&[u8]) -> Result<Vec<u8>, String>,
{
    let (is_symlink, is_file, len) = match retry_io(attempts, delay, || stat_fn(path)) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(KeyLoadError::NotFound);
        }
        Err(err) => {
            return Err(KeyLoadError::TransientIo(format!(
                "ตรวจไฟล์กุญแจลงนามคลิปไม่สำเร็จ: {err}"
            )));
        }
    };

    if is_symlink || !is_file || len > MAX_KEY_FILE_BYTES {
        return Err(KeyLoadError::Definitive(
            "ไฟล์กุญแจลงนามคลิปไม่ถูกต้อง".to_string(),
        ));
    }

    let stored = match retry_io(attempts, delay, || read_fn(path)) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(KeyLoadError::NotFound);
        }
        Err(err) => {
            return Err(KeyLoadError::TransientIo(format!(
                "อ่านไฟล์กุญแจลงนามคลิปไม่สำเร็จ: {err}"
            )));
        }
    };

    let raw = unprotect_fn(&stored).map_err(KeyLoadError::Definitive)?;
    let key: [u8; KEY_LEN] = raw
        .as_slice()
        .try_into()
        .map_err(|_| KeyLoadError::Definitive("ไฟล์กุญแจลงนามคลิปเสียหาย".to_string()))?;
    Ok(key)
}

#[derive(Clone)]
pub struct RecordSigner {
    key: [u8; KEY_LEN],
    keyring: BTreeMap<String, [u8; KEY_LEN]>,
    key_rotated_from: Option<String>,
    was_missing_key_file: bool,
}

impl RecordSigner {
    pub fn from_key(key: [u8; KEY_LEN]) -> Self {
        let mut keyring = BTreeMap::new();
        keyring.insert(compute_key_id(&key), key);
        Self {
            key,
            keyring,
            key_rotated_from: None,
            was_missing_key_file: false,
        }
    }

    /// Constructs a signer with an active key and a list of trusted prior keys (keyring).
    pub fn from_keys(active: [u8; KEY_LEN], prior_keys: &[[u8; KEY_LEN]]) -> Self {
        let mut keyring = BTreeMap::new();
        for prior in prior_keys {
            keyring.insert(compute_key_id(prior), *prior);
        }
        keyring.insert(compute_key_id(&active), active);
        Self {
            key: active,
            keyring,
            key_rotated_from: prior_keys.last().map(compute_key_id),
            was_missing_key_file: false,
        }
    }

    /// Returns a rotated signer that keeps all prior keys (including the current one)
    /// in its keyring while switching active signing to `new_key`.
    pub fn rotate_with_key(&self, new_key: [u8; KEY_LEN]) -> Self {
        let mut keyring = self.keyring.clone();
        let prev_id = self.key_id();
        keyring.insert(compute_key_id(&new_key), new_key);
        Self {
            key: new_key,
            keyring,
            key_rotated_from: Some(prev_id),
            was_missing_key_file: false,
        }
    }

    fn build_with_keyring(
        active: [u8; KEY_LEN],
        keyring_status: KeyringLoadStatus,
        keyring_path: &Path,
        key_rotated_from: Option<String>,
        was_missing_key_file: bool,
    ) -> Result<Self, String> {
        let active_id = compute_key_id(&active);
        let mut entries = match keyring_status {
            KeyringLoadStatus::NotFound => {
                let fresh = vec![(active_id.clone(), active)];
                if let Err(err) = save_keyring_entries(keyring_path, &fresh) {
                    tracing::warn!("could not persist keyring {:?}: {err}", keyring_path);
                }
                fresh
            }
            KeyringLoadStatus::Loaded(mut loaded) => {
                let already_in_keyring = loaded.iter().any(|(id, _)| id == &active_id);
                if !already_in_keyring {
                    loaded.push((active_id.clone(), active));
                    if let Err(err) = save_keyring_entries(keyring_path, &loaded) {
                        tracing::warn!("could not persist keyring {:?}: {err}", keyring_path);
                    }
                }
                loaded
            }
            KeyringLoadStatus::TransientIo(msg) => {
                tracing::warn!(
                    "refusing to overwrite keyring {:?} after transient I/O error: {msg}",
                    keyring_path
                );
                return Err(msg);
            }
            KeyringLoadStatus::Corrupt(reason) => {
                let aside = corrupt_keyring_backup_path(keyring_path);
                rename_with_retry(keyring_path, &aside).map_err(|e| {
                    format!("{reason}; ย้ายไฟล์ keyring เดิมออกไม่สำเร็จ: {e}")
                })?;
                tracing::warn!(
                    "renamed corrupt keyring {:?} to {:?} before writing fresh keyring ({reason})",
                    keyring_path,
                    aside
                );
                let fresh = vec![(active_id.clone(), active)];
                if let Err(err) = save_keyring_entries(keyring_path, &fresh) {
                    tracing::warn!("could not persist fresh keyring {:?}: {err}", keyring_path);
                }
                fresh
            }
        };

        if !entries.iter().any(|(id, _)| id == &active_id) {
            entries.push((active_id.clone(), active));
        }
        let mut keyring = BTreeMap::new();
        for (id, bytes) in entries {
            keyring.insert(id, bytes);
        }
        keyring.insert(active_id, active);
        Ok(Self {
            key: active,
            keyring,
            key_rotated_from,
            was_missing_key_file,
        })
    }

    /// Loads the key from `path` (retrying transient I/O errors), creating and persisting
    /// a fresh random key when the file does not exist yet. Returns an error (instead of
    /// silently rotating the key) when the file exists but cannot be read or unwrapped.
    pub fn load_or_create(path: &Path) -> Result<Self, String> {
        Self::load_or_create_with_io(
            path,
            KEY_IO_RETRY_ATTEMPTS,
            KEY_IO_RETRY_DELAY,
            |p| fs::symlink_metadata(p).map(|m| (m.file_type().is_symlink(), m.is_file(), m.len())),
            |p| fs::read(p),
            unprotect,
        )
    }

    fn load_or_create_with_io<FStat, FRead, FUnprotect>(
        path: &Path,
        attempts: u32,
        delay: Duration,
        stat_fn: FStat,
        read_fn: FRead,
        unprotect_fn: FUnprotect,
    ) -> Result<Self, String>
    where
        FStat: FnMut(&Path) -> std::io::Result<(bool, bool, u64)>,
        FRead: FnMut(&Path) -> std::io::Result<Vec<u8>>,
        FUnprotect: FnMut(&[u8]) -> Result<Vec<u8>, String>,
    {
        let keyring_path = keyring_path_for(path);
        match read_key_with_io(path, attempts, delay, stat_fn, read_fn, unprotect_fn) {
            Ok(key) => {
                let status = load_keyring_entries(&keyring_path, attempts, delay);
                Self::build_with_keyring(key, status, &keyring_path, None, false)
            }
            Err(KeyLoadError::NotFound) => {
                let status = load_keyring_entries(&keyring_path, attempts, delay);
                if let KeyringLoadStatus::TransientIo(msg) = status {
                    return Err(msg);
                }
                let prior_id = status.prior_key_id();
                let key = random_key();
                write_new_key_file(path, &key)?;
                Self::build_with_keyring(key, status, &keyring_path, prior_id, true)
            }
            Err(err) => Err(err.into_message()),
        }
    }

    /// Like [`load_or_create`](Self::load_or_create), but rotates the key ONLY on a
    /// definitive failure (DPAPI unprotect error or invalid key file/length). Transient
    /// I/O errors (such as antivirus sharing violations) are retried and returned as an
    /// error instead of rotating the key. Prior keys are retained in `record-keyring.bin`.
    pub fn load_or_rotate(path: &Path) -> Result<(Self, Option<String>), String> {
        Self::load_or_rotate_with_io(
            path,
            KEY_IO_RETRY_ATTEMPTS,
            KEY_IO_RETRY_DELAY,
            |p| fs::symlink_metadata(p).map(|m| (m.file_type().is_symlink(), m.is_file(), m.len())),
            |p| fs::read(p),
            unprotect,
        )
    }

    fn load_or_rotate_with_io<FStat, FRead, FUnprotect>(
        path: &Path,
        attempts: u32,
        delay: Duration,
        stat_fn: FStat,
        read_fn: FRead,
        unprotect_fn: FUnprotect,
    ) -> Result<(Self, Option<String>), String>
    where
        FStat: FnMut(&Path) -> std::io::Result<(bool, bool, u64)>,
        FRead: FnMut(&Path) -> std::io::Result<Vec<u8>>,
        FUnprotect: FnMut(&[u8]) -> Result<Vec<u8>, String>,
    {
        let keyring_path = keyring_path_for(path);
        match read_key_with_io(path, attempts, delay, stat_fn, read_fn, unprotect_fn) {
            Ok(key) => {
                let status = load_keyring_entries(&keyring_path, attempts, delay);
                let signer = Self::build_with_keyring(key, status, &keyring_path, None, false)?;
                Ok((signer, None))
            }
            Err(KeyLoadError::NotFound) => {
                let status = load_keyring_entries(&keyring_path, attempts, delay);
                if let KeyringLoadStatus::TransientIo(msg) = status {
                    return Err(msg);
                }
                let prior_id = status.prior_key_id();
                let key = random_key();
                write_new_key_file(path, &key)?;
                let new_id = compute_key_id(&key);
                let signer = Self::build_with_keyring(
                    key,
                    status,
                    &keyring_path,
                    prior_id.clone(),
                    true,
                )?;
                let rotation_detail = prior_id.map(|old| {
                    format!("from={old} to={new_id} reason=record-key.bin missing")
                });
                Ok((signer, rotation_detail))
            }
            Err(KeyLoadError::TransientIo(msg)) => {
                // Never rotate on transient I/O errors (e.g. AV lock); fail so the key stays intact.
                Err(msg)
            }
            Err(KeyLoadError::Definitive(reason)) => {
                let status = load_keyring_entries(&keyring_path, attempts, delay);
                if let KeyringLoadStatus::TransientIo(msg) = status {
                    return Err(msg);
                }
                let prior_id = status.prior_key_id();
                let aside = path.with_extension(format!(
                    "bin.unreadable-{}",
                    uuid::Uuid::new_v4().simple()
                ));
                rename_with_retry(path, &aside).map_err(|e| {
                    format!("{reason}; ย้ายไฟล์กุญแจเดิมออกไม่สำเร็จ: {e}")
                })?;
                let key = random_key();
                write_new_key_file(path, &key)?;
                let new_id = compute_key_id(&key);
                let signer = Self::build_with_keyring(
                    key,
                    status,
                    &keyring_path,
                    prior_id.clone(),
                    false,
                )?;
                let detail = match prior_id {
                    Some(old) => format!("from={old} to={new_id} reason={reason}"),
                    None => format!("to={new_id} reason={reason}"),
                };
                Ok((signer, Some(detail)))
            }
        }
    }

    /// Short identifier of the active key, stored with every MAC.
    pub fn key_id(&self) -> String {
        compute_key_id(&self.key)
    }

    /// Previous key ID when this signer was produced by a key rotation.
    pub fn key_rotated_from(&self) -> Option<&str> {
        self.key_rotated_from.as_deref()
    }

    /// True when `record-key.bin` was not found and had to be freshly generated.
    pub fn was_missing_key_file(&self) -> bool {
        self.was_missing_key_file
    }

    /// Returns `true` if `key_id` is either the active key or a trusted historical key in the keyring.
    pub fn has_key_id(&self, key_id: &str) -> bool {
        self.keyring
            .contains_key(&key_id.trim().to_ascii_lowercase())
    }

    /// Lists all trusted key IDs (active + historical keyring).
    pub fn keyring_ids(&self) -> Vec<String> {
        self.keyring.keys().cloned().collect()
    }

    /// Returns `<key_id>:<hex hmac>`.
    pub fn sign(&self, msg: &str) -> String {
        format!(
            "{}:{}",
            self.key_id(),
            to_hex(&hmac_sha256(&self.key, msg.as_bytes()))
        )
    }

    /// Verifies `tagged_mac` against the active key and any historical keys in the keyring.
    /// Returns `MacCheck::OtherKey` only when the key ID is not in the trusted keyring at all.
    pub fn check(&self, msg: &str, tagged_mac: &str) -> MacCheck {
        let tagged = tagged_mac.trim().to_ascii_lowercase();
        let Some((key_id, mac)) = tagged.split_once(':') else {
            return MacCheck::Invalid;
        };
        if key_id.len() != 8
            || !key_id.chars().all(|c| c.is_ascii_hexdigit())
            || mac.len() != 64
            || !mac.chars().all(|c| c.is_ascii_hexdigit())
        {
            return MacCheck::Invalid;
        }
        let Some(key_bytes) = self.keyring.get(key_id) else {
            return MacCheck::OtherKey;
        };
        let expected = to_hex(&hmac_sha256(key_bytes, msg.as_bytes()));
        if constant_time_eq_bytes(expected.as_bytes(), mac.as_bytes()) {
            MacCheck::Valid
        } else {
            MacCheck::Invalid
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacCheck {
    Valid,
    Invalid,
    /// Signed with a key ID not present in the active key or trusted keyring.
    OtherKey,
}

fn random_key() -> [u8; KEY_LEN] {
    // uuid v4 draws from the OS CSPRNG (getrandom); two of them give 244 random bits.
    let mut key = [0u8; KEY_LEN];
    key[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    key[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    key
}

#[cfg(target_os = "windows")]
pub(crate) fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len())
            .map_err(|_| "ข้อมูลที่ต้องการเข้ารหัสยาวเกินไป".to_string())?,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input,
            PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("เข้ารหัสข้อมูลด้วย DPAPI ไม่สำเร็จ: {e}"))?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
        Ok(bytes)
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len())
            .map_err(|_| "ข้อมูลที่เข้ารหัสยาวเกินไป".to_string())?,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("ถอดรหัสข้อมูล (DPAPI) ไม่สำเร็จ: {e}"))?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
        Ok(bytes)
    }
}

// Non-Windows builds are only used for development and unit tests; the key is stored
// as-is because DPAPI is unavailable there.
#[cfg(not(target_os = "windows"))]
pub(crate) fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "packing-cam-{tag}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn hmac_sha256_matches_rfc4231_vectors() {
        // RFC 4231 test case 2
        assert_eq!(
            to_hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // RFC 4231 test case 1
        assert_eq!(
            to_hex(&hmac_sha256(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn signer_detects_modified_messages_and_retains_keyring_across_rotation() {
        let dir = temp_dir("key-ring");
        let key_path = dir.join("record-key.bin");

        let first = RecordSigner::load_or_create(&key_path).unwrap();
        assert!(first.was_missing_key_file());
        let mac = first.sign("pcam-v1\nORD-1");
        assert!(mac.starts_with(&format!("{}:", first.key_id())));
        assert_eq!(first.check("pcam-v1\nORD-1", &mac), MacCheck::Valid);
        assert_eq!(first.check("pcam-v1\nORD-2", &mac), MacCheck::Invalid);
        assert_eq!(
            first.check("pcam-v1\nORD-1", "no-separator"),
            MacCheck::Invalid
        );

        let reloaded = RecordSigner::load_or_create(&key_path).unwrap();
        assert!(!reloaded.was_missing_key_file());
        assert_eq!(reloaded.check("pcam-v1\nORD-1", &mac), MacCheck::Valid);

        // Corrupt the active key file -> definitive failure -> rotates while keeping old key in keyring.
        fs::write(&key_path, b"short").unwrap();
        assert!(RecordSigner::load_or_create(&key_path).is_err());

        let (rotated, reason) = RecordSigner::load_or_rotate(&key_path).unwrap();
        let reason_str = reason.expect("definitive corruption must report rotation reason");
        assert!(reason_str.contains(&format!("from={}", first.key_id())));
        assert!(reason_str.contains(&format!("to={}", rotated.key_id())));
        assert_eq!(rotated.key_rotated_from(), Some(first.key_id().as_str()));
        assert_ne!(rotated.key_id(), first.key_id());

        // Old MAC remains cryptographically verifiable via keyring!
        assert_eq!(rotated.check("pcam-v1\nORD-1", &mac), MacCheck::Valid);
        assert_eq!(rotated.check("pcam-v1\nORD-2", &mac), MacCheck::Invalid);

        // Unknown / forged key_id NOT in keyring returns OtherKey.
        let forged = format!("deadbeef:{}", "0".repeat(64));
        assert_eq!(rotated.check("pcam-v1\nORD-1", &forged), MacCheck::OtherKey);

        // Subsequent load does not rotate again and still retains both keys in keyring.
        let (same, none) = RecordSigner::load_or_rotate(&key_path).unwrap();
        assert!(none.is_none());
        assert_eq!(same.key_id(), rotated.key_id());
        assert_eq!(same.check("pcam-v1\nORD-1", &mac), MacCheck::Valid);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transient_io_error_retries_and_never_rotates_key() {
        let dir = temp_dir("key-transient");
        let key_path = dir.join("record-key.bin");
        let original = RecordSigner::load_or_create(&key_path).unwrap();
        let original_bytes = fs::read(&key_path).unwrap();

        // 1) Transient sharing violation that recovers on attempt #3 -> succeeds without rotating.
        let mut reads = 0u32;
        let (recovered, rotated_reason) = RecordSigner::load_or_rotate_with_io(
            &key_path,
            5,
            Duration::ZERO,
            |_| Ok((false, true, original_bytes.len() as u64)),
            |_| {
                reads += 1;
                if reads < 3 {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "AV lock",
                    ))
                } else {
                    Ok(original_bytes.clone())
                }
            },
            unprotect,
        )
        .unwrap();
        assert_eq!(reads, 3);
        assert!(rotated_reason.is_none());
        assert_eq!(recovered.key_id(), original.key_id());

        // 2) Persistent transient I/O error exhausting all 5 retries -> MUST return Err,
        //    MUST NOT rename aside or rotate the key file!
        let mut failing_reads = 0u32;
        let err = RecordSigner::load_or_rotate_with_io(
            &key_path,
            5,
            Duration::ZERO,
            |_| Ok((false, true, original_bytes.len() as u64)),
            |_| {
                failing_reads += 1;
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "persistent sharing violation",
                ))
            },
            unprotect,
        );
        assert_eq!(failing_reads, 5);
        assert!(err.is_err());
        // Original key file is completely untouched!
        assert_eq!(fs::read(&key_path).unwrap(), original_bytes);

        // 3) Definitive DPAPI unprotect failure DOES rotate while preserving prior key in keyring.
        let (rotated, reason) = RecordSigner::load_or_rotate_with_io(
            &key_path,
            5,
            Duration::ZERO,
            |_| Ok((false, true, original_bytes.len() as u64)),
            |_| Ok(original_bytes.clone()),
            |_| Err("DPAPI CryptUnprotectData failed".to_string()),
        )
        .unwrap();
        assert!(reason.unwrap().contains(&format!("from={}", original.key_id())));
        assert_ne!(rotated.key_id(), original.key_id());
        assert!(rotated.has_key_id(&original.key_id()));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_key_file_with_existing_keyring_reports_rotation_and_keeps_old_key() {
        let dir = temp_dir("key-missing");
        let key_path = dir.join("record-key.bin");
        let first = RecordSigner::load_or_create(&key_path).unwrap();
        let mac = first.sign("msg");

        // Delete record-key.bin while record-keyring.bin still exists.
        fs::remove_file(&key_path).unwrap();
        let (next, reason) = RecordSigner::load_or_rotate(&key_path).unwrap();
        assert!(next.was_missing_key_file());
        assert_eq!(next.key_rotated_from(), Some(first.key_id().as_str()));
        assert!(reason.unwrap().contains(&format!("from={}", first.key_id())));
        assert_eq!(next.check("msg", &mac), MacCheck::Valid);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_key_id_supports_v1_and_v2_macs() {
        assert_eq!(
            extract_key_id("a1b2c3d4:001122"),
            Some("a1b2c3d4".to_string())
        );
        assert_eq!(
            extract_key_id("v2:A1B2C3D4:001122"),
            Some("a1b2c3d4".to_string())
        );
        assert_eq!(extract_key_id("v2:short:001122"), None);
        assert_eq!(extract_key_id("not-tagged"), None);
    }

    #[test]
    fn t22_transient_io_on_keyring_refuses_overwrite_and_preserves_prior_keys() {
        let dir = temp_dir("keyring-transient");
        let key_path = dir.join("record-key.bin");
        let keyring_path = keyring_path_for(&key_path);

        let first = RecordSigner::load_or_create(&key_path).unwrap();
        let old_mac = first.sign("legacy-msg");
        // Corrupt active key so rotation occurs and keyring holds [first, rotated].
        fs::write(&key_path, b"bad").unwrap();
        let (rotated, _) = RecordSigner::load_or_rotate(&key_path).unwrap();
        let original_keyring_bytes = fs::read(&keyring_path).unwrap();
        assert!(rotated.has_key_id(&first.key_id()));

        // Transient I/O failure on keyring MUST return TransientIo and never overwrite keyring.
        let status = load_keyring_entries_with_io(
            &keyring_path,
            3,
            Duration::ZERO,
            |_| Ok((false, true, original_keyring_bytes.len() as u64)),
            |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "AV lock on keyring",
                ))
            },
            unprotect,
        );
        assert!(matches!(status, KeyringLoadStatus::TransientIo(_)));

        let active_key: [u8; KEY_LEN] = unprotect(&fs::read(&key_path).unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let err = RecordSigner::build_with_keyring(active_key, status, &keyring_path, None, false);
        assert!(err.is_err());
        assert_eq!(fs::read(&keyring_path).unwrap(), original_keyring_bytes);

        // Once lock clears, both keys remain intact and verifiable.
        let (reloaded, reason) = RecordSigner::load_or_rotate(&key_path).unwrap();
        assert!(reason.is_none());
        assert_eq!(reloaded.check("legacy-msg", &old_mac), MacCheck::Valid);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn t22_corrupt_keyring_is_renamed_aside_before_writing_fresh_keyring() {
        let dir = temp_dir("keyring-corrupt");
        let key_path = dir.join("record-key.bin");
        let keyring_path = keyring_path_for(&key_path);

        let signer = RecordSigner::load_or_create(&key_path).unwrap();
        let corrupt_payload = b"{not-valid-json";
        fs::write(&keyring_path, corrupt_payload).unwrap();

        let (reloaded, reason) = RecordSigner::load_or_rotate(&key_path).unwrap();
        assert!(reason.is_none());
        assert_eq!(reloaded.key_id(), signer.key_id());

        let backups: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name.starts_with("record-keyring.bin.corrupt."))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(dir.join(&backups[0])).unwrap(), corrupt_payload);

        // Fresh keyring is valid JSON with active key.
        assert!(matches!(
            load_keyring_entries(&keyring_path, 1, Duration::ZERO),
            KeyringLoadStatus::Loaded(entries) if entries.len() == 1 && entries[0].0 == signer.key_id()
        ));

        let _ = fs::remove_dir_all(&dir);
    }
}

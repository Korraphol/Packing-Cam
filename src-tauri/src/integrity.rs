//! Tamper-evidence helpers: HMAC-SHA256 over clip records and audit-log entries.
//!
//! The 32-byte key lives next to the database. On Windows it is wrapped with DPAPI
//! (`CryptProtectData`, current-user scope) so copying the key file to another
//! account or machine does not reveal it. This detects edits made to the SQLite file
//! or video files without the app; a process running as the same Windows user can
//! still unwrap the key, so stronger guarantees need an off-machine anchor (see
//! `docs/10-security-review.md`, G7).

use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

const KEY_LEN: usize = 32;
const BLOCK_LEN: usize = 64;
const MAX_KEY_FILE_BYTES: u64 = 4096;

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

#[derive(Clone)]
pub struct RecordSigner {
    key: [u8; KEY_LEN],
}

impl RecordSigner {
    pub fn from_key(key: [u8; KEY_LEN]) -> Self {
        Self { key }
    }

    /// Loads the key from `path`, creating and persisting a fresh random key when the
    /// file does not exist yet. Returns an error (instead of silently rotating the key)
    /// when the file exists but cannot be read or unwrapped, so existing signatures are
    /// not invalidated by accident.
    pub fn load_or_create(path: &Path) -> Result<Self, String> {
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_KEY_FILE_BYTES
                {
                    return Err("ไฟล์กุญแจลงนามคลิปไม่ถูกต้อง".to_string());
                }
                let stored = fs::read(path)
                    .map_err(|e| format!("อ่านไฟล์กุญแจลงนามคลิปไม่สำเร็จ: {e}"))?;
                let raw = unprotect(&stored)?;
                let key: [u8; KEY_LEN] = raw
                    .as_slice()
                    .try_into()
                    .map_err(|_| "ไฟล์กุญแจลงนามคลิปเสียหาย".to_string())?;
                Ok(Self { key })
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let key = random_key();
                let protected = protect(&key)?;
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
                Ok(Self { key })
            }
            Err(err) => Err(format!("ตรวจไฟล์กุญแจลงนามคลิปไม่สำเร็จ: {err}")),
        }
    }

    /// Like [`load_or_create`](Self::load_or_create), but when the existing key file can
    /// no longer be read (for example DPAPI fails after a profile move or an admin
    /// password reset) it is renamed aside and a new key is created, so recording keeps
    /// working. Returns the reason when the key was rotated.
    pub fn load_or_rotate(path: &Path) -> Result<(Self, Option<String>), String> {
        match Self::load_or_create(path) {
            Ok(signer) => Ok((signer, None)),
            Err(reason) => {
                let aside = path.with_extension(format!(
                    "bin.unreadable-{}",
                    uuid::Uuid::new_v4().simple()
                ));
                fs::rename(path, &aside).map_err(|e| {
                    format!("{reason}; ย้ายไฟล์กุญแจเดิมออกไม่สำเร็จ: {e}")
                })?;
                let signer = Self::load_or_create(path)?;
                Ok((signer, Some(reason)))
            }
        }
    }

    /// Short identifier of the key, stored with every MAC so records signed by an
    /// earlier (rotated) key are reported as unverifiable rather than tampered.
    pub fn key_id(&self) -> String {
        to_hex(&Sha256::digest(self.key)[..4])
    }

    /// Returns `<key_id>:<hex hmac>`.
    pub fn sign(&self, msg: &str) -> String {
        format!(
            "{}:{}",
            self.key_id(),
            to_hex(&hmac_sha256(&self.key, msg.as_bytes()))
        )
    }

    pub fn check(&self, msg: &str, tagged_mac: &str) -> MacCheck {
        let tagged = tagged_mac.trim().to_ascii_lowercase();
        let Some((key_id, mac)) = tagged.split_once(':') else {
            return MacCheck::Invalid;
        };
        if key_id != self.key_id() {
            return MacCheck::OtherKey;
        }
        let expected = to_hex(&hmac_sha256(&self.key, msg.as_bytes()));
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
    /// Signed with a different key (the key file was rotated).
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
        cbData: u32::try_from(data.len()).map_err(|_| "ข้อมูลที่ต้องการเข้ารหัสยาวเกินไป".to_string())?,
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
        cbData: u32::try_from(data.len()).map_err(|_| "ข้อมูลที่เข้ารหัสยาวเกินไป".to_string())?,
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
    fn signer_detects_modified_messages_and_persists_key() {
        let dir = std::env::temp_dir().join(format!("packing-cam-key-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let key_path = dir.join("record-key.bin");

        let first = RecordSigner::load_or_create(&key_path).unwrap();
        let mac = first.sign("pcam-v1\nORD-1");
        assert!(mac.starts_with(&format!("{}:", first.key_id())));
        assert_eq!(first.check("pcam-v1\nORD-1", &mac), MacCheck::Valid);
        assert_eq!(first.check("pcam-v1\nORD-2", &mac), MacCheck::Invalid);
        assert_eq!(first.check("pcam-v1\nORD-1", "no-separator"), MacCheck::Invalid);

        let reloaded = RecordSigner::load_or_create(&key_path).unwrap();
        assert_eq!(reloaded.check("pcam-v1\nORD-1", &mac), MacCheck::Valid);

        fs::write(&key_path, b"short").unwrap();
        assert!(RecordSigner::load_or_create(&key_path).is_err());

        let (rotated, reason) = RecordSigner::load_or_rotate(&key_path).unwrap();
        assert!(reason.is_some());
        assert_ne!(rotated.key_id(), first.key_id());
        assert_eq!(rotated.check("pcam-v1\nORD-1", &mac), MacCheck::OtherKey);
        let (same, none) = RecordSigner::load_or_rotate(&key_path).unwrap();
        assert!(none.is_none());
        assert_eq!(same.key_id(), rotated.key_id());

        let _ = fs::remove_dir_all(&dir);
    }
}

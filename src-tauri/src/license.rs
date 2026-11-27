use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, Utc};
use ed25519_dalek::{pkcs8::DecodePublicKey, Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

const PRODUCT: &str = "packing-cam";
pub const DEFAULT_PUBLIC_KEY_PEM: &str = include_str!("../../server/license-public.pem");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicensePayload {
    pub product: String,
    pub id: Option<String>,
    pub licensee: String,
    pub issued_at: Option<String>,
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredLicense {
    pub key: String,
    pub product: String,
    pub licensee: String,
    pub activated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseStatus {
    pub product: String,
    pub enforced: bool,
    pub licensed: bool,
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub licensee: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issued_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days_left: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activated_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LicenseError {
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for LicenseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

pub fn verify_license_key(key: &str, pub_pem: &str) -> Result<LicensePayload, LicenseError> {
    let trimmed = key.trim();
    let mut parts = trimmed.split('.');
    let body = parts.next().unwrap_or("");
    let sig_part = parts.next().unwrap_or("");
    if body.is_empty() || sig_part.is_empty() || parts.next().is_some() {
        return Err(LicenseError {
            code: "INVALID_KEY",
            message: "license key ไม่ถูกต้อง".to_string(),
        });
    }

    let payload_bytes = URL_SAFE_NO_PAD.decode(body).map_err(|_| LicenseError {
        code: "INVALID_KEY",
        message: "license key ไม่ถูกต้อง".to_string(),
    })?;
    let sig_bytes = URL_SAFE_NO_PAD.decode(sig_part).map_err(|_| LicenseError {
        code: "INVALID_SIGNATURE",
        message: "license key ไม่ผ่านการตรวจสอบ".to_string(),
    })?;

    let verifying_key = VerifyingKey::from_public_key_pem(pub_pem).map_err(|_| LicenseError {
        code: "INVALID_PUBLIC_KEY",
        message: "public key ของระบบไม่ถูกต้อง".to_string(),
    })?;

    let sig_array: [u8; 64] = sig_bytes.try_into().map_err(|_| LicenseError {
        code: "INVALID_SIGNATURE",
        message: "license key ไม่ผ่านการตรวจสอบ".to_string(),
    })?;
    let signature = Signature::from_bytes(&sig_array);

    verifying_key
        .verify(&payload_bytes, &signature)
        .map_err(|_| LicenseError {
            code: "INVALID_SIGNATURE",
            message: "license key ไม่ผ่านการตรวจสอบ".to_string(),
        })?;

    let payload: LicensePayload =
        serde_json::from_slice(&payload_bytes).map_err(|_| LicenseError {
            code: "INVALID_PAYLOAD",
            message: "ข้อมูล license ไม่ถูกต้อง".to_string(),
        })?;

    if payload.product != PRODUCT {
        return Err(LicenseError {
            code: "WRONG_PRODUCT",
            message: "license นี้ไม่ได้ออกให้ผลิตภัณฑ์นี้".to_string(),
        });
    }

    if payload.licensee.trim().is_empty() {
        return Err(LicenseError {
            code: "INVALID_PAYLOAD",
            message: "license ไม่มีชื่อผู้ถือ".to_string(),
        });
    }

    if let Some(ref exp_str) = payload.expires_at {
        let exp = DateTime::parse_from_rfc3339(exp_str)
            .map(|dt| dt.with_timezone(&Utc))
            .map_err(|_| LicenseError {
                code: "EXPIRED",
                message: "license หมดอายุแล้ว".to_string(),
            })?;
        if exp <= Utc::now() {
            return Err(LicenseError {
                code: "EXPIRED",
                message: "license หมดอายุแล้ว".to_string(),
            });
        }
    }

    Ok(payload)
}

pub fn read_license_status(license_file: &Path, enforced: bool) -> LicenseStatus {
    let base = LicenseStatus {
        product: PRODUCT.to_string(),
        enforced,
        licensed: false,
        valid: false,
        license_id: None,
        licensee: None,
        issued_at: None,
        expires_at: None,
        days_left: None,
        activated_at: None,
        reason: None,
        message: None,
    };

    let raw = match fs::read_to_string(license_file) {
        Ok(content) => content,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return LicenseStatus {
                reason: Some("NOT_ACTIVATED".to_string()),
                message: Some("ยังไม่ได้เปิดใช้งาน license".to_string()),
                ..base
            };
        }
        Err(_) => {
            return LicenseStatus {
                reason: Some("LICENSE_FILE_INVALID".to_string()),
                message: Some("อ่านไฟล์ license ไม่ได้".to_string()),
                ..base
            };
        }
    };

    let stored: StoredLicense = match serde_json::from_str(&raw) {
        Ok(val) => val,
        Err(_) => {
            return LicenseStatus {
                reason: Some("LICENSE_FILE_INVALID".to_string()),
                message: Some("อ่านไฟล์ license ไม่ได้".to_string()),
                ..base
            };
        }
    };

    match verify_license_key(&stored.key, DEFAULT_PUBLIC_KEY_PEM) {
        Ok(payload) => {
            let days_left = payload.expires_at.as_ref().and_then(|exp_str| {
                DateTime::parse_from_rfc3339(exp_str).ok().map(|dt| {
                    let secs = (dt.with_timezone(&Utc) - Utc::now()).num_seconds();
                    if secs <= 0 {
                        0
                    } else {
                        (secs + 86_399) / 86_400
                    }
                })
            });
            LicenseStatus {
                product: PRODUCT.to_string(),
                enforced,
                licensed: true,
                valid: true,
                license_id: payload.id,
                licensee: Some(payload.licensee),
                issued_at: payload.issued_at,
                expires_at: payload.expires_at,
                days_left,
                activated_at: Some(stored.activated_at),
                reason: None,
                message: None,
            }
        }
        Err(err) => LicenseStatus {
            reason: Some(err.code.to_string()),
            message: Some(err.message),
            ..base
        },
    }
}

pub fn activate_license(
    license_file: &Path,
    key: &str,
    enforced: bool,
) -> Result<LicenseStatus, String> {
    let payload = verify_license_key(key, DEFAULT_PUBLIC_KEY_PEM).map_err(|e| e.message)?;
    if let Some(parent) = license_file.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("สร้างโฟลเดอร์ license ไม่สำเร็จ: {e}"))?;
    }
    let stored = StoredLicense {
        key: key.trim().to_string(),
        product: PRODUCT.to_string(),
        licensee: payload.licensee,
        activated_at: Utc::now().to_rfc3339(),
    };
    let json = serde_json::to_string_pretty(&stored)
        .map_err(|e| format!("จัดรูปแบบ license ไม่สำเร็จ: {e}"))?;
    fs::write(license_file, json).map_err(|e| format!("บันทึกไฟล์ license ไม่สำเร็จ: {e}"))?;
    Ok(read_license_status(license_file, enforced))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{pkcs8::EncodePublicKey, Signer, SigningKey};

    fn sign_payload(payload: &LicensePayload, signing_key: &SigningKey) -> String {
        let json = serde_json::to_vec(payload).unwrap();
        let sig = signing_key.sign(&json);
        format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(json),
            URL_SAFE_NO_PAD.encode(sig.to_bytes())
        )
    }

    #[test]
    fn valid_and_tampered_license_keys() {
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let pub_pem = signing
            .verifying_key()
            .to_public_key_pem(ed25519_dalek::pkcs8::spki::der::pem::LineEnding::LF)
            .unwrap();

        let payload = LicensePayload {
            product: PRODUCT.to_string(),
            id: Some("lic-test".to_string()),
            licensee: "Packing QA".to_string(),
            issued_at: Some(Utc::now().to_rfc3339()),
            expires_at: Some((Utc::now() + chrono::Duration::days(10)).to_rfc3339()),
        };

        let key = sign_payload(&payload, &signing);
        let verified = verify_license_key(&key, &pub_pem).unwrap();
        assert_eq!(verified.licensee, "Packing QA");

        let tampered = format!("{}A.{}", &key[..10], key.split('.').nth(1).unwrap());
        let err = verify_license_key(&tampered, &pub_pem).unwrap_err();
        assert_eq!(err.code, "INVALID_SIGNATURE");
    }
}

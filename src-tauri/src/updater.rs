use crate::commands::AppState;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tauri::Emitter;
use tauri_plugin_updater::UpdaterExt;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckDto {
    pub current_version: String,
    pub available: bool,
    pub version: Option<String>,
    pub date: Option<String>,
    pub body: Option<String>,
    pub configured: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressEvent {
    pub stage: &'static str,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub percent: Option<u8>,
}

struct UpdateGuard(Arc<AtomicBool>);
impl Drop for UpdateGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub fn validate_updater_config_json(val: &serde_json::Value) -> Result<(), String> {
    let pubkey = val
        .get("pubkey")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if pubkey.is_empty() {
        return Err("ยังไม่ได้ตั้งค่า Public Key สำหรับระบบอัปเดต".to_string());
    }

    let endpoints = val
        .get("endpoints")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "ยังไม่ได้ตั้งค่า endpoints สำหรับระบบอัปเดต".to_string())?;
    if endpoints.is_empty() {
        return Err("รายการ endpoints สำหรับอัปเดตว่างเปล่า".to_string());
    }

    for entry in endpoints {
        let raw = entry
            .as_str()
            .map(str::trim)
            .ok_or_else(|| "รูปแบบ endpoint อัปเดตไม่ถูกต้อง".to_string())?;
        let parsed = url::Url::parse(raw)
            .map_err(|_| "รูปแบบ URL ของ endpoint อัปเดตไม่ถูกต้อง".to_string())?;
        if parsed.scheme() != "https" {
            return Err("endpoint อัปเดตต้องเป็น https:// เท่านั้น".to_string());
        }
    }

    Ok(())
}

pub fn is_updater_configured(app: &tauri::AppHandle) -> bool {
    let Some(val) = app.config().plugins.0.get("updater") else {
        return false;
    };
    validate_updater_config_json(val).is_ok()
}

pub fn compute_percent(downloaded: u64, total: Option<u64>) -> Option<u8> {
    let total = total?;
    if total == 0 {
        return None;
    }
    let pct = downloaded.saturating_mul(100) / total;
    Some(pct.min(100) as u8)
}

fn emit_progress(
    app: &tauri::AppHandle,
    stage: &'static str,
    downloaded: u64,
    total: Option<u64>,
) {
    let _ = app.emit(
        "update-progress",
        UpdateProgressEvent {
            stage,
            downloaded,
            total,
            percent: compute_percent(downloaded, total),
        },
    );
}

pub async fn check_update_impl(
    app: tauri::AppHandle,
    state: &AppState,
) -> Result<UpdateCheckDto, String> {
    let current_version = app.package_info().version.to_string();
    if !is_updater_configured(&app) {
        return Err(
            "ยังไม่ได้ตั้งค่า Public Key สำหรับระบบอัปเดต (ดูคู่มือ docs/09-auto-updater-and-uninstall.md)"
                .to_string(),
        );
    }

    let updater = app
        .updater_builder()
        .build()
        .map_err(|e| format!("เริ่มต้นตัวเช็กอัปเดตไม่สำเร็จ: {e}"))?;

    let update = updater
        .check()
        .await
        .map_err(|e| format!("ไม่สามารถเชื่อมต่อเซิร์ฟเวอร์อัปเดตได้: {e}"))?;

    if let Some(update) = update {
        let dto = UpdateCheckDto {
            current_version,
            available: true,
            version: Some(update.version.clone()),
            date: update.date.map(|d| d.to_string()),
            body: update.body.clone(),
            configured: true,
        };
        let mut pending = state.pending_update.lock().await;
        *pending = Some(update);
        Ok(dto)
    } else {
        let mut pending = state.pending_update.lock().await;
        *pending = None;
        Ok(UpdateCheckDto {
            current_version,
            available: false,
            version: None,
            date: None,
            body: None,
            configured: true,
        })
    }
}

pub async fn install_update_impl(app: tauri::AppHandle, state: &AppState) -> Result<(), String> {
    if state.engine.is_recording() {
        return Err("กรุณาจบคลิปที่กำลังอัดก่อนติดตั้งอัปเดต".to_string());
    }
    if !is_updater_configured(&app) {
        return Err(
            "ยังไม่ได้ตั้งค่า Public Key สำหรับระบบอัปเดต (ดูคู่มือ docs/09-auto-updater-and-uninstall.md)"
                .to_string(),
        );
    }

    if state
        .update_in_progress
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("กำลังดาวน์โหลดหรือติดตั้งอัปเดตอยู่แล้ว".to_string());
    }
    let _guard = UpdateGuard(state.update_in_progress.clone());

    let cached_update = {
        let mut pending = state.pending_update.lock().await;
        pending.take()
    };

    let update = match cached_update {
        Some(u) => u,
        None => {
            let updater = app
                .updater_builder()
                .build()
                .map_err(|e| format!("เริ่มต้นตัวเช็กอัปเดตไม่สำเร็จ: {e}"))?;
            match updater
                .check()
                .await
                .map_err(|e| format!("ไม่สามารถเช็กอัปเดตได้: {e}"))?
            {
                Some(u) => u,
                None => return Err("โปรแกรมเป็นเวอร์ชันล่าสุดอยู่แล้ว".to_string()),
            }
        }
    };

    emit_progress(&app, "downloading", 0, None);

    let downloaded = Arc::new(AtomicU64::new(0));
    let last_emitted_pct = Arc::new(AtomicU64::new(0));
    let dl_counter = downloaded.clone();
    let pct_tracker = last_emitted_pct.clone();
    let app_for_chunk = app.clone();
    let app_for_finish = app.clone();

    let bytes = update
        .download(
            move |chunk_len, content_len| {
                let total_dl =
                    dl_counter.fetch_add(chunk_len as u64, Ordering::Relaxed) + chunk_len as u64;
                let pct = compute_percent(total_dl, content_len).unwrap_or(0) as u64;
                let prev = pct_tracker.load(Ordering::Relaxed);
                if pct != prev || content_len.is_none() {
                    pct_tracker.store(pct, Ordering::Relaxed);
                    emit_progress(&app_for_chunk, "downloading", total_dl, content_len);
                }
            },
            move || {
                emit_progress(&app_for_finish, "installing", 0, None);
            },
        )
        .await
        .map_err(|e| {
            emit_progress(&app, "error", 0, None);
            format!("ดาวน์โหลดไฟล์อัปเดตไม่สำเร็จ: {e}")
        })?;

    if state.engine.is_recording() {
        emit_progress(&app, "error", 0, None);
        return Err("พบการอัดคลิปค้างอยู่ ยกเลิกการติดตั้งอัปเดตเพื่อป้องกันไฟล์เสียหาย".to_string());
    }

    emit_progress(&app, "installing", bytes.len() as u64, Some(bytes.len() as u64));
    let _ = state.engine.stop_camera();

    update.install(bytes).map_err(|e| {
        emit_progress(&app, "error", 0, None);
        format!("ติดตั้งอัปเดตไม่สำเร็จ (หรือลายเซ็นไม่ถูกต้อง): {e}")
    })?;

    emit_progress(&app, "restarting", 0, None);
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::{compute_percent, validate_updater_config_json};
    use serde_json::json;

    #[test]
    fn validate_updater_config_requires_non_empty_pubkey_and_https_endpoints() {
        assert!(validate_updater_config_json(&json!({
            "pubkey": "",
            "endpoints": ["https://github.com/Korraphol/Packing-Cam/releases/latest/download/latest.json"]
        }))
        .is_err());

        assert!(validate_updater_config_json(&json!({
            "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWdu",
            "endpoints": ["http://example.com/latest.json"]
        }))
        .is_err());

        assert!(validate_updater_config_json(&json!({
            "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWdu",
            "endpoints": []
        }))
        .is_err());

        assert!(validate_updater_config_json(&json!({
            "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWdu",
            "endpoints": ["https://github.com/Korraphol/Packing-Cam/releases/latest/download/latest.json"]
        }))
        .is_ok());
    }

    #[test]
    fn compute_percent_handles_zero_none_and_overflow() {
        assert_eq!(compute_percent(0, None), None);
        assert_eq!(compute_percent(100, Some(0)), None);
        assert_eq!(compute_percent(50, Some(200)), Some(25));
        assert_eq!(compute_percent(300, Some(200)), Some(100));
    }
}

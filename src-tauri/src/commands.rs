use crate::config::{
    build_video_rel_path, disk_free_bytes, ensure_dir_writable, validate_video_dir, AppConfig,
};
use crate::db::{Database, NewVideo, VideoRecord};
use crate::recorder::{
    ActualCameraFormat, CameraConfig, CameraDevice, CameraEngine, RecordingMeta,
};
use chrono::Local;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use tauri::{Manager, State};

pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub video_dir: Arc<RwLock<PathBuf>>,
    pub db: Arc<Database>,
    pub engine: CameraEngine,
    pub media_base_url: String,
    pub media_token: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInfo {
    pub mode: &'static str,
    pub preview_url: String,
    pub video_dir: String,
    pub retention_days: u32,
    pub disk_free_bytes: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct VideoItemDto {
    pub id: i64,
    pub order: String,
    pub operator: String,
    pub station: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_ms: u64,
    pub bytes: u64,
    pub file: String,
    pub url: String,
    pub created_at: String,
    pub pinned: bool,
    pub sha256: String,
}

#[derive(Debug, Serialize)]
pub struct VideoListDto {
    pub items: Vec<VideoItemDto>,
    pub retention_days: u32,
}

impl AppState {
    fn video_url(&self, rel_path: &str) -> String {
        format!(
            "{}/media/{}/videos/{}",
            self.media_base_url, self.media_token, rel_path
        )
    }

    fn map_record(&self, rec: VideoRecord) -> VideoItemDto {
        let url = self.video_url(&rec.rel_path);
        VideoItemDto {
            id: rec.id,
            order: rec.order,
            operator: rec.operator,
            station: rec.station,
            width: rec.width,
            height: rec.height,
            fps: rec.fps,
            duration_ms: rec.duration_ms,
            bytes: rec.bytes,
            file: rec.file,
            url,
            created_at: rec.created_at,
            pinned: rec.pinned,
            sha256: rec.sha256,
        }
    }
}

#[tauri::command]
pub fn get_runtime_info(state: State<'_, AppState>) -> Result<RuntimeInfo, String> {
    let cfg = state
        .config
        .lock()
        .map_err(|_| "config lock poisoned".to_string())?
        .clone();
    let free = disk_free_bytes(&cfg.video_dir);
    Ok(RuntimeInfo {
        mode: "tauri-windows-mf",
        preview_url: format!("{}/media/{}/preview.mjpeg", state.media_base_url, state.media_token),
        video_dir: cfg.video_dir.to_string_lossy().to_string(),
        retention_days: cfg.retention_days,
        disk_free_bytes: free,
    })
}

#[tauri::command]
pub fn list_cameras(state: State<'_, AppState>) -> Result<Vec<CameraDevice>, String> {
    state.engine.list_cameras()
}

#[tauri::command]
pub fn start_camera(
    state: State<'_, AppState>,
    device_id: String,
    width: u32,
    height: u32,
    fps: u32,
) -> Result<ActualCameraFormat, String> {
    if width != 0 && !(160..=4096).contains(&width) {
        return Err("ความกว้างวิดีโอไม่ถูกต้อง (160–4096)".to_string());
    }
    if height != 0 && !(120..=2160).contains(&height) {
        return Err("ความสูงวิดีโอไม่ถูกต้อง (120–2160)".to_string());
    }
    if fps != 0 && !(1..=120).contains(&fps) {
        return Err("ค่า FPS ไม่ถูกต้อง (1–120)".to_string());
    }
    let clean_device_id: String = device_id.trim().chars().take(512).collect();
    state.engine.start_camera(CameraConfig {
        device_id: clean_device_id,
        width,
        height,
        fps,
    })
}

#[tauri::command]
pub fn stop_camera(state: State<'_, AppState>) -> Result<(), String> {
    state.engine.stop_camera();
    Ok(())
}

#[tauri::command]
pub fn start_recording(
    state: State<'_, AppState>,
    order: String,
    operator: String,
    station: String,
) -> Result<(), String> {
    let trimmed_order = order.trim().to_string();
    if trimmed_order.is_empty() {
        return Err("ต้องระบุเลขออเดอร์".to_string());
    }
    if trimmed_order.chars().count() > 64 {
        return Err("เลขออเดอร์ยาวเกิน 64 ตัวอักษร".to_string());
    }
    if trimmed_order.chars().any(|c| c.is_control()) {
        return Err("เลขออเดอร์มีอักขระควบคุมที่ไม่อนุญาต".to_string());
    }

    let cfg = state
        .config
        .lock()
        .map_err(|_| "config lock poisoned".to_string())?
        .clone();

    let rel_path = build_video_rel_path(&trimmed_order, Local::now());
    let final_path = cfg.video_dir.join(&rel_path);

    state.engine.start_recording(RecordingMeta {
        order: trimmed_order,
        operator: operator.trim().chars().filter(|c| !c.is_control()).take(80).collect(),
        station: station.trim().chars().filter(|c| !c.is_control()).take(80).collect(),
        final_path,
        rel_path,
    })
}

#[tauri::command]
pub fn stop_recording(state: State<'_, AppState>) -> Result<VideoItemDto, String> {
    let completed = state.engine.stop_recording()?;
    let base_dir = state
        .video_dir
        .read()
        .map(|g| g.to_string_lossy().to_string())
        .unwrap_or_default();
    let inserted = state.db.insert_video(&NewVideo {
        order: completed.order,
        operator: completed.operator,
        station: completed.station,
        width: completed.width,
        height: completed.height,
        fps: completed.fps,
        duration_ms: completed.duration_ms,
        bytes: completed.bytes,
        rel_path: completed.rel_path,
        base_dir,
        created_at: completed.created_at,
        sha256: completed.sha256,
    })?;
    Ok(state.map_record(inserted))
}

#[tauri::command]
pub fn list_videos(
    state: State<'_, AppState>,
    order: Option<String>,
    limit: Option<usize>,
) -> Result<VideoListDto, String> {
    let retention_days = state
        .config
        .lock()
        .map_err(|_| "config lock poisoned".to_string())?
        .retention_days;
    let items = state
        .db
        .list_videos(order.as_deref().unwrap_or(""), limit.unwrap_or(50))?
        .into_iter()
        .map(|rec| state.map_record(rec))
        .collect();
    Ok(VideoListDto {
        items,
        retention_days,
    })
}

#[tauri::command]
pub fn toggle_pin_video(
    state: State<'_, AppState>,
    id: i64,
    pinned: bool,
) -> Result<(), String> {
    state.db.set_pinned(id, pinned)
}

#[tauri::command]
pub fn open_video_in_explorer(state: State<'_, AppState>, file: String) -> Result<(), String> {
    let rel = file.strip_prefix("videos/").unwrap_or(&file);
    let clean = crate::media_server::sanitize_rel_video_path(rel)
        .ok_or_else(|| "เส้นทางไฟล์ไม่ถูกต้อง".to_string())?;
    let current_dir = state
        .video_dir
        .read()
        .map(|g| g.clone())
        .map_err(|_| "video_dir lock poisoned".to_string())?;
    let rel_str = clean.to_string_lossy().replace('\\', "/");
    let target = state
        .db
        .find_base_dir(&rel_str)
        .map(|base| PathBuf::from(base).join(&clean))
        .filter(|p| p.exists())
        .unwrap_or_else(|| current_dir.join(&clean));
    if !target.exists() {
        return Err("ไม่พบไฟล์วิดีโอในเครื่อง".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", target.display()))
            .spawn()
            .map_err(|e| format!("เปิด Explorer ไม่สำเร็จ: {e}"))?;
        return Ok(());
    }

    #[cfg(not(target_os = "windows"))]
    {
        Err("คำสั่งเปิด Explorer รองรับบน Windows เท่านั้น".to_string())
    }
}

#[tauri::command]
pub async fn pick_video_dir(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let current_dir = state
        .video_dir
        .read()
        .map(|g| g.clone())
        .map_err(|_| "video_dir lock poisoned".to_string())?;

    let picked = tokio::task::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new().set_title("เลือกโฟลเดอร์เก็บไฟล์วิดีโอ");
        if current_dir.exists() {
            dialog = dialog.set_directory(&current_dir);
        }
        dialog.pick_folder()
    })
    .await
    .map_err(|e| format!("เปิดหน้าต่างเลือกโฟลเดอร์ไม่สำเร็จ: {e}"))?;

    Ok(picked.map(|p| p.to_string_lossy().to_string()))
}

#[tauri::command]
pub fn open_video_dir(state: State<'_, AppState>) -> Result<(), String> {
    let current_dir = state
        .video_dir
        .read()
        .map(|g| g.clone())
        .map_err(|_| "video_dir lock poisoned".to_string())?;
    if !current_dir.exists() {
        std::fs::create_dir_all(&current_dir)
            .map_err(|e| format!("ไม่สามารถสร้างโฟลเดอร์ปลายทาง: {e}"))?;
    }

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&current_dir)
            .spawn()
            .map_err(|e| format!("เปิด Explorer ไม่สำเร็จ: {e}"))?;
        return Ok(());
    }

    #[cfg(not(target_os = "windows"))]
    {
        Err("คำสั่งเปิด Explorer รองรับบน Windows เท่านั้น".to_string())
    }
}

#[tauri::command]
pub fn set_video_dir(state: State<'_, AppState>, path: String) -> Result<RuntimeInfo, String> {
    let next_dir = validate_video_dir(&PathBuf::from(path.trim()))?;
    ensure_dir_writable(&next_dir)?;

    {
        let mut cfg = state
            .config
            .lock()
            .map_err(|_| "config lock poisoned".to_string())?;
        cfg.video_dir = next_dir.clone();
        cfg.save()?;
    }
    if let Ok(mut guard) = state.video_dir.write() {
        *guard = next_dir.clone();
    }
    let _ = state.db.import_legacy_sidecars(&next_dir);
    get_runtime_info(state)
}

#[tauri::command]
pub async fn open_work_window(app: tauri::AppHandle, url: String) -> Result<(), String> {
    let parsed = url::Url::parse(url.trim())
        .map_err(|_| "รูปแบบ URL ของเว็บงานไม่ถูกต้อง".to_string())?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return Err("เว็บงานต้องเป็น https:// เท่านั้น".to_string());
    }

    if let Some(win) = app.get_webview_window("work-site") {
        win.navigate(parsed)
            .map_err(|e| format!("ไม่สามารถเปิด URL ในหน้าต่างเว็บงาน: {e}"))?;
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }

    tauri::WebviewWindowBuilder::new(&app, "work-site", tauri::WebviewUrl::External(parsed))
        .title("เว็บงาน — Packing Cam")
        .inner_size(1200.0, 820.0)
        .on_navigation(|nav_url| nav_url.scheme() == "https")
        .build()
        .map_err(|e| format!("เปิดหน้าต่างเว็บงานไม่สำเร็จ: {e}"))?;

    Ok(())
}

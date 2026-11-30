use crate::config::{
    build_video_rel_path, disk_free_bytes, ensure_dir_writable, resolve_safe_video_path,
    validate_cctv_url, validate_video_dir, validate_work_url, AppConfig,
};
use crate::db::{Database, NewVideo, VideoRecord};
use crate::media_server::sanitize_rel_video_path;
use crate::recorder::{
    compute_file_sha256, ActualCameraFormat, CameraConfig, CameraDevice, CameraEngine,
    RecordingMeta,
};
use crate::uninstall::{detect_uninstall_target, spawn_uninstaller, uninstall_method_name};
use chrono::Local;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use tauri::{
    webview::{NewWindowResponse, PermissionResponse},
    Manager, State,
};

const MIN_FREE_DISK_BYTES: u64 = 500 * 1024 * 1024;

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
    pub app_version: String,
    pub uninstall_method: &'static str,
    pub preview_url: String,
    pub video_dir: String,
    pub retention_days: u32,
    pub disk_free_bytes: Option<u64>,
    pub work_url: String,
    pub allowed_work_hosts: Vec<String>,
    pub camera_source: String,
    pub cctv_url: String,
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

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyIntegrityDto {
    pub valid: bool,
    pub expected: String,
    pub actual: String,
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

    fn resolve_db_video_path(&self, file: &str) -> Result<(VideoRecord, PathBuf), String> {
        let rel = file.strip_prefix("videos/").unwrap_or(file);
        let clean = sanitize_rel_video_path(rel)
            .ok_or_else(|| "เส้นทางไฟล์ไม่ถูกต้อง".to_string())?;
        let rel_str = clean.to_string_lossy().replace('\\', "/");
        let rec = self
            .db
            .find_video_record(&rel_str)
            .ok_or_else(|| "ไม่พบข้อมูลคลิปในฐานข้อมูล".to_string())?;
        let base_dir = if rec.base_dir.trim().is_empty() {
            self.video_dir
                .read()
                .map(|g| g.clone())
                .map_err(|_| "video_dir lock poisoned".to_string())?
        } else {
            PathBuf::from(&rec.base_dir)
        };
        let safe_path = resolve_safe_video_path(&base_dir, &clean)?;
        Ok((rec, safe_path))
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
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        uninstall_method: uninstall_method_name(),
        preview_url: format!("{}/media/{}/preview.mjpeg", state.media_base_url, state.media_token),
        video_dir: cfg.video_dir.to_string_lossy().to_string(),
        retention_days: cfg.retention_days,
        disk_free_bytes: free,
        work_url: cfg.work_url,
        allowed_work_hosts: cfg.allowed_work_hosts,
        camera_source: cfg.camera_source,
        cctv_url: cfg.cctv_url,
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
    source_type: Option<String>,
    cctv_url: Option<String>,
) -> Result<ActualCameraFormat, String> {
    if state.engine.is_recording() {
        return Err("กรุณาจบคลิปก่อนเปลี่ยนกล้องหรือความละเอียด".to_string());
    }
    if width != 0 && !(160..=4096).contains(&width) {
        return Err("ความกว้างวิดีโอไม่ถูกต้อง (160–4096)".to_string());
    }
    if height != 0 && !(120..=2160).contains(&height) {
        return Err("ความสูงวิดีโอไม่ถูกต้อง (120–2160)".to_string());
    }
    if fps != 0 && !(1..=120).contains(&fps) {
        return Err("ค่า FPS ไม่ถูกต้อง (1–120)".to_string());
    }

    let cfg = state
        .config
        .lock()
        .map_err(|_| "config lock poisoned".to_string())?
        .clone();

    let resolved_source = match source_type
        .as_deref()
        .unwrap_or(&cfg.camera_source)
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "cctv" => "cctv".to_string(),
        _ => "usb".to_string(),
    };

    let resolved_cctv_url = if resolved_source == "cctv" {
        let raw_url = cctv_url.unwrap_or(cfg.cctv_url);
        validate_cctv_url(&raw_url)?.to_string()
    } else {
        String::new()
    };

    let clean_device_id: String = device_id.trim().chars().take(512).collect();
    state.engine.start_camera(CameraConfig {
        source_type: resolved_source,
        device_id: clean_device_id,
        cctv_url: resolved_cctv_url,
        width,
        height,
        fps,
    })
}

#[tauri::command]
pub fn stop_camera(state: State<'_, AppState>) -> Result<(), String> {
    if state.engine.is_recording() {
        return Err("กรุณาจบคลิปก่อนปิดกล้อง".to_string());
    }
    state.engine.stop_camera()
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

    if let Some(free) = disk_free_bytes(&cfg.video_dir) {
        if free < MIN_FREE_DISK_BYTES {
            return Err("พื้นที่ดิสก์เหลือน้อยกว่า 500 MB กรุณาเคลียร์พื้นที่ก่อนอัดวิดีโอ".to_string());
        }
    }

    let rel_path = build_video_rel_path(&trimmed_order, Local::now());
    let final_path = cfg.video_dir.join(&rel_path);

    state.engine.start_recording(RecordingMeta {
        order: trimmed_order,
        operator: operator.trim().chars().filter(|c| !c.is_control()).take(80).collect(),
        station: station.trim().chars().filter(|c| !c.is_control()).take(80).collect(),
        final_path,
        rel_path,
        base_dir: cfg.video_dir,
    })
}

#[tauri::command]
pub fn stop_recording(state: State<'_, AppState>) -> Result<VideoItemDto, String> {
    let completed = state.engine.stop_recording()?;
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
        base_dir: completed.base_dir,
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
    offset: Option<usize>,
) -> Result<VideoListDto, String> {
    let retention_days = state
        .config
        .lock()
        .map_err(|_| "config lock poisoned".to_string())?
        .retention_days;
    let items = state
        .db
        .list_videos(
            order.as_deref().unwrap_or(""),
            limit.unwrap_or(50),
            offset.unwrap_or(0),
        )?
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

#[cfg(target_os = "windows")]
fn win_open_folder_and_select(target: &std::path::Path) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{SHOpenFolderAndSelectItems, SHParseDisplayName};

    let display = target.to_string_lossy();
    let clean_str = display.strip_prefix("\\\\?\\").unwrap_or(&display);
    let clean_path = std::path::Path::new(clean_str);
    let wide: Vec<u16> = clean_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let should_uninit = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        let parse_res = SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None);
        if let Err(e) = parse_res {
            if should_uninit {
                CoUninitialize();
            }
            return Err(format!("ไม่สามารถระบุตำแหน่งไฟล์ได้: {e}"));
        }
        if pidl.is_null() {
            if should_uninit {
                CoUninitialize();
            }
            return Err("ไม่พบตำแหน่งไฟล์ใน Shell".to_string());
        }

        let select_res = SHOpenFolderAndSelectItems(pidl, None, 0);
        CoTaskMemFree(Some(pidl as *const c_void));
        if should_uninit {
            CoUninitialize();
        }
        select_res.map_err(|e| format!("เปิด Explorer ไม่สำเร็จ: {e}"))
    }
}

#[tauri::command]
pub fn open_video_in_explorer(state: State<'_, AppState>, file: String) -> Result<(), String> {
    let (_rec, target) = state.resolve_db_video_path(&file)?;

    #[cfg(target_os = "windows")]
    {
        win_open_folder_and_select(&target)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = target;
        Err("คำสั่งเปิด Explorer รองรับบน Windows เท่านั้น".to_string())
    }
}

#[tauri::command]
pub async fn export_video_as(
    state: State<'_, AppState>,
    file: String,
) -> Result<Option<String>, String> {
    let (rec, source_path) = state.resolve_db_video_path(&file)?;
    let default_name = source_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("packing-clip.mp4")
        .to_string();

    if !rec.sha256.trim().is_empty() {
        let check_path = source_path.clone();
        let expected = rec.sha256.clone();
        let actual = tokio::task::spawn_blocking(move || compute_file_sha256(&check_path))
            .await
            .map_err(|e| format!("ตรวจความถูกต้องไฟล์ไม่สำเร็จ: {e}"))??;
        if !actual.eq_ignore_ascii_case(&expected) {
            return Err("ไม่สามารถส่งออก: ค่า SHA-256 ของไฟล์ไม่ตรงกับที่บันทึกไว้".to_string());
        }
    }

    let picked = tokio::task::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_title("ส่งออกไฟล์วิดีโอ")
            .set_file_name(&default_name)
            .add_filter("MP4 Video", &["mp4"])
            .save_file()
    })
    .await
    .map_err(|e| format!("เปิดหน้าต่างบันทึกไฟล์ไม่สำเร็จ: {e}"))?;

    let Some(dest) = picked else {
        return Ok(None);
    };

    validate_video_dir(&dest)?;

    let copy_src = source_path;
    let copy_dest = dest.clone();
    tokio::task::spawn_blocking(move || std::fs::copy(&copy_src, &copy_dest))
        .await
        .map_err(|e| format!("ส่งออกไฟล์ไม่สำเร็จ: {e}"))?
        .map_err(|e| format!("คัดลอกไฟล์ปลายทางไม่สำเร็จ: {e}"))?;

    Ok(Some(dest.to_string_lossy().to_string()))
}

#[tauri::command]
pub async fn verify_video_integrity(
    state: State<'_, AppState>,
    file: String,
) -> Result<VerifyIntegrityDto, String> {
    let (rec, safe_path) = state.resolve_db_video_path(&file)?;
    let actual = tokio::task::spawn_blocking(move || compute_file_sha256(&safe_path))
        .await
        .map_err(|e| format!("คำนวณ SHA-256 ไม่สำเร็จ: {e}"))??;

    let valid = !rec.sha256.trim().is_empty() && actual.eq_ignore_ascii_case(&rec.sha256);
    Ok(VerifyIntegrityDto {
        valid,
        expected: rec.sha256,
        actual,
    })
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
    let validated = validate_video_dir(&current_dir)?;
    if !validated.exists() {
        std::fs::create_dir_all(&validated)
            .map_err(|e| format!("ไม่สามารถสร้างโฟลเดอร์ปลายทาง: {e}"))?;
    }

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&validated)
            .spawn()
            .map_err(|e| format!("เปิด Explorer ไม่สำเร็จ: {e}"))?;
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        Err("คำสั่งเปิด Explorer รองรับบน Windows เท่านั้น".to_string())
    }
}

#[tauri::command]
pub fn set_video_dir(state: State<'_, AppState>, path: String) -> Result<RuntimeInfo, String> {
    if state.engine.is_recording() {
        return Err("กรุณาจบคลิปที่กำลังอัดก่อนเปลี่ยนโฟลเดอร์เก็บวิดีโอ".to_string());
    }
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
pub fn set_work_url(state: State<'_, AppState>, url: String) -> Result<RuntimeInfo, String> {
    let trimmed = url.trim();
    {
        let mut cfg = state
            .config
            .lock()
            .map_err(|_| "config lock poisoned".to_string())?;
        if trimmed.is_empty() {
            cfg.work_url = String::new();
        } else {
            let parsed = validate_work_url(trimmed, &cfg.allowed_work_hosts)?;
            cfg.work_url = parsed.to_string();
        }
        cfg.save()?;
    }
    get_runtime_info(state)
}

#[tauri::command]
pub fn set_camera_source(
    state: State<'_, AppState>,
    source_type: String,
    cctv_url: String,
) -> Result<RuntimeInfo, String> {
    if state.engine.is_recording() {
        return Err("กรุณาจบคลิปที่กำลังอัดก่อนเปลี่ยนแหล่งสัญญาณกล้อง".to_string());
    }
    let clean_source = match source_type.trim().to_ascii_lowercase().as_str() {
        "cctv" => "cctv".to_string(),
        "usb" | "" => "usb".to_string(),
        _ => return Err("แหล่งสัญญาณกล้องต้องเป็น usb หรือ cctv เท่านั้น".to_string()),
    };

    let trimmed_url = cctv_url.trim();
    let clean_url = if clean_source == "cctv" {
        validate_cctv_url(trimmed_url)?.to_string()
    } else if trimmed_url.is_empty() {
        String::new()
    } else {
        validate_cctv_url(trimmed_url)?.to_string()
    };

    {
        let mut cfg = state
            .config
            .lock()
            .map_err(|_| "config lock poisoned".to_string())?;
        cfg.camera_source = clean_source;
        cfg.cctv_url = clean_url;
        cfg.save()?;
    }
    get_runtime_info(state)
}

#[tauri::command]
pub async fn open_work_window(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    url: String,
) -> Result<(), String> {
    let allowed_hosts = state
        .config
        .lock()
        .map_err(|_| "config lock poisoned".to_string())?
        .allowed_work_hosts
        .clone();

    let parsed = validate_work_url(&url, &allowed_hosts)?;

    if let Some(win) = app.get_webview_window("work-site") {
        win.navigate(parsed)
            .map_err(|e| format!("ไม่สามารถเปิด URL ในหน้าต่างเว็บงาน: {e}"))?;
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }

    let nav_hosts = allowed_hosts.clone();
    let popup_hosts = allowed_hosts;

    tauri::WebviewWindowBuilder::new(&app, "work-site", tauri::WebviewUrl::External(parsed))
        .title("เว็บงาน — Packing Cam")
        .inner_size(1200.0, 820.0)
        .on_navigation(move |nav_url| validate_work_url(nav_url.as_str(), &nav_hosts).is_ok())
        .on_new_window(move |win_url, _features| {
            if validate_work_url(win_url.as_str(), &popup_hosts).is_ok() {
                NewWindowResponse::Allow
            } else {
                NewWindowResponse::Deny
            }
        })
        .on_permission_request(|_webview, _kind| PermissionResponse::Deny)
        .build()
        .map_err(|e| format!("เปิดหน้าต่างเว็บงานไม่สำเร็จ: {e}"))?;

    Ok(())
}

#[tauri::command]
pub async fn launch_uninstaller(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    if state.engine.is_recording() {
        return Err("กรุณาจบคลิปที่กำลังอัดก่อนถอนการติดตั้งโปรแกรม".to_string());
    }

    let target = detect_uninstall_target();
    let should_exit = spawn_uninstaller(&target)?;
    if should_exit {
        let _ = state.engine.stop_camera();
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            app_handle.exit(0);
        });
        Ok("กำลังเปิดตัวถอนการติดตั้งและปิดโปรแกรม Packing Cam...".to_string())
    } else {
        Ok("เปิดหน้าต่าง Apps & Features ของ Windows แล้ว กรุณาเลือก Packing Cam → Uninstall จากรายการ และปิดโปรแกรมนี้ก่อนดำเนินการ".to_string())
    }
}

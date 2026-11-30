use crate::config::{
    build_cctv_connect_url, build_video_rel_path, disk_free_bytes, ensure_dir_writable,
    rename_with_retry, resolve_safe_video_path, sanitize_cctv_username,
    strip_cctv_url_credentials, validate_cctv_url, validate_video_dir, validate_work_url,
    AppConfig,
};
use crate::credentials;
use crate::db::{Database, NewVideo, VideoRecord};
use crate::media_server::sanitize_rel_video_path;
use crate::recorder::{
    compute_file_sha256, ActualCameraFormat, CameraConfig, CameraDevice, CameraEngine,
    RecordingMeta,
};
use crate::uninstall::{detect_uninstall_target, spawn_uninstaller, uninstall_method_name};
use chrono::Local;
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use tauri::{
    webview::{NewWindowFeatures, NewWindowResponse, PermissionResponse},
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
    pub cctv_username: String,
    pub cctv_has_password: bool,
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
    let clean_cctv_url = if cfg.cctv_url.trim().is_empty() {
        String::new()
    } else if let Ok(parsed) = validate_cctv_url(&cfg.cctv_url) {
        strip_cctv_url_credentials(&parsed).0
    } else {
        String::new()
    };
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
        cctv_url: clean_cctv_url,
        cctv_username: cfg.cctv_username,
        cctv_has_password: credentials::has_cctv_password(),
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
        let raw_url = cctv_url.unwrap_or(cfg.cctv_url.clone());
        let parsed = validate_cctv_url(&raw_url)?;
        let (clean_url, inline_user, inline_pass) = strip_cctv_url_credentials(&parsed);
        let eff_user = if !cfg.cctv_username.is_empty() {
            cfg.cctv_username.clone()
        } else {
            inline_user
        };
        let stored_pass = credentials::load_cctv_password();
        let eff_pass = stored_pass.or(inline_pass);
        build_cctv_connect_url(&clean_url, &eff_user, eff_pass.as_deref())?.to_string()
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

pub fn validate_export_destination(source_path: &Path, dest: &Path) -> Result<(), String> {
    let dest_name = dest
        .file_name()
        .ok_or_else(|| "เส้นทางไฟล์ปลายทางไม่ถูกต้อง".to_string())?;
    let dest_parent = dest
        .parent()
        .ok_or_else(|| "เส้นทางไฟล์ปลายทางไม่มีโฟลเดอร์แม่".to_string())?;

    validate_video_dir(dest_parent)?;
    validate_video_dir(dest)?;

    if let Ok(meta) = fs::symlink_metadata(dest) {
        if meta.file_type().is_symlink() {
            return Err("ไม่อนุญาตให้ส่งออกไปยังไฟล์ symlink".to_string());
        }
        if meta.is_dir() {
            return Err("ปลายทางต้องเป็นไฟล์ไม่ใช่โฟลเดอร์".to_string());
        }
    }

    let canon_src = fs::canonicalize(source_path)
        .map_err(|_| "ไม่พบไฟล์ต้นฉบับสำหรับส่งออก".to_string())?;
    let canon_parent = fs::canonicalize(dest_parent)
        .map_err(|_| "ไม่พบโฟลเดอร์ปลายทางสำหรับส่งออก".to_string())?;
    let canon_dest_by_parent = canon_parent.join(dest_name);

    let same_target = if cfg!(target_os = "windows") {
        canon_src
            .to_string_lossy()
            .eq_ignore_ascii_case(&canon_dest_by_parent.to_string_lossy())
            || fs::canonicalize(dest)
                .map(|c| {
                    c.to_string_lossy()
                        .eq_ignore_ascii_case(&canon_src.to_string_lossy())
                })
                .unwrap_or(false)
    } else {
        canon_src == canon_dest_by_parent
            || fs::canonicalize(dest).map(|c| c == canon_src).unwrap_or(false)
    };

    if same_target {
        return Err("ไม่สามารถส่งออกทับไฟล์วิดีโอต้นฉบับได้ กรุณาเลือกชื่อหรือตำแหน่งอื่น".to_string());
    }

    Ok(())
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

    validate_export_destination(&source_path, &dest)?;

    let copy_src = source_path;
    let copy_dest = dest.clone();
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        let parent = copy_dest
            .parent()
            .ok_or_else(|| std::io::Error::other("missing destination parent"))?;
        let tmp_dest = parent.join(format!(
            ".pcam-export-{}.tmp",
            uuid::Uuid::new_v4().simple()
        ));
        let copy_res = (|| -> std::io::Result<()> {
            let mut src_file = fs::File::open(&copy_src)?;
            let mut dst_file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_dest)?;
            std::io::copy(&mut src_file, &mut dst_file)?;
            dst_file.sync_all()?;
            drop(dst_file);
            rename_with_retry(&tmp_dest, &copy_dest)?;
            Ok(())
        })();
        if copy_res.is_err() {
            let _ = fs::remove_file(&tmp_dest);
        }
        copy_res
    })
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

#[cfg(target_os = "windows")]
fn win_open_dir_in_shell(dir: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    if let Ok(meta) = fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err("โฟลเดอร์เก็บวิดีโอไม่ถูกต้องหรือเป็น symlink".to_string());
        }
    }
    let canon = fs::canonicalize(dir)
        .map_err(|e| format!("ไม่พบโฟลเดอร์เก็บวิดีโอ: {e}"))?;
    let display = canon.to_string_lossy();
    let clean_str = display.strip_prefix("\\\\?\\").unwrap_or(&display);

    let verb: Vec<u16> = std::ffi::OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let target: Vec<u16> = std::ffi::OsStr::new(clean_str)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let hinst = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (hinst.0 as isize) <= 32 {
        return Err("เปิด Explorer ไม่สำเร็จ".to_string());
    }
    Ok(())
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
        win_open_dir_in_shell(&validated)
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
    cctv_username: Option<String>,
    cctv_password: Option<String>,
    clear_cctv_password: Option<bool>,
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
    let (clean_url, inline_user, inline_pass) = if clean_source == "cctv" {
        let parsed = validate_cctv_url(trimmed_url)?;
        strip_cctv_url_credentials(&parsed)
    } else if trimmed_url.is_empty() {
        (String::new(), String::new(), None)
    } else {
        let parsed = validate_cctv_url(trimmed_url)?;
        strip_cctv_url_credentials(&parsed)
    };

    let clean_username = match cctv_username {
        Some(u) => sanitize_cctv_username(&u),
        None if !inline_user.is_empty() => sanitize_cctv_username(&inline_user),
        None => {
            let cfg = state
                .config
                .lock()
                .map_err(|_| "config lock poisoned".to_string())?;
            cfg.cctv_username.clone()
        }
    };

    if clear_cctv_password == Some(true) {
        credentials::delete_cctv_password()?;
    } else {
        let explicit_pass = cctv_password.filter(|p| !p.is_empty());
        if let Some(pw) = explicit_pass.or(inline_pass) {
            if !pw.is_empty() {
                credentials::save_cctv_password(&clean_username, &pw)?;
            }
        }
    }

    {
        let mut cfg = state
            .config
            .lock()
            .map_err(|_| "config lock poisoned".to_string())?;
        cfg.camera_source = clean_source;
        cfg.cctv_url = clean_url;
        cfg.cctv_username = clean_username;
        cfg.save()?;
    }
    get_runtime_info(state)
}

const MAX_WORK_POPUPS: usize = 8;

fn build_work_webview_window(
    app: &tauri::AppHandle,
    label: String,
    url: url::Url,
    title: &str,
    allowed_hosts: Vec<String>,
    features: Option<NewWindowFeatures>,
) -> Result<tauri::WebviewWindow, String> {
    let nav_hosts = allowed_hosts.clone();
    let popup_hosts = allowed_hosts;
    let popup_app = app.clone();

    let mut builder =
        tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::External(url))
            .title(title)
            .on_navigation(move |nav_url| validate_work_url(nav_url.as_str(), &nav_hosts).is_ok())
            .on_new_window(move |win_url, win_features| {
                if validate_work_url(win_url.as_str(), &popup_hosts).is_err() {
                    return NewWindowResponse::Deny;
                }
                let active_popups = popup_app
                    .webview_windows()
                    .keys()
                    .filter(|k| k.starts_with("work-site-popup-"))
                    .count();
                if active_popups >= MAX_WORK_POPUPS {
                    return NewWindowResponse::Deny;
                }
                let popup_label =
                    format!("work-site-popup-{}", uuid::Uuid::new_v4().simple());
                match build_work_webview_window(
                    &popup_app,
                    popup_label,
                    win_url,
                    "เว็บงาน — Packing Cam",
                    popup_hosts.clone(),
                    Some(win_features),
                ) {
                    Ok(window) => NewWindowResponse::Create { window },
                    Err(_) => NewWindowResponse::Deny,
                }
            })
            .on_permission_request(|_webview, _kind| PermissionResponse::Deny);

    if let Some(feat) = features {
        builder = builder.window_features(feat);
    } else {
        builder = builder.inner_size(1200.0, 820.0);
    }

    builder
        .build()
        .map_err(|e| format!("เปิดหน้าต่างเว็บงานไม่สำเร็จ: {e}"))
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

    build_work_webview_window(
        &app,
        "work-site".to_string(),
        parsed,
        "เว็บงาน — Packing Cam",
        allowed_hosts,
        None,
    )?;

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

#[cfg(test)]
mod tests {
    use super::validate_export_destination;
    use std::fs;

    #[test]
    fn validate_export_destination_blocks_self_overwrite() {
        let dir = std::env::temp_dir().join(format!("packing-cam-export-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let src = dir.join("clip.mp4");
        fs::write(&src, b"video").unwrap();

        assert!(validate_export_destination(&src, &src).is_err());

        let other = dir.join("exported.mp4");
        assert!(validate_export_destination(&src, &other).is_ok());

        #[cfg(unix)]
        {
            let link = dir.join("link.mp4");
            std::os::unix::fs::symlink(&other, &link).unwrap();
            assert!(validate_export_destination(&src, &link).is_err());
        }

        let _ = fs::remove_dir_all(&dir);
    }
}

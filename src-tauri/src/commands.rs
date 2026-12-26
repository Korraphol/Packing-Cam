use crate::config::{
    build_video_rel_path, disk_free_bytes, disk_total_bytes, ensure_dir_writable, logs_dir,
    rename_with_retry, resolve_safe_video_path, updates_dir, validate_allowed_hosts_list,
    validate_camera_focus_mode, validate_cctv_url, validate_video_dir, validate_video_quality,
    validate_work_sites, validate_work_url, AppConfig, WorkSite, MAX_AUTO_CLEANUP_MIN_FREE_GB,
    MAX_RECORDING_MINUTES_LIMIT, MAX_RETENTION_DAYS,
};
use crate::db::{
    record_base_dir, AuditStatus, Database, NewVideo, RecordSignature, VideoCalendarDto,
    VideoQuery, VideoRecord,
};
use crate::media_server::sanitize_rel_video_path;
use crate::recorder::{
    compute_file_sha256, remove_recording_sidecar_for_completed, ActiveRecordingInfo,
    ActualCameraFormat, CameraConfig, CameraDevice, CameraEngine, CameraFocusState,
    CompletedRecording, RecordingMeta,
};
use crate::retention::count_recovered_files;
use crate::uninstall::{detect_uninstall_target, spawn_uninstaller};
use crate::updater::{
    check_latest_release, clear_update_token, download_verified_installer,
    ensure_matching_installer_kind, has_update_token, in_app_update_enabled, load_update_token,
    require_update_trust_policy, save_update_token, spawn_update_installer, UpdateCheckResult,
    UpdateProgressEvent,
};
use chrono::Local;
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock, Weak};
use tauri::{
    webview::{NewWindowResponse, PermissionResponse},
    Emitter, Manager, State,
};

const MIN_FREE_DISK_BYTES: u64 = 500 * 1024 * 1024;
const HANDOFF_SHUTDOWN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
pub const EVENT_VIDEOS_CHANGED: &str = "videos-changed";
pub const MISSING_CLIP_PIN_ERROR: &str = "ไม่พบไฟล์วิดีโอในเครื่อง — คลิปอาจถูกลบหรือย้ายออกไปแล้ว";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideosChangedPayload {
    pub reason: String,
}

/// Shared emitter for `"videos-changed"` so commands, local media server, and retention
/// can notify the UI whenever disk state diverges from cached lists (e.g. missing files
/// or expired clips deleted in background).
#[derive(Default)]
pub struct VideosChangedNotifier {
    app: Mutex<Option<tauri::AppHandle>>,
    db: Mutex<Option<Weak<Database>>>,
    last_throttled_emit: Mutex<Option<std::time::Instant>>,
    #[cfg(test)]
    test_emit_count: std::sync::atomic::AtomicUsize,
}

impl VideosChangedNotifier {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn attach_app_handle(&self, handle: tauri::AppHandle) {
        if let Ok(mut guard) = self.app.lock() {
            *guard = Some(handle);
        }
    }

    pub fn attach_db(&self, db: &Arc<Database>) {
        if let Ok(mut guard) = self.db.lock() {
            *guard = Some(Arc::downgrade(db));
        }
    }

    fn emit_now(&self, reason: &str) {
        if let Some(db) = self
            .db
            .lock()
            .ok()
            .and_then(|g| g.as_ref().and_then(Weak::upgrade))
        {
            db.invalidate_calendar_cache();
        }

        #[cfg(test)]
        self.test_emit_count.fetch_add(1, Ordering::Relaxed);

        let handle = self.app.lock().ok().and_then(|g| g.clone());
        if let Some(app) = handle {
            let _ = app.emit(
                EVENT_VIDEOS_CHANGED,
                VideosChangedPayload {
                    reason: reason.to_string(),
                },
            );
        }
    }

    pub fn notify(&self, reason: &str) {
        self.emit_now(reason);
    }

    pub fn notify_throttled(&self, reason: &str, min_interval: std::time::Duration) {
        let now = std::time::Instant::now();
        let should_emit = match self.last_throttled_emit.lock() {
            Ok(mut guard) => match *guard {
                Some(prev) if now.saturating_duration_since(prev) < min_interval => false,
                _ => {
                    *guard = Some(now);
                    true
                }
            },
            Err(_) => true,
        };
        if should_emit {
            self.emit_now(reason);
        }
    }

    #[cfg(test)]
    pub fn test_emitted_count(&self) -> usize {
        self.test_emit_count.load(Ordering::Relaxed)
    }
}

/// App-level shutdown guard (R33): once update/uninstall handoff begins, new recordings
/// and camera starts are rejected until shutdown completes or UAC is cancelled.
static APP_SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);

struct ShutdownGuard {
    active: bool,
    engine: Option<Arc<CameraEngine>>,
}

impl ShutdownGuard {
    fn try_acquire(engine: Option<Arc<CameraEngine>>) -> Result<Self, String> {
        if APP_SHUTTING_DOWN
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("โปรแกรมกำลังปิดเพื่ออัปเดตหรือถอนการติดตั้งอยู่แล้ว".to_string());
        }
        if let Some(ref eng) = engine {
            eng.set_shutting_down(true);
        }
        Ok(Self {
            active: true,
            engine,
        })
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for ShutdownGuard {
    fn drop(&mut self) {
        if self.active {
            if let Some(ref eng) = self.engine {
                eng.set_shutting_down(false);
            }
            APP_SHUTTING_DOWN.store(false, Ordering::Release);
        }
    }
}

pub struct AppState {
    pub config: Arc<Mutex<AppConfig>>,
    pub video_dir: Arc<RwLock<PathBuf>>,
    pub db: Arc<Database>,
    pub engine: Arc<CameraEngine>,
    pub media_base_url: String,
    pub media_token: String,
    pub last_work_webview_url: Mutex<String>,
    pub work_webview_lock: tokio::sync::Mutex<()>,
    /// Detected once at startup; scanning the registry on every call is slow.
    pub uninstall_method: &'static str,
    pub update_in_progress: Arc<AtomicBool>,
    pub videos_changed: Arc<VideosChangedNotifier>,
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
    pub disk_total_bytes: Option<u64>,
    pub work_url: String,
    pub work_sites: Vec<WorkSite>,
    pub restrict_work_hosts: bool,
    pub allowed_work_hosts: Vec<String>,
    pub camera_source: String,
    pub cctv_url: String,
    pub video_quality: String,
    pub camera_focus_mode: String,
    pub camera_focus_value: Option<i32>,
    pub max_recording_minutes: u32,
    pub auto_cleanup_min_free_gb: u32,
    pub update_repo: String,
    pub has_update_token: bool,
    pub issue_repo: String,
    pub has_issue_token: bool,
    pub issue_redact: bool,
    pub issue_endpoint: String,
    pub issue_endpoint_source: String,
    pub has_issue_relay: bool,
    pub can_submit_directly: bool,
    pub in_app_update_enabled: bool,
    pub update_repo_read_only: bool,
    pub config_load_degraded: bool,
    pub config_load_error: Option<String>,
    pub recovered_files: usize,
    pub log_dir: String,
    pub active_recording: Option<ActiveRecordingInfo>,
}

#[derive(Debug, Clone, Serialize)]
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
    pub ended_at: String,
    pub pinned: bool,
    pub sha256: String,
    pub origin: String,
    pub missing: bool,
}

#[derive(Debug, Serialize)]
pub struct VideoListDto {
    pub items: Vec<VideoItemDto>,
    pub retention_days: u32,
    #[serde(rename = "hasMore")]
    pub has_more: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyIntegrityDto {
    pub valid: bool,
    pub expected: String,
    pub actual: String,
    /// `valid`, `invalid` (metadata changed outside the app) or `unsigned` (legacy row).
    pub record_signature: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoStoppedPayload {
    /// `max_duration`, `disk_low` or `camera_disconnected`.
    pub reason: String,
    pub video: Option<VideoItemDto>,
    pub error: Option<String>,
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
            ended_at: rec.ended_at,
            pinned: rec.pinned,
            sha256: rec.sha256,
            origin: rec.origin,
            missing: rec.missing,
        }
    }

    fn current_video_dir(&self) -> Result<PathBuf, String> {
        self.video_dir
            .read()
            .map(|g| g.clone())
            .map_err(|_| "video_dir lock poisoned".to_string())
    }

    fn config_snapshot(&self) -> Result<AppConfig, String> {
        self.config
            .lock()
            .map(|g| g.clone())
            .map_err(|_| "config lock poisoned".to_string())
    }

    pub fn is_shutting_down(&self) -> bool {
        APP_SHUTTING_DOWN.load(Ordering::Acquire) || self.engine.is_shutting_down()
    }

    pub fn set_shutting_down(&self, value: bool) {
        APP_SHUTTING_DOWN.store(value, Ordering::Release);
        self.engine.set_shutting_down(value);
    }

    fn resolve_db_video_path(&self, file: &str) -> Result<(VideoRecord, PathBuf), String> {
        let current_dir = self.current_video_dir()?;
        resolve_db_video_path_with(&self.db, &current_dir, &self.videos_changed, file)
    }
}

fn resolve_db_video_path_with(
    db: &Database,
    current_video_dir: &Path,
    notifier: &VideosChangedNotifier,
    file: &str,
) -> Result<(VideoRecord, PathBuf), String> {
    let rel = file.strip_prefix("videos/").unwrap_or(file);
    let clean = sanitize_rel_video_path(rel)
        .ok_or_else(|| "เส้นทางไฟล์ไม่ถูกต้อง".to_string())?;
    let rel_str = clean.to_string_lossy().replace('\\', "/");
    let rec = db
        .find_video_record(&rel_str)
        .ok_or_else(|| "ไม่พบข้อมูลคลิปในฐานข้อมูล".to_string())?;
    let base_dir = record_base_dir(&rec.base_dir, current_video_dir);
    match resolve_safe_video_path(&base_dir, &clean) {
        Ok(safe_path) => Ok((rec, safe_path)),
        Err(err) => {
            notifier.notify("file_missing");
            Err(err)
        }
    }
}

fn verify_record_on_disk_for_pin(
    db: &Database,
    id: i64,
    current_video_dir: &Path,
    notifier: &VideosChangedNotifier,
) -> Result<(), String> {
    let rec = db
        .find_video_record_by_id(id)
        .ok_or_else(|| "ไม่พบข้อมูลคลิปในฐานข้อมูล".to_string())?;
    let Some(clean_rel) = sanitize_rel_video_path(&rec.rel_path) else {
        notifier.notify("file_missing");
        return Err(MISSING_CLIP_PIN_ERROR.to_string());
    };
    let base_dir = record_base_dir(&rec.base_dir, current_video_dir);
    if resolve_safe_video_path(&base_dir, &clean_rel).is_err() {
        notifier.notify("file_missing");
        return Err(MISSING_CLIP_PIN_ERROR.to_string());
    }
    Ok(())
}

pub(crate) fn build_runtime_info(
    cfg: AppConfig,
    uninstall_method: &'static str,
    media_base_url: &str,
    media_token: &str,
    active_recording: Option<ActiveRecordingInfo>,
) -> RuntimeInfo {
    let has_issue_token = crate::issue_report::has_issue_token();
    let resolved_relay = crate::issue_report::resolve_issue_endpoint(&cfg.issue_endpoint);
    let has_issue_relay = !resolved_relay.url.is_empty();
    let can_submit_directly = has_issue_token || has_issue_relay;
    let config_load_degraded = cfg.is_load_degraded();
    let config_load_error = cfg.load_degraded_error().map(str::to_string);
    RuntimeInfo {
        mode: "tauri-windows-mf",
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        uninstall_method,
        preview_url: format!("{media_base_url}/media/{media_token}/preview.mjpeg"),
        video_dir: cfg.video_dir.to_string_lossy().to_string(),
        retention_days: cfg.retention_days,
        disk_free_bytes: disk_free_bytes(&cfg.video_dir),
        disk_total_bytes: disk_total_bytes(&cfg.video_dir),
        recovered_files: count_recovered_files(&cfg.video_dir),
        work_url: cfg.work_url,
        work_sites: cfg.work_sites,
        restrict_work_hosts: cfg.restrict_work_hosts,
        allowed_work_hosts: cfg.allowed_work_hosts,
        camera_source: cfg.camera_source,
        cctv_url: cfg.cctv_url,
        video_quality: cfg.video_quality,
        camera_focus_mode: cfg.camera_focus_mode,
        camera_focus_value: cfg.camera_focus_value,
        max_recording_minutes: cfg.max_recording_minutes,
        auto_cleanup_min_free_gb: cfg.auto_cleanup_min_free_gb,
        update_repo: cfg.update_repo,
        has_update_token: has_update_token(),
        issue_repo: cfg.issue_repo,
        has_issue_token,
        issue_redact: cfg.issue_redact,
        issue_endpoint: resolved_relay.url,
        issue_endpoint_source: resolved_relay.source.to_string(),
        has_issue_relay,
        can_submit_directly,
        in_app_update_enabled: in_app_update_enabled(),
        update_repo_read_only: true,
        config_load_degraded,
        config_load_error,
        log_dir: logs_dir().to_string_lossy().to_string(),
        active_recording,
    }
}

/// Runs blocking work (camera engine round-trips, file hashing, Win32 shell calls) on
/// Tokio's blocking pool so it never stalls the UI thread or an async worker.
pub(crate) async fn run_blocking<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|e| format!("งานเบื้องหลังล้มเหลว: {e}"))?
}

/// Stores a finished clip in SQLite (signed, with an audit entry) and maps it for the UI.
pub fn persist_completed(
    state: &AppState,
    completed: CompletedRecording,
) -> Result<VideoItemDto, String> {
    if completed.write_errors > 0 {
        tracing::warn!(
            "clip {} finished with {} rejected frame(s)",
            completed.rel_path,
            completed.write_errors
        );
    }
    let completed_for_sidecar = completed.clone();
    let inserted = state
        .db
        .insert_video(&NewVideo {
            order: completed.order,
            operator: completed.operator,
            station: completed.station,
            width: completed.width,
            height: completed.height,
            fps: completed.fps,
            duration_ms: completed.duration_ms,
            bytes: completed.bytes,
            rel_path: completed.rel_path.clone(),
            base_dir: completed.base_dir,
            created_at: completed.created_at,
            ended_at: completed.ended_at,
            sha256: completed.sha256,
        })
        .map_err(|e| {
            format!(
                "{e} — ไฟล์คลิป {} ยังอยู่บนดิสก์และจะถูกนำเข้าฐานข้อมูลอัตโนมัติเมื่อเปิดโปรแกรมครั้งถัดไป",
                completed.rel_path
            )
        })?;
    // S54 (R6): Remove `<final_stem>.pcam-meta.json` ONLY after DB insert succeeds;
    // keep it on disk on insert failure so reconcile restores full metadata.
    remove_recording_sidecar_for_completed(&completed_for_sidecar);
    Ok(state.map_record(inserted))
}

/// Called from the capture thread when a clip is stopped without a UI command
/// (time limit, low disk space, or camera lost).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn handle_auto_stopped(
    app: &tauri::AppHandle,
    reason: &str,
    result: Result<CompletedRecording, String>,
) {
    let state = app.state::<AppState>();
    let _persist_guard = state.engine.begin_pending_persist();
    let (video, error) = match result.and_then(|completed| persist_completed(&state, completed)) {
        Ok(video) => (Some(video), None),
        Err(err) => (None, Some(err)),
    };
    tracing::warn!(
        "recording auto-stopped: reason={reason} saved={} error={:?}",
        video.is_some(),
        error
    );
    let _ = app.emit(
        "recording-auto-stopped",
        AutoStoppedPayload {
            reason: reason.to_string(),
            video,
            error,
        },
    );
}

/// Imports legacy sidecars and untracked clips for `dir` without blocking the caller.
pub fn spawn_background_import(
    db: Arc<Database>,
    dir: PathBuf,
    app: Option<tauri::AppHandle>,
) {
    let spawned = std::thread::Builder::new()
        .name("packing-cam-import".to_string())
        .spawn(move || {
            let mut imported_total = 0usize;
            match db.import_legacy_sidecars(&dir) {
                Ok(n) if n > 0 => {
                    tracing::info!("imported {n} legacy sidecar clip(s)");
                    imported_total += n;
                }
                Ok(_) => {}
                Err(err) => tracing::warn!("legacy import failed: {err}"),
            }
            match db.reconcile_untracked_videos(&dir) {
                Ok(n) if n > 0 => {
                    tracing::warn!("reconciled {n} clip(s) missing from the database");
                    imported_total += n;
                }
                Ok(_) => {}
                Err(err) => tracing::warn!("reconcile failed: {err}"),
            }
            if imported_total > 0 {
                if let Some(handle) = app {
                    let _ = handle.emit("videos-imported", imported_total);
                }
            }
        });
    if let Err(err) = spawned {
        tracing::warn!("could not start import thread: {err}");
    }
}

#[tauri::command]
pub async fn get_runtime_info(state: State<'_, AppState>) -> Result<RuntimeInfo, String> {
    let cfg = state.config_snapshot()?;
    let uninstall_method = state.uninstall_method;
    let media_base_url = state.media_base_url.clone();
    let media_token = state.media_token.clone();
    let active_recording = state.engine.active_recording();
    run_blocking(move || {
        Ok(build_runtime_info(
            cfg,
            uninstall_method,
            &media_base_url,
            &media_token,
            active_recording,
        ))
    })
    .await
}

#[tauri::command]
pub async fn list_cameras(state: State<'_, AppState>) -> Result<Vec<CameraDevice>, String> {
    let engine = state.engine.clone();
    run_blocking(move || engine.list_cameras()).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn start_camera(
    state: State<'_, AppState>,
    device_id: String,
    width: u32,
    height: u32,
    fps: u32,
    source_type: Option<String>,
    cctv_url: Option<String>,
) -> Result<ActualCameraFormat, String> {
    if state.is_shutting_down() {
        return Err("โปรแกรมกำลังปิดเพื่ออัปเดตหรือถอนการติดตั้ง".to_string());
    }
    if state.engine.is_recording_or_finalizing() {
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

    let cfg = state.config_snapshot()?;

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
    let engine = state.engine.clone();
    let camera_config = CameraConfig {
        source_type: resolved_source,
        device_id: clean_device_id,
        cctv_url: resolved_cctv_url,
        width,
        height,
        fps,
        focus_mode: cfg.camera_focus_mode,
        focus_value: cfg.camera_focus_value,
    };
    run_blocking(move || engine.start_camera(camera_config)).await
}

#[tauri::command]
pub async fn stop_camera(
    state: State<'_, AppState>,
    expected_gen: Option<u64>,
) -> Result<(), String> {
    if state.engine.is_recording_or_finalizing() {
        return Err("กรุณาจบคลิปก่อนปิดกล้อง".to_string());
    }
    let engine = state.engine.clone();
    run_blocking(move || engine.stop_camera(expected_gen)).await
}

/// T30: Blocks new recordings when `config.json` failed to load on startup so clips are not
/// misrouted to default directories or policies.
pub fn ensure_config_ready_for_recording(cfg: &AppConfig) -> Result<(), String> {
    if cfg.is_load_degraded() {
        let detail = cfg
            .load_degraded_error()
            .map(|e| format!(" ({e})"))
            .unwrap_or_default();
        return Err(format!(
            "ไม่สามารถเริ่มบันทึกคลิปได้: อ่านไฟล์ config.json ไม่สำเร็จ{detail} กรุณาตรวจสอบไฟล์ config.json แล้วเปิดโปรแกรมใหม่"
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn start_recording(
    state: State<'_, AppState>,
    order: String,
    operator: String,
    station: String,
) -> Result<(), String> {
    if state.is_shutting_down() {
        return Err(
            "โปรแกรมกำลังปิดเพื่ออัปเดตหรือถอนการติดตั้ง ไม่สามารถเริ่มอัดคลิปใหม่ได้".to_string(),
        );
    }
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

    let cfg = state.config_snapshot()?;
    ensure_config_ready_for_recording(&cfg)?;
    let engine = state.engine.clone();
    run_blocking(move || {
        if APP_SHUTTING_DOWN.load(Ordering::Acquire) {
            return Err(
                "โปรแกรมกำลังปิดเพื่ออัปเดตหรือถอนการติดตั้ง ไม่สามารถเริ่มอัดคลิปใหม่ได้"
                    .to_string(),
            );
        }
        if let Some(free) = disk_free_bytes(&cfg.video_dir) {
            if free < MIN_FREE_DISK_BYTES {
                return Err(
                    "พื้นที่ดิสก์เหลือน้อยกว่า 500 MB กรุณาเคลียร์พื้นที่ก่อนอัดวิดีโอ".to_string(),
                );
            }
        }

        let rel_path = build_video_rel_path(&trimmed_order, Local::now());
        let final_path = cfg.video_dir.join(&rel_path);

        engine.start_recording(RecordingMeta {
            order: trimmed_order,
            operator: operator.trim().chars().filter(|c| !c.is_control()).take(80).collect(),
            station: station.trim().chars().filter(|c| !c.is_control()).take(80).collect(),
            final_path,
            rel_path,
            base_dir: cfg.video_dir,
            max_duration_secs: u64::from(cfg.max_recording_minutes) * 60,
            video_quality: cfg.video_quality,
        })
    })
    .await
}

#[tauri::command]
pub async fn stop_recording(state: State<'_, AppState>) -> Result<VideoItemDto, String> {
    let _persist_guard = state.engine.begin_pending_persist();
    let engine = state.engine.clone();
    let completed = run_blocking(move || engine.stop_recording()).await?;
    persist_completed(&state, completed)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn list_videos(
    state: State<'_, AppState>,
    order: Option<String>,
    date_from: Option<String>,
    date_to: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
    before_created_at: Option<String>,
    before_id: Option<i64>,
) -> Result<VideoListDto, String> {
    let retention_days = state.config_snapshot()?.retention_days;
    let current_video_dir = state.current_video_dir()?;
    let db = state.db.clone();
    let query = VideoQuery {
        search: order.unwrap_or_default(),
        date_from,
        date_to,
        limit: limit.unwrap_or(50),
        offset: offset.unwrap_or(0),
        before_created_at,
        before_id,
    };
    let (records, has_more) =
        run_blocking(move || db.query_existing_videos(&query, &current_video_dir)).await?;
    let items = records
        .into_iter()
        .map(|rec| state.map_record(rec))
        .collect();
    Ok(VideoListDto {
        items,
        retention_days,
        has_more,
    })
}

#[tauri::command]
pub async fn list_video_dates(state: State<'_, AppState>) -> Result<VideoCalendarDto, String> {
    let current_video_dir = state.current_video_dir()?;
    let db = state.db.clone();
    run_blocking(move || db.video_calendar_on_disk(&current_video_dir)).await
}

#[tauri::command]
pub async fn toggle_pin_video(
    state: State<'_, AppState>,
    id: i64,
    pinned: bool,
) -> Result<(), String> {
    let db = state.db.clone();
    let current_video_dir = state.current_video_dir()?;
    let notifier = state.videos_changed.clone();
    run_blocking(move || {
        verify_record_on_disk_for_pin(&db, id, &current_video_dir, &notifier)?;
        db.set_pinned(id, pinned)
    })
    .await
}

#[cfg(target_os = "windows")]
struct StaComGuard {
    should_uninit: bool,
}

#[cfg(target_os = "windows")]
impl StaComGuard {
    fn init() -> Self {
        use windows::Win32::System::Com::{
            CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        };
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for StaComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn win_open_folder_and_select(target: &std::path::Path) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::CoTaskMemFree;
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

    let _com = StaComGuard::init();
    unsafe {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None)
            .map_err(|e| format!("ไม่สามารถระบุตำแหน่งไฟล์ได้: {e}"))?;
        if pidl.is_null() {
            return Err("ไม่พบตำแหน่งไฟล์ใน Shell".to_string());
        }
        let select_res = SHOpenFolderAndSelectItems(pidl, None, 0);
        CoTaskMemFree(Some(pidl as *const c_void));
        select_res.map_err(|e| format!("เปิด Explorer ไม่สำเร็จ: {e}"))
    }
}

#[tauri::command]
pub async fn open_video_in_explorer(state: State<'_, AppState>, file: String) -> Result<(), String> {
    let (_rec, target) = state.resolve_db_video_path(&file)?;

    #[cfg(target_os = "windows")]
    {
        run_blocking(move || win_open_folder_and_select(&target)).await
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

/// R5 / T23: Blocks export if record signature is `Invalid` or if `sha256` is missing/empty.
/// `RecordSignature::Unverifiable` (key rotated out of local keyring but anchored in audit log)
/// is permitted here so `export_video_as` can still allow export if on-disk SHA-256 matches.
pub fn validate_export_integrity_fields(sig: RecordSignature, sha256: &str) -> Result<(), String> {
    if sig == RecordSignature::Invalid {
        return Err(
            "ไม่สามารถส่งออก: ข้อมูลคลิปในฐานข้อมูลถูกแก้ไขนอกโปรแกรม (ลายเซ็น record ไม่ถูกต้อง)"
                .to_string(),
        );
    }
    if sha256.trim().is_empty() {
        return Err(
            "ไม่สามารถส่งออก: คลิปนี้ไม่มีค่า SHA-256 ในฐานข้อมูล จึงไม่สามารถยืนยันความถูกต้องได้"
                .to_string(),
        );
    }
    Ok(())
}

#[tauri::command]
pub async fn export_video_as(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    file: String,
) -> Result<Option<String>, String> {
    let (rec, source_path) = state.resolve_db_video_path(&file)?;
    validate_export_integrity_fields(state.db.record_signature(&rec), &rec.sha256)?;
    let default_name = source_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("packing-clip.mp4")
        .to_string();

    let check_path = source_path.clone();
    let expected = rec.sha256.clone();
    let actual = run_blocking(move || compute_file_sha256(&check_path)).await?;
    if !actual.eq_ignore_ascii_case(&expected) {
        return Err("ไม่สามารถส่งออก: ค่า SHA-256 ของไฟล์ไม่ตรงกับที่บันทึกไว้".to_string());
    }

    let parent_win = app.get_window("main");
    let picked = tokio::task::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new()
            .set_title("ส่งออกไฟล์วิดีโอ")
            .set_file_name(&default_name)
            .add_filter("MP4 Video", &["mp4"]);
        if let Some(ref win) = parent_win {
            dialog = dialog.set_parent(win);
        }
        dialog.save_file()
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

    let dest_str = dest.to_string_lossy().to_string();
    if let Err(err) = state
        .db
        .log_event("export", Some(rec.id), &rec.rel_path, &format!("to={dest_str}"))
    {
        tracing::warn!("audit log for export failed: {err}");
    }
    Ok(Some(dest_str))
}

#[tauri::command]
pub async fn verify_video_integrity(
    state: State<'_, AppState>,
    file: String,
) -> Result<VerifyIntegrityDto, String> {
    let (rec, safe_path) = state.resolve_db_video_path(&file)?;
    let record_signature = state.db.record_signature(&rec).as_str();
    let actual = run_blocking(move || compute_file_sha256(&safe_path)).await?;

    let valid = !rec.sha256.trim().is_empty() && actual.eq_ignore_ascii_case(&rec.sha256);
    Ok(VerifyIntegrityDto {
        valid,
        expected: rec.sha256,
        actual,
        record_signature,
    })
}

#[tauri::command]
pub async fn verify_audit_log(state: State<'_, AppState>) -> Result<AuditStatus, String> {
    let db = state.db.clone();
    run_blocking(move || db.verify_audit_chain()).await
}

#[tauri::command]
pub async fn pick_video_dir(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    let current_dir = state.current_video_dir()?;
    let parent_win = app.get_window("main");

    let picked = tokio::task::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new().set_title("เลือกโฟลเดอร์เก็บไฟล์วิดีโอ");
        if let Some(ref win) = parent_win {
            dialog = dialog.set_parent(win);
        }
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
    if let Ok(meta) = fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err("โฟลเดอร์เก็บวิดีโอไม่ถูกต้องหรือเป็น symlink".to_string());
        }
    }
    let canon = fs::canonicalize(dir)
        .map_err(|e| format!("ไม่พบโฟลเดอร์เก็บวิดีโอ: {e}"))?;
    let display = canon.to_string_lossy();
    let clean_str = display.strip_prefix("\\\\?\\").unwrap_or(&display);
    win_shell_open(clean_str).map_err(|_| "เปิด Explorer ไม่สำเร็จ".to_string())
}

/// `ShellExecuteW(open)` on a path or an already-validated `https://` URL.
#[cfg(target_os = "windows")]
pub(crate) fn win_shell_open(clean_str: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = std::ffi::OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let target: Vec<u16> = std::ffi::OsStr::new(clean_str)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let _com = StaComGuard::init();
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
        return Err("ShellExecuteW ล้มเหลว".to_string());
    }
    Ok(())
}

#[tauri::command]
pub async fn open_video_dir(state: State<'_, AppState>) -> Result<(), String> {
    let current_dir = state.current_video_dir()?;
    run_blocking(move || {
        let validated = validate_video_dir(&current_dir)?;
        if !validated.exists() {
            fs::create_dir_all(&validated)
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
    })
    .await
}

/// S59 (R17): Mutates a clone of `AppConfig`, persists it via `save_fn` first,
/// and commits to the shared in-memory `Mutex<AppConfig>` ONLY after save succeeds.
pub(crate) fn update_config_transactionally<F, S>(
    config_arc: &Mutex<AppConfig>,
    mutate: F,
    save_fn: S,
) -> Result<AppConfig, String>
where
    F: FnOnce(&mut AppConfig) -> Result<(), String>,
    S: FnOnce(&AppConfig) -> Result<(), String>,
{
    let mut guard = config_arc
        .lock()
        .map_err(|_| "config lock poisoned".to_string())?;
    let mut next_cfg = guard.clone();
    mutate(&mut next_cfg)?;
    save_fn(&next_cfg)?;
    *guard = next_cfg.clone();
    Ok(next_cfg)
}

#[tauri::command]
pub async fn set_video_dir(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<RuntimeInfo, String> {
    if state.engine.is_recording_or_finalizing() {
        return Err("กรุณาจบคลิปที่กำลังอัดก่อนเปลี่ยนโฟลเดอร์เก็บวิดีโอ".to_string());
    }
    let requested = PathBuf::from(path.trim());
    let config_arc = state.config.clone();
    let video_dir_arc = state.video_dir.clone();
    let uninstall_method = state.uninstall_method;
    let media_base_url = state.media_base_url.clone();
    let media_token = state.media_token.clone();
    let active_recording = state.engine.active_recording();

    let (next_dir, info) = run_blocking(move || {
        let dir = validate_video_dir(&requested)?;
        ensure_dir_writable(&dir)?;
        let dir_for_cfg = dir.clone();
        let snapshot = update_config_transactionally(
            &config_arc,
            |cfg| {
                cfg.video_dir = dir_for_cfg;
                Ok(())
            },
            AppConfig::save,
        )?;
        if let Ok(mut guard) = video_dir_arc.write() {
            *guard = dir.clone();
        }
        let info = build_runtime_info(
            snapshot,
            uninstall_method,
            &media_base_url,
            &media_token,
            active_recording,
        );
        Ok((dir, info))
    })
    .await?;

    spawn_background_import(state.db.clone(), next_dir, Some(app));
    Ok(info)
}

#[tauri::command]
pub async fn set_work_url(state: State<'_, AppState>, url: String) -> Result<RuntimeInfo, String> {
    let trimmed = url.trim().to_string();
    let config_arc = state.config.clone();
    let uninstall_method = state.uninstall_method;
    let media_base_url = state.media_base_url.clone();
    let media_token = state.media_token.clone();
    let active_recording = state.engine.active_recording();

    run_blocking(move || {
        let snapshot = update_config_transactionally(
            &config_arc,
            |cfg| {
                if trimmed.is_empty() {
                    cfg.work_url = String::new();
                } else {
                    let parsed = validate_work_url(
                        &trimmed,
                        &cfg.allowed_work_hosts,
                        cfg.restrict_work_hosts,
                    )?;
                    cfg.work_url = parsed.to_string();
                }
                Ok(())
            },
            AppConfig::save,
        )?;
        Ok(build_runtime_info(
            snapshot,
            uninstall_method,
            &media_base_url,
            &media_token,
            active_recording,
        ))
    })
    .await
}

fn apply_work_site_settings_to_config(
    cfg: &mut AppConfig,
    work_url: Option<String>,
    work_sites: Option<Vec<WorkSite>>,
    restrict_work_hosts: Option<bool>,
    allowed_work_hosts: Option<Vec<String>>,
) -> Result<(), String> {
    if let Some(raw) = allowed_work_hosts {
        cfg.allowed_work_hosts = validate_allowed_hosts_list(&raw)?;
    }
    if let Some(flag) = restrict_work_hosts {
        cfg.restrict_work_hosts = flag;
    }
    if cfg.restrict_work_hosts && cfg.allowed_work_hosts.is_empty() {
        return Err(
            "กรุณาระบุโดเมนที่อนุญาตอย่างน้อย 1 รายการเมื่อเปิดโหมดจำกัดโดเมน".to_string(),
        );
    }
    if let Some(raw) = work_sites {
        cfg.work_sites = validate_work_sites(&raw)?;
    }
    if let Some(raw) = work_url {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            cfg.work_url.clear();
        } else {
            cfg.work_url = validate_work_url(
                trimmed,
                &cfg.allowed_work_hosts,
                cfg.restrict_work_hosts,
            )?
            .to_string();
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn set_work_site_settings(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    work_url: Option<String>,
    work_sites: Option<Vec<WorkSite>>,
    restrict_work_hosts: Option<bool>,
    allowed_work_hosts: Option<Vec<String>>,
) -> Result<RuntimeInfo, String> {
    let config_arc = state.config.clone();
    let uninstall_method = state.uninstall_method;
    let media_base_url = state.media_base_url.clone();
    let media_token = state.media_token.clone();
    let active_recording = state.engine.active_recording();

    let (snapshot, info) = run_blocking(move || {
        let snapshot = update_config_transactionally(
            &config_arc,
            |cfg| {
                apply_work_site_settings_to_config(
                    cfg,
                    work_url,
                    work_sites,
                    restrict_work_hosts,
                    allowed_work_hosts,
                )
            },
            AppConfig::save,
        )?;
        let info = build_runtime_info(
            snapshot.clone(),
            uninstall_method,
            &media_base_url,
            &media_token,
            active_recording,
        );
        Ok((snapshot, info))
    })
    .await?;

    {
        let _webview_guard = state.work_webview_lock.lock().await;
        if snapshot.restrict_work_hosts {
            let last_invalid = state
                .last_work_webview_url
                .lock()
                .map(|last| {
                    !last.is_empty()
                        && validate_work_url(&last, &snapshot.allowed_work_hosts, true).is_err()
                })
                .unwrap_or(false);
            let current_invalid = app
                .get_webview("work-site")
                .and_then(|wv| wv.url().ok())
                .map(|u| {
                    validate_work_url(u.as_str(), &snapshot.allowed_work_hosts, true).is_err()
                })
                .unwrap_or(false);
            if last_invalid || current_invalid {
                if let Some(wv) = app.get_webview("work-site") {
                    let _ = wv.close();
                }
                if let Ok(mut last) = state.last_work_webview_url.lock() {
                    last.clear();
                }
            }
        }
    }

    Ok(info)
}

#[tauri::command]
pub async fn set_camera_source(
    state: State<'_, AppState>,
    source_type: String,
    cctv_url: String,
) -> Result<RuntimeInfo, String> {
    if state.engine.is_recording_or_finalizing() {
        return Err("กรุณาจบคลิปที่กำลังอัดก่อนเปลี่ยนแหล่งสัญญาณกล้อง".to_string());
    }
    let clean_source = match source_type.trim().to_ascii_lowercase().as_str() {
        "cctv" => "cctv".to_string(),
        "usb" | "" => "usb".to_string(),
        _ => return Err("แหล่งสัญญาณกล้องต้องเป็น usb หรือ cctv เท่านั้น".to_string()),
    };

    let trimmed_url = cctv_url.trim();
    let clean_url = if clean_source == "cctv" || !trimmed_url.is_empty() {
        validate_cctv_url(trimmed_url)?.to_string()
    } else {
        String::new()
    };

    let config_arc = state.config.clone();
    let uninstall_method = state.uninstall_method;
    let media_base_url = state.media_base_url.clone();
    let media_token = state.media_token.clone();
    let active_recording = state.engine.active_recording();

    run_blocking(move || {
        let snapshot = update_config_transactionally(
            &config_arc,
            |cfg| {
                cfg.camera_source = clean_source;
                cfg.cctv_url = clean_url;
                Ok(())
            },
            AppConfig::save,
        )?;
        Ok(build_runtime_info(
            snapshot,
            uninstall_method,
            &media_base_url,
            &media_token,
            active_recording,
        ))
    })
    .await
}

#[tauri::command]
pub async fn set_recording_policy(
    state: State<'_, AppState>,
    retention_days: u32,
    max_recording_minutes: u32,
    auto_cleanup_min_free_gb: Option<u32>,
) -> Result<RuntimeInfo, String> {
    if state.engine.is_recording_or_finalizing() {
        return Err("กรุณาจบคลิปที่กำลังอัดก่อนเปลี่ยนนโยบายการบันทึก".to_string());
    }
    if retention_days > MAX_RETENTION_DAYS {
        return Err(format!("ระยะเวลาเก็บคลิปต้องอยู่ระหว่าง 0–{MAX_RETENTION_DAYS} วัน"));
    }
    if max_recording_minutes > MAX_RECORDING_MINUTES_LIMIT {
        return Err(format!(
            "ความยาวคลิปสูงสุดต้องอยู่ระหว่าง 0–{MAX_RECORDING_MINUTES_LIMIT} นาที"
        ));
    }
    let min_free_gb = auto_cleanup_min_free_gb.unwrap_or(0);
    if min_free_gb > MAX_AUTO_CLEANUP_MIN_FREE_GB {
        return Err(format!(
            "เกณฑ์พื้นที่ว่างขั้นต่ำต้องอยู่ระหว่าง 0–{MAX_AUTO_CLEANUP_MIN_FREE_GB} GB"
        ));
    }

    let config_arc = state.config.clone();
    let uninstall_method = state.uninstall_method;
    let media_base_url = state.media_base_url.clone();
    let media_token = state.media_token.clone();
    let active_recording = state.engine.active_recording();

    run_blocking(move || {
        let snapshot = update_config_transactionally(
            &config_arc,
            |cfg| {
                cfg.retention_days = retention_days;
                cfg.max_recording_minutes = max_recording_minutes;
                cfg.auto_cleanup_min_free_gb = min_free_gb;
                Ok(())
            },
            AppConfig::save,
        )?;
        Ok(build_runtime_info(
            snapshot,
            uninstall_method,
            &media_base_url,
            &media_token,
            active_recording,
        ))
    })
    .await
}

#[tauri::command]
pub async fn set_video_quality(
    state: State<'_, AppState>,
    quality: String,
) -> Result<RuntimeInfo, String> {
    if state.is_shutting_down() {
        return Err("โปรแกรมกำลังปิดเพื่ออัปเดตหรือถอนการติดตั้ง".to_string());
    }
    if state.engine.is_recording_or_finalizing() {
        return Err("กรุณาจบคลิปก่อนเปลี่ยนคุณภาพวิดีโอ".to_string());
    }
    let clean_quality = validate_video_quality(&quality)?;

    let config_arc = state.config.clone();
    let uninstall_method = state.uninstall_method;
    let media_base_url = state.media_base_url.clone();
    let media_token = state.media_token.clone();
    let active_recording = state.engine.active_recording();

    run_blocking(move || {
        let snapshot = update_config_transactionally(
            &config_arc,
            |cfg| {
                cfg.video_quality = clean_quality;
                Ok(())
            },
            AppConfig::save,
        )?;
        Ok(build_runtime_info(
            snapshot,
            uninstall_method,
            &media_base_url,
            &media_token,
            active_recording,
        ))
    })
    .await
}

#[tauri::command]
pub async fn get_camera_focus(state: State<'_, AppState>) -> Result<CameraFocusState, String> {
    let engine = state.engine.clone();
    run_blocking(move || engine.get_camera_focus()).await
}

#[tauri::command]
pub async fn set_camera_focus(
    state: State<'_, AppState>,
    mode: String,
    value: Option<i32>,
) -> Result<CameraFocusState, String> {
    if state.is_shutting_down() {
        return Err("โปรแกรมกำลังปิดเพื่ออัปเดตหรือถอนการติดตั้ง".to_string());
    }
    if state.engine.is_recording_or_finalizing() {
        return Err("กรุณาจบคลิปก่อนปรับโฟกัสกล้อง".to_string());
    }
    let clean_mode = validate_camera_focus_mode(&mode)?;

    let engine = state.engine.clone();
    let config_arc = state.config.clone();

    run_blocking(move || {
        let updated = engine.set_camera_focus(clean_mode.clone(), value)?;
        let saved_value = if clean_mode == "manual" {
            Some(updated.value)
        } else {
            None
        };
        update_config_transactionally(
            &config_arc,
            |cfg| {
                cfg.camera_focus_mode = clean_mode;
                cfg.camera_focus_value = saved_value;
                Ok(())
            },
            AppConfig::save,
        )?;
        Ok(updated)
    })
    .await
}

fn is_work_navigation_allowed(config: &Mutex<AppConfig>, url: &str) -> bool {
    let Ok(guard) = config.lock() else {
        return false;
    };
    validate_work_url(url, &guard.allowed_work_hosts, guard.restrict_work_hosts).is_ok()
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn sync_work_webview(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    visible: bool,
    action: Option<String>,
) -> Result<(), String> {
    let _webview_guard = state.work_webview_lock.lock().await;
    let trimmed = url.trim();
    if trimmed.is_empty() {
        if let Some(wv) = app.get_webview("work-site") {
            let _ = wv.close();
        }
        if let Ok(mut last) = state.last_work_webview_url.lock() {
            last.clear();
        }
        return Ok(());
    }

    if !visible
        || !x.is_finite()
        || !y.is_finite()
        || !width.is_finite()
        || !height.is_finite()
        || width < 80.0
        || height < 80.0
    {
        if let Some(wv) = app.get_webview("work-site") {
            let _ = wv.hide();
        }
        return Ok(());
    }

    let cfg_snapshot = state.config_snapshot()?;
    let parsed = match validate_work_url(
        trimmed,
        &cfg_snapshot.allowed_work_hosts,
        cfg_snapshot.restrict_work_hosts,
    ) {
        Ok(url) => url,
        Err(err) => {
            if let Some(wv) = app.get_webview("work-site") {
                let _ = wv.close();
            }
            if let Ok(mut last) = state.last_work_webview_url.lock() {
                last.clear();
            }
            return Err(err);
        }
    };
    let pos = tauri::LogicalPosition::new(x.max(0.0), y.max(0.0));
    let size = tauri::LogicalSize::new(width.clamp(80.0, 7680.0), height.clamp(80.0, 4320.0));

    if let Some(wv) = app.get_webview("work-site") {
        wv.set_bounds(tauri::Rect {
            position: pos.into(),
            size: size.into(),
        })
        .map_err(|e| format!("ปรับขนาดพื้นที่เว็บงานไม่สำเร็จ: {e}"))?;
        let _ = wv.show();

        let prev_url = state
            .last_work_webview_url
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        if action.as_deref() == Some("reload") {
            wv.reload()
                .map_err(|e| format!("รีโหลดหน้าเว็บงานไม่สำเร็จ: {e}"))?;
        } else if action.as_deref() == Some("home") || prev_url != parsed.as_str() {
            wv.navigate(parsed.clone())
                .map_err(|e| format!("ไม่สามารถเปิด URL ในพื้นที่เว็บงาน: {e}"))?;
            if let Ok(mut last) = state.last_work_webview_url.lock() {
                *last = parsed.to_string();
            }
        }
        return Ok(());
    }

    let parent = app
        .get_window("main")
        .ok_or_else(|| "ไม่พบหน้าต่างหลักของโปรแกรม".to_string())?;
    let nav_config = state.config.clone();
    let popup_config = state.config.clone();
    let popup_app = app.clone();

    let builder =
        tauri::webview::WebviewBuilder::new("work-site", tauri::WebviewUrl::External(parsed.clone()))
            .on_navigation(move |nav_url| {
                is_work_navigation_allowed(&nav_config, nav_url.as_str())
            })
            .on_new_window(move |win_url, _features| {
                if is_work_navigation_allowed(&popup_config, win_url.as_str()) {
                    if let Some(wv) = popup_app.get_webview("work-site") {
                        let _ = wv.navigate(win_url);
                    }
                }
                NewWindowResponse::Deny
            })
            .on_permission_request(|_webview, _kind| PermissionResponse::Deny)
            // Sites in the embedded webview must not drop files on the packing station.
            .on_download(|_webview, _event| false);

    parent
        .add_child(builder, pos, size)
        .map_err(|e| format!("แสดงเว็บงานภายในโปรแกรมไม่สำเร็จ: {e}"))?;

    if let Ok(mut last) = state.last_work_webview_url.lock() {
        *last = parsed.to_string();
    }

    Ok(())
}

async fn shutdown_app_after_handoff(app: &tauri::AppHandle, state: &AppState) -> Result<(), String> {
    // R33: Wait properly for capture engine shutdown (never an unsafe 800ms / 1.5s force-exit
    // hack) and only tear down camera/work-site AFTER installer/uninstaller handoff succeeded.
    let engine = state.engine.clone();
    let leftover = run_blocking(move || {
        let _ = engine.stop_camera(None);
        Ok(engine.shutdown_and_wait(HANDOFF_SHUTDOWN_TIMEOUT))
    })
    .await?;
    if let Some(Ok(completed)) = leftover {
        if let Err(err) = persist_completed(state, completed) {
            tracing::warn!("saving clip during handoff shutdown failed: {err}");
        }
    }
    if let Some(wv) = app.get_webview("work-site") {
        let _ = wv.close();
    }

    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        if let Some(win) = app_handle.get_window("main") {
            let _ = win.close();
        }
        app_handle.exit(0);
    });
    Ok(())
}

#[tauri::command]
pub async fn launch_uninstaller(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    if state.engine.is_recording_or_finalizing() {
        return Err("กรุณาจบคลิปที่กำลังอัดก่อนถอนการติดตั้งโปรแกรม".to_string());
    }
    if state.update_in_progress.load(Ordering::Acquire) {
        return Err("กำลังดำเนินการอัปเดตอยู่ กรุณารอสักครู่".to_string());
    }

    // R33: Block new recordings while launching the uninstaller; if UAC is cancelled or launch
    // fails, ShutdownGuard drops and restores normal operation without tearing down camera/UI.
    let mut shutdown_guard = ShutdownGuard::try_acquire(Some(state.engine.clone()))?;
    if state.engine.is_recording_or_finalizing() {
        return Err("กรุณาจบคลิปที่กำลังอัดก่อนถอนการติดตั้งโปรแกรม".to_string());
    }

    let should_exit = run_blocking(move || {
        let target = detect_uninstall_target();
        spawn_uninstaller(&target)
    })
    .await?;

    if should_exit {
        shutdown_guard.disarm();
        shutdown_app_after_handoff(&app, &state).await?;
        Ok("กำลังเปิดตัวถอนการติดตั้งและปิดโปรแกรม Packing Cam...".to_string())
    } else {
        // Opening Windows Settings does not exit the app; release shutdown guard on return.
        Ok("เปิดหน้าต่าง Apps & Features ของ Windows แล้ว กรุณาเลือก Packing Cam → Uninstall จากรายการ และปิดโปรแกรมนี้ก่อนดำเนินการ".to_string())
    }
}

struct UpdateBusyGuard(Arc<AtomicBool>);
impl Drop for UpdateBusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// D2: Locks `update_repo` read-only from the UI — rejects any non-empty request
/// that differs from the current `config.json` value.
fn validate_update_repo_unchanged(requested: Option<&str>, current: &str) -> Result<(), String> {
    if let Some(raw) = requested {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && trimmed != current {
            return Err(
                "ไม่สามารถแก้ที่อยู่ repo อัปเดตจากหน้าจอได้ — กรุณาแก้ในไฟล์ config.json โดยตรง"
                    .to_string(),
            );
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn check_for_update(state: State<'_, AppState>) -> Result<UpdateCheckResult, String> {
    let uninstall_method = state.uninstall_method;
    let update_repo = state.config_snapshot()?.update_repo;
    let token = run_blocking(|| Ok(load_update_token())).await?;
    let release = check_latest_release(
        &update_repo,
        token.as_deref(),
        env!("CARGO_PKG_VERSION"),
        uninstall_method,
    )
    .await?;
    Ok(release.info)
}

#[tauri::command]
pub async fn set_update_settings(
    state: State<'_, AppState>,
    repo: Option<String>,
    token: Option<String>,
    clear_token: Option<bool>,
) -> Result<RuntimeInfo, String> {
    if state.update_in_progress.load(Ordering::Acquire) {
        return Err("กำลังดำเนินการอัปเดตอยู่ กรุณารอสักครู่".to_string());
    }

    let snapshot = state.config_snapshot()?;
    validate_update_repo_unchanged(repo.as_deref(), &snapshot.update_repo)?;

    let uninstall_method = state.uninstall_method;
    let media_base_url = state.media_base_url.clone();
    let media_token = state.media_token.clone();
    let active_recording = state.engine.active_recording();

    run_blocking(move || {
        if clear_token == Some(true) {
            clear_update_token()?;
        } else if let Some(raw_token) = token {
            if !raw_token.trim().is_empty() {
                save_update_token(&raw_token)?;
            }
        }

        Ok(build_runtime_info(
            snapshot,
            uninstall_method,
            &media_base_url,
            &media_token,
            active_recording,
        ))
    })
    .await
}

#[tauri::command]
pub async fn install_update(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    // D1: Refuse in-app installation immediately when no pinned trust anchor is compiled in.
    let _trust = require_update_trust_policy()?;

    if state.is_shutting_down() {
        return Err("โปรแกรมกำลังปิดเพื่ออัปเดตหรือถอนการติดตั้งอยู่แล้ว".to_string());
    }
    if state.engine.is_recording_or_finalizing() {
        return Err("กรุณาจบคลิปที่กำลังอัดก่อนอัปเดตโปรแกรม".to_string());
    }
    if state
        .update_in_progress
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("กำลังดำเนินการอัปเดตอยู่แล้ว กรุณารอสักครู่".to_string());
    }
    let _busy = UpdateBusyGuard(state.update_in_progress.clone());

    let _ = app.emit(
        "update-progress",
        UpdateProgressEvent {
            stage: "checking".to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            percent: None,
        },
    );

    let uninstall_method = state.uninstall_method;
    let update_repo = state.config_snapshot()?.update_repo;
    let token = run_blocking(|| Ok(load_update_token())).await?;

    let release = check_latest_release(
        &update_repo,
        token.as_deref(),
        env!("CARGO_PKG_VERSION"),
        uninstall_method,
    )
    .await?;
    if !release.info.update_available {
        return Err(format!(
            "คุณใช้งานเวอร์ชันล่าสุดอยู่แล้ว (v{})",
            release.info.current_version
        ));
    }
    ensure_matching_installer_kind(uninstall_method, &release.info.installer_kind)?;

    let verified = download_verified_installer(
        &release,
        token.as_deref(),
        &updates_dir(),
        |progress| {
            let _ = app.emit("update-progress", progress);
        },
    )
    .await?;

    let db = state.db.clone();
    let ver = release.info.latest_version.clone();
    let installer_name = release.info.installer_name.clone();
    let sha256 = verified.sha256.clone();
    let _ = run_blocking(move || {
        db.log_event(
            "app_update",
            None,
            &installer_name,
            &format!("to=v{ver} sha256={sha256}"),
        )
    })
    .await;

    // R33: Acquire shutdown guard and require idle BEFORE launching installer.
    // Do NOT stop camera or close work-site until installer launch actually succeeds so
    // cancelling UAC leaves the packing station running cleanly.
    let mut shutdown_guard = ShutdownGuard::try_acquire(Some(state.engine.clone()))?;
    if state.engine.is_recording_or_finalizing() {
        return Err("กรุณาจบคลิปที่กำลังอัดก่อนติดตั้งอัปเดต".to_string());
    }

    let _ = app.emit(
        "update-progress",
        UpdateProgressEvent {
            stage: "installing".to_string(),
            downloaded_bytes: release.info.installer_size,
            total_bytes: Some(release.info.installer_size),
            percent: Some(100),
        },
    );

    let kind = release.info.installer_kind.clone();
    run_blocking(move || {
        // Keep `verified` (holding the FILE_SHARE_READ-only file handle) alive across launch (R18).
        spawn_update_installer(&verified, &kind)
    })
    .await?;

    shutdown_guard.disarm();
    shutdown_app_after_handoff(&app, &state).await?;

    if release.info.installer_kind == "msi" {
        Ok(format!(
            "กำลังอัปเดตเป็นเวอร์ชัน v{} ผ่าน Windows Installer (MSI) และปิดโปรแกรม — กรุณาเปิด Packing Cam ใหม่หลังติดตั้งเสร็จ",
            release.info.latest_version
        ))
    } else {
        Ok(format!(
            "กำลังอัปเดตเป็นเวอร์ชัน v{} และรีสตาร์ทโปรแกรมอัตโนมัติ...",
            release.info.latest_version
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        update_config_transactionally, validate_export_destination,
        validate_export_integrity_fields, validate_update_repo_unchanged, ShutdownGuard,
        APP_SHUTTING_DOWN,
    };
    use crate::config::AppConfig;
    use crate::db::RecordSignature;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;
    use std::sync::Mutex;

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

    #[test]
    fn transactional_config_update_rolls_back_in_memory_on_save_failure() {
        let dir = std::env::temp_dir().join(format!("packing-cam-cfg-tx-{}", std::process::id()));
        let initial = AppConfig::load_from_paths(&dir.join("cfg"), &dir.join("data"));
        let original_retention = initial.retention_days;
        let original_video_dir = initial.video_dir.clone();
        let config_mutex = Mutex::new(initial);

        let err = update_config_transactionally(
            &config_mutex,
            |cfg| {
                cfg.retention_days = 3;
                cfg.video_dir = PathBuf::from("/tmp/new-video-dir");
                Ok(())
            },
            |_cfg| Err("disk full".to_string()),
        )
        .unwrap_err();
        assert_eq!(err, "disk full");

        // In-memory config MUST remain unchanged after save failure (R17).
        let after_fail = config_mutex.lock().unwrap().clone();
        assert_eq!(after_fail.retention_days, original_retention);
        assert_eq!(after_fail.video_dir, original_video_dir);

        // Once save succeeds, in-memory config updates atomically.
        let committed = update_config_transactionally(
            &config_mutex,
            |cfg| {
                cfg.retention_days = 14;
                Ok(())
            },
            |_cfg| Ok(()),
        )
        .unwrap();
        assert_eq!(committed.retention_days, 14);
        assert_eq!(config_mutex.lock().unwrap().retention_days, 14);
    }

    #[test]
    fn update_repo_is_read_only_from_ui() {
        let current = "Korraphol/Packing-Cam";
        assert!(validate_update_repo_unchanged(None, current).is_ok());
        assert!(validate_update_repo_unchanged(Some(""), current).is_ok());
        assert!(validate_update_repo_unchanged(Some("   "), current).is_ok());
        assert!(validate_update_repo_unchanged(Some(current), current).is_ok());
        assert!(validate_update_repo_unchanged(Some("  Korraphol/Packing-Cam  "), current).is_ok());
        let err = validate_update_repo_unchanged(Some("attacker/evil"), current).unwrap_err();
        assert!(err.contains("config.json"));
    }

    #[test]
    fn export_integrity_blocks_invalid_signature_and_empty_sha256() {
        let hash = "a".repeat(64);
        assert!(validate_export_integrity_fields(RecordSignature::Valid, &hash).is_ok());
        assert!(validate_export_integrity_fields(RecordSignature::Unsigned, &hash).is_ok());
        assert!(validate_export_integrity_fields(RecordSignature::Unverifiable, &hash).is_ok());
        assert!(validate_export_integrity_fields(RecordSignature::Invalid, &hash).is_err());
        assert!(validate_export_integrity_fields(RecordSignature::Valid, "").is_err());
        assert!(validate_export_integrity_fields(RecordSignature::Unsigned, "   ").is_err());
        assert!(validate_export_integrity_fields(RecordSignature::Unverifiable, "").is_err());
    }

    #[test]
    fn degraded_config_blocks_recording() {
        use super::ensure_config_ready_for_recording;
        let dir = std::env::temp_dir().join(format!(
            "packing-cam-cfg-degraded-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let ok_cfg = AppConfig::load_from_paths(&dir.join("cfg"), &dir.join("data"));
        assert!(ensure_config_ready_for_recording(&ok_cfg).is_ok());

        let mut bad_cfg = ok_cfg.clone();
        bad_cfg.load_degraded = true;
        bad_cfg.load_error = Some("invalid json".to_string());
        let err = ensure_config_ready_for_recording(&bad_cfg).unwrap_err();
        assert!(err.contains("config.json"));
        assert!(err.contains("invalid json"));
    }

    #[test]
    fn videos_changed_notifier_invalidates_db_calendar_cache() {
        use super::VideosChangedNotifier;
        use crate::db::Database;
        use std::sync::Arc;

        let dir = std::env::temp_dir().join(format!(
            "packing-cam-cal-inv-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let day = dir.join("2026-12_December").join("2026-12-05");
        fs::create_dir_all(&day).unwrap();
        let db = Arc::new(Database::open_in_memory().unwrap());

        let notifier = VideosChangedNotifier::new();
        notifier.attach_db(&db);
        // Prime calendar cache.
        let cal1 = db.video_calendar_on_disk(&dir).unwrap();
        assert!(cal1.days.is_empty());

        // Notifying invalidates the cache without panicking.
        notifier.notify("file_missing");
        assert_eq!(notifier.test_emitted_count(), 1);
        let cal2 = db.video_calendar_on_disk(&dir).unwrap();
        assert!(cal2.days.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shutdown_guard_resets_on_cancel_and_stays_set_when_disarmed() {
        use crate::recorder::CameraEngine;
        use std::sync::Arc;

        APP_SHUTTING_DOWN.store(false, Ordering::Release);
        let engine = Arc::new(CameraEngine::new());
        assert!(!engine.is_shutting_down());
        {
            let guard = ShutdownGuard::try_acquire(Some(engine.clone())).unwrap();
            assert!(APP_SHUTTING_DOWN.load(Ordering::Acquire));
            assert!(engine.is_shutting_down());
            assert!(ShutdownGuard::try_acquire(Some(engine.clone())).is_err());
            drop(guard);
        }
        assert!(!APP_SHUTTING_DOWN.load(Ordering::Acquire));
        assert!(!engine.is_shutting_down());

        let mut guard = ShutdownGuard::try_acquire(Some(engine.clone())).unwrap();
        assert!(engine.is_shutting_down());
        guard.disarm();
        drop(guard);
        assert!(APP_SHUTTING_DOWN.load(Ordering::Acquire));
        assert!(engine.is_shutting_down());

        engine.set_shutting_down(false);
        APP_SHUTTING_DOWN.store(false, Ordering::Release);
    }

    #[test]
    fn recorder_sidecar_roundtrips_into_db_reconcile() {
        use crate::db::Database;
        use crate::recorder::{
            sidecar_path_for_video, write_recording_sidecar, RecordingSidecar,
        };
        use std::time::Duration;

        let dir = std::env::temp_dir().join(format!(
            "packing-cam-sidecar-e2e-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let day_dir = dir.join("2026-12_December").join("2026-12-01");
        fs::create_dir_all(&day_dir).unwrap();
        let video_path = day_dir.join("ORD-20261201-101500-123-a1b2c3d4.mp4");
        fs::write(&video_path, b"fake-mp4-bytes").unwrap();

        // Backdate file mtime beyond RECONCILE_MIN_AGE (120s) so reconcile picks it up.
        let past = std::time::SystemTime::now() - Duration::from_secs(300);
        fs::OpenOptions::new()
            .write(true)
            .open(&video_path)
            .unwrap()
            .set_modified(past)
            .unwrap();

        let sidecar = RecordingSidecar {
            order_code: "ออเดอร์/ไทย-001".to_string(),
            operator: "สมชาย".to_string(),
            station: "PACK-09".to_string(),
            started_at: "2026-12-01T03:15:00Z".to_string(),
        };
        let sidecar_path = write_recording_sidecar(&video_path, &sidecar).unwrap();
        assert_eq!(sidecar_path, sidecar_path_for_video(&video_path).unwrap());
        assert!(sidecar_path.exists());

        let db = Database::open_in_memory().unwrap();
        let imported = db.reconcile_untracked_videos(&dir).unwrap();
        assert_eq!(imported, 1);

        let rec = db
            .find_video_record("2026-12_December/2026-12-01/ORD-20261201-101500-123-a1b2c3d4.mp4")
            .unwrap();
        assert_eq!(rec.order, "ออเดอร์/ไทย-001");
        assert_eq!(rec.operator, "สมชาย");
        assert_eq!(rec.station, "PACK-09");
        assert_eq!(rec.created_at, "2026-12-01T03:15:00+00:00");
        assert!(!sidecar_path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn video_list_dto_serializes_has_more_and_retention_days() {
        use super::VideoListDto;

        let dto = VideoListDto {
            items: Vec::new(),
            retention_days: 30,
            has_more: true,
        };
        let value = serde_json::to_value(&dto).unwrap();
        assert_eq!(value["retention_days"], 30);
        assert_eq!(value["hasMore"], true);
        assert!(value["items"].is_array());
    }

    #[test]
    fn missing_clip_helpers_notify_only_for_tracked_records_and_throttle_bursts() {
        use super::{
            resolve_db_video_path_with, verify_record_on_disk_for_pin, VideosChangedNotifier,
            MISSING_CLIP_PIN_ERROR,
        };
        use crate::db::{Database, NewVideo};
        use std::time::Duration;

        let root = std::env::temp_dir().join(format!(
            "packing-cam-cmd-miss-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let day = root.join("2026-12_December").join("2026-12-04");
        fs::create_dir_all(&day).unwrap();
        let rel = "2026-12_December/2026-12-04/ORD-1.mp4";
        let clip_path = root.join(rel);
        fs::write(&clip_path, b"video").unwrap();

        let db = Database::open_in_memory().unwrap();
        let rec = db
            .insert_video(&NewVideo {
                order: "ORD-1".to_string(),
                operator: "Ann".to_string(),
                station: "PACK-01".to_string(),
                width: 1280,
                height: 720,
                fps: 30,
                duration_ms: 1000,
                bytes: 5,
                rel_path: rel.to_string(),
                base_dir: root.to_string_lossy().to_string(),
                created_at: "2026-12-04T01:00:00Z".to_string(),
                ended_at: "2026-12-04T01:00:01Z".to_string(),
                sha256: "abc".to_string(),
            })
            .unwrap();

        let notifier = VideosChangedNotifier::new();

        // Unknown record must NOT emit videos-changed.
        assert!(resolve_db_video_path_with(&db, &root, &notifier, "videos/2026/01/01/nope.mp4").is_err());
        assert!(verify_record_on_disk_for_pin(&db, 999_999, &root, &notifier).is_err());
        assert_eq!(notifier.test_emitted_count(), 0);

        // Existing file succeeds without emitting videos-changed.
        assert!(resolve_db_video_path_with(&db, &root, &notifier, &format!("videos/{rel}")).is_ok());
        assert!(verify_record_on_disk_for_pin(&db, rec.id, &root, &notifier).is_ok());
        assert_eq!(notifier.test_emitted_count(), 0);

        // Delete file -> both helpers fail and notify videos-changed.
        fs::remove_file(&clip_path).unwrap();
        assert!(resolve_db_video_path_with(&db, &root, &notifier, &format!("videos/{rel}")).is_err());
        assert_eq!(notifier.test_emitted_count(), 1);

        let pin_err = verify_record_on_disk_for_pin(&db, rec.id, &root, &notifier).unwrap_err();
        assert_eq!(pin_err, MISSING_CLIP_PIN_ERROR);
        assert_eq!(notifier.test_emitted_count(), 2);

        // Throttled notifier coalesces rapid bursts.
        let throttled = VideosChangedNotifier::new();
        throttled.notify_throttled("file_missing", Duration::from_secs(60));
        throttled.notify_throttled("file_missing", Duration::from_secs(60));
        throttled.notify_throttled("file_missing", Duration::from_secs(60));
        assert_eq!(throttled.test_emitted_count(), 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn runtime_info_serializes_video_quality_and_focus_fields() {
        use super::build_runtime_info;
        use crate::config::WorkSite;

        let dir = std::env::temp_dir().join(format!(
            "packing-cam-cmd-rt-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let mut cfg = AppConfig::load_from_paths(&dir.join("cfg"), &dir.join("data"));
        cfg.video_quality = "compact".to_string();
        cfg.camera_focus_mode = "manual".to_string();
        cfg.camera_focus_value = Some(45);
        cfg.restrict_work_hosts = true;
        cfg.work_sites = vec![WorkSite {
            id: "site-1".to_string(),
            name: "Shopee".to_string(),
            url: "https://seller.shopee.co.th/".to_string(),
        }];

        let info = build_runtime_info(cfg, "msi", "http://127.0.0.1:1234", "tok", None);
        let json = serde_json::to_value(&info).unwrap();
        assert_eq!(json["videoQuality"], "compact");
        assert_eq!(json["cameraFocusMode"], "manual");
        assert_eq!(json["cameraFocusValue"], 45);
        assert_eq!(json["restrictWorkHosts"], true);
        assert_eq!(json["workSites"][0]["id"], "site-1");
        assert_eq!(json["workSites"][0]["name"], "Shopee");
        assert_eq!(json["workSites"][0]["url"], "https://seller.shopee.co.th/");
    }

    #[test]
    fn work_site_settings_and_live_navigation_policy() {
        use super::{apply_work_site_settings_to_config, is_work_navigation_allowed};
        use crate::config::WorkSite;

        let dir = std::env::temp_dir().join(format!(
            "packing-cam-cmd-ws-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let initial = AppConfig::load_from_paths(&dir.join("cfg"), &dir.join("data"));
        let config_mutex = Mutex::new(initial);

        // Default restrict_work_hosts = false allows public https:// sites live.
        assert!(is_work_navigation_allowed(
            &config_mutex,
            "https://seller.shopee.co.th/portal"
        ));
        assert!(!is_work_navigation_allowed(
            &config_mutex,
            "http://seller.shopee.co.th/portal"
        ));

        // Enabling restriction with empty allowed_work_hosts is rejected.
        let empty_err = update_config_transactionally(
            &config_mutex,
            |cfg| {
                apply_work_site_settings_to_config(cfg, None, None, Some(true), Some(vec![]))
            },
            |_| Ok(()),
        )
        .unwrap_err();
        assert!(empty_err.contains("โดเมนที่อนุญาตอย่างน้อย 1 รายการ"));

        // Enabling restriction with custom hosts and bookmarks takes effect live.
        update_config_transactionally(
            &config_mutex,
            |cfg| {
                apply_work_site_settings_to_config(
                    cfg,
                    Some("https://wms.company.co.th/pack".to_string()),
                    Some(vec![
                        WorkSite {
                            id: "wms".to_string(),
                            name: "WMS".to_string(),
                            url: "https://wms.company.co.th/pack".to_string(),
                        },
                        WorkSite {
                            id: "shopee".to_string(),
                            name: "Shopee".to_string(),
                            url: "https://seller.shopee.co.th/".to_string(),
                        },
                    ]),
                    Some(true),
                    Some(vec!["https://wms.company.co.th/login".to_string()]),
                )
            },
            |_| Ok(()),
        )
        .unwrap();

        assert!(is_work_navigation_allowed(
            &config_mutex,
            "https://wms.company.co.th/order/1"
        ));
        assert!(!is_work_navigation_allowed(
            &config_mutex,
            "https://seller.shopee.co.th/portal"
        ));

        // Disabling restriction restores public https:// access live without losing bookmarks.
        let updated = update_config_transactionally(
            &config_mutex,
            |cfg| apply_work_site_settings_to_config(cfg, None, None, Some(false), None),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(updated.work_sites.len(), 2);
        assert!(is_work_navigation_allowed(
            &config_mutex,
            "https://seller.shopee.co.th/portal"
        ));
    }
}

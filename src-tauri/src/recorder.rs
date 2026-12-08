use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};
use tokio::sync::watch;

const CAMERA_CMD_TIMEOUT: Duration = Duration::from_secs(20);
const ENGINE_DEADLINE_SAFETY_MARGIN: Duration = Duration::from_secs(3);
const STOP_RECORDING_TIMEOUT: Duration = Duration::from_secs(60);
const COMPLETION_RETRY_MAX_ATTEMPTS: usize = 3;
const COMPLETION_RETRY_BACKOFF: [Duration; 2] =
    [Duration::from_millis(250), Duration::from_millis(750)];
const MAX_CAPTURE_RESPAWNS: u32 = 5;
const MIN_ACCEPTABLE_USB_FPS: u32 = 15;
/// Tolerance (in milli-FPS, 0.1 fps) so NTSC fractional rates like 30000/1001 (29.97)
/// or 60000/1001 (59.94) are treated as meeting integer targets 30 / 60 fps.
const NTSC_TOLERANCE_MFPS: u64 = 100;
pub const SIDECAR_SUFFIX: &str = ".pcam-meta.json";
const MAX_SIDECAR_BYTES: u64 = 16 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraDevice {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub struct CameraConfig {
    pub source_type: String,
    pub device_id: String,
    pub cctv_url: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    #[serde(default = "crate::config::default_camera_focus_mode")]
    pub focus_mode: String,
    #[serde(default)]
    pub focus_value: Option<i32>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CameraFocusState {
    pub supported: bool,
    pub supports_auto: bool,
    pub supports_manual: bool,
    pub mode: String,
    pub value: i32,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub default_value: i32,
}

impl CameraFocusState {
    pub fn unsupported() -> Self {
        Self {
            supported: false,
            supports_auto: false,
            supports_manual: false,
            mode: "unsupported".to_string(),
            value: 0,
            min: 0,
            max: 0,
            step: 1,
            default_value: 0,
        }
    }
}

/// Clamps and snaps a manual focus value to `[min, max]` aligned to `step` from `min`.
pub fn clamp_focus_value(value: i32, min: i32, max: i32, step: i32) -> i32 {
    if min >= max {
        return min;
    }
    let clamped = value.clamp(min, max);
    if step <= 1 {
        return clamped;
    }
    let min64 = i64::from(min);
    let max64 = i64::from(max);
    let step64 = i64::from(step);
    let offset = i64::from(clamped) - min64;
    let snapped_steps = (offset + step64 / 2) / step64;
    (min64 + snapped_steps * step64).clamp(min64, max64) as i32
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActualCameraFormat {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Friendly name of the device that was actually opened.
    pub device_label: String,
    /// `true` when the saved USB camera was not found and another one was opened instead.
    pub device_fallback: bool,
    /// `true` when the camera did not support the requested resolution/FPS and a fallback mode was used.
    pub format_fallback: bool,
    /// Monotonic generation ID of this camera session (prevents stale stop races).
    pub camera_gen: u64,
    /// Current software-controllable focus capability and state (USB cameras only).
    pub focus: CameraFocusState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodingProfile {
    pub avg_bitrate: u32,
    pub peak_bitrate: u32,
    pub gop_frames: u32,
}

/// Computes H.264 Peak-Constrained VBR encoding parameters from resolution, FPS, and quality preset.
pub fn compute_encoding_profile(
    width: u32,
    _height: u32,
    fps: u32,
    quality: &str,
) -> EncodingProfile {
    let base: u32 = if width >= 3840 {
        7_500_000
    } else if width >= 2560 {
        4_500_000
    } else if width >= 1920 {
        2_500_000
    } else {
        1_400_000
    };

    let quality_mult: f64 = match quality.trim().to_ascii_lowercase().as_str() {
        "compact" => 0.65,
        "high" => 1.5,
        _ => 1.0,
    };

    let fps_clamped = fps.clamp(1, 120);
    let fps_factor = (f64::from(fps_clamped) / 30.0)
        .powf(0.60)
        .clamp(0.50, 1.55);

    let raw_avg = (f64::from(base) * quality_mult * fps_factor).round() as u32;
    let rounded_avg = ((raw_avg + 25_000) / 50_000) * 50_000;
    let avg_bitrate = rounded_avg.clamp(350_000, 18_000_000);
    let peak_bitrate = (avg_bitrate.saturating_mul(3) / 2).clamp(avg_bitrate, 25_000_000);
    let gop_frames = fps_clamped.saturating_mul(2).clamp(15, 120);

    EncodingProfile {
        avg_bitrate,
        peak_bitrate,
        gop_frames,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRecordingInfo {
    pub order: String,
    pub started_at_ms: i64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub device_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStoppedPayload {
    pub reason: String,
    pub order: String,
}

/// Candidate native USB camera mode with exact rational frame rate (`fps_num / fps_den`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsbModeCandidate {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
}

impl UsbModeCandidate {
    pub fn integer_fps(width: u32, height: u32, fps: u32) -> Self {
        Self {
            width,
            height,
            fps_num: fps.max(1),
            fps_den: 1,
        }
    }

    /// Frame rate in milli-FPS (`fps * 1000`), rounded to nearest integer.
    /// For example `30000/1001` -> `29970`, `60000/1001` -> `59940`.
    pub fn milli_fps(self) -> u64 {
        let den = u64::from(self.fps_den.max(1));
        (u64::from(self.fps_num).saturating_mul(1000) + den / 2) / den
    }

    /// Rounded integer FPS for UI display (`30000/1001` -> `30` instead of truncating to `29`).
    pub fn display_fps(self) -> u32 {
        let den = u64::from(self.fps_den.max(1));
        ((u64::from(self.fps_num) + den / 2) / den).max(1) as u32
    }
}

/// Picks the index of the best native USB camera mode from `modes`, returning
/// `Some((index, format_fallback))` or `None` when `modes` is empty.
///
/// Ranking order (R10/R11):
/// 1. Acceptable FPS floor (`min_acceptable_fps = target_fps.min(15)`): modes meeting the floor
///    always outrank modes below it (e.g. 720p@30 beats 1080p@5 when requesting 1080p@30).
/// 2. Exact resolution match, then closest pixel area.
/// 3. Smallest FPS >= target FPS (with 0.1 fps NTSC tolerance for 30000/1001 etc.); if no mode
///    reaches target FPS, highest FPS < target FPS.
pub fn select_best_usb_mode_index(
    modes: &[UsbModeCandidate],
    req_w: u32,
    req_h: u32,
    req_fps: u32,
) -> Option<(usize, bool)> {
    if modes.is_empty() {
        return None;
    }
    let target_w = if req_w > 0 { req_w } else { 1280 };
    let target_h = if req_h > 0 { req_h } else { 720 };
    let target_fps = if req_fps > 0 { req_fps } else { 30 };
    let target_area = i64::from(target_w) * i64::from(target_h);
    let target_mfps = u64::from(target_fps) * 1000;
    let min_acceptable_mfps = u64::from(target_fps.min(MIN_ACCEPTABLE_USB_FPS)) * 1000;

    let (best_idx, best) = modes
        .iter()
        .enumerate()
        .min_by_key(|&(_, m)| {
            let mode_mfps = m.milli_fps();
            let below_floor = u8::from(mode_mfps + NTSC_TOLERANCE_MFPS < min_acceptable_mfps);
            let exact_res = u8::from(!(m.width == target_w && m.height == target_h));
            let area_diff = (i64::from(m.width) * i64::from(m.height) - target_area).abs();
            let meets_target = mode_mfps + NTSC_TOLERANCE_MFPS >= target_mfps;
            let fps_below_target = u8::from(!meets_target);
            let fps_distance = if meets_target {
                mode_mfps.abs_diff(target_mfps)
            } else {
                target_mfps.saturating_sub(mode_mfps)
            };
            (
                below_floor,
                exact_res,
                area_diff,
                fps_below_target,
                fps_distance,
            )
        })?;

    let fallback = best.width != target_w
        || best.height != target_h
        || best.milli_fps().abs_diff(target_mfps) > NTSC_TOLERANCE_MFPS;
    Some((best_idx, fallback))
}

/// Picks the closest native `(width, height, fps)` mode for a USB camera.
/// Returns `Some((w, h, fps, format_fallback))` or `None` when `modes` is empty.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn select_best_usb_mode(
    modes: &[(u32, u32, u32)],
    req_w: u32,
    req_h: u32,
    req_fps: u32,
) -> Option<(u32, u32, u32, bool)> {
    let candidates: Vec<UsbModeCandidate> = modes
        .iter()
        .map(|&(w, h, fps)| UsbModeCandidate::integer_fps(w, h, fps))
        .collect();
    let (idx, fallback) = select_best_usb_mode_index(&candidates, req_w, req_h, req_fps)?;
    let (w, h, fps) = modes[idx];
    Some((w, h, fps, fallback))
}

/// Sidecar JSON written alongside a clip (`<final_stem>.pcam-meta.json`) when recording starts
/// so reconciliation can restore the exact un-sanitized order code, operator, station, and start
/// timestamp if the process exits or times out before SQLite persistence succeeds (R6/R30).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordingSidecar {
    pub order_code: String,
    pub operator: String,
    pub station: String,
    pub started_at: String,
}

/// Returns `<dir>/<final_stem>.pcam-meta.json` for a clip path `<dir>/<final_stem>.mp4`.
pub fn sidecar_path_for_video(video_path: &Path) -> Option<PathBuf> {
    let stem = video_path.file_stem()?.to_str()?;
    if stem.is_empty() {
        return None;
    }
    Some(video_path.with_file_name(format!("{stem}{SIDECAR_SUFFIX}")))
}

/// Atomically writes `<final_stem>.pcam-meta.json` next to `video_path` using a temp file + rename.
pub fn write_recording_sidecar(
    video_path: &Path,
    sidecar: &RecordingSidecar,
) -> std::io::Result<PathBuf> {
    let sidecar_path = sidecar_path_for_video(video_path)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid video path"))?;
    let parent = sidecar_path
        .parent()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing parent dir"))?;
    fs::create_dir_all(parent)?;
    let json = serde_json::to_vec(sidecar)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

    let tmp_path = parent.join(format!(
        ".pcam-meta-{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));
    let write_res = (|| -> std::io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        f.write_all(&json)?;
        f.sync_all()?;
        drop(f);
        crate::config::rename_with_retry(&tmp_path, &sidecar_path)?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(sidecar_path)
}

/// Reads and validates `<final_stem>.pcam-meta.json` if present (non-symlink, <= 16 KB).
pub fn read_recording_sidecar(video_path: &Path) -> Option<RecordingSidecar> {
    let sidecar_path = sidecar_path_for_video(video_path)?;
    let meta = fs::symlink_metadata(&sidecar_path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_SIDECAR_BYTES {
        return None;
    }
    let bytes = fs::read(&sidecar_path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Best-effort removal of `<final_stem>.pcam-meta.json` once DB persistence succeeds.
pub fn remove_recording_sidecar(video_path: &Path) {
    let Some(sidecar_path) = sidecar_path_for_video(video_path) else {
        return;
    };
    if let Err(err) = fs::remove_file(&sidecar_path) {
        if err.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(
                "failed to remove recording sidecar {:?}: {err}",
                sidecar_path
            );
        }
    }
}

/// Removes the sidecar file corresponding to a persisted [`CompletedRecording`].
pub fn remove_recording_sidecar_for_completed(completed: &CompletedRecording) {
    let full_path = PathBuf::from(&completed.base_dir).join(&completed.rel_path);
    remove_recording_sidecar(&full_path);
}

/// Best-effort move of an explicit `.pcam-meta.json` sidecar file alongside `dst_video_path`
/// (e.g. when a clip or orphan temp is moved into `recovered/`, T31).
pub fn move_sidecar_file(src_sidecar: &Path, dst_video_path: &Path) {
    let Ok(meta) = fs::symlink_metadata(src_sidecar) else {
        return;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return;
    }
    let Some(dst_sidecar) = sidecar_path_for_video(dst_video_path) else {
        return;
    };
    if let Err(err) = crate::config::rename_with_retry(src_sidecar, &dst_sidecar) {
        tracing::warn!(
            "failed to move recording sidecar {:?} to {:?}: {err}",
            src_sidecar,
            dst_sidecar
        );
    }
}

/// Best-effort move of `src_video_path`'s `.pcam-meta.json` sidecar alongside `dst_video_path` (T31).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn move_recording_sidecar(src_video_path: &Path, dst_video_path: &Path) {
    let Some(src_sidecar) = sidecar_path_for_video(src_video_path) else {
        return;
    };
    move_sidecar_file(&src_sidecar, dst_video_path);
}

#[derive(Debug, Clone)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub struct RecordingMeta {
    pub order: String,
    pub operator: String,
    pub station: String,
    pub final_path: PathBuf,
    pub rel_path: String,
    pub base_dir: PathBuf,
    /// Auto-stop the clip after this many seconds (0 = no limit).
    pub max_duration_secs: u64,
    /// Video quality preset (`compact`, `balanced`, `high`).
    pub video_quality: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletedRecording {
    pub rel_path: String,
    pub base_dir: String,
    pub order: String,
    pub operator: String,
    pub station: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_ms: u64,
    pub bytes: u64,
    /// Clip start time (RFC 3339, UTC).
    pub created_at: String,
    /// Clip stop time (RFC 3339, UTC).
    pub ended_at: String,
    pub sha256: String,
    /// Number of frames the encoder rejected while recording.
    pub write_errors: u32,
}

pub fn compute_file_sha256(path: &std::path::Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;

    let mut file = std::fs::File::open(path)
        .map_err(|e| format!("เปิดไฟล์เพื่อคำนวณ SHA-256 ไม่สำเร็จ: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("อ่านไฟล์เพื่อคำนวณ SHA-256 ไม่สำเร็จ: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    Ok(hex)
}

/// A finalized and renamed MP4 clip whose SHA-256 has not been computed yet.
/// Produced on the capture thread right after `Finalize` + rename so hashing runs
/// off the capture thread (R12).
#[derive(Debug, Clone)]
pub(crate) struct FinalizedRecording {
    pub final_path: PathBuf,
    pub rel_path: String,
    pub base_dir: String,
    pub order: String,
    pub operator: String,
    pub station: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_ms: u64,
    pub bytes: u64,
    pub created_at: String,
    pub ended_at: String,
    pub write_errors: u32,
}

impl FinalizedRecording {
    /// Computes SHA-256 on the finalized MP4 file (intended to run OFF the capture thread)
    /// and promotes this clip into a [`CompletedRecording`].
    pub(crate) fn into_completed_with_hash(self) -> Result<CompletedRecording, String> {
        self.into_completed_with_hash_retry(1, &[])
    }

    pub(crate) fn into_completed_with_hash_retry(
        self,
        attempts: usize,
        backoff: &[Duration],
    ) -> Result<CompletedRecording, String> {
        let keep_note = format!(
            "ไฟล์คลิปอยู่ที่ {} และจะถูกนำเข้าฐานข้อมูลอัตโนมัติเมื่อเปิดโปรแกรมครั้งถัดไป",
            self.final_path.display()
        );
        let sha256 = retry_with_backoff(attempts, backoff, || compute_file_sha256(&self.final_path))
            .map_err(|e| format!("{e} — {keep_note}"))?;
        Ok(CompletedRecording {
            rel_path: self.rel_path,
            base_dir: self.base_dir,
            order: self.order,
            operator: self.operator,
            station: self.station,
            width: self.width,
            height: self.height,
            fps: self.fps,
            duration_ms: self.duration_ms,
            bytes: self.bytes,
            created_at: self.created_at,
            ended_at: self.ended_at,
            sha256,
            write_errors: self.write_errors,
        })
    }
}

pub type CompletionCallback =
    Arc<dyn Fn(&'static str, Result<CompletedRecording, String>) + Send + Sync>;

struct PendingPersistTracker {
    count: AtomicUsize,
    lock: Mutex<()>,
    cv: Condvar,
}

impl PendingPersistTracker {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            count: AtomicUsize::new(0),
            lock: Mutex::new(()),
            cv: Condvar::new(),
        })
    }

    fn begin(self: &Arc<Self>) -> PendingPersistGuard {
        self.count.fetch_add(1, Ordering::SeqCst);
        PendingPersistGuard {
            tracker: Arc::clone(self),
        }
    }

    fn has_pending(&self) -> bool {
        self.count.load(Ordering::SeqCst) > 0
    }

    fn wait_until_drained(&self, timeout: Duration) -> bool {
        if !self.has_pending() {
            return true;
        }
        let deadline = Instant::now() + timeout;
        let Ok(mut guard) = self.lock.lock() else {
            while self.has_pending() {
                let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                    return false;
                };
                thread::sleep(rem.min(Duration::from_millis(10)));
            }
            return true;
        };
        while self.has_pending() {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            let (next_guard, wait_res) = match self.cv.wait_timeout(guard, rem) {
                Ok(pair) => pair,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard = next_guard;
            if wait_res.timed_out() && self.has_pending() {
                return false;
            }
        }
        true
    }
}

/// RAII guard tracking an in-flight post-finalize hash/DB persistence job (T13).
/// While at least one guard is alive, `CameraEngine::is_recording_or_finalizing()`
/// remains `true` so window close and Windows shutdown wait or block cleanly.
pub struct PendingPersistGuard {
    tracker: Arc<PendingPersistTracker>,
}

impl Drop for PendingPersistGuard {
    fn drop(&mut self) {
        let prev = self.tracker.count.fetch_sub(1, Ordering::SeqCst);
        if prev <= 1 {
            let _guard = self.tracker.lock.lock();
            self.tracker.cv.notify_all();
        }
    }
}

fn retry_with_backoff<T, F>(attempts: usize, backoff: &[Duration], mut op: F) -> Result<T, String>
where
    F: FnMut() -> Result<T, String>,
{
    let attempts = attempts.max(1);
    let mut last_err = String::new();
    for attempt in 0..attempts {
        match op() {
            Ok(v) => return Ok(v),
            Err(err) => {
                last_err = err;
                if attempt + 1 < attempts {
                    if let Some(delay) = backoff.get(attempt).copied() {
                        if !delay.is_zero() {
                            thread::sleep(delay);
                        }
                    }
                }
            }
        }
    }
    Err(last_err)
}

fn panic_payload_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

fn completion_event_name(reason: &str) -> &'static str {
    if reason == "stop_timeout" {
        "recording-finalize-late"
    } else {
        "recording-auto-stopped"
    }
}

struct BackgroundCompletionJob {
    reason: &'static str,
    result: Result<FinalizedRecording, String>,
    callback: Option<CompletionCallback>,
    _persist_guard: Option<PendingPersistGuard>,
}

fn run_completion_job_with_backoff(
    job: BackgroundCompletionJob,
    app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>,
    backoff: &[Duration],
) {
    let _persist_guard = job._persist_guard;
    let reason = job.reason;
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let completed = job.result.and_then(|finalized| {
            finalized.into_completed_with_hash_retry(COMPLETION_RETRY_MAX_ATTEMPTS, backoff)
        });
        if let Some(cb) = job.callback {
            cb(reason, completed);
        } else if let Some(handle) = app_handle.lock().ok().and_then(|guard| guard.clone()) {
            let state = handle.state::<crate::commands::AppState>();
            let (video, error) = match completed.and_then(|c| {
                retry_with_backoff(COMPLETION_RETRY_MAX_ATTEMPTS, backoff, || {
                    crate::commands::persist_completed(&state, c.clone())
                })
            }) {
                Ok(video) => (Some(video), None),
                Err(err) => (None, Some(err)),
            };
            let event_name = completion_event_name(reason);
            tracing::warn!(
                "background completion finished: event={event_name} reason={reason} saved={} error={:?}",
                video.is_some(),
                error
            );
            let _ = handle.emit(
                event_name,
                crate::commands::AutoStoppedPayload {
                    reason: reason.to_string(),
                    video,
                    error,
                },
            );
        } else {
            tracing::warn!(
                "background completion ({}) finished without app handle or callback: ok={}",
                reason,
                completed.is_ok()
            );
        }
    }));
    if let Err(payload) = res {
        let msg = panic_payload_message(payload);
        tracing::error!("background completion worker panicked while handling {reason}: {msg}");
        if let Some(handle) = app_handle.lock().ok().and_then(|guard| guard.clone()) {
            let _ = handle.emit(
                completion_event_name(reason),
                crate::commands::AutoStoppedPayload {
                    reason: reason.to_string(),
                    video: None,
                    error: Some(format!("เกิดข้อผิดพลาดระหว่างบันทึกคลิปในเบื้องหลัง: {msg}")),
                },
            );
        }
    }
}

fn spawn_completion_worker_with_backoff(
    rx: Receiver<BackgroundCompletionJob>,
    app_handle: Arc<Mutex<Option<tauri::AppHandle>>>,
    backoff: &'static [Duration],
) {
    thread::Builder::new()
        .name("packing-cam-finalize".to_string())
        .spawn(move || {
            while let Ok(job) = rx.recv() {
                run_completion_job_with_backoff(job, &app_handle, backoff);
            }
        })
        .expect("failed to spawn recording finalization worker thread");
}

fn spawn_completion_worker(
    rx: Receiver<BackgroundCompletionJob>,
    app_handle: Arc<Mutex<Option<tauri::AppHandle>>>,
) {
    spawn_completion_worker_with_backoff(rx, app_handle, &COMPLETION_RETRY_BACKOFF);
}

/// Sends a finalized `StopRecording` result back to the caller. If the caller already
/// timed out and dropped its receiver, routes the result to the background completion
/// worker instead of discarding it (R6/R12, T13).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn deliver_stop_reply_with_persist(
    reply: Sender<Result<FinalizedRecording, String>>,
    res: Result<FinalizedRecording, String>,
    completion_tx: &Sender<BackgroundCompletionJob>,
    fallback_callback: Option<CompletionCallback>,
    pending_persist: Option<&Arc<PendingPersistTracker>>,
) {
    if let Err(mpsc::SendError(orphaned)) = reply.send(res) {
        tracing::warn!(
            "stop_recording caller dropped reply receiver (timed out); routing finalized clip to background completion worker"
        );
        let persist_guard = pending_persist.map(|tracker| tracker.begin());
        let job = BackgroundCompletionJob {
            reason: "stop_timeout",
            result: orphaned,
            callback: fallback_callback,
            _persist_guard: persist_guard,
        };
        if let Err(err) = completion_tx.send(job) {
            tracing::error!("failed to enqueue timed-out stop_recording completion: {err}");
        }
    }
}


/// Sends `StartRecording` `Ok(())` to the caller; if the caller already timed out and
/// dropped its receiver, invokes `on_dropped` so the backend recording is aborted/finalized
/// immediately rather than left orphaned (T12).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn deliver_start_reply<F>(reply: Sender<Result<(), String>>, on_dropped: F) -> bool
where
    F: FnOnce(),
{
    if reply.send(Ok(())).is_err() {
        tracing::warn!(
            "start_recording caller dropped reply receiver (timed out); aborting orphaned recording"
        );
        on_dropped();
        return false;
    }
    true
}

/// Pushes a raw CCTV frame into the bounded channel without cloning when all channel
/// slots are already occupied, and recycles returned buffers when available (R14).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn push_cctv_frame(
    frame: &mut Vec<u8>,
    frame_bytes: usize,
    frame_tx: &mpsc::SyncSender<Vec<u8>>,
    recycle_rx: &Receiver<Vec<u8>>,
    in_flight: &AtomicUsize,
) -> bool {
    if in_flight.load(Ordering::Acquire) >= 2 {
        return true;
    }
    let next_buf = match recycle_rx.try_recv() {
        Ok(mut recycled) => {
            if recycled.len() != frame_bytes {
                recycled.resize(frame_bytes, 0);
            }
            recycled
        }
        Err(_) => vec![0u8; frame_bytes],
    };
    let to_send = std::mem::replace(frame, next_buf);
    match frame_tx.try_send(to_send) {
        Ok(()) => {
            in_flight.fetch_add(1, Ordering::Release);
            true
        }
        Err(mpsc::TrySendError::Full(returned)) => {
            *frame = returned;
            true
        }
        Err(mpsc::TrySendError::Disconnected(_)) => false,
    }
}

fn engine_cmd_deadline(caller_timeout: Duration) -> Instant {
    Instant::now() + caller_timeout.saturating_sub(ENGINE_DEADLINE_SAFETY_MARGIN)
}

/// Returns `true` when `now` has reached or passed `deadline` (R12).
fn is_command_expired(deadline: Instant, now: Instant) -> bool {
    now >= deadline
}

#[cfg(target_os = "windows")]
struct FinalizingGuard<'a>(&'a AtomicBool);

#[cfg(target_os = "windows")]
impl<'a> FinalizingGuard<'a> {
    fn enter(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::Release);
        Self(flag)
    }
}

#[cfg(target_os = "windows")]
impl Drop for FinalizingGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
struct CaptureLoopShared {
    preview_tx: Arc<watch::Sender<Vec<u8>>>,
    recording_flag: Arc<AtomicBool>,
    finalizing_flag: Arc<AtomicBool>,
    shutting_down: Arc<AtomicBool>,
    active_recording: Arc<Mutex<Option<ActiveRecordingInfo>>>,
    camera_gen: Arc<AtomicU64>,
    main_hwnd: Arc<AtomicIsize>,
    app_handle: Arc<Mutex<Option<tauri::AppHandle>>>,
    completion_tx: Sender<BackgroundCompletionJob>,
    completion_callback: Arc<Mutex<Option<CompletionCallback>>>,
    pending_persist: Arc<PendingPersistTracker>,
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
enum EngineCommand {
    ListCameras {
        deadline: Instant,
        reply: Sender<Result<Vec<CameraDevice>, String>>,
    },
    StartCamera {
        config: CameraConfig,
        gen: u64,
        deadline: Instant,
        reply: Sender<Result<ActualCameraFormat, String>>,
    },
    StopCamera {
        expected_gen: Option<u64>,
        deadline: Instant,
        reply: Sender<Result<(), String>>,
    },
    StartRecording {
        meta: RecordingMeta,
        deadline: Instant,
        reply: Sender<Result<(), String>>,
    },
    StopRecording {
        reply: Sender<Result<FinalizedRecording, String>>,
    },
    GetCameraFocus {
        deadline: Instant,
        reply: Sender<Result<CameraFocusState, String>>,
    },
    SetCameraFocus {
        mode: String,
        value: Option<i32>,
        deadline: Instant,
        reply: Sender<Result<CameraFocusState, String>>,
    },
    /// Finalizes any active clip (without hashing), releases the camera, and stops the capture thread.
    Shutdown {
        reply: Sender<Option<Result<FinalizedRecording, String>>>,
    },
}

fn capture_respawn_backoff(attempt: u32) -> Duration {
    Duration::from_millis(500 * (1u64 << attempt.min(4))).min(Duration::from_secs(5))
}

fn spawn_capture_thread(
    cmd_rx: Receiver<EngineCommand>,
    shared: CaptureLoopShared,
    respawn_count: u32,
) {
    let spawn_res = thread::Builder::new()
        .name("packing-cam-capture".to_string())
        .spawn(move || {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                platform::run_capture_loop(&cmd_rx, &shared);
            }));
            if let Err(payload) = res {
                let msg = panic_payload_message(payload);
                let can_respawn = !shared.shutting_down.load(Ordering::Acquire)
                    && respawn_count < MAX_CAPTURE_RESPAWNS;
                tracing::error!(
                    "capture thread panicked (attempt {}/{}, can_respawn={}): {msg}",
                    respawn_count + 1,
                    MAX_CAPTURE_RESPAWNS,
                    can_respawn
                );
                shared.recording_flag.store(false, Ordering::Release);
                shared.finalizing_flag.store(false, Ordering::Release);
                if let Ok(mut guard) = shared.active_recording.lock() {
                    *guard = None;
                }
                let _ = shared.preview_tx.send(Vec::new());
                #[cfg(target_os = "windows")]
                platform::clear_shutdown_block_after_panic(&shared.app_handle, &shared.main_hwnd);
                if let Ok(guard) = shared.app_handle.lock() {
                    if let Some(ref handle) = *guard {
                        let notice = if can_respawn {
                            "ระบบประมวลผลกล้องหยุดทำงานกะทันหัน กำลังเริ่มต้นระบบกล้องใหม่อัตโนมัติ กรุณากด เชื่อมต่อกล้องใหม่"
                        } else {
                            "ระบบประมวลผลกล้องหยุดทำงานซ้ำหลายครั้ง กรุณาปิดและเปิดโปรแกรมใหม่"
                        };
                        let _ = handle.emit("camera-disconnected", notice.to_string());
                    }
                }
                if can_respawn {
                    thread::sleep(capture_respawn_backoff(respawn_count));
                    if !shared.shutting_down.load(Ordering::Acquire) {
                        spawn_capture_thread(cmd_rx, shared, respawn_count + 1);
                    }
                }
            }
        });
    if let Err(err) = spawn_res {
        if respawn_count == 0 {
            panic!("failed to spawn camera capture thread: {err}");
        } else {
            tracing::error!("failed to respawn camera capture thread: {err}");
        }
    }
}

pub struct CameraEngine {
    tx: Mutex<Sender<EngineCommand>>,
    preview_rx: watch::Receiver<Vec<u8>>,
    recording_flag: Arc<AtomicBool>,
    finalizing_flag: Arc<AtomicBool>,
    shutting_down: Arc<AtomicBool>,
    active_recording: Arc<Mutex<Option<ActiveRecordingInfo>>>,
    camera_gen: Arc<AtomicU64>,
    main_hwnd: Arc<AtomicIsize>,
    app_handle: Arc<Mutex<Option<tauri::AppHandle>>>,
    completion_callback: Arc<Mutex<Option<CompletionCallback>>>,
    pending_persist: Arc<PendingPersistTracker>,
}

impl Default for CameraEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl CameraEngine {
    pub fn new() -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>();
        let (preview_tx, preview_rx) = watch::channel::<Vec<u8>>(Vec::new());
        let preview_tx = Arc::new(preview_tx);
        let loop_preview_tx = Arc::clone(&preview_tx);
        let recording_flag = Arc::new(AtomicBool::new(false));
        let loop_flag = Arc::clone(&recording_flag);
        let finalizing_flag = Arc::new(AtomicBool::new(false));
        let loop_finalizing = Arc::clone(&finalizing_flag);
        let shutting_down = Arc::new(AtomicBool::new(false));
        let loop_shutting_down = Arc::clone(&shutting_down);
        let active_recording = Arc::new(Mutex::new(None));
        let loop_active = Arc::clone(&active_recording);
        let camera_gen = Arc::new(AtomicU64::new(0));
        let loop_gen = Arc::clone(&camera_gen);
        let main_hwnd = Arc::new(AtomicIsize::new(0));
        let loop_hwnd = Arc::clone(&main_hwnd);
        let app_handle = Arc::new(Mutex::new(None));
        let loop_app = Arc::clone(&app_handle);
        let worker_app = Arc::clone(&app_handle);
        let completion_callback: Arc<Mutex<Option<CompletionCallback>>> =
            Arc::new(Mutex::new(None));
        let loop_completion_cb = Arc::clone(&completion_callback);
        let pending_persist = PendingPersistTracker::new();
        let loop_pending_persist = Arc::clone(&pending_persist);

        let (completion_tx, completion_rx) = mpsc::channel::<BackgroundCompletionJob>();
        spawn_completion_worker(completion_rx, worker_app);

        let shared = CaptureLoopShared {
            preview_tx: loop_preview_tx,
            recording_flag: loop_flag,
            finalizing_flag: loop_finalizing,
            shutting_down: loop_shutting_down,
            active_recording: loop_active,
            camera_gen: loop_gen,
            main_hwnd: loop_hwnd,
            app_handle: loop_app,
            completion_tx,
            completion_callback: loop_completion_cb,
            pending_persist: loop_pending_persist,
        };
        spawn_capture_thread(cmd_rx, shared, 0);

        Self {
            tx: Mutex::new(cmd_tx),
            preview_rx,
            recording_flag,
            finalizing_flag,
            shutting_down,
            active_recording,
            camera_gen,
            main_hwnd,
            app_handle,
            completion_callback,
            pending_persist,
        }
    }

    pub fn attach_app_handle(&self, handle: tauri::AppHandle) {
        if let Ok(mut guard) = self.app_handle.lock() {
            *guard = Some(handle);
        }
    }

    /// Registers an optional override callback invoked by the background completion worker
    /// for auto-stopped or timed-out `stop_recording` clips (instead of direct DB persist/event emit).
    pub fn set_completion_callback(&self, callback: Option<CompletionCallback>) {
        if let Ok(mut guard) = self.completion_callback.lock() {
            *guard = callback;
        }
    }

    pub fn attach_main_hwnd(&self, hwnd: isize) {
        self.main_hwnd.store(hwnd, Ordering::Release);
    }

    /// Marks the engine as shutting down (or clears the flag if an update/uninstall is cancelled).
    /// When `true`, new `start_recording` calls are rejected (R33).
    pub fn set_shutting_down(&self, value: bool) {
        self.shutting_down.store(value, Ordering::Release);
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::Acquire)
    }

    /// Begins tracking an in-flight post-finalize hash/DB persistence job (T13).
    /// Keep the returned [`PendingPersistGuard`] alive until `persist_completed` finishes.
    pub fn begin_pending_persist(&self) -> PendingPersistGuard {
        self.pending_persist.begin()
    }

    /// Waits up to `timeout` for all in-flight [`PendingPersistGuard`] jobs to finish
    /// (used by `RunEvent::Exit` drain, T13). Returns `true` when all jobs drained.
    pub fn wait_for_pending_persists(&self, timeout: Duration) -> bool {
        self.pending_persist.wait_until_drained(timeout)
    }

    /// Returns `true` while a clip is actively recording, its MP4 file is still being
    /// finalized, or its hash/DB persistence is still in flight (R13, T13).
    /// Used by the Windows `WM_QUERYENDSESSION` subclass and close guard.
    pub fn is_recording_or_finalizing(&self) -> bool {
        self.recording_flag.load(Ordering::Acquire)
            || self.finalizing_flag.load(Ordering::Acquire)
            || self.pending_persist.has_pending()
    }

    pub fn active_recording(&self) -> Option<ActiveRecordingInfo> {
        self.active_recording
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Stops the capture thread and waits only for `Finalize` + atomic rename (WITHOUT computing
    /// SHA-256). Used by `WM_ENDSESSION` during forced Windows shutdown so the valid MP4 and its
    /// `.pcam-meta.json` sidecar are flushed to disk as fast as possible before process exit (R13).
    pub fn shutdown_finalize_only(&self, timeout: std::time::Duration) -> bool {
        self.set_shutting_down(true);
        let (tx, rx) = mpsc::channel();
        if self.send(EngineCommand::Shutdown { reply: tx }).is_ok() {
            rx.recv_timeout(timeout).is_ok()
        } else {
            false
        }
    }

    /// Stops the capture thread. If a clip was being recorded it is finalized + renamed
    /// immediately on the capture thread (before hashing), and SHA-256 is then computed on the
    /// caller's thread so Windows shutdown has maximum chance to preserve a valid MP4 + sidecar
    /// even if the process exits during hashing (R12/R13). Returns `None` when nothing was
    /// recording, the thread already exited, or the timeout elapsed.
    pub fn shutdown_and_wait(
        &self,
        timeout: std::time::Duration,
    ) -> Option<Result<CompletedRecording, String>> {
        self.set_shutting_down(true);
        let (tx, rx) = mpsc::channel();
        if self.send(EngineCommand::Shutdown { reply: tx }).is_ok() {
            let finalized = rx.recv_timeout(timeout).ok().flatten()?;
            Some(finalized.and_then(FinalizedRecording::into_completed_with_hash))
        } else {
            None
        }
    }

    pub fn preview_receiver(&self) -> watch::Receiver<Vec<u8>> {
        self.preview_rx.clone()
    }

    pub fn is_recording(&self) -> bool {
        self.recording_flag.load(Ordering::Acquire)
    }

    pub fn list_cameras(&self) -> Result<Vec<CameraDevice>, String> {
        let deadline = engine_cmd_deadline(CAMERA_CMD_TIMEOUT);
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::ListCameras {
            deadline,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(CAMERA_CMD_TIMEOUT)
            .map_err(|_| "ไม่สามารถรับรายชื่อกล้องได้ (หมดเวลา)".to_string())?
    }

    pub fn start_camera(&self, config: CameraConfig) -> Result<ActualCameraFormat, String> {
        if self.is_shutting_down() {
            return Err("โปรแกรมกำลังปิดหรืออัปเดต ไม่สามารถเปิดกล้องใหม่ได้".to_string());
        }
        let deadline = engine_cmd_deadline(CAMERA_CMD_TIMEOUT);
        let gen = self.camera_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StartCamera {
            config,
            gen,
            deadline,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(CAMERA_CMD_TIMEOUT)
            .map_err(|_| "ไม่สามารถรับการตอบกลับจากกล้องได้ (หมดเวลา)".to_string())?
    }

    pub fn stop_camera(&self, expected_gen: Option<u64>) -> Result<(), String> {
        let deadline = engine_cmd_deadline(CAMERA_CMD_TIMEOUT);
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StopCamera {
            expected_gen,
            deadline,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(CAMERA_CMD_TIMEOUT)
            .map_err(|_| "ไม่สามารถรับการตอบกลับจากกล้องได้ (หมดเวลา)".to_string())?
    }

    pub fn start_recording(&self, meta: RecordingMeta) -> Result<(), String> {
        if self.is_shutting_down() {
            return Err("โปรแกรมกำลังปิดหรืออัปเดต ไม่สามารถเริ่มอัดวิดีโอใหม่ได้".to_string());
        }
        let deadline = engine_cmd_deadline(CAMERA_CMD_TIMEOUT);
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StartRecording {
            meta,
            deadline,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(CAMERA_CMD_TIMEOUT)
            .map_err(|_| "ไม่สามารถรับการตอบกลับจากการอัดวิดีโอได้ (หมดเวลา)".to_string())?
    }

    pub fn stop_recording(&self) -> Result<CompletedRecording, String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StopRecording { reply: reply_tx })?;
        let finalized = match reply_rx.recv_timeout(STOP_RECORDING_TIMEOUT) {
            Ok(res) => res?,
            Err(mpsc::RecvTimeoutError::Timeout) => match reply_rx.try_recv() {
                Ok(res) => res?,
                Err(mpsc::TryRecvError::Empty) => {
                    return Err(
                        "กล้องหรือตัวเข้ารหัสตอบสนองช้าระหว่างจบคลิป (เกิน 60 วินาที) — ระบบยังดำเนินการบันทึกไฟล์ต่อในเบื้องหลัง และจะแจ้งเตือนเมื่อบันทึกเสร็จ"
                            .to_string(),
                    );
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("ไม่สามารถจบคลิปได้".to_string());
                }
            },
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("ไม่สามารถจบคลิปได้".to_string());
            }
        };
        // Compute SHA-256 on the caller's blocking thread (never on the capture thread, R12).
        finalized.into_completed_with_hash_retry(
            COMPLETION_RETRY_MAX_ATTEMPTS,
            &COMPLETION_RETRY_BACKOFF,
        )
    }

    pub fn get_camera_focus(&self) -> Result<CameraFocusState, String> {
        let deadline = engine_cmd_deadline(CAMERA_CMD_TIMEOUT);
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::GetCameraFocus {
            deadline,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(CAMERA_CMD_TIMEOUT)
            .map_err(|_| "ไม่สามารถอ่านสถานะโฟกัสกล้องได้ (หมดเวลา)".to_string())?
    }

    pub fn set_camera_focus(
        &self,
        mode: String,
        value: Option<i32>,
    ) -> Result<CameraFocusState, String> {
        if self.is_shutting_down() {
            return Err("โปรแกรมกำลังปิดหรืออัปเดต ไม่สามารถปรับโฟกัสกล้องได้".to_string());
        }
        let deadline = engine_cmd_deadline(CAMERA_CMD_TIMEOUT);
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::SetCameraFocus {
            mode,
            value,
            deadline,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(CAMERA_CMD_TIMEOUT)
            .map_err(|_| "ไม่สามารถปรับโฟกัสกล้องได้ (หมดเวลา)".to_string())?
    }

    fn send(&self, cmd: EngineCommand) -> Result<(), String> {
        let tx = self
            .tx
            .lock()
            .map_err(|_| "camera engine lock poisoned".to_string())?;
        tx.send(cmd)
            .map_err(|_| "capture thread หยุดทำงานแล้ว".to_string())
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use crate::config::{disk_free_bytes, redact_url_credentials, rename_with_retry_for};
    use crate::db::RECOVERED_DIR_NAME;
    use crate::overlay::{frame_time_text, FrameOverlay};
    use crate::retention::unique_recovered_path;
    use chrono::{DateTime, Local, Utc};
    use std::ffi::c_void;
    use std::fs;
    use std::io::Read;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::{Duration, Instant};
    use windows::core::{Interface, GUID, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RPC_E_CHANGED_MODE};
    use windows::Win32::Media::DirectShow::{
        IAMCameraControl, CameraControl_Flags_Auto, CameraControl_Flags_Manual,
        CameraControl_Focus,
    };
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows::Win32::Media::MediaFoundation::{
        eAVEncCommonRateControlMode_PeakConstrainedVBR, eAVEncH264VProfile_High, IMFActivate,
        IMFAttributes, IMFMediaBuffer, IMFMediaSource, IMFMediaType, IMFSample, IMFSinkWriter,
        IMFSourceReader, MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer,
        MFCreateSample, MFCreateSinkWriterFromURL, MFCreateSourceReaderFromMediaSource,
        MFEnumDeviceSources, MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_H264,
        MFVideoFormat_RGB32, MFVideoInterlace_Progressive, CODECAPI_AVEncCommonMaxBitRate,
        CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncMPVGOPSize,
        MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_E_NO_MORE_TYPES,
        MF_MT_ALL_SAMPLES_INDEPENDENT, MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE,
        MF_MT_FIXED_SIZE_SAMPLES, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
        MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_SAMPLE_SIZE, MF_MT_SUBTYPE,
        MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_CURRENT_TYPE_INDEX,
        MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
        MFSTARTUP_FULL, MF_VERSION,
    };
    use windows::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    // MF_SOURCE_READER_FLAG values from mfreadwrite.h.
    const READERF_ERROR: u32 = 0x0000_0001;
    const READERF_ENDOFSTREAM: u32 = 0x0000_0002;
    const READERF_CURRENTMEDIATYPECHANGED: u32 = 0x0000_0020;

    /// How long `ReadSample` may keep failing before the USB camera is treated as lost.
    const USB_READ_FAILURE_GRACE: Duration = Duration::from_secs(2);
    const DISK_CHECK_INTERVAL: Duration = Duration::from_secs(10);
    /// Auto-stop the clip before the disk is completely full so `Finalize` can succeed.
    const MIN_RECORDING_FREE_BYTES: u64 = 200 * 1024 * 1024;
    const PREVIEW_MAX_WIDTH: u32 = 960;
    const FINAL_RENAME_ATTEMPTS: u32 = 40;
    const FINAL_RENAME_DELAY: Duration = Duration::from_millis(50);

    struct ComGuard {
        should_uninit_com: bool,
    }

    impl ComGuard {
        fn init() -> Result<Self, String> {
            unsafe {
                let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                let should_uninit_com = if hr.is_ok() {
                    true
                } else if hr == RPC_E_CHANGED_MODE {
                    false
                } else {
                    return Err(format!("CoInitializeEx failed: {hr:?}"));
                };

                if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                    if should_uninit_com {
                        CoUninitialize();
                    }
                    return Err(format!("MFStartup failed: {e}"));
                }
                Ok(Self { should_uninit_com })
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = MFShutdown();
                if self.should_uninit_com {
                    CoUninitialize();
                }
            }
        }
    }

    struct BufferUnlockGuard(IMFMediaBuffer);
    impl Drop for BufferUnlockGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = self.0.Unlock();
            }
        }
    }

    struct ComDeviceArray {
        ptr: *mut Option<IMFActivate>,
        count: u32,
    }

    impl ComDeviceArray {
        fn slice(&self) -> &[Option<IMFActivate>] {
            if self.ptr.is_null() || self.count == 0 {
                &[]
            } else {
                unsafe { std::slice::from_raw_parts(self.ptr, self.count as usize) }
            }
        }
    }

    impl Drop for ComDeviceArray {
        fn drop(&mut self) {
            if !self.ptr.is_null() {
                unsafe {
                    for i in 0..(self.count as usize) {
                        std::ptr::drop_in_place(self.ptr.add(i));
                    }
                    CoTaskMemFree(Some(self.ptr as *const c_void));
                }
            }
        }
    }

    struct TempFileGuard {
        path: Option<PathBuf>,
    }

    impl TempFileGuard {
        fn new(path: PathBuf) -> Self {
            Self { path: Some(path) }
        }

        fn disarm(&mut self) {
            self.path = None;
        }
    }

    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            if let Some(ref p) = self.path {
                let _ = fs::remove_file(p);
            }
        }
    }

    struct JobObjectGuard(HANDLE);

    impl JobObjectGuard {
        fn new_kill_on_close(child: &Child) -> Option<Self> {
            unsafe {
                let job = CreateJobObjectW(None, None).ok()?;
                let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
                .is_err()
                {
                    let _ = CloseHandle(job);
                    return None;
                }
                let proc_handle = HANDLE(child.as_raw_handle());
                if AssignProcessToJobObject(job, proc_handle).is_err() {
                    let _ = CloseHandle(job);
                    return None;
                }
                Some(Self(job))
            }
        }
    }

    impl Drop for JobObjectGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    struct CctvReader {
        frame_rx: Receiver<Vec<u8>>,
        recycle_tx: mpsc::SyncSender<Vec<u8>>,
        in_flight: Arc<AtomicUsize>,
        stop_flag: Arc<AtomicBool>,
        child: Mutex<Option<Child>>,
        _job: Option<JobObjectGuard>,
        reader_thread: Option<thread::JoinHandle<()>>,
        stderr_thread: Option<thread::JoinHandle<()>>,
        stderr_buf: Arc<Mutex<String>>,
    }

    impl Drop for CctvReader {
        fn drop(&mut self) {
            self.stop_flag.store(true, Ordering::Release);
            if let Ok(mut guard) = self.child.lock() {
                if let Some(mut child) = guard.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            if let Some(handle) = self.reader_thread.take() {
                let _ = handle.join();
            }
            if let Some(handle) = self.stderr_thread.take() {
                let _ = handle.join();
            }
        }
    }

    enum ActiveSource {
        Usb {
            reader: IMFSourceReader,
            source: IMFMediaSource,
        },
        Cctv(CctvReader),
    }

    struct ActiveCamera {
        source: ActiveSource,
        format: ActualCameraFormat,
        fps_num: u32,
        fps_den: u32,
        /// Single source of truth for the active frame stride (R32).
        input_stride: i32,
    }

    struct ActiveRecording {
        writer: Option<IMFSinkWriter>,
        stream_index: u32,
        meta: RecordingMeta,
        tmp_path: PathBuf,
        started_at: Instant,
        started_wall: DateTime<Utc>,
        first_sample_ts: Option<i64>,
        last_rel_ts: Option<i64>,
        format: ActualCameraFormat,
        write_errors: u32,
        last_disk_check: Instant,
        max_duration: Option<Duration>,
        /// Order / time / station text burned into every frame.
        overlay: FrameOverlay,
        overlay_failures: u32,
        disarmed: bool,
    }

    impl Drop for ActiveRecording {
        fn drop(&mut self) {
            if self.disarmed {
                return;
            }
            self.disarmed = true;
            tracing::warn!(
                "ActiveRecording dropped without normal finish (panic unwind); attempting best-effort Finalize and recovery for {:?}",
                self.tmp_path
            );
            if let Some(writer) = self.writer.take() {
                let finalize_res = unsafe { writer.Finalize() };
                drop(writer);
                if let Err(err) = finalize_res {
                    tracing::warn!("best-effort Finalize during ActiveRecording Drop failed: {err}");
                }
            }
            let _ = preserve_failed_recording(
                &self.tmp_path,
                &self.meta.final_path,
                &self.meta.base_dir,
            );
        }
    }

    #[derive(PartialEq, Eq)]
    enum LoopControl {
        Continue,
        Exit,
    }

    fn app_handle_clone(
        app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>,
    ) -> Option<tauri::AppHandle> {
        app_handle.lock().ok().and_then(|guard| guard.clone())
    }

    fn emit_event<T: Serialize + Clone>(
        app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>,
        event: &str,
        payload: T,
    ) {
        if let Some(handle) = app_handle_clone(app_handle) {
            let _ = handle.emit(event, payload);
        }
    }

    pub(super) fn clear_shutdown_block_after_panic(
        app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>,
        main_hwnd: &Arc<AtomicIsize>,
    ) {
        set_shutdown_block(app_handle, main_hwnd, None);
    }

    fn set_shutdown_block(
        app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>,
        main_hwnd: &Arc<AtomicIsize>,
        reason: Option<&str>,
    ) {
        let hwnd_val = main_hwnd.load(Ordering::Acquire);
        if hwnd_val == 0 {
            return;
        }
        let Some(handle) = app_handle_clone(app_handle) else {
            return;
        };
        let reason_owned = reason.map(|s| s.to_string());
        let _ = handle.run_on_main_thread(move || {
            let hwnd = HWND(hwnd_val as *mut c_void);
            unsafe {
                if let Some(text) = reason_owned {
                    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
                    let _ = ShutdownBlockReasonCreate(hwnd, PCWSTR(wide.as_ptr()));
                } else {
                    let _ = ShutdownBlockReasonDestroy(hwnd);
                }
            }
        });
    }

    fn read_attr_string(attrs: &IMFAttributes, key: &GUID) -> Option<String> {
        let mut buf = [0u16; 512];
        let mut len = 0u32;
        unsafe {
            attrs
                .GetString(key, &mut buf, Some(&mut len))
                .ok()
                .map(|_| String::from_utf16_lossy(&buf[..len as usize]))
        }
    }

    fn enum_video_devices() -> Result<ComDeviceArray, String> {
        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1).map_err(|e| e.to_string())?;
            let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned None".to_string())?;
            attrs
                .SetGUID(
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
                )
                .map_err(|e| e.to_string())?;

            let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count = 0u32;
            MFEnumDeviceSources(&attrs, &mut ptr, &mut count)
                .map_err(|e| format!("ค้นหากล้องไม่สำเร็จ: {e}"))?;

            Ok(ComDeviceArray { ptr, count })
        }
    }

    fn list_cameras_on_thread() -> Result<Vec<CameraDevice>, String> {
        let arr = enum_video_devices()?;
        let mut devices = Vec::new();
        for (idx, item) in arr.slice().iter().enumerate() {
            if let Some(activate) = item {
                let label = read_attr_string(activate, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)
                    .unwrap_or_else(|| format!("กล้อง {}", idx + 1));
                let id = read_attr_string(
                    activate,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                )
                .unwrap_or_else(|| idx.to_string());
                devices.push(CameraDevice { id, label });
            }
        }
        Ok(devices)
    }

    fn safe_exe_in_dir(base_dir: &Path, candidate: &Path) -> Option<PathBuf> {
        let meta = fs::symlink_metadata(candidate).ok()?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return None;
        }
        let canon_base = fs::canonicalize(base_dir).ok()?;
        let canon_cand = fs::canonicalize(candidate).ok()?;
        if canon_cand.starts_with(&canon_base) {
            Some(canon_cand)
        } else {
            None
        }
    }

    fn find_ffmpeg_binary() -> Option<PathBuf> {
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(exe_dir) = exe_path.parent() {
                let bundled_dir = exe_dir.join("ffmpeg");
                let bundled = bundled_dir.join("ffmpeg.exe");
                if let Some(valid) = safe_exe_in_dir(exe_dir, &bundled) {
                    return Some(valid);
                }
                #[cfg(debug_assertions)]
                {
                    let beside = exe_dir.join("ffmpeg.exe");
                    if let Some(valid) = safe_exe_in_dir(exe_dir, &beside) {
                        return Some(valid);
                    }
                }
            }
        }

        #[cfg(debug_assertions)]
        {
            if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
                let base = PathBuf::from(local_app);
                let app_dir = base.join("PackingCam").join("ffmpeg");
                if let Some(valid) = safe_exe_in_dir(&app_dir, &app_dir.join("ffmpeg.exe")) {
                    return Some(valid);
                }
                let winget_dir = base.join("Microsoft").join("WinGet").join("Links");
                if let Some(valid) = safe_exe_in_dir(&winget_dir, &winget_dir.join("ffmpeg.exe")) {
                    return Some(valid);
                }
            }
            if let Some(path_var) = std::env::var_os("PATH") {
                for dir in std::env::split_paths(&path_var) {
                    if let Some(valid) = safe_exe_in_dir(&dir, &dir.join("ffmpeg.exe")) {
                        return Some(valid);
                    }
                }
            }
        }

        None
    }

    fn open_cctv_camera(config: &CameraConfig) -> Result<ActiveCamera, String> {
        let parsed = crate::config::validate_cctv_url(&config.cctv_url)?;
        let ffmpeg_bin = find_ffmpeg_binary().ok_or_else(|| {
            "ไม่พบ ffmpeg.exe สำหรับเชื่อมต่อกล้อง CCTV กรุณาใช้ตัวติดตั้งเวอร์ชันล่าสุดหรือติดตั้ง ffmpeg"
                .to_string()
        })?;

        let width = if (160..=3840).contains(&config.width) {
            config.width
        } else {
            1280
        };
        let height = if (120..=2160).contains(&config.height) {
            config.height
        } else {
            720
        };
        let fps = if (1..=60).contains(&config.fps) {
            config.fps
        } else {
            15
        };

        let frame_bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| "ขนาดวิดีโอ CCTV เกินขอบเขต".to_string())?;

        let mut cmd = Command::new(&ffmpeg_bin);
        cmd.creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-threads", "2"]);

        if matches!(parsed.scheme(), "rtsp" | "rtsps") {
            cmd.args([
                "-protocol_whitelist",
                "tcp,udp,rtp,rtsp,rtsps,tls,pipe",
                "-rtsp_transport",
                "tcp",
                "-timeout",
                "8000000",
            ]);
        } else {
            cmd.args([
                "-protocol_whitelist",
                "tcp,http,https,tls,pipe",
                "-follow_redirects",
                "0",
                "-rw_timeout",
                "8000000",
            ]);
        }

        let vf = format!(
            "scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,fps={fps}"
        );
        cmd.args([
            "-fflags",
            "nobuffer",
            "-flags",
            "low_delay",
            "-i",
            parsed.as_str(),
            "-an",
            "-vf",
            &vf,
            "-pix_fmt",
            "bgra",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("เปิดตัวถอดรหัสกล้อง CCTV (ffmpeg) ไม่สำเร็จ: {e}"))?;

        let job = JobObjectGuard::new_kill_on_close(&child);

        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| "ไม่สามารถอ่านสตรีมวิดีโอจาก ffmpeg".to_string())?;
        let stderr = child.stderr.take();

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stderr_buf = Arc::new(Mutex::new(String::new()));
        let (frame_tx, frame_rx) = mpsc::sync_channel::<Vec<u8>>(2);
        let (recycle_tx, recycle_rx) = mpsc::sync_channel::<Vec<u8>>(2);
        let in_flight = Arc::new(AtomicUsize::new(0));

        let stderr_stop = Arc::clone(&stop_flag);
        let stderr_store = Arc::clone(&stderr_buf);
        let stderr_thread = stderr.map(|mut err_pipe| {
            thread::spawn(move || {
                let mut buf = [0u8; 1024];
                while !stderr_stop.load(Ordering::Acquire) {
                    match err_pipe.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let text = String::from_utf8_lossy(&buf[..n]);
                            if let Ok(mut guard) = stderr_store.lock() {
                                if guard.len() < 4096 {
                                    guard.push_str(&text);
                                }
                            }
                        }
                    }
                }
            })
        });

        let reader_stop = Arc::clone(&stop_flag);
        let reader_in_flight = Arc::clone(&in_flight);
        let reader_thread = thread::spawn(move || {
            let mut frame = vec![0u8; frame_bytes];
            while !reader_stop.load(Ordering::Acquire) {
                if stdout.read_exact(&mut frame).is_err() {
                    break;
                }
                if !push_cctv_frame(&mut frame, frame_bytes, &frame_tx, &recycle_rx, &reader_in_flight)
                {
                    break;
                }
            }
        });

        let cctv = CctvReader {
            frame_rx,
            recycle_tx,
            in_flight,
            stop_flag,
            child: Mutex::new(Some(child)),
            _job: job,
            reader_thread: Some(reader_thread),
            stderr_thread,
            stderr_buf,
        };

        // Wait up to 10 seconds for the first decoded frame so UI sees real connection failures.
        let first_frame = cctv.frame_rx.recv_timeout(Duration::from_secs(10));
        match first_frame {
            Ok(frame) => {
                cctv.in_flight.fetch_sub(1, Ordering::Release);
                let _ = cctv.recycle_tx.try_send(frame);
                Ok(ActiveCamera {
                source: ActiveSource::Cctv(cctv),
                format: ActualCameraFormat {
                    width,
                    height,
                    fps,
                    device_label: "CCTV".to_string(),
                    device_fallback: false,
                    format_fallback: false,
                    camera_gen: 0,
                    focus: CameraFocusState::unsupported(),
                },
                fps_num: fps,
                fps_den: 1,
                input_stride: width.saturating_mul(4) as i32,
                })
            }
            Err(_) => {
                let err_detail = cctv
                    .stderr_buf
                    .lock()
                    .map(|s| redact_url_credentials(s.trim()))
                    .unwrap_or_default();
                drop(cctv);
                let safe_url = redact_url_credentials(parsed.as_str());
                if err_detail.is_empty() {
                    Err(format!(
                        "เชื่อมต่อกล้อง CCTV ({safe_url}) ไม่สำเร็จหรือหมดเวลา (10 วินาที)"
                    ))
                } else {
                    Err(format!(
                        "เชื่อมต่อกล้อง CCTV ({safe_url}) ไม่สำเร็จ: {err_detail}"
                    ))
                }
            }
        }
    }

    unsafe fn enumerate_usb_native_modes(
        reader: &IMFSourceReader,
    ) -> Vec<(UsbModeCandidate, IMFMediaType)> {
        const MAX_USB_NATIVE_MODES: u32 = 4096;
        let mut modes = Vec::new();
        for idx in 0..MAX_USB_NATIVE_MODES {
            let mt = match reader
                .GetNativeMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, idx)
            {
                Ok(mt) => mt,
                Err(err) => {
                    if err.code() != MF_E_NO_MORE_TYPES {
                        tracing::debug!("GetNativeMediaType stopped at index {idx} with {err}");
                    }
                    break;
                }
            };
            let Ok(frame_size) = mt.GetUINT64(&MF_MT_FRAME_SIZE) else {
                continue;
            };
            let w = (frame_size >> 32) as u32;
            let h = (frame_size & 0xFFFF_FFFF) as u32;
            if !(160..=4096).contains(&w) || !(120..=2160).contains(&h) {
                continue;
            }
            let (fps_num, fps_den) = mt
                .GetUINT64(&MF_MT_FRAME_RATE)
                .ok()
                .map(|fr| {
                    let num = ((fr >> 32) as u32).max(1);
                    let den = ((fr & 0xFFFF_FFFF) as u32).max(1);
                    (num, den)
                })
                .unwrap_or((30, 1));
            let candidate = UsbModeCandidate {
                width: w,
                height: h,
                fps_num,
                fps_den,
            };
            modes.push((candidate, mt));
        }
        modes
    }

    /// Clones all attributes from the selected native `IMFMediaType` and switches only
    /// `MF_MT_SUBTYPE` to `MFVideoFormat_RGB32` (removing compressed/format-specific buffer
    /// sizing attributes) so exact rational frame rates like 30000/1001 are preserved (R11).
    unsafe fn try_set_usb_rgb32_from_native(
        reader: &IMFSourceReader,
        native: &IMFMediaType,
    ) -> Result<(), windows::core::Error> {
        let requested_type = MFCreateMediaType()?;
        native.CopyAllItems(&requested_type)?;
        requested_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        let _ = requested_type.DeleteItem(&MF_MT_DEFAULT_STRIDE);
        let _ = requested_type.DeleteItem(&MF_MT_SAMPLE_SIZE);
        let _ = requested_type.DeleteItem(&MF_MT_FIXED_SIZE_SAMPLES);
        let _ = requested_type.DeleteItem(&MF_MT_ALL_SAMPLES_INDEPENDENT);
        reader.SetCurrentMediaType(
            MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
            None,
            &requested_type,
        )
    }

    unsafe fn try_set_usb_rgb32_rational(
        reader: &IMFSourceReader,
        target: Option<UsbModeCandidate>,
    ) -> Result<(), windows::core::Error> {
        let requested_type = MFCreateMediaType()?;
        requested_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        requested_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        if let Some(mode) = target {
            if mode.width > 0 && mode.height > 0 {
                let packed = ((mode.width as u64) << 32) | (mode.height as u64);
                let _ = requested_type.SetUINT64(&MF_MT_FRAME_SIZE, packed);
            }
            if mode.fps_num > 0 {
                let den = mode.fps_den.max(1);
                let packed_fps = ((mode.fps_num as u64) << 32) | (den as u64);
                let _ = requested_type.SetUINT64(&MF_MT_FRAME_RATE, packed_fps);
            }
        }
        reader.SetCurrentMediaType(
            MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
            None,
            &requested_type,
        )
    }

    fn query_usb_focus(source: &IMFMediaSource) -> CameraFocusState {
        let Ok(ctrl) = source.cast::<IAMCameraControl>() else {
            return CameraFocusState::unsupported();
        };

        let mut min = 0i32;
        let mut max = 0i32;
        let mut step = 1i32;
        let mut default_value = 0i32;
        let mut caps_flags = 0i32;
        if unsafe {
            ctrl.GetRange(
                CameraControl_Focus.0,
                &mut min,
                &mut max,
                &mut step,
                &mut default_value,
                &mut caps_flags,
            )
        }
        .is_err()
        {
            return CameraFocusState::unsupported();
        }

        if min > max {
            return CameraFocusState::unsupported();
        }

        let supports_auto = (caps_flags & CameraControl_Flags_Auto.0) != 0;
        let supports_manual = (caps_flags & CameraControl_Flags_Manual.0) != 0;
        if !supports_auto && !supports_manual {
            return CameraFocusState::unsupported();
        }

        let mut cur_val = default_value;
        let mut cur_flags = if supports_auto {
            CameraControl_Flags_Auto.0
        } else {
            CameraControl_Flags_Manual.0
        };
        if unsafe { ctrl.Get(CameraControl_Focus.0, &mut cur_val, &mut cur_flags) }.is_err() {
            return CameraFocusState::unsupported();
        }

        let step = step.max(1);
        let mode = if (cur_flags & CameraControl_Flags_Manual.0) != 0 && supports_manual {
            "manual".to_string()
        } else if (cur_flags & CameraControl_Flags_Auto.0) != 0 && supports_auto {
            "auto".to_string()
        } else if supports_manual {
            "manual".to_string()
        } else {
            "auto".to_string()
        };

        CameraFocusState {
            supported: true,
            supports_auto,
            supports_manual,
            mode,
            value: clamp_focus_value(cur_val, min, max, step),
            min,
            max,
            step,
            default_value: clamp_focus_value(default_value, min, max, step),
        }
    }

    fn apply_usb_focus(
        source: &IMFMediaSource,
        mode: &str,
        value: Option<i32>,
    ) -> Result<CameraFocusState, String> {
        let state = query_usb_focus(source);
        if !state.supported {
            return Err("กล้องนี้ไม่รองรับการปรับโฟกัสผ่านซอฟต์แวร์ (Fixed Focus)".to_string());
        }

        let ctrl = source
            .cast::<IAMCameraControl>()
            .map_err(|e| format!("ไม่สามารถเข้าถึงตัวควบคุมโฟกัสกล้องได้: {e}"))?;

        let clean_mode = mode.trim().to_ascii_lowercase();
        match clean_mode.as_str() {
            "auto" => {
                if !state.supports_auto {
                    return Err("กล้องนี้ไม่รองรับโหมดโฟกัสอัตโนมัติ (Auto)".to_string());
                }
                unsafe {
                    ctrl.Set(
                        CameraControl_Focus.0,
                        state.default_value,
                        CameraControl_Flags_Auto.0,
                    )
                }
                .map_err(|e| format!("ตั้งค่าโฟกัสอัตโนมัติไม่สำเร็จ: {e}"))?;
            }
            "manual" => {
                if !state.supports_manual {
                    return Err("กล้องนี้ไม่รองรับโหมดโฟกัสแบบกำหนดเอง (Manual)".to_string());
                }
                let target = clamp_focus_value(
                    value.unwrap_or(state.value),
                    state.min,
                    state.max,
                    state.step,
                );
                unsafe {
                    ctrl.Set(
                        CameraControl_Focus.0,
                        target,
                        CameraControl_Flags_Manual.0,
                    )
                }
                .map_err(|e| format!("ตั้งค่าโฟกัสแบบกำหนดเองไม่สำเร็จ: {e}"))?;
            }
            _ => {
                return Err("โหมดโฟกัสต้องเป็น auto หรือ manual เท่านั้น".to_string());
            }
        }

        Ok(query_usb_focus(source))
    }

    unsafe fn create_usb_source_reader(
        source: &IMFMediaSource,
    ) -> Result<IMFSourceReader, String> {
        // Use basic video processing (T4): advanced video processing enables the Video
        // Processor MFT which can silently upscale or duplicate frames from a lower native
        // device mode (e.g. 640x480) while reporting the requested output resolution.
        let mut reader_attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut reader_attrs, 1).map_err(|e| e.to_string())?;
        let reader_attrs =
            reader_attrs.ok_or_else(|| "MFCreateAttributes returned None".to_string())?;
        reader_attrs
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .map_err(|e| e.to_string())?;
        MFCreateSourceReaderFromMediaSource(source, Some(&reader_attrs))
            .map_err(|e| format!("สร้าง SourceReader ไม่สำเร็จ: {e}"))
    }

    fn open_usb_camera(config: &CameraConfig) -> Result<ActiveCamera, String> {
        unsafe {
            let arr = enum_video_devices()?;
            let slice = arr.slice();
            if slice.is_empty() {
                return Err("ไม่พบกล้อง USB ที่เชื่อมต่ออยู่".to_string());
            }

            let mut selected: Option<&IMFActivate> = None;
            for activate in slice.iter().flatten() {
                if config.device_id.is_empty() {
                    selected = Some(activate);
                    break;
                }
                if read_attr_string(
                    activate,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                )
                .as_deref()
                    == Some(config.device_id.as_str())
                {
                    selected = Some(activate);
                    break;
                }
            }
            // The saved camera is gone (unplugged or moved to another port): open the
            // first one but report it so the UI can warn the operator.
            let device_fallback = selected.is_none() && !config.device_id.is_empty();
            if selected.is_none() {
                selected = slice.iter().flatten().next();
            }

            let activate = selected.ok_or_else(|| "ไม่พบกล้องที่เลือก".to_string())?;
            let device_label = read_attr_string(activate, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)
                .unwrap_or_else(|| "กล้อง USB".to_string());
            let source: IMFMediaSource = activate
                .ActivateObject()
                .map_err(|e| format!("เปิดใช้งานกล้องไม่สำเร็จ: {e}"))?;
            drop(arr);

            let reader = create_usb_source_reader(&source)?;

            let native_modes = enumerate_usb_native_modes(&reader);
            let candidates: Vec<UsbModeCandidate> = native_modes.iter().map(|(c, _)| *c).collect();
            let best_selection =
                select_best_usb_mode_index(&candidates, config.width, config.height, config.fps);
            let mut format_fallback = best_selection.map(|(_, fb)| fb).unwrap_or(false);

            let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            let set_res: Result<(), windows::core::Error> =
                if let Some((best_idx, _)) = best_selection {
                    let (best_candidate, ref best_native_mt) = native_modes[best_idx];
                    // Explicitly lock the device's selected native media type BEFORE requesting
                    // RGB32 output so MF does not leave the source on a lower default mode (T4).
                    if let Err(err) = reader.SetCurrentMediaType(stream, None, best_native_mt) {
                        tracing::warn!(
                            "failed to set native USB media type ({}x{}@{}fps) first ({err}); continuing with RGB32 request",
                            best_candidate.width,
                            best_candidate.height,
                            best_candidate.display_fps()
                        );
                    }
                    try_set_usb_rgb32_from_native(&reader, best_native_mt)
                        .or_else(|_| try_set_usb_rgb32_rational(&reader, Some(best_candidate)))
                } else {
                    let fallback_target = (config.width > 0 && config.height > 0).then(|| {
                        UsbModeCandidate::integer_fps(
                            config.width,
                            config.height,
                            if config.fps > 0 { config.fps } else { 30 },
                        )
                    });
                    try_set_usb_rgb32_rational(&reader, fallback_target)
                };

            if let Err(primary_err) = set_res {
                if try_set_usb_rgb32_rational(&reader, None).is_err() {
                    let supported_hint = if candidates.is_empty() {
                        String::new()
                    } else {
                        let sample: Vec<String> = candidates
                            .iter()
                            .take(4)
                            .map(|m| {
                                if m.fps_den == 1 {
                                    format!("{}x{}@{}fps", m.width, m.height, m.fps_num)
                                } else {
                                    format!(
                                        "{}x{}@{:.2}fps",
                                        m.width,
                                        m.height,
                                        f64::from(m.fps_num) / f64::from(m.fps_den.max(1))
                                    )
                                }
                            })
                            .collect();
                        format!(" (โหมดที่กล้องรองรับ เช่น {})", sample.join(", "))
                    };
                    return Err(format!(
                        "ตั้งค่ารูปแบบวิดีโอกล้องไม่สำเร็จ: {primary_err}{supported_hint}"
                    ));
                }
                format_fallback = true;
            }

            let actual = reader
                .GetCurrentMediaType(stream)
                .map_err(|e| e.to_string())?;

            let frame_size = actual
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map_err(|e| format!("อ่านขนาดภาพจากกล้องไม่สำเร็จ: {e}"))?;
            let width = (frame_size >> 32) as u32;
            let height = (frame_size & 0xFFFF_FFFF) as u32;
            if !(160..=4096).contains(&width) || !(120..=2160).contains(&height) {
                return Err(format!(
                    "กล้องส่งขนาดภาพไม่อยู่ในช่วงที่รองรับ ({width}×{height})"
                ));
            }

            let default_fps = if config.fps > 0 { config.fps } else { 30 };
            let frame_rate = actual
                .GetUINT64(&MF_MT_FRAME_RATE)
                .unwrap_or(((default_fps as u64) << 32) | 1u64);
            let fps_num = ((frame_rate >> 32) as u32).max(1);
            let fps_den = ((frame_rate & 0xFFFF_FFFF) as u32).max(1);
            let actual_mode = UsbModeCandidate {
                width,
                height,
                fps_num,
                fps_den,
            };
            let fps = actual_mode.display_fps();

            if config.width > 0
                && config.height > 0
                && (width != config.width
                    || height != config.height
                    || (config.fps > 0
                        && actual_mode
                            .milli_fps()
                            .abs_diff(u64::from(config.fps) * 1000)
                            > NTSC_TOLERANCE_MFPS))
            {
                format_fallback = true;
            }

            // Verify the hardware source's actual current native media type (T4) so
            // format_fallback accurately detects when the device settled on a different
            // native mode than requested or reported by the reader output.
            if let Ok(native_actual) =
                reader.GetNativeMediaType(stream, MF_SOURCE_READER_CURRENT_TYPE_INDEX.0 as u32)
            {
                if let Ok(native_size) = native_actual.GetUINT64(&MF_MT_FRAME_SIZE) {
                    let native_w = (native_size >> 32) as u32;
                    let native_h = (native_size & 0xFFFF_FFFF) as u32;
                    let (native_fps_num, native_fps_den) = native_actual
                        .GetUINT64(&MF_MT_FRAME_RATE)
                        .ok()
                        .map(|fr| {
                            let num = ((fr >> 32) as u32).max(1);
                            let den = ((fr & 0xFFFF_FFFF) as u32).max(1);
                            (num, den)
                        })
                        .unwrap_or((fps_num, fps_den));
                    let native_mode = UsbModeCandidate {
                        width: native_w,
                        height: native_h,
                        fps_num: native_fps_num,
                        fps_den: native_fps_den,
                    };
                    if native_w != width || native_h != height {
                        tracing::warn!(
                            "USB camera current native mode {}x{} differs from output {}x{}",
                            native_w,
                            native_h,
                            width,
                            height
                        );
                        format_fallback = true;
                    }
                    if config.width > 0
                        && config.height > 0
                        && (native_w != config.width
                            || native_h != config.height
                            || (config.fps > 0
                                && native_mode
                                    .milli_fps()
                                    .abs_diff(u64::from(config.fps) * 1000)
                                    > NTSC_TOLERANCE_MFPS))
                    {
                        format_fallback = true;
                    }
                }
            }

            let stride = actual
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or_else(|_| width.saturating_mul(4) as i32);

            let initial_focus = query_usb_focus(&source);
            let focus = if initial_focus.supported {
                let want_manual = config.focus_mode.eq_ignore_ascii_case("manual");
                let should_apply = (want_manual && initial_focus.supports_manual)
                    || (!want_manual
                        && initial_focus.mode != "auto"
                        && initial_focus.supports_auto);
                if should_apply {
                    match apply_usb_focus(&source, &config.focus_mode, config.focus_value) {
                        Ok(updated) => updated,
                        Err(err) => {
                            tracing::warn!(
                                "best-effort USB focus restore ({}) failed: {err}",
                                config.focus_mode
                            );
                            initial_focus
                        }
                    }
                } else {
                    initial_focus
                }
            } else {
                initial_focus
            };

            Ok(ActiveCamera {
                source: ActiveSource::Usb { reader, source },
                format: ActualCameraFormat {
                    width,
                    height,
                    fps,
                    device_label,
                    device_fallback,
                    format_fallback,
                    camera_gen: 0,
                    focus,
                },
                fps_num,
                fps_den,
                input_stride: stride,
            })
        }
    }

    /// Re-reads frame size and stride after `MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED`.
    fn read_usb_media_layout(reader: &IMFSourceReader) -> Option<(u32, u32, i32)> {
        unsafe {
            let actual = reader
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
                .ok()?;
            let frame_size = actual.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
            let width = (frame_size >> 32) as u32;
            let height = (frame_size & 0xFFFF_FFFF) as u32;
            let stride = actual
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or_else(|_| width.saturating_mul(4) as i32);
            Some((width, height, stride))
        }
    }

    fn open_camera(config: &CameraConfig) -> Result<ActiveCamera, String> {
        if config.source_type.eq_ignore_ascii_case("cctv") {
            open_cctv_camera(config)
        } else {
            open_usb_camera(config)
        }
    }

    fn begin_sink_writer(
        meta: RecordingMeta,
        format: &ActualCameraFormat,
        fps_num: u32,
        fps_den: u32,
        input_stride: i32,
    ) -> Result<ActiveRecording, String> {
        if meta.final_path.exists() {
            return Err("พบไฟล์ชื่อซ้ำในปลายทาง กรุณาสแกนใหม่อีกครั้ง".to_string());
        }
        if let Some(parent) = meta.final_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("สร้างโฟลเดอร์ปลายทางไม่สำเร็จ: {e}"))?;
        }
        let tmp_name = format!(
            ".pcam-{}.tmp.mp4",
            meta.final_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("clip")
        );
        let tmp_path = meta.final_path.with_file_name(tmp_name);
        if tmp_path.exists() {
            return Err("พบไฟล์ชั่วคราวซ้ำในปลายทาง กรุณาสแกนใหม่อีกครั้ง".to_string());
        }
        let mut tmp_guard = TempFileGuard::new(tmp_path.clone());

        let wide_url: Vec<u16> = tmp_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1).map_err(|e| e.to_string())?;
            let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned None".to_string())?;
            let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
            // Playback uses local HTTP Range requests, so placing `moov` before `mdat`
            // is unnecessary and would force MF to rewrite the whole file on Finalize.

            let writer = MFCreateSinkWriterFromURL(PCWSTR(wide_url.as_ptr()), None, Some(&attrs))
                .map_err(|e| format!("สร้างไฟล์ MP4 ไม่สำเร็จ: {e}"))?;

            let profile = compute_encoding_profile(
                format.width,
                format.height,
                format.fps,
                &meta.video_quality,
            );

            let frame_size = ((format.width as u64) << 32) | (format.height as u64);
            let frame_rate = ((fps_num.max(1) as u64) << 32) | (fps_den.max(1) as u64);

            let out_type = MFCreateMediaType().map_err(|e| e.to_string())?;
            out_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| e.to_string())?;
            out_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                .map_err(|e| e.to_string())?;
            out_type
                .SetUINT32(&MF_MT_AVG_BITRATE, profile.avg_bitrate)
                .map_err(|e| e.to_string())?;
            out_type
                .SetUINT64(&MF_MT_FRAME_SIZE, frame_size)
                .map_err(|e| e.to_string())?;
            out_type
                .SetUINT64(&MF_MT_FRAME_RATE, frame_rate)
                .map_err(|e| e.to_string())?;
            out_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|e| e.to_string())?;
            let set_profile_ok = out_type
                .SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)
                .is_ok();

            let stream_index = match writer.AddStream(&out_type) {
                Ok(idx) => idx,
                Err(err) if set_profile_ok => {
                    tracing::warn!(
                        "AddStream with H.264 High profile failed ({err}); retrying without MF_MT_MPEG2_PROFILE"
                    );
                    let _ = out_type.DeleteItem(&MF_MT_MPEG2_PROFILE);
                    writer
                        .AddStream(&out_type)
                        .map_err(|e| format!("เพิ่ม H.264 stream ไม่สำเร็จ: {e}"))?
                }
                Err(err) => {
                    return Err(format!("เพิ่ม H.264 stream ไม่สำเร็จ: {err}"));
                }
            };

            let in_type = MFCreateMediaType().map_err(|e| e.to_string())?;
            in_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| e.to_string())?;
            in_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(|e| e.to_string())?;
            in_type
                .SetUINT64(&MF_MT_FRAME_SIZE, frame_size)
                .map_err(|e| e.to_string())?;
            in_type
                .SetUINT64(&MF_MT_FRAME_RATE, frame_rate)
                .map_err(|e| e.to_string())?;
            in_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|e| e.to_string())?;
            in_type
                .SetUINT32(&MF_MT_DEFAULT_STRIDE, input_stride as u32)
                .map_err(|e| e.to_string())?;

            let mut enc_attrs: Option<IMFAttributes> = None;
            let enc_attrs_opt = match MFCreateAttributes(&mut enc_attrs, 3) {
                Ok(()) => enc_attrs.and_then(|attrs| {
                    let ok_rc = attrs
                        .SetUINT32(
                            &CODECAPI_AVEncCommonRateControlMode,
                            eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32,
                        )
                        .is_ok();
                    let ok_max = attrs
                        .SetUINT32(&CODECAPI_AVEncCommonMaxBitRate, profile.peak_bitrate)
                        .is_ok();
                    let ok_gop = attrs
                        .SetUINT32(&CODECAPI_AVEncMPVGOPSize, profile.gop_frames)
                        .is_ok();
                    if ok_rc && ok_max && ok_gop {
                        Some(attrs)
                    } else {
                        tracing::warn!(
                            "failed to set H.264 VBR/GOP attributes; falling back to default rate control"
                        );
                        None
                    }
                }),
                Err(err) => {
                    tracing::warn!(
                        "MFCreateAttributes for encoder attributes failed ({err}); falling back to default rate control"
                    );
                    None
                }
            };
            let set_input_res = if let Some(ref enc_attrs) = enc_attrs_opt {
                match writer.SetInputMediaType(stream_index, &in_type, Some(enc_attrs)) {
                    Ok(()) => Ok(()),
                    Err(err) => {
                        tracing::warn!(
                            "SetInputMediaType with PeakConstrainedVBR/GOP attributes failed ({err}); retrying without encoder attributes"
                        );
                        writer.SetInputMediaType(stream_index, &in_type, None)
                    }
                }
            } else {
                writer.SetInputMediaType(stream_index, &in_type, None)
            };
            set_input_res.map_err(|e| format!("ตั้งค่า RGB32 input ไม่สำเร็จ: {e}"))?;

            writer
                .BeginWriting()
                .map_err(|e| format!("เริ่มบันทึก MP4 ไม่สำเร็จ: {e}"))?;

            tmp_guard.disarm();

            let started_wall = Utc::now();
            // Write order/operator/station sidecar atomically alongside the clip (R6/R30).
            // Never fail recording if sidecar write errors.
            let sidecar = RecordingSidecar {
                order_code: meta.order.clone(),
                operator: meta.operator.clone(),
                station: meta.station.clone(),
                started_at: started_wall.to_rfc3339(),
            };
            if let Err(err) = write_recording_sidecar(&meta.final_path, &sidecar) {
                tracing::warn!(
                    "failed to write recording sidecar for {:?}: {err}",
                    meta.final_path
                );
            }

            let max_duration = (meta.max_duration_secs > 0)
                .then_some(Duration::from_secs(meta.max_duration_secs));
            let overlay = FrameOverlay::new(
                &meta.order,
                &meta.operator,
                &meta.station,
                format.width,
                format.height,
                &crate::overlay::gdi::render_text,
            );
            Ok(ActiveRecording {
                writer: Some(writer),
                stream_index,
                meta,
                tmp_path,
                started_at: Instant::now(),
                started_wall,
                first_sample_ts: None,
                last_rel_ts: None,
                format: format.clone(),
                write_errors: 0,
                last_disk_check: Instant::now(),
                max_duration,
                overlay,
                overlay_failures: 0,
                disarmed: false,
            })
        }
    }

    /// Moves an unfinalized temp file (and its `.pcam-meta.json` sidecar, T31) into
    /// `<base_dir>/recovered/` so it is never deleted automatically. Returns where the file ended up.
    fn preserve_failed_recording(tmp_path: &Path, final_path: &Path, base_dir: &Path) -> String {
        let stem = tmp_path
            .file_name()
            .and_then(|s| s.to_str())
            .map(|n| {
                n.trim_start_matches(".pcam-")
                    .trim_end_matches(".tmp.mp4")
                    .to_string()
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "clip".to_string());
        let dir = base_dir.join(RECOVERED_DIR_NAME);
        if fs::create_dir_all(&dir).is_ok() {
            let target = unique_recovered_path(&dir, &format!("{stem}.incomplete"));
            if rename_with_retry_for(tmp_path, &target, 20, FINAL_RENAME_DELAY).is_ok() {
                move_recording_sidecar(final_path, &target);
                return target.display().to_string();
            }
        }
        tmp_path.display().to_string()
    }

    fn abort_unstarted_recording(mut rec: ActiveRecording) {
        rec.disarmed = true;
        if let Some(writer) = rec.writer.take() {
            let _ = unsafe { writer.Finalize() };
            drop(writer);
        }
        let _ = fs::remove_file(&rec.tmp_path);
        remove_recording_sidecar(&rec.meta.final_path);
    }

    /// Finalizes the MP4 and moves it to its final path WITHOUT computing SHA-256 so the
    /// capture thread never stalls on disk hashing (R12). A file that was written successfully
    /// is never deleted here: on failure it stays on disk (or in `recovered/`) and the error
    /// says where.
    fn finalize_sink_writer(mut rec: ActiveRecording) -> Result<FinalizedRecording, String> {
        let ended_wall = Utc::now();
        let wall_ms = rec.started_at.elapsed().as_millis() as u64;
        let frame_ms = 1000 / u64::from(rec.format.fps.max(1));
        let duration_ms = rec
            .last_rel_ts
            .map(|ts| (ts.max(0) as u64) / 10_000 + frame_ms)
            .filter(|ms| *ms > 0)
            .unwrap_or(wall_ms);

        let finalize_res = if let Some(writer) = rec.writer.take() {
            let res = unsafe { writer.Finalize() };
            drop(writer);
            res
        } else {
            Ok(())
        };
        if let Err(e) = finalize_res {
            let kept =
                preserve_failed_recording(&rec.tmp_path, &rec.meta.final_path, &rec.meta.base_dir);
            rec.disarmed = true;
            return Err(format!(
                "ปิดไฟล์ MP4 ไม่สำเร็จ: {e} — เก็บไฟล์ส่วนที่บันทึกได้ไว้ที่ {kept}"
            ));
        }

        if let Err(err) = rename_with_retry_for(
            &rec.tmp_path,
            &rec.meta.final_path,
            FINAL_RENAME_ATTEMPTS,
            FINAL_RENAME_DELAY,
        ) {
            rec.disarmed = true;
            return Err(format!(
                "ย้ายไฟล์ MP4 ไปปลายทางไม่สำเร็จ: {err} — ไฟล์ที่บันทึกเสร็จแล้วยังอยู่ที่ {} และจะถูกย้ายไปโฟลเดอร์ {RECOVERED_DIR_NAME} อัตโนมัติ",
                rec.tmp_path.display()
            ));
        }
        rec.disarmed = true;

        let keep_note = format!(
            "ไฟล์คลิปอยู่ที่ {} และจะถูกนำเข้าฐานข้อมูลอัตโนมัติเมื่อเปิดโปรแกรมครั้งถัดไป",
            rec.meta.final_path.display()
        );
        let bytes = fs::metadata(&rec.meta.final_path)
            .map_err(|e| format!("อ่านขนาดไฟล์ MP4 ไม่สำเร็จ: {e} — {keep_note}"))?
            .len();

        Ok(FinalizedRecording {
            final_path: rec.meta.final_path.clone(),
            rel_path: rec.meta.rel_path.clone(),
            base_dir: rec.meta.base_dir.to_string_lossy().to_string(),
            order: rec.meta.order.clone(),
            operator: rec.meta.operator.clone(),
            station: rec.meta.station.clone(),
            width: rec.format.width,
            height: rec.format.height,
            fps: rec.format.fps,
            duration_ms,
            bytes,
            created_at: rec.started_wall.to_rfc3339(),
            ended_at: ended_wall.to_rfc3339(),
            write_errors: rec.write_errors,
        })
    }

    /// Encodes a downscaled (≤ `PREVIEW_MAX_WIDTH` px wide) JPEG for the live preview so
    /// 1440p/4K frames do not stall the capture thread.
    fn encode_bgra_preview_jpeg(
        slice: &[u8],
        width: u32,
        height: u32,
        stride: i32,
    ) -> Option<Vec<u8>> {
        if width == 0 || height == 0 {
            return None;
        }
        let row_bytes = stride.unsigned_abs() as usize;
        let row_width_bytes = (width as usize).checked_mul(4)?;
        if row_bytes < row_width_bytes {
            return None;
        }
        let needed = row_bytes.checked_mul(height as usize)?;
        if slice.len() < needed {
            return None;
        }

        let step = width.div_ceil(PREVIEW_MAX_WIDTH).max(1) as usize;
        let out_w = (width as usize).div_ceil(step);
        let out_h = (height as usize).div_ceil(step);
        if out_w > u16::MAX as usize || out_h > u16::MAX as usize {
            return None;
        }

        let rgb_len = out_w.checked_mul(out_h)?.checked_mul(3)?;
        let mut rgb = Vec::with_capacity(rgb_len);
        let bottom_up = stride < 0;
        for out_y in 0..out_h {
            let y = out_y * step;
            let src_y = if bottom_up {
                (height as usize) - 1 - y
            } else {
                y
            };
            let start = src_y.checked_mul(row_bytes)?;
            let end = start.checked_add(row_width_bytes)?;
            let row = slice.get(start..end)?;
            for px in row.as_chunks::<4>().0.iter().step_by(step) {
                rgb.push(px[2]); // R
                rgb.push(px[1]); // G
                rgb.push(px[0]); // B
            }
        }

        let mut out = Vec::new();
        let encoder = jpeg_encoder::Encoder::new(&mut out, 70);
        encoder
            .encode(&rgb, out_w as u16, out_h as u16, jpeg_encoder::ColorType::Rgb)
            .ok()?;
        Some(out)
    }

    fn encode_sample_preview_jpeg(
        sample: &IMFSample,
        width: u32,
        height: u32,
        stride: i32,
    ) -> Option<Vec<u8>> {
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer().ok()?;
            let mut raw_ptr: *mut u8 = std::ptr::null_mut();
            let mut max_len = 0u32;
            let mut cur_len = 0u32;
            buffer
                .Lock(&mut raw_ptr, Some(&mut max_len), Some(&mut cur_len))
                .ok()?;
            let _unlock = BufferUnlockGuard(buffer);
            if raw_ptr.is_null() || cur_len == 0 {
                return None;
            }
            let slice = std::slice::from_raw_parts(raw_ptr, cur_len as usize);
            encode_bgra_preview_jpeg(slice, width, height, stride)
        }
    }

    fn create_bgra_mf_sample(frame: &[u8], rel_ts_100ns: i64, dur_100ns: i64) -> Option<IMFSample> {
        unsafe {
            let sample = MFCreateSample().ok()?;
            let len = u32::try_from(frame.len()).ok()?;
            let buffer = MFCreateMemoryBuffer(len).ok()?;
            let mut dst_ptr: *mut u8 = std::ptr::null_mut();
            let mut max_len = 0u32;
            buffer.Lock(&mut dst_ptr, Some(&mut max_len), None).ok()?;
            if dst_ptr.is_null() || (max_len as usize) < frame.len() {
                let _ = buffer.Unlock();
                return None;
            }
            std::ptr::copy_nonoverlapping(frame.as_ptr(), dst_ptr, frame.len());
            let _ = buffer.Unlock();
            buffer.SetCurrentLength(len).ok()?;
            sample.AddBuffer(&buffer).ok()?;
            let _ = sample.SetSampleTime(rel_ts_100ns);
            let _ = sample.SetSampleDuration(dur_100ns);
            Some(sample)
        }
    }

    fn next_monotonic_rel_ts(last_rel_ts: &mut Option<i64>, candidate: i64) -> i64 {
        let mut ts = candidate.max(0);
        if let Some(prev) = *last_rel_ts {
            if ts <= prev {
                ts = prev + 1;
            }
        }
        *last_rel_ts = Some(ts);
        ts
    }

    fn note_write_error(
        rec: &mut ActiveRecording,
        app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>,
        err: &windows::core::Error,
    ) {
        rec.write_errors = rec.write_errors.saturating_add(1);
        // Throttle: a failing encoder would otherwise log on every frame.
        if rec.write_errors == 1 || rec.write_errors.is_multiple_of(300) {
            tracing::warn!("WriteSample error #{}: {err}", rec.write_errors);
        }
        if rec.write_errors == 1 {
            emit_event(
                app_handle,
                "recording-warning",
                format!(
                    "เขียนเฟรมวิดีโอลงไฟล์ไม่สำเร็จ ({err}) — คลิปนี้อาจมีเฟรมขาดหาย กรุณาตรวจสอบพื้นที่ดิสก์และกล้อง"
                ),
            );
        }
    }

    fn note_overlay_failure(
        rec: &mut ActiveRecording,
        app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>,
        detail: &str,
    ) {
        rec.overlay_failures = rec.overlay_failures.saturating_add(1);
        if rec.overlay_failures == 1 || rec.overlay_failures.is_multiple_of(300) {
            tracing::warn!("overlay skipped on frame #{}: {detail}", rec.overlay_failures);
        }
        if rec.overlay_failures == 1 {
            emit_event(
                app_handle,
                "recording-warning",
                "ฝังเลขออเดอร์/วันเวลาลงในภาพไม่สำเร็จ — คลิปยังบันทึกต่อตามปกติ แต่บางเฟรมอาจไม่มีข้อความกำกับ"
                    .to_string(),
            );
        }
    }

    /// Burns the order code, the frame's wall-clock time and the station/operator into
    /// a 32-bit frame before it is previewed and encoded. If that fails the frame is
    /// still recorded, without the text.
    fn burn_overlay(
        rec: &mut ActiveRecording,
        app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>,
        frame: &mut [u8],
        stride: i32,
        rel_ts: i64,
    ) {
        let time_text = frame_time_text(rec.started_wall, rel_ts, &Local);
        if !rec.overlay.apply(frame, stride, &time_text) {
            let detail = format!("buffer {} bytes, stride {stride}", frame.len());
            note_overlay_failure(rec, app_handle, &detail);
        }
    }

    /// Same as [`burn_overlay`] for a USB camera sample, edited in place so the sink
    /// writer encodes the stamped pixels.
    fn burn_overlay_into_sample(
        rec: &mut ActiveRecording,
        app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>,
        sample: &IMFSample,
        stride: i32,
        rel_ts: i64,
    ) {
        unsafe {
            let buffer = match sample.ConvertToContiguousBuffer() {
                Ok(buffer) => buffer,
                Err(err) => return note_overlay_failure(rec, app_handle, &err.to_string()),
            };
            let mut raw_ptr: *mut u8 = std::ptr::null_mut();
            let mut cur_len = 0u32;
            if let Err(err) = buffer.Lock(&mut raw_ptr, None, Some(&mut cur_len)) {
                return note_overlay_failure(rec, app_handle, &err.to_string());
            }
            let _unlock = BufferUnlockGuard(buffer);
            if raw_ptr.is_null() || cur_len == 0 {
                return note_overlay_failure(rec, app_handle, "empty sample buffer");
            }
            let frame = std::slice::from_raw_parts_mut(raw_ptr, cur_len as usize);
            burn_overlay(rec, app_handle, frame, stride, rel_ts);
        }
    }

    /// Returns why the active clip must be stopped automatically, if at all.
    fn recording_limit_reason(rec: &mut ActiveRecording) -> Option<&'static str> {
        if let Some(max) = rec.max_duration {
            if rec.started_at.elapsed() >= max {
                return Some("max_duration");
            }
        }
        if rec.last_disk_check.elapsed() >= DISK_CHECK_INTERVAL {
            rec.last_disk_check = Instant::now();
            if let Some(free) = disk_free_bytes(&rec.meta.base_dir) {
                if free < MIN_RECORDING_FREE_BYTES {
                    return Some("disk_low");
                }
            }
        }
        None
    }

    /// Finalizes the active clip without a command from the UI and hands the finalized file
    /// to the background worker thread so SHA-256 hashing and DB persistence never stall the
    /// capture loop (R12).
    fn auto_stop_recording(
        recording: &mut Option<ActiveRecording>,
        shared: &CaptureLoopShared,
        reason: &'static str,
    ) {
        let Some(rec) = recording.take() else {
            return;
        };
        let order = rec.meta.order.clone();
        // Enter finalizing BEFORE clearing recording_flag so is_recording_or_finalizing()
        // never briefly drops to false during Finalize + rename (R13).
        let _finalizing = FinalizingGuard::enter(&shared.finalizing_flag);
        shared.recording_flag.store(false, Ordering::Release);
        if let Ok(mut guard) = shared.active_recording.lock() {
            *guard = None;
        }
        // Notify UI immediately upon stopping capture BEFORE finalizing and slow hash+DB persist (T14).
        emit_event(
            &shared.app_handle,
            "recording-stopped",
            RecordingStoppedPayload {
                reason: reason.to_string(),
                order,
            },
        );
        let result = finalize_sink_writer(rec);
        let persist_guard = shared.pending_persist.begin();
        drop(_finalizing);
        set_shutdown_block(&shared.app_handle, &shared.main_hwnd, None);
        let callback = shared
            .completion_callback
            .lock()
            .ok()
            .and_then(|guard| guard.clone());
        if let Err(err) = shared.completion_tx.send(BackgroundCompletionJob {
            reason,
            result,
            callback,
            _persist_guard: Some(persist_guard),
        }) {
            tracing::error!("failed to enqueue auto-stop completion ({reason}): {err}");
        }
    }

    fn handle_command(
        cmd: EngineCommand,
        camera: &mut Option<ActiveCamera>,
        recording: &mut Option<ActiveRecording>,
        shared: &CaptureLoopShared,
    ) -> LoopControl {
        match cmd {
            EngineCommand::ListCameras { deadline, reply } => {
                if is_command_expired(deadline, Instant::now()) {
                    tracing::warn!("skipping expired ListCameras command");
                    let _ = reply.send(Err("คำสั่งค้นหากล้องหมดอายุแล้ว".to_string()));
                    return LoopControl::Continue;
                }
                let _ = reply.send(list_cameras_on_thread());
            }
            EngineCommand::StartCamera {
                config,
                gen,
                deadline,
                reply,
            } => {
                if is_command_expired(deadline, Instant::now()) {
                    tracing::warn!("skipping expired StartCamera command (gen={gen})");
                    let _ = reply.send(Err("คำสั่งเปิดกล้องหมดอายุแล้ว".to_string()));
                    return LoopControl::Continue;
                }
                if shared.shutting_down.load(Ordering::Acquire) {
                    let _ = reply.send(Err(
                        "โปรแกรมกำลังปิดหรืออัปเดต ไม่สามารถเปิดกล้องใหม่ได้".to_string(),
                    ));
                    return LoopControl::Continue;
                }
                if recording.is_some() {
                    let _ = reply.send(Err(
                        "กรุณาจบคลิปก่อนเปลี่ยนกล้องหรือความละเอียด".to_string(),
                    ));
                    return LoopControl::Continue;
                }
                if gen < shared.camera_gen.load(Ordering::Acquire) {
                    let _ = reply.send(Err("คำสั่งเปิดกล้องถูกยกเลิกโดยคำสั่งใหม่กว่า".to_string()));
                    return LoopControl::Continue;
                }
                *camera = None;
                let _ = shared.preview_tx.send(Vec::new());
                match open_camera(&config) {
                    Ok(mut cam) => {
                        cam.format.camera_gen = gen;
                        let fmt = cam.format.clone();
                        *camera = Some(cam);
                        let _ = reply.send(Ok(fmt));
                    }
                    Err(err) => {
                        let _ = reply.send(Err(err));
                    }
                }
            }
            EngineCommand::StopCamera {
                expected_gen,
                deadline,
                reply,
            } => {
                if is_command_expired(deadline, Instant::now()) {
                    tracing::warn!("skipping expired StopCamera command");
                    let _ = reply.send(Err("คำสั่งปิดกล้องหมดอายุแล้ว".to_string()));
                    return LoopControl::Continue;
                }
                if recording.is_some() {
                    let _ = reply.send(Err("กรุณาจบคลิปก่อนปิดกล้อง".to_string()));
                    return LoopControl::Continue;
                }
                if let Some(exp) = expected_gen {
                    if exp != shared.camera_gen.load(Ordering::Acquire) {
                        let _ = reply.send(Ok(()));
                        return LoopControl::Continue;
                    }
                }
                *camera = None;
                let _ = shared.preview_tx.send(Vec::new());
                let _ = reply.send(Ok(()));
            }
            EngineCommand::StartRecording {
                meta,
                deadline,
                reply,
            } => {
                if is_command_expired(deadline, Instant::now()) {
                    tracing::warn!(
                        "skipping expired StartRecording command for order '{}'",
                        meta.order
                    );
                    let _ = reply.send(Err(
                        "คำสั่งเริ่มอัดวิดีโอหมดอายุแล้ว กรุณาสแกนใหม่อีกครั้ง".to_string(),
                    ));
                    return LoopControl::Continue;
                }
                if shared.shutting_down.load(Ordering::Acquire) {
                    let _ = reply.send(Err(
                        "โปรแกรมกำลังปิดหรืออัปเดต ไม่สามารถเริ่มอัดวิดีโอใหม่ได้".to_string(),
                    ));
                    return LoopControl::Continue;
                }
                if recording.is_some() {
                    let _ = reply.send(Err("กำลังอัดวิดีโออยู่แล้ว".to_string()));
                    return LoopControl::Continue;
                }
                let Some(cam) = camera.as_ref() else {
                    let _ = reply.send(Err("กล้องยังไม่พร้อม".to_string()));
                    return LoopControl::Continue;
                };
                match begin_sink_writer(
                    meta,
                    &cam.format,
                    cam.fps_num,
                    cam.fps_den,
                    cam.input_stride,
                ) {
                    Ok(rec) => {
                        let info = ActiveRecordingInfo {
                            order: rec.meta.order.clone(),
                            started_at_ms: rec.started_wall.timestamp_millis(),
                            width: rec.format.width,
                            height: rec.format.height,
                            fps: rec.format.fps,
                            device_label: rec.format.device_label.clone(),
                        };
                        *recording = Some(rec);
                        shared.recording_flag.store(true, Ordering::Release);
                        if let Ok(mut guard) = shared.active_recording.lock() {
                            *guard = Some(info);
                        }
                        set_shutdown_block(
                            &shared.app_handle,
                            &shared.main_hwnd,
                            Some("กำลังบันทึกวิดีโอการแพ็กสินค้า"),
                        );
                        deliver_start_reply(reply, || {
                            if let Some(orphaned_rec) = recording.take() {
                                let _finalizing = FinalizingGuard::enter(&shared.finalizing_flag);
                                shared.recording_flag.store(false, Ordering::Release);
                                if let Ok(mut guard) = shared.active_recording.lock() {
                                    *guard = None;
                                }
                                abort_unstarted_recording(orphaned_rec);
                            } else {
                                shared.recording_flag.store(false, Ordering::Release);
                                if let Ok(mut guard) = shared.active_recording.lock() {
                                    *guard = None;
                                }
                            }
                            set_shutdown_block(&shared.app_handle, &shared.main_hwnd, None);
                            emit_event(
                                &shared.app_handle,
                                "recording-warning",
                                "คำสั่งเริ่มอัดวิดีโอหมดเวลาระหว่างเตรียมไฟล์ ระบบได้ยกเลิกการอัดที่ค้างไว้แล้ว กรุณาสแกนใหม่อีกครั้ง"
                                    .to_string(),
                            );
                        });
                    }
                    Err(err) => {
                        let _ = reply.send(Err(err));
                    }
                }
            }
            EngineCommand::StopRecording { reply } => {
                let Some(rec) = recording.take() else {
                    let _ = reply.send(Err("ยังไม่ได้เริ่มอัดวิดีโอ".to_string()));
                    return LoopControl::Continue;
                };
                let _finalizing = FinalizingGuard::enter(&shared.finalizing_flag);
                shared.recording_flag.store(false, Ordering::Release);
                if let Ok(mut guard) = shared.active_recording.lock() {
                    *guard = None;
                }
                let res = finalize_sink_writer(rec);
                set_shutdown_block(&shared.app_handle, &shared.main_hwnd, None);
                let fallback_cb = shared
                    .completion_callback
                    .lock()
                    .ok()
                    .and_then(|guard| guard.clone());
                deliver_stop_reply_with_persist(
                    reply,
                    res,
                    &shared.completion_tx,
                    fallback_cb,
                    Some(&shared.pending_persist),
                );
            }
            EngineCommand::GetCameraFocus { deadline, reply } => {
                if is_command_expired(deadline, Instant::now()) {
                    tracing::warn!("skipping expired GetCameraFocus command");
                    let _ = reply.send(Err("คำสั่งอ่านสถานะโฟกัสกล้องหมดอายุแล้ว".to_string()));
                    return LoopControl::Continue;
                }
                let focus = match camera.as_ref().map(|c| &c.source) {
                    Some(ActiveSource::Usb { source, .. }) => query_usb_focus(source),
                    _ => CameraFocusState::unsupported(),
                };
                let _ = reply.send(Ok(focus));
            }
            EngineCommand::SetCameraFocus {
                mode,
                value,
                deadline,
                reply,
            } => {
                if is_command_expired(deadline, Instant::now()) {
                    tracing::warn!("skipping expired SetCameraFocus command");
                    let _ = reply.send(Err("คำสั่งปรับโฟกัสกล้องหมดอายุแล้ว".to_string()));
                    return LoopControl::Continue;
                }
                if shared.shutting_down.load(Ordering::Acquire) {
                    let _ = reply.send(Err(
                        "โปรแกรมกำลังปิดหรืออัปเดต ไม่สามารถปรับโฟกัสกล้องได้".to_string(),
                    ));
                    return LoopControl::Continue;
                }
                if recording.is_some() {
                    let _ = reply.send(Err("กรุณาจบคลิปก่อนปรับโฟกัสกล้อง".to_string()));
                    return LoopControl::Continue;
                }
                let res = match camera.as_mut() {
                    Some(cam) => match &cam.source {
                        ActiveSource::Usb { source, .. } => {
                            let applied = apply_usb_focus(source, &mode, value);
                            if let Ok(ref updated) = applied {
                                cam.format.focus = updated.clone();
                            }
                            applied
                        }
                        ActiveSource::Cctv(_) => {
                            Err("การปรับโฟกัสใช้ได้กับกล้อง USB เท่านั้น".to_string())
                        }
                    },
                    None => Err(
                        "กล้องยังไม่พร้อม กรุณาเชื่อมต่อกล้อง USB ก่อนปรับโฟกัส".to_string(),
                    ),
                };
                let _ = reply.send(res);
            }
            EngineCommand::Shutdown { reply } => {
                let _finalizing = FinalizingGuard::enter(&shared.finalizing_flag);
                shared.recording_flag.store(false, Ordering::Release);
                if let Ok(mut guard) = shared.active_recording.lock() {
                    *guard = None;
                }
                let finalized = recording.take().map(finalize_sink_writer);
                drop(_finalizing);
                set_shutdown_block(&shared.app_handle, &shared.main_hwnd, None);
                *camera = None;
                let _ = shared.preview_tx.send(Vec::new());
                // Reply immediately after Finalize + rename (BEFORE hashing, R12/R13).
                let _ = reply.send(finalized);
                return LoopControl::Exit;
            }
        }
        LoopControl::Continue
    }

    pub fn run_capture_loop(cmd_rx: &Receiver<EngineCommand>, shared: &CaptureLoopShared) {
        let _guard = match ComGuard::init() {
            Ok(g) => g,
            Err(err) => {
                tracing::error!("MediaFoundation init error: {err}");
                return;
            }
        };

        let mut camera: Option<ActiveCamera> = None;
        let mut recording: Option<ActiveRecording> = None;
        let mut last_preview = Instant::now() - Duration::from_secs(1);
        let mut usb_failing_since: Option<Instant> = None;

        'outer: loop {
            while let Ok(cmd) = cmd_rx.try_recv() {
                if handle_command(cmd, &mut camera, &mut recording, shared) == LoopControl::Exit {
                    break 'outer;
                }
            }

            if camera.is_none() {
                match cmd_rx.recv() {
                    Ok(cmd) => {
                        if handle_command(cmd, &mut camera, &mut recording, shared)
                            == LoopControl::Exit
                        {
                            break 'outer;
                        }
                    }
                    Err(_) => break 'outer,
                }
                continue;
            }

            let mut disconnected_msg: Option<String> = None;
            let mut stride_update: Option<i32> = None;
            let mut stride_changed_during_recording = false;

            if let Some(ref cam) = camera {
                match cam.source {
                    ActiveSource::Usb { ref reader, .. } => {
                        let mut stream_idx = 0u32;
                        let mut flags = 0u32;
                        let mut timestamp = 0i64;
                        let mut sample: Option<IMFSample> = None;

                        let read_res = unsafe {
                            reader.ReadSample(
                                MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                                0,
                                Some(&mut stream_idx),
                                Some(&mut flags),
                                Some(&mut timestamp),
                                Some(&mut sample),
                            )
                        };

                        match read_res {
                            Ok(()) => {
                                usb_failing_since = None;
                                let mut active_stride = cam.input_stride;
                                if flags & (READERF_ERROR | READERF_ENDOFSTREAM) != 0 {
                                    disconnected_msg = Some(
                                        "กล้อง USB หยุดส่งภาพ (อาจถูกถอดสายหรือมีโปรแกรมอื่นใช้งาน) กรุณาตรวจสอบแล้วกด ลองใหม่"
                                            .to_string(),
                                    );
                                } else if flags & READERF_CURRENTMEDIATYPECHANGED != 0 {
                                    match read_usb_media_layout(reader) {
                                        Some((w, h, s))
                                            if w == cam.format.width && h == cam.format.height =>
                                        {
                                            if s != cam.input_stride {
                                                tracing::warn!(
                                                    "USB camera stride changed mid-stream: {} -> {}",
                                                    cam.input_stride,
                                                    s
                                                );
                                                stride_update = Some(s);
                                                active_stride = s;
                                                if recording.is_some() {
                                                    // Do not feed a changed stride into the existing
                                                    // IMFSinkWriter configured with the old stride (R32).
                                                    stride_changed_during_recording = true;
                                                }
                                            }
                                        }
                                        _ => {
                                            disconnected_msg = Some(
                                                "รูปแบบภาพจากกล้อง USB เปลี่ยนกะทันหัน กรุณากด ลองใหม่ เพื่อเชื่อมต่อกล้องอีกครั้ง"
                                                    .to_string(),
                                            );
                                        }
                                    }
                                }

                                if disconnected_msg.is_none() && !stride_changed_during_recording {
                                    if let Some(sample) = sample {
                                        // Stamp before the preview so the screen shows
                                        // exactly what is being recorded.
                                        let rel_ts = recording.as_mut().map(|rec| {
                                            let base =
                                                *rec.first_sample_ts.get_or_insert(timestamp);
                                            let rel_ts = next_monotonic_rel_ts(
                                                &mut rec.last_rel_ts,
                                                timestamp - base,
                                            );
                                            burn_overlay_into_sample(
                                                rec,
                                                &shared.app_handle,
                                                &sample,
                                                active_stride,
                                                rel_ts,
                                            );
                                            rel_ts
                                        });

                                        if last_preview.elapsed() >= Duration::from_millis(66) {
                                            if let Some(jpeg) = encode_sample_preview_jpeg(
                                                &sample,
                                                cam.format.width,
                                                cam.format.height,
                                                active_stride,
                                            ) {
                                                let _ = shared.preview_tx.send(jpeg);
                                                last_preview = Instant::now();
                                            }
                                        }

                                        if let (Some(rec), Some(rel_ts)) =
                                            (recording.as_mut(), rel_ts)
                                        {
                                            if let Some(writer) = rec.writer.as_ref() {
                                                let write_res = unsafe {
                                                    let _ = sample.SetSampleTime(rel_ts);
                                                    writer.WriteSample(rec.stream_index, &sample)
                                                };
                                                if let Err(err) = write_res {
                                                    note_write_error(rec, &shared.app_handle, &err);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Err(err) => {
                                let since = *usb_failing_since.get_or_insert_with(Instant::now);
                                if since.elapsed() >= USB_READ_FAILURE_GRACE {
                                    disconnected_msg = Some(format!(
                                        "อ่านภาพจากกล้อง USB ไม่ได้ต่อเนื่อง ({err}) กรุณาตรวจสอบสายกล้องแล้วกด ลองใหม่"
                                    ));
                                } else {
                                    thread::sleep(Duration::from_millis(10));
                                }
                            }
                        }
                    }
                    ActiveSource::Cctv(ref cctv) => {
                        match cctv.frame_rx.recv_timeout(Duration::from_millis(15)) {
                            Ok(mut frame) => {
                                cctv.in_flight.fetch_sub(1, Ordering::Release);
                                let rel_ts = recording.as_mut().map(|rec| {
                                    let raw_ts =
                                        (rec.started_at.elapsed().as_nanos() / 100) as i64;
                                    let rel_ts =
                                        next_monotonic_rel_ts(&mut rec.last_rel_ts, raw_ts);
                                    burn_overlay(
                                        rec,
                                        &shared.app_handle,
                                        &mut frame,
                                        cam.input_stride,
                                        rel_ts,
                                    );
                                    rel_ts
                                });

                                if last_preview.elapsed() >= Duration::from_millis(66) {
                                    if let Some(jpeg) = encode_bgra_preview_jpeg(
                                        &frame,
                                        cam.format.width,
                                        cam.format.height,
                                        cam.input_stride,
                                    ) {
                                        let _ = shared.preview_tx.send(jpeg);
                                        last_preview = Instant::now();
                                    }
                                }

                                if let (Some(rec), Some(rel_ts)) = (recording.as_mut(), rel_ts) {
                                    let dur_100ns = 10_000_000i64 / i64::from(cam.format.fps.max(1));
                                    if let Some(sample) =
                                        create_bgra_mf_sample(&frame, rel_ts, dur_100ns)
                                    {
                                        if let Some(writer) = rec.writer.as_ref() {
                                            let write_res = unsafe {
                                                writer.WriteSample(rec.stream_index, &sample)
                                            };
                                            if let Err(err) = write_res {
                                                note_write_error(rec, &shared.app_handle, &err);
                                            }
                                        }
                                    }
                                }
                                let _ = cctv.recycle_tx.try_send(frame);
                            }
                            Err(RecvTimeoutError::Timeout) => {}
                            Err(RecvTimeoutError::Disconnected) => {
                                let detail = cctv
                                    .stderr_buf
                                    .lock()
                                    .map(|s| redact_url_credentials(s.trim()))
                                    .unwrap_or_default();
                                disconnected_msg = Some(if detail.is_empty() {
                                    "สัญญาณกล้อง CCTV ขาดการเชื่อมต่อ กรุณาตรวจสอบเครือข่ายและกดเชื่อมต่อใหม่".to_string()
                                } else {
                                    format!("สัญญาณกล้อง CCTV ขาดการเชื่อมต่อ: {detail}")
                                });
                            }
                        }
                    }
                }
            }

            if let Some(new_stride) = stride_update {
                if let Some(cam) = camera.as_mut() {
                    cam.input_stride = new_stride;
                }
            }

            if stride_changed_during_recording {
                auto_stop_recording(&mut recording, shared, "format_changed");
                continue;
            }

            if let Some(msg) = disconnected_msg {
                camera = None;
                let _ = shared.preview_tx.send(Vec::new());
                usb_failing_since = None;
                emit_event(&shared.app_handle, "camera-disconnected", msg);
                // Keep what was captured so far instead of leaving an open clip with no
                // camera behind it.
                auto_stop_recording(&mut recording, shared, "camera_disconnected");
                continue;
            }

            if let Some(reason) = recording.as_mut().and_then(recording_limit_reason) {
                auto_stop_recording(&mut recording, shared, reason);
            }
        }

        // The engine was dropped without a Shutdown command: finalize so the file stays
        // playable; startup reconciliation imports it into the database using the sidecar.
        if let Some(rec) = recording.take() {
            let _finalizing = FinalizingGuard::enter(&shared.finalizing_flag);
            shared.recording_flag.store(false, Ordering::Release);
            if let Ok(mut guard) = shared.active_recording.lock() {
                *guard = None;
            }
            if let Err(err) = finalize_sink_writer(rec) {
                tracing::warn!("finalize on capture-thread exit failed: {err}");
            }
        } else {
            shared.recording_flag.store(false, Ordering::Release);
            if let Ok(mut guard) = shared.active_recording.lock() {
                *guard = None;
            }
        }
        set_shutdown_block(&shared.app_handle, &shared.main_hwnd, None);
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::*;

    pub fn run_capture_loop(cmd_rx: &Receiver<EngineCommand>, shared: &CaptureLoopShared) {
        while let Ok(cmd) = cmd_rx.recv() {
            match cmd {
                EngineCommand::ListCameras { deadline, reply } => {
                    if is_command_expired(deadline, Instant::now()) {
                        let _ = reply.send(Err("คำสั่งค้นหากล้องหมดอายุแล้ว".to_string()));
                        continue;
                    }
                    let _ = reply.send(Err(
                        "Native Windows Media Foundation รองรับเฉพาะบน Windows 64-bit".to_string(),
                    ));
                }
                EngineCommand::StartCamera {
                    deadline, reply, ..
                } => {
                    if is_command_expired(deadline, Instant::now()) {
                        let _ = reply.send(Err("คำสั่งเปิดกล้องหมดอายุแล้ว".to_string()));
                        continue;
                    }
                    if shared.shutting_down.load(Ordering::Acquire) {
                        let _ = reply.send(Err(
                            "โปรแกรมกำลังปิดหรืออัปเดต ไม่สามารถเปิดกล้องใหม่ได้".to_string(),
                        ));
                        continue;
                    }
                    let _ = reply.send(Err(
                        "Native Windows Media Foundation รองรับเฉพาะบน Windows 64-bit".to_string(),
                    ));
                }
                EngineCommand::StopCamera {
                    deadline, reply, ..
                } => {
                    if is_command_expired(deadline, Instant::now()) {
                        let _ = reply.send(Err("คำสั่งปิดกล้องหมดอายุแล้ว".to_string()));
                        continue;
                    }
                    let _ = reply.send(Ok(()));
                }
                EngineCommand::StartRecording {
                    meta,
                    deadline,
                    reply,
                } => {
                    if is_command_expired(deadline, Instant::now()) {
                        tracing::warn!(
                            "skipping expired StartRecording command for order '{}'",
                            meta.order
                        );
                        let _ = reply.send(Err(
                            "คำสั่งเริ่มอัดวิดีโอหมดอายุแล้ว กรุณาสแกนใหม่อีกครั้ง".to_string(),
                        ));
                        continue;
                    }
                    if shared.shutting_down.load(Ordering::Acquire) {
                        let _ = reply.send(Err(
                            "โปรแกรมกำลังปิดหรืออัปเดต ไม่สามารถเริ่มอัดวิดีโอใหม่ได้".to_string(),
                        ));
                        continue;
                    }
                    let _ = reply.send(Err(
                        "Native Windows Media Foundation รองรับเฉพาะบน Windows 64-bit".to_string(),
                    ));
                }
                EngineCommand::StopRecording { reply } => {
                    let _ = reply.send(Err(
                        "Native Windows Media Foundation รองรับเฉพาะบน Windows 64-bit".to_string(),
                    ));
                }
                EngineCommand::GetCameraFocus { deadline, reply } => {
                    if is_command_expired(deadline, Instant::now()) {
                        let _ = reply.send(Err("คำสั่งอ่านสถานะโฟกัสกล้องหมดอายุแล้ว".to_string()));
                        continue;
                    }
                    let _ = reply.send(Ok(CameraFocusState::unsupported()));
                }
                EngineCommand::SetCameraFocus {
                    deadline, reply, ..
                } => {
                    if is_command_expired(deadline, Instant::now()) {
                        let _ = reply.send(Err("คำสั่งปรับโฟกัสกล้องหมดอายุแล้ว".to_string()));
                        continue;
                    }
                    if shared.shutting_down.load(Ordering::Acquire) {
                        let _ = reply.send(Err(
                            "โปรแกรมกำลังปิดหรืออัปเดต ไม่สามารถปรับโฟกัสกล้องได้".to_string(),
                        ));
                        continue;
                    }
                    let _ = reply.send(Err(
                        "Native Windows Media Foundation รองรับเฉพาะบน Windows 64-bit".to_string(),
                    ));
                }
                EngineCommand::Shutdown { reply } => {
                    let _ = reply.send(None);
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "packing-cam-{tag}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn compute_file_sha256_matches_known_digest() {
        let dir = temp_test_dir("sha");
        let path = dir.join("sample.bin");
        std::fs::write(&path, b"abc").unwrap();
        let hex = compute_file_sha256(&path).unwrap();
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn select_best_usb_mode_picks_exact_then_closest_fallback() {
        let modes = vec![(640, 480, 30), (1280, 720, 30), (1920, 1080, 30)];
        assert_eq!(
            select_best_usb_mode(&modes, 1920, 1080, 30),
            Some((1920, 1080, 30, false))
        );
        assert_eq!(
            select_best_usb_mode(&modes, 1920, 1080, 60),
            Some((1920, 1080, 30, true))
        );
        assert_eq!(
            select_best_usb_mode(&modes, 3840, 2160, 30),
            Some((1920, 1080, 30, true))
        );
        assert_eq!(select_best_usb_mode(&[], 1920, 1080, 30), None);
    }

    #[test]
    fn select_best_usb_mode_prefers_30fps_over_5fps_for_15_and_24_fps_targets() {
        // Webcam exposing YUY2 1080p@5 and MJPG 1080p@30 (R10).
        let modes = vec![(1920, 1080, 5), (1920, 1080, 30)];
        assert_eq!(
            select_best_usb_mode(&modes, 1920, 1080, 15),
            Some((1920, 1080, 30, true))
        );
        assert_eq!(
            select_best_usb_mode(&modes, 1920, 1080, 24),
            Some((1920, 1080, 30, true))
        );
    }

    #[test]
    fn select_best_usb_mode_prefers_720p30_over_1080p5_for_1080p30() {
        // Camera where 1080p only does 5 fps while 720p does 30 fps (R10).
        let modes = vec![(1920, 1080, 5), (1280, 720, 30)];
        assert_eq!(
            select_best_usb_mode(&modes, 1920, 1080, 30),
            Some((1280, 720, 30, true))
        );
    }

    #[test]
    fn select_best_usb_mode_handles_fractional_29_97_fps() {
        // HDMI capture dongle exposing 1080p@29.97 (30000/1001) and 1080p@15 (R11).
        let ntsc_30 = UsbModeCandidate {
            width: 1920,
            height: 1080,
            fps_num: 30000,
            fps_den: 1001,
        };
        let fps_15 = UsbModeCandidate::integer_fps(1920, 1080, 15);
        let fps_60 = UsbModeCandidate::integer_fps(1920, 1080, 60);

        assert_eq!(ntsc_30.milli_fps(), 29_970);
        assert_eq!(ntsc_30.display_fps(), 30);

        let modes = vec![fps_15, ntsc_30];
        assert_eq!(
            select_best_usb_mode_index(&modes, 1920, 1080, 30),
            Some((1, false))
        );

        // When both 29.97 and 60 are available for a 30 fps target, 29.97 wins cleanly.
        let modes_with_60 = vec![fps_60, ntsc_30, fps_15];
        assert_eq!(
            select_best_usb_mode_index(&modes_with_60, 1920, 1080, 30),
            Some((1, false))
        );
    }

    #[test]
    fn select_best_usb_mode_prefers_smallest_ge_target_then_highest_below() {
        // Smallest fps >= target wins (30 beats 60 and 20 when asking for 24).
        let modes = vec![(1920, 1080, 60), (1920, 1080, 20), (1920, 1080, 30)];
        assert_eq!(
            select_best_usb_mode(&modes, 1920, 1080, 24),
            Some((1920, 1080, 30, true))
        );

        // If no mode meets target (60), highest fps < target wins (30 beats 15).
        let lower = vec![(1920, 1080, 15), (1920, 1080, 30)];
        assert_eq!(
            select_best_usb_mode(&lower, 1920, 1080, 60),
            Some((1920, 1080, 30, true))
        );
    }

    #[test]
    fn sidecar_write_read_and_cleanup_roundtrip() {
        let dir = temp_test_dir("sidecar");
        let date_dir = dir.join("2026-12_December").join("2026-12-04");
        fs::create_dir_all(&date_dir).unwrap();
        let video_path = date_dir.join("2026-12-04_14-30-00_SO-12-7_deadbeef.mp4");
        fs::write(&video_path, b"mp4-bytes").unwrap();

        let expected_sidecar_path =
            date_dir.join("2026-12-04_14-30-00_SO-12-7_deadbeef.pcam-meta.json");
        assert_eq!(
            sidecar_path_for_video(&video_path),
            Some(expected_sidecar_path.clone())
        );

        let sidecar = RecordingSidecar {
            order_code: "SO#12/7-ทดสอบ".to_string(),
            operator: "สมชาย".to_string(),
            station: "โต๊ะแพ็ก-01".to_string(),
            started_at: "2026-12-04T07:30:00Z".to_string(),
        };
        let written = write_recording_sidecar(&video_path, &sidecar).unwrap();
        assert_eq!(written, expected_sidecar_path);
        assert!(expected_sidecar_path.is_file());

        // Verify exact snake_case JSON schema agreed with data-integrity.
        let raw_json: serde_json::Value =
            serde_json::from_slice(&fs::read(&expected_sidecar_path).unwrap()).unwrap();
        assert_eq!(raw_json["order_code"], "SO#12/7-ทดสอบ");
        assert_eq!(raw_json["operator"], "สมชาย");
        assert_eq!(raw_json["station"], "โต๊ะแพ็ก-01");
        assert_eq!(raw_json["started_at"], "2026-12-04T07:30:00Z");

        assert_eq!(read_recording_sidecar(&video_path), Some(sidecar));

        // Cleanup removes only the sidecar and leaves the MP4 intact.
        remove_recording_sidecar(&video_path);
        assert!(!expected_sidecar_path.exists());
        assert!(video_path.is_file());

        // Calling cleanup again is a safe no-op.
        remove_recording_sidecar(&video_path);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dropped_stop_reply_routes_to_background_completion_with_sha256() {
        let dir = temp_test_dir("dropped-reply");
        let rel_path = "2026-12_December/2026-12-04/2026-12-04_14-30-00_SO-12-7_abcd1234.mp4";
        let final_path = dir.join(rel_path);
        fs::create_dir_all(final_path.parent().unwrap()).unwrap();
        let payload = b"abc";
        fs::write(&final_path, payload).unwrap();

        let (completion_tx, completion_rx) = mpsc::channel::<BackgroundCompletionJob>();
        let app_handle = Arc::new(Mutex::new(None));
        spawn_completion_worker(completion_rx, app_handle);

        let caller_tid = thread::current().id();
        let (done_tx, done_rx) = mpsc::channel::<(&'static str, thread::ThreadId, Result<CompletedRecording, String>)>();
        let callback: CompletionCallback = Arc::new(move |reason, res| {
            let _ = done_tx.send((reason, thread::current().id(), res));
        });

        let finalized = FinalizedRecording {
            final_path: final_path.clone(),
            rel_path: rel_path.to_string(),
            base_dir: dir.to_string_lossy().to_string(),
            order: "SO#12/7".to_string(),
            operator: "สมหญิง".to_string(),
            station: "ST-02".to_string(),
            width: 1920,
            height: 1080,
            fps: 30,
            duration_ms: 42_500,
            bytes: payload.len() as u64,
            created_at: "2026-12-04T07:30:00Z".to_string(),
            ended_at: "2026-12-04T07:30:42Z".to_string(),
            write_errors: 0,
        };

        // Simulate a stop_recording caller that timed out and dropped its receiver.
        let (reply_tx, reply_rx) = mpsc::channel::<Result<FinalizedRecording, String>>();
        drop(reply_rx);

        deliver_stop_reply_with_persist(reply_tx, Ok(finalized), &completion_tx, Some(callback), None);
        drop(completion_tx);

        let (reason, worker_tid, completed_res) = done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("background completion callback must be invoked when reply receiver is dropped");
        assert_eq!(reason, "stop_timeout");
        assert_ne!(
            worker_tid, caller_tid,
            "SHA-256 and persistence fallback must run off the capture thread"
        );
        let completed = completed_res.expect("finalized clip must hash cleanly");
        assert_eq!(completed.order, "SO#12/7");
        assert_eq!(completed.operator, "สมหญิง");
        assert_eq!(completed.station, "ST-02");
        assert_eq!(completed.rel_path, rel_path);
        assert_eq!(completed.duration_ms, 42_500);
        assert_eq!(completed.bytes, 3);
        assert_eq!(
            completed.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn expired_commands_are_skipped_by_capture_thread() {
        let now = Instant::now();
        assert!(is_command_expired(now - Duration::from_millis(1), now));
        assert!(is_command_expired(now, now));
        assert!(!is_command_expired(now + Duration::from_secs(5), now));

        let engine = CameraEngine::new();
        let (reply_tx, reply_rx) = mpsc::channel();
        let expired_meta = RecordingMeta {
            order: "ORD-EXPIRED".to_string(),
            operator: String::new(),
            station: String::new(),
            final_path: PathBuf::from("expired.mp4"),
            rel_path: "expired.mp4".to_string(),
            base_dir: PathBuf::from("."),
            max_duration_secs: 60,
            video_quality: "balanced".to_string(),
        };
        engine
            .send(EngineCommand::StartRecording {
                meta: expired_meta,
                deadline: Instant::now() - Duration::from_secs(1),
                reply: reply_tx,
            })
            .unwrap();
        let err = reply_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap_err();
        assert!(
            err.contains("หมดอายุ"),
            "expected Thai expiration error, got: {err}"
        );
        assert!(!engine.is_recording());
    }

    #[test]
    fn shutting_down_flag_rejects_new_recordings_and_recovers() {
        let engine = CameraEngine::new();
        assert!(!engine.is_shutting_down());
        assert!(!engine.is_recording_or_finalizing());

        engine.set_shutting_down(true);
        assert!(engine.is_shutting_down());

        let meta = RecordingMeta {
            order: "ORD-SHUTDOWN".to_string(),
            operator: String::new(),
            station: String::new(),
            final_path: PathBuf::from("shutdown.mp4"),
            rel_path: "shutdown.mp4".to_string(),
            base_dir: PathBuf::from("."),
            max_duration_secs: 60,
            video_quality: "balanced".to_string(),
        };
        let err = engine.start_recording(meta.clone()).unwrap_err();
        assert!(
            err.contains("กำลังปิด"),
            "expected shutdown rejection error, got: {err}"
        );

        // Clearing shutting_down (e.g. UAC cancelled during update) allows calls through again.
        engine.set_shutting_down(false);
        assert!(!engine.is_shutting_down());
        let err_after = engine.start_recording(meta).unwrap_err();
        assert!(
            !err_after.contains("กำลังปิด"),
            "should no longer reject for shutdown after clearing flag: {err_after}"
        );
    }

    #[test]
    fn engine_cmd_deadline_subtracts_safety_margin() {
        let before = Instant::now();
        let d = engine_cmd_deadline(Duration::from_secs(20));
        let remaining = d.saturating_duration_since(before);
        assert!(
            remaining <= Duration::from_secs(17) + Duration::from_millis(200)
                && remaining >= Duration::from_secs(16),
            "expected ~17s deadline (20s - 3s safety margin), got {remaining:?}"
        );

        let zero_d = engine_cmd_deadline(Duration::from_secs(2));
        assert!(
            zero_d.saturating_duration_since(before) < Duration::from_millis(200),
            "timeout smaller than safety margin should saturate to zero"
        );
    }

    #[test]
    fn dropped_start_reply_invokes_abort_callback() {
        let (tx_alive, rx_alive) = mpsc::channel::<Result<(), String>>();
        let aborted_alive = Arc::new(AtomicBool::new(false));
        let flag_a = Arc::clone(&aborted_alive);
        let delivered = deliver_start_reply(tx_alive, move || {
            flag_a.store(true, Ordering::Release);
        });
        assert!(delivered);
        assert!(!aborted_alive.load(Ordering::Acquire));
        assert!(rx_alive.recv().unwrap().is_ok());

        let (tx_dropped, rx_dropped) = mpsc::channel::<Result<(), String>>();
        drop(rx_dropped);
        let aborted_dropped = Arc::new(AtomicBool::new(false));
        let flag_d = Arc::clone(&aborted_dropped);
        let delivered = deliver_start_reply(tx_dropped, move || {
            flag_d.store(true, Ordering::Release);
        });
        assert!(!delivered);
        assert!(aborted_dropped.load(Ordering::Acquire));
    }

    #[test]
    fn pending_persist_guard_tracks_is_recording_or_finalizing_and_wait_drains() {
        let engine = CameraEngine::new();
        assert!(!engine.is_recording_or_finalizing());
        assert!(engine.wait_for_pending_persists(Duration::from_millis(10)));

        let g1 = engine.begin_pending_persist();
        let g2 = engine.begin_pending_persist();
        assert!(engine.is_recording_or_finalizing());
        assert!(!engine.wait_for_pending_persists(Duration::from_millis(15)));

        drop(g1);
        assert!(
            engine.is_recording_or_finalizing(),
            "still one pending persist active"
        );

        let killer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            drop(g2);
        });
        assert!(
            engine.wait_for_pending_persists(Duration::from_secs(2)),
            "wait_for_pending_persists must wake up as soon as last guard drops"
        );
        killer.join().unwrap();
        assert!(!engine.is_recording_or_finalizing());
    }

    #[test]
    fn completion_worker_retries_errors_and_survives_panic() {
        const ZERO_BACKOFF: [Duration; 2] = [Duration::ZERO, Duration::ZERO];

        // 1. retry_with_backoff succeeds on attempt 3 after 2 transient errors, and stops after cap.
        let mut count = 0usize;
        let ok = retry_with_backoff(3, &ZERO_BACKOFF, || {
            count += 1;
            if count < 3 {
                Err("transient busy".to_string())
            } else {
                Ok("ok")
            }
        });
        assert_eq!(ok.unwrap(), "ok");
        assert_eq!(count, 3);

        let mut fail_count = 0usize;
        let err = retry_with_backoff::<(), _>(3, &ZERO_BACKOFF, || {
            fail_count += 1;
            Err(format!("err-{fail_count}"))
        })
        .unwrap_err();
        assert_eq!(fail_count, 3);
        assert_eq!(err, "err-3");

        // 2. Worker survives panic in catch_unwind, drops PendingPersistGuard, and processes next job.
        let dir = temp_test_dir("worker-panic");
        let final_path = dir.join("clip.mp4");
        fs::write(&final_path, b"abc").unwrap();

        let (completion_tx, completion_rx) = mpsc::channel::<BackgroundCompletionJob>();
        let app_handle = Arc::new(Mutex::new(None));
        spawn_completion_worker_with_backoff(completion_rx, app_handle, &ZERO_BACKOFF);

        let pending = PendingPersistTracker::new();
        let panic_cb: CompletionCallback = Arc::new(|_, _| {
            panic!("simulated worker panic");
        });
        let (done_tx, done_rx) = mpsc::channel();
        let ok_cb: CompletionCallback = Arc::new(move |reason, res| {
            let _ = done_tx.send((reason, res));
        });

        let sample_finalized = FinalizedRecording {
            final_path: final_path.clone(),
            rel_path: "clip.mp4".to_string(),
            base_dir: dir.to_string_lossy().to_string(),
            order: "ORD-1".to_string(),
            operator: String::new(),
            station: String::new(),
            width: 1280,
            height: 720,
            fps: 30,
            duration_ms: 1000,
            bytes: 3,
            created_at: "2026-12-04T07:30:00Z".to_string(),
            ended_at: "2026-12-04T07:30:01Z".to_string(),
            write_errors: 0,
        };

        // Route via dropped reply with PendingPersistTracker, triggering panic in job 1.
        let (rtx1, rrx1) = mpsc::channel();
        drop(rrx1);
        deliver_stop_reply_with_persist(
            rtx1,
            Ok(sample_finalized.clone()),
            &completion_tx,
            Some(panic_cb),
            Some(&pending),
        );

        // Enqueue job 2 right after: worker must survive job 1's panic and process job 2!
        let (rtx2, rrx2) = mpsc::channel();
        drop(rrx2);
        deliver_stop_reply_with_persist(
            rtx2,
            Ok(sample_finalized),
            &completion_tx,
            Some(ok_cb),
            Some(&pending),
        );

        let (reason, completed_res) = done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("worker must survive first panic and complete second job");
        assert_eq!(reason, "stop_timeout");
        assert_eq!(
            completed_res.unwrap().sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(
            pending.wait_until_drained(Duration::from_secs(2)),
            "PendingPersistGuard must drop even when a job panics"
        );
        assert_eq!(completion_event_name("stop_timeout"), "recording-finalize-late");
        assert_eq!(completion_event_name("max_duration"), "recording-auto-stopped");

        drop(completion_tx);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn push_cctv_frame_skips_when_channel_full_and_recycles_buffers() {
        let (frame_tx, frame_rx) = mpsc::sync_channel::<Vec<u8>>(2);
        let (recycle_tx, recycle_rx) = mpsc::sync_channel::<Vec<u8>>(2);
        let in_flight = AtomicUsize::new(0);
        let frame_bytes = 16;

        let mut frame = vec![1u8; frame_bytes];
        assert!(push_cctv_frame(
            &mut frame,
            frame_bytes,
            &frame_tx,
            &recycle_rx,
            &in_flight
        ));
        assert_eq!(in_flight.load(Ordering::Acquire), 1);

        frame.fill(2);
        assert!(push_cctv_frame(
            &mut frame,
            frame_bytes,
            &frame_tx,
            &recycle_rx,
            &in_flight
        ));
        assert_eq!(in_flight.load(Ordering::Acquire), 2);

        // Channel is full (in_flight == 2): frame 3 is skipped without modifying channel contents.
        frame.fill(3);
        let ptr_before = frame.as_ptr();
        assert!(push_cctv_frame(
            &mut frame,
            frame_bytes,
            &frame_tx,
            &recycle_rx,
            &in_flight
        ));
        assert_eq!(
            frame.as_ptr(),
            ptr_before,
            "must keep buffer in place when full"
        );
        assert_eq!(in_flight.load(Ordering::Acquire), 2);

        // Drain frame 1 and recycle it back.
        let popped = frame_rx.recv().unwrap();
        assert_eq!(popped[0], 1);
        in_flight.fetch_sub(1, Ordering::Release);
        let recycled_ptr = popped.as_ptr();
        recycle_tx.try_send(popped).unwrap();

        // Next push uses the recycled buffer rather than allocating fresh memory.
        assert!(push_cctv_frame(
            &mut frame,
            frame_bytes,
            &frame_tx,
            &recycle_rx,
            &in_flight
        ));
        assert_eq!(frame.as_ptr(), recycled_ptr);
        assert_eq!(frame_rx.recv().unwrap()[0], 2);
        assert_eq!(frame_rx.recv().unwrap()[0], 3);
    }

    #[test]
    fn capture_respawn_backoff_caps_at_five_seconds() {
        assert_eq!(capture_respawn_backoff(0), Duration::from_millis(500));
        assert_eq!(capture_respawn_backoff(1), Duration::from_secs(1));
        assert_eq!(capture_respawn_backoff(2), Duration::from_secs(2));
        assert_eq!(capture_respawn_backoff(3), Duration::from_secs(4));
        assert_eq!(capture_respawn_backoff(4), Duration::from_secs(5));
        assert_eq!(capture_respawn_backoff(10), Duration::from_secs(5));
    }

    #[test]
    fn compute_encoding_profile_matches_resolution_fps_and_quality_formula() {
        // 1080p @ 30fps balanced: base=2_500_000, mult=1.0, fps_factor=1.0
        let p1080_30_bal = compute_encoding_profile(1920, 1080, 30, "balanced");
        assert_eq!(
            p1080_30_bal,
            EncodingProfile {
                avg_bitrate: 2_500_000,
                peak_bitrate: 3_750_000,
                gop_frames: 60,
            }
        );

        // 1080p @ 30fps compact: 2_500_000 * 0.65 = 1_625_000 -> rounds to 1_650_000
        let p1080_30_cmp = compute_encoding_profile(1920, 1080, 30, "compact");
        assert_eq!(
            p1080_30_cmp,
            EncodingProfile {
                avg_bitrate: 1_650_000,
                peak_bitrate: 2_475_000,
                gop_frames: 60,
            }
        );

        // 1080p @ 15fps balanced: 15/30 = 0.5, 0.5^0.60 = 0.659753955 -> 1_649_385 -> 1_650_000, gop = 30
        let p1080_15_bal = compute_encoding_profile(1920, 1080, 15, "balanced");
        assert_eq!(
            p1080_15_bal,
            EncodingProfile {
                avg_bitrate: 1_650_000,
                peak_bitrate: 2_475_000,
                gop_frames: 30,
            }
        );

        // 1080p @ 20fps compact: 2_500_000 * 0.65 * (20/30)^0.60 = 1_274_142 -> 1_250_000, gop = 40
        let p1080_20_cmp = compute_encoding_profile(1920, 1080, 20, "compact");
        assert_eq!(
            p1080_20_cmp,
            EncodingProfile {
                avg_bitrate: 1_250_000,
                peak_bitrate: 1_875_000,
                gop_frames: 40,
            }
        );

        // 720p @ 30fps high: 1_400_000 * 1.5 = 2_100_000
        let p720_30_high = compute_encoding_profile(1280, 720, 30, "high");
        assert_eq!(
            p720_30_high,
            EncodingProfile {
                avg_bitrate: 2_100_000,
                peak_bitrate: 3_150_000,
                gop_frames: 60,
            }
        );

        // 1440p @ 30fps balanced: base=4_500_000
        assert_eq!(
            compute_encoding_profile(2560, 1440, 30, "balanced").avg_bitrate,
            4_500_000
        );

        // 4K @ 60fps high: 7_500_000 * 1.5 * 2^0.60 = 17_051_811 -> 17_050_000, peak clamped to 25_000_000, gop=120
        let p4k_60_high = compute_encoding_profile(3840, 2160, 60, "high");
        assert_eq!(
            p4k_60_high,
            EncodingProfile {
                avg_bitrate: 17_050_000,
                peak_bitrate: 25_000_000,
                gop_frames: 120,
            }
        );

        // Clamping lower bound: 640p @ 0fps (clamped to 1) compact -> fps_factor clamped to 0.50 -> 450_000, gop=15
        let p_low = compute_encoding_profile(640, 480, 0, "compact");
        assert_eq!(p_low.avg_bitrate, 450_000);
        assert_eq!(p_low.gop_frames, 15);

        // Unknown quality falls back to balanced (1.0)
        assert_eq!(
            compute_encoding_profile(1920, 1080, 30, "unknown"),
            p1080_30_bal
        );
    }

    #[test]
    fn clamp_focus_value_clamps_bounds_and_snaps_to_step() {
        assert_eq!(clamp_focus_value(-10, 0, 250, 5), 0);
        assert_eq!(clamp_focus_value(300, 0, 250, 5), 250);
        assert_eq!(clamp_focus_value(32, 0, 250, 5), 30);
        assert_eq!(clamp_focus_value(33, 0, 250, 5), 35);
        assert_eq!(clamp_focus_value(17, 10, 100, 10), 20);
        assert_eq!(clamp_focus_value(14, 10, 100, 10), 10);
        assert_eq!(clamp_focus_value(42, 0, 100, 1), 42);
        assert_eq!(clamp_focus_value(42, 0, 100, 0), 42);
        assert_eq!(clamp_focus_value(50, 10, 10, 5), 10);
        assert_eq!(clamp_focus_value(50, 20, 10, 5), 20);

        let unsup = CameraFocusState::unsupported();
        assert!(!unsup.supported);
        assert_eq!(unsup.mode, "unsupported");
        assert_eq!(unsup.step, 1);
    }
}

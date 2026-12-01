use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tauri::Emitter;
use tokio::sync::watch;

const CAMERA_CMD_TIMEOUT: Duration = Duration::from_secs(20);
const STOP_RECORDING_TIMEOUT: Duration = Duration::from_secs(60);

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

/// Picks the closest native `(width, height, fps)` mode for a USB camera.
/// Returns `Some((w, h, fps, format_fallback))` or `None` when `modes` is empty.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn select_best_usb_mode(
    modes: &[(u32, u32, u32)],
    req_w: u32,
    req_h: u32,
    req_fps: u32,
) -> Option<(u32, u32, u32, bool)> {
    if modes.is_empty() {
        return None;
    }
    if req_w > 0 && req_h > 0 && req_fps > 0 && modes.contains(&(req_w, req_h, req_fps)) {
        return Some((req_w, req_h, req_fps, false));
    }
    let target_w = if req_w > 0 { req_w } else { 1280 };
    let target_h = if req_h > 0 { req_h } else { 720 };
    let target_fps = if req_fps > 0 { req_fps } else { 30 };
    let target_area = i64::from(target_w) * i64::from(target_h);

    let best = modes
        .iter()
        .copied()
        .min_by_key(|&(w, h, fps)| {
            let exact_res = u8::from(!(w == target_w && h == target_h));
            let area_diff = (i64::from(w) * i64::from(h) - target_area).abs();
            let fps_above = u8::from(fps > target_fps);
            let fps_diff = (i64::from(fps) - i64::from(target_fps)).abs();
            (exact_res, area_diff, fps_above, fps_diff)
        })?;

    let fallback = best.0 != target_w || best.1 != target_h || best.2 != target_fps;
    Some((best.0, best.1, best.2, fallback))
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

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
enum EngineCommand {
    ListCameras {
        reply: Sender<Result<Vec<CameraDevice>, String>>,
    },
    StartCamera {
        config: CameraConfig,
        gen: u64,
        reply: Sender<Result<ActualCameraFormat, String>>,
    },
    StopCamera {
        expected_gen: Option<u64>,
        reply: Sender<Result<(), String>>,
    },
    StartRecording {
        meta: RecordingMeta,
        reply: Sender<Result<(), String>>,
    },
    StopRecording {
        reply: Sender<Result<CompletedRecording, String>>,
    },
    /// Finalizes any active clip, releases the camera, and stops the capture thread.
    Shutdown {
        reply: Sender<Option<Result<CompletedRecording, String>>>,
    },
}

pub struct CameraEngine {
    tx: Mutex<Sender<EngineCommand>>,
    preview_rx: watch::Receiver<Vec<u8>>,
    recording_flag: Arc<AtomicBool>,
    active_recording: Arc<Mutex<Option<ActiveRecordingInfo>>>,
    camera_gen: Arc<AtomicU64>,
    main_hwnd: Arc<AtomicIsize>,
    app_handle: Arc<Mutex<Option<tauri::AppHandle>>>,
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
        let active_recording = Arc::new(Mutex::new(None));
        let loop_active = Arc::clone(&active_recording);
        let camera_gen = Arc::new(AtomicU64::new(0));
        let loop_gen = Arc::clone(&camera_gen);
        let main_hwnd = Arc::new(AtomicIsize::new(0));
        let loop_hwnd = Arc::clone(&main_hwnd);
        let app_handle = Arc::new(Mutex::new(None));
        let loop_app = Arc::clone(&app_handle);

        thread::Builder::new()
            .name("packing-cam-capture".to_string())
            .spawn(move || {
                let panic_flag = Arc::clone(&loop_flag);
                let panic_active = Arc::clone(&loop_active);
                let panic_preview = Arc::clone(&preview_tx);
                let panic_app = Arc::clone(&loop_app);
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    platform::run_capture_loop(
                        cmd_rx,
                        loop_preview_tx,
                        loop_flag,
                        loop_active,
                        loop_gen,
                        loop_hwnd,
                        loop_app,
                    );
                }));
                if let Err(payload) = res {
                    let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                        (*s).to_string()
                    } else if let Some(s) = payload.downcast_ref::<String>() {
                        s.clone()
                    } else {
                        "unknown panic".to_string()
                    };
                    tracing::error!("capture thread panicked: {msg}");
                    panic_flag.store(false, Ordering::Release);
                    if let Ok(mut guard) = panic_active.lock() {
                        *guard = None;
                    }
                    let _ = panic_preview.send(Vec::new());
                    if let Ok(guard) = panic_app.lock() {
                        if let Some(ref handle) = *guard {
                            let _ = handle.emit(
                                "camera-disconnected",
                                "ระบบประมวลผลกล้องหยุดทำงานกะทันหัน กรุณากด เชื่อมต่อกล้องใหม่ หรือรีสตาร์ทโปรแกรม"
                                    .to_string(),
                            );
                        }
                    }
                }
            })
            .expect("failed to spawn camera capture thread");

        Self {
            tx: Mutex::new(cmd_tx),
            preview_rx,
            recording_flag,
            active_recording,
            camera_gen,
            main_hwnd,
            app_handle,
        }
    }

    pub fn attach_app_handle(&self, handle: tauri::AppHandle) {
        if let Ok(mut guard) = self.app_handle.lock() {
            *guard = Some(handle);
        }
    }

    pub fn attach_main_hwnd(&self, hwnd: isize) {
        self.main_hwnd.store(hwnd, Ordering::Release);
    }

    pub fn active_recording(&self) -> Option<ActiveRecordingInfo> {
        self.active_recording
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Stops the capture thread. If a clip was being recorded it is finalized first and
    /// returned so the caller can store its metadata. Returns `None` when nothing was
    /// recording, the thread already exited, or the timeout elapsed.
    pub fn shutdown_and_wait(
        &self,
        timeout: std::time::Duration,
    ) -> Option<Result<CompletedRecording, String>> {
        let (tx, rx) = mpsc::channel();
        if self.send(EngineCommand::Shutdown { reply: tx }).is_ok() {
            rx.recv_timeout(timeout).ok().flatten()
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
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::ListCameras { reply: reply_tx })?;
        reply_rx
            .recv_timeout(CAMERA_CMD_TIMEOUT)
            .map_err(|_| "ไม่สามารถรับรายชื่อกล้องได้ (หมดเวลา)".to_string())?
    }

    pub fn start_camera(&self, config: CameraConfig) -> Result<ActualCameraFormat, String> {
        let gen = self.camera_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StartCamera {
            config,
            gen,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(CAMERA_CMD_TIMEOUT)
            .map_err(|_| "ไม่สามารถรับการตอบกลับจากกล้องได้ (หมดเวลา)".to_string())?
    }

    pub fn stop_camera(&self, expected_gen: Option<u64>) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StopCamera {
            expected_gen,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(CAMERA_CMD_TIMEOUT)
            .map_err(|_| "ไม่สามารถรับการตอบกลับจากกล้องได้ (หมดเวลา)".to_string())?
    }

    pub fn start_recording(&self, meta: RecordingMeta) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StartRecording {
            meta,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(CAMERA_CMD_TIMEOUT)
            .map_err(|_| "ไม่สามารถรับการตอบกลับจากการอัดวิดีโอได้ (หมดเวลา)".to_string())?
    }

    pub fn stop_recording(&self) -> Result<CompletedRecording, String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StopRecording { reply: reply_tx })?;
        reply_rx.recv_timeout(STOP_RECORDING_TIMEOUT).map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => {
                "กล้องหรือตัวเข้ารหัสไม่ตอบสนองระหว่างจบคลิป (หมดเวลา 60 วินาที) — กรุณาปิดและเปิดโปรแกรมใหม่ ไฟล์ที่บันทึกได้จะถูกกู้คืนอัตโนมัติ"
                    .to_string()
            }
            mpsc::RecvTimeoutError::Disconnected => "ไม่สามารถจบคลิปได้".to_string(),
        })?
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
    use windows::core::{GUID, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RPC_E_CHANGED_MODE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows::Win32::Media::MediaFoundation::{
        IMFActivate, IMFAttributes, IMFMediaBuffer, IMFMediaSource, IMFSample, IMFSinkWriter,
        IMFSourceReader, MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer,
        MFCreateSample, MFCreateSinkWriterFromURL, MFCreateSourceReaderFromMediaSource,
        MFEnumDeviceSources, MFShutdown, MFStartup, MFVideoFormat_H264, MFVideoFormat_RGB32,
        MFVideoInterlace_Progressive, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_MT_AVG_BITRATE,
        MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
        MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
        MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
        MFMediaType_Video, MFSTARTUP_FULL, MF_VERSION,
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
            stride: i32,
        },
        Cctv(CctvReader),
    }

    struct ActiveCamera {
        source: ActiveSource,
        format: ActualCameraFormat,
        input_stride: i32,
    }

    struct ActiveRecording {
        writer: IMFSinkWriter,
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

    fn emit_event(app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>, event: &str, payload: String) {
        if let Some(handle) = app_handle_clone(app_handle) {
            let _ = handle.emit(event, payload);
        }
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
        let reader_thread = thread::spawn(move || {
            let mut frame = vec![0u8; frame_bytes];
            while !reader_stop.load(Ordering::Acquire) {
                if stdout.read_exact(&mut frame).is_err() {
                    break;
                }
                let _ = frame_tx.try_send(frame.clone());
            }
        });

        let cctv = CctvReader {
            frame_rx,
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
            Ok(_) => Ok(ActiveCamera {
                source: ActiveSource::Cctv(cctv),
                format: ActualCameraFormat {
                    width,
                    height,
                    fps,
                    device_label: "CCTV".to_string(),
                    device_fallback: false,
                    format_fallback: false,
                    camera_gen: 0,
                },
                input_stride: width.saturating_mul(4) as i32,
            }),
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

    unsafe fn enumerate_usb_native_modes(reader: &IMFSourceReader) -> Vec<(u32, u32, u32)> {
        let mut modes = Vec::new();
        for idx in 0..128u32 {
            let Ok(mt) = reader.GetNativeMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, idx)
            else {
                break;
            };
            let Ok(frame_size) = mt.GetUINT64(&MF_MT_FRAME_SIZE) else {
                continue;
            };
            let w = (frame_size >> 32) as u32;
            let h = (frame_size & 0xFFFF_FFFF) as u32;
            if !(160..=4096).contains(&w) || !(120..=2160).contains(&h) {
                continue;
            }
            let fps = mt
                .GetUINT64(&MF_MT_FRAME_RATE)
                .ok()
                .map(|fr| {
                    let num = (fr >> 32) as u32;
                    let den = ((fr & 0xFFFF_FFFF) as u32).max(1);
                    (num / den).max(1)
                })
                .unwrap_or(30);
            let tuple = (w, h, fps);
            if !modes.contains(&tuple) {
                modes.push(tuple);
            }
        }
        modes
    }

    unsafe fn try_set_usb_rgb32(
        reader: &IMFSourceReader,
        target: Option<(u32, u32, u32)>,
    ) -> Result<(), windows::core::Error> {
        let requested_type = MFCreateMediaType()?;
        requested_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        requested_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        if let Some((w, h, fps)) = target {
            if w > 0 && h > 0 {
                let packed = ((w as u64) << 32) | (h as u64);
                let _ = requested_type.SetUINT64(&MF_MT_FRAME_SIZE, packed);
            }
            if fps > 0 {
                let packed_fps = ((fps as u64) << 32) | 1u64;
                let _ = requested_type.SetUINT64(&MF_MT_FRAME_RATE, packed_fps);
            }
        }
        reader.SetCurrentMediaType(
            MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
            None,
            &requested_type,
        )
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

            let mut reader_attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut reader_attrs, 1).map_err(|e| e.to_string())?;
            let reader_attrs =
                reader_attrs.ok_or_else(|| "MFCreateAttributes returned None".to_string())?;
            reader_attrs
                .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
                .map_err(|e| e.to_string())?;

            let reader = MFCreateSourceReaderFromMediaSource(&source, Some(&reader_attrs))
                .map_err(|e| format!("สร้าง SourceReader ไม่สำเร็จ: {e}"))?;

            let native_modes = enumerate_usb_native_modes(&reader);
            let best_mode =
                select_best_usb_mode(&native_modes, config.width, config.height, config.fps);
            let mut format_fallback = best_mode.map(|(_, _, _, fb)| fb).unwrap_or(false);
            let primary_target = best_mode
                .map(|(w, h, fps, _)| (w, h, fps))
                .or_else(|| {
                    (config.width > 0 && config.height > 0)
                        .then_some((config.width, config.height, config.fps))
                });

            if let Err(primary_err) = try_set_usb_rgb32(&reader, primary_target) {
                if try_set_usb_rgb32(&reader, None).is_err() {
                    let supported_hint = if native_modes.is_empty() {
                        String::new()
                    } else {
                        let sample: Vec<String> = native_modes
                            .iter()
                            .take(4)
                            .map(|(w, h, fps)| format!("{w}x{h}@{fps}fps"))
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
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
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

            let frame_rate = actual
                .GetUINT64(&MF_MT_FRAME_RATE)
                .unwrap_or((((config.fps.max(30)) as u64) << 32) | 1u64);
            let num = (frame_rate >> 32) as u32;
            let den = ((frame_rate & 0xFFFF_FFFF) as u32).max(1);
            let fps = (num / den).max(1);

            if config.width > 0
                && config.height > 0
                && (width != config.width || height != config.height || (config.fps > 0 && fps != config.fps))
            {
                format_fallback = true;
            }

            let stride = actual
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or_else(|_| width.saturating_mul(4) as i32);

            Ok(ActiveCamera {
                source: ActiveSource::Usb { reader, stride },
                format: ActualCameraFormat {
                    width,
                    height,
                    fps,
                    device_label,
                    device_fallback,
                    format_fallback,
                    camera_gen: 0,
                },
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

            let bitrate = if format.width >= 3840 {
                12_000_000
            } else if format.width >= 2560 {
                8_000_000
            } else if format.width >= 1920 {
                5_000_000
            } else {
                3_000_000
            };

            let frame_size = ((format.width as u64) << 32) | (format.height as u64);
            let frame_rate = ((format.fps.max(1) as u64) << 32) | 1u64;

            let out_type = MFCreateMediaType().map_err(|e| e.to_string())?;
            out_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| e.to_string())?;
            out_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                .map_err(|e| e.to_string())?;
            out_type
                .SetUINT32(&MF_MT_AVG_BITRATE, bitrate)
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

            let stream_index = writer
                .AddStream(&out_type)
                .map_err(|e| format!("เพิ่ม H.264 stream ไม่สำเร็จ: {e}"))?;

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

            writer
                .SetInputMediaType(stream_index, &in_type, None)
                .map_err(|e| format!("ตั้งค่า RGB32 input ไม่สำเร็จ: {e}"))?;

            writer
                .BeginWriting()
                .map_err(|e| format!("เริ่มบันทึก MP4 ไม่สำเร็จ: {e}"))?;

            tmp_guard.disarm();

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
                writer,
                stream_index,
                meta,
                tmp_path,
                started_at: Instant::now(),
                started_wall: Utc::now(),
                first_sample_ts: None,
                last_rel_ts: None,
                format: format.clone(),
                write_errors: 0,
                last_disk_check: Instant::now(),
                max_duration,
                overlay,
                overlay_failures: 0,
            })
        }
    }

    /// Moves an unfinalized temp file into `<base_dir>/recovered/` so it is never
    /// deleted automatically. Returns where the file ended up.
    fn preserve_failed_recording(tmp_path: &Path, base_dir: &Path) -> String {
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
                return target.display().to_string();
            }
        }
        tmp_path.display().to_string()
    }

    /// Finalizes the MP4, moves it to its final name, and hashes it. A file that was
    /// written successfully is never deleted here: on failure it stays on disk (or in
    /// `recovered/`) and the error says where.
    fn finish_sink_writer(rec: ActiveRecording) -> Result<CompletedRecording, String> {
        let ended_wall = Utc::now();
        let wall_ms = rec.started_at.elapsed().as_millis() as u64;
        let frame_ms = 1000 / u64::from(rec.format.fps.max(1));
        let duration_ms = rec
            .last_rel_ts
            .map(|ts| (ts.max(0) as u64) / 10_000 + frame_ms)
            .filter(|ms| *ms > 0)
            .unwrap_or(wall_ms);

        let finalize_res = unsafe { rec.writer.Finalize() };
        drop(rec.writer);
        if let Err(e) = finalize_res {
            let kept = preserve_failed_recording(&rec.tmp_path, &rec.meta.base_dir);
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
            return Err(format!(
                "ย้ายไฟล์ MP4 ไปปลายทางไม่สำเร็จ: {err} — ไฟล์ที่บันทึกเสร็จแล้วยังอยู่ที่ {} และจะถูกย้ายไปโฟลเดอร์ {RECOVERED_DIR_NAME} อัตโนมัติ",
                rec.tmp_path.display()
            ));
        }

        let keep_note = format!(
            "ไฟล์คลิปอยู่ที่ {} และจะถูกนำเข้าฐานข้อมูลอัตโนมัติเมื่อเปิดโปรแกรมครั้งถัดไป",
            rec.meta.final_path.display()
        );
        let bytes = fs::metadata(&rec.meta.final_path)
            .map_err(|e| format!("อ่านขนาดไฟล์ MP4 ไม่สำเร็จ: {e} — {keep_note}"))?
            .len();
        let sha256 = compute_file_sha256(&rec.meta.final_path)
            .map_err(|e| format!("{e} — {keep_note}"))?;

        Ok(CompletedRecording {
            rel_path: rec.meta.rel_path,
            base_dir: rec.meta.base_dir.to_string_lossy().to_string(),
            order: rec.meta.order,
            operator: rec.meta.operator,
            station: rec.meta.station,
            width: rec.format.width,
            height: rec.format.height,
            fps: rec.format.fps,
            duration_ms,
            bytes,
            created_at: rec.started_wall.to_rfc3339(),
            ended_at: ended_wall.to_rfc3339(),
            sha256,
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

    /// Finalizes the active clip without a command from the UI and hands the result to
    /// the command layer, which stores it and notifies the frontend.
    fn auto_stop_recording(
        recording: &mut Option<ActiveRecording>,
        recording_flag: &AtomicBool,
        active_recording: &Arc<Mutex<Option<ActiveRecordingInfo>>>,
        main_hwnd: &Arc<AtomicIsize>,
        app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>,
        reason: &'static str,
    ) {
        let Some(rec) = recording.take() else {
            return;
        };
        recording_flag.store(false, Ordering::Release);
        if let Ok(mut guard) = active_recording.lock() {
            *guard = None;
        }
        let result = finish_sink_writer(rec);
        set_shutdown_block(app_handle, main_hwnd, None);
        match app_handle_clone(app_handle) {
            Some(handle) => crate::commands::handle_auto_stopped(&handle, reason, result),
            None => tracing::warn!(
                "recording auto-stopped ({reason}) before the app handle was attached: {:?}",
                result.as_ref().err()
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_command(
        cmd: EngineCommand,
        camera: &mut Option<ActiveCamera>,
        recording: &mut Option<ActiveRecording>,
        recording_flag: &AtomicBool,
        active_recording: &Arc<Mutex<Option<ActiveRecordingInfo>>>,
        camera_gen: &AtomicU64,
        main_hwnd: &Arc<AtomicIsize>,
        app_handle: &Arc<Mutex<Option<tauri::AppHandle>>>,
        preview_tx: &watch::Sender<Vec<u8>>,
    ) -> LoopControl {
        match cmd {
            EngineCommand::ListCameras { reply } => {
                let _ = reply.send(list_cameras_on_thread());
            }
            EngineCommand::StartCamera { config, gen, reply } => {
                if recording.is_some() {
                    let _ = reply.send(Err(
                        "กรุณาจบคลิปก่อนเปลี่ยนกล้องหรือความละเอียด".to_string(),
                    ));
                    return LoopControl::Continue;
                }
                if gen < camera_gen.load(Ordering::Acquire) {
                    let _ = reply.send(Err("คำสั่งเปิดกล้องถูกยกเลิกโดยคำสั่งใหม่กว่า".to_string()));
                    return LoopControl::Continue;
                }
                *camera = None;
                let _ = preview_tx.send(Vec::new());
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
                reply,
            } => {
                if recording.is_some() {
                    let _ = reply.send(Err("กรุณาจบคลิปก่อนปิดกล้อง".to_string()));
                    return LoopControl::Continue;
                }
                if let Some(exp) = expected_gen {
                    if exp != camera_gen.load(Ordering::Acquire) {
                        let _ = reply.send(Ok(()));
                        return LoopControl::Continue;
                    }
                }
                *camera = None;
                let _ = preview_tx.send(Vec::new());
                let _ = reply.send(Ok(()));
            }
            EngineCommand::StartRecording { meta, reply } => {
                if recording.is_some() {
                    let _ = reply.send(Err("กำลังอัดวิดีโออยู่แล้ว".to_string()));
                    return LoopControl::Continue;
                }
                let Some(cam) = camera.as_ref() else {
                    let _ = reply.send(Err("กล้องยังไม่พร้อม".to_string()));
                    return LoopControl::Continue;
                };
                match begin_sink_writer(meta, &cam.format, cam.input_stride) {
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
                        recording_flag.store(true, Ordering::Release);
                        if let Ok(mut guard) = active_recording.lock() {
                            *guard = Some(info);
                        }
                        set_shutdown_block(
                            app_handle,
                            main_hwnd,
                            Some("กำลังบันทึกวิดีโอการแพ็กสินค้า"),
                        );
                        let _ = reply.send(Ok(()));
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
                recording_flag.store(false, Ordering::Release);
                if let Ok(mut guard) = active_recording.lock() {
                    *guard = None;
                }
                let res = finish_sink_writer(rec);
                set_shutdown_block(app_handle, main_hwnd, None);
                let _ = reply.send(res);
            }
            EngineCommand::Shutdown { reply } => {
                let completed = recording.take().map(finish_sink_writer);
                recording_flag.store(false, Ordering::Release);
                if let Ok(mut guard) = active_recording.lock() {
                    *guard = None;
                }
                set_shutdown_block(app_handle, main_hwnd, None);
                *camera = None;
                let _ = preview_tx.send(Vec::new());
                let _ = reply.send(completed);
                return LoopControl::Exit;
            }
        }
        LoopControl::Continue
    }

    pub fn run_capture_loop(
        cmd_rx: Receiver<EngineCommand>,
        preview_tx: Arc<watch::Sender<Vec<u8>>>,
        recording_flag: Arc<AtomicBool>,
        active_recording: Arc<Mutex<Option<ActiveRecordingInfo>>>,
        camera_gen: Arc<AtomicU64>,
        main_hwnd: Arc<AtomicIsize>,
        app_handle: Arc<Mutex<Option<tauri::AppHandle>>>,
    ) {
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
                if handle_command(
                    cmd,
                    &mut camera,
                    &mut recording,
                    &recording_flag,
                    &active_recording,
                    &camera_gen,
                    &main_hwnd,
                    &app_handle,
                    &preview_tx,
                ) == LoopControl::Exit
                {
                    break 'outer;
                }
            }

            if camera.is_none() {
                match cmd_rx.recv() {
                    Ok(cmd) => {
                        if handle_command(
                            cmd,
                            &mut camera,
                            &mut recording,
                            &recording_flag,
                            &active_recording,
                            &camera_gen,
                            &main_hwnd,
                            &app_handle,
                            &preview_tx,
                        ) == LoopControl::Exit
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

            if let Some(ref cam) = camera {
                match cam.source {
                    ActiveSource::Usb { ref reader, stride } => {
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
                                let mut active_stride = stride;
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
                                            stride_update = Some(s);
                                            active_stride = s;
                                        }
                                        _ => {
                                            disconnected_msg = Some(
                                                "รูปแบบภาพจากกล้อง USB เปลี่ยนกะทันหัน กรุณากด ลองใหม่ เพื่อเชื่อมต่อกล้องอีกครั้ง"
                                                    .to_string(),
                                            );
                                        }
                                    }
                                }

                                if disconnected_msg.is_none() {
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
                                                &app_handle,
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
                                                let _ = preview_tx.send(jpeg);
                                                last_preview = Instant::now();
                                            }
                                        }

                                        if let (Some(rec), Some(rel_ts)) =
                                            (recording.as_mut(), rel_ts)
                                        {
                                            let write_res = unsafe {
                                                let _ = sample.SetSampleTime(rel_ts);
                                                rec.writer.WriteSample(rec.stream_index, &sample)
                                            };
                                            if let Err(err) = write_res {
                                                note_write_error(rec, &app_handle, &err);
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
                                let rel_ts = recording.as_mut().map(|rec| {
                                    let raw_ts =
                                        (rec.started_at.elapsed().as_nanos() / 100) as i64;
                                    let rel_ts =
                                        next_monotonic_rel_ts(&mut rec.last_rel_ts, raw_ts);
                                    let stride = cam.format.width.saturating_mul(4) as i32;
                                    burn_overlay(rec, &app_handle, &mut frame, stride, rel_ts);
                                    rel_ts
                                });

                                if last_preview.elapsed() >= Duration::from_millis(66) {
                                    if let Some(jpeg) = encode_bgra_preview_jpeg(
                                        &frame,
                                        cam.format.width,
                                        cam.format.height,
                                        cam.format.width.saturating_mul(4) as i32,
                                    ) {
                                        let _ = preview_tx.send(jpeg);
                                        last_preview = Instant::now();
                                    }
                                }

                                if let (Some(rec), Some(rel_ts)) = (recording.as_mut(), rel_ts) {
                                    let dur_100ns = 10_000_000i64 / i64::from(cam.format.fps.max(1));
                                    if let Some(sample) =
                                        create_bgra_mf_sample(&frame, rel_ts, dur_100ns)
                                    {
                                        let write_res = unsafe {
                                            rec.writer.WriteSample(rec.stream_index, &sample)
                                        };
                                        if let Err(err) = write_res {
                                            note_write_error(rec, &app_handle, &err);
                                        }
                                    }
                                }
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
                if let Some(ActiveCamera {
                    source: ActiveSource::Usb { stride, .. },
                    ..
                }) = camera.as_mut()
                {
                    *stride = new_stride;
                }
            }

            if let Some(msg) = disconnected_msg {
                camera = None;
                let _ = preview_tx.send(Vec::new());
                usb_failing_since = None;
                emit_event(&app_handle, "camera-disconnected", msg);
                // Keep what was captured so far instead of leaving an open clip with no
                // camera behind it.
                auto_stop_recording(
                    &mut recording,
                    &recording_flag,
                    &active_recording,
                    &main_hwnd,
                    &app_handle,
                    "camera_disconnected",
                );
                continue;
            }

            if let Some(reason) = recording.as_mut().and_then(recording_limit_reason) {
                auto_stop_recording(
                    &mut recording,
                    &recording_flag,
                    &active_recording,
                    &main_hwnd,
                    &app_handle,
                    reason,
                );
            }
        }

        // The engine was dropped without a Shutdown command: finalize so the file stays
        // playable; startup reconciliation imports it into the database.
        if let Some(rec) = recording.take() {
            if let Err(err) = finish_sink_writer(rec) {
                tracing::warn!("finalize on capture-thread exit failed: {err}");
            }
        }
        recording_flag.store(false, Ordering::Release);
        if let Ok(mut guard) = active_recording.lock() {
            *guard = None;
        }
        set_shutdown_block(&app_handle, &main_hwnd, None);
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::*;

    pub fn run_capture_loop(
        cmd_rx: Receiver<EngineCommand>,
        _preview_tx: Arc<watch::Sender<Vec<u8>>>,
        _recording_flag: Arc<AtomicBool>,
        _active_recording: Arc<Mutex<Option<ActiveRecordingInfo>>>,
        _camera_gen: Arc<AtomicU64>,
        _main_hwnd: Arc<AtomicIsize>,
        _app_handle: Arc<Mutex<Option<tauri::AppHandle>>>,
    ) {
        while let Ok(cmd) = cmd_rx.recv() {
            match cmd {
                EngineCommand::ListCameras { reply } => {
                    let _ = reply.send(Err(
                        "Native Windows Media Foundation รองรับเฉพาะบน Windows 64-bit".to_string(),
                    ));
                }
                EngineCommand::StartCamera { reply, .. } => {
                    let _ = reply.send(Err(
                        "Native Windows Media Foundation รองรับเฉพาะบน Windows 64-bit".to_string(),
                    ));
                }
                EngineCommand::StopCamera { reply, .. } => {
                    let _ = reply.send(Ok(()));
                }
                EngineCommand::StartRecording { reply, .. } => {
                    let _ = reply.send(Err(
                        "Native Windows Media Foundation รองรับเฉพาะบน Windows 64-bit".to_string(),
                    ));
                }
                EngineCommand::StopRecording { reply } => {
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

    #[test]
    fn compute_file_sha256_matches_known_digest() {
        let path = std::env::temp_dir().join(format!("packing-cam-sha-{}.bin", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let hex = compute_file_sha256(&path).unwrap();
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_file(&path);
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
}

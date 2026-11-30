use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use tokio::sync::watch;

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
    pub created_at: String,
    pub sha256: String,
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
        reply: Sender<Result<ActualCameraFormat, String>>,
    },
    StopCamera {
        reply: Sender<Result<(), String>>,
    },
    StartRecording {
        meta: RecordingMeta,
        reply: Sender<Result<(), String>>,
    },
    StopRecording {
        reply: Sender<Result<CompletedRecording, String>>,
    },
    Shutdown {
        reply: Option<Sender<()>>,
    },
}

pub struct CameraEngine {
    tx: Mutex<Sender<EngineCommand>>,
    preview_rx: watch::Receiver<Vec<u8>>,
    recording_flag: Arc<AtomicBool>,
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
        let recording_flag = Arc::new(AtomicBool::new(false));
        let loop_flag = Arc::clone(&recording_flag);
        let app_handle = Arc::new(Mutex::new(None));
        let loop_app = Arc::clone(&app_handle);

        thread::Builder::new()
            .name("packing-cam-capture".to_string())
            .spawn(move || {
                platform::run_capture_loop(cmd_rx, preview_tx, loop_flag, loop_app);
            })
            .expect("failed to spawn camera capture thread");

        Self {
            tx: Mutex::new(cmd_tx),
            preview_rx,
            recording_flag,
            app_handle,
        }
    }

    pub fn attach_app_handle(&self, handle: tauri::AppHandle) {
        if let Ok(mut guard) = self.app_handle.lock() {
            *guard = Some(handle);
        }
    }

    pub fn shutdown(&self) {
        let _ = self.send(EngineCommand::Shutdown { reply: None });
    }

    pub fn shutdown_and_wait(&self, timeout: std::time::Duration) {
        let (tx, rx) = mpsc::channel();
        if self.send(EngineCommand::Shutdown { reply: Some(tx) }).is_ok() {
            let _ = rx.recv_timeout(timeout);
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
            .recv()
            .map_err(|_| "ไม่สามารถรับรายชื่อกล้องได้".to_string())?
    }

    pub fn start_camera(&self, config: CameraConfig) -> Result<ActualCameraFormat, String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StartCamera {
            config,
            reply: reply_tx,
        })?;
        reply_rx
            .recv()
            .map_err(|_| "ไม่สามารถรับการตอบกลับจากกล้องได้".to_string())?
    }

    pub fn stop_camera(&self) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StopCamera { reply: reply_tx })?;
        reply_rx
            .recv()
            .map_err(|_| "ไม่สามารถรับการตอบกลับจากกล้องได้".to_string())?
    }

    pub fn start_recording(&self, meta: RecordingMeta) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StartRecording {
            meta,
            reply: reply_tx,
        })?;
        reply_rx
            .recv()
            .map_err(|_| "ไม่สามารถรับการตอบกลับจากการอัดวิดีโอได้".to_string())?
    }

    pub fn stop_recording(&self) -> Result<CompletedRecording, String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.send(EngineCommand::StopRecording { reply: reply_tx })?;
        reply_rx
            .recv()
            .map_err(|_| "ไม่สามารถจบคลิปได้".to_string())?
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
    use crate::config::redact_url_credentials;
    use chrono::Utc;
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
    use tauri::Emitter;
    use windows::core::{GUID, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, RPC_E_CHANGED_MODE};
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
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_MPEG4SINK_MOOV_BEFORE_MDAT,
        MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
        MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
        MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
        MF_SOURCE_READER_FIRST_VIDEO_STREAM, MFMediaType_Video, MFSTARTUP_FULL, MF_VERSION,
    };
    use windows::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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
        explicit_top_down_stride: bool,
    }

    struct ActiveRecording {
        writer: IMFSinkWriter,
        stream_index: u32,
        meta: RecordingMeta,
        tmp_path: PathBuf,
        started_at: Instant,
        first_sample_ts: Option<i64>,
        last_rel_ts: Option<i64>,
        format: ActualCameraFormat,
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
                format: ActualCameraFormat { width, height, fps },
                explicit_top_down_stride: true,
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
            if selected.is_none() {
                selected = slice.first().and_then(|x| x.as_ref());
            }

            let source: IMFMediaSource = selected
                .ok_or_else(|| "ไม่พบกล้องที่เลือก".to_string())?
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

            let requested_type = MFCreateMediaType().map_err(|e| e.to_string())?;
            requested_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| e.to_string())?;
            requested_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(|e| e.to_string())?;
            if config.width > 0 && config.height > 0 {
                let packed = ((config.width as u64) << 32) | (config.height as u64);
                let _ = requested_type.SetUINT64(&MF_MT_FRAME_SIZE, packed);
            }
            if config.fps > 0 {
                let packed_fps = ((config.fps as u64) << 32) | 1u64;
                let _ = requested_type.SetUINT64(&MF_MT_FRAME_RATE, packed_fps);
            }

            reader
                .SetCurrentMediaType(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    None,
                    &requested_type,
                )
                .map_err(|e| format!("ตั้งค่ารูปแบบวิดีโอกล้องไม่สำเร็จ: {e}"))?;

            let actual = reader
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
                .map_err(|e| e.to_string())?;

            let frame_size = actual
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .unwrap_or((((config.width.max(1280)) as u64) << 32) | (config.height.max(720)) as u64);
            let raw_width = (frame_size >> 32) as u32;
            let raw_height = (frame_size & 0xFFFF_FFFF) as u32;
            let width = if (160..=4096).contains(&raw_width) {
                raw_width
            } else {
                1280
            };
            let height = if (120..=2160).contains(&raw_height) {
                raw_height
            } else {
                720
            };

            let frame_rate = actual
                .GetUINT64(&MF_MT_FRAME_RATE)
                .unwrap_or((((config.fps.max(30)) as u64) << 32) | 1u64);
            let num = (frame_rate >> 32) as u32;
            let den = ((frame_rate & 0xFFFF_FFFF) as u32).max(1);
            let fps = (num / den).max(1);

            let stride = actual
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or_else(|_| width.saturating_mul(4) as i32);

            Ok(ActiveCamera {
                source: ActiveSource::Usb { reader, stride },
                format: ActualCameraFormat { width, height, fps },
                explicit_top_down_stride: false,
            })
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
        explicit_top_down_stride: bool,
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
            MFCreateAttributes(&mut attrs, 2).map_err(|e| e.to_string())?;
            let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned None".to_string())?;
            let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
            let _ = attrs.SetUINT32(&MF_MPEG4SINK_MOOV_BEFORE_MDAT, 1);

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
            if explicit_top_down_stride {
                in_type
                    .SetUINT32(&MF_MT_DEFAULT_STRIDE, format.width.saturating_mul(4))
                    .map_err(|e| e.to_string())?;
            }

            writer
                .SetInputMediaType(stream_index, &in_type, None)
                .map_err(|e| format!("ตั้งค่า RGB32 input ไม่สำเร็จ: {e}"))?;

            writer
                .BeginWriting()
                .map_err(|e| format!("เริ่มบันทึก MP4 ไม่สำเร็จ: {e}"))?;

            tmp_guard.disarm();

            Ok(ActiveRecording {
                writer,
                stream_index,
                meta,
                tmp_path,
                started_at: Instant::now(),
                first_sample_ts: None,
                last_rel_ts: None,
                format: format.clone(),
            })
        }
    }

    fn finish_sink_writer(rec: ActiveRecording) -> Result<CompletedRecording, String> {
        let duration_ms = rec.started_at.elapsed().as_millis() as u64;
        let finalize_res = unsafe { rec.writer.Finalize() };
        drop(rec.writer);
        if let Err(e) = finalize_res {
            let _ = fs::remove_file(&rec.tmp_path);
            return Err(format!("ปิดไฟล์ MP4 ไม่สำเร็จ: {e}"));
        }

        if let Err(err) = fs::rename(&rec.tmp_path, &rec.meta.final_path) {
            let _ = fs::remove_file(&rec.tmp_path);
            return Err(format!("ย้ายไฟล์ MP4 ไปปลายทางไม่สำเร็จ: {err}"));
        }

        let bytes = fs::metadata(&rec.meta.final_path)
            .map_err(|e| format!("อ่านขนาดไฟล์ MP4 ไม่สำเร็จ: {e}"))?
            .len();
        let sha256 = compute_file_sha256(&rec.meta.final_path)?;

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
            created_at: Utc::now().to_rfc3339(),
            sha256,
        })
    }

    fn encode_bgra_preview_jpeg(
        slice: &[u8],
        width: u32,
        height: u32,
        stride: i32,
    ) -> Option<Vec<u8>> {
        if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32 {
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

        let rgb_len = (width as usize).checked_mul(height as usize)?.checked_mul(3)?;
        let mut rgb = Vec::with_capacity(rgb_len);
        let bottom_up = stride < 0;
        for y in 0..(height as usize) {
            let src_y = if bottom_up {
                (height as usize) - 1 - y
            } else {
                y
            };
            let start = src_y.checked_mul(row_bytes)?;
            let end = start.checked_add(row_width_bytes)?;
            let row = slice.get(start..end)?;
            for px in row.as_chunks::<4>().0 {
                rgb.push(px[2]); // R
                rgb.push(px[1]); // G
                rgb.push(px[0]); // B
            }
        }

        let mut out = Vec::new();
        let encoder = jpeg_encoder::Encoder::new(&mut out, 70);
        encoder
            .encode(&rgb, width as u16, height as u16, jpeg_encoder::ColorType::Rgb)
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

    pub fn run_capture_loop(
        cmd_rx: Receiver<EngineCommand>,
        preview_tx: watch::Sender<Vec<u8>>,
        recording_flag: Arc<AtomicBool>,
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

        'outer: loop {
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    EngineCommand::ListCameras { reply } => {
                        let _ = reply.send(list_cameras_on_thread());
                    }
                    EngineCommand::StartCamera { config, reply } => {
                        if recording.is_some() {
                            let _ = reply.send(Err(
                                "กรุณาจบคลิปก่อนเปลี่ยนกล้องหรือความละเอียด".to_string(),
                            ));
                            continue;
                        }
                        camera = None;
                        match open_camera(&config) {
                            Ok(cam) => {
                                let fmt = cam.format.clone();
                                camera = Some(cam);
                                let _ = reply.send(Ok(fmt));
                            }
                            Err(err) => {
                                let _ = reply.send(Err(err));
                            }
                        }
                    }
                    EngineCommand::StopCamera { reply } => {
                        if recording.is_some() {
                            let _ = reply.send(Err("กรุณาจบคลิปก่อนปิดกล้อง".to_string()));
                            continue;
                        }
                        camera = None;
                        let _ = reply.send(Ok(()));
                    }
                    EngineCommand::StartRecording { meta, reply } => {
                        if recording.is_some() {
                            let _ = reply.send(Err("กำลังอัดวิดีโออยู่แล้ว".to_string()));
                            continue;
                        }
                        let Some(ref cam) = camera else {
                            let _ = reply.send(Err("กล้องยังไม่พร้อม".to_string()));
                            continue;
                        };
                        match begin_sink_writer(meta, &cam.format, cam.explicit_top_down_stride) {
                            Ok(rec) => {
                                recording = Some(rec);
                                recording_flag.store(true, Ordering::Release);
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
                            continue;
                        };
                        recording_flag.store(false, Ordering::Release);
                        let _ = reply.send(finish_sink_writer(rec));
                    }
                    EngineCommand::Shutdown { reply } => {
                        drop(camera.take());
                        drop(recording.take());
                        recording_flag.store(false, Ordering::Release);
                        if let Some(tx) = reply {
                            let _ = tx.send(());
                        }
                        break 'outer;
                    }
                }
            }

            let mut cctv_disconnected_msg: Option<String> = None;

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

                        if let Ok(()) = read_res {
                            if let Some(sample) = sample {
                                if last_preview.elapsed() >= Duration::from_millis(66) {
                                    if let Some(jpeg) = encode_sample_preview_jpeg(
                                        &sample,
                                        cam.format.width,
                                        cam.format.height,
                                        stride,
                                    ) {
                                        let _ = preview_tx.send(jpeg);
                                        last_preview = Instant::now();
                                    }
                                }

                                if let Some(ref mut rec) = recording {
                                    let base = *rec.first_sample_ts.get_or_insert(timestamp);
                                    let rel_ts = next_monotonic_rel_ts(
                                        &mut rec.last_rel_ts,
                                        timestamp - base,
                                    );
                                    unsafe {
                                        let _ = sample.SetSampleTime(rel_ts);
                                        if let Err(err) =
                                            rec.writer.WriteSample(rec.stream_index, &sample)
                                        {
                                            tracing::warn!("WriteSample error: {err}");
                                        }
                                    }
                                }
                            }
                        } else {
                            thread::sleep(Duration::from_millis(10));
                        }
                    }
                    ActiveSource::Cctv(ref cctv) => {
                        match cctv.frame_rx.recv_timeout(Duration::from_millis(15)) {
                            Ok(frame) => {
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

                                if let Some(ref mut rec) = recording {
                                    let raw_ts = (rec.started_at.elapsed().as_nanos() / 100) as i64;
                                    let rel_ts =
                                        next_monotonic_rel_ts(&mut rec.last_rel_ts, raw_ts);
                                    let dur_100ns = 10_000_000i64 / i64::from(cam.format.fps.max(1));
                                    if let Some(sample) =
                                        create_bgra_mf_sample(&frame, rel_ts, dur_100ns)
                                    {
                                        unsafe {
                                            if let Err(err) =
                                                rec.writer.WriteSample(rec.stream_index, &sample)
                                            {
                                                tracing::warn!("CCTV WriteSample error: {err}");
                                            }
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
                                let msg = if detail.is_empty() {
                                    "สัญญาณกล้อง CCTV ขาดการเชื่อมต่อ กรุณาตรวจสอบเครือข่ายและกดเชื่อมต่อใหม่".to_string()
                                } else {
                                    format!("สัญญาณกล้อง CCTV ขาดการเชื่อมต่อ: {detail}")
                                };
                                cctv_disconnected_msg = Some(msg);
                            }
                        }
                    }
                }
                if let Some(msg) = cctv_disconnected_msg {
                    camera = None;
                    if let Ok(guard) = app_handle.lock() {
                        if let Some(ref handle) = *guard {
                            let _ = handle.emit("camera-disconnected", msg);
                        }
                    }
                }
            } else {
                match cmd_rx.recv() {
                    Ok(cmd) => match cmd {
                        EngineCommand::ListCameras { reply } => {
                            let _ = reply.send(list_cameras_on_thread());
                        }
                        EngineCommand::StartCamera { config, reply } => match open_camera(&config) {
                            Ok(cam) => {
                                let fmt = cam.format.clone();
                                camera = Some(cam);
                                let _ = reply.send(Ok(fmt));
                            }
                            Err(err) => {
                                let _ = reply.send(Err(err));
                            }
                        },
                        EngineCommand::StopCamera { reply } => {
                            let _ = reply.send(Ok(()));
                        }
                        EngineCommand::StartRecording { reply, .. } => {
                            let _ = reply.send(Err("กล้องยังไม่พร้อม".to_string()));
                        }
                        EngineCommand::StopRecording { reply } => {
                            let Some(rec) = recording.take() else {
                                let _ = reply.send(Err("ยังไม่ได้เริ่มอัดวิดีโอ".to_string()));
                                continue;
                            };
                            recording_flag.store(false, Ordering::Release);
                            let _ = reply.send(finish_sink_writer(rec));
                        }
                        EngineCommand::Shutdown { reply } => {
                            drop(recording.take());
                            recording_flag.store(false, Ordering::Release);
                            if let Some(tx) = reply {
                                let _ = tx.send(());
                            }
                            break 'outer;
                        }
                    },
                    Err(_) => break,
                }
            }
        }
        recording_flag.store(false, Ordering::Release);
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::*;

    pub fn run_capture_loop(
        cmd_rx: Receiver<EngineCommand>,
        _preview_tx: watch::Sender<Vec<u8>>,
        _recording_flag: Arc<AtomicBool>,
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
                EngineCommand::StopCamera { reply } => {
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
                    if let Some(tx) = reply {
                        let _ = tx.send(());
                    }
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
}

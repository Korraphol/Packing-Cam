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
    pub device_id: String,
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
}

pub struct CameraEngine {
    tx: Mutex<Sender<EngineCommand>>,
    preview_rx: watch::Receiver<Vec<u8>>,
    recording_flag: Arc<AtomicBool>,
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

        thread::Builder::new()
            .name("packing-cam-capture".to_string())
            .spawn(move || {
                platform::run_capture_loop(cmd_rx, preview_tx, loop_flag);
            })
            .expect("failed to spawn camera capture thread");

        Self {
            tx: Mutex::new(cmd_tx),
            preview_rx,
            recording_flag,
        }
    }

    pub fn preview_receiver(&self) -> watch::Receiver<Vec<u8>> {
        self.preview_rx.clone()
    }

    pub fn is_recording(&self) -> bool {
        self.recording_flag.load(Ordering::Acquire)
    }

    pub fn list_cameras(&self) -> Result<Vec<CameraDevice>, String> {
        platform::list_cameras()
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
    use chrono::Utc;
    use std::ffi::c_void;
    use std::fs;
    use std::os::windows::ffi::OsStrExt;
    use std::time::{Duration, Instant};
    use windows::core::{GUID, PCWSTR};
    use windows::Win32::Media::MediaFoundation::{
        IMFActivate, IMFAttributes, IMFMediaBuffer, IMFMediaSource, IMFSample, IMFSinkWriter,
        IMFSourceReader, MFCreateAttributes, MFCreateMediaType, MFCreateSinkWriterFromURL,
        MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFShutdown, MFStartup,
        MFVideoFormat_H264, MFVideoFormat_RGB32, MFVideoInterlace_Progressive,
        MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_MPEG4SINK_MOOV_BEFORE_MDAT,
        MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
        MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
        MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
        MF_SOURCE_READER_FIRST_VIDEO_STREAM, MFMediaType_Video, MFSTARTUP_FULL, MF_VERSION,
    };
    use windows::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED,
    };

    struct ComGuard;
    impl ComGuard {
        fn init() -> Result<Self, String> {
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED)
                    .ok()
                    .map_err(|e| format!("CoInitializeEx failed: {e}"))?;
                if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                    CoUninitialize();
                    return Err(format!("MFStartup failed: {e}"));
                }
            }
            Ok(Self)
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = MFShutdown();
                CoUninitialize();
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

    struct ActiveCamera {
        reader: IMFSourceReader,
        format: ActualCameraFormat,
        stride: i32,
    }

    struct ActiveRecording {
        writer: IMFSinkWriter,
        stream_index: u32,
        meta: RecordingMeta,
        tmp_path: PathBuf,
        started_at: Instant,
        first_sample_ts: Option<i64>,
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

    pub fn list_cameras() -> Result<Vec<CameraDevice>, String> {
        let _guard = ComGuard::init()?;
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

    fn open_camera(config: &CameraConfig) -> Result<ActiveCamera, String> {
        unsafe {
            let arr = enum_video_devices()?;
            let slice = arr.slice();
            if slice.is_empty() {
                return Err("ไม่พบกล้องที่เชื่อมต่ออยู่".to_string());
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
            let width = (frame_size >> 32) as u32;
            let height = (frame_size & 0xFFFF_FFFF) as u32;

            let frame_rate = actual
                .GetUINT64(&MF_MT_FRAME_RATE)
                .unwrap_or((((config.fps.max(30)) as u64) << 32) | 1u64);
            let num = (frame_rate >> 32) as u32;
            let den = ((frame_rate & 0xFFFF_FFFF) as u32).max(1);
            let fps = (num / den).max(1);

            let stride = actual
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or((width * 4) as i32);

            Ok(ActiveCamera {
                reader,
                format: ActualCameraFormat { width, height, fps },
                stride,
            })
        }
    }

    fn begin_sink_writer(
        meta: RecordingMeta,
        format: &ActualCameraFormat,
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

    fn encode_preview_jpeg(sample: &IMFSample, width: u32, height: u32, stride: i32) -> Option<Vec<u8>> {
        if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32 {
            return None;
        }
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
    }

    pub fn run_capture_loop(
        cmd_rx: Receiver<EngineCommand>,
        preview_tx: watch::Sender<Vec<u8>>,
        recording_flag: Arc<AtomicBool>,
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

        loop {
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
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
                        match begin_sink_writer(meta, &cam.format) {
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
                }
            }

            if let Some(ref cam) = camera {
                let mut stream_idx = 0u32;
                let mut flags = 0u32;
                let mut timestamp = 0i64;
                let mut sample: Option<IMFSample> = None;

                let read_res = unsafe {
                    cam.reader.ReadSample(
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
                            if let Some(jpeg) = encode_preview_jpeg(
                                &sample,
                                cam.format.width,
                                cam.format.height,
                                cam.stride,
                            ) {
                                let _ = preview_tx.send(jpeg);
                                last_preview = Instant::now();
                            }
                        }

                        if let Some(ref mut rec) = recording {
                            let base = *rec.first_sample_ts.get_or_insert(timestamp);
                            let rel_ts = (timestamp - base).max(0);
                            unsafe {
                                let _ = sample.SetSampleTime(rel_ts);
                                if let Err(err) = rec.writer.WriteSample(rec.stream_index, &sample) {
                                    tracing::warn!("WriteSample error: {err}");
                                }
                            }
                        }
                    }
                } else {
                    thread::sleep(Duration::from_millis(10));
                }
            } else {
                match cmd_rx.recv() {
                    Ok(cmd) => match cmd {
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
                            let _ = reply.send(Err("ยังไม่ได้เริ่มอัดวิดีโอ".to_string()));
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

    pub fn list_cameras() -> Result<Vec<CameraDevice>, String> {
        Err("Native Windows Media Foundation รองรับเฉพาะบน Windows 64-bit".to_string())
    }

    pub fn run_capture_loop(
        cmd_rx: Receiver<EngineCommand>,
        _preview_tx: watch::Sender<Vec<u8>>,
        _recording_flag: Arc<AtomicBool>,
    ) {
        while let Ok(cmd) = cmd_rx.recv() {
            match cmd {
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

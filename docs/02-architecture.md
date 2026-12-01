# 02 — Architecture

## ภาพรวม

```text
Tauri Window "main"
 ├── WebView "main" [React 19 + Vite 7]
 │     │  (@tauri-apps/api invoke, withGlobalTauri=false, Strict CSP, frame-src 'none')
 │     ├── Tauri IPC (AppManifest allowlist, capability เฉพาะ webview "main") ──▶ Rust Commands [src-tauri/src/commands.rs]
 │     │                                       (ทุก command เป็น async; งานบล็อกรันใน spawn_blocking)
 │     │                                       ├── CameraEngine thread (Windows Media Foundation IMFSinkWriter)
 │     │                                       ├── SQLite DB (schema v2: signed records + audit_log)
 │     │                                       ├── Retention task (ทุก 6 ชม., spawn_blocking)
 │     │                                       └── Background import (legacy sidecar + reconcile ไฟล์ที่ไม่อยู่ใน DB)
 │     └── HTTP Range 206 (127.0.0.1 + Host + token) ──▶ Local Media Server [axum]
 └── Child WebView "work-site" (ฝังในหน้าต่างหลัก, HTTPS allowlist, ไม่มี IPC capability)
```

## โครงสร้างหลัก

- **WebView `main`:** React UI ภายใต้ Strict CSP, `is_allowed_main_navigation` (เฉพาะ origin ของแอป), `on_new_window(Deny)`, `on_permission_request(Deny)`, `on_download(deny)`, ปิด `F5`/`Ctrl+R`/`Cmd+R` และ context menu ใน release build, กันปิดหน้าต่าง (`CloseRequested` + `beforeunload`) ขณะกำลังบันทึกคลิป, และใช้ state machine `src/lib/scanMachine.js` (`idle`/`starting`/`recording`/`stopping`) sync กับ `activeRecording` จาก `get_runtime_info` เพื่อกันสแกนซ้อน คิวสแกนระหว่างบันทึกไฟล์ และกันยิงซ้ำภายใน 1.5 วินาที
  - **Layout:** nav rail (สถานี / คลิป / ตั้งค่า) + status bar; หน้า "สถานี" ถูก mount ค้างไว้ (ซ่อนด้วย `hidden`) เพื่อให้ `BrowserPanel` ส่ง `visible: false` ให้ `work-site` ทุกครั้งที่ออกจากหน้า/เปิด modal และไม่ทิ้ง native webview ลอยทับหน้าอื่น; ภาพ preview MJPEG ถูก mount เฉพาะหน้าที่มองเห็น และถอด `src` เมื่อ unmount เพื่อคืน slot (`MAX_MJPEG_STREAMS`) ของ media server
  - **ธีม:** `src/hooks/useTheme.js` + `src/lib/theme.js` — ค่า `system`/`light`/`dark` เก็บใน `localStorage` (`packing-cam.theme`), ตั้ง `html[data-theme]` ให้ CSS tokens ใน `styles.css` และเรียก `getCurrentWindow().setTheme()` (permission `core:window:allow-set-theme` ใน `capabilities/default.json`) ให้ title bar ของ Windows ตรงกับธีม (`null` = ตามระบบ)
- **Child WebView `work-site`:** สร้าง/ซ่อน/ปรับขนาดผ่าน `sync_work_webview` (serialize ด้วย `work_webview_lock`) ให้ซ้อนตรงพื้นที่ `.browser-frame` ของ UI หลัก — เปิดได้เฉพาะ `https://` ตาม `allowed_work_hosts` (ห้าม userinfo/IP/localhost), popup ถูก navigate ในตัวเองแล้ว `Deny`, ปฏิเสธ permission และ download ทั้งหมด และไม่ถูกผูก capability ใด ๆ (`capabilities/default.json` ใช้ `"local": true`, `"webviews": ["main"]`)
- **CameraEngine:** single-instance guard (`Local\PackingCam_SingleInstance_v1` บน Windows) และ thread เดียวที่ถือ COM/MF ทั้งหมด (ห่อด้วย `catch_unwind` + `std::panic::set_hook`), รับคำสั่งผ่าน channel พร้อม timeout (`20s` คำสั่งกล้อง, `60s` `stop_recording`) และ `cameraGen` กัน stop เก่าตีกับ start ใหม่ — เลือกโหมดกล้อง USB จาก `GetNativeMediaType` + fallback, ส่ง `input_stride` ให้ `IMFSinkWriter`, ถอด `MF_MPEG4SINK_MOOV_BEFORE_MDAT`, เปิด `ShutdownBlockReasonCreate`/`Destroy` ขณะอัด, ตรวจจับกล้อง USB/CCTV หลุดแล้วส่ง `camera-disconnected` (UI มีปุ่มเชื่อมต่อใหม่ + auto-reconnect), จบคลิปอัตโนมัติเมื่อถึง `max_recording_minutes`, พื้นที่ดิสก์ < 200 MB หรือกล้องหลุด (`recording-auto-stopped`), และล้าง preview frame เมื่อปิดกล้อง
- **Frame overlay (`overlay.rs`):** ระหว่างอัด ทุกเฟรม (USB: แก้ใน `IMFSample` buffer ตาม `MF_MT_DEFAULT_STRIDE` รวมถึงแบบ bottom-up; CCTV: แก้ใน BGRA frame จาก FFmpeg) ถูกวาดกล่องทึบ + ข้อความสีขาวก่อนส่งเข้า preview และ `WriteSample` — บรรทัด ASCII (เลขออเดอร์, เวลา) ใช้ฟอนต์ bitmap 5×7 ที่ฝังในโปรแกรม ไม่พึ่งฟอนต์ในเครื่อง; บรรทัดที่มีอักษรไทย (เช่นชื่อ operator) ใช้ GDI + ฟอนต์ Tahoma และ fallback เป็น `?` ถ้า GDI ล้มเหลว; เวลาในภาพ = `created_at` + sample time ของเฟรม (เวลาท้องถิ่นพร้อม offset); ขนาดตัวอักษรปรับตามความละเอียด (720p = 3×, 1080p = 4×, 4K = 9×) และย่อให้บรรทัดออเดอร์/เวลาไม่ล้นจอ; ถ้าวาดไม่สำเร็จ เฟรมยังถูกบันทึกและแจ้ง `recording-warning` หนึ่งครั้งต่อคลิป
- **Storage & Integrity:**
  - เขียนลง `.pcam-<stem>.tmp.mp4` แล้ว `Finalize` + rename แบบ retry (สูงสุด ~2 วินาที) — **ไม่ลบไฟล์ที่บันทึกแล้วไม่ว่ากรณีใด**: Finalize ไม่สำเร็จ → ย้ายไป `<video_dir>/recovered/*.incomplete.mp4`; rename ไม่สำเร็จ → คงไฟล์ไว้ และ retention จะย้าย temp ที่ค้างเกิน 1 ชม. (รวมถึงโฟลเดอร์ `base_dir` เดิมที่เคยบันทึก) ไป `recovered/*.partial.mp4`
  - ปิดแอปหรือ Windows ปิดเครื่องระหว่างอัด → `RunEvent::Exit` สั่ง Finalize + บันทึก DB; ไฟล์ใน `YYYY-MM_<MonthName>/YYYY-MM-DD` (และโครงสร้างเดิม `YYYY/MM/DD`) ที่ไม่มีใน DB จะถูก reconcile เข้า DB ตอนเปิดแอปครั้งถัดไป (แจ้ง UI ผ่าน `videos-imported`) และ `list_video_dates` สรุปจำนวน/ขนาดคลิปรายเดือนและรายวันสำหรับปฏิทินในหน้าประวัติ
  - ทุก record มี `record_mac` (HMAC-SHA256, กุญแจ 32 ไบต์เข้ารหัสด้วย DPAPI ที่ `%LOCALAPPDATA%\PackingCam\PackingCam\data\record-key.bin`) และทุกการบันทึก/ปักหมุด/เลิกปักหมุด/ส่งออก/ลบ/นำเข้า ถูกเขียนลง `audit_log` แบบ hash chain ด้วย `TransactionBehavior::Immediate` — ตรวจได้ด้วย `verify_video_integrity` และ `verify_audit_log`
  - ข้อจำกัด: กระบวนการที่รันด้วยบัญชี Windows เดียวกันยังถอด DPAPI ได้ จึงตรวจจับการแก้ไฟล์/ฐานข้อมูล "นอกโปรแกรม" ได้ แต่ไม่ใช่หลักฐานที่ปลอมไม่ได้ 100% — ต้องมี anchor นอกเครื่อง (ดู `L4` ใน `TODO.md`)
- **Local Media Server:** ฟังบน `127.0.0.1:0`, ตรวจ `Host` header, เปรียบเทียบ token แบบ constant-time, จำกัด MJPEG preview พร้อมกันสูงสุด 4 streams (preview ถูกย่อเหลือกว้างไม่เกิน 960 px) และตรวจสิทธิ์ไฟล์จาก SQLite + `resolve_safe_video_path` พร้อม Range `206` (clamp `end` ตาม RFC 9110)
- **Logging:** release build เขียน log ลง `%LOCALAPPDATA%\PackingCam\PackingCam\data\logs\packing-cam.log` ผ่าน `RotatingLogWriter` (หมุนไฟล์ระหว่างรันที่ 5 MB เก็บ 1 ไฟล์สำรอง); เปิดแอปไม่สำเร็จจะแสดงกล่องข้อความแทนการปิดตัวเงียบ ๆ
- **In-App Updater (`updater.rs`):** ตรวจสอบ release บน GitHub (ค่าเริ่มต้น `Korraphol/Packing-Cam` หรือปรับ `updateRepo` ได้, ข้าม draft/prerelease/tag ที่ไม่ใช่ semver), บังคับ HTTPS + allowlist โฮสต์ (`api.github.com`, `github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`), รองรับ optional GitHub Token ที่เข้ารหัสด้วย DPAPI ใน `update-token.bin` (หรือ `PACKING_CAM_UPDATE_TOKEN`) สำหรับ Private Repository โดยดึง asset ผ่าน API endpoint, ดาวน์โหลด `SHA256SUMS.txt` และตัวติดตั้ง `.exe`/`.msi` ลง `%LOCALAPPDATA%\PackingCam\PackingCam\data\updates\` แบบ non-blocking async I/O (`tokio::fs`) พร้อมตรวจ SHA-256 แบบ constant-time, บันทึก audit `app_update`, ปิดกล้องและ `work-site` webview, แล้วเรียกตัวติดตั้งด้วย `/P /UPDATE /R` (NSIS) หรือ `/i <path> /passive` (MSI) ผ่าน `ShellExecuteExW` (รองรับ UAC fallback) ก่อนปิดโปรแกรมอย่างปลอดภัย

## ความปลอดภัยสำคัญ

- `validate_video_dir` และ `validate_db_file` ปฏิเสธ relative paths, UNC paths, drive roots, `..`, trailing dot/space, 8.3 short names และโฟลเดอร์ระบบที่ canonicalize ancestor แล้ว (แยกรายการ prefix ตาม OS) และ file dialog ใช้ `rfd::set_parent` ผูกกับหน้าต่างหลัก
- `retention.rs` ตรวจสถานะ `pin` ล่าสุดใน `audit_log` ก่อนลบ, ลบไฟล์ก่อนแล้วจึงลบแถวใน DB (ไฟล์ถูกล็อกหรือไดรฟ์ไม่ได้เสียบ → เก็บแถวไว้ลองใหม่รอบถัดไป), ลบโฟลเดอร์ `YYYY/MM/DD` ที่ว่าง, รองรับ opt-in `cleanup_for_low_disk` เมื่อพื้นที่ว่างต่ำกว่าเกณฑ์, ตรวจ canonical containment และไม่ตาม symlinks
- `import_legacy_sidecars` / `reconcile_untracked_videos` ตรวจ containment, ไม่ตาม symlinks, จำกัดขนาด JSON (`<= 64 KB`), ข้ามไฟล์ที่เพิ่งแก้ไข (< 2 นาที) และคำนวณ SHA-256 ใหม่เสมอ
- `AppConfig::load_from_paths` ใช้ `#[serde(default)]` รายฟิลด์ และสำรองไฟล์เสียเป็น `config.json.bad` พร้อม log แทนการรีเซ็ตเงียบ; `AppConfig::save()` เขียนแบบ atomic (`tmp + sync_all + rename`) พร้อมเก็บ `work_url`, `allowed_work_hosts`, `retention_days`, `max_recording_minutes` และ `auto_cleanup_min_free_gb` ใน `config.json`

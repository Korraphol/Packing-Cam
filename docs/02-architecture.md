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

- **WebView `main`:** React UI ภายใต้ Strict CSP, `is_allowed_main_navigation` (เฉพาะ origin ของแอป), `on_new_window(Deny)`, `on_permission_request(Deny)`, `on_download(deny)` และกันปิดหน้าต่าง (`CloseRequested`) ขณะกำลังบันทึกคลิป
- **Child WebView `work-site`:** สร้าง/ซ่อน/ปรับขนาดผ่าน `sync_work_webview` ให้ซ้อนตรงพื้นที่ `.browser-frame` ของ UI หลัก — เปิดได้เฉพาะ `https://` ตาม `allowed_work_hosts` (ห้าม userinfo/IP/localhost), popup ถูก navigate ในตัวเองแล้ว `Deny`, ปฏิเสธ permission และ download ทั้งหมด และไม่ถูกผูก capability ใด ๆ (`capabilities/default.json` ใช้ `"local": true`, `"webviews": ["main"]`)
- **CameraEngine:** thread เดียวที่ถือ COM/MF ทั้งหมด รับคำสั่งผ่าน channel — ตรวจจับกล้อง USB หลุด (`ReadSample` flags/HRESULT) และ CCTV หลุด แล้วส่ง `camera-disconnected`, จบคลิปอัตโนมัติเมื่อถึง `max_recording_minutes`, พื้นที่ดิสก์ < 200 MB หรือกล้องหลุด (`recording-auto-stopped`), และแจ้ง `recording-warning` เมื่อ encoder ปฏิเสธเฟรม
- **Frame overlay (`overlay.rs`):** ระหว่างอัด ทุกเฟรม (USB: แก้ใน `IMFSample` buffer ตาม `MF_MT_DEFAULT_STRIDE` รวมถึงแบบ bottom-up; CCTV: แก้ใน BGRA frame จาก FFmpeg) ถูกวาดกล่องทึบ + ข้อความสีขาวก่อนส่งเข้า preview และ `WriteSample` — บรรทัด ASCII (เลขออเดอร์, เวลา) ใช้ฟอนต์ bitmap 5×7 ที่ฝังในโปรแกรม ไม่พึ่งฟอนต์ในเครื่อง; บรรทัดที่มีอักษรไทย (เช่นชื่อ operator) ใช้ GDI + ฟอนต์ Tahoma และ fallback เป็น `?` ถ้า GDI ล้มเหลว; เวลาในภาพ = `created_at` + sample time ของเฟรม (เวลาท้องถิ่นพร้อม offset); ขนาดตัวอักษรปรับตามความละเอียด (720p = 3×, 1080p = 4×, 4K = 9×) และย่อให้บรรทัดออเดอร์/เวลาไม่ล้นจอ; ถ้าวาดไม่สำเร็จ เฟรมยังถูกบันทึกและแจ้ง `recording-warning` หนึ่งครั้งต่อคลิป
- **Storage & Integrity:**
  - เขียนลง `.pcam-<stem>.tmp.mp4` แล้ว `Finalize` + rename แบบ retry (สูงสุด ~2 วินาที) — **ไม่ลบไฟล์ที่บันทึกแล้วไม่ว่ากรณีใด**: Finalize ไม่สำเร็จ → ย้ายไป `<video_dir>/recovered/*.incomplete.mp4`; rename ไม่สำเร็จ → คงไฟล์ไว้ และ retention จะย้าย temp ที่ค้างเกิน 1 ชม. ไป `recovered/*.partial.mp4`
  - ปิดแอปหรือ Windows ปิดเครื่องระหว่างอัด → `RunEvent::Exit` สั่ง Finalize + บันทึก DB; ไฟล์ใน `YYYY/MM/DD` ที่ไม่มีใน DB จะถูก reconcile เข้า DB ตอนเปิดแอปครั้งถัดไป
  - ทุก record มี `record_mac` (HMAC-SHA256, กุญแจ 32 ไบต์เข้ารหัสด้วย DPAPI ที่ `%LOCALAPPDATA%\PackingCam\PackingCam\data\record-key.bin`) และทุกการบันทึก/ปักหมุด/เลิกปักหมุด/ส่งออก/ลบ/นำเข้า ถูกเขียนลง `audit_log` แบบ hash chain — ตรวจได้ด้วย `verify_video_integrity` และ `verify_audit_log`
  - ข้อจำกัด: กระบวนการที่รันด้วยบัญชี Windows เดียวกันยังถอด DPAPI ได้ จึงตรวจจับการแก้ไฟล์/ฐานข้อมูล "นอกโปรแกรม" ได้ แต่ไม่ใช่หลักฐานที่ปลอมไม่ได้ 100% — ต้องมี anchor นอกเครื่อง (ดู `L4` ใน `TODO.md`)
- **Local Media Server:** ฟังบน `127.0.0.1:0`, ตรวจ `Host` header, เปรียบเทียบ token แบบ constant-time, จำกัด MJPEG preview พร้อมกันสูงสุด 4 streams (preview ถูกย่อเหลือกว้างไม่เกิน 960 px) และตรวจสิทธิ์ไฟล์จาก SQLite + `resolve_safe_video_path`
- **Logging:** release build เขียน log ลง `%LOCALAPPDATA%\PackingCam\PackingCam\data\logs\packing-cam.log` (หมุนไฟล์ที่ 5 MB เก็บ 1 ไฟล์สำรอง); เปิดแอปไม่สำเร็จจะแสดงกล่องข้อความแทนการปิดตัวเงียบ ๆ

## ความปลอดภัยสำคัญ

- `validate_video_dir` และ `validate_db_file` ปฏิเสธ relative paths, UNC paths, drive roots, `..`, trailing dot/space, 8.3 short names และโฟลเดอร์ระบบที่ canonicalize ancestor แล้ว
- `retention.rs` ลบไฟล์ก่อนแล้วจึงลบแถวใน DB (ไฟล์ถูกล็อกหรือไดรฟ์ไม่ได้เสียบ → เก็บแถวไว้ลองใหม่รอบถัดไป), ตรวจ canonical containment และไม่ตาม symlinks
- `import_legacy_sidecars` / `reconcile_untracked_videos` ตรวจ containment, ไม่ตาม symlinks, จำกัดขนาด JSON (`<= 64 KB`), ข้ามไฟล์ที่เพิ่งแก้ไข (< 2 นาที) และคำนวณ SHA-256 ใหม่เสมอ
- `AppConfig::save()` เขียนแบบ atomic (`tmp + sync_all + rename`) พร้อมเก็บ `work_url`, `allowed_work_hosts` และ `max_recording_minutes` ใน `config.json`

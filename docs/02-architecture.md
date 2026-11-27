# 02 — Architecture

## ภาพรวม

```text
Tauri WebView2 [React 19 + Vite 7]
   │  (@tauri-apps/api invoke, withGlobalTauri=false, Strict CSP)
   ├── Tauri IPC (AppManifest allowlist) ──▶ Rust Commands [src-tauri/src/commands.rs]
   │                                            ├── CameraEngine (Windows Media Foundation IMFSinkWriter)
   │                                            ├── SQLite DB (packing-cam.db + SHA-256)
   │                                            ├── Retention Cleanup Task (ทุก 6 ชม.)
   │                                            └── work-site WebViewWindow (HTTPS-only, zero capabilities)
   └── HTTP Range 206 (127.0.0.1 + token) ──▶ Local Media Server [axum]
```

## โครงสร้างหลัก

- **`main` WebViewWindow:** แสดง React UI ภายใต้ Strict CSP และ `on_navigation` guard; สื่อสารกับ Rust ผ่าน Tauri IPC โดยต้องมีสิทธิ์ใน `build.rs` (`AppManifest`) และ `capabilities/default.json`
- **`work-site` WebViewWindow:** หน้าต่างแยกสำหรับเปิดเว็บงาน (`https://` เท่านั้น) ที่ไม่ถูกผูก capability ใด ๆ ทำให้ remote page ไม่สามารถเรียก Tauri IPC ได้ และ cookie ของ EFLOW ทำงานแบบ first-party โดยไม่ต้องใช้ reverse proxy
- **Storage & Integrity:** ไฟล์ MP4 ถูกเขียนลงไฟล์ชั่วคราวด้วย `create_new(true)` แล้วค่อย atomic rename พร้อมคำนวณ SHA-256 เก็บใน SQLite
- **Local Media Server:** ฟังบน `127.0.0.1:0` ใช้ random UUIDv4 per-session token และใส่ `X-Content-Type-Options: nosniff` (ไม่มี `CORS *`)

## ความปลอดภัยสำคัญ

- `validate_video_dir` ปฏิเสธ relative paths, UNC paths (`\\server\share`), drive roots (`C:\`), `..`, และโฟลเดอร์ระบบ (`Windows`, `Program Files`, `ProgramData` ฯลฯ) และตรวจสิทธิ์เขียนก่อนบันทึก
- `retention.rs` และ `db.rs` (`import_legacy_sidecars`) ตรวจสอบ canonical path containment และไม่ติดตาม symlinks
- ป้อนรหัสออเดอร์จำกัดไม่เกิน 64 ตัวอักษรและห้าม control characters; ตรวจขอบเขตความละเอียดและ FPS

# 02 — Architecture

## ภาพรวม

```text
Tauri WebView2 [React 19 + Vite 7]
   │  (@tauri-apps/api invoke, withGlobalTauri=false, Strict CSP, frame-src 'none')
   ├── Tauri IPC (AppManifest allowlist) ──▶ Rust Commands [src-tauri/src/commands.rs]
   │                                            ├── CameraEngine (Windows Media Foundation IMFSinkWriter)
   │                                            ├── SQLite DB (rusqlite 0.41+, busy_timeout, SHA-256)
   │                                            ├── Retention Cleanup Task (ทุก 6 ชม., checked_sub_signed)
   │                                            └── work-site WebViewWindow (HTTPS allowlist, unprivileged)
   └── HTTP Range 206 (127.0.0.1 + Host + token) ──▶ Local Media Server [axum]
```

## โครงสร้างหลัก

- **`main` WebViewWindow:** แสดง React UI ภายใต้ Strict CSP (`frame-src 'none'`), `is_allowed_main_navigation` (จำกัดเฉพาะ origin ของแอปเท่านั้น), `on_new_window(Deny)`, `on_permission_request(Deny)` และป้องกันปิดหน้าต่าง (`CloseRequested`) ขณะกำลังบันทึกคลิป
- **`work-site` WebViewWindow:** หน้าต่างแยกสำหรับเปิดเว็บงาน (`https://` เท่านั้น ตาม `allowed_work_hosts`, ห้าม userinfo/IP/localhost) ไม่ถูกผูก capability ใด ๆ พร้อม `.on_navigation`, `.on_new_window` และ `.on_permission_request(Deny)` ทำให้ EFLOW cookie ทำงานแบบ first-party โดยไม่ต้องฝัง iframe ในหน้าต่างหลักหรือใช้ reverse proxy
- **Storage & Integrity:** ไฟล์ MP4 ถูกเขียนลงไฟล์ชั่วคราว `.pcam-<stem>.tmp.mp4` ด้วย `TempFileGuard` แล้วค่อย atomic rename พร้อมคำนวณ SHA-256 เก็บใน SQLite; สามารถตรวจสอบความสมบูรณ์ (`verify_video_integrity`) และส่งออก (`export_video_as`) พร้อมตรวจแฮชซ้ำได้
- **Local Media Server:** ฟังบน `127.0.0.1:0`, ตรวจ `Host` header, เปรียบเทียบ token แบบ constant-time, จำกัด MJPEG preview พร้อมกันสูงสุด 4 streams และตรวจสิทธิ์ไฟล์จาก SQLite + `resolve_safe_video_path`

## ความปลอดภัยสำคัญ

- `validate_video_dir` และ `validate_db_file` ปฏิเสธ relative paths, UNC paths, drive roots, `..`, trailing dot/space, 8.3 short names และโฟลเดอร์ระบบที่ canonicalize ancestor แล้ว
- `retention.rs` และ `db.rs` (`import_legacy_sidecars`) ตรวจสอบ canonical containment, ไม่ตาม symlinks, จำกัดขนาด JSON (`<= 64 KB`), validate `created_at` (RFC 3339) และคำนวณ SHA-256 ใหม่เสมอ
- `AppConfig::save()` เขียนแบบ atomic (`tmp + sync_all + rename`) พร้อมเก็บ `work_url` และ `allowed_work_hosts` ใน `config.json`

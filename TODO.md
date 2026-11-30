# TODO — Packing Cam

## P0 — ตัดสินใจก่อนเขียนโดเมน

- [x] P0-1 ภาพต้องเก็บข้อมูลอะไร — **answered**: order code + เวลาเริ่ม/จบ + duration + operator/station + SHA-256 + ไฟล์วิดีโอ
- [x] P0-2 ต้องอ่านบาร์โค้ด/QR ไหม — **answered**: ใช่; ใช้เครื่องสแกนบาร์โค้ด USB / พิมพ์เลขออเดอร์เป็นตัว trigger เริ่ม/จบคลิป
- [x] P0-3 retention ของภาพ — **answered**: เก็บ 30 วัน (cleanup ทุก 6 ชม. ยกเว้นคลิปปักหมุด)
- [x] P0-4 ต้อง offline ไหม — **answered**: บันทึก/ดูคลิปในเครื่องได้ แต่หน้าเว็บงานใช้แบบ online
- [x] P0-5 ประเภทกล้อง/อุปกรณ์ — **answered**: กล้องเว็บแคม/USB บน Windows 10/11 (ผ่าน Native Windows Media Foundation)
- [x] P0-6 จำนวนสถานี/ผู้ใช้ — **answered**: 1 station, ผู้ใช้ 10–15 คน (มีช่อง operator/station, ยังไม่มี auth)

## P1 — Scaffold & Core

- [x] หน้า camera preview, เลือกกล้อง, ความละเอียด 720p–4K, FPS 15–60
- [x] สแกนบาร์โค้ด/QR เริ่ม–จบคลิป + ค้นหา/เล่น/ปักหมุดคลิปย้อนหลัง + เปิดใน Explorer
- [x] docs/README/RULES/AGENTS/WORKLOG + Footer credit + LICENSE

## P2 — Windows 64-bit Desktop

- [x] แผนพอร์ตเป็นโปรแกรมติดตั้ง Windows 64-bit ด้วย Rust (Tauri v2) ใน `docs/04-windows-rust-port-plan.md`
- [x] Rust + Tauri v2 backend (`src-tauri/`): Windows Media Foundation `IMFSinkWriter`, SQLite, local media server Range `206`, retention 30 วัน + pin/Explorer
- [x] GitHub Actions `.github/workflows/build-windows.yml` ออก NSIS (`.exe`) & WiX (`.msi`) และ GitHub Release เมื่อ push tag `v*`
- [x] รองรับเลือกโฟลเดอร์ติดตั้ง + โฟลเดอร์เก็บวิดีโอในตัวติดตั้ง NSIS และเปลี่ยนโฟลเดอร์ในแท็บตั้งค่าได้ภายหลัง
- [x] ตัดส่วน Web-only (`server/`, API, EFLOW HTTP proxy, browser `MediaRecorder`) ออกทั้งหมด ให้เป็นโปรแกรมติดตั้งเดสก์ท็อปโดยสมบูรณ์
- [x] รองรับหน้าต่างเว็บงานแยก (`open_work_window`) แบบ HTTPS-only และ unprivileged สำหรับ EFLOW
- [x] เพิ่มระบบถอนการติดตั้ง (Uninstall 3 ส่วน: ปุ่มในแท็บตั้งค่า, Start Menu shortcut, ถามล้าง config โดยคงวิดีโอ/SQLite ไว้เสมอ)
- [x] แก้ `CoInitializeEx (0x80010106 / RPC_E_CHANGED_MODE)` บน Windows และเพิ่มโหมดกล้อง CCTV (`rtsp://`, `rtsps://`, `http://`, `https://`) พร้อม bundle FFmpeg LGPL ในตัวติดตั้ง
- [ ] ทดสอบติดตั้ง `.exe`/`.msi` และเปิดกล้อง USB / CCTV จริงบน Windows 10/11 64-bit
- [ ] Barcode USB Serial fallback / auth & roles สำหรับ 10–15 users (`L4`)

## Security — จากรีวิว [`docs/06-security-review.md`](docs/06-security-review.md)

- [x] H1 sanitize + canonicalize `meta.file` ใน `import_legacy_sidecars` และตรวจ containment + symlink ก่อนลบใน `retention.rs`
- [x] H2/H3/M1/M2 ตัด `server/server.js` และ `server/eflow-proxy.js` (Web server + reverse proxy) ออกจากโปรเจกต์ทั้งหมด
- [x] M3 ชื่อไฟล์วิดีโอเติม random 8-hex suffix + ตรวจไฟล์ซ้ำ + จอง `.pcam-*.tmp.mp4` + คำนวณ SHA-256
- [x] M4 Tauri: ตั้ง Strict CSP, ปิด `withGlobalTauri`, เพิ่ม `AppManifest` ใน `build.rs` + explicit allowlist ใน `capabilities/default.json`, `on_navigation` guard, และ `validate_video_dir` + write probe ใน `set_video_dir`
- [x] M5 ตัดการใช้งาน ffmpeg/webm transcode ออก (อัดตรงผ่าน Windows Media Foundation)
- [x] M6 CI: pin GitHub Action commit SHAs ครบทุก action, แยกสิทธิ์ `contents: write` เฉพาะ job `release`, ใช้ `npx --no-install tauri`, รัน `npm audit`, และใช้ `Import-PfxCertificate` + `/sha1` แทน `/p` บน CLI
- [x] M7 ปรับ `scripts/windows-self-sign.ps1` ให้รับรหัสผ่านผ่าน `SecureString` เท่านั้น, ลดอายุใบรับรองเหลือ 2 ปี, เขียน Base64 ลงไฟล์ `.pfx.b64` แทน stdout และลบ key ออกจาก `CurrentUser\My`
- [x] L1/L5 ตรวจความยาว/control chars ของ `order` และขอบเขต `width`/`height`/`fps` ใน `commands.rs` + จำกัดความลึกและไม่ตาม symlink ใน `cleanup_orphan_temps`
- [x] I3 แก้ปัญหา EFLOW ในโหมด Desktop ด้วยการลบ `EFLOW_PROXY_PORT` และเพิ่มคำสั่ง `open_work_window` (unprivileged native HTTPS WebView)

## Security — รีวิวรอบ 2 & 3 ([`docs/07-security-review.md`](docs/07-security-review.md) · [`docs/08-security-review.md`](docs/08-security-review.md))

- [x] S1 จำกัด main window navigation เฉพาะ app origin (`tauri:`, `tauri.localhost`, dev Vite) และตัด embedded iframe ออก (CSP `frame-src 'none'`)
- [x] S2 แยก CI เป็น job `build-windows` (ไม่มี PFX secrets) และ `sign-and-bundle` (`npm ci --ignore-scripts`, `tauri bundle --no-binary-patching`)
- [x] S3 canonicalize + ตรวจ symlink/containment (`resolve_safe_video_path`) + DB-backed lookup ใน media server และ Explorer (Win32 `SHOpenFolderAndSelectItems`)
- [x] S4 allowlist โดเมน `work-site` (`allowed_work_hosts` ใน `config.json`) + `validate_work_url`
- [x] S5 บังคับคำนวณ SHA-256 สำเร็จตอนจบคลิป, ตรวจเทียบ hash ตอนส่งออก (`export_video_as`) และเพิ่มปุ่ม/command `verify_video_integrity` ใน UI
- [x] S6 validate `db_file` ใน `config.json` + temp cleanup เฉพาะไฟล์ `.pcam-*.tmp.mp4`
- [x] S7 เพิ่ม `rustsec/audit-check` และ `cargo clippy -- -D warnings` ใน CI (หมายเหตุ: ยังรอทดสอบ runtime จริงบน Windows 10/11)
- [x] S8 validate `created_at` (RFC 3339 / fallback `modified()`), คำนวณ SHA-256 ใหม่เสมอ และจำกัดขนาดไฟล์ JSON `<= 64 KB` ใน `import_legacy_sidecars` (N1)
- [x] S9 clamp `retention_days` (`0..=3650`) ใน `AppConfig::load()` และใช้ `checked_sub_signed` ใน `retention.rs` (N2)
- [x] S10 อัปเกรด `rusqlite` เป็น `0.41` (`libsqlite3-sys >= 0.39.0` แก้ `CVE-2026-119375`) (N3 — วางแผนย้ายจาก `chrono` ใน Phase 3)
- [x] S11 เพิ่ม `.on_new_window()` guard, `.on_permission_request()` deny และบล็อก URL userinfo / localhost / IP literals ใน `validate_work_url` และ `workUrl.js` (N4)
- [x] S12 แก้ `recorder.rs` / `commands.rs`: `ComDeviceArray` release COM elements, `TempFileGuard` ลบ temp เมื่อล้มเหลว, `encode_preview_jpeg` stride/overflow bounds, บล็อกสลับ/ปิดกล้องขณะอัด และเก็บ `base_dir` ใน `RecordingMeta` (N5)
- [x] S13 ปรับค่าเริ่มต้น NSIS ใน `hooks.nsh` เป็น `$LOCALAPPDATA\PackingCam\videos` (N6) และ canonicalize ancestor + ตรวจ trailing `.`/8.3 short names ใน `is_blocked_system_dir` (N7)
- [x] S14 เปลี่ยน `<a download>` เป็น command `export_video_as` + harden `media_server.rs` (`Host` check, constant-time token, MJPEG Semaphore limit 4, `spawn_blocking`, no `"."` fallback) (N8)
- [x] S15 SQLite `PRAGMA busy_timeout = 5000`, escape `LIKE` wildcards (`ESCAPE '\'`) + pagination `offset`, และ atomic `AppConfig::save()` (N9)
- [x] S16 Close guard ขณะอัดคลิป (`CloseRequested`), เช็กพื้นที่ดิสก์ขั้นต่ำ 500 MB + เตือน < 2 GB, ย้าย `work_url` เข้า `config.json`, ลบ dead code และเพิ่ม `https://` timestamp + `SHA256SUMS.txt` ใน CI (N10)

## Security — รีวิวรอบ 4 (2026-11-30) — [`docs/09-security-review.md`](docs/09-security-review.md)

- [x] S17 แก้ `redact_url_credentials()` ให้เซนเซอร์ URL ในข้อความ stderr จริง + แยกช่องรหัสผ่าน CCTV (`type="password"`) เก็บด้วย Windows Credential Manager (`PackingCam/cctv`) แทน plaintext `config.json` (F1)
- [x] S18 ล็อก `find_ffmpeg_binary()` ใน release เฉพาะ `<exe_dir>\ffmpeg\ffmpeg.exe` (non-symlink) และเซ็น `ffmpeg.exe` + `*.dll` ด้วย `signtool` ใน CI (F2)
- [x] S19 Harden CCTV/FFmpeg: บล็อก IPv4-mapped IPv6, แยก `protocol_whitelist` ตาม scheme + `-follow_redirects 0` + `-timeout`, ผูก Windows Job Object (`KILL_ON_JOB_CLOSE`) + `RunEvent::Exit`, แจ้ง UI (`camera-disconnected`) เมื่อ CCTV หลุด และ monotonic `rel_ts` (F3, F9)
- [x] S20 แก้ `export_video_as` กันเซฟทับไฟล์ต้นฉบับ (`dest == source_path`) และปฏิเสธ destination symlink (F4)
- [x] S21 ย้าย step โหลด FFmpeg ไป job `build-windows`, ผูก `sign-and-bundle` กับ GitHub Environment `windows-signing` และทำความสะอาด ignore list ใน CI/`audit.toml` (F5)
- [x] S22 แก้ Uninstaller & NSIS: ใช้ `ShellExecuteW` รองรับ UAC (`ERROR_ELEVATION_REQUIRED`), บังคับตรวจ `Publisher` ใน `find_msi_product_code`, และไม่เขียน `$LOCALAPPDATA` ของ Admin ลง `video-dir.txt` เมื่อใช้ค่าเริ่มต้น (F6)
- [x] S23 Harden `sanitize_allowed_hosts` (กัน TLD กว้าง), จำกัดขนาด `config.json` + retry `fs::rename`, และแก้ popup `work-site` ให้ใช้ `NewWindowResponse::Create` สืบทอด `on_navigation`/`on_permission_request` (F7, F8)
- [x] S24 ลบ `localStorage` workUrl หลัง migrate, ใช้ `ShellExecuteW` กับ `open_video_dir`, ลด TOCTOU ใน `media_server.rs`, และใช้เวอร์ชันจาก `runtimeInfo` (F10 — คงแผนย้าย `chrono` ไป `jiff`/`time` ไว้ใน Phase 3)

## หมายเหตุการทำงาน

- Antigravity prompt/instruction ใช้ภาษาอังกฤษได้; UI คงเป็นภาษาไทย
- ต้องอ่าน `RULES.md` → `AGENTS.md` → `TODO.md` ก่อนเริ่มทุกครั้ง
- ภาพ/วิดีโอจริงและไฟล์ใบรับรอง (`.pfx`, `.cer`, `.b64`) ห้าม commit

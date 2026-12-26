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
- [x] ฝังเลขออเดอร์ + วันเวลา (เดินตามคลิป) + station/operator ลงในภาพทุกเฟรม (`overlay.rs`) ทั้งกล้อง USB และ CCTV
- [ ] ทดสอบ overlay บน Windows จริง: ข้อความไม่กลับหัวในไฟล์ MP4 (กล้อง USB ที่เป็น bottom-up), ชื่อ operator ภาษาไทยแสดงถูก (GDI/Tahoma), fps ไม่ตกที่ 1080p/4K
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

- [x] S17 แก้ `redact_url_credentials()` ให้เซนเซอร์ URL ในข้อความ stderr จริง + แยกช่องรหัสผ่าน CCTV (`type="password"`) เก็บด้วย Windows Credential Manager (`PackingCam/cctv`) แทน plaintext `config.json` (F1) — ⚠️ **รอบ 5: ส่วน Credential Manager/ช่องรหัสผ่านถูกย้อนกลับใน `525eb65` (รหัส CCTV กลับไปอยู่ใน `config.json`) → ติดตามที่ `S26`**
- [x] S18 ล็อก `find_ffmpeg_binary()` ใน release เฉพาะ `<exe_dir>\ffmpeg\ffmpeg.exe` (non-symlink) และเซ็น `ffmpeg.exe` + `*.dll` ด้วย `signtool` ใน CI (F2)
- [x] S19 Harden CCTV/FFmpeg: บล็อก IPv4-mapped IPv6, แยก `protocol_whitelist` ตาม scheme + `-follow_redirects 0` + `-timeout`, ผูก Windows Job Object (`KILL_ON_JOB_CLOSE`) + `RunEvent::Exit`, แจ้ง UI (`camera-disconnected`) เมื่อ CCTV หลุด และ monotonic `rel_ts` (F3, F9) — ⚠️ **รอบ 5: `-follow_redirects` ไม่มีใน FFmpeg ทำให้ CCTV แบบ HTTP/HTTPS เชื่อมต่อไม่ได้ → ติดตามที่ `S25`**
- [x] S20 แก้ `export_video_as` กันเซฟทับไฟล์ต้นฉบับ (`dest == source_path`) และปฏิเสธ destination symlink (F4)
- [x] S21 ย้าย step โหลด FFmpeg ไป job `build-windows`, ผูก `sign-and-bundle` กับ GitHub Environment `windows-signing` และทำความสะอาด ignore list ใน CI/`audit.toml` (F5)
- [x] S22 แก้ Uninstaller & NSIS: ใช้ `ShellExecuteW` รองรับ UAC (`ERROR_ELEVATION_REQUIRED`), บังคับตรวจ `Publisher` ใน `find_msi_product_code`, และไม่เขียน `$LOCALAPPDATA` ของ Admin ลง `video-dir.txt` เมื่อใช้ค่าเริ่มต้น (F6)
- [x] S23 Harden `sanitize_allowed_hosts` (กัน TLD กว้าง), จำกัดขนาด `config.json` + retry `fs::rename`, และแก้ popup `work-site` ให้ใช้ `NewWindowResponse::Create` สืบทอด `on_navigation`/`on_permission_request` (F7, F8)
- [x] S24 ลบ `localStorage` workUrl หลัง migrate, ใช้ `ShellExecuteW` กับ `open_video_dir`, ลด TOCTOU ใน `media_server.rs`, และใช้เวอร์ชันจาก `runtimeInfo` (F10 — คงแผนย้าย `chrono` ไป `jiff`/`time` ไว้ใน Phase 3)

## Security — รีวิวรอบ 5 (2026-11-30) — [`docs/10-security-review.md`](docs/10-security-review.md)

- [ ] S25 เปลี่ยน `-follow_redirects 0` เป็น `-max_redirects 0` + CI smoke test (G2) — ⏸ **ยกเว้นตามเจ้าของโปรเจกต์ (2026-11-30): เรื่องกล้อง CCTV**
- [ ] S26 CCTV credentials: ช่องรหัสผ่านแยก + Credential Manager/DPAPI + ไม่คืนรหัสให้ UI (G1) — ⏸ **ยกเว้นตามเจ้าของโปรเจกต์ (2026-11-30): เรื่องกล้อง CCTV**
- [x] S27 Evidence-safe finalize: `rename_with_retry_for` (~2 วินาที) ใน `finish_sink_writer`, ไม่ลบไฟล์ที่บันทึกแล้ว (Finalize ล้มเหลว → `recovered/*.incomplete.mp4`, temp ค้าง > 1 ชม. → `recovered/*.partial.mp4`), Finalize + บันทึก DB ตอน `Shutdown`/`RunEvent::Exit`, reconcile ไฟล์ `YYYY/MM/DD/*.mp4` ที่ไม่อยู่ใน DB ตอนเปิดแอป, แจ้ง `recording-warning` เมื่อ `WriteSample` ล้มเหลว (G3) — fragmented MP4 ยังไม่ได้ทำ
- [x] S28 ทุก Tauri command เป็น async + งานบล็อกรันใน `spawn_blocking`, cache uninstall method ตอนเปิดแอป (G4)
- [x] S29 ตรวจ `ReadSample` flags/HRESULT ของกล้อง USB (error/ENDOFSTREAM/ล้มเหลว > 2 วินาที/media type เปลี่ยน) + `camera-disconnected` + แจ้ง `deviceFallback` เมื่อไม่พบกล้องที่เลือก (G5)
- [x] S30 เพดานเวลาอัด `maxRecordingMinutes` (ค่าเริ่มต้น 60) + ตรวจดิสก์ทุก 10 วินาทีระหว่างอัด (< 200 MB) + จบคลิปอัตโนมัติเมื่อกล้องหลุด → event `recording-auto-stopped` (G6) — ส่วนสแกนเนอร์หลุดโฟกัส/Raw Input ⏸ **ยกเว้นตามเจ้าของโปรเจกต์**
- [x] S31 ลงนาม record ด้วย HMAC-SHA256 (กุญแจ DPAPI + key id/rotation) + `audit_log` แบบ hash chain + command `verify_audit_log` + บล็อกการส่งออกเมื่อ record ถูกแก้ (G7) — ยังต้องมี anchor นอกเครื่องร่วมกับ `L4`
- [x] S32 Harden signing ฝั่ง repo: รหัส PFX ≥ 16 ตัว + AES-256 เมื่อรองรับ, `persist-credentials: false`, release notes ไม่แนะนำ Run anyway, คู่มือ `docs/05` (G8) — ที่เหลือต้องทำโดยเจ้าของ: ตั้ง Required reviewers/tag rule ของ Environment `windows-signing`, พิจารณา HSM/Azure Trusted Signing, build provenance (ต้องตรวจแผน GitHub ก่อน)
- [x] S33 งาน Low: `on_download` deny ทั้ง `main`/`work-site` + ตัด `'unsafe-inline'` จาก `style-src`, retention ลบไฟล์ก่อนแถว + `spawn_blocking`, background import + ข้าม hash ไฟล์ที่นำเข้าแล้ว + กล่อง error ตอนเปิดแอปไม่สำเร็จ, log file หมุนที่ 5 MB, ย่อ preview ≤ 960 px, `created_at` = เวลาเริ่ม + `ended_at` + `PRAGMA user_version` (G10–G15) — G9 (host CCTV) ⏸ **ยกเว้นตามเจ้าของโปรเจกต์**
- [x] S34 อัปเดต `docs/01`, `docs/02`, `docs/03`, `docs/05`, `README.md`, ข้อความ path ใน NSIS, `THIRD_PARTY_NOTICES.md` + notice FFmpeg LGPL, `.gitignore` สำหรับ media/DB/config (G16) — mirror FFmpeg zip ⏸ **ยกเว้น (CCTV)**
- [ ] ทดสอบบน Windows 10/11 จริงสำหรับงานรอบ 5: ดึงสาย USB ระหว่างอัด, ปิดเครื่อง/Sign out ระหว่างอัด, ถึงเวลาสูงสุด/ดิสก์ใกล้เต็ม, rename ขณะ AV ล็อกไฟล์, DPAPI key + `verify_audit_log`, และหน้าต่างไม่ค้างตอนจบคลิปยาว

## Bug & Code Review — รีวิวรอบ 6 (2026-12-01) — [`docs/11-code-review.md`](docs/11-code-review.md)

- [x] S35 แก้สถานะการอัดของหน้าจอไม่ตรงกับ backend: กันสแกนซ้อนตอนเริ่มอัด (`src/lib/scanMachine.js`), เพิ่ม `activeRecording` ใน `get_runtime_info` แล้ว sync ตอน mount และเมื่อ start/stop ล้มเหลว, ปุ่ม "จบคลิป" เรียก `stopRecordingNow()` โดยตรง, ปิดการ reload (F5/Ctrl+R/Cmd+R/context menu) ของ WebView หลัก (B1)
- [x] S36 ฟอร์มสแกนรับ Enter เสมอ (ไม่ใช้ `disabled` ของปุ่ม "สแกน" กั้น), ล้างช่องและแจ้งผู้ใช้เมื่อการสแกนไม่ถูกนำไปใช้, คิวการสแกนขณะบันทึกไฟล์, กันรหัสเดียวกันซ้ำในช่วง 1.5 วินาที (B2)
- [ ] S37 ถอด `MF_MPEG4SINK_MOOV_BEFORE_MDAT` และเพิ่ม `ShutdownBlockReasonCreate`/`Destroy` ขณะอัดแล้ว — ยังเหลือ: วัดเวลา Finalize บน Windows จริงและประเมิน fragmented MP4 (B3)
- [x] S38 Single-instance guard (`Local\PackingCam_SingleInstance_v1` บน Windows) + `TransactionBehavior::Immediate` สำหรับทุกเส้นทางที่เขียน `audit_log` (B4)
- [x] S39 กล้อง USB: เลือกรูปแบบภาพจาก `GetNativeMediaType` + fallback พร้อมแจ้ง `formatFallback`, ปฏิเสธแทนการแทนค่าขนาดภาพเงียบ ๆ, ส่ง `input_stride` ของ reader ให้ `IMFSinkWriter` (B5)
- [x] S40 แสดงประมาณการชั่วโมงที่อัดได้จากพื้นที่ว่าง, เพิ่มตัวเลือกลบคลิปเก่าสุดที่ไม่ได้ปักหมุดเมื่อพื้นที่ต่ำกว่าเกณฑ์ (opt-in `autoCleanupMinFreeGb`), และฟอร์มตั้งค่า `set_recording_policy` ใน UI (B6)
- [x] S41 CI/release: mirror FFmpeg zip (`deps-ffmpeg-8.1.3` asset) พร้อม fallback, เปลี่ยน audit เป็น `cargo audit` CLI, เพิ่ม `.github/workflows/ci.yml` รัน test + clippy บน `windows-latest` ทุก push/PR (B7)
- [x] S42 ปุ่ม "เชื่อมต่อกล้องใหม่" บน `CameraPreview` + auto-reconnect หลัง `camera-disconnected`, `recv_timeout` สำหรับ `stop_recording` (60s) และคำสั่งกล้อง (20s) (B8)
- [x] S43 NSIS hooks: ข้าม `POSTUNINSTALL` ส่วนลบ `video-dir.txt`/ถามลบตั้งค่าเมื่อเป็น silent/`$PassiveMode`/`$UpdateMode` และถามโฟลเดอร์วิดีโอเฉพาะการติดตั้งครั้งแรก (B9)
- [x] S44 งาน Low: ป้าย "กำลังบันทึกไฟล์" + ตัวจับเวลา, คิวคำสั่งกล้อง + `cameraGen` + ล้าง preview, `config.json` เสีย log + สำรอง `.bad` + `#[serde(default)]`, แยก blocked prefixes ตาม OS, panic hook + `RotatingLogWriter` ระหว่างรัน, ตรวจ `audit_log` pin ก่อนลบ, clamp Range, cursor paging + กรองวันที่/ผู้บันทึก/สถานี + ข้อความ retention แบบไดนามิก, งานเก็บกวาด (ลบโฟลเดอร์ `YYYY/MM/DD` ว่าง, `rfd::set_parent`, `work_webview_lock`, ลบ `open_work_window.toml`, แก้ลิงก์ `README.md`) (B10–B18)
- [x] S44b ข้อความลิขสิทธิ์ MIT License จริงใน `LICENSE` และ `src-tauri/LICENSE.rtf` (ตรวจยืนยันแล้ว: ทั้งสองไฟล์มีข้อความ MIT License ฉบับเต็มครบถ้วน, `src-tauri/LICENSE.rtf` รวมประกาศ FFmpeg LGPL ด้วย)
- [x] S45 แยก state machine การสแกน/อัดจาก `App.jsx` ไป `src/lib/scanMachine.js` พร้อม unit test ครอบคลุมฉาก A–G ใน `src/lib/scanMachine.test.js` (B19)

## UI รอบ 7 — Desktop UI + ธีมมืด/สว่าง (2026-12-01)

- [x] S46 ออกแบบ UI ใหม่ทั้งหมดให้เป็นโปรแกรมเดสก์ท็อป: nav rail (สถานี / คลิป / ตั้งค่า), status bar, หน้าคลิปแบบตาราง + แผงเล่น/รายละเอียด (ลูกศร ↑ ↓), หน้าตั้งค่าแบ่งหมวดพร้อมเมนูข้าง, แถบ "กำลังบันทึก" + ปุ่มจบคลิปในทุกหน้า, คีย์ลัด `Ctrl+1/2/3`, controls แบบ Fluent (`src/components/*`, `src/styles.css`)
- [x] S47 ธีมสว่าง / มืด / ตามระบบ (`src/lib/theme.js`, `src/hooks/useTheme.js`) จำค่าใน `localStorage` และปรับ title bar ของ Windows ตามธีม (`core:window:allow-set-theme`)
- [x] S48 แก้บัคที่พบระหว่างทดสอบ UI: ภาพ preview ถูก crop (`object-fit: cover` ในกรอบ 4:3), ข้อความ formatFallback แสดง "NaN fps", สลับกลับกล้อง USB ไม่ได้เมื่อช่อง URL CCTV มีค่าไม่ถูกต้อง, ช่องนโยบายว่าง = `0` ผ่าน validation (ปิดการลบอัตโนมัติเงียบ ๆ), การ refresh runtime ทับค่าที่กำลังพิมพ์ในหน้าตั้งค่า, รหัสจากเครื่องสแกนหายเมื่อโฟกัสอยู่ที่ปุ่ม, MJPEG preview ไม่คืน slot เมื่อ unmount + retry เมื่อโหลดภาพไม่ได้, ซ่อนปุ่มเชื่อมต่อใหม่เมื่อยังไม่มี URL CCTV
- [ ] S49 ทดสอบ UI ใหม่บน Windows 10/11 จริง: title bar เปลี่ยนตามธีม, `work-site` webview วางตรงพื้นที่ทุกขนาดหน้าต่าง + DPI 125–150%, preview ไม่ค้าง/ไม่โดน 429 หลังสลับหน้าไปมา, ฟอนต์ไทย (Segoe UI + Leelawadee UI), เครื่องสแกน USB จริงหลังกดปุ่มต่าง ๆ

## รีวิวรวมทุกด้าน รอบ 8 (2026-12-04) — [`docs/12-full-review-and-improvement-plan.md`](docs/12-full-review-and-improvement-plan.md)

### Phase 0 — ด่วน (ก่อนออก v1.0.15)

- [x] S50 ตัวอัปเดตต้องยืนยันผู้เผยแพร่: `WinVerifyTrust` + compile-time pin `PACKING_CAM_SIGNER_THUMBPRINT` (SHA-1/SHA-256), ปิดปุ่ม "อัปเดตเลย" และแสดงลิงก์ GitHub Release เมื่อยังไม่ได้ผูกใบรับรอง, ล็อก `updateRepo` อ่านอย่างเดียวใน UI และปฏิเสธการแก้จาก IPC, CI สร้าง Draft release พร้อมตรวจเวอร์ชันตรงกันทุกไฟล์ (R1; D1, D2, D6) — ต่อยอดด้วยระบบลงนาม Ed25519 (`PACKING_CAM_UPDATE_PUBLIC_KEY` / `PACKING_CAM_UPDATE_SIGNING_KEY` + `SHA256SUMS.txt.sig`) เพื่อให้ in-app updater ใช้งานภายในองค์กรได้โดยไม่ต้องติดตั้ง `.cer` บนทุกสถานี (ยังคง Draft Release)
- [x] S51 reconcile นำเข้าเฉพาะโฟลเดอร์ตามรูปแบบของโปรแกรม (`YYYY-MM_<Month>/YYYY-MM-DD` และ `YYYY/MM/DD`) และชื่อไฟล์ที่ตรง `parse_clip_file_stem` (มี timestamp + hex8) เท่านั้น ข้าม `.mp4` อื่นทั้งหมด (R2)
- [x] S52 การล้างคลิปตอนดิสก์ต่ำ: เฉพาะไดรฟ์/volume เดียวกัน + อายุขั้นต่ำ 3 วันและไม่ลบคลิปวันนี้ + เพดาน 50 คลิปต่อรอบ + หยุดทันทีเมื่อพื้นที่ไม่เพิ่ม + UI เตือนเมื่อตั้งเกณฑ์เกิน 50% ของดิสก์หรือพื้นที่ว่างปัจจุบัน (R3; D5)
- [x] S53 แก้ state machine การสแกน: กันรหัสซ้ำใน `stopping`/`idle` ภายใน debounce, เริ่มออเดอร์ในคิวก่อน refresh แบบเริ่มอย่างเดียว, สแกนรหัสใหม่ระหว่างอัดให้จบคลิปเดิมและเตือน (ไม่ออโต้คิวตาม D3), sync epoch กันข้อมูล runtime เก่า, ปุ่มยกเลิกออเดอร์ที่รอ + regression test ครบฉาก 1–5 ภาคผนวก A (R4, R7, R8; D3)
- [x] S54 ไม่ทิ้งผลการจบคลิปเมื่อผู้เรียกหมดเวลา (ส่งต่อ background finalize worker คำนวณ SHA-256 และบันทึก DB) + sidecar `<final_stem>.pcam-meta.json` เก็บ `order_code`/`operator`/`station`/`started_at` ให้ reconcile ใช้และลบทิ้งหลังบันทึก DB สำเร็จ (R6)

### Phase 1 — ภายใน 1–2 สัปดาห์ (v1.0.16)

- [x] S55 ลายเซ็น record/audit: `signing_cutoff_id` แบบลงนามใน `app_meta`, empty MAC หลัง cutoff = `Invalid`, unknown `key_id` = `Invalid`, keyring เก็บกุญแจเก่าใน `record-keyring.bin`, หมุนกุญแจเฉพาะความล้มเหลวแน่นอน (retry I/O ชั่วคราว), ตรวจ MAC ของแถว `pin`/`unpin` แบบ fail-safe, คอลัมน์ `deleting = 1` กัน pin race, บล็อกส่งออกเมื่อ `sha256` ว่างหรือลายเซ็น `Invalid` (R5, R15, R16)
- [x] S56 ตรวจจับและแปลงรหัสสแกนจากแป้นพิมพ์ไทย (Kedmanee → QWERTY ครบ 94 คีย์) อัตโนมัติพร้อมแจ้งเตือนภาษาไทย และแจ้งเตือน CapsLock/inverted-case โดยไม่แก้รหัส ASCII ปกติ (R9; D4)
- [x] S57 เลือกโหมดกล้อง USB ใหม่: บังคับเกณฑ์ FPS ขั้นต่ำก่อนความละเอียดเป๊ะ, คงค่าเศษส่วน `fps_num/fps_den` (29.97/59.94), คัดลอก native `IMFMediaType` ด้วย `CopyAllItems`, รวม `input_stride` เป็น field เดียวและจบคลิปอัตโนมัติเมื่อ format เปลี่ยนกลางคลิป (R10, R11, R32)
- [x] S58 ย้าย SHA-256 ออกจาก capture thread, แนบ `deadline` ให้คำสั่งกล้อง, และเพิ่ม Win32 subclass จัดการ `WM_QUERYENDSESSION` (คืน `0` ขณะอัด/finalize) + `WM_ENDSESSION` (flush finalize-only) (R12, R13)
- [x] S59 อัปเดต config แบบ transaction (บันทึก clone ลง `config.json` สำเร็จก่อนค่อยสลับในหน่วยความจำ) + retry อ่าน `config.json` เมื่อ I/O ล้มเหลวชั่วคราว และเข้าโหมด `load_degraded` บล็อกการเขียนทับพร้อมแจ้งเตือนใน UI (R17, R25)
- [x] S60 ความทนทานของตัวอัปเดต/ถอนการติดตั้ง: ล็อกไฟล์ `FILE_SHARE_READ` ตลอด hash+verify+spawn, `connect_timeout`+`read_timeout`, ธง `shutting_down` + teardown หลัง UAC สำเร็จเท่านั้น, MSI `/norestart` และห้าม fallback ข้าม NSIS↔MSI, NSIS uninstall ลบ `update-token.bin` + `updates/`, จำกัดขนาดคำตอบ JSON/checksums + `without_url()` (R18, R19, R33, R37, R38, R42)
- [x] S61 เสริมขั้นตอนเซ็นโค้ด/CI ฝั่ง repo: แยกเซ็น 3 ขั้นตอน (ไม่มี PFX ใน `tauri bundle`), `--locked` ทุก step, ย้าย config ไป `.cargo/audit.toml` + pin `cargo-audit` (`0.23.0`) + `--deny unsound --deny yanked`, อัปเดต `docs/05` (R20, R21, R51, R52) — **ส่วนตั้งค่าบน GitHub Admin UI ทำครบแล้วใน `S81` ด้านล่าง**
- [x] S61b เพิ่มระบบลงนาม `SHA256SUMS.txt` ด้วย Ed25519 (`PACKING_CAM_UPDATE_PUBLIC_KEY` / `PACKING_CAM_UPDATE_SIGNING_KEY` + `SHA256SUMS.txt.sig`) เพื่อเปิดใช้ in-app updater สำหรับใช้งานภายในองค์กรโดยไม่ต้องติดตั้ง `.cer` บนเครื่องสถานี ขณะที่ release ยังคงเป็น Draft Release (`build-windows.yml`, `updater.rs`, `scripts/release-signing-key.mjs`, `docs/05-self-signed-code-signing.md`)

### Phase 2 — ทดสอบบน Windows จริง

- [x] S62 เพิ่ม job `smoke-test-windows` ทดสอบติดตั้ง/เปิด/ถอน `.exe` + `.msi` ใน `build-windows.yml`, เพิ่ม `tauri build --no-bundle -- --locked` ใน `ci.yml`, และสร้าง release แบบ Draft รอเจ้าของ publish ด้วยมือหลังทดสอบบนสถานี (R23)
- [ ] S63 ชุดทดสอบบนสถานีจริง 8 หัวข้อตาม `docs/12` §6 Phase 2 (รวมรายการทดสอบ Windows เดิมของ P2, รอบ 5, `S37`, `S49`)

### Phase 3 — ระยะกลาง

- [ ] S64 license: อัปเดต `THIRD_PARTY_NOTICES.md` ตาม `Cargo.lock` + `package-lock.json` ครบทุกแพ็กเกจ (รวม `ed25519-dalek` 3.0.0, `curve25519-dalek`, `signature`, `subtle`, `fiat-crypto`, `pin-project-lite` 0.2.19) + ประกาศ IJG + FFmpeg LGPL v2.1 written offer + `scripts/check-notices.mjs` & `scripts/check-notices.test.mjs` + bundle & แสดง `THIRD_PARTY_NOTICES.md` ในหน้า License (`LicenseModal.jsx`) เสร็จแล้ว — ยังเหลือ: วางซอร์ส FFmpeg ใน release mirror (R22)
- [ ] S65 งาน Low ของข้อมูลและ recorder (R26–R31, R34–R36)
- [ ] S66 งาน Low ของตัวติดตั้ง/OS: `SetShellVarContext`, log rotation, single-instance, UNC path, export hash ระหว่าง copy, path `msiexec` (R39–R41)
- [ ] S67 งาน Low ของหน้าจอ + accessibility (R43–R50)
- [x] S68 ทำเอกสาร/กระบวนการให้ตรงกับความจริง (รวมกับ `S93`): RULES รวม `cargo test`/clippy/`test:relay`/`build`, รูปแบบ WORKLOG, ปิด `S44b`, รายการตัวอัปเดต, `docs/01`–`05`, `AGENTS.md`, `README.md` (R53, T44)

### Phase 4 — ระยะยาว

- [ ] S69 refactor + test infra: แยก `App.jsx` เป็น hooks, แยก `recorder.rs`/`commands.rs`, ย้ายตรรกะล้วนออกจาก `cfg(windows)`, ESLint `react-hooks`, component test, ลบโค้ดที่ไม่ได้ใช้ (R24, R56)
- [ ] S70 อัปเกรด dependency: `axum` 0.8, `windows` 0.62, `directories` 6, pin Tauri `~2.13`, crate `hmac` (R54)
- [ ] S71 ตัดสินใจเรื่องความเป็นส่วนตัวของ repo สาธารณะ (R55; D7)

## รายงานปัญหาเข้า GitHub Issues (2026-12-04)

- [x] S72 ระบบรายงานปัญหา (`src-tauri/src/issue_report.rs`, `ReportIssueDialog.jsx`, `IssueReportSettings.jsx`, `ErrorBoundary.jsx`, `src/lib/issueReport.js`): ปุ่ม "รายงาน" บน nav rail + หน้าตั้งค่า, แนบ log ล่าสุด + ข้อมูลเครื่อง (ชื่อเครื่อง ยี่ห้อ/รุ่น CPU RAM Windows/build WebView2) + สถานะโปรแกรม/กล้อง, เด้งหน้าต่างอัตโนมัติเมื่อ panic / ค้าง (hang watchdog) / ปิดตัวไม่ปกติ (session marker) / เปิดไม่ขึ้น / UI error (ไม่เด้งระหว่างอัดคลิป), ปิดบังเลขออเดอร์/ผู้บันทึก/ชื่อผู้ใช้ Windows (`issueRedact` ค่าเริ่มต้นเปิด) + secrets เสมอ, Token Issues: write แบบ DPAPI (`issue-token.bin`), fallback บันทึกไฟล์ + เปิดหน้า `issues/new` เมื่อไม่มี Token
- [x] S76 ระบบส่งรายงานปัญหาตรงเข้า GitHub Issues แบบ Zero-Config ผ่าน Cloudflare Worker Issue Relay (`relay/cloudflare-worker/`, `src-tauri/src/{config,commands,issue_report,updater}.rs`, `src/lib/{api,issueReport}.js`, `src/components/{ReportIssueDialog,IssueReportSettings,ErrorBoundary}.jsx`, `src/App.jsx`, `.github/workflows/{build-windows,ci}.yml`, `docs/03-api.md`, `docs/13-issue-relay-setup.md`): รองรับ `PACKING_CAM_ISSUE_ENDPOINT` / `PACKING_CAM_ISSUE_INTAKE_KEY` (compile-time/env) และ `config.issue_endpoint` (ไม่ส่ง `X-Packing-Cam-Key` ไปยัง host ที่ตั้งเอง), เพิ่มฟิลด์ `RuntimeInfo` (`issueEndpoint`, `issueEndpointSource`, `hasIssueRelay`, `canSubmitDirectly`), Worker ตรวจ schema v1/256 KB/label allowlist/rate limit + retry ไม่ใส่ labels เมื่อ 422/403, และแก้บัค backend/frontend (cooldown ไม่บล็อก fallback/retry เมื่อส่งพลาด, บันทึก `AppConfig` แบบ transaction ก่อนเขียนไฟล์ token, ตรวจ `number == 0` / body cap 64,000 / `MAX_PREFILL_URL_LEN = 1,900`, `canFallback`, Escape/backdrop `'submitted'`, preview refresh, และ `App.jsx` camera lookup)
- [x] S73 ผู้ดูแล: Deploy Cloudflare Worker Issue Relay (`packing-cam-issue-relay` ที่ `https://packing-cam-issue-relay.packing-cam-relay.workers.dev/v1/report`), ตั้ง Secret `GITHUB_TOKEN` บน Cloudflare Worker, ตั้ง Repo Variable `PACKING_CAM_ISSUE_ENDPOINT` บน `Korraphol/Packing-Cam`, และทดสอบยิงสร้าง Issue จริงผ่าน Relay สำเร็จแล้ว (`#1`) — ส่วน `INTAKE_KEY` และ fine-grained PAT ต่อสถานีเป็นตัวเลือกเสริม
- [x] S75 ดึง log ออกมาเป็นไฟล์เพื่อส่งเอง (`export_logs`): ปุ่ม "บันทึก log เป็นไฟล์..." ในหน้าต่างรายงานและหน้าตั้งค่า → เลือกที่บันทึกเอง ได้ `.txt` (ข้อมูลเครื่อง + incident ค้าง + log ทั้งหมด, ปิดบังข้อมูลตาม `issueRedact`)
- [x] S79 แนบรูปภาพส่งรายงานปัญหา — **ตัดออกแล้ว (ปิดช่องโหว่ `T2`)**: ลบโค้ดแนบรูปฝั่ง Frontend/Rust/Worker (`src/lib/imageAttachment.js`, `ReportIssueDialog.jsx`, `issue_report.rs`, `relay/cloudflare-worker/`), ถอด binding `ISSUE_ATTACHMENTS` และลบ KV namespace `packing-cam-issue-attachments` บน Cloudflare แล้ว — คงระบบส่งรายงานข้อความ/log ไว้ตามเดิม
- [ ] S74 ทดสอบบน Windows 10/11 จริง (รวมหน้าต่าง Save ของ `export_logs` และเปิด Explorer ที่ไฟล์): ส่ง issue ผ่าน Issue Relay / API, fallback เปิดเบราว์เซอร์ + Explorer, ข้อมูลเครื่องจาก registry ถูกต้อง (Windows 11 แสดงเป็น 11), ปิดโปรแกรมจาก Task Manager แล้วเปิดใหม่ต้องเด้ง "ปิดตัวเอง", ไม่เด้งผิดหลัง sleep/ปิดเครื่อง/อัปเดต, ลาก/ย่อหน้าต่างนาน ๆ ไม่ถูกนับว่าค้าง

## UI footer ถูกตัดบนจอเล็ก/DPI สูง (2026-12-05)

- [x] S77 แก้ status bar (footer) ตัวหนังสือขาดครึ่ง: สาเหตุหลักคือ webview หลักถูกสร้างด้วยขนาดตายตัว 1360×860 ขณะที่ `auto_resize` ของ Tauri จำ "อัตราส่วน" webview ต่อหน้าต่าง → เมื่อ Windows บีบหน้าต่างให้เล็กกว่า (เช่น 1366×768 หรือ 1920×1080 @150%) webview สูงเกินหน้าต่างและขอบล่างหลุดจอ — แก้ให้สร้าง webview ตามขนาดจริงของหน้าต่าง + ปรับขนาดเริ่มต้น/ขั้นต่ำให้พอดี work area ของจอ (`main_window_sizes`) + จัดกลางจอ; footer แบ่งเป็น 2 กลุ่ม (`status-group-main` / `status-group-meta`) ที่ wrap ขึ้นบรรทัดที่ 2 เมื่อพื้นที่ไม่พอ แทนการตัดทิ้ง และตัดเฉพาะแนวนอน (`overflow-x: clip`) ไม่ตัดสระ/วรรณยุกต์แนวตั้ง
- [ ] S78 ทดสอบ S77 บน Windows จริง: 1366×768 @100/125%, 1920×1080 @125/150%, ขยาย/ย่อหน้าต่าง, maximize, ย้ายหน้าต่างข้ามจอที่ DPI ต่างกัน — footer ต้องเห็นครบทุกกรณี

## รีวิวรวมทุกด้าน รอบ 9 (2026-12-05) — [`docs/14-full-review-round9-and-improvement-plan.md`](docs/14-full-review-round9-and-improvement-plan.md)

ข้อค้นพบ `T1–T51` · รายการเดิมที่ยังเปิด (`S63–S71`, `S74`, `S78`) ยังคงอยู่ · หมายเหตุ: `S61` (ส่วนตั้งค่า GitHub), `S79` (ไฟล์ยังไม่ถูก track + clippy fail) และ `S44b` (LICENSE มีแล้ว) สถานะไม่ตรงความจริง — ดู `T44`

### Phase 0 — ด่วน (ก่อน commit งาน S79 และก่อนออกเวอร์ชันถัดไป)

- [x] S80 ยกเลิกพร้อม S79 (ตัดฟีเจอร์แนบรูปออกทั้งหมดแล้ว ไม่มีไฟล์ค้าง/clippy error เหลืออยู่)
- [x] S81 **ครบทั้งฝั่งโค้ด/CI และ GitHub Admin UI:** `sign_release` ลงนามเฉพาะ `refs/tags/v<version>`, tag build fail เมื่อไม่มี public key/`.sig`, normalize thumbprint ที่มี `-`, เพิ่ม `rust-version = "1.88"`, ตั้ง Required reviewer (`Korraphol`) + deployment rule เฉพาะ tag `v*` บน `windows-signing` (คง `PACKING_CAM_UPDATE_SIGNING_KEY` ไว้), สร้าง tag ruleset `Protect release tags v*` + branch ruleset `Protect main branch`, เปิด immutable releases, ตั้ง `REQUIRE_SIGNED_RELEASE=true`, และลบ `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` แล้ว (เหลือเพียง optional `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY` / Authenticode PFX) (T3, T40, T46)
- [x] S82 **แก้ไขและ deploy Worker รุ่นใหม่ขึ้น Cloudflare แล้ว** (คงโหมด `GITHUB_TOKEN` เดิม · ตัวเลือกเสริม GitHub App / `RELAY_STATE` KV ทำเพิ่มได้ภายหลัง) — **ฝั่งโค้ด `[x]`:** รองรับ GitHub App (`RS256` JWT + installation token cache) พร้อม fallback `GITHUB_TOKEN`, `neutralizeMarkdown` (`@`/`#`/defang URL) + `UNAUTHENTICATED_BANNER`, `DAILY_REPORT_LIMIT` (100/UTC day), `RATE_LIMITER_WINDOW_SEC` + IPv6 `/64`, idempotency ด้วย `reportId`, จำกัด retry ไม่ใส่ labels เฉพาะ 422/403 ที่เกี่ยวกับ label/permission, ถอด KV รูปแนบ (`T2`) แล้ว · **ฝั่ง Deploy `[x]`:** deploy `packing-cam-issue-relay` ขึ้น Cloudflare แล้ว (`DAILY_REPORT_LIMIT=100`, `RATE_LIMITER_WINDOW_SEC=60`, `GITHUB_REPO=Korraphol/Packing-Cam`, คง `GITHUB_TOKEN`, ไม่มี KV binding; `GET /health` 200 และ `POST /v1/report` schema invalid 400) — ตัวเลือกเสริม `[ ]`: เปลี่ยนจาก PAT เป็น GitHub App secrets (`GITHUB_APP_ID`/`INSTALLATION_ID`/`PRIVATE_KEY`) และ optional `RELAY_STATE` KV (T1, T18, T39, D8–D10)
- [x] S83 ความยินยอมและการปิดบังข้อมูลของรายงาน: แจ้งว่าเป็นสาธารณะ + checkbox ยินยอม, ปิดบังด้วย pattern ออเดอร์ + `activeOrder`/`queuedOrder` + query credential (`?pwd=`) + ชื่อเครื่อง/สถานี/โฟลเดอร์นอก profile, `SharedReportPayload` + `reportId` ให้ preview ตรงกับ payload จริง, คำเตือนก่อนปิด `issueRedact` / ตั้ง `issueEndpoint` เอง (T16, T17, T36)
- [x] S84 state machine การสแกน: ห้าม modal อัตโนมัติบนหน้าสถานี (ใช้ InfoBar + NavRail badge), epoch guard หลัง `await`, ปฏิเสธ `lastStopCode` ตลอด `stopping`, แจ้งคิวที่ถูกทิ้ง, `kedmanee.js` ปฏิเสธข้อความผสมไทย-ASCII + regression test P1/P2/P3/P5 (T9, T10, T11, T42)
- [x] S85 กล้อง USB: กลับไปใช้ basic `MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING` + เรียก `SetCurrentMediaType` บน native type ก่อนขอ RGB32 + ตรวจ `GetNativeMediaType(..., CURRENT_TYPE_INDEX)` + วน enum โหมดจน `MF_E_NO_MORE_TYPES` (T4, T34; D11 — รอทดสอบกล้องจริงบน Windows ใน `S63`)
- [x] S86 ลายเซ็นข้อมูลรุ่น 2: schema v4 (`origin`), MAC v2 ครอบ `id`+`origin`, cutoff + signed `legacy_manifest` เฉพาะ DB ที่ยังไม่เคยลงนาม + audit entry, `audit_hwm` + log ว่าง = Invalid + cross-check `videos`, keyring ไม่เขียนทับเมื่อ I/O ล้มเหลว, แยก `Unverifiable` (`key_registered`) ออกจาก `Invalid`, `key_rotated` ตรวจ error ตอนเปิดแอป, `import_legacy_sidecars` ตรวจ layout (T5, T6, T8, T22, T23, T24, T41)

### Phase 1 — ภายใน 1–2 สัปดาห์

- [x] S87 ความทนทานของ recorder: reply `StartRecording` หลุด → finalize + `recording-warning`, deadline เผื่อเวลา 3 วินาที, `PendingPersistTracker` กันปิดแอป/shutdown จนบันทึก DB เสร็จ, event `recording-stopped` ทันที, retry hash/DB + `catch_unwind`, `ActiveRecording::Drop` Finalize + respawn, `try_recv()` หลัง timeout + แยก event `recording-finalize-late`, กวาด sidecar ค้าง (T12–T15, T31–T33, R14)
- [x] S88 ตัวอัปเดต: กุญแจสำรอง offline (`PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY`), MSI ถือ lock (`msi-lock-guard`) จน `msiexec` จบ, ปฏิเสธ install method ที่ไม่รู้จัก, ถอน MSI แล้วล้าง `update-token.bin` + `updates/` (T19, T20, T40)
- [x] S89 ประวัติ & config: ธง `missing` แทนการซ่อน, ชี้แถวที่ถูกย้ายใหม่ (SHA ตรง), ปฏิทิน `DirListingCache` + TTL 5s + auto-invalidate, ไม่ตัดรายการเหลือ 200, `configLoadDegraded` แสดงแถบเตือนทุกหน้า + ห้าม `start_recording`, retry `get_runtime_info` (T25, T26, T30, T43)
- [x] S90 UX ของรายงาน & เสถียรภาพ: ไม่มีระบบแนบรูป (`T27`/`T37` ไม่เกี่ยวข้องแล้ว), `build_prefill_issue_url` ตัด title boundary ภาษาไทยไม่เกิน 1,900, ป้องกันการตั้งค่ารายงาน (ยืนยันก่อนปิด redact/เปลี่ยน endpoint), idempotency ด้วย `reportId`, `SharedReportPayload`, `pause_watchdog_for_shutdown` + `is_recovered_hang` (T35–T39)
- [x] S91 reconnect กล้องที่เปิดช้าไม่วนซ้ำ (`reconnectingRef` + attempt sequence guard) (T28)

### Phase 2 — ทดสอบบน Windows จริง

- [ ] S92 **(CI `[x]`; ทดสอบสถานีจริง `[ ]`)** — **ฝั่ง CI `[x]`:** `smoke-test-windows` ตรวจ log `"Packing Cam desktop backend ready"` + zero panic/fatal, ทดสอบ silent upgrade `/P /UPDATE /R`, เปิดไบนารีจาก MSI, และตรวจ `SHA256SUMS.txt.sig` ด้วย `release-signing-key.mjs verify` · **ฝั่งสถานีจริง `[ ]`:** อัปเกรดจาก release ก่อนหน้าและตรวจรายการเพิ่มเติมใน `S63`/`S74`/`S78` (T21; D12)

### Phase 3–4

- [x] S93 เอกสาร/TODO/WORKLOG/notices/hygiene ให้ตรงความจริง (`README.md`, `AGENTS.md`, `RULES.md`, `docs/01`–`05`, `docs/13`, `TODO.md`, `THIRD_PARTY_NOTICES.md`, `scripts/check-notices.*`, `.gitignore`, `.claude/settings.local.json`) (T29, T44, T45)
- [ ] S94 **(เอกสารคู่มือ `[x]`; ดำเนินการจริงบนสถานี & นโยบาย repo `[ ]`)** — เพิ่มคู่มืออัปเกรดสถานี `<= v1.0.15` ด้วยมือใน [`docs/05-self-signed-code-signing.md`](docs/05-self-signed-code-signing.md) แล้ว (`[x]`); ยังเหลือดำเนินการอัปเกรดจริงบนสถานีเก่า และตัดสินใจเรื่องอีเมลใน commit (`R55` / `S71` / `D13`) (T50)
- [x] S95 แยก `issue_report.rs` เป็นโมดูล (`src-tauri/src/issue_report/{mod,incidents,watchdog,redact,report,submit}.rs`) และเพิ่ม unit test ตาม `T49` (scanMachine P1–P5, Kedmanee ข้อความผสม, `T5`/`T6`/`T8`/`T22`/`T23`/`T24`/`T25`, relay markdown neutralization/idempotency/daily cap) (T48, T49)

## ปรับแต่งการบีบอัดวิดีโอ & ควบคุมโฟกัสกล้อง USB (2026-12-08)

- [x] ปรับแต่งการบีบอัด H.264 VBR (`IMFSinkWriter` Peak-Constrained VBR + High Profile fallback + GOP 2 วินาที + preset `videoQuality`: `compact` / `balanced` / `high` + `20` FPS + ประมาณการขนาด/ชั่วโมงใน UI) และเพิ่มระบบควบคุมโฟกัสกล้อง USB แบบ Auto/Manual (`IAMCameraControl`, `get_camera_focus` / `set_camera_focus` + slider/reset/preview ในหน้าตั้งค่ากล้อง)
- [ ] ทดสอบบน Windows 10/11 + ฮาร์ดแวร์จริง: ขนาดไฟล์ H.264 VBR (`compact` / `balanced` / `high` ที่ 1080p 15–30 fps) ลดลงตามเป้าหมายโดยภาพคมชัดและไม่ drop frame, และการสลับ/ปรับโฟกัส Auto ↔ Manual (`IAMCameraControl`) กับกล้อง USB หลายรุ่นทำงานจริงรวมถึงคืนค่าที่บันทึกไว้เมื่อเปิดกล้องใหม่

## อัปเกรดเว็บงาน (`work-site`) — หลายเว็บงาน & เปิดรับทุกเว็บ HTTPS (2026-12-26)

- [x] รองรับหลายเว็บงาน/บุ๊กมาร์ก (`workSites` สูงสุด 20 เว็บ, ชื่อสูงสุด 48 ตัวอักษร, แถบสลับเร็วใน `BrowserPanel` + หน้าจัดการใน `WorkSiteSettings`, auto-migrate `workUrl` เดิมเป็น `site-1`), เปิดรับทุกเว็บ `https://` สาธารณะเป็นค่าเริ่มต้น (`restrictWorkHosts: false`) โดยคงการบล็อก `http://`/userinfo/`localhost`/`.local`/IP/single-label host/URL เกิน 2048 ตัวอักษรเสมอ, เพิ่มโหมดจำกัดโดเมนแบบเลือกเปิดได้ (`allowedWorkHosts` สูงสุด 50 โดเมนผ่าน `set_work_site_settings`), และบังคับใช้นโยบายแบบสดใน `sync_work_webview` (`on_navigation` / `on_new_window`) พร้อมอัปเดต `docs/03-api.md`

## หมายเหตุการทำงาน

- Antigravity prompt/instruction ใช้ภาษาอังกฤษได้; UI คงเป็นภาษาไทย
- ต้องอ่าน `RULES.md` → `AGENTS.md` → `TODO.md` ก่อนเริ่มทุกครั้ง
- ภาพ/วิดีโอจริงและไฟล์ใบรับรอง (`.pfx`, `.cer`, `.b64`) ห้าม commit

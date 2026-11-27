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
- [ ] ทดสอบติดตั้ง `.exe`/`.msi` และเปิดกล้อง USB จริงบน Windows 10/11 64-bit
- [ ] Barcode USB Serial fallback / auth & roles สำหรับ 10–15 users

## Security — จากรีวิว [`docs/06-security-review.md`](docs/06-security-review.md)

- [x] H1 sanitize + canonicalize `meta.file` ใน `import_legacy_sidecars` และตรวจ containment + symlink ก่อนลบใน `retention.rs`
- [x] H2/H3/M1/M2 ตัด `server/server.js` และ `server/eflow-proxy.js` (Web server + reverse proxy) ออกจากโปรเจกต์ทั้งหมด
- [x] M3 ชื่อไฟล์วิดีโอเติม random 8-hex suffix + ตรวจไฟล์ซ้ำ + จอง `.tmp.mp4` แบบ `create_new(true)` + คำนวณ SHA-256
- [x] M4 Tauri: ตั้ง Strict CSP, ปิด `withGlobalTauri`, เพิ่ม iframe `sandbox` + `referrerPolicy`, เพิ่ม `AppManifest` ใน `build.rs` + explicit allowlist ใน `capabilities/default.json`, `on_navigation` guard, และ `validate_video_dir` + write probe ใน `set_video_dir`
- [x] M5 ตัดการใช้งาน ffmpeg/webm transcode ออก (อัดตรงผ่าน Windows Media Foundation)
- [x] M6 CI: pin GitHub Action commit SHAs ครบทุก action, แยกสิทธิ์ `contents: write` เฉพาะ job `release`, ใช้ `npx --no-install tauri`, รัน `npm audit`, และใช้ `Import-PfxCertificate` + `/sha1` แทน `/p` บน CLI
- [x] M7 ปรับ `scripts/windows-self-sign.ps1` ให้รับรหัสผ่านผ่าน `SecureString` เท่านั้น, ลดอายุใบรับรองเหลือ 2 ปี, เขียน Base64 ลงไฟล์ `.pfx.b64` แทน stdout และลบ key ออกจาก `CurrentUser\My`
- [x] L1/L5 ตรวจความยาว/control chars ของ `order` และขอบเขต `width`/`height`/`fps` ใน `commands.rs` + จำกัดความลึกและไม่ตาม symlink ใน `cleanup_orphan_temps`
- [x] I3 แก้ปัญหา EFLOW ในโหมด Desktop ด้วยการลบ `EFLOW_PROXY_PORT` และเพิ่มคำสั่ง `open_work_window` (unprivileged native HTTPS WebView)

## Security — รีวิวรอบ 2 (2026-11-27)

- [ ] S1 จำกัด main window navigation เฉพาะ app origin (M1)
- [ ] S2 แยก build/sign job ไม่ให้ build script เห็น PFX/password (M3)
- [ ] S3 canonicalize + ตรวจ symlink/containment ใน media server และ Explorer (M4)
- [ ] S4 allowlist โดเมน work-site + CSP `frame-src` (M2)
- [ ] S5 ตรวจ SHA-256 ตอนเล่น/ดาวน์โหลด (L1)
- [ ] S6 validate `db_file` + temp cleanup เฉพาะไฟล์ของแอป (L2/L3)
- [ ] S7 เพิ่ม `cargo audit` และทดสอบ Windows จริง

## หมายเหตุการทำงาน

- Antigravity prompt/instruction ใช้ภาษาอังกฤษได้; UI คงเป็นภาษาไทย
- ต้องอ่าน `RULES.md` → `AGENTS.md` → `TODO.md` ก่อนเริ่มทุกครั้ง
- ภาพ/วิดีโอจริงและไฟล์ใบรับรอง (`.pfx`, `.cer`, `.b64`) ห้าม commit

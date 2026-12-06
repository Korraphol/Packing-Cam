# AGENTS.md — บริบทโปรเจกต์

> อ่าน [`RULES.md`](RULES.md) ก่อน · งานค้างที่ [`TODO.md`](TODO.md) · log ที่ [`WORKLOG.md`](WORKLOG.md)

## โปรเจกต์คืออะไร

**Packing Cam** — โปรแกรมเดสก์ท็อปสำหรับสถานีแพ็กสินค้าบน Windows 10/11 64-bit เปิดกล้อง USB อัดวิดีโอ H.264 MP4 และเก็บ metadata ใน SQLite เพื่อตรวจย้อนหลัง

- path: `~/My-Project/Packing-Cam`
- เริ่ม: 2026-11-27
- ผู้ใช้: ทีมแพ็ก/คลังสินค้า (1 station, 10–15 users; มี operator/station field)

## สแตก

- Frontend: React 19 + Vite 7 + `@tauri-apps/api` v2 (`withGlobalTauri: false`, Strict CSP)
- Desktop / Backend: Rust + Tauri v2 + Windows Media Foundation (`IMFSinkWriter`) + custom `updater.rs` (Ed25519 + SHA-256 + optional Authenticode; ไม่ได้ใช้ `tauri-plugin-updater`)
- Metadata DB: SQLite (`rusqlite` bundled) + SHA-256 integrity hash
- Local Media Stream: `axum` ฟังเฉพาะ `127.0.0.1:0` พร้อม random per-session token และ Range `206`
- ตัดส่วน Web-only server / Node API / EFLOW reverse proxy (`server/`) ออกทั้งหมด

## Flow หลัก

1. ยิงบาร์โค้ด/QR ด้วยเครื่องสแกน USB (หรือพิมพ์เลขออเดอร์)
2. `start_recording` เริ่มอัด MP4 (H.264) ทันทีผ่าน Windows Media Foundation
3. ยิงบาร์โค้ด/QR อีกครั้ง (หรือกด "จบคลิป")
4. `stop_recording` ปิดไฟล์แบบ atomic (`create_new` tmp + rename), คำนวณ SHA-256 และบันทึก metadata ลง SQLite
5. ค้นหา/ดูคลิปย้อนหลัง ปักหมุดกันลบ หรือเปิดใน Windows Explorer

## สถาปัตยกรรม

```text
Tauri WebView2 [React + Vite]
   ├── Tauri IPC (AppManifest + capability) ──▶ Rust Backend [commands / recorder / SQLite] ──▶ video_dir/YYYY-MM_<Month>/YYYY-MM-DD/*.mp4 (อ่านคลิปเก่า YYYY/MM/DD ได้)
   ├── HTTP/Range (127.0.0.1 + token) ────────▶ Local Media Server [axum MJPEG + MP4]
   └── Multi-WebView / Sandboxed HTTPS ───────▶ หน้าต่างเว็บงาน (unprivileged, https:// only)
```

## กติกาโดเมนและ Security

- ห้ามเก็บภาพ/วิดีโอจริง ข้อมูลลูกค้า หรือ private keys (`.pfx`, `.cer`, `.b64`) ใน repo
- ทุก Tauri command ต้องประกาศใน `src-tauri/build.rs` (`AppManifest`) และ `src-tauri/capabilities/default.json`
- หน้าต่างเว็บงาน (`work-site`) ต้องเปิดเฉพาะ `https://` และห้ามได้รับ Tauri IPC capability
- ถ้าเพิ่ม command หรือเปลี่ยนแปลง metadata contract ให้ปรับใน `docs/03-api.md` ด้วย

# Packing Cam

โปรแกรมเดสก์ท็อปสำหรับสถานีแพ็กสินค้าบน **Windows 10/11 (64-bit)** ใช้เปิดกล้อง USB หรือกล้องเครือข่าย CCTV เพื่อบันทึกวิดีโอการแพ็กสินค้าเป็น H.264 MP4 พร้อมจัดเก็บ metadata และหลักฐานยืนยันความถูกต้องใน SQLite เพื่อตรวจสอบย้อนหลัง

- **สถานะปัจจุบัน:** `v1.0.11` (Desktop-only — Tauri v2 + React 19 + Rust)
- **ความปลอดภัย:** ผ่านการทบทวนความปลอดภัย 5 รอบ ([รอบที่ 1](docs/06-security-review.md) · [รอบที่ 2](docs/07-security-review.md) · [รอบที่ 3](docs/08-security-review.md) · [รอบที่ 4](docs/09-security-review.md) · [รอบที่ 5](docs/10-security-review.md))

---

## ฟีเจอร์หลัก

### กล้องและการบันทึก (USB & CCTV)
- รองรับกล้อง USB / Webcam ผ่าน **Windows Media Foundation (`IMFSinkWriter`)** และกล้องเครือข่าย CCTV (`rtsp://`, `rtsps://`, `http://`, `https://`) ผ่าน **FFmpeg (LGPL)** ที่ bundle มาพร้อมตัวติดตั้ง
- ยิงบาร์โค้ด / QR ด้วยเครื่องสแกน USB หรือพิมพ์เลขออเดอร์เพื่อเริ่มและหยุดบันทึกวิดีโอได้ทันที
- ฝัง **เลขออเดอร์ + วันเวลาที่เดินตามคลิป + station/operator** ลงในภาพทุกเฟรม (มุมซ้ายบน) ข้อมูลยังอยู่ในภาพแม้ไฟล์ถูกเปลี่ยนชื่อหรือส่งต่อ
- ปรับความละเอียดได้ตั้งแต่ `720p` ถึง `4K`, เฟรมเรต `15–60 FPS`, และตั้งเวลาอัดสูงสุด `max_recording_minutes` (ค่าเริ่มต้น `60` นาที, สูงสุด `480` นาที)
- หยุดบันทึกอัตโนมัติเมื่อครบเวลาสูงสุด พื้นที่ดิสก์เหลือน้อยกว่า `200 MB` หรือเมื่อกล้องหลุดการเชื่อมต่อ

### ความครบถ้วนของหลักฐานและความปลอดภัย
- เขียนไฟล์ MP4 แบบ atomic (`create_new` tmp + `rename_with_retry`) พร้อมคำนวณ **SHA-256** และลงนามบันทึกด้วย **HMAC-SHA256** (คีย์ถูกเข้ารหัสด้วย Windows DPAPI)
- ระบบ `audit_log` แบบ append-only เชื่อมต่อกันด้วย hash chain พร้อมคำสั่ง `verify_audit_log` สำหรับตรวจสอบย้อนหลัง
- คลิปที่บันทึกไม่สมบูรณ์จะถูกย้ายไปยังโฟลเดอร์ `recovered/` แทนการลบทิ้ง และมีระบบ background reconciliation/import คลิปเข้า SQLite
- จัดเก็บ rotating logs (ขนาดไฟล์ละ `5 MB`) และล้างคลิปเก่าอัตโนมัติตามรอบ 30 วัน (ยกเว้นคลิปที่ปักหมุดกันลบ)
- สตรีมภาพสดและเล่นซ้ำผ่าน Local Media Server (`axum` บน `127.0.0.1:0`) พร้อม random per-session token และรองรับ HTTP Range (`206`)

### หน้าเว็บงานฝังในโปรแกรม
- ฝังหน้าเว็บงาน (`work-site`) ภายในหน้าต่างหลักด้วย **Tauri v2 Multi-WebView** (`sync_work_webview`)
- แยกสิทธิ์แบบ zero Tauri IPC capability, บังคับเปิดเฉพาะ `https://` ตาม allowlist, ปิดกั้นการดาวน์โหลด (`on_download` deny), และใช้ Strict CSP (`style-src 'self'`)

### การติดตั้ง อัปเกรด และถอนการติดตั้ง
- รองรับตัวติดตั้ง **NSIS** (`.exe` แบบ Per-User / Per-Machine) และ **WiX** (`.msi`)
- อัปเกรดทับเวอร์ชันเดิมได้โดยยังคงการตั้งค่า วิดีโอ และฐานข้อมูล SQLite ไว้
- รองรับการถอนการติดตั้งจากภายในโปรแกรมแบบ 3 ส่วน (เรียก uninstaller ด้วยสิทธิ์ UAC `runas`, ลบ Start Menu shortcut, และล้าง `$INSTDIR` โดยยังคงวิดีโอและฐานข้อมูลไว้)

---

## การติดตั้งและใช้งาน (Windows 10/11 64-bit)

1. ดาวน์โหลดตัวติดตั้ง `.exe` (NSIS) หรือ `.msi` (WiX) จากหน้า Releases และตรวจสอบค่า **SHA-256** รวมถึง **Digital Signature** (หรือติดตั้งไฟล์ `.cer` กรณีทดสอบ)
2. เปิดโปรแกรมและไปที่แท็บ **Settings** เพื่อเลือกกล้อง (USB หรือ URL ของกล้อง CCTV), กำหนดโฟลเดอร์เก็บวิดีโอ และตั้งค่า URL หน้าเว็บงาน (`https://`)
3. ใช้งานการยิงบาร์โค้ด/QR เพื่อเริ่ม-หยุดอัด หรือค้นหา เล่นซ้ำ ปักหมุด และเปิดดูไฟล์ใน Windows Explorer

**ตำแหน่งไฟล์ค่าเริ่มต้นบน Windows:**
- วิดีโอ, ฐานข้อมูล SQLite และ logs: `%LOCALAPPDATA%\PackingCam\PackingCam\data\` (logs อยู่ในโฟลเดอร์ย่อย `logs\`)
- ไฟล์ตั้งค่า: `%APPDATA%\PackingCam\PackingCam\config\`

---

## คำสั่งสำหรับนักพัฒนา

### Frontend
```bash
npm ci
npm audit --audit-level=high
npm test
npm run build
```

### Rust / Tauri Backend
```bash
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked
```

### Build ตัวติดตั้ง Windows
```bash
npx --no-install tauri build --target x86_64-pc-windows-msvc
```
> หรือสั่ง build อัตโนมัติบน Windows runner ผ่าน GitHub Actions: [`.github/workflows/build-windows.yml`](.github/workflows/build-windows.yml)

---

## เอกสาร

- [`docs/01-requirements.md`](docs/01-requirements.md) — ความต้องการของระบบ
- [`docs/02-architecture.md`](docs/02-architecture.md) — สถาปัตยกรรมระบบ
- [`docs/03-api.md`](docs/03-api.md) — สัญญา Tauri IPC commands และ metadata
- [`docs/04-security.md`](docs/04-security.md) — นโยบายความปลอดภัยและ CSP
- [`docs/05-deployment.md`](docs/05-deployment.md) — การ build, code signing และติดตั้ง
- [`docs/06-security-review.md`](docs/06-security-review.md) – [`docs/10-security-review.md`](docs/10-security-review.md) — รายงานการทบทวนความปลอดภัยรอบที่ 1–5
- [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) — ประกาศลิขสิทธิ์ซอฟต์แวร์ภายนอก (รวม FFmpeg LGPL)

---

## โครงสร้างโปรเจกต์

```text
Packing-Cam/
├── .github/workflows/build-windows.yml  # CI/CD build & release บน Windows
├── docs/                                # เอกสารสถาปัตยกรรม API และ security reviews
├── src/                                 # React 19 + Vite 7 Frontend
│   ├── components/
│   ├── utils/
│   │   └── recordingStatus.js
│   └── App.jsx
├── src-tauri/                           # Rust + Tauri v2 Desktop Backend
│   ├── capabilities/default.json        # Tauri IPC permissions
│   ├── icons/
│   ├── windows/hooks.nsh                # NSIS installer/uninstaller hooks
│   ├── build.rs                         # AppManifest & command registration
│   ├── tauri.conf.json
│   └── src/
│       ├── commands.rs                  # Tauri IPC commands
│       ├── config.rs                    # App configuration & validation
│       ├── db.rs                        # SQLite metadata & audit_log
│       ├── ffmpeg_cctv.rs               # CCTV capture via bundled FFmpeg
│       ├── integrity.rs                 # SHA-256, HMAC-SHA256 & DPAPI key
│       ├── lib.rs                       # App setup, Multi-WebView & lifecycle
│       ├── logging.rs                   # Rotating file logger (5 MB)
│       ├── media_server.rs              # Local axum HTTP/Range + MJPEG server
│       ├── overlay.rs                   # Burn-in order / time / station text on frames
│       ├── recorder.rs                  # Windows Media Foundation recorder
│       └── uninstall.rs                 # In-app uninstall helper (UAC runas)
├── LICENSE
├── THIRD_PARTY_NOTICES.md
└── package.json
```

---

## ลิขสิทธิ์

© 2026 Korraphol Dararattanasilp · ดูรายละเอียดเพิ่มเติมได้ที่ [`LICENSE`](LICENSE) และ [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)

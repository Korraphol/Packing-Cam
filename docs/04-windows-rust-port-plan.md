# 04 — แผนพอร์ตเป็นโปรแกรมติดตั้งบน Windows 64-bit (Rust + Tauri v2)

> เป้าหมาย: แปลง **Packing Cam** จากเว็บแอป + Node.js 3 processes (`vite` / `server.js` / `eflow-proxy.js`) ให้เป็นโปรแกรมเดสก์ท็อปติดตั้งบน **Windows 10/11 64-bit (`x86_64-pc-windows-msvc`)** ที่รันเป็นไฟล์เดียว เปิดใช้งานได้ทันที ไม่ต้องลง Node.js หรือรัน Terminal
>
> **หมายเหตุสถานะปัจจุบัน (อัปเดต):** เอกสารนี้บันทึกแผนเริ่มต้นตอนพอร์ตสู่ Rust/Tauri v2 · โครงสร้างที่ใช้งานจริงในปัจจุบันใช้:
> - จัดเก็บวิดีโอใน `<video_dir>/YYYY-MM_<MonthName>/YYYY-MM-DD/*.mp4` (และรองรับการอ่าน/นำเข้าคลิปเก่าแบบ `YYYY/MM/DD`)
> - กล้อง USB ผ่าน Windows Media Foundation (`IMFSinkWriter`) และกล้อง CCTV (`rtsp://`/`http://`) ผ่าน FFmpeg LGPL runtime ใน `ffmpeg\`
> - ตัวอัปเดตแบบกำหนดเองใน `src-tauri/src/updater.rs` (GitHub Releases + Ed25519 `SHA256SUMS.txt.sig` + SHA-256 + optional Authenticode `WinVerifyTrust`) แทน `tauri-plugin-updater`
> - โมดูลรายงานปัญหาและเฝ้าระวัง hang/crash ใน `src-tauri/src/issue_report/` (ข้อความ/log ไม่มีไฟล์รูปแนบ)
> - ปิดการเปิดใช้งานระบบ license แล้ว (ใช้ภายในองค์กร, MIT License)

---

## 1. สแตกที่แนะนำและเหตุผล

**แนะนำ: Tauri v2 (Rust backend) + React 19 / Vite 7 (Frontend เดิม)** target `x86_64-pc-windows-msvc`

| ทางเลือก | ข้อดี | ข้อเสีย / เหตุผลที่เลือกหรือไม่เลือก |
|---|---|---|
| **Tauri v2 + React (แนะนำ)** | Reuse UI React ที่มีอยู่ ~85–90%, installer เล็ก (~10–15 MB ไม่รวม sidecar), ใช้ WebView2 (Chromium Edge) ที่มีติด Windows 10/11, Backend Rust แข็งแรง ปลอดภัย memory ต่ำ, รองรับ Multi-WebView และ System Tray | ต้องจัดการข้อจำกัดของ WebView2 (ไม่มี `BarcodeDetector` API แบบ Chrome และอาจเจอ codec limit) |
| **Electron + Node/Rust** | Chromium เหมือนกันทุกเครื่อง, มี `BarcodeDetector` ในตัวบางเวอร์ชัน | Installer ใหญ่ (>100 MB), กิน RAM สูงกว่า, ยังต้องดูแล Node runtime |
| **Pure Rust GUI (`egui` / `iced` / `slint`)** | Binary เล็กมาก, ไม่พึ่ง WebView2 | ต้องเขียน UI ใหม่ทั้งหมด, ขาด browser engine สำหรับฝังระบบงาน (EFLOW) ซึ่งเป็นหัวใจของ layout ปัจจุบัน |

---

## 2. แผนที่การย้ายโค้ดทีละส่วน (Node.js → Rust)

### 2.1 API Server (`server/server.js`) → Tauri Commands + Local Streaming Server (`axum`)
- **CRUD & Metadata (`GET /api/health`, `GET /api/videos`, `POST /api/license`, `GET /api/license`):** ย้ายเป็น **Tauri Commands** (`#[tauri::command]`) เรียกผ่าน `invoke()` โดยตรง ไม่ต้องเปิด HTTP port สาธารณะ
- **การรับไฟล์วิดีโอขนาดใหญ่ (สูงสุด 200 MB+):** แทนที่การส่งผ่าน IPC JSON ด้วย:
  - **Local `axum` HTTP server** ฟังบน `127.0.0.1:<ephemeral_port>` (สร้าง token ต่อ session) สำหรับรับ raw upload stream (`tokio::fs::File` + `tokio_util::io::StreamReader`) และเสิร์ฟวิดีโอแบบ **HTTP Range (`206 Partial Content` / `416`)** ให้ `<video>` seek ได้ลื่นเหมือน `server.js` ปัจจุบัน หรือ
  - ใช้ Tauri Custom Protocol (`packing-video://`) ที่รองรับ Range header
- **การจัดการไฟล์ภาพนิ่ง (`captures/`):** หากยังใช้ สามารถเขียนผ่าน Tauri command หรือตัดออกถ้าโฟกัสวิดีโอเป็นหลัก

### 2.2 การตั้งค่าและการจัดเก็บ Config
- ถอดระบบ activation license ออกสำหรับเวอร์ชันใช้งานภายใน
- เก็บ config (`videoDir`, `retentionDays`, `dbFile`) ใน `%APPDATA%\PackingCam\config.json` และ SQLite ใน `%LOCALAPPDATA%\PackingCam\packing-cam.db`

### 2.3 EFLOW Embed (`server/eflow-proxy.js`) → Tauri v2 Native Multi-WebView
- **แนวทางหลัก (แนะนำ):** ใช้ **Tauri v2 Multi-WebView (`tauri::WebviewBuilder`)** สร้าง child WebView วางซ้อนในพื้นที่ฝั่งซ้ายของหน้าต่างหลัก (คำนวณ bounds ตาม `BrowserPanel`)
  - โหลด `https://cloudapp.eflowsys.com` **ตรง ๆ เป็น top-level origin ใน WebView ของตัวเอง** → ASP.NET session cookie (`SameSite=Lax; Secure`) ทำงานได้เป็น first-party โดยธรรมชาติ, **ไม่ต้อง strip CSP / `Secure` / `X-Frame-Options`** และไม่ต้องรัน proxy port 3002
- **แนวทางสำรอง (Fallback):** หากจำเป็นต้องสื่อสารข้าม DOM หรือติดข้อจำกัด resize layout สามารถพอร์ต `eflow-proxy.js` เป็น `axum` + `reqwest` บน `127.0.0.1:<ephemeral_port>` ได้เช่นกัน แต่ Native Multi-WebView ปลอดภัยกว่ามาก

### 2.4 การบันทึกวิดีโอ (`ffmpeg` เดิม) → **แบบ B: Native Windows Media Foundation (`IMFSinkWriter`)**
- **แนวทางที่เลือก (Zero FFmpeg):** ใช้ `windows` crate (`IMFSourceReader` + `IMFSinkWriter`) เปิดกล้อง USB ตรง ๆ ใน Rust และเข้ารหัส H.264 (`MFVideoFormat_H264`) ลงไฟล์ `.mp4` (`MF_MPEG4SINK_MOOV_BEFORE_MDAT`) แบบ real-time ทีละเฟรม
- **ข้อดี:**
  - **ไม่ต้องแนบ `ffmpeg.exe`:** ตัดปัญหาขนาดตัวติดตั้งและหลีกเลี่ยงลิขสิทธิ์ GPL ของ `libx264` 100%
  - **จบคลิปทันที (0 วินาที):** เขียนลง `.tmp.mp4` แล้ว `Finalize()` + atomic rename เป็นไฟล์จริงทันที ไม่ต้องรอ transcode หลังสแกนจบ
  - **Live Preview:** ส่งเฟรม JPEG ไปยัง local MJPEG stream (`/media/<token>/preview.mjpeg`) ให้ UI แสดงภาพกล้องแบบไม่หน่วง
  - **จัดเก็บแยกตามเดือน/วัน + ตรวจดิสก์:** บันทึกลง `<video_dir>/YYYY-MM_<MonthName>/YYYY-MM-DD/<order>-<YYYYMMDD>-<HHMMSS>-<mmm>-<hex8>.mp4` (รองรับคลิปเก่า `YYYY/MM/DD`) พร้อมตรวจพื้นที่ว่างด้วย Win32 `GetDiskFreeSpaceExW`

### 2.5 Retention Cleanup → `tokio::time::interval` + ปักหมุดกันลบ
- ย้าย `cleanup_expired_videos()` ไปรันใน background task (`tokio::spawn`) ตอนเปิดแอปและทุก 6 ชั่วโมง
- ลบเฉพาะคลิปที่หมดอายุและไม่ได้ **ปักหมุดกันลบ (`pinned = 1`)** รวมถึงกวาดไฟล์ชั่วคราวค้าง (`.tmp.mp4` / `.source.webm`)

### 2.6 Metadata Storage (`videos/*.json`) → SQLite (`rusqlite`) + ปุ่มเปิด Explorer
- เก็บ metadata index ใน **SQLite** (`%LOCALAPPDATA%\PackingCam\packing-cam.db`, WAL mode) พร้อม index `(order_code, created_at)` และนำเข้า `.json` sidecar เดิมอัตโนมัติ (`import_legacy_sidecars`)
- UI โหมด Desktop รองรับตั้งค่าโฟลเดอร์เก็บวิดีโอ (`set_video_dir`), ปุ่ม **"ปักหมุดกันลบ"** (`toggle_pin_video`) และปุ่ม **"เปิดใน Explorer"** (`explorer /select,<path>`)

### 2.7 โครงสร้างที่สร้างแล้วในโปรเจกต์
- `src-tauri/`: `Cargo.toml`, `build.rs`, `tauri.conf.json` (NSIS + WiX + `embedBootstrapper`), `capabilities/default.json`, `icons/` (`32x32.png`, `128x128.png`, `icon.ico`)
- `src-tauri/src/`: `main.rs`, `lib.rs`, `config.rs`, `db.rs`, `recorder.rs`, `media_server.rs`, `retention.rs`, `commands.rs`
- Frontend dual-mode: `src/lib/tauri.js`, `src/lib/api.js`, `src/components/CameraPreview.jsx`, `src/App.jsx`
- CI Build: `.github/workflows/build-windows.yml` สำหรับ build บน `windows-latest` (`x86_64-pc-windows-msvc`)

### 2.7 การสแกนบาร์โค้ด/QR บน Windows WebView2
- **ประเด็นสำคัญ:** Microsoft Edge **WebView2 บน Windows ไม่เปิด `window.BarcodeDetector` เป็นค่าเริ่มต้น** (ต่างจาก Chrome บน macOS/Android)
- **แนวทางแก้:**
  1. **กล้องสแกนบาร์โค้ด:** ใช้ **`rxing`** (Rust port ของ ZXing) ประมวลผล frame ที่ส่งมาจากกล้อง หรือใช้ `@aspect-build/zxing` / `zxing-wasm` ใน frontend เพื่อให้สแกน QR/Code128/EAN จากเว็บแคมได้ทันทีบน Windows
  2. **เครื่องยิงบาร์โค้ด USB (Keyboard Wedge / HID / Serial COM):** ปัญหาใหญ่ของการวางเว็บงาน (iframe/WebView) คู่กับกล้องคือเมื่อพนักงานคลิกเว็บงาน โฟกัสคีย์บอร์ดจะหายจากช่องสแกนของ Packing Cam → บน Rust/Windows สามารถรองรับ **USB Serial Scanner (COM port via `serialport` crate)** หรือ **Global Keyboard Hook / Raw Input (`WM_INPUT`)** สำหรับดักสแกนจากเครื่องยิงเฉพาะตัว ส่งเข้าแอปโดยตรงแม้โฟกัสจะอยู่ในเว็บงาน EFLOW

---

## 3. โครงสร้างไดเรกทอรีเป้าหมาย

```text
Packing-Cam/
├─ package.json
├─ vite.config.js
├─ src/                          # React 19 UI (ปรับเรียก Tauri API แทน fetch เมื่อรันใน desktop)
│  ├─ lib/
│  │  ├─ api.js                  # Adapter: ใช้ invoke() ใน Tauri หรือ fetch() ในโหมดเว็บ
│  │  └─ workUrl.js
│  └─ ...
└─ src-tauri/
   ├─ Cargo.toml
   ├─ build.rs
   ├─ tauri.conf.json            # Bundle config: NSIS/WiX, externalBin, WebView2
   ├─ capabilities/
   │  └─ default.json            # Tauri v2 security permissions
   ├─ icons/                     # icon.ico สำหรับ Windows
   ├─ binaries/
   │  └─ ffmpeg-x86_64-pc-windows-msvc.exe   # (เฉพาะ build แบบ LGPL ตามหัวข้อ 2.4)
   └─ src/
      ├─ main.rs
      ├─ lib.rs                  # Setup app, state, tray, background cleanup
      ├─ config.rs               # Path config, settings persistence
      ├─ db.rs                   # SQLite schema & queries (rusqlite)
      ├─ media_server.rs         # Local axum server สำหรับ upload stream + Range 206 playback
      ├─ transcode.rs            # FFmpeg runner (CREATE_NO_WINDOW)
      ├─ retention.rs            # Cleanup job ทุก 6 ชม.
      ├─ scanner.rs              # USB Serial / Barcode fallback (rxing)
      └─ webview.rs              # Native child WebView สำหรับ EFLOW
```

---

## 4. แผนการทำงานเป็นระยะ (Phased Roadmap)

### Phase 0 — เตรียมเครื่องมือและสภาพแวดล้อม Build Windows 64-bit
> **ข้อสังเกตปัจจุบัน:** เครื่องพัฒนาปัจจุบันเป็น **macOS** และยังไม่มี `cargo`/`rustc` ติดตั้งอยู่ ไม่สามารถ cross-compile Tauri Windows installer พร้อม WiX/NSIS จาก macOS ได้โดยตรงอย่างสมบูรณ์
- **ตัวเลือกที่แนะนำ:**
  1. ใช้ **GitHub Actions runner `windows-latest`** สำหรับ build `.exe`/`.msi` อัตโนมัติทุก release
  2. หรือเตรียมเครื่อง **Windows 10/11 64-bit** สำหรับ dev/build:
     - Rust toolchain (`rustup target add x86_64-pc-windows-msvc`)
     - Visual Studio Build Tools 2022 (**Desktop development with C++** + Windows 10/11 SDK)
     - Node.js 24 LTS + WebView2 Runtime
     - Tauri CLI (`@tauri-apps/cli`)
- **เกณฑ์ผ่าน:** `cargo tauri build --target x86_64-pc-windows-msvc` สร้าง template app เปล่าเป็น installer ได้

### Phase 1 — Tauri v2 Shell + Rust Parity (เทียบเท่า v1 ปัจจุบัน)
- สร้างโครง `src-tauri/` และทำ adapter `src/lib/api.js` ให้รองรับทั้ง browser dev และ Tauri runtime
- พอร์ต `license.rs` (`ed25519-dalek`) ให้ตรวจ key จาก `scripts/issue-license.mjs` ได้ตรงกัน 100%
- พอร์ต `media_server.rs` (`axum`) รองรับ upload stream 200 MB+ และ `GET /videos/:name` พร้อม Range `206`
- พอร์ต `transcode.rs` (LGPL FFmpeg + `h264_mf` / OpenH264) และ `retention.rs`
- สร้าง `db.rs` (SQLite) พร้อม migration script นำเข้า metadata เดิมจาก `videos/*.json`
- **เกณฑ์ผ่าน:** เปิดแอปบน Windows 10/11 64-bit, เลือกกล้อง USB, อัดวิดีโอ → แปลงเป็น `.mp4` → ค้นหา/เล่นย้อนหลัง/seek ได้

### Phase 2 — ประสบการณ์ใช้งานบนสถานีแพ็ก Windows
- เปลี่ยน `BrowserPanel` จาก `<iframe>` เป็น **Tauri Multi-WebView** (เมื่อรันบน Desktop) เพื่อเปิด EFLOW โดยไม่ต้องใช้ proxy
- เพิ่มตัวสแกนบาร์โค้ดที่ทำงานได้บน WebView2 (`rxing` / ZXing WASM) + รองรับเครื่องสแกน USB Serial (`COM`) หรือ global hotkey focus ช่องสแกน
- เพิ่มหน้าตั้งค่า **โฟลเดอร์เก็บวิดีโอ** (เช่น `D:\PackingCam\videos`), ป้องกันจอดับขณะอัด, และ **System Tray** (พับลงถาดระบบแทนการเผลอปิดโปรแกรม)
- เพิ่ม option เปิดโปรแกรมอัตโนมัติเมื่อเปิด Windows (`tauri-plugin-autostart`)
- **เกณฑ์ผ่าน:** พนักงานใช้งาน EFLOW ฝั่งซ้ายแล้วยิงเครื่องสแกนบาร์โค้ดเพื่อเริ่ม/จบคลิปได้ต่อเนื่องตลอดกะโดยไม่ติดปัญหา cookie หรือ focus หาย

### Phase 3 — ตัวติดตั้ง Windows 64-bit, ความเสถียร และการอัปเดต
- **Installer Format:**
  - **NSIS (`PackingCam_<ver>_x64-setup.exe`):** เหมาะสำหรับแจกจ่ายง่าย ติดตั้ง per-user หรือ per-machine ได้ รองรับ Silent Install (`/S`)
  - **WiX Toolset (`PackingCam_<ver>_x64_en-US.msi`):** เหมาะสำหรับองค์กรที่ deploy ผ่าน Group Policy / Intune
- **WebView2 Runtime Strategy:**
  - ตั้ง `webviewInstallMode: { type: "embedBootstrapper" }` หรือ `"offlineInstaller"` (กรณีเครื่องคลังสินค้าเน็ตช้า)
- **Logging & Diagnostics:** ใช้ `tracing` + `tracing-appender` เก็บ log รายวันใน `%LOCALAPPDATA%\PackingCam\logs\` (หมุนไฟล์อัตโนมัติ) พร้อมปุ่ม "เปิดโฟลเดอร์ Log" ในแท็บตั้งค่า
- **Code Signing & SmartScreen:** ลงนามดิจิทัลด้วย Authenticode Code Signing Certificate (OV/EV) เพื่อไม่ให้ Windows Defender SmartScreen บล็อกตอนติดตั้ง
- **Auto-Updater (สถานะปัจจุบัน):** ใช้ `src-tauri/src/updater.rs` แบบกำหนดเอง (ไม่ใช้ `tauri-plugin-updater`) ตรวจลายเซ็น Ed25519 ของ `SHA256SUMS.txt` + SHA-256 ของตัวติดตั้ง (+ optional Windows Authenticode) จาก GitHub Releases
- **เกณฑ์ผ่าน:** ติดตั้ง `.exe`/`.msi` บนเครื่อง Windows 10 และ Windows 11 ที่ไม่เคยลง Node.js/Rust มาก่อน ใช้งานได้ครบทุกฟังก์ชัน และ uninstall ได้สะอาด

### Phase 4 — ระบบผู้ใช้/สิทธิ์ (10–15 คน) และ Deployment ระดับสถานี
- ปิด TODO ที่ค้างเรื่อง `auth/roles สำหรับ 10–15 users`:
  - เพิ่มตาราง `operators` (รหัสพนักงาน, ชื่อ, PIN hash ด้วย `argon2`, role: `packer` / `supervisor`)
  - สลับตัวพนักงานเร็วด้วย PIN หรือสแกนบัตรพนักงาน (ไม่ต้องพิมพ์รหัสผ่านยาว)
  - บันทึก `audit_logs` (ใครเริ่ม/จบ/ลบ/ส่งออกคลิปเมื่อไหร่)
  - รองรับ sync/backup คลิปไปยัง NAS/SMB Share ในคลังสินค้า (optional)

---

## 5. ความเสี่ยงและข้อควรระวังเฉพาะ Windows

1. **WebView2 ไม่มี `BarcodeDetector`:** ห้ามคาดหวังว่าจะใช้ `window.BarcodeDetector` บน Windows WebView2 ต้องเตรียม `rxing` / ZXing WASM หรือเครื่องยิง USB ตั้งแต่ Phase 1
2. **ลิขสิทธิ์ FFmpeg (`libx264` GPL vs Proprietary):** ต้องเปลี่ยนจาก `libx264` เป็น LGPL FFmpeg (`h264_mf` / OpenH264) หรือแยกติดตั้งภายนอกก่อนแจกจ่ายเชิงพาณิชย์
3. **SmartScreen / Antivirus False Positive:** ไฟล์ `.exe` ที่ไม่ได้ทำ Code Signing มักโดน SmartScreen เตือน "Windows protected your PC"
4. **สิทธิ์การใช้งานกล้อง (Windows Privacy Settings):** หากผู้ใช้ปิด Camera access ใน Windows Settings (`ms-settings:privacy-webcam`) WebView2 จะเปิดกล้องไม่ได้ UI ควรตรวจ error `NotAllowedError` และแนะนำวิธีเปิดสิทธิ์
5. **WebView2 MediaRecorder & Codec:** ทดสอบจริงกับกล้อง USB หลายรุ่นบน Windows (โดยเฉพาะ 1080p 30fps/60fps) และตรวจสอบ bandwidth ของ USB controller หากต่อกล้องพร้อมเครื่องสแกนหลายตัวบน hub เดียวกัน

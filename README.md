# Packing Cam

โปรแกรมเดสก์ท็อปสำหรับสถานีแพ็กสินค้าบน **Windows 10/11 (64-bit)** ใช้เปิดกล้อง USB หรือกล้องเครือข่าย CCTV เพื่อบันทึกวิดีโอการแพ็กสินค้าเป็น H.264 MP4 พร้อมจัดเก็บ metadata และหลักฐานยืนยันความถูกต้องใน SQLite เพื่อตรวจสอบย้อนหลัง

- **สถานะปัจจุบัน:** `v1.0.25` (Desktop-only — Tauri v2 + React 19 + Rust · Open Source, MIT License)
- **ความปลอดภัย:** ผ่านการทบทวนความปลอดภัย 5 รอบ ([รอบที่ 1](docs/06-security-review.md) · [รอบที่ 2](docs/07-security-review.md) · [รอบที่ 3](docs/08-security-review.md) · [รอบที่ 4](docs/09-security-review.md) · [รอบที่ 5](docs/10-security-review.md))

---

## ฟีเจอร์หลัก

### กล้องและการบันทึก (USB & CCTV)
- รองรับกล้อง USB / Webcam ผ่าน **Windows Media Foundation (`IMFSinkWriter`)** และกล้องเครือข่าย CCTV (`rtsp://`, `rtsps://`, `http://`, `https://`) ผ่าน **FFmpeg (LGPL)** ที่ bundle มาพร้อมตัวติดตั้ง
- ยิงบาร์โค้ด / QR ด้วยเครื่องสแกน USB หรือพิมพ์เลขออเดอร์เพื่อเริ่มและหยุดบันทึกวิดีโอได้ทันที (รองรับคิวสแกนระหว่างบันทึกไฟล์, กันยิงซ้ำช่วงสั้น, ปุ่มเชื่อมต่อกล้องใหม่/auto-reconnect และกันเปิดโปรแกรมซ้อน)
- ฝัง **เลขออเดอร์ + วันเวลาที่เดินตามคลิป + station/operator** ลงในภาพทุกเฟรม (มุมซ้ายบน) ข้อมูลยังอยู่ในภาพแม้ไฟล์ถูกเปลี่ยนชื่อหรือส่งต่อ
- ปรับความละเอียดได้ตั้งแต่ `720p` ถึง `4K`, เฟรมเรต `15–60 FPS`, และตั้งค่า `retentionDays`, `maxRecordingMinutes` (ค่าเริ่มต้น `60` นาที, สูงสุด `480` นาที) และ opt-in `autoCleanupMinFreeGb` ได้ในหน้า **ตั้งค่า** พร้อมประมาณการชั่วโมงที่อัดได้
- จัดเก็บไฟล์คลิปแยกตามเดือนของปีและวันที่แบบกล้องวงจรปิด (`YYYY-MM_<MonthName>/YYYY-MM-DD/*.mp4` เช่น `2026-12_December/2026-12-01/`) พร้อมปฏิทินเลือกดูตามเดือน/วันที่ ค้นหาจากเลขออเดอร์/ผู้บันทึก/สถานี และกรองช่วงวันที่ได้ในหน้าประวัติ (รองรับคลิปเก่า `YYYY/MM/DD` ด้วย)
- หยุดบันทึกอัตโนมัติเมื่อครบเวลาสูงสุด พื้นที่ดิสก์เหลือน้อยกว่า `200 MB` หรือเมื่อกล้องหลุดการเชื่อมต่อ

### ความครบถ้วนของหลักฐานและความปลอดภัย
- เขียนไฟล์ MP4 แบบ atomic (`create_new` tmp + `rename_with_retry`) พร้อมคำนวณ **SHA-256** และลงนามบันทึกด้วย **HMAC-SHA256** (คีย์ถูกเข้ารหัสด้วย Windows DPAPI)
- ระบบ `audit_log` แบบ append-only เชื่อมต่อกันด้วย hash chain พร้อมคำสั่ง `verify_audit_log` สำหรับตรวจสอบย้อนหลัง
- คลิปที่บันทึกไม่สมบูรณ์จะถูกย้ายไปยังโฟลเดอร์ `recovered/` แทนการลบทิ้ง และมีระบบ background reconciliation/import คลิปเข้า SQLite
- จัดเก็บ rotating logs (ขนาดไฟล์ละ `5 MB`) และล้างคลิปเก่าอัตโนมัติตามรอบ 30 วัน (ยกเว้นคลิปที่ปักหมุดกันลบ)
- สตรีมภาพสดและเล่นซ้ำผ่าน Local Media Server (`axum` บน `127.0.0.1:0`) พร้อม random per-session token และรองรับ HTTP Range (`206`)

### หน้าจอแบบโปรแกรมเดสก์ท็อป
- แถบเมนูด้านซ้าย 3 หน้า: **สถานี** (เว็บงาน + กล้อง/สแกน/คลิปล่าสุด), **คลิป** (ตารางคลิปย้อนหลัง + เล่น/ตรวจ SHA-256/ปักหมุด/ส่งออก) และ **ตั้งค่า** (แบ่งหมวดแบบ Windows Settings) พร้อม status bar ด้านล่าง (สถานะกล้อง, ความละเอียด, สถานี/ผู้บันทึก, พื้นที่ดิสก์, เวอร์ชัน)
- ธีม **สว่าง / มืด / ตามระบบ** — สลับได้จากปุ่มในแถบเมนูหรือ ตั้งค่า → ลักษณะที่ปรากฏ (จำค่าไว้ในเครื่อง และปรับสี title bar ของ Windows ให้ตรงกับธีม)
- คีย์ลัด `Ctrl+1` / `Ctrl+2` / `Ctrl+3` สลับหน้า, ปุ่มลูกศร ↑ ↓ เลื่อนระหว่างคลิปในหน้าคลิป และเมื่อโฟกัสหลุดจากช่องสแกน (เช่นหลังกดปุ่ม) ตัวอักษรจากเครื่องสแกนจะถูกส่งเข้าช่องสแกนอัตโนมัติ
- ระหว่างอัดคลิป ทุกหน้าจะแสดงแถบสถานะการบันทึกพร้อมปุ่ม **จบคลิป**

### หน้าเว็บงานฝังในโปรแกรม
- ฝังหน้าเว็บงาน (`work-site`) ภายในหน้าต่างหลักด้วย **Tauri v2 Multi-WebView** (`sync_work_webview`)
- แยกสิทธิ์แบบ zero Tauri IPC capability, บังคับเปิดเฉพาะ `https://` ตาม allowlist, ปิดกั้นการดาวน์โหลด (`on_download` deny), และใช้ Strict CSP (`style-src 'self'`)

### รายงานปัญหา (GitHub Issues)
- กด **รายงาน** บนแถบเมนูซ้าย หรือหน้า **ตั้งค่า → รายงานปัญหา** เพื่อส่งรายงานข้อความ/log เข้า GitHub Issues (มีข้อความแจ้งเตือนว่าเป็นสาธารณะและต้องกดยืนยันความยินยอมก่อนส่ง) พร้อม log การทำงานล่าสุด ข้อมูลเครื่อง (ชื่อเครื่อง ยี่ห้อ/รุ่น CPU RAM) เวอร์ชัน Windows/WebView2 และสถานะโปรแกรม/กล้อง
- เมื่อโปรแกรมเกิด panic, ค้าง (หน้าต่างหรือหน้าจอไม่ตอบสนอง > 20–30 วินาที), ปิดตัวเองโดยไม่ได้ตั้งใจ (ตรวจตอนเปิดครั้งถัดไป), เปิดไม่ขึ้น หรือหน้าจอเกิดข้อผิดพลาด ระบบจะแสดงแถบแจ้งเตือนและป้ายจำนวนบนปุ่ม **รายงาน** (ไม่เด้งหน้าต่างทับระหว่างงานเพื่อไม่ให้แย่งรหัสจากเครื่องสแกน) ให้ผู้แพ็กกดเปิดรายงานเองเมื่อสะดวก
- ปิดบังเลขออเดอร์ (ทั้งที่อยู่ใน DB, ออเดอร์ที่กำลังอัด/รอคิว และรูปแบบรหัสออเดอร์ทั่วไป), ชื่อผู้บันทึก, ชื่อเครื่อง/สถานี, โฟลเดอร์วิดีโอ และชื่อผู้ใช้ Windows ก่อนส่ง (เปิดเป็นค่าเริ่มต้นเพราะ repo เป็นสาธารณะ) · รหัสผ่าน/Token (รวม query parameter `?pwd=`/`?token=`) ถูกปิดบังเสมอ
- ส่งตรงเข้า GitHub Issues อัตโนมัติโดยไม่ต้องตั้งค่า Token ที่เครื่องสถานีผ่าน **Cloudflare Worker Issue Relay** ([`docs/13-issue-relay-setup.md`](docs/13-issue-relay-setup.md) · ผูก URL ใน `PACKING_CAM_ISSUE_ENDPOINT` ตอน build หรือตั้ง override ในหน้าตั้งค่า) · รองรับ fine-grained GitHub Token รายสถานีเก็บด้วย DPAPI และมี fallback บันทึกไฟล์รายงานพร้อมเปิดหน้า GitHub ให้ส่งเองเมื่อไม่มีตัวกลาง/Token
- ส่งเองแบบไม่ผ่าน GitHub: ปุ่ม **บันทึก log เป็นไฟล์...** (ในหน้าต่างรายงาน และ **ตั้งค่า → รายงานปัญหา → ดึง log ออกมาเป็นไฟล์**) ให้เลือกที่บันทึกเอง เช่น Desktop หรือแฟลชไดรฟ์ ได้ไฟล์ `.txt` ที่มีข้อมูลเครื่องและ log ทั้งหมด (ปิดบังข้อมูลตามการตั้งค่าเดียวกัน) แล้วส่งต่อทาง LINE หรืออีเมล

### การติดตั้ง อัปเกรด และถอนการติดตั้ง
- รองรับตัวติดตั้ง **NSIS** (`.exe` แบบ Per-User / Per-Machine) และ **WiX** (`.msi`)
- ตรวจหาและอัปเดตเวอร์ชันใหม่ได้จากภายในโปรแกรมในคลิกเดียว (ตรวจลายเซ็น **Ed25519** จาก `SHA256SUMS.txt.sig` ด้วยกุญแจที่ฝังตอน build รวมถึงกุญแจสำรอง และตรวจค่า **SHA-256** ก่อนติดตั้งทับอัตโนมัติ พร้อมรองรับการตรวจ Windows Authenticode เสริมเมื่อตั้งค่า `PACKING_CAM_SIGNER_THUMBPRINT`; ช่อง `updateRepo` ถูกล็อกให้อ่านอย่างเดียวใน UI และจะปิดตัวอัปเดตในแอปอัตโนมัติหากไม่มีกุญแจ/thumbprint ฝังไว้)
- อัปเกรดทับเวอร์ชันเดิมได้โดยยังคงการตั้งค่า วิดีโอ และฐานข้อมูล SQLite ไว้ (หมายเหตุ: สถานีที่ยังใช้ `v1.0.15` หรือเก่ากว่าต้องอัปเกรดด้วยมือตามคู่มือใน [`docs/05-self-signed-code-signing.md`](docs/05-self-signed-code-signing.md))
- รองรับการถอนการติดตั้งจากภายในโปรแกรมแบบ 3 ส่วน (เรียก uninstaller ด้วยสิทธิ์ UAC `runas`, ลบ Start Menu shortcut, และล้าง `$INSTDIR` โดยยังคงวิดีโอและฐานข้อมูลไว้)

---

## การติดตั้งและใช้งาน (Windows 10/11 64-bit)

1. ดาวน์โหลดตัวติดตั้ง `.exe` (NSIS) หรือ `.msi` (WiX) จากหน้า Releases และตรวจสอบค่า **SHA-256** กับ `SHA256SUMS.txt` รวมถึงลายเซ็น Ed25519 (`SHA256SUMS.txt.sig`) ด้วย `node scripts/release-signing-key.mjs verify` (และตรวจสอบ **Digital Signature** / ติดตั้ง `.cer` เพิ่มเติมเฉพาะเมื่อ release นั้นลงนาม Authenticode)
2. เปิดโปรแกรมและไปที่หน้า **ตั้งค่า** (เมนูด้านซ้ายล่าง หรือ `Ctrl+3`) เพื่อเลือกกล้อง (USB หรือ URL ของกล้อง CCTV), กำหนดโฟลเดอร์เก็บวิดีโอ และตั้งค่า URL หน้าเว็บงาน (`https://`)
3. ใช้งานการยิงบาร์โค้ด/QR เพื่อเริ่ม-หยุดอัด หรือค้นหา เล่นซ้ำ ปักหมุด และเปิดดูไฟล์ใน Windows Explorer

**ตำแหน่งไฟล์ค่าเริ่มต้นบน Windows:**
- วิดีโอ, ฐานข้อมูล SQLite และ logs: `%LOCALAPPDATA%\PackingCam\PackingCam\data\` (logs อยู่ในโฟลเดอร์ย่อย `logs\`)
- ไฟล์ตั้งค่า: `%APPDATA%\PackingCam\PackingCam\config\`

---

## คำสั่งสำหรับนักพัฒนา

### Frontend & Issue Relay
```bash
npm ci
npm audit --audit-level=high
npm test
npm run test:relay
npm run build
```

ดูหน้าจอใน browser ปกติโดยไม่ต้องมี backend (ใช้ตัวจำลอง `src/dev/tauriMock.js` ซึ่งไม่ถูกรวมใน production build):

```bash
npm run dev
```

แล้วเปิด `http://localhost:5173/?mock`

### Rust / Tauri Backend
```bash
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked
```

### Build ตัวติดตั้ง Windows
```bash
npx --no-install tauri build --target x86_64-pc-windows-msvc
```
> หรือสั่ง build อัตโนมัติบน Windows runner ผ่าน GitHub Actions: [`.github/workflows/build-windows.yml`](.github/workflows/build-windows.yml) (และ CI ตรวจ test/clippy ทุก push/PR ที่ [`.github/workflows/ci.yml`](.github/workflows/ci.yml))

---

## เอกสาร

- [`docs/01-requirements.md`](docs/01-requirements.md) — ความต้องการของระบบ
- [`docs/02-architecture.md`](docs/02-architecture.md) — สถาปัตยกรรมระบบ
- [`docs/03-api.md`](docs/03-api.md) — สัญญา Tauri IPC commands และ metadata
- [`docs/04-windows-rust-port-plan.md`](docs/04-windows-rust-port-plan.md) — แผนพอร์ตระบบสู่ Windows + Rust
- [`docs/05-self-signed-code-signing.md`](docs/05-self-signed-code-signing.md) — การ build, code signing และติดตั้งใบรับรอง
- [`docs/06-security-review.md`](docs/06-security-review.md) – [`docs/10-security-review.md`](docs/10-security-review.md) — รายงานการทบทวนความปลอดภัยรอบที่ 1–5
- [`docs/11-code-review.md`](docs/11-code-review.md) — รายงานตรวจบั๊กและจุดที่ควรแก้ไข รอบที่ 6 (v1.0.12)
- [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) — ประกาศลิขสิทธิ์ซอฟต์แวร์ภายนอก (รวม FFmpeg LGPL)

---

## โครงสร้างโปรเจกต์

```text
Packing-Cam/
├── .github/workflows/
│   ├── build-windows.yml                # CI/CD build & release บน Windows
│   └── ci.yml                           # Windows tests + clippy ทุก push/PR
├── docs/                                # เอกสารสถาปัตยกรรม API, signing และ security reviews
├── relay/cloudflare-worker/             # Cloudflare Worker Issue Relay (GitHub App / PAT + daily cap)
├── scripts/                             # release-signing-key.mjs, check-notices.mjs, windows-self-sign.ps1
├── src/                                 # React 19 + Vite 7 Frontend
│   ├── components/                      # NavRail, StatusBar, CapturePanel, HistoryView, SettingsView, ...
│   ├── dev/tauriMock.js                 # Backend จำลองสำหรับ `npm run dev` + `?mock` (dev เท่านั้น)
│   ├── hooks/useTheme.js                # ธีมสว่าง/มืด/ตามระบบ + title bar ของ Windows
│   ├── lib/
│   │   ├── api.js
│   │   ├── format.js
│   │   ├── issueReport.js
│   │   ├── kedmanee.js
│   │   ├── recordingStatus.js
│   │   ├── scanMachine.js
│   │   └── theme.js
│   ├── styles.css                       # Design tokens (light/dark) + layout
│   └── App.jsx
├── src-tauri/                           # Rust + Tauri v2 Desktop Backend
│   ├── capabilities/default.json        # Tauri IPC permissions
│   ├── icons/
│   ├── nsis/hooks.nsh                   # NSIS installer/uninstaller hooks
│   ├── build.rs                         # AppManifest & command registration
│   ├── tauri.conf.json
│   └── src/
│       ├── commands.rs                  # Tauri IPC commands
│       ├── config.rs                    # App configuration & validation
│       ├── db.rs                        # SQLite metadata, MAC v2 & audit_log HWM
│       ├── integrity.rs                 # SHA-256, HMAC-SHA256 & DPAPI keyring
│       ├── issue_report/                # Issue report, redaction, watchdog & log export
│       ├── lib.rs                       # App setup, Multi-WebView & lifecycle
│       ├── logging.rs                   # Rotating file logger (5 MB)
│       ├── media_server.rs              # Local axum HTTP/Range + MJPEG server
│       ├── overlay.rs                   # Burn-in order / time / station text on frames
│       ├── recorder.rs                  # Windows Media Foundation & CCTV recorder
│       ├── retention.rs                 # Retention, orphan recovery & low-disk policy
│       ├── uninstall.rs                 # In-app uninstall helper (UAC runas)
│       └── updater.rs                   # Custom GitHub Releases updater (Ed25519 + SHA-256 + Authenticode)
├── LICENSE
├── THIRD_PARTY_NOTICES.md
└── package.json
```

---

## License

Packing Cam is free and open-source software developed by **Korraphol Dararattanasilp** and licensed under the **MIT License**.

Copyright (c) 2026 Korraphol Dararattanasilp — see [`LICENSE`](LICENSE) for the full license text and [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) for third-party open-source components (including FFmpeg under GNU LGPL-2.1-or-later).

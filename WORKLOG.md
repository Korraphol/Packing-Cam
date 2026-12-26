# WORKLOG — Packing Cam

## [2026-11-27] Hermes | scaffold — โครงเริ่มต้น

- สร้างโครง React 19 + Vite 7 + Node 24 API
- หน้า camera preview + ปุ่มถ่ายภาพ
- API `GET /api/health` และ `POST /api/captures`
- บันทึกภาพลง `captures/` พร้อมจำกัดขนาด
- เพิ่ม test health/capture
- เพิ่ม docs/RULES/AGENTS/TODO
- `npm install` — 83 packages, 0 vulnerabilities
- `npm test` — 3 passed, 0 failed
- `npm run build` — success (31 modules)
- ผล: scaffold พร้อมใช้งาน; P0 ยังรอคำตอบจากเจ้าของโปรเจกต์

## [2026-11-27] Hermes | parked — รอทำต่อด้วย Antigravity

- บันทึกสถานะพักงานลง `TODO.md` และ Obsidian note
- งานถัดไป: ตอบ P0 6 ข้อก่อน แล้วค่อยเพิ่ม metadata/barcode/retention/offline
- Antigravity ใช้ prompt ภาษาอังกฤษ; UI ภาษาไทย
- ยังไม่ commit งานใด ๆ

## [2026-11-27] Hermes | video flow — barcode start/stop

- เปลี่ยน flow หลักเป็นสแกนบาร์โค้ด/QR เริ่มอัดวิดีโอ และสแกนซ้ำเพื่อจบคลิป
- เพิ่ม `MediaRecorder` บน stream กล้อง
- เพิ่ม `POST /api/videos` รับ raw webm/mp4 + `order` + `duration`
- บันทึกไฟล์ใน `videos/` พร้อม metadata JSON sidecar
- เพิ่ม `GET /videos/<file>` สำหรับ preview/download
- เพิ่ม fallback input สำหรับเครื่องสแกน/เบราว์เซอร์ที่ไม่มี BarcodeDetector
- `npm test` — 5 passed, 0 failed
- `npm run build` — success
- ตรวจหน้าเว็บ dev server: flow/input/ปุ่มแสดงครบ
- P0-1/P0-2 answered; P0-3..6 ยังค้าง

## [2026-11-27] Hermes | embedded work browser

- เพิ่ม panel "เว็บงาน" ฝั่งขวา ใช้ iframe เปิดระบบงานโดยไม่ต้องสลับแท็บ
- มี URL bar, โหลดใหม่ และปุ่มเปิดแท็บใหม่
- จำกัด sandbox ของ iframe
- ข้อจำกัด: เว็บที่ตั้ง X-Frame-Options/CSP ไม่สามารถฝังได้; ต้องใช้แท็บใหม่หรือ Electron/Tauri ในอนาคต
- `npm test` — 5 passed, 0 failed
- `npm run build` — success
- ตรวจหน้าเว็บ: panel/iframe/URL input แสดงและเปิด example.com ได้

## [2026-11-27] Hermes | MP4 output

- เปลี่ยน output เป็น `.mp4` ทุกไฟล์
- MediaRecorder พยายามบันทึก MP4 ก่อน; ถ้าไม่รองรับค่อยใช้ WebM
- Server แปลง WebM → MP4 (H.264, yuv420p, faststart) ด้วย ffmpeg
- เก็บ `source_mime` ใน metadata
- เพิ่ม test แปลง WebM → MP4 (ข้ามถ้าไม่มี ffmpeg)
- ตรวจจริง: ไฟล์ `ORD-LIVE-TEST-...mp4`, codec h264 320×240
- `npm test` — 10 passed, 0 failed
- `npm run build` — success

## [2026-11-27] Hermes | proxy crash guard

- พบ proxy crash `ERR_HTTP_HEADERS_SENT` เมื่อ upstream error หลัง response เริ่มส่งแล้ว
- เพิ่ม guard ใน `sendGatewayError` (headersSent/writableEnded)
- เพิ่ม abort/close cleanup และ error handling ของ upstream response
- restart dev ครบ 3 services; proxy ยังรับ request ได้
- `node --check server/eflow-proxy.js` — ผ่าน
- `npm test` — 9 passed, 0 failed

## [2026-11-27] Hermes | security review round 2

- รีวิว v1.0.3 หลังตัด web stack/EFLOW proxy ออก
- ไม่พบ Critical/High ใหม่; พบ Medium 4 และ Low 4
- รายงานที่ `docs/07-security-review.md`
- ตรวจ `npm ci` / `npm test` — 5 passed / `npm run build` ผ่าน / `npm audit` 0
- ยังไม่ได้รัน `cargo test`/`cargo audit` เพราะเครื่องนี้ไม่มี cargo
- ข้อเสนอหลัก: จำกัด main navigation, แยก signing job, canonicalize media/Explorer, allowlist work-site, ตรวจ SHA, validate `db_file`

## [2026-11-27] Hermes | order-based video filenames

- เปลี่ยนชื่อไฟล์วิดีโอจาก `order-stamp-random` เป็น `order-YYYYMMDD-HHMMSS-mmm`
- ตัวอย่าง: `ORD-123-20261127-123457-963.webm`
- ใช้ millisecond ต่อท้ายเพื่อกันชื่อชนกันเมื่อบันทึกในวินาทีเดียวกัน
- อัปเดต test regex และ docs/03-api
- `npm test` — 9 passed, 0 failed
- ตรวจ API จริง: ไฟล์ออกมาเป็น `videos/ORD-NAME-TEST-20261127-123457-963.webm`

## [2026-11-27] Hermes | camera status moved

- ย้าย badge สถานะกล้องออกจาก header ไปอยู่ในการ์ดกล้อง
- เพิ่มแถว "สถานะกล้อง" เหนือ preview
- header เหลือเฉพาะชื่อแอป
- `npm run build` — success
- ตรวจด้วย DOM: header ไม่มี `.status` แล้ว, badge อยู่ที่ side column

## [2026-11-27] Hermes | auto-fill + fullscreen web

- desktop ใช้ `height:100vh` และให้ browser panel เติมพื้นที่ที่เหลือ
- side column เลื่อนภายในได้ ไม่ดันความสูงหน้า
- เพิ่มปุ่ม "เต็มจอ" / "ออกเต็มจอ" ด้วย Fullscreen API
- fullscreen ทำให้ iframe เต็ม viewport
- วัดที่ 1440×900: app 900px, browser frame 974×607px, ไม่มี page scroll
- `npm run build` — success

## [2026-11-27] Hermes | slim work browser header

- ตัด `WORK BROWSER` + หัวข้อ `เว็บงาน` แบบเดิม + ข้อความ proxy ออก
- เหลือแถบเครื่องมือบาง: ชื่อเว็บงาน · โหลดใหม่ · เปิดแท็บใหม่
- ตัด URL/ปุ่มซ้ำใต้ iframe ออก
- เพิ่มความสูง iframe เป็น `min(76vh, 780px)` (min 560px)
- `npm run build` — success
- ตรวจหน้าเว็บ: header เหลือแถบเดียว, iframe โหลด eflow ผ่าน proxy

## [2026-11-27] Hermes | saved work URL in settings

- ย้ายช่อง URL ของเว็บงานออกจาก BrowserPanel ไปแท็บ "ตั้งค่า"
- บันทึกลิงก์ลง `localStorage` key `packing-cam.work-url`
- เปิดแอปครั้งถัดไปโหลดลิงก์เดิมอัตโนมัติ
- เพิ่มปุ่มล้างลิงก์
- ค่า eflow ยัง map ไป proxy `localhost:3002` อัตโนมัติ
- `npm test` — 9 passed, 0 failed
- `npm run build` — success
- ตรวจซ้ำ: รีโหลดหน้าแล้ว iframe ยังชี้ `http://localhost:3002/`

## [2026-11-27] Hermes | footer + license system

- เพิ่ม footer: © 2026 Korraphol Dararattanasilp · Packing Cam v0.1.0
- เพิ่ม `LICENSE` แบบ proprietary
- เพิ่ม license key แบบ Ed25519 (public key ใน `server/license-public.pem`)
- private key เก็บที่ `~/.packing-cam-license-private.pem` (ไม่เข้า git)
- เพิ่ม API `GET/POST /api/license` และ UI ในแท็บตั้งค่า
- `LICENSE_ENFORCE=true` บล็อกการบันทึกภาพ/วิดีโอถ้า license ไม่ valid
- เพิ่ม `npm run license:issue`
- `npm test` — 9 passed, 0 failed
- `npm run build` — success

## [2026-11-27] Hermes | EFLOW iframe reload fix

- อาการ: หน้า login `cloudapp.eflowsys.com` ใน iframe กระพริบ/reload ไม่หยุด
- วัดด้วย CDP: iframe `performance.timeOrigin` เปลี่ยนทุก ~3 วินาที
- พบ request `/cm_login/addheaderChange` ไม่มี cookie และ response script สั่ง navigate กลับ `/cm_login/index`
- สาเหตุ: `ASP.NET_SessionId` เป็น `SameSite=Lax`; iframe เป็นคนละ site จึงไม่ส่ง cookie
- เพิ่ม `server/eflow-proxy.js` reverse proxy เฉพาะโดเมนนี้ ให้ iframe ใช้ `http://localhost:3002` ซึ่งเป็น site เดียวกับแอป
- `BrowserPanel` map URL ของ eflow ไป proxy อัตโนมัติ; `npm run dev` start proxy เพิ่ม
- ตรวจซ้ำ: iframe โหลด `/cm_login/index` และ `timeOrigin` นิ่ง, มี `#mulUN`/`#mulPW`
- `npm test` — 5 passed, 0 failed
- `npm run build` — success

## [2026-11-27] Hermes | settings tab + non-sticky layout

- เอาแถบปุ่มล็อค UI ออก
- ย้ายกล้อง/ความละเอียด/FPS/ผู้บันทึก/สถานี ไปอยู่ในแท็บ "ตั้งค่า"
- เหลือแท็บ "กล้อง" สำหรับ preview/สแกน/คลิป
- เอา sticky ออกจาก camera card; ตำแหน่งไม่เลื่อนตาม scroll
- `npm test` — 5 passed, 0 failed
- `npm run build` — success
- ตรวจ UI: มี 2 แท็บ, ไม่มีปุ่มล็อค, position=static

## [2026-11-27] Hermes | camera resolution/FPS + UI lock

- เพิ่ม preset ความละเอียด 720p / 1080p / 1440p / 4K
- เพิ่ม FPS 15 / 24 / 30 / 60
- ใช้ `getUserMedia` constraints `width/height/frameRate` แบบ ideal
- แสดงค่าจริงจาก track settings
- เพิ่มปุ่มล็อค UI: ล็อค device/ความละเอียด/FPS/operator/station
- ส่ง width/height/fps ไป metadata ของวิดีโอ
- `npm test` — 5 passed, 0 failed
- `npm run build` — success
- ตรวจ UI: select แสดงค่าครบ และล็อค/ปลดล็อคทำงานจริง

## [2026-11-27] Hermes | browser-first layout

- ย้าย BrowserPanel ไปคอลัมน์หลักขนาดใหญ่
- ย่อกล้องเป็นคอลัมน์ข้าง 300px และ sticky บน desktop
- ย่อ preview กล้องเป็น 4:3, ฟอร์มผู้บันทึก/สถานีเป็นคอลัมน์เดียว
- จำกัดความสูง history ภายในกล้อง + scroll
- จอแคบกว่า 820px กลับเป็น stacked
- `npm test` — 5 passed, 0 failed
- `npm run build` — success
- ตรวจ layout ที่ 1440px: browser ~742px, camera ~300px

## [2026-11-27] Hermes | search + retention + operator

- เพิ่มช่องผู้บันทึกและสถานี
- เพิ่ม `GET /api/videos?order=&limit=` สำหรับค้นหาคลิป
- เพิ่มรายการคลิปย้อนหลัง + ค้นหาเลขออเดอร์
- เพิ่ม retention 30 วัน; cleanup ตอน start และทุก 6 ชม.
- เพิ่ม `RETENTION_DAYS` ใน `.env.example`
- P0 ทั้ง 6 ข้อ answered
- `npm test` — 5 passed, 0 failed
- `npm run build` — success


## [2026-11-27] Antigravity | review fixes + Windows Rust port plan — แก้บั๊กหลักและทำแผนพอร์ต Windows 64-bit (Rust/Tauri v2)

- แก้ `vite.config.js` เพิ่ม proxy `/videos` ไปยัง API server และอัปเดต `package.json` ให้ `server`/`proxy` โหลด `.env` ด้วย `--env-file-if-exists=.env`
- แก้ `server/eflow-proxy.js` ให้ `rewriteReferer` แปลงต้นทาง `proxyOrigin` → `https://cloudapp.eflowsys.com`, ลบ import ที่ไม่ใช้ และรวม error handler ของ `upstreamRes`
- ปรับ `server/license.js` ให้อ่าน `LICENSE_FILE` / `LICENSE_ENFORCE` แบบ dynamic พร้อม cache public key
- อัปเกรด `server/server.js`: stream upload ลงไฟล์ชั่วคราวแทน buffer ใน RAM, stream download + รองรับ `HEAD` และ `Range` (`206`/`416`), ลบไฟล์ชั่วคราวค้างใน `cleanupOldVideos()`, เพิ่ม log เมื่อ `ffmpeg` ล้มเหลว, และเสิร์ฟ `dist/` ในโหมด production
- ปรับปรุง frontend: `src/lib/workUrl.js` กรองเฉพาะ `http:`/`https:`, `src/App.jsx` จำค่าตั้งค่ากล้อง/ผู้บันทึก/สถานีลง `localStorage`, เช็ก license ก่อนอัด, เพิ่ม cooldown 2.5 วินาที + ตรวจรหัสตรงกันสำหรับ `BarcodeDetector`, เพิ่มปุ่มจบคลิปบนแท็บตั้งค่า, และล้าง CSS ค้างใน `src/styles.css`
- เพิ่มและแยก test ใน `server/server.test.js` (ใช้ temp dir แยก), `server/eflow-proxy.test.js`, และ `src/lib/workUrl.test.js`
- เขียนแผนพอร์ตเป็นโปรแกรมติดตั้ง Windows 64-bit ด้วย Rust (Tauri v2) ใน `docs/04-windows-rust-port-plan.md` และอัปเดต `docs/03-api.md`, `README.md`, `AGENTS.md`, `TODO.md`
- `npm test` — 18 passed, 0 failed, 0 skipped (`node --test server/*.test.js src/lib/*.test.js`)
- `npm run build` — success (35 modules, `dist/` built in 316ms)

## [2026-11-27] Antigravity | Rust + Tauri v2 Windows 64-bit port (Option B) — วางโครงเดสก์ท็อปและตัวติดตั้ง Windows

- สร้างโครง `src-tauri/` สำหรับ **Tauri v2 + Rust** target `x86_64-pc-windows-msvc` (ตัวติดตั้ง NSIS `.exe` และ WiX `.msi` พร้อม `embedBootstrapper`)
- พัฒนา backend Rust แบบ **Option B (Zero FFmpeg)**:
  - `src-tauri/src/recorder.rs` — เปิดกล้องและบันทึก H.264 `.mp4` โดยตรงผ่าน Windows Media Foundation (`IMFSourceReader` + `IMFSinkWriter`) พร้อมส่ง live JPEG preview
  - `src-tauri/src/media_server.rs` — local `axum` server สำหรับ `/media/<token>/preview.mjpeg` และ video streaming (`HEAD` + `Range` `206`/`416`)
  - `src-tauri/src/db.rs` — SQLite (WAL mode) สำหรับค้นหาเร็ว, สถานะ `pinned`, และนำเข้า `.json` sidecar เดิมอัตโนมัติ
  - `src-tauri/src/license.rs` — ตรวจ Ed25519 license (`ed25519-dalek`) เข้ากันได้กับ `scripts/issue-license.mjs` และ `server/license-public.pem`
  - `src-tauri/src/retention.rs` & `config.rs` & `commands.rs` — จัดเก็บแยกวัน `YYYY/MM/DD/`, ตรวจพื้นที่ว่าง (`GetDiskFreeSpaceExW`), ลบคลิปหมดอายุที่ไม่ถูกปักหมุดทุก 6 ชม., เปิดโฟลเดอร์ใน Explorer, และตั้งค่าโฟลเดอร์ปลายทาง
- อัปเดต frontend ให้ทำงานได้ทั้งโหมดเว็บและโหมด Desktop (`src/lib/tauri.js`, `src/lib/api.js`, `src/components/CameraPreview.jsx`, `src/App.jsx`, `src/styles.css`)
- เพิ่ม GitHub Actions workflow `.github/workflows/build-windows.yml` สำหรับ build บน `windows-latest` และอัปเดต `docs/04-windows-rust-port-plan.md`, `TODO.md`, `README.md`
- `npm test` — 20 passed, 0 failed, 0 skipped (รวม `src/lib/tauri.test.js`)
- `npm run build` — success (36 modules, `dist/` built in 309ms)
- หมายเหตุ: เครื่องพัฒนาปัจจุบันเป็น macOS และยังไม่มี `cargo`/`rustc` จึงยังไม่ได้รัน `cargo test` และ `tauri build` จริง — ต้องรันบน Windows 64-bit หรือ GitHub Actions `windows-latest`

## [2026-11-27] Antigravity | macOS Rust test + Windows x64 cross-compile verification — ตรวจ Rust และ cross-compile Windows บน macOS

- ติดตั้ง `rustup` (Rust `1.100.0`), `llvm` (`clang-cl`, `llvm-rc`), `lld` (`lld-link`), target `x86_64-pc-windows-msvc` และ `cargo-xwin v0.24.2`
- ปรับ `src-tauri/Cargo.toml` ย้าย `jpeg-encoder` ไปอยู่ใต้ `[target.'cfg(windows)'.dependencies]` และเพิ่ม `#[cfg_attr(not(target_os = "windows"), allow(dead_code))]` ใน `src-tauri/src/recorder.rs` เพื่อกำจัด warning บน macOS
- `cargo test --manifest-path src-tauri/Cargo.toml` (macOS) — 6 passed, 0 failed, 0 warnings (`config`, `license`, `db`, `media_server`)
- `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — ผ่าน (0 errors, 0 warnings)
- `cargo xwin build --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — คอมไพล์และลิงก์ได้ `packing-cam.exe` (Windows 64-bit PE32+ executable) สำเร็จ

## [2026-11-27] Antigravity | release v1.0.0 — เตรียมแพ็คเกจ Windows 64-bit และ GitHub Release

- ปรับเวอร์ชันเป็น `1.0.0` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json` และ footer ใน `src/App.jsx`
- อัปเกรด `.github/workflows/build-windows.yml` เพิ่มสิทธิ์ `contents: write` และ step สร้าง/อัปเดต GitHub Release อัตโนมัติพร้อมแนบตัวติดตั้ง `.exe` (NSIS) และ `.msi` (WiX) เมื่อ push tag `v*`
- `npm test` — 20 passed, 0 failed, 0 skipped
- `npm run build` — success (36 modules, `dist/` built in 332ms)
- `cargo test --manifest-path src-tauri/Cargo.toml` — 6 passed, 0 failed, 0 warnings
- `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — ผ่าน (0 errors, 0 warnings)

## [2026-11-27] Antigravity | remove license + add internal self-signed code signing — ถอดระบบ license และเพิ่ม Self-Signed Code Signing ใช้ภายใน

- ถอดระบบ license activation ออกทั้งหมดทั้งฝั่ง Node.js/React (`server/license.js`, `server/license.test.js`, `server/license-public.pem`, `scripts/issue-license.mjs`, `src/components/LicenseSettings.jsx`) และฝั่ง Rust (`src-tauri/src/license.rs`, `ed25519-dalek`, `base64`)
- อัปเดต `server/server.js`, `src/lib/api.js`, `src/App.jsx`, `src/styles.css`, `src-tauri/src/config.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `.env.example`, `package.json` และเอกสาร (`docs/02-architecture.md`, `docs/03-api.md`, `docs/04-windows-rust-port-plan.md`, `README.md`, `TODO.md`)
- เพิ่มสคริปต์สร้าง/ติดตั้ง Self-Signed Code Signing Certificate สำหรับใช้ภายในองค์กร (`scripts/windows-self-sign.ps1`), คู่มือ (`docs/05-self-signed-code-signing.md`), อัปเดต `.gitignore` กันไฟล์ `*.pfx` / `*.cer` และเพิ่ม step เซ็นไฟล์อัตโนมัติใน `.github/workflows/build-windows.yml` เมื่อตั้งค่า GitHub Secrets (`WINDOWS_SIGN_PFX_BASE64`, `WINDOWS_SIGN_PFX_PASSWORD`)
- `npm test` — 15 passed, 0 failed, 0 skipped
- `npm run build` — success (35 modules, `dist/` built in 305ms)
- `cargo test --manifest-path src-tauri/Cargo.toml` — 5 passed, 0 failed, 0 warnings
- `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — ผ่าน (0 errors, 0 warnings)

## [2026-11-27] Antigravity | release v1.0.1 — ออกแพ็คเกจใช้งานภายใน (ไม่มีระบบ license)

- ปรับเวอร์ชันเป็น `1.0.1` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json` และ footer ใน `src/App.jsx`
- `npm test` — 15 passed, 0 failed, 0 skipped
- `npm run build` — success (35 modules, `dist/` built in 291ms)
- `cargo test --manifest-path src-tauri/Cargo.toml` — 5 passed, 0 failed, 0 warnings

## [2026-11-27] Antigravity | release v1.0.2 — เลือก path ติดตั้งและเก็บวิดีโอในตัวติดตั้ง + แท็บตั้งค่า

- ปรับ `src-tauri/tauri.conf.json` (`installMode: "both"`, `installerHooks: "./nsis/hooks.nsh"`) และเพิ่ม `src-tauri/nsis/hooks.nsh` ให้เลือกโฟลเดอร์ติดตั้งโปรแกรมและเลือกโฟลเดอร์เก็บไฟล์วิดีโอได้ตั้งแต่ตอนติดตั้ง (เขียน `video-dir.txt` แบบ UTF-16LE BOM)
- อัปเดต `src-tauri/src/config.rs` อ่าน `video-dir.txt` ตอนเปิดแอปครั้งแรก; เพิ่ม `base_dir` ใน SQLite (`src-tauri/src/db.rs`), `media_server.rs`, `retention.rs` และ `commands.rs` เพื่อให้เปลี่ยนโฟลเดอร์เก็บวิดีโอภายหลังได้โดยคลิปเก่ายังเล่นและลบตาม retention ได้ถูกต้อง
- เพิ่ม crate `rfd = "0.15"` และคำสั่ง `pick_video_dir`, `open_video_dir` พร้อมปุ่ม "เลือกโฟลเดอร์..." และ "เปิดโฟลเดอร์" ในแท็บตั้งค่า (`src/App.jsx`, `src/lib/api.js`)
- ปรับเวอร์ชันเป็น `1.0.2` และอัปเดต `README.md`, `TODO.md`
- `npm test` — 15 passed, 0 failed, 0 skipped
- `npm run build` — success (35 modules, `dist/` built in 305ms)
- `cargo test --manifest-path src-tauri/Cargo.toml` — 6 passed, 0 failed, 0 warnings
- `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — ผ่าน (0 errors, 0 warnings)

## [2026-11-27] Antigravity | security & code review v1.0.2 — เขียนรายงาน `docs/06-security-review.md` (ไม่ได้แก้โค้ด)

- รีวิว `server/`, `src/`, `src-tauri/`, CI workflow และสคริปต์ code signing — พบ High 3 / Medium 7 / Low 6 / Info 3
- ยืนยันด้วย probe แบบ local (loopback, พอร์ตสุ่ม, ไดเรกทอรีชั่วคราว): `Host: [` ทำให้ `server.js` ตาย (exit 1); `POST /api/captures` แบบ `text/plain` cross-origin ได้ 201; `Host` แปลกปลอมได้ 200; upload order เดียวกันพร้อมกันได้ชื่อไฟล์ซ้ำ/ไฟล์ 0 byte
- ข้อที่สำคัญที่สุด: sidecar JSON ใน desktop ลบไฟล์นอกโฟลเดอร์วิดีโอได้ (H1), EFLOW proxy ถอด `Secure`/CSP/XFO และ rewrite `Origin` (H2), API ไม่มี try/catch ครอบ handler (H3)
- `npm test` — 15 passed, 0 failed
- `npm audit` — found 0 vulnerabilities
- ยังไม่ได้รัน `cargo test`/`cargo audit` และยังไม่ได้ทดสอบบน Windows จริงในรอบนี้


## [2026-11-27] Antigravity | desktop-only refactor + security hardening (v1.0.2) — ผ่านทดสอบ macOS + cross-check Windows 64-bit แล้ว

- ลบส่วน Web server / Node API / EFLOW reverse proxy (`server/`, `captures/`, `videos/`, `.env.example`, `MediaRecorder`, `BarcodeDetector`) ออกทั้งหมด และเหลือเฉพาะ Tauri v2 Desktop app
- ปิดช่องโหว่จาก `docs/06-security-review.md`:
  - `H1` / `L5`: sanitize + canonicalize `meta.file` ใน `db.rs` (`import_legacy_sidecars`), ตรวจ path containment + ไม่ตาม symlinks และจำกัดความลึก 3 ชั้นใน `retention.rs`
  - `H2` / `H3` / `M1` / `M2` / `M5`: ตัด Node API (`server/server.js`), EFLOW proxy (`server/eflow-proxy.js`), `/api/captures` และ ffmpeg transcode ออกทั้งหมด
  - `M3`: เติม 8-hex random suffix ใน `config.rs`, ตรวจไฟล์ซ้ำ + จอง `.tmp.mp4` แบบ `create_new(true)` และคำนวณ `sha256` เก็บลง SQLite ใน `recorder.rs` / `db.rs` / `commands.rs`
  - `M4` / `L1` / `I3`: ตั้ง Strict CSP + `withGlobalTauri: false` ใน `tauri.conf.json`, เพิ่ม `AppManifest` ใน `build.rs` + allowlist ใน `capabilities/default.json`, `on_navigation` guard ใน `lib.rs`, validate `video_dir` + write probe ใน `config.rs` / `commands.rs`, จำกัด `order` <= 64 ตัวอักษรและขอบเขต camera width/height/fps, ถอด `Access-Control-Allow-Origin: *` + เพิ่ม `X-Content-Type-Options: nosniff` ใน `media_server.rs`, เพิ่ม `sandbox` บน iframe และคำสั่ง `open_work_window` (unprivileged `https://` WebView) สำหรับ EFLOW ใน `commands.rs` / `BrowserPanel.jsx`
  - `M6` / `M7`: ปรับ `scripts/windows-self-sign.ps1` ให้รับรหัสผ่านผ่าน `SecureString` เท่านั้น (อายุ 2 ปี, เขียน `.pfx.b64` ลงไฟล์และลบ key ออกจาก `CurrentUser\My`), และอัปเดต `.github/workflows/build-windows.yml` ให้ pin GitHub Action SHAs ครบทุกตัว, แยก `contents: write` เฉพาะ job `release`, ใช้ `npx --no-install tauri`, รัน `npm audit`, และใช้ `Import-PfxCertificate` + `/sha1`
- อัปเดต `AGENTS.md`, `README.md`, `TODO.md`, `docs/01-requirements.md`, `docs/02-architecture.md`, `docs/03-api.md`, `docs/05-self-signed-code-signing.md`
- ผลการตรวจสอบก่อนลบ build caches (`src-tauri/target`, `dist`, `node_modules`, `~/Library/Caches/cargo-xwin`, `~/.cargo/registry`):
  - `npm audit` — 0 vulnerabilities
  - `npm test` — 5 passed, 0 failed (`src/lib/tauri.test.js`, `src/lib/workUrl.test.js`)
  - `npm run build` — passed (37 modules, `dist/` built in 295ms)
  - `ruby -ryaml` (`.github/workflows/build-windows.yml`) — YAML OK
  - `cargo test --manifest-path src-tauri/Cargo.toml` — 11 passed, 0 failed, 0 warnings
  - `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — passed (0 errors, 0 warnings)

## [2026-11-27] Antigravity | release v1.0.3 — อัปเวอร์ชันและออก tag v1.0.3

- อัปเวอร์ชันเป็น `1.0.3` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `src/App.jsx`, และ `README.md` เพื่อ trigger workflow ออก GitHub Release สำหรับเวอร์ชัน Desktop-only + Security hardening

## [2026-11-27] Antigravity | fix(test) Windows unit test path — re-trigger v1.0.3

- แก้ unit test `validate_video_dir_rejects_unsafe_paths` ใน `src-tauri/src/config.rs` ให้แยกกรณีทดสอบตาม OS (`#[cfg(target_os = "windows")]` ใช้ `C:\...` / `D:\PackingCam\videos` เนื่องจาก `/tmp/...` ไม่ถือเป็น absolute path บน Windows)
- re-tag `v1.0.3` และ push เพื่อรัน workflow `Build Windows 64-bit Installer` ใหม่

## [2026-11-27] Antigravity | อัปเดต License และหน้าต่างข้อตกลงการใช้งาน — ผ่าน

- ปรับแก้ `LICENSE` เป็นข้อตกลงอนุญาตให้ใช้สิทธิซอฟต์แวร์แบบสองภาษา (ไทย + อังกฤษ) ระบุผู้พัฒนา **Korraphol Dararattanasilp**, พัฒนาด้วยทรัพยากรส่วนตัวทั้งหมด, ใช้งานฟรีเฉพาะองค์กรที่สังกัดในขณะนั้น, สิ้นสุดสิทธิ์เมื่อพ้นสภาพการสังกัดพร้อมระยะเวลาผ่อนผัน 30 วัน, คงกรรมสิทธิ์ไฟล์วิดีโอ/SQLite เป็นขององค์กร, ข้อกำหนด AS-IS และกฎหมายไทย
- สร้าง `src-tauri/LICENSE.rtf` (pure 7-bit ASCII RTF แปลงจาก `LICENSE` ด้วย `\uN?`) และตั้งค่า `bundle.publisher`, `bundle.copyright`, `bundle.license`, `bundle.licenseFile: "LICENSE.rtf"` ใน `src-tauri/tauri.conf.json` เพื่อให้ตัวติดตั้ง NSIS (`.exe`) และ WiX (`.msi`) แสดงหน้ายอมรับข้อตกลง
- เพิ่ม `src/components/LicenseModal.jsx` (ดึงข้อความจาก `LICENSE?raw`) พร้อมปุ่มเปิดอ่านจาก footer ใน `src/App.jsx` และสไตล์ใน `src/styles.css`
- เพิ่มสรุปหัวข้อ License ใน `README.md`
- ผลการตรวจสอบ:
  - `npm test` — 5 passed, 0 failed (`src/lib/tauri.test.js`, `src/lib/workUrl.test.js`)
  - `npm run build` — passed (39 modules transformed, `dist/` built in 301ms)
  - ตรวจสอบ JSON `src-tauri/tauri.conf.json` และความถูกต้องของ `src-tauri/LICENSE.rtf` (23,765 bytes, pure ASCII, balanced braces) — passed
  - หมายเหตุ: ไม่ได้แก้ไขโค้ด Rust ใน `src-tauri/src/` และไม่ได้รัน `cargo test` ในรอบนี้

## [2026-11-27] Antigravity | release v1.0.4 — อัปเวอร์ชันและออก tag v1.0.4

- อัปเวอร์ชันเป็น `1.0.4` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `src/App.jsx`, และ `README.md` เพื่อปล่อยเวอร์ชันที่รวมข้อตกลง License ใหม่และหน้าต่าง `LicenseModal` พร้อมทั้งเอกสารรีวิวรอบ 2 (`docs/07-security-review.md`)

## [2026-11-28] Antigravity | security review round 3 (v1.0.4) — ยืนยันรอบ 2 + พบช่องโหว่/บั๊กเพิ่มใน `docs/08-security-review.md` (ไม่ได้แก้โค้ด)

- ยืนยันผลรีวิวรอบ 2 (`docs/07-security-review.md`): `M1–M4` และ `L1–L4` (`S1–S7`) ยังเปิดอยู่ทั้งหมดใน v1.0.4 (`7f875bc`); ส่วนที่เพิ่มใหม่ใน v1.0.4 (`LICENSE`, `src-tauri/LICENSE.rtf`, `LicenseModal.jsx`) ปลอดภัยดี
- พบประเด็นใหม่ `N1–N9` และจุดปรับปรุงต่อยอด `N10`:
  - `N1`: `import_legacy_sidecars` ไม่ validate `created_at` (ทำให้ลบคลิปทันทีใน tick แรกหรือข้าม retention ได้), เชื่อ `sha256` จาก JSON โดยไม่ verify, และอ่าน JSON ไม่จำกัดขนาด
  - `N2`: `retention_days` ใน `config.json` ไม่จำกัดขอบเขตทำให้ `retention.rs` panic (`DateTime - TimeDelta overflowed`) จน background task ตายเงียบ ๆ
  - `N3`: `libsqlite3-sys 0.30.1` (`rusqlite 0.32.1`) ติด `RUSTSEC-2026-0459` (`CVE-2026-119375` — uninitialized page-cache memory เมื่อเปิด DB กับ `-wal` ที่คราฟต์มา); `chrono 0.4.45` ติดสถานะ `unmaintained` (`RUSTSEC-2026-0543`)
  - `N4`: ขาด `.on_new_window()` guard, ไม่จำกัด WebView2 `PermissionRequested`, และ `normalizeUrl`/`open_work_window` ยังรับ URL userinfo (`user@host`) กับ loopback/private IP
  - `N5`: บั๊กใน `recorder.rs`/`commands.rs` (COM `IMFActivate` refcount leak, `.tmp.mp4` 0-byte leak, `StopCamera`/`StartCamera` ระหว่างอัดทำให้คลิปไม่เข้า SQLite, `encode_preview_jpeg` ขาดตรวจ `row_bytes >= width * 4`, `stop_recording` อ่าน `video_dir` ตอนจบคลิป)
  - `N6–N9`: NSIS default `$INSTDIR\videos` ชน `validate_video_dir` แบบ Per-Machine, `is_blocked_system_dir` ข้ามได้ด้วย 8.3/trailing dot, cross-origin `<a download>` + media server hardening, และ SQLite `busy_timeout`/atomic config save
- ผลการตรวจสอบ:
  - `npm test` — 5 passed, 0 failed
  - `npm audit` — 0 vulnerabilities
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 11 passed, 0 failed
  - OSV.dev advisory scan (543 crates ใน `Cargo.lock`) — พบ 7 affected crates (รายละเอียดใน `docs/08-security-review.md`)
  - Isolated PoC unit tests (scratch copy นอก repo) — ยืนยัน `N1`, `N2` และ `N7`
  - หมายเหตุ: ยังไม่ได้ทดสอบรันจริงบน Windows 10/11 64-bit

## [2026-11-28] Antigravity | security & stability hardening round 2+3 (`docs/08-security-review.md`) — ผ่าน

- แก้ไขประเด็นจากรีวิวรอบ 2 และ 3 (`S1`–`S16` / `N1`–`N10`) ครบทุกส่วน:
  - **Sidecars & Retention (`N1`, `N2`, `S6`, `S8`, `S9`):** validate `created_at` (RFC 3339 / fallback `modified()`), คำนวณ SHA-256 ใหม่เสมอ, จำกัด JSON <= 64 KB; clamp `retention_days` (0..=3650) + `checked_sub_signed`, validate `base_dir`, ลบ temp เฉพาะ `.pcam-*.tmp.mp4`
  - **SQLite & Config (`N3`, `N7`, `N9`, `S6`, `S10`, `S13`, `S15`):** อัปเกรด `rusqlite 0.41.1` (`libsqlite3-sys 0.39.1` แก้ `CVE-2026-119375`), `PRAGMA busy_timeout = 5000`, escape `LIKE` (`ESCAPE '\'`) + pagination `offset`, validate `db_file`, canonicalize ancestor + trailing `.` / 8.3 names ใน `is_blocked_system_dir`, atomic `AppConfig::save()` และปรับ `nsis/hooks.nsh` ใช้ `$LOCALAPPDATA\PackingCam\videos`
  - **Tauri / WebView2 Hardening (`S1`, `S4`, `S11`, `S16`, `N4`):** จำกัด `is_allowed_main_navigation` เฉพาะ origin ของแอป, CSP `frame-src 'none'`, ตัด iframe ในหน้าหลักเป็นปุ่มเปิดหน้าต่าง `work-site`, เพิ่ม `.on_new_window()` + `.on_permission_request(Deny)`, allowlist `allowed_work_hosts` + `validate_work_url` (บล็อก userinfo/localhost/IP), close guard (`CloseRequested`) ขณะกำลังอัด
  - **Recorder, Media Server & Commands (`S3`, `S5`, `S12`, `S14`, `N5`, `N8`, `N10`):** RAII `ComDeviceArray`, `TempFileGuard`, `encode_preview_jpeg` bounds, บล็อกเปลี่ยน/ปิดกล้อง/เปลี่ยนโฟลเดอร์ขณะอัด, เก็บ `base_dir` ใน `RecordingMeta`, คืน error หาก SHA-256 ล้มเหลว, `SHOpenFolderAndSelectItems`, media server ตรวจ `Host` + constant-time token + MJPEG Semaphore 4 + `spawn_blocking` + DB-backed containment, เพิ่ม `export_video_as`, `verify_video_integrity`, `set_work_url`, low-disk guard (< 500 MB block / < 2 GB warn), pagination UI และแยก `videoDirError`
  - **CI Hardening (`S2`, `S7`, `N10`):** เพิ่ม `src-tauri/audit.toml`, แยก `build-windows` (ไม่มี secrets) กับ `sign-and-bundle` (`npm ci --ignore-scripts`, `https://timestamp.digicert.com`, `tauri bundle --no-binary-patching`, `SHA256SUMS.txt`), `rustsec/audit-check@v2.0.0`, `cargo clippy -- -D warnings`
- ผลการตรวจสอบหลังแก้ไขสุดท้าย (ก่อนลบ build caches `src-tauri/target`, `dist`, `node_modules`, `~/Library/Caches/cargo-xwin`, `~/.cargo/registry`):
  - `ruby -ryaml` (`.github/workflows/build-windows.yml`) + JSON check — OK
  - `npm audit` — 0 vulnerabilities
  - `npm test` — 5 passed, 0 failed
  - `npm run build` — passed (40 modules, built in 309ms)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 16 passed, 0 failed
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)
  - `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — passed (0 errors, 0 warnings)

## [2026-11-28] Antigravity | release v1.0.5 — อัปเวอร์ชันและออก tag v1.0.5

- อัปเวอร์ชันเป็น `1.0.5` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `src/App.jsx`, และ `README.md` เพื่อปล่อยเวอร์ชันที่รวมการแก้ไขความปลอดภัยและเสถียรภาพรอบ 2+3 (`docs/08-security-review.md`)

## [2026-11-28] Antigravity | fix(ci) upload-artifact SHA & audit-check inputs — re-trigger v1.0.5

- แก้ SHA ของ `actions/upload-artifact` ใน job `build-windows` ของ `.github/workflows/build-windows.yml` เป็น `ea165f8d65b6e75b540449e92b4886f43607fa02` และปรับ input ของ `rustsec/audit-check@69366f33c96575abad1ee0dba8212993eecbe998` ให้ตรงสเปก (`working-directory: src-tauri` + `ignore`)
- re-tag `v1.0.5` และ push ใหม่

## [2026-11-30] Antigravity | auto-updater + 3-part uninstaller — ผ่านทดสอบ macOS + cross-check Windows 64-bit แล้ว

- **ระบบถอนการติดตั้ง (Uninstall) 3 ส่วน:**
  - อัปเกรด `src-tauri/nsis/hooks.nsh`: สร้าง/ลบ Start Menu shortcut (`Uninstall Packing Cam.lnk`), ป้องกันการลบ `video-dir.txt` และถามล้างค่าตั้งค่าเฉพาะตอนถอนการติดตั้งปกติ (`IfSilent` ข้ามเมื่ออัปเดตเงียบ), และคงไฟล์วิดีโอ (`.mp4`) กับ SQLite (`packing-cam.db`) ไว้เสมอ
  - เพิ่ม `src-tauri/src/uninstall.rs` + คำสั่ง `launch_uninstaller`: ตรวจจับ NSIS (`uninstall.exe` ไม่เป็น symlink), MSI ProductCode `{GUID}` จาก Windows Registry (`Win32_System_Registry`), หรือเปิด `ms-settings:appsfeatures` (`ShellExecuteW`) พร้อมบล็อกขณะกำลังอัดคลิป
- **ระบบเช็กและอัปเดตเวอร์ชันอัตโนมัติ (`tauri-plugin-updater` + Ed25519):**
  - เพิ่ม `src-tauri/src/updater.rs` + คำสั่ง `check_for_update`, `install_update` และ event `update-progress` (ดาวน์โหลด + ตรวจลายเซ็น + ติดตั้งแบบ `passive` + รีสตาร์ต)
  - ตั้งค่า `plugins.updater` ใน `src-tauri/tauri.conf.json` ชี้ไปยัง `https://github.com/Korraphol/Packing-Cam/releases/latest/download/latest.json` (`createUpdaterArtifacts: false` เพื่อให้ CI เซ็น `.sig` หลัง `signtool.exe`)
  - อัปเดต `src-tauri/build.rs`, `src-tauri/capabilities/default.json`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, และ `.gitignore` (`*.key`, `*.sig`)
- **UI & Helper & CI:**
  - เพิ่ม `src/components/AppMaintenanceSettings.jsx`, `src/lib/maintenance.js`, `src/lib/maintenance.test.js`, และอัปเดต `src/App.jsx`, `src/lib/api.js`, `src/styles.css` (เช็กอัปเดตอัตโนมัติหลังเปิดแอป 3 วินาทีเมื่อตั้งค่า pubkey แล้ว, แสดงแบนเนอร์/ความคืบหน้า, และยืนยัน 2 ขั้นตอนก่อนถอนการติดตั้ง)
  - เพิ่ม `scripts/setup-updater-key.mjs` (`npm run updater:keygen`), อัปเดต `.github/workflows/build-windows.yml` (สร้าง `*.sig` และ `latest.json` เมื่อมี `TAURI_SIGNING_PRIVATE_KEY`), และเพิ่มคู่มือ `docs/09-auto-updater-and-uninstall.md` พร้อมอัปเดต `docs/03-api.md`, `README.md`, `TODO.md`
- **ผลการตรวจสอบหลังแก้ไขสุดท้าย:**
  - `npm test` — 8 passed, 0 failed (`src/lib/maintenance.test.js`, `src/lib/tauri.test.js`, `src/lib/workUrl.test.js`)
  - `npm run build` — passed (42 modules, built in 305ms)
  - `npm audit --audit-level=high` — 0 vulnerabilities
  - `node --check scripts/setup-updater-key.mjs` + YAML/JSON check — OK
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 21 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — passed (0 errors)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)

## [2026-11-30] Antigravity | release v1.0.6 — อัปเวอร์ชันและออก tag v1.0.6 (Auto-Updater + 3-part Uninstaller)

- ปรับเวอร์ชันเป็น `1.0.6` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `src/App.jsx`, `src/components/AppMaintenanceSettings.jsx`, และ `README.md`
- ฝัง `plugins.updater.pubkey` ใน `src-tauri/tauri.conf.json` และยืนยัน GitHub Secrets (`TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) พร้อมปรับ `.github/workflows/build-windows.yml` ใช้ `UPDATER_SIGNING_KEY` → `TAURI_SIGNING_PRIVATE_KEY_PATH` + `--app-version` เพื่อกัน env conflict ใน `tauri signer sign`
- ผลการตรวจสอบหลังปรับเวอร์ชัน `1.0.6`:
  - `npm test` — 8 passed, 0 failed
  - `npm run build` — passed (42 modules, built in 291ms)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 21 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — passed (0 errors)

## [2026-11-30] Antigravity | fix(deps) align @tauri-apps/api and cli to 2.13.0 — re-trigger v1.0.6

- พบสาเหตุ CI `v1.0.6` ล้มเหลวในขั้นตอน `tauri build`: version mismatch ระหว่าง `tauri (v2.13.0)` ใน `src-tauri/Cargo.lock` กับ `@tauri-apps/api (v2.12.5)` ใน `package-lock.json`
- ปรับ `package.json` และ `package-lock.json` เป็น `@tauri-apps/api ^2.13.0` และ `@tauri-apps/cli ^2.13.0` (`2.13.0` ตรงกันทั้งคู่)
- ผลการตรวจสอบ: `npm audit --audit-level=high` (0 vulnerabilities), `npm test` (8 passed, 0 failed), `npm run build` (passed) และเคลียร์ `node_modules`/`dist` เรียบร้อย
- re-tag `v1.0.6` และ push เพื่อรัน workflow `Build Windows 64-bit Installer` ใหม่

## [2026-11-30] Antigravity | refactor: remove auto-updater, keep 3-part uninstaller & overwrite upgrade — re-trigger v1.0.6

- ถอดระบบ Auto-Updater (`tauri-plugin-updater`, `src-tauri/src/updater.rs`, `check_for_update`, `install_update`, `scripts/setup-updater-key.mjs`, `docs/09-auto-updater-and-uninstall.md`, และ step เซ็น `.sig`/`latest.json` ใน `.github/workflows/build-windows.yml`) ออกทั้งหมดตามความต้องการ เพื่อเน้นการอัปเกรดด้วยการติดตั้งทับ (`.exe`/`.msi`) แทน
- คงระบบ **Uninstall 3 ส่วน** (`src-tauri/nsis/hooks.nsh`, `src-tauri/src/uninstall.rs`, `launch_uninstaller`, ปุ่มถอนการติดตั้งในแท็บ ตั้งค่า) และการคงไฟล์วิดีโอ/SQLite/config ไว้ครบเมื่อติดตั้งทับ
- ผลการตรวจสอบหลังแก้ไขสุดท้าย (ก่อนเคลียร์แคช `src-tauri/target`, `dist`, `node_modules`, `~/Library/Caches/cargo-xwin`, `~/.cargo/registry`):
  - `npm audit --audit-level=high` — 0 vulnerabilities
  - `npm test` — 6 passed, 0 failed (`maintenance.test.js`, `tauri.test.js`, `workUrl.test.js`)
  - `npm run build` — passed (42 modules, built in 678ms)
  - YAML/JSON check — OK
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 19 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — passed (0 errors)
- re-tag `v1.0.6` และ push เพื่อรัน workflow `Build Windows 64-bit Installer` ใหม่

## [2026-11-30] Antigravity | fix CoInitializeEx (0x80010106) + add CCTV URL support — ผ่าน

- แก้ `CoInitializeEx failed: 0x80010106 (RPC_E_CHANGED_MODE)` ใน `src-tauri/src/recorder.rs`:
  - `ComGuard::init()` ยอมรับ `RPC_E_CHANGED_MODE` โดยไม่ `CoUninitialize()` ทับ COM ที่ถูกตั้งค่าไว้แล้ว
  - ย้าย `CameraEngine::list_cameras()` ไปรันบน dedicated `packing-cam-capture` MTA thread ผ่าน `EngineCommand::ListCameras`
- เพิ่มการเชื่อมต่อ **กล้อง CCTV (URL)** (`rtsp://`, `rtsps://`, `http://`, `https://`):
  - `src-tauri/src/config.rs`: เพิ่ม `camera_source`, `cctv_url`, `validate_cctv_url` (บล็อก `file:`/localhost/loopback/link-local; อนุญาต LAN IP + credentials) และ `redact_url_credentials`
  - `src-tauri/src/recorder.rs`: เพิ่ม `CctvReader` เรียก `ffmpeg.exe` แบบ `CREATE_NO_WINDOW` ส่งเฟรม BGRA เข้าทั้ง live MJPEG preview และ `IMFSinkWriter` H.264 MP4
  - `src-tauri/src/commands.rs`, `src-tauri/build.rs`, `src-tauri/capabilities/default.json`, `src-tauri/src/lib.rs`: เพิ่ม `set_camera_source`, อัปเดต `RuntimeInfo` และ `start_camera`
  - `src/lib/cctvUrl.js`, `src/lib/cctvUrl.test.js`, `src/lib/api.js`, `src/App.jsx`, `src/styles.css`: เพิ่มตัวสลับ `กล้อง USB / เว็บแคม` ↔ `กล้อง CCTV (URL)` และช่องบันทึก/เชื่อมต่อซ้ำในแท็บตั้งค่า
  - `.github/workflows/build-windows.yml`, `src-tauri/tauri.conf.json`, `src-tauri/resources/ffmpeg/README.txt`: ดาวน์โหลดและตรวจ SHA-256 ของ LGPL FFmpeg (`ffmpeg-n8.1.3-1004-g8524289d26-win64-lgpl-shared-8.1.zip`) เพื่อ bundle เข้าตัวติดตั้ง Windows
- ผลการตรวจสอบหลังแก้ไขสุดท้าย (ก่อนลบ build caches `src-tauri/target`, `dist`, `node_modules`, `~/Library/Caches/cargo-xwin`, `~/.cargo/registry`):
  - `ruby -ryaml` + JSON check — OK
  - `npm audit` — 0 vulnerabilities
  - `npm test` — 7 passed, 0 failed
  - `npm run build` — passed (43 modules, built in 312ms)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 20 passed, 0 failed
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)
  - `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — passed (0 errors, 0 warnings)

## [2026-11-30] Antigravity | security review round 4 (v1.0.6+ / `ddf3586`) — เขียนรายงาน `docs/09-security-review.md` (ไม่ได้แก้โค้ด)

- ยืนยันผลการแก้ไขรอบ 2 & 3 (`S1–S16`): ปิดช่องโหว่เดิมได้ครบ รวมถึง `CVE-2026-119375` (`libsqlite3-sys` ผ่านการอัปเกรด `rusqlite 0.41`), `frame-src 'none'`, DB-backed media server, `SHOpenFolderAndSelectItems`, `verify_video_integrity`, และ `CloseRequested` guard
- รีวิวฟีเจอร์ใหม่ (3-part Uninstaller + โหมดกล้อง CCTV/FFmpeg) พบ High 1 / Medium 5 / Low 4 (`F1–F10`):
  - `F1 (High)`: `redact_url_credentials()` parse ทั้งข้อความเป็น URL เดียว ทำให้ไม่เซนเซอร์รหัสผ่าน CCTV ใน `ffmpeg stderr` ที่ส่งขึ้น UI error + รหัสผ่านวิ่งเป็น plaintext ใน CLI `ffmpeg.exe`, `config.json`, `RuntimeInfo` และ `<input>`
  - `F2 (Medium-High)`: `find_ffmpeg_binary()` fallback ไป `%LOCALAPPDATA%`/WinGet/`PATH` โดยไม่ตรวจ symlink และ CI ยังไม่ได้เซ็น `ffmpeg.exe`/`*.dll`
  - `F3 (Medium)`: CCTV/FFmpeg ยังไม่บล็อก IPv4-mapped IPv6, ไม่แยก `protocol_whitelist` ตาม scheme / ไม่ปิด HTTP redirect, ไม่มี Windows Job Object กัน `ffmpeg.exe` ค้างเป็น orphan process, และไม่แจ้ง UI เมื่อสัญญาณ CCTV หลุด
  - `F4 (Medium)`: `export_video_as` ไม่ตรวจ `dest == source_path` (เสี่ยง truncate ไฟล์ต้นฉบับเหลือ 0 byte) และไม่ตรวจ destination symlink
  - `F5 (Medium)`: CI ดาวน์โหลด FFmpeg ใน job `sign-and-bundle` ที่มี signing secrets และยังไม่มี GitHub Environment approval gate
  - `F6 (Medium)`: `uninstall.rs` ใช้ `Command::new` (เสี่ยง UAC error 740 บน Per-Machine) และยอมรับ HKCU Registry entry ที่ไม่มี `Publisher`; NSIS `hooks.nsh` เขียน `$LOCALAPPDATA` ของบัญชี Admin ลง `video-dir.txt`
  - `F7–F10 (Low)`: `sanitize_allowed_hosts` ยอมรับ TLD กว้าง, `work-site` popup `NewWindowResponse::Allow` ไม่สืบทอด guard, CCTV monotonic `rel_ts` และจุดปรับปรุงอื่น ๆ
- ผลการตรวจสอบ:
  - `npm audit` — 0 vulnerabilities
  - OSV.dev advisory scan (`src-tauri/Cargo.lock`, 516 crates) — 0 CVEs / 0 soundness issues (เหลือ 4 `unmaintained`: `chrono 0.4.45` + 3 Linux-only `zbus`/`zvariant`)
  - Standalone JS unit tests (`cctvUrl.test.js`, `maintenance.test.js`, `workUrl.test.js`) — 4 passed, 0 failed
  - หมายเหตุ: ไม่ได้รัน `cargo test` / `tauri.test.js` ซ้ำเนื่องจาก build caches (`node_modules`, `src-tauri/target`, `~/.cargo/registry`) ถูกล้างไว้หลัง commit `ddf3586`; ยังรอทดสอบ runtime จริงบน Windows 10/11

## [2026-11-30] Antigravity | security & reliability hardening round 4 (`docs/09-security-review.md`, `S17–S24` / `F1–F10`) — ผ่าน

- แก้ไขประเด็นความปลอดภัยและเสถียรภาพจากรายงานรีวิวรอบ 4 (`docs/09-security-review.md`) ครบทั้ง `F1`–`F10` (`S17`–`S24`):
  - **`F1` / `S17` (CCTV Credential Exposure):** แก้ `redact_url_credentials()` ใน `src-tauri/src/config.rs` ให้สแกนและเซนเซอร์ credential ของทุก URL token ภายในข้อความอิสระ (`ffmpeg stderr`); เพิ่ม `src-tauri/src/credentials.rs` เก็บรหัสผ่าน CCTV ผ่าน Windows Credential Manager (`PackingCam/cctv`) แทน plaintext `config.json` และไม่ส่ง password กลับ UI ใน `RuntimeInfo`; แยกช่องกรอก URL / Username / Password (`type="password"`) ใน `src/App.jsx` พร้อม migrate ข้อมูลเดิมอัตโนมัติ
  - **`F2` / `S18` (FFmpeg Path Hijacking & Signing):** ล็อก `find_ffmpeg_binary()` ใน release build ให้ใช้เฉพาะ `<exe_dir>\ffmpeg\ffmpeg.exe` (ตรวจ non-symlink + canonical containment) และเพิ่มการเซ็น `ffmpeg.exe` + `*.dll` ด้วย `signtool` ใน `.github/workflows/build-windows.yml`
  - **`F3` & `F9` / `S19` (CCTV / FFmpeg & Media Foundation Hardening):** บล็อก IPv4-mapped/IPv4-compatible IPv6 ทั้งใน `config.rs` และ `src/lib/cctvUrl.js`; แยก `-protocol_whitelist` ตาม scheme + ปิด `-follow_redirects 0` + `-timeout 8000000` + `-threads 2`; ผูก `ffmpeg.exe` กับ Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) และเรียก `engine.shutdown()` ใน `RunEvent::Exit`; ส่ง event `camera-disconnected` แจ้ง UI เมื่อสตรีม CCTV ขาด; บังคับ monotonic `rel_ts` และ clamp `width`/`height` ใน `open_usb_camera`
  - **`F4` / `S20` (`export_video_as`):** เพิ่ม `validate_export_destination()` ปฏิเสธการเซฟทับไฟล์ต้นฉบับ (`dest == source_path`) และ destination symlink พร้อมคัดลอกแบบ atomic ผ่าน temp file + `rename_with_retry`
  - **`F5` / `S21` (CI Supply Chain):** ย้าย step ดาวน์โหลดและตรวจ SHA-256 ของ FFmpeg ไปยัง job `build-windows` (ไม่มี secrets), ผูก job `sign-and-bundle` กับ GitHub Environment `windows-signing`, และล้าง stale advisories ใน `src-tauri/audit.toml` กับ `.github/workflows/build-windows.yml`
  - **`F6` / `S22` (Uninstaller & NSIS):** เปลี่ยน `spawn_uninstaller(UninstallTarget::Nsis)` ไปใช้ `ShellExecuteW` เพื่อรองรับ UAC elevation (`ERROR_ELEVATION_REQUIRED`), บังคับตรวจ `Publisher == "Korraphol Dararattanasilp"` และสแกน `HKLM` ก่อน `HKCU` ใน `find_msi_product_code`, และแก้ `src-tauri/nsis/hooks.nsh` ไม่ให้เขียน `$LOCALAPPDATA` ของ Admin ลง `video-dir.txt` เมื่อเลือกค่าเริ่มต้น
  - **`F7` & `F8` & `F10` / `S23–S24`:** Harden `sanitize_allowed_hosts` (กัน bare TLD / public suffix / wildcard / IP), จำกัดขนาด `config.json` (<= 256 KB) + `rename_with_retry`, เปลี่ยน popup ใน `open_work_window` เป็น `NewWindowResponse::Create` ที่สืบทอด `on_navigation`/`on_permission_request(Deny)` (จำกัดสูงสุด 8 popups), ลบ `localStorage` `workUrl` หลัง migrate (`clearWorkUrl`), ใช้ `ShellExecuteW` ใน `open_video_dir`, เปิดไฟล์ใน `spawn_blocking` ใน `media_server.rs`, และใช้เวอร์ชันจาก `runtimeInfo` ใน UI
- อัปเดต `docs/03-api.md` และ `TODO.md` (`S17`–`S24` เสร็จสิ้น; คงแผนย้าย `chrono` ไป `jiff`/`time` ใน Phase 3 และการทดสอบบน Windows 10/11 จริง)
- ผลการตรวจสอบหลังแก้ไขสุดท้าย (ก่อนลบ build caches `src-tauri/target`, `dist`, `node_modules`, `~/Library/Caches/cargo-xwin`, `~/.cargo/registry`):
  - `ruby -ryaml` (`.github/workflows/build-windows.yml`) + JSON check — OK
  - `npm audit --audit-level=high` — 0 vulnerabilities
  - `npm test` — 7 passed, 0 failed
  - `npm run build` — passed (43 modules, built in 291ms)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 25 passed, 0 failed
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)
  - `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — passed (0 errors, 0 warnings)

## [2026-11-30] Antigravity | release v1.0.7 — อัปเวอร์ชันและออก tag v1.0.7

- ปรับเวอร์ชันเป็น `1.0.7` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, และ `README.md` เพื่อ trigger workflow ออก GitHub Release สำหรับเวอร์ชันที่รวมการแก้ไขความปลอดภัยและเสถียรภาพรอบ 4 (`docs/09-security-review.md`, `F1`–`F10` / `S17`–`S24`)

## [2026-11-30] Antigravity | ลบข้อความใน LICENSE.rtf สำหรับตัวติดตั้งให้เป็นกล่องว่าง — ผ่าน

- ลบข้อความข้อตกลงใน `src-tauri/LICENSE.rtf` เหลือเป็นเอกสาร RTF ว่างเปล่าที่ถูกต้องตามรูปแบบ (`{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fnil\fcharset0 Segoe UI;}}\uc1\pard\f0\fs20\par}`) เพื่อให้ตัวติดตั้ง Windows (NSIS `.exe` และ WiX `.msi`) แสดงกล่องข้อตกลงว่างเปล่าก่อน
- คงไฟล์ `LICENSE`, `README.md`, `src-tauri/tauri.conf.json` (`licenseFile: "LICENSE.rtf"`), และหน้าต่างข้อตกลงในแอป (`LicenseModal.jsx`) ไว้ตามเดิม
- ผลการตรวจสอบ:
  - ตรวจสอบ [`src-tauri/LICENSE.rtf`](src-tauri/LICENSE.rtf) (93 bytes, pure ASCII, CRLF, starts with `{\rtf1`, balanced braces) และ `src-tauri/tauri.conf.json` (`bundle.licenseFile === "LICENSE.rtf"`) — passed
  - `npm test` — 4 passed, 1 failed (`src/lib/tauri.test.js` ไม่พบ `@tauri-apps/api` เนื่องจากยังไม่ได้ติดตั้ง `node_modules`)


## [2026-11-30] Antigravity | embed work-site webview & simplify CCTV URL — ผ่าน

- **ฝังเว็บงาน (`work-site`) ภายในหน้าต่างหลักแทนหน้าต่าง popup แยก:**
  - เปิดใช้ `tauri` feature `"unstable"` ใน `src-tauri/Cargo.toml`
  - ปรับ `src-tauri/src/lib.rs` ใช้ `WindowBuilder` + `window.add_child(WebviewBuilder::new("work-site"...))` สำหรับ UI หลัก และจำกัดสิทธิ์ใน `src-tauri/capabilities/default.json` ด้วย `"local": true`, `"webviews": ["main"]` เพื่อไม่ให้ child webview `"work-site"` ได้รับ Tauri IPC capability ใด ๆ
  - แทนที่ `open_work_window` ด้วย `sync_work_webview` ใน `src-tauri/src/commands.rs` และ `src-tauri/build.rs` (สร้าง/ซ่อน/แสดง/ปรับขนาดตาม `ResizeObserver` ของ `.browser-frame`, จำกัด allowlist, deny permissions และ redirect ลิงก์ popup ภายใน `work-site` เอง)
  - อัปเดต `src/components/BrowserPanel.jsx`, `src/lib/api.js`, `src/App.jsx`, `src/styles.css` (แสดงเว็บงานในโปรแกรมโดยตรงพร้อมปุ่ม รีโหลด / หน้าแรก และซ่อนชั่วคราวเมื่อเปิด modal)
- **ยุบช่อง CCTV เป็น URL ช่องเดียวตามที่ผู้ใช้ต้องการ:**
  - ถอด `src-tauri/src/credentials.rs`, `cctv_username`, และช่อง Username/Password แยกออก เหลือเพียงช่องกรอก URL กล้อง CCTV ช่องเดียว (ยังคง `validate_cctv_url` บล็อก IPv4-mapped IPv6/loopback และ `redact_url_credentials` เซนเซอร์รหัสผ่านใน error/stderr ไว้ครบ)
- อัปเดต `docs/03-api.md` และตรวจสอบหลังแก้ไขสุดท้าย (ก่อนลบ build caches `src-tauri/target`, `dist`, `node_modules`, `~/Library/Caches/cargo-xwin`, `~/.cargo/registry`):
  - `ruby -ryaml` + JSON check — OK
  - `npm audit --audit-level=high` — 0 vulnerabilities
  - `npm test` — 7 passed, 0 failed
  - `npm run build` — passed (43 modules, built in 320ms)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 23 passed, 0 failed
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)
  - `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — passed (0 errors, 0 warnings)

## [2026-11-30] Antigravity | release v1.0.8 — อัปเวอร์ชันและออก tag v1.0.8

- ปรับเวอร์ชันเป็น `1.0.8` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, และ `README.md` เพื่อ trigger workflow ออก GitHub Release สำหรับเวอร์ชันที่ฝังหน้าเว็บงานภายในหน้าต่างหลักและใช้ช่อง CCTV URL ช่องเดียว

## [2026-11-30] Antigravity | release v1.0.9 — ล้างข้อความ ToS/License ชั่วคราวรอปรับปรุง

- ลบข้อความข้อตกลงเดิมออกจาก `LICENSE`, `src-tauri/LICENSE.rtf` (คงโครง RTF ว่างที่ valid สำหรับตัวติดตั้ง NSIS/WiX), และ `src/components/LicenseModal.jsx` เพื่อรอใส่ข้อความใหม่ภายหลัง
- ปรับเวอร์ชันเป็น `1.0.9` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, และ `README.md`

## [2026-11-30] Antigravity | fix(uninstall) Windows STA COM, SEE_MASK_NOASYNC, UAC & clean exit — ผ่าน

- แก้ปัญหาปุ่มถอนการติดตั้งในตัวโปรแกรม (`launch_uninstaller`) ที่ไม่ทำงานบน Windows:
  - `src-tauri/src/uninstall.rs`: เปลี่ยนจาก `ShellExecuteW` เป็น `ShellExecuteExW` พร้อม `StaComGuard` (`COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE`), flag `SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS`, ใช้ `lpDirectory = %TEMP%` (แทน `$INSTDIR` เพื่อไม่ให้ล็อกโฟลเดอร์ตอนลบ), ตรวจสิทธิ์เขียนโฟลเดอร์โปรแกรมเพื่อใช้ `"runas"` กับ Per-Machine (`Program Files`) พร้อม fallback `"runas"` และจับ `ERROR_CANCELLED` ไม่ให้ปิดแอปเมื่อผู้ใช้กดยกเลิก UAC; สแกน Registry ครอบคลุมทั้ง `KEY_WOW64_64KEY` และ `KEY_WOW64_32KEY` และเรียก `%SystemRoot%\System32\msiexec.exe` สำหรับ MSI
  - `src-tauri/src/recorder.rs`: เพิ่ม `EngineCommand::Shutdown { reply }` และ `shutdown_and_wait()` เพื่อปิดกล้อง/`ffmpeg.exe` ให้เรียบร้อยก่อนเริ่มถอนการติดตั้ง
  - `src-tauri/src/commands.rs`: รัน `detect_uninstall_target()` + `spawn_uninstaller()` ใน `spawn_blocking`, ปิดกล้อง + `shutdown_and_wait` + ปิด child webview `work-site` + ปิดหน้าต่างหลักก่อน `app.exit(0)` (พร้อม watchdog `std::process::exit(0)`)
  - `src-tauri/nsis/hooks.nsh`: เพิ่ม `RMDir "$INSTDIR"` หลัง `Delete "$INSTDIR\video-dir.txt"` เพื่อไม่ให้เหลือโฟลเดอร์ว่าง
- ผลการตรวจสอบหลังแก้ไขสุดท้าย (ก่อนลบ build caches `src-tauri/target`, `dist`, `node_modules`, `~/Library/Caches/cargo-xwin`, `~/.cargo/registry`):
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 23 passed, 0 failed
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)
  - `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — passed (0 errors, 0 warnings)

## [2026-11-30] Antigravity | release v1.0.10 — อัปเวอร์ชันและออก tag v1.0.10 (แก้ Uninstall ในตัวโปรแกรม)

- ปรับเวอร์ชันเป็น `1.0.10` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, และ `README.md` เพื่อ trigger workflow ออก GitHub Release สำหรับเวอร์ชันที่แก้ระบบ Uninstall ในตัวโปรแกรม (`ShellExecuteExW`, STA COM, `SEE_MASK_NOASYNC`, UAC `runas`, clean exit)

## [2026-11-30] Claude Code | Security & Code Review รอบ 5 (v1.0.10 @ `3a0a36f`) — รายงานเสร็จ, ยังไม่ได้แก้โค้ด

- เขียนรายงาน [`docs/10-security-review.md`](docs/10-security-review.md): ตรวจยืนยันการแก้รอบ 4 (`S17–S24`) และพบประเด็นใหม่ `G1–G16` (High 2 / Medium 5 / Low 9)
  - **G1 (High):** `525eb65` ย้อนการแก้ `S17` — รหัสผ่านกล้อง CCTV กลับไปอยู่ใน `config.json` plaintext, ถูกส่งกลับใน `get_runtime_info`, แสดงในช่องกรอกแบบเปิดเผย และอยู่บน command line ของ `ffmpeg.exe`
  - **G2 (High, functional):** `-follow_redirects 0` ไม่มีใน FFmpeg → กล้อง CCTV แบบ `http://`/`https://` เชื่อมต่อไม่ได้ทุกกรณี
  - **G3–G7 (Medium):** คลิปถูกลบเมื่อ rename/Finalize ล้มเหลวหรือปิดเครื่องระหว่างอัด; คำสั่ง sync หนัก ๆ รันบน UI thread; USB หลุดไม่ถูกตรวจจับ + fallback กล้องเงียบ; ไม่มีเพดานเวลาอัด + สแกนเนอร์หลุดโฟกัสไปเว็บงาน; SHA-256 ไม่กันการแก้ไขโดยเจตนา/ไม่มี audit log
- อัปเดต `TODO.md`: ใส่หมายเหตุสถานะจริงที่ `S17` และ `S19` และเพิ่มหมวด "รีวิวรอบ 5" (`S25–S34`, ยังไม่ทำ)
- หลักฐานผลรันจริงบน macOS (ไม่มี Rust toolchain ในเครื่อง จึงไม่ได้รัน `cargo test`/`clippy`):
  - `npm ci --ignore-scripts` — 68 packages, 0 vulnerabilities
  - `npm test` — 7 passed, 0 failed
  - `npm audit --audit-level=high` — 0 vulnerabilities
  - `npm run build` — passed (`index-*.js` 256.51 kB)
  - FFmpeg 9.0.1 กับ argument ชุด HTTP จาก `recorder.rs` (input เป็นไฟล์ที่ไม่มีอยู่) — `Unrecognized option 'follow_redirects'` exit 8; ชุด RTSP และ `-max_redirects 0` parse ผ่าน
  - `validateCctvUrl()` ด้วย Node 26 — `rtsp://127.1/`, `rtsp://2130706433/`, `rtsp://0x7f000001/`, `rtsp://0177.0.0.1/` ผ่านการตรวจ (G9)
  - ลบ `node_modules/` และ `dist/` ที่สร้างระหว่างตรวจออกแล้ว

## [2026-11-30] Claude Code | แก้ข้อเสนอแนะรีวิวรอบ 5 (G3–G8, G10–G16) ยกเว้นเรื่องกล้อง CCTV และการสแกนบาร์โค้ดตามที่เจ้าของโปรเจกต์ระบุ — ผ่าน (ยังไม่ได้ทดสอบบน Windows จริง)

- เจ้าของโปรเจกต์ให้ยกเว้น: เรื่องกล้อง CCTV (`G1`, `G2`, `G9`, ส่วน CCTV ของ `G14`/`G16`) และเรื่องสแกนบาร์โค้ด (`G6` ข้อ 2–3) — บันทึกเป็น ⏸ ใน `TODO.md` (`S25`, `S26`)
- Backend (`src-tauri/src/`):
  - `recorder.rs` (G3, G5, G6, G14, G15): `finish_sink_writer` ใช้ `rename_with_retry_for` (40 × 50 ms) และไม่ลบไฟล์ที่บันทึกแล้ว (Finalize ล้มเหลว → `recovered/*.incomplete.mp4`); `Shutdown` Finalize คลิปและคืนผลให้บันทึก DB; ตรวจ `ReadSample` flags/HRESULT ของ USB → `camera-disconnected`; จบคลิปอัตโนมัติเมื่อถึง `max_recording_minutes`, ดิสก์ < 200 MB หรือกล้องหลุด (`recording-auto-stopped`); `recording-warning` เมื่อ `WriteSample` ล้มเหลว (log แบบ throttle); `deviceLabel`/`deviceFallback`; preview ย่อ ≤ 960 px; `created_at` = เวลาเริ่ม + `ended_at`
  - `commands.rs` (G4, G7, G10): ทุก command เป็น async + `spawn_blocking`, `persist_completed`/`handle_auto_stopped`, command ใหม่ `verify_audit_log` (ลงทะเบียนใน `build.rs`, `capabilities/default.json`, `permissions/autogenerated/verify_audit_log.toml`), `verify_video_integrity` คืน `recordSignature`, `export_video_as` บล็อก record ที่ถูกแก้ + audit `export`, `work-site` ปฏิเสธ download
  - `db.rs` (G7, G12, G15): schema v2 ด้วย `PRAGMA user_version` + `ensure_column`, `record_mac` (HMAC), `audit_log` แบบ hash chain, `reconcile_untracked_videos`, ข้าม hash ไฟล์ legacy ที่นำเข้าแล้ว, แก้บั๊ก `base_dir` แบบ `\\?\C:\...` (เพิ่ม `normalize_stored_base_dir`/`record_base_dir`)
  - ไฟล์ใหม่ `integrity.rs` (HMAC-SHA256 ตาม RFC 4231 + กุญแจ DPAPI + key id/rotation) และ `logging.rs` (log file หมุนที่ 5 MB); `retention.rs` (G11) ลบไฟล์ก่อนแถว, ย้าย temp ค้างไป `recovered/` แทนการลบ, `spawn_blocking`; `lib.rs` (G12, G13) กล่อง error ตอนเปิดแอปไม่สำเร็จ, background import, Finalize ตอน `RunEvent::Exit`, `on_download` deny บน `main`
  - `Cargo.toml` เพิ่ม feature `Win32_Security_Cryptography` (ไม่มี dependency ใหม่ / `Cargo.lock` ไม่เปลี่ยน); `config.rs` เพิ่ม `maxRecordingMinutes` (ค่าเริ่มต้น 60, สูงสุด 480); `tauri.conf.json` ตัด `'unsafe-inline'` จาก `style-src`
- Frontend: `src/lib/recordingStatus.js` (+ test), listener `recording-auto-stopped`/`recording-warning`, แจ้งเตือน fallback กล้อง, แสดงสถานะลายเซ็น record, ปุ่ม "ตรวจ audit log" + จำนวนไฟล์ใน `recovered/` + ตำแหน่ง log ใน `AppMaintenanceSettings.jsx`
- อื่น ๆ (G8, G16): `scripts/windows-self-sign.ps1` (รหัส ≥ 16 ตัว + AES-256 เมื่อรองรับ — ยังไม่ได้รันบน Windows), CI `persist-credentials: false` + ข้อความ release notes, ข้อความ path ใน `nsis/hooks.nsh`, `.gitignore`, `THIRD_PARTY_NOTICES.md` (สร้างจาก `cargo metadata` + `package-lock.json`), `resources/ffmpeg/README.txt`, อัปเดต `docs/01`, `docs/02`, `docs/03`, `docs/05`, `docs/10` (§7), `README.md`, `TODO.md`
- หลักฐานผลรันจริงบน macOS (Rust 1.100.0 ผ่าน `/opt/homebrew/opt/rustup/bin`):
  - baseline ก่อนแก้: `cargo test --locked` — 23 passed, 0 failed
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 33 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` — passed
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (รอบแรกเจอ `manual_is_multiple_of` แก้แล้ว)
  - `cargo xwin check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` — passed
  - `npm test` — 11 passed, 0 failed · `npm audit --audit-level=high` — 0 vulnerabilities · `npm run build` — passed
  - เปิด `dist/` ใน browser ด้วย CSP เดียวกับ `tauri.conf.json` (ไม่มี `'unsafe-inline'`) — UI แสดงสไตล์ครบ ไม่มี console/CSP error
  - ลบ `node_modules/`, `dist/`, `src-tauri/target/`, `~/Library/Caches/cargo-xwin`, `~/.cargo/registry` ที่สร้างระหว่างงานออกแล้ว
- ยังต้องทดสอบบน Windows 10/11 จริง (เพิ่มรายการใน `TODO.md`): ดึงสาย USB ระหว่างอัด, ปิดเครื่อง/Sign out ระหว่างอัด, เพดานเวลา/ดิสก์ใกล้เต็ม, rename ขณะ AV ล็อกไฟล์, DPAPI key + `verify_audit_log`, หน้าต่างไม่ค้างตอนจบคลิปยาว

## [2026-11-30] Antigravity | release v1.0.11 — รวม branch `security/round5-fixes` เข้า `main` และออก tag v1.0.11

- Fast-forward merge `security/round5-fixes` (`fa78bb1`) เข้า `main` (รวมการแก้ไขรอบ 5 `G3–G8`, `G10–G16`, evidence-safe finalize, async commands, USB disconnect detection, HMAC/audit log, rotating log file, CSP `style-src 'self'`, `THIRD_PARTY_NOTICES.md`)
- ปรับเวอร์ชันเป็น `1.0.11` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, และ `README.md` เพื่อ trigger workflow ออก GitHub Release สำหรับ Windows 64-bit

## 2026-11-30 — ปรับปรุง README.md ให้เป็นปัจจุบัน (v1.0.11)
- อัปเดต [README.md](file:///Users/xshize/My-Project/Packing-Cam/README.md) ให้สะท้อนสถานะปัจจุบันของ **v1.0.11 Desktop-only** (USB Media Foundation + CCTV FFmpeg LGPL, SHA-256/HMAC-SHA256 DPAPI, hash-chained `audit_log`, `recovered/`, rotating logs, ฝังหน้าเว็บงานในหน้าต่างหลักด้วย Multi-WebView, NSIS/WiX + in-app uninstall 3 ส่วน)
- อัปเดตโครงสร้างโปรเจกต์ ลิงก์เอกสาร `docs/01`–`docs/10`, `THIRD_PARTY_NOTICES.md`, ตำแหน่งไฟล์ค่าเริ่มต้นบน Windows และคำสั่งพัฒนา/ทดสอบให้ตรงกับโค้ดปัจจุบัน โดยคงส่วนลิขสิทธิ์แบบกระชับตามแนวทางล่าสุด

## [2026-12-01] Claude Code | ฝังเลขออเดอร์ + วันเวลา + station/operator ลงในภาพทุกเฟรมของคลิป (burn-in overlay) — ผ่าน (ยังไม่ได้ทดสอบบน Windows จริง)

- ปัญหาเดิม: เลขออเดอร์/เวลาอยู่แค่ในชื่อไฟล์, โฟลเดอร์ `YYYY/MM/DD` และ SQLite — ถ้าคลิปถูกเปลี่ยนชื่อหรือส่งต่อ (ลูกค้า/ขนส่ง/แพลตฟอร์ม) ในภาพจะไม่มีข้อมูลว่าเป็นออเดอร์ไหน อัดเมื่อไร
- ไฟล์ใหม่ `src-tauri/src/overlay.rs`: ฟอนต์ bitmap 5×7 (ASCII ครบ 95 ตัว, `0` มีขีดเฉียงแยกจาก `O`), `FrameOverlay` วาดกล่องทึบ + ข้อความขาวมุมซ้ายบน 3 บรรทัด `ORDER: …` / `YYYY-MM-DD HH:MM:SS +07:00` / `STATION: …   OPERATOR: …`, รองรับ stride ติดลบ (bottom-up), ปรับขนาดตามความละเอียด (720p 3×, 1080p 4×, 4K 9×) และย่อให้บรรทัดออเดอร์ยาว 64 ตัวไม่ล้นจอ; บรรทัดที่มีอักษรไทยใช้ `overlay::gdi::render_text` (GDI + Tahoma, grayscale AA) แล้ว fallback เป็นฟอนต์ bitmap (`?`) ถ้า GDI ล้มเหลว/ได้ภาพว่าง
- `recorder.rs`: วาด overlay ก่อน preview + `WriteSample` ทั้ง USB (แก้ใน `IMFSample` buffer ผ่าน `ConvertToContiguousBuffer` + `Lock` ตาม `MF_MT_DEFAULT_STRIDE`) และ CCTV (BGRA frame จาก FFmpeg); เวลาในภาพ = `started_wall` + sample time; วาดไม่สำเร็จ → เฟรมยังถูกบันทึก + `recording-warning` ครั้งเดียวต่อคลิป + log แบบ throttle
- `Cargo.toml` เพิ่ม feature `Win32_Graphics_Gdi` ของ `windows` 0.58 (ไม่มี dependency ใหม่ / `Cargo.lock` ไม่เปลี่ยน); `lib.rs` เพิ่ม `mod overlay`; อัปเดต `docs/01`, `docs/02`, `README.md`, `TODO.md`
- หลักฐานผลรันจริงบน macOS (Rust 1.100.0):
  - baseline ก่อนแก้: `cargo test --locked` — 33 passed
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 44 passed, 0 failed (เพิ่ม overlay 11 tests: glyph, scale, bottom-up stride, buffer ไม่ตรงขนาด, เวลาเปลี่ยนทุกวินาที, renderer ภาษาไทย/fallback)
  - `cargo clippy --all-targets -- -D warnings` — passed · `cargo xwin clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (ตรวจแล้วว่า build รวม `overlay.rs` + feature GDI)
  - `npm test` — 11 passed · `npm audit --audit-level=high` — 0 vulnerabilities · `npm run build` — passed
  - ทดลองวาด overlay ด้วยโค้ดจริงลงเฟรม 720p/1080p แล้วเข้ารหัส H.264 3 Mbps ด้วย ffmpeg — ข้อความอ่านออกชัด เวลาเดินตามคลิป; render ฟอนต์ครบทุกตัวตรวจด้วยตา
  - ลบ `node_modules/`, `dist/`, `src-tauri/target/`, `~/Library/Caches/cargo-xwin`, `~/.cargo/registry` ที่สร้างระหว่างงานออกแล้ว
- ยังต้องทดสอบบน Windows 10/11 จริง (เพิ่มใน `TODO.md`): ข้อความไม่กลับหัวในไฟล์ MP4 จากกล้อง USB, ชื่อ operator ภาษาไทยผ่าน GDI, fps ไม่ตกที่ 1080p/4K

## [2026-12-01] Claude Code | release v1.0.12 — ฝังเลขออเดอร์ + วันเวลาลงในภาพคลิป — ผ่าน (ยังไม่ได้ทดสอบบน Windows จริง)

- ปรับเวอร์ชันเป็น `1.0.12` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, และ `README.md` แล้ว push tag `v1.0.12` เพื่อ trigger workflow ออก GitHub Release สำหรับ Windows 64-bit
- รวม commit `feat: burn order number and timestamp into every recorded frame` (branch `feat/frame-overlay` fast-forward เข้า `main`)
- หลักฐานผลรันจริงหลังปรับเวอร์ชัน (macOS, Rust 1.100.0): `npm run build` — passed · `npm test` — 11 passed · `npm audit --audit-level=high` — 0 vulnerabilities · `cargo test --locked` — 44 passed · `cargo clippy --all-targets -- -D warnings` — passed · `cargo xwin clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed; ลบ `node_modules/`, `dist/`, `src-tauri/target/`, `~/Library/Caches/cargo-xwin`, `~/.cargo/registry` แล้ว

## [2026-12-01] Claude Code | fix(deps) อัปเดต `sha2` 0.11.2 (yanked) → 0.11.3 — re-trigger v1.0.12

- พบสาเหตุ CI `v1.0.12` (run #19) ล้มเหลวในขั้นตอน `Audit Rust dependencies`: `cargo audit` ไม่พบช่องโหว่ แต่มี warning `sha2 0.11.2` ถูก yank จาก crates.io (dependency ทางอ้อมของ `tauri-codegen` และ `wry`) → `rustsec/audit-check` พยายามสร้าง check run เพื่อรายงาน warning แต่ job มีสิทธิ์แค่ `contents: read` จึงได้ `Resource not accessible by integration` และ job ล้ม
- `cargo update -p sha2@0.11.2 --precise 0.11.3` — เปลี่ยนเฉพาะ `sha2` ใน `src-tauri/Cargo.lock` (crate อื่นไม่เปลี่ยน)
- ผลรันจริงหลังแก้ (macOS, Rust 1.100.0): `npm run build` — passed · `npm test` — 11 passed · `cargo test --locked` — 44 passed · `cargo clippy --locked --all-targets -- -D warnings` — passed · `cargo xwin clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed; ลบ `node_modules/`, `dist/`, `src-tauri/target/`, `~/Library/Caches/cargo-xwin`, `~/.cargo/registry` แล้ว
- re-tag `v1.0.12` และ push เพื่อรัน workflow `Build Windows 64-bit Installer` ใหม่ (ยังไม่มี GitHub Release ของ v1.0.12 ถูกสร้าง)
- ข้อสังเกต: ขั้นตอน audit นี้จะล้มทุกครั้งที่มี warning ใหม่ที่ไม่อยู่ใน ignore list (crate ถูก yank / advisory ประเภท unmaintained) แม้ไม่มีช่องโหว่ เพราะ job ไม่มีสิทธิ์ `checks: write`

## [2026-12-01] Cursor Agent | Bug & Code Review รอบ 6 (v1.0.12 @ `aa2b6a3`) — รายงานเสร็จ, ยังไม่ได้แก้โค้ด

- อ่าน `RULES.md` → `AGENTS.md` → `TODO.md` แล้วตรวจโค้ดทุกไฟล์ใน `src-tauri/src/`, `src/`, `.github/workflows/build-windows.yml`, `src-tauri/nsis/hooks.nsh`, `tauri.conf.json`, capability และ `docs/01`–`docs/03`, `docs/10`
- เขียนรายงาน [`docs/11-code-review.md`](docs/11-code-review.md): ข้อค้นพบ `B1–B19` (High 2, Medium 6, Low 11) พร้อมไฟล์/บรรทัด, สถานะหลักฐานรายข้อ และแผนแก้ไข; เพิ่มงาน `S35–S45` ใน `TODO.md` (ยังไม่ติ๊ก); เพิ่มลิงก์รายงานใน `README.md` 1 บรรทัด — **ไม่ได้แก้ source code, ไม่ได้ commit**
- ข้อค้นพบหลัก: `B1` สถานะการอัดของหน้าจอไม่ตรงกับ backend (สแกนซ้อนตอนเริ่มอัด / reload ระหว่างอัด) → จบคลิปและปิดโปรแกรมไม่ได้; `B2` รหัสสแกนถูกกลืนเมื่อปุ่ม "สแกน" ถูก `disabled` แล้วต่อกับการสแกนครั้งถัดไป → อัดด้วยเลขออเดอร์ผิด; `B7` FFmpeg zip ที่ CI ใช้เป็น autobuild รายวันของ BtbN คาดว่าถูกลบราว 13 ธ.ค. 2026
- หลักฐานผลรันจริงบน macOS (Rust 1.100.0, Node 26.13.1):
  - `npm ci --ignore-scripts` — สำเร็จ · `npm test` — 11 passed · `npm audit --audit-level=high` — 0 vulnerabilities · `npm run build` — passed
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 44 passed, 0 failed · `cargo clippy --locked --all-targets -- -D warnings` — passed (build ฝั่ง macOS ไม่คอมไพล์โค้ดเฉพาะ Windows)
  - รัน bundle จาก `npm run build` ใน Google Chrome headless ส่งปุ่มแบบ trusted ผ่าน CDP กับ `__TAURI_INTERNALS__` จำลองที่เลียนแบบ `handle_command`: ฉาก A (สแกน 2 ครั้งใน 400 ms) → กด "จบคลิป"/สแกนซ้ำแล้วส่งแต่ `start_recording`, ไม่มี `stop_recording`; ฉาก B (reload ระหว่างอัด) → หน้าจอ "พร้อมสแกน" ขณะ backend ยังอัด; ฉาก C (สแกนระหว่างบันทึกไฟล์ 2 วินาที) → `start_recording` ด้วย order `ORD-2ORD-2`
  - ตรวจ template NSIS ที่ฝังใน `@tauri-apps/cli` 2.13.0 ด้วย `strings` (ลำดับ `PageLeaveReinstall` / `Section Uninstall`) และอ่านนโยบายเก็บไฟล์จาก README ของ `BtbN/FFmpeg-Builds` (URL ที่ pin ยังตอบ 200)
- **ไม่ได้รัน:** `cargo xwin clippy --target x86_64-pc-windows-msvc`, การทดสอบบน Windows 10/11 / กล้อง USB / เครื่องสแกนจริง, ตัวติดตั้ง NSIS จริง — ข้อค้นพบ `B3`, `B5`, `B8`, `B9` และส่วน reload ของ `B1` ยังต้องยืนยันบน Windows; backend ในฉาก A–C เป็นตัวจำลอง ระยะเวลาเป็นค่าที่ตั้งเพื่อทดสอบ
- ลองทดสอบ Enter ด้วย browser automation ของ IDE ก่อน แต่ปุ่มที่ส่งเป็น synthetic (ฟอร์มควบคุมก็ไม่ submit) จึงไม่นับเป็นหลักฐาน และเปลี่ยนไปใช้ Chrome headless แทน
- เก็บกวาด: หยุด `vite` dev/preview ที่เปิดไว้ทดสอบ (port 5179/5180), ลบ `node_modules/`, `dist/`, `src-tauri/target/` (รวม `CARGO_HOME` ชั่วคราว, โปรไฟล์ Chrome ชั่วคราว และสคริปต์ทดสอบชั่วคราว) และ `cargo clean` แล้ว

## 2026-12-01 — แก้ไขตามรายงานรีวิวรอบที่ 6 (`docs/11-code-review.md`, B1–B19 / S35–S45)
- **Frontend (`src/lib/scanMachine.js`, `src/lib/scanMachine.test.js`, `src/App.jsx`, `src/components/CameraPreview.jsx`, `src/lib/api.js`, `src/lib/recordingStatus.js`)**:
  - แก้ `B1`, `B2`, `B10`, `B19`: แยก state machine การสแกน/อัดไป `src/lib/scanMachine.js` (`idle`/`starting`/`recording`/`stopping`), sync `activeRecording` จาก `get_runtime_info` หลัง reload, ปุ่ม "จบคลิป" เรียก `stopRecordingNow()` โดยตรง, ปิด `F5`/`Ctrl+R`/`Cmd+R`/context menu ใน release build, เอา `disabled` ออกจากปุ่ม "สแกน" เพื่อให้ Enter ทำงานเสมอ + คิวสแกนระหว่างบันทึกไฟล์ + กันยิงซ้ำภายใน 1.5 วินาที, และแสดงป้าย "กำลังบันทึกไฟล์" พร้อมหยุดตัวจับเวลา
  - แก้ `B8`, `B11`, `B6`, `B17`: ปุ่ม "เชื่อมต่อกล้องใหม่" + auto-reconnect, คิวคำสั่งกล้อง + `cameraGen` + ล้างเฟรม preview เมื่อกล้องปิด, แสดงชั่วโมงอัดที่เหลือ + ฟอร์มตั้งค่านโยบาย (`set_recording_policy`), ค้นหาประวัติจากออเดอร์/ผู้บันทึก/สถานี + กรองวันที่ + cursor pagination (`beforeCreatedAt`, `beforeId`) + รีเฟรชเมื่อได้รับ `videos-imported`
- **Rust Backend (`config.rs`, `logging.rs`, `db.rs`, `retention.rs`, `media_server.rs`, `recorder.rs`, `commands.rs`, `lib.rs`, `build.rs`, `capabilities/default.json`)**:
  - แก้ `B3` (ส่วนโค้ด): ถอด `MF_MPEG4SINK_MOOV_BEFORE_MDAT` และเพิ่ม `ShutdownBlockReasonCreate`/`Destroy` ขณะอัด (การวัดเวลา Finalize จริงและประเมิน fMP4 รอทดสอบบน Windows)
  - แก้ `B4`, `B5`, `B8`, `B12–B16`, `B18`: single-instance mutex (`Local\PackingCam_SingleInstance_v1`), `TransactionBehavior::Immediate` ทุกเส้นทาง `audit_log`, เลือกโหมดกล้อง USB จาก `GetNativeMediaType` + fallback + ส่ง `input_stride` ให้ `IMFSinkWriter`, `recv_timeout` สำหรับคำสั่งกล้อง/จบคลิป, `#[serde(default)]` + สำรอง `config.json.bad`, แยก blocked prefixes ตาม OS, panic hook + `RotatingLogWriter`, ตรวจ `audit_log` pin ก่อนลบ, clamp Range ตาม RFC 9110, ลบโฟลเดอร์ `YYYY/MM/DD` ว่าง, `rfd::set_parent`, `work_webview_lock`, และลบ `open_work_window.toml`
- **NSIS & CI/Release (`.github/workflows/build-windows.yml`, `.github/workflows/ci.yml`, `src-tauri/nsis/hooks.nsh`)**:
  - แก้ `B7`, `B9`: mirror ไฟล์ FFmpeg zip ที่ pin ไว้ขึ้น GitHub Release `deps-ffmpeg-8.1.3` (มี fallback ไปยัง BtbN), เปลี่ยน `rustsec/audit-check` เป็น `cargo audit` CLI, เพิ่ม `.github/workflows/ci.yml` สำหรับ push/PR บน `windows-latest`, และปรับ `hooks.nsh` ให้ข้ามการลบ `video-dir.txt`/ถามลบตั้งค่าเมื่อเป็น `$PassiveMode`/`$UpdateMode`/silent
- **เอกสาร (`docs/03-api.md`, `README.md`, `TODO.md`)**: อัปเดตสัญญา IPC/events, แก้ลิงก์/โครงสร้างใน `README.md` และอัปเดตสถานะ `S35–S45` (เพิ่ม `S44b` เตือนเติมข้อความ `LICENSE`/`LICENSE.rtf` ก่อนแจกจ่ายสาธารณะ)

## [2026-12-01] Claude Code | UI รอบ 7 — ออกแบบหน้าจอใหม่แบบโปรแกรมเดสก์ท็อป + ธีมมืด/สว่าง + แก้บัคที่พบระหว่างทดสอบ — ผ่าน (ยังไม่ได้ทดสอบบน Windows จริง)

- **UI ใหม่ทั้งหมด (`S46`)**: เลิกใช้ header ใหญ่/การ์ดลอยแบบเว็บ เปลี่ยนเป็น nav rail ด้านซ้าย (สถานี / คลิป / ตั้งค่า) + status bar ด้านล่าง; หน้า **สถานี** = เว็บงาน + แผงกล้อง (preview 16:9 แบบ `contain`, ป้าย REC/ตัวจับเวลาที่มุมขวาไม่ทับ overlay ที่ฝังในภาพ, การ์ดสถานะสแกน, ปุ่มจบคลิป, คลิปล่าสุด); หน้า **คลิป** = ตาราง + ตัวกรอง + แผงเล่น/รายละเอียด (ลูกศร ↑ ↓, ส่งออก/ตรวจ SHA-256/ปักหมุด/Explorer); หน้า **ตั้งค่า** = หมวดแบบ Windows Settings พร้อมเมนูข้าง; แถบ "กำลังบันทึก" + ปุ่มจบคลิปเมื่ออยู่หน้าอื่น; คีย์ลัด `Ctrl+1/2/3`; controls แบบ Fluent, ไม่ให้เลือกข้อความของ chrome, ฟอนต์ Segoe UI + Leelawadee UI
  - ไฟล์ใหม่: `src/components/{NavRail,StatusBar,CapturePanel,HistoryView,VideoDetail,SettingsView,SettingsLayout,InfoBar,Icon}.jsx`, `src/lib/format.js`; เขียนใหม่: `App.jsx`, `styles.css`, `BrowserPanel.jsx`, `CameraPreview.jsx`, `LicenseModal.jsx`, `WorkSiteSettings.jsx`, `AppMaintenanceSettings.jsx`; `recordingStatus.js` เพิ่ม `tone` ให้ผลตรวจลายเซ็น/audit
- **ธีม (`S47`)**: `src/lib/theme.js` + `src/hooks/useTheme.js` — สว่าง/มืด/ตามระบบ เก็บใน `localStorage` (`packing-cam.theme`), ใช้ก่อน render แรกใน `main.jsx`, CSS tokens ใน `styles.css`, และ `getCurrentWindow().setTheme()` ให้ title bar ของ Windows ตามธีม → เพิ่ม `core:window:allow-set-theme` ใน `src-tauri/capabilities/default.json` (สิทธิ์ core เพิ่ม 1 รายการ, ไม่เพิ่ม command ของแอป)
- **บัคที่พบและแก้ (`S48`)**:
  - preview กล้องถูก crop: กรอบ 4:3 + `object-fit: cover` ทำให้ภาพ 16:9 ขาดด้านข้าง ~25% → 16:9 + `contain`
  - ข้อความ formatFallback ใช้ `actual.frameRate` (backend ส่ง `fps`) → แสดง "NaN fps"
  - สลับกลับไปกล้อง USB ไม่ได้ถ้าช่อง URL CCTV มีค่าที่ยังพิมพ์ไม่เสร็จ (ส่ง input ดิบให้ `set_camera_source` ซึ่ง validate URL ที่ไม่ว่าง) → ส่ง URL ที่บันทึกไว้แล้วแทน
  - ฟอร์มนโยบาย: ช่องว่าง → `Number('') = 0` ผ่าน validation → ปิดการลบอัตโนมัติ/ไม่จำกัดเวลาโดยไม่ตั้งใจ → ปฏิเสธค่าว่าง
  - `refreshRuntimeInfo` (หลังจบคลิป/`videos-imported`) เขียนทับค่าที่กำลังพิมพ์ในช่องโฟลเดอร์/นโยบาย/URL CCTV → sync เฉพาะเมื่อยังไม่ได้แก้
  - รหัสจากเครื่องสแกนหายเมื่อโฟกัสอยู่ที่ปุ่ม/ไม่มีโฟกัส (เช่นหลังกด "จบคลิป") → คืนโฟกัสช่องสแกนหลังสแกน/จบคลิป และส่งปุ่มตัวอักษรเข้าช่องสแกนเมื่อโฟกัสไม่อยู่ในช่องพิมพ์ (เฉพาะหน้าสถานี, ไม่ใช่ Raw Input ที่ยกเว้นไว้ใน S30)
  - preview MJPEG: ถอด `src` เมื่อ `<img>` ถูกถอดจาก DOM จริงเพื่อคืน slot (`MAX_MJPEG_STREAMS = 4`) และ retry เมื่อโหลดภาพไม่ได้ (เช่น 429)
  - ซ่อนปุ่ม "เชื่อมต่อกล้องใหม่" เมื่อเลือก CCTV แต่ยังไม่มี URL; `formatElapsed` แสดง `h:mm:ss` เมื่อเกิน 1 ชม.
  - พบระหว่างทดสอบโค้ดใหม่และแก้แล้ว: ลบ `src` ใน cleanup ทำให้ภาพแตกใต้ StrictMode, modal license ดึงโฟกัสทุก 0.5 วินาทีระหว่างอัด (onClose เปลี่ยนทุก render), เมนูหมวดตั้งค่าไฮไลต์ผิดหมวดเมื่อคลิกหมวดท้าย ๆ
- **เครื่องมือทดสอบ**: `src/dev/tauriMock.js` (backend จำลอง โหลดเฉพาะ `import.meta.env.DEV` + `?mock`; ตรวจแล้วไม่อยู่ใน production bundle) + `src/lib/theme.test.js`, `src/lib/format.test.js`
- **เอกสาร**: `README.md` (ฟีเจอร์หน้าจอ/ธีม, วิธีเปิด `?mock`, โครงสร้าง), `docs/02-architecture.md` (layout/ธีม/การซ่อน `work-site`), `docs/03-api.md` (สิทธิ์ `core:window:allow-set-theme`), `TODO.md` (`S46–S49`)
- หลักฐานผลรันจริง (macOS, Node + Rust 1.100.0):
  - `npm test` — 31 passed, 0 failed (เดิม 18)
  - `npm run build` — passed; `grep 'packingCamMock\|MOCK CAMERA' dist/assets/*.js` = 0
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 51 passed, 0 failed (คอมไพล์ `packing-cam` ใหม่พร้อม capability ที่แก้)
  - ทดสอบใน browser ของแอป (`npm run dev` + `?mock`) ที่ 1360×860 และ 960×640 ทั้งธีมสว่าง/มืด/ตามระบบ: สแกนเริ่ม/จบคลิปด้วย Enter, สแกนซ้ำเพื่อจบ, พิมพ์ตอนไม่มีโฟกัส → เข้าช่องสแกน, จบคลิปจากแถบในหน้าคลิป, `Ctrl+1/2/3`, ลูกศรเลือกคลิป, ตรวจ SHA-256/ปักหมุด, ค้นหา "Nok", สลับ CCTV↔USB ขณะช่อง URL ไม่ถูกต้อง (`set_camera_source` ได้ `cctvUrl: ""`), validation นโยบาย, จำลอง `camera-disconnected` + `recording-auto-stopped` → แจ้งเตือน + auto-reconnect ใน ~5 วินาที, ตำแหน่ง `sync_work_webview` = x 72 / y 44 / 548×570 และ `visible: false` เมื่ออยู่หน้าอื่น, `set_theme` ถูกเรียกด้วย `light`/`null`, ไม่มี console error
- **ไม่ได้รัน:** Windows 10/11 จริง (title bar, WebView2, DPI, กล้อง/สแกนเนอร์จริง → `S49`), `cargo clippy`/`cargo xwin clippy` (ไม่ได้แก้โค้ด Rust นอกจาก capability JSON), `npm audit` (ไม่ได้เปลี่ยน dependency); **ไม่ได้ commit**

## [2026-12-01] Claude Code | release v1.0.13 — UI แบบโปรแกรมเดสก์ท็อป + ธีมมืด/สว่าง + งานแก้รีวิวรอบ 6 — ผ่าน (ยังไม่ได้ทดสอบบน Windows จริง)

- commit `a963e7e` (UI รอบ 7 `S46–S48` + งานแก้รีวิวรอบ 6 `S35–S45` ที่ค้างอยู่ใน working tree) และ commit release นี้: ปรับเวอร์ชันเป็น `1.0.13` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `README.md`; ตัวจำลอง `src/dev/tauriMock.js` อ่านเวอร์ชันจาก `package.json`
- ก่อน release ตรวจงานรอบ 6 เพิ่ม: workflow `build-windows.yml` ใช้ mirror FFmpeg ที่มี asset จริงใน release `deps-ffmpeg-8.1.3` (81.6 MB) + fallback, action SHA ใน `ci.yml` ตรงกับ `build-windows.yml`, ตัวแปร `$PassiveMode`/`$UpdateMode` ใน `hooks.nsh` ถูกประกาศใน template NSIS ของ `@tauri-apps/cli` (ก่อนจุด `!insertmacro`) และแก้ข้อความใน `hooks.nsh` จาก "แท็บ ตั้งค่า" เป็น "หน้า ตั้งค่า"
- หลักฐานผลรันจริง (macOS, Rust 1.100.0) หลังปรับเวอร์ชัน: `npm test` — 31 passed · `npm run build` — passed (ไม่มีโค้ด mock ใน bundle) · `npm audit --audit-level=high` — 0 vulnerabilities · `cargo test --locked` — 51 passed (`packing-cam v1.0.13`) · `cargo clippy --locked --all-targets -- -D warnings` — passed · `cargo xwin clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed · smoke test UI (`npm run dev` + `?mock`): สแกนเริ่ม/จบคลิป, modal ไม่ดึงโฟกัสระหว่างอัด, ไม่มี console error
- push `main` + tag `v1.0.13` เพื่อ trigger workflow `Build Windows 64-bit Installer` (ออก `.exe`/`.msi` + GitHub Release) และ `CI (Windows Tests & Lint)`

## 2026-12-01 — จัดเก็บไฟล์คลิปแยกตามเดือน/วันที่และปฏิทินดูคลิปย้อนหลังแบบกล้องวงจรปิด
- **`src-tauri/src/config.rs`**: อัปเดต `build_video_rel_path` ให้จัดเก็บไฟล์เป็น `YYYY-MM_<MonthName>/YYYY-MM-DD/<order>-<stamp>-<millis>-<hex8>.mp4` (เช่น `2026-12_December/2026-12-01/...mp4`) โดยสร้างโฟลเดอร์อัตโนมัติถ้ายังไม่มีและเก็บเข้าโฟลเดอร์เดิมได้ทันทีเมื่อมีอยู่แล้ว
- **`src-tauri/src/db.rs` & `retention.rs`**: รองรับการ reconcile ทั้งโฟลเดอร์ 2 ชั้นแบบใหม่และ 3 ชั้นแบบเดิม (`YYYY/MM/DD`), ลบโฟลเดอร์ที่ว่างหลังคลิปหมดอายุ, และเพิ่ม `Database::video_calendar()` สรุปจำนวนและขนาดคลิปรายเดือน/รายวัน
- **Tauri IPC (`commands.rs`, `lib.rs`, `build.rs`, `capabilities/default.json`)**: เพิ่มคำสั่ง `list_video_dates` คืน `VideoCalendarDto`
- **Frontend (`src/lib/calendarBrowser.js`, `src/lib/calendarBrowser.test.js`, `src/lib/api.js`, `src/components/HistoryView.jsx`, `src/App.jsx`, `src/styles.css`)**: เพิ่มปฏิทินเลือกเดือนและวันที่ในหน้า **คลิปย้อนหลัง** แสดงจำนวนคลิปต่อวัน คลิกเลือกดูคลิปของวันนั้นหรือทั้งเดือนได้ทันที
- **เอกสาร (`docs/01`–`docs/03`, `README.md`)**: อัปเดตโครงสร้างโฟลเดอร์ใหม่และคำสั่ง `list_video_dates` เรียบร้อย

## 2026-12-01 — เพิ่มระบบอัปเดตเวอร์ชันในตัวโปรแกรม (1-Click In-App Updater)
- **`src-tauri/src/updater.rs` & `Cargo.toml`**: เพิ่ม `reqwest` (`native-tls`, `json`, `system-proxy`) สำหรับตรวจ GitHub Releases (`Korraphol/Packing-Cam`), บังคับ HTTPS + allowlist โฮสต์, ดาวน์โหลด `SHA256SUMS.txt` และตัวติดตั้ง `.exe`/`.msi` ลง `updates/`, ตรวจ SHA-256 แบบ constant-time, และเปิดตัวติดตั้งด้วย `/P /UPDATE /R` (NSIS) หรือ `/i <path> /passive` (MSI) ผ่าน `ShellExecuteExW`
- **Tauri IPC (`commands.rs`, `lib.rs`, `build.rs`, `capabilities/default.json`)**: เพิ่มคำสั่ง `check_for_update` และ `install_update` พร้อม event `update-progress`, lock กันกดซ้ำ, audit log `app_update`, และปิดโปรแกรมอย่างปลอดภัยหลังเปิดตัวติดตั้ง
- **Frontend (`src/lib/updateStatus.js`, `src/lib/updateStatus.test.js`, `src/components/AppMaintenanceSettings.jsx`, `src/components/StatusBar.jsx`, `src/components/SettingsView.jsx`, `src/App.jsx`, `src/styles.css`)**: ตรวจอัปเดตอัตโนมัติหลังเปิดโปรแกรม (เงียบ), แสดงปุ่มแจ้งเตือน `มีอัปเดต v...` บน StatusBar, เพิ่มปุ่ม **"ตรวจหาอัปเดต"** และ **"อัปเดตเลย"** พร้อมแถบความคืบหน้าและสรุป release notes ในหน้าตั้งค่า
- **เอกสาร (`docs/01`–`docs/03`, `README.md`)**: อัปเดตคำสั่ง `check_for_update`, `install_update` และ event `update-progress`

## 2026-12-01 — ทดสอบระบบทั้งหมดซ้ำและแก้ไขปัญหาที่พบ (ยังไม่ปรับเวอร์ชัน/ออก Release)
- **ปัญหาที่ 1 (Critical — Private Repo 404 on In-App Updater):** `Korraphol/Packing-Cam` เป็น Private Repository ทำให้การตรวจ/ดาวน์โหลดแบบไม่ใส่ Token ได้ HTTP 404 — แก้ไขใน `config.rs`, `integrity.rs`, `updater.rs`, `commands.rs`, `lib.rs`, `build.rs`, `capabilities/default.json`, `api.js`, `AppMaintenanceSettings.jsx`, `SettingsView.jsx` โดยเพิ่ม `updateRepo` (`owner/repo`), รองรับ optional GitHub Token ที่เข้ารหัส DPAPI ใน `update-token.bin` (หรือ `PACKING_CAM_UPDATE_TOKEN`, ไม่เก็บใน `config.json` และไม่คืนค่าให้ UI), ดาวน์โหลด asset ผ่าน GitHub API endpoint (`Accept: application/octet-stream`), และเพิ่มคำสั่ง `set_update_settings`
- **ปัญหาที่ 2 (Critical — CI FFmpeg Mirror 404):** `.github/workflows/build-windows.yml` ดึง mirror FFmpeg แบบ unauthenticated จึงได้ 404 บน Private Repo (พบใน log `v1.0.13`) — เปลี่ยนมาใช้ `gh release download` พร้อม `GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}` และคง fallback + SHA-256 check เดิม
- **ปัญหาที่ 3 (High — Strict CSP Inline Style):** พบ `style={{ width }}` ใน `src/components/AppMaintenanceSettings.jsx` ภายใต้ `style-src 'self'` — เปลี่ยนเป็น native `<progress className="update-progress-bar">` ใน CSS ล้วน (`grep -rn 'style=' src/` = 0)
- **ปัญหาที่ 4 (Medium — Async I/O & Windows Spawn Hardening):** เปลี่ยน `download_verified_installer` ใน `updater.rs` ให้ใช้ `tokio::fs` + `spawn_blocking` สำหรับ SHA-256 และ `rename_with_retry`, ตัด duplicate in-stream hasher ออก, Harden `spawn_update_installer` ผ่าน `uninstall::win_shell` (STA COM, `%TEMP%`, full `System32\msiexec.exe`, `"open"` -> `"runas"` fallback, UAC cancel handling), และปิด `work-site` webview ก่อนเปิดตัวติดตั้งใน `commands.rs::install_update`

## 2026-12-01 — ตรวจความปลอดภัยก่อนเปิด Public, ใส่ Open Source MIT License และออก Release v1.0.14
- **ตรวจ Secret / Password / Key ก่อนเปิด Public:** สแกนทั้ง working tree และประวัติ git ทั้งหมด ไม่พบ secret, token, password, private key, ใบรับรอง (`.pfx`/`.cer`) หรือไฟล์สื่อ/ข้อมูลลูกค้าจริงหลุดใน repo (ไฟล์ประวัติ `server/license-public.pem` เป็นเฉพาะ Ed25519 public key และ credential จำลองมีอยู่เฉพาะใน unit test)
- **Open Source License (MIT, ภาษาอังกฤษ):** อัปเดต `LICENSE` (MIT License มาตรฐาน), `src-tauri/LICENSE.rtf` (MIT License + ประกาศ Third-Party & FFmpeg LGPL-2.1-or-later สำหรับตัวติดตั้ง Windows), `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `LicenseModal.jsx`, `AppMaintenanceSettings.jsx`, `README.md` และสร้าง `THIRD_PARTY_NOTICES.md` ใหม่ ณ `v1.0.14` (Rust crates 321 แพ็กเกจ + npm UI 4 แพ็กเกจ)
- **ปรับเวอร์ชันเป็น `v1.0.14`:** รวมฟีเจอร์จัดเก็บไฟล์แยกเดือน/วันที่แบบกล้องวงจรปิด + ปฏิทิน, ระบบอัปเดตในตัวโปรแกรม 1 คลิก (รองรับทั้ง Public และ Private Repo + async I/O + Win32 spawn hardening), และแก้ CI FFmpeg mirror auth บน Windows

## [2026-12-04] Claude Code | รีวิวรวมทุกด้าน รอบ 8 (v1.0.14 @ `65ebdd0`) + แผนปรับปรุง — รายงานเสร็จ, ยังไม่ได้แก้โค้ด

- เพิ่ม `docs/12-full-review-and-improvement-plan.md`: รีวิว 5 ด้าน (recorder/overlay, DB/integrity/retention/config, IPC/updater/uninstall/NSIS, React UI, CI/dependency/license/เอกสาร) → ข้อค้นพบ `R1–R58` (High 6, Medium 18, Low 30, Info 4) พร้อมแผน Phase 0–4 และการตัดสินใจที่รอเจ้าของโปรเจกต์ (D1–D7)
- High ที่ตรวจซ้ำกับโค้ดจริงแล้ว: ตัวอัปเดตไม่ตรวจผู้เซ็น + v1.0.14 ไม่ได้เซ็น (R1), reconcile นำเข้า `.mp4` ใดก็ได้ที่ลึก 2–3 ชั้นแล้ว retention ลบทิ้ง (R2), ล้างคลิปตอนดิสก์ต่ำไม่มีอายุขั้นต่ำ (R3), สแกนซ้ำตอนจบคลิปทำให้อัดผิดออเดอร์ (R4), ข้ามการตรวจลายเซ็น record/audit ได้ด้วยการแก้ SQLite (R5), ผลจบคลิปถูกทิ้งเมื่อหมดเวลา (R6)
- เพิ่มรายการ `S50–S71` ใน `TODO.md`
- หลักฐานผลรันจริง (macOS, Node v26.13.1, Rust 1.100.0):
  - `npm ci --ignore-scripts` — 0 vulnerabilities · `npm test` — 36 passed, 0 failed · `npm audit --audit-level=high` — 0 vulnerabilities · `npm run build` — passed (JS 329.04 kB)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 59 passed, 0 failed · `cargo clippy --locked --all-targets -- -D warnings` — passed · `cargo xwin clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed
  - สคริปต์ Node ขับ `createScanController` ตัวจริงกับ IPC จำลอง: ยืนยันบั๊กการสแกน 5 ฉาก (ภาคผนวก A ใน `docs/12`)
  - `gh` (อ่านอย่างเดียว): release run และ CI run ของ v1.0.14 ผ่าน แต่ job `sign-and-bundle` ไม่มี PFX → ตัวติดตั้งไม่ได้เซ็น; Environment `windows-signing` และ `main` ไม่มี protection
- **ไม่ได้รัน:** Windows 10/11 จริง (กล้อง/สแกนเนอร์/ติดตั้ง), `cargo audit` บนเครื่อง; **ไม่ได้ commit**


## [2026-12-04] Antigravity | แก้ไขตาม docs/12 (Phase 0–1 + CI smoke test: S50–S62) — ผ่าน (ยังไม่ได้ทดสอบบน Windows จริง)

- **Updater, IPC, Uninstaller & NSIS (`S50`, `S59`, `S60` — `updater.rs`, `commands.rs`, `uninstall.rs`, `nsis/hooks.nsh`, `Cargo.toml`, `docs/03-api.md`):**
  - ผูก compile-time signer thumbprint (`PACKING_CAM_SIGNER_THUMBPRINT` รองรับ SHA-1/SHA-256) + ตรวจ Windows Authenticode (`WinVerifyTrust` + leaf cert thumbprint constant-time) และเปิดไฟล์ล็อก `FILE_SHARE_READ` ตลอด hash→verify→spawn (`R1`, `R18`); ปิดการติดตั้งอัปเดตในโปรแกรมเมื่อยังไม่ได้ผูกใบรับรอง (`inAppUpdateEnabled: false`) และล็อก `updateRepo` เป็น read-only (`D1`, `D2`)
  - อัปเดต config แบบ transactional (`update_config_transactionally`: บันทึก clone ลง `config.json` สำเร็จก่อนค่อยสลับในหน่วยความจำ, `R17`), เพิ่ม `diskTotalBytes`, `configLoadDegraded`, `configLoadError` ใน `RuntimeInfo`, บล็อก `export_video_as` เมื่อ `sha256` ว่างหรือลายเซ็น `Invalid` (`R5`)
  - เปลี่ยน download timeout เป็น `connect_timeout(30s)` + `read_timeout(60s)` (`R19`), จำกัดขนาดคำตอบ JSON/checksums + `without_url()` (`R42`), เพิ่ม `ShutdownGuard` ที่ซิงก์กับ `CameraEngine::set_shutting_down` และ teardown หลังเปิด installer/uninstaller สำเร็จเท่านั้น (`R33`), บังคับ MSI `/norestart` และห้าม fallback ข้าม NSIS↔MSI (`R37`), และลบ `update-token.bin` + `updates/` ใน NSIS `POSTUNINSTALL` (`R38`)
- **Recorder Engine & Windows Shutdown (`S54`, `S57`, `S58` — `recorder.rs`, `lib.rs`, `commands.rs`):**
  - เขียน sidecar `<final_stem>.pcam-meta.json` (`order_code`/`operator`/`station`/`started_at`) แบบ atomic และลบเฉพาะหลัง `db.insert_video` สำเร็จ; เส้นทางที่ `stop_recording` หมดเวลาจะส่งต่อ `"packing-cam-finalize"` worker คำนวณ SHA-256 และบันทึก DB ไม่ทิ้งคลิป (`R6`)
  - ย้าย SHA-256 ออกจาก capture thread, แนบ `deadline` ให้คำสั่งกล้อง, เพิ่ม Win32 subclass (`WM_QUERYENDSESSION` คืน `0` ขณะอัด/finalize, `WM_ENDSESSION` flush finalize-only) (`R12`, `R13`)
  - ปรับการเลือกโหมดกล้อง USB ให้บังคับเกณฑ์ FPS ขั้นต่ำก่อนความละเอียด, คงเศษส่วน `fps_num/fps_den` (29.97/59.94), คัดลอก native `IMFMediaType` ด้วย `CopyAllItems`, รวม `input_stride` และ auto-stop เมื่อ format เปลี่ยน (`R10`, `R11`, `R32`)
- **Database, Integrity, Retention & Config (`S51`, `S52`, `S55`, `S59` — `db.rs`, `integrity.rs`, `retention.rs`, `config.rs`):**
  - จำกัด reconcile เฉพาะโครงสร้างโฟลเดอร์ของแอป (`YYYY-MM_<Month>/YYYY-MM-DD`, `YYYY/MM/DD`) + `parse_clip_file_stem` ที่เข้มงวด และอ่าน `.pcam-meta.json` กู้ข้อมูลครบถ้วน (`R2`, `R6`)
  - เสริม low-disk cleanup (`R3`, `D5`): เฉพาะ volume เดียวกัน (`is_same_volume`), อายุ ≥ 3 วันและไม่ลบคลิปวันนี้, เพดาน 50 คลิป/รอบ, และหยุดเมื่อพื้นที่ไม่เพิ่ม
  - Schema v3: `app_meta` ลงนามเก็บ `signing_cutoff_id`, empty MAC หลัง cutoff / unknown `key_id` = `Invalid`, เก็บกุญแจเก่าใน `record-keyring.bin`, retry I/O ก่อนตัดสินใจหมุนกุญแจ, ตรวจ MAC แถว `pin`/`unpin` แบบ fail-safe, คอลัมน์ `deleting = 1` กัน pin race (`R5`, `R15`, `R16`)
  - retry อ่าน/stat `config.json` และเข้าโหมด `load_degraded` บล็อก `save()` เพื่อไม่ทับไฟล์ตั้งค่าเดิม (`R25`)
- **Frontend UI & Scan Machine (`S50`, `S52`, `S53`, `S55`, `S56` — `src/`):**
  - แก้ `scanMachine.js` ครบทั้ง 5 ฉากภาคผนวก A (กันสแกนซ้ำใน `stopping`/`idle`, เริ่มคิวก่อน refresh แบบเริ่มอย่างเดียว, D3 stop+warn ไม่ออโต้คิวเมื่อสแกนรหัสใหม่ระหว่างอัด, sync epoch, ปุ่มยกเลิกออเดอร์ที่รอ)
  - เพิ่ม `src/lib/kedmanee.js` แปลงแป้นพิมพ์ไทย → QWERTY อัตโนมัติพร้อมแจ้งเตือนและตรวจ CapsLock/inverted-case (`D4`)
  - อัปเดต UI `AppMaintenanceSettings.jsx`, `SettingsView.jsx`, `recordingStatus.js`, `updateStatus.js`, `tauriMock.js` สำหรับ D1/D2, คำเตือนเกณฑ์ลบดิสก์ S52, `configLoadDegraded`, และสถานะลายเซ็น/auto-stop ใหม่ (คง Strict CSP — `grep style= src/` = 0)
- **CI/Release & Docs (`S50`, `S61`, `S62` — `.github/workflows/*.yml`, `.cargo/audit.toml`, `docs/05-self-signed-code-signing.md`, `TODO.md`):**
  - แยกขั้นตอนเซ็นใน `sign-and-bundle` เป็น 3 ขั้นตอนปลอด PFX ระหว่าง `tauri bundle`, ใช้ `--locked` ทุก step, ย้าย ignore ไป `.cargo/audit.toml` + pin `cargo-audit =0.22.2` + `--deny unsound --deny yanked`, ตรวจเวอร์ชันตรงกันบน tag `v*`, สร้าง Draft release, เพิ่ม `tauri build --no-bundle -- --locked` ใน `ci.yml`, และเพิ่ม job `smoke-test-windows` ทดสอบ `.exe` + `.msi`
- **หลักฐานผลรันจริง (macOS, Rust + Node):**
  - `npm test` — 55 passed, 0 failed
  - `npm run build` — passed (63 modules, `dist/assets/index-DUvR6jvW.css` 32.46 kB, `dist/assets/index-ky_g4KMT.js` 339.45 kB)
  - `grep -rn 'style=' src/` — 0 matches (Strict CSP)
  - `ruby -ryaml` (`.github/workflows/ci.yml`, `.github/workflows/build-windows.yml`) + `python3 tomllib` (`.cargo/audit.toml`) — OK
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 93 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)
  - `PACKING_CAM_SIGNER_THUMBPRINT=0123456789abcdef0123456789abcdef01234567 cargo test --manifest-path src-tauri/Cargo.toml --locked updater::tests` — 12 passed, 0 failed
- **ไม่ได้รัน:** ทดสอบรันจริงบน Windows 10/11 (กล้อง USB/CCTV, `WinVerifyTrust`, `WM_QUERYENDSESSION`, ติดตั้ง `.exe`/`.msi` → `S63`) และตั้งค่า GitHub Admin UI ของ `S61` (เจ้าของโปรเจกต์); **ไม่ได้ commit**

## [2026-12-04] Antigravity | release: v1.0.15 — ผ่าน
- ปรับเวอร์ชันจาก `1.0.14` → `1.0.15` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `README.md`
- ผลรันหลังปรับเวอร์ชัน:
  - `npm test` — 55 passed, 0 failed
  - `npm run build` — passed (63 modules, `dist/assets/index-DUvR6jvW.css` 32.46 kB, `dist/assets/index-ky_g4KMT.js` 339.45 kB)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 93 passed, 0 failed
- เตรียม commit และ tag `v1.0.15` บน `main` เพื่อสร้าง Draft Release ผ่าน `.github/workflows/build-windows.yml`

## [2026-12-04] Antigravity | fix(ci): แก้ `.cargo/audit.toml` และออก v1.0.16 — ผ่าน
- แก้ `.cargo/audit.toml`: ลบบล็อก `[output]` (ที่ขาด field `quiet` ทำให้ `cargo-audit` parse error ใน CI) โดยคง `--deny unsound --deny yanked` บน CLI flag ของทั้ง `.github/workflows/ci.yml` และ `build-windows.yml`
- ปรับเวอร์ชัน `cargo-audit` ที่ pin ใน CI จาก `0.22.2` → `0.23.0` ให้ตรงกับ cache บน Windows runner
- ปรับเวอร์ชันจาก `1.0.15` → `1.0.16` (ไม่ย้าย tag `v1.0.15` เดิม) ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `README.md`
- ผลตรวจจริง:
  - `tomllib` (`.cargo/audit.toml`) + `ruby -ryaml` (`ci.yml`, `build-windows.yml`) — OK
  - `npm test` — 55 passed, 0 failed
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 93 passed, 0 failed

## [2026-12-04] Antigravity | fix(deps): อัปเดต pin-project-lite ที่ถูก yank และออก v1.0.17 — ผ่าน
- อัปเดต `pin-project-lite` ใน `src-tauri/Cargo.lock` จาก `0.2.18` (yanked) → `0.2.19` เพื่อผ่าน `cargo audit --deny yanked`
- แก้ regex ตรวจเวอร์ชัน `cargo audit --version` ใน `.github/workflows/ci.yml` และ `.github/workflows/build-windows.yml` (`^cargo-audit(?:-audit)?\s+`) เพื่อไม่ให้ compile `0.23.0` ซ้ำทุกครั้ง
- ปรับเวอร์ชันจาก `1.0.16` → `1.0.17` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `README.md`
- ผลตรวจจริง:
  - `ruby -ryaml` (`ci.yml`, `build-windows.yml`) — OK
  - `npm test` — 55 passed, 0 failed
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 93 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)

## [2026-12-04] Antigravity | fix(ci): ครอบ quote ให้ path ของ MSI smoke test และออก v1.0.15 — ผ่าน
- แก้ `.github/workflows/build-windows.yml` ขั้น `Smoke test MSI installer`: ครอบ `"..."` ให้ `$msiFile.FullName` และ log path ใน `msiexec.exe` (`/i` และ `/x`) เนื่องจากชื่อไฟล์มีช่องว่าง (`Packing Cam_...msi`) และเพิ่ม timeout 180 วินาทีพร้อมพิมพ์ท้าย log เมื่อค้าง
- ปรับเวอร์ชันกลับมาเป็น `1.0.15` (เรียงต่อจาก `v1.0.14` บน GitHub) ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `README.md` และล้าง tag ที่ยังไม่สำเร็จ (`v1.0.15`, `v1.0.16`, `v1.0.17`) ก่อนออก `v1.0.15` ใหม่
- ผลตรวจจริง:
  - `ruby -ryaml` (`build-windows.yml`) — OK
  - `npm test` — 55 passed, 0 failed
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 93 passed, 0 failed

## [2026-12-04] Antigravity | เพิ่มระบบลงนาม SHA256SUMS.txt ด้วย Ed25519 สำหรับใช้งานภายในองค์กร — ผ่าน (ยังไม่ commit)
- เพิ่มการตรวจลายเซ็น Ed25519 (`PACKING_CAM_UPDATE_PUBLIC_KEY` + `SHA256SUMS.txt.sig`) ในฝั่ง Rust updater (`src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/src/updater.rs`, `src-tauri/src/commands.rs`) โดยคงการตรวจ Authenticode (`PACKING_CAM_SIGNER_THUMBPRINT`) เป็นตัวเลือกเสริม
- เพิ่มสคริปต์สร้าง/ลงนาม/ตรวจลายเซ็น `SHA256SUMS.txt` แบบ zero-dep (`scripts/release-signing-key.mjs`, `scripts/release-signing-key.test.mjs`), อัปเดต `package.json` (`test` script) และ `.github/workflows/build-windows.yml` (pin `PACKING_CAM_UPDATE_PUBLIC_KEY`, ลงนาม `SHA256SUMS.txt.sig`, ตรวจลายเซ็นใน `smoke-test-windows`, คง Draft Release พร้อม Internal Organization Build banner)
- ปรับข้อความ UI/mock และเอกสาร (`src/lib/updateStatus.js`, `src/lib/updateStatus.test.js`, `src/components/AppMaintenanceSettings.jsx`, `src/dev/tauriMock.js`, `docs/03-api.md`, `docs/05-self-signed-code-signing.md`, `TODO.md`)
- ผลตรวจจริง (verified):
  - `npm test` — 59 passed, 0 failed (`src/lib/*.test.js` + `scripts/*.test.mjs`)
  - `npm run build` — ผ่าน (`dist/index.html`, `dist/assets/index-DUvR6jvW.css`, `dist/assets/index-BTaOEnJM.js`)
  - `grep -rn 'style=' src/` — 0 matches (Strict CSP compliant)
  - `ruby -ryaml -e "YAML.load_file('.github/workflows/build-windows.yml'); puts 'YAML OK'"` — `YAML OK`
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 97 passed, 0 failed
  - `PACKING_CAM_UPDATE_PUBLIC_KEY=d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a cargo test --manifest-path src-tauri/Cargo.toml --locked updater::tests` — 16 passed, 0 failed (81 filtered out)
  - `PACKING_CAM_SIGNER_THUMBPRINT=0123456789abcdef0123456789abcdef01234567 cargo test --manifest-path src-tauri/Cargo.toml --locked updater::tests` — 16 passed, 0 failed (81 filtered out)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — 0 warnings/errors
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — 0 warnings/errors
  - CLI smoke test (`generate` -> `sign` -> `verify` ใน `/tmp`) — `Signature verified OK`, `SMOKE_OK`


## [2026-12-04] Antigravity | release: v1.0.16 (Ed25519 internal signing) — ผ่าน
- สร้างคู่กุญแจ Ed25519 นอก repo และตั้งค่า GitHub Environment `windows-signing` (`PACKING_CAM_UPDATE_SIGNING_KEY`) + Repository Variable (`PACKING_CAM_UPDATE_PUBLIC_KEY` = `434743c2e43f171ef1c4589dc2e635811eaeed3abc1e7ae9079bf41d195f470c`) แล้วลบไฟล์กุญแจชั่วคราวออกทันที
- ปรับเวอร์ชันจาก `1.0.15` → `1.0.16` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `README.md`
- ผลทดสอบหลังปรับเวอร์ชัน:
  - `npm test` — 59 passed, 0 failed
  - `npm run build` — passed (63 modules, `dist/assets/index-DUvR6jvW.css` 32.46 kB, `dist/assets/index-BTaOEnJM.js` 339.49 kB)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 97 passed, 0 failed
- เตรียม commit, tag `v1.0.16` และ push ขึ้น `origin` เพื่อสร้าง Draft Release ผ่าน `.github/workflows/build-windows.yml`


## [2026-12-04] Antigravity | fix(deps): อัปเกรด ed25519-dalek เป็น 3.0.0 แก้ RUSTSEC-2026-0620 และออก v1.0.16 ใหม่ — ผ่าน
- อัปเกรด `ed25519-dalek` ใน `src-tauri/Cargo.toml` จาก `"2"` → `"3"` (`ed25519-dalek v3.0.0`, `curve25519-dalek v5.1.0`) เพื่อแก้ `RUSTSEC-2026-0620` (`curve25519-dalek 4.1.3` AVX-512 advisory) ที่พบใน CI ของ `v1.0.16`
- ผลตรวจจริงหลังอัปเกรด:
  - `npm test` — 59 passed, 0 failed
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 97 passed, 0 failed
  - `PACKING_CAM_UPDATE_PUBLIC_KEY=... cargo test --manifest-path src-tauri/Cargo.toml --locked updater::tests` — 16 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — 0 warnings
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — 0 warnings
- เตรียม commit และย้าย tag `v1.0.16` (ยังไม่มี Draft Release เดิม) เพื่อรัน `.github/workflows/build-windows.yml` ใหม่


## [2026-12-04] Antigravity | fix(history): แสดงเฉพาะไฟล์คลิปที่มีอยู่จริงบนดิสก์และซิงก์รายการอัตโนมัติ — ผ่าน
- ฝั่ง Backend (`src-tauri/src/config.rs`, `db.rs`, `commands.rs`, `media_server.rs`, `retention.rs`, `lib.rs`, `docs/03-api.md`):
  - เพิ่ม `VideoPathPresence` (cache `base_dir` และโฟลเดอร์แม่ต่อ query พร้อมตรวจ containment และกัน symlink เทียบเท่า `resolve_safe_video_path`) สำหรับตรวจสอบไฟล์จริงบนดิสก์แบบ live โดยไม่ลบแถว SQLite ระหว่างอ่าน (คงความสมบูรณ์ของ HMAC, `audit_log`, คลิปปักหมุด และกู้คืนอัตโนมัติหากย้ายไฟล์กลับหรือเสียบไดรฟ์คืน)
  - เพิ่ม `query_existing_videos` (ดึงข้อมูลเป็น batch พร้อมปล่อย DB mutex ก่อน stat ดิสก์, รองรับค้นหา/ช่วงวันที่/cursor/timestamp-only cursor/offset และคืน `hasMore` ที่แม่นยำ) และ `video_calendar_on_disk` โดยกรอง `deleting = 0` เสมอ
  - อัปเดต `toggle_pin_video` ให้ตรวจไฟล์จริงบนดิสก์ก่อนปักหมุด และเพิ่ม Tauri event `videos-changed` เมื่อพบไฟล์ของคลิปในฐานข้อมูลหายจากดิสก์ (`media_server` 404 แบบ throttle 500ms, `toggle_pin_video`, `open_video_in_explorer`, `export_video_as`, `verify_video_integrity`) หรือเมื่อ `retention` ลบคลิปในพื้นหลัง
- ฝั่ง Frontend (`src/lib/historySync.js`, `src/lib/historySync.test.js`, `src/App.jsx`, `src/components/HistoryView.jsx`, `VideoDetail.jsx`, `SettingsView.jsx`, `src/dev/tauriMock.js`, `src/styles.css`):
  - รีเฟรชรายการคลิป/คลิปล่าสุด/ปฏิทินอัตโนมัติเมื่อสลับเข้าหน้าประวัติ, รับ event `videos-changed`, กลับมาโฟกัสหน้าต่าง (ข้าม throttle ทันทีหลังเปิด Explorer/โฟลเดอร์), และเพิ่มปุ่ม "รีเฟรช" + ปุ่ม "แสดงคลิปทั้งหมด" เมื่อตัวกรองว่างเปล่า
  - จัดการ `selectedVideo` และ `lastVideo` ให้หายทันทีเมื่อไฟล์ถูกลบหรือย้ายออกพร้อมแจ้งเตือนภาษาไทย โดยคง reference เดิมขณะเล่นคลิปที่ยังมีอยู่ และรองรับ `<video onError>` แบบ CSP-safe ผ่าน Tauri IPC รวมถึงตรวจ error ไฟล์/โฟลเดอร์หายครบถ้วน
- ผลตรวจจริง (verified):
  - `npm test` — 73 passed, 0 failed (`765.7ms`)
  - `npm run build` — passed (64 modules, `dist/assets/index-CMbKWWlG.css` 32.53 kB, `dist/assets/index-BVe4-JVI.js` 348.69 kB)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 104 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings` — 0 warnings / 0 errors


## [2026-12-04] Antigravity | release v1.0.17 — อัปเวอร์ชันและออก tag v1.0.17
- ปรับเวอร์ชันจาก `1.0.16` → `1.0.17` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `README.md`
- รวมการแก้ไขระบบแสดงเฉพาะไฟล์คลิปที่มีอยู่จริงบนดิสก์และซิงก์รายการ/ปฏิทินอัตโนมัติ (fix history disk sync)
- เตรียม commit, tag `v1.0.17` และ push ขึ้น `origin` เพื่อสร้าง Draft Release ผ่าน `.github/workflows/build-windows.yml`


## [2026-12-04] Claude Code | เพิ่มระบบรายงานปัญหาเข้า GitHub Issues พร้อม log และข้อมูลเครื่อง + เด้งรายงานอัตโนมัติเมื่อแครช/ค้าง/ปิดตัวเอง — S72 เสร็จ (รอทดสอบบน Windows จริง S74)
- ตัดสินใจกับเจ้าของโปรเจกต์: ปลายทางตั้งค่าได้ (ค่าเริ่มต้น `Korraphol/Packing-Cam` ซึ่งเป็น public) + ปิดบังข้อมูลก่อนส่งเป็นค่าเริ่มต้น; Token ให้ผู้ดูแลใส่ในหน้าตั้งค่า (DPAPI) ไม่ฝังใน build
- Backend `src-tauri/src/issue_report.rs` (ใหม่), `lib.rs`, `commands.rs`, `config.rs`, `db.rs`, `build.rs`, `capabilities/default.json`, `Cargo.toml` (`Win32_System_SystemInformation`), `nsis/hooks.nsh`:
  - incident store `data\incidents\*.json` (สูงสุด 20), panic hook → incident + backtrace + event `app-incident`, session marker `session.json` ตรวจปิดตัวไม่ปกติ (ไม่ซ้ำกับ panic/hang ของรอบเดียวกัน; `WM_ENDSESSION`/`RunEvent::Exit` = ปิดปกติ), `fatal_startup_error` → incident `startup_failure`
  - hang watchdog: ping main event loop ทุก 2 วินาที (ค้าง ≥ 20 วินาที) + UI heartbeat ทุก 5 วินาทีเฉพาะตอนมองเห็น (ค้าง ≥ 30 วินาที), ข้ามช่วงเครื่อง sleep, บันทึกทันทีที่เริ่มค้างและอัปเดตเมื่อกลับมาตอบสนอง
  - ข้อมูลเครื่องจาก registry (`ProductName` แก้เป็น Windows 11 เมื่อ build ≥ 22000, `DisplayVersion`, build.UBR, BIOS manufacturer/model, CPU) + `GlobalMemoryStatusEx` + WebView2 version
  - `Redactor`: เลขออเดอร์จาก DB (รวมรูปแบบ `safe_order` และส่วนชื่อไฟล์คลิป `-YYYYMMDD-HHMMSS-mmm-hex8`), ชื่อผู้บันทึก, ชื่อผู้ใช้ใน path `\Users\<user>\`; credentials ใน URL / GitHub token / media token ถูกปิดบังเสมอ
  - รายงาน markdown: body ≤ 60,000 ตัวอักษร (log ใหม่สุด) + comment log เพิ่มสูงสุด 2 ส่วน, กัน `@mention`/code fence, labels (`bug`, `packing-cam-report`, ชนิด) retry ไม่ใส่ labels เมื่อ 422, rate limit 15 วินาที, บันทึกสำเนา `reports\report-*.md` (สูงสุด 30), fallback เปิด `issues/new` ที่กรอกข้อมูล (URL ≤ 7,000) + Explorer ที่ไฟล์รายงาน
  - 8 commands ใหม่: `get_pending_incidents`, `dismiss_incidents`, `record_ui_error`, `ui_heartbeat`, `preview_issue_report`, `submit_issue_report`, `set_issue_report_settings`, `open_issue_report_link` (เปิดได้เฉพาะ `https://github.com/{issueRepo}/issues…`)
- Frontend: `ReportIssueDialog.jsx` (ดูตัวอย่างข้อมูลที่จะส่ง, ไม่ต้องรายงาน/ไว้ทีหลัง/ส่ง, fallback ส่งผ่านเบราว์เซอร์), `IssueReportSettings.jsx`, `ErrorBoundary.jsx`, `src/lib/issueReport.js` + test, ปุ่ม "รายงาน" ใน `NavRail`, หน้าตั้งค่าหมวด "รายงานปัญหา", `App.jsx` (pending incidents, `window.onerror`/`unhandledrejection`, heartbeat, ไม่เด้งระหว่างอัด/อัปเดต และ focus ที่กรอบหน้าต่างแทนช่องข้อความเมื่อเด้งเอง เพื่อไม่ให้แย่งรหัสจากเครื่องสแกน), `tauriMock.js` (`__packingCamMock.incident()`)
- เอกสาร: `README.md`, `docs/02-architecture.md`, `docs/03-api.md`, `TODO.md` (S72–S74)
- ผลตรวจจริง (verified):
  - `npm test` — 82 passed, 0 failed (เพิ่ม `src/lib/issueReport.test.js` 9 tests)
  - `npm run build` — passed
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 118 passed, 0 failed (เพิ่ม `issue_report::tests` 14 tests)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings` — passed (macOS)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (โค้ด Windows: registry/`GlobalMemoryStatusEx`/`ShellExecuteW`)
  - ทดสอบ UI ด้วย `npm run dev` + `?mock`: เด้งเมื่อค้าง/UI error/panic, เลื่อนไปหลังจบคลิปขณะอัด, "ไว้ทีหลัง" ไม่เด้งซ้ำ, "ไม่ต้องรายงาน" ลบ incident, ส่งแบบ API และแบบเบราว์เซอร์, ตั้ง Token ในหน้าตั้งค่า
  - ยังไม่ได้ทดสอบ: ส่งเข้า GitHub จริงด้วย Token และบนเครื่อง Windows จริง (S74)


## [2026-12-04] Claude Code | ดึง log ออกมาเป็นไฟล์เพื่อส่งเอง (`export_logs`) — S75 เสร็จ (รอทดสอบบน Windows จริงใน S74)
- คำขอ: ให้ดึง log ออกมาไว้ในที่ที่เลือกเอง เพื่อส่งแยกแบบง่าย ๆ
- Backend `issue_report.rs`: command ใหม่ `export_logs` (หน้าต่าง Save ของ `rfd` เริ่มที่ Desktop, ชื่อไฟล์ `PackingCam-log-<COMPUTERNAME>-<YYYYMMDD-HHMMSS>.txt`), เนื้อหา = สรุปเครื่อง/สถานะโปรแกรม/incident ที่ค้าง (ชุดเดียวกับรายงาน GitHub) + log ทั้งหมด (`packing-cam.log.1` + `packing-cam.log`, สูงสุด 12 MB) ผ่าน `Redactor` ตาม `issueRedact`, UTF-8 BOM, ปฏิเสธ symlink/โฟลเดอร์, เขียน temp แล้ว rename, เปิด Explorer ที่ไฟล์, ไม่ลบ incident; ลงทะเบียนใน `build.rs`, `capabilities/default.json` (`allow-export-logs`), `lib.rs`
- Frontend: `exportLogs()` ใน `api.js`, `describeExportResult()` ใน `issueReport.js` (+ test), ปุ่ม "บันทึก log เป็นไฟล์..." ใน `ReportIssueDialog.jsx` (แนบคำอธิบายและสถานะหน้าจอ) และแถว "ดึง log ออกมาเป็นไฟล์" ใน `IssueReportSettings.jsx`, mock ใน `tauriMock.js`
- กู้ไฟล์ที่หายไปจาก working tree (`issue_report.rs`, `issueReport.js` + test, `ReportIssueDialog.jsx`, `IssueReportSettings.jsx`, `ErrorBoundary.jsx`) กลับมาครบพร้อมการแก้ไขก่อนหน้า
- เอกสาร: `docs/03-api.md`, `README.md`, `TODO.md` (S75)
- ผลตรวจจริง (verified):
  - `npm test` — 83 passed, 0 failed
  - `npm run build` — passed
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 122 passed, 0 failed (เพิ่ม test ชื่อไฟล์, เนื้อหาไฟล์ export ที่มี log ทั้งหมดและถูกปิดบัง, การเขียนไฟล์/ปฏิเสธปลายทางที่ไม่ถูกต้อง)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings` — passed (macOS)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed
  - ทดสอบ UI ด้วย `npm run dev` + `?mock`: ปุ่มในหน้าต่างรายงานและหน้าตั้งค่าแสดงตำแหน่งไฟล์ที่บันทึก
  - ยังไม่ได้ทดสอบ: หน้าต่าง Save จริงและการเปิด Explorer บน Windows (S74)


## [2026-12-04] Antigravity | fix(updater/ci): แก้ชื่อไฟล์ใน SHA256SUMS.txt ให้ตรงกับ GitHub Release และออก release v1.0.18 — ผ่าน
- แก้ปัญหาอัปเดตจาก `v1.0.16` → `v1.0.17` แล้วพบ `"ไม่พบค่า SHA-256 ของ Packing.Cam_... ใน SHA256SUMS.txt"` (เกิดจาก `productName` มีช่องว่างทำให้ไฟล์บน GitHub Releases ถูกแปลงเป็นจุด `.` ขณะที่ `SHA256SUMS.txt` ยังเป็นช่องว่าง):
  - `.github/workflows/build-windows.yml`: normalize ชื่อไฟล์ตัวติดตั้ง (แทนที่ช่องว่างด้วย `.`, ตรวจรูปแบบ `^[A-Za-z0-9._-]+$`, กันชื่อซ้ำ) ก่อนสร้าง `SHA256SUMS.txt` และเซ็น `SHA256SUMS.txt.sig` เพื่อให้เครื่องที่รัน `v1.0.16` เดิมอัปเดตตรงมา `v1.0.18` ได้ทันที พร้อมเพิ่ม guard ใน `smoke-test-windows`
  - `src-tauri/src/updater.rs`: เสริม `parse_sha256sums` ให้ตัด UTF-8 BOM, เทียบชื่อตรงตัวก่อน, รองรับ fallback ชื่อแบบ GitHub (ช่องว่าง ↔ จุด) เมื่อไม่กำกวม และปฏิเสธหากพบ hash ขัดแย้ง (+ unit test)
- ปรับเวอร์ชันจาก `1.0.17` → `1.0.18` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `README.md` (รวมงาน S72 `issue_report`, S75 `export_logs` และแก้ updater SHA-256)
- ผลตรวจจริง (verified):
  - `ruby -ryaml -e 'YAML.load_file(".github/workflows/build-windows.yml"); puts "YAML OK"'` — `YAML OK`
  - `npm test` — 83 passed, 0 failed (`808.85ms`)
  - `npm run build` — passed (68 modules, `dist/assets/index-DhSzuver.css` 34.95 kB, `dist/assets/index-Xdf7ejc8.js` 374.57 kB)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 122 passed, 0 failed (`0.35s`)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings` — 0 warnings / 0 errors
- เตรียม commit, tag `v1.0.18` และ push ขึ้น `origin`



## [2026-12-05] Antigravity | feat(issue-report): เพิ่ม Cloudflare Worker Issue Relay สำหรับส่งรายงานตรงเข้า GitHub Issues แบบ Zero-Config และแก้บัคระบบรายงานปัญหา — S76 เสร็จ (รอ deploy Worker S73 และรัน Windows CI)
- Cloudflare Worker Issue Relay (`relay/cloudflare-worker/wrangler.toml`, `package.json`, `src/index.js`, `test/index.test.mjs`):
  - Worker ESM แบบ zero-dependency (รองรับ Cloudflare Workers Free Tier): `GET /health` (ไม่เปิดเผย secret), `POST /` และ `POST /v1/report`, ตรวจ `X-Packing-Cam-Key` แบบ constant-time (เมื่อตั้ง `INTAKE_KEY`), ตรวจขนาด stream จริง `<= 256 KB`, ตรวจ JSON schema v1 + กรอง `labels` ตาม allowlist (รวม `"crash"`, บังคับมี `"packing-cam-report"`), rate limit (รองรับ Cloudflare `RATE_LIMITER` binding + in-memory sliding window ที่จำกัดขนาด map และคืน `429` + `Retry-After`), ล็อก `GITHUB_REPO` ฝั่งเซิร์ฟเวอร์, retry ไม่ใส่ labels เมื่อ GitHub ตอบ `422`/`403`, ส่ง follow-up comments พร้อม `warning` แบบ non-fatal และ sanitize error `500`/`502` ไม่ให้รั่วไหล token
- Backend (`src-tauri/src/config.rs`, `commands.rs`, `issue_report.rs`, `updater.rs`):
  - เพิ่ม `config.issue_endpoint` + `validate_issue_endpoint` (`https://`, ห้าม userinfo/fragment/localhost/private/link-local IP ใน non-test builds), รองรับ `PACKING_CAM_ISSUE_ENDPOINT` / `PACKING_CAM_ISSUE_INTAKE_KEY` (compile-time `option_env!` + runtime env) และ `PACKING_CAM_ISSUE_TOKEN` env fallback; ส่ง `X-Packing-Cam-Key` เฉพาะ endpoint ที่ฝังหรือมาจาก env เท่านั้น ไม่ส่งไปยัง host ที่กำหนดเอง
  - ขยาย `RuntimeInfo` (`issueEndpoint`, `issueEndpointSource`, `hasIssueRelay`, `canSubmitDirectly`) และ `set_issue_report_settings` (`endpoint`, `clearEndpoint`) พร้อมบันทึก `AppConfig` แบบ transaction ก่อนเขียน/ลบ `issue-token.bin`
  - แก้บัคทั้งหมดจากการตรวจสอบ: `last_submit` cooldown นับเฉพาะหลังส่งตรงสำเร็จ (`mode: "browser"` ไม่ติด cooldown), อ่าน `json["errors"]` เมื่อ GitHub 422 และ retry ไม่ใส่ labels ทั้ง `422`/`403`, อนุญาต redirect เฉพาะ `https://api.github.com` (สูงสุด 3 ครั้ง), จำกัดขนาด response 512 KB และปฏิเสธ `number == 0`, ลบ `.max(2_000)` floor พร้อมคุม body `<= 64,000` ตัวอักษร, ลด `MAX_PREFILL_URL_LEN` เหลือ `1,900` สำหรับ `ShellExecuteW`, แก้ข้อความ log ชื่อไฟล์ token และเพิ่ม mock-HTTP unit tests ใน `issue_report.rs`
- Frontend (`src/lib/api.js`, `src/lib/issueReport.js`, `src/lib/issueReport.test.js`, `src/components/ReportIssueDialog.jsx`, `IssueReportSettings.jsx`, `ErrorBoundary.jsx`, `src/App.jsx`, `src/dev/tauriMock.js`):
  - รองรับ `method: "relay"` ใน `describeSubmitResult`, แสดงสถานะ `ส่งตรง (GitHub Token)` / `พร้อมส่งตรงอัตโนมัติ` / `ส่งผ่านเบราว์เซอร์` และช่องตั้งค่า `issueEndpoint` + ปุ่มล้างค่ากำหนดเองในหน้าตั้งค่าผู้ดูแล
  - แก้บัค `canFallback` หายหลังลองส่งซ้ำพลาด, แก้ปุ่ม Escape/backdrop หลังส่งสำเร็จให้ส่งสถานะ `'submitted'` เพื่อลบ incident ที่ส่งแล้ว, อัปเดต preview `<details>` อัตโนมัติแบบ debounce เมื่อแก้ฟอร์ม, และแก้ `App.jsx` camera lookup (`item.deviceId === deviceId`)
- CI & Docs (`.github/workflows/build-windows.yml`, `.github/workflows/ci.yml`, `package.json`, `docs/03-api.md`, `docs/13-issue-relay-setup.md`, `TODO.md`):
  - ต่อ `PACKING_CAM_ISSUE_ENDPOINT` (Repo Variable พร้อมตรวจ `https://`) และ `PACKING_CAM_ISSUE_INTAKE_KEY` (Repo Secret) เข้าขั้น build ใน `build-windows.yml`, เพิ่ม `node --test relay/cloudflare-worker/test/index.test.mjs` ใน `ci.yml` และ `build-windows.yml`, เพิ่ม script `test:relay` ใน `package.json`, อัปเดตสัญญา API ใน `docs/03-api.md` และเพิ่มคู่มือติดตั้งภาษาไทย `docs/13-issue-relay-setup.md`
- ผลตรวจจริง (verified):
  - `npm test` — 85 passed, 0 failed
  - `npm run test:relay` — 19 passed, 0 failed
  - `npm run build` (`vite build`) — passed (68 modules)
  - Rust (`src-tauri/**`): ตรวจ static audit ครบทุกไฟล์ผ่าน (เครื่องนี้ไม่มี crate cache สำหรับออฟไลน์ใน sandbox และไม่มี `clippy` — รอรัน `cargo test --manifest-path src-tauri/Cargo.toml --locked` และ `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` บน Windows CI หลัง push)


## [2026-12-05] Antigravity | ops(issue-relay): Deploy Cloudflare Worker `packing-cam-issue-relay` และทดสอบส่งเข้า GitHub Issues จริง — S73 ผ่าน
- สร้าง `workers.dev` subdomain (`packing-cam-relay.workers.dev`) และ deploy `relay/cloudflare-worker/src/index.js` เป็น `packing-cam-issue-relay` บน Cloudflare (`GITHUB_REPO=Korraphol/Packing-Cam`, `RATE_LIMIT_MAX=5`, `RATE_LIMIT_WINDOW_SEC=600`, ผูก Secret `GITHUB_TOKEN` แบบ `secret_text`)
- ตั้ง GitHub Repo Variable `PACKING_CAM_ISSUE_ENDPOINT=https://packing-cam-issue-relay.packing-cam-relay.workers.dev/v1/report` บน `Korraphol/Packing-Cam` (ตรวจด้วย `gh variable list`)
- ผลตรวจจริง (verified):
  - `GET https://packing-cam-issue-relay.packing-cam-relay.workers.dev/health` → `HTTP/2 200` (`{"ok":true,"service":"packing-cam-issue-relay"}`)
  - `POST https://packing-cam-issue-relay.packing-cam-relay.workers.dev/v1/report` → `HTTP/2 201` สร้าง `https://github.com/Korraphol/Packing-Cam/issues/1` (`"warning":null`) และปิด smoke-test issue เรียบร้อยแล้ว (`gh issue close 1 --reason "not planned"`)


## [2026-12-05] Antigravity | fix(ui): แก้ปัญหา footer ตกขอบและข้อความภาษาไทยถูกตัด — ผ่าน
- สาเหตุ:
  - `.status-bar` ใน `src/styles.css` ใช้ความสูงคงที่ `height: 26px` พร้อม `padding: 0 8px` และ `overflow: hidden` และ `.status-item` ใช้ `overflow: hidden` โดยไม่มีระยะห่างแนวตั้ง ทำให้สระบน/ล่างและวรรณยุกต์ภาษาไทย (`Leelawadee UI` บน Windows WebView2) หรือเมื่อหน้าจอมี scaling ถูกตัดขอบด้านล่าง/เห็นข้อความไม่เต็ม
  - `.app-shell` ใช้ `height: 100vh` โดยไม่มี `overflow: hidden`, `.nav-rail` และ `.view > *` / `.station-view` ขาด `min-height: 0` และ `grid-template-rows: minmax(0, 1fr)`, และใน `HistoryView` เมื่อหน้าต่างเตี้ย (เช่น 520px พร้อมแถบแจ้งเตือน + ปฏิทินเปิดอยู่) `.history-list-pane` ดัน `<footer className="pane-footer">` ล้นออกนอกกรอบทับ `.status-bar` และตกขอบล่าง
  - `.modal-header` / `.modal-footer` ใน `LicenseModal` และ `ReportIssueDialog` ขาด `flex: 0 0 auto` ทำให้เสี่ยงถูกบีบเมื่อความสูงหน้าต่างจำกัด รวมถึง `.truncate` ที่ใช้ในปุ่ม `.btn-sm` (`line-height: 1`)
- การแก้ไข:
  - `src/components/StatusBar.jsx`: ครอบข้อความในแต่ละช่องด้วย `<span className="status-item-text">` เพื่อรองรับ ellipsis แนวนอนโดยไม่ตัดสระ/วรรณยุกต์แนวตั้ง และคง Strict CSP (ไม่มี inline `style=`)
  - `src/styles.css`:
    - เปลี่ยน `.status-bar` จาก `height: 26px; overflow: hidden` เป็น `min-height: 32px; padding: 4px 10px; line-height: 1.5; overflow-x: clip` และปรับ `.status-item` / `.status-item-text` / `.status-link` / `.status-update-pill` ให้มี `line-height` และ `padding` แนวตั้งที่รองรับตัวอักษรภาษาไทยครบถ้วน
    - ปรับ `.app-shell` เป็น `height: 100%; min-height: 0; overflow: hidden;`, เพิ่ม `min-height: 0` / `overflow: hidden` / `grid-template-rows: minmax(0, 1fr)` ให้ `.nav-rail`, `.app-content`, `.view > *`, `.station-view`, `.history-view`, `.settings-view`
    - ปรับ `.history-list-pane` (`overflow: hidden`), `.data-table` (`flex: 1 1 0; min-height: 0`), `.calendar-browser` (`flex: 0 1 auto; min-height: 0; overflow-y: auto`), `.pane-footer` (`flex: 0 0 auto; min-height: 44px; padding: 8px 16px`) และ `.modal-card` / `.modal-header` / `.modal-footer` / `.license-text` / `.report-dialog` / `.truncate`
- ผลตรวจจริง (verified):
  - `npm test` — 85 passed, 0 failed
  - `npm run build` (`vite build`) — passed (68 modules, `dist/assets/index-DtgiqTPq.css` 35.68 kB, `dist/assets/index-j_PxmO7U.js` 378.86 kB)
  - อัปเดตเวอร์ชันเป็น `v1.0.20` (`package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `README.md`) และ push tag `v1.0.20`


## [2026-12-05] Claude Code | fix(ui): footer ตัวหนังสือขาดครึ่งบนจอเล็ก/DPI สูง + footer แบบ flexible — ผ่าน (รอทดสอบบน Windows จริง: S78)
- สาเหตุหลัก (รอบก่อน v1.0.20 แก้แค่ CSS จึงยังไม่หาย):
  - `src-tauri/src/lib.rs` สร้าง webview หลักด้วย `add_child(..., LogicalSize::new(1360.0, 860.0))` แบบตายตัว และใช้ `.auto_resize()` ซึ่งใน `tauri-runtime-wry` 2.13 จะเก็บ `width_rate/height_rate = ขนาด webview / inner size ของหน้าต่างตอนสร้าง` แล้วคูณอัตรานี้ทุกครั้งที่ resize
  - เมื่อ Windows บีบหน้าต่างให้เล็กกว่า 1360×860 (จอ 1366×768, 1920×1080 @150% ฯลฯ) อัตราจะ > 1 ตลอดอายุหน้าต่าง → webview สูงกว่าหน้าต่าง ขอบล่าง (status bar) หลุดออกนอกหน้าต่าง ตัวหนังสือเห็นครึ่งเดียว แม้ maximize ก็ไม่หาย
- การแก้ไข:
  - `src-tauri/src/lib.rs`: สร้าง child webview ด้วย `window.inner_size()` จริง (อัตรา = 1 พอดี), เพิ่ม `main_window_sizes()` ปรับขนาดเริ่มต้น/ขั้นต่ำให้พอดี work area ของจอหลัก (`primary_monitor().work_area()`) + `.center()`; fallback 1360×860 / 960×640 เมื่ออ่านจอไม่ได้; เพิ่ม unit test 3 ตัว
  - `src/components/StatusBar.jsx`: แบ่ง footer เป็น `status-group-main` (กล้อง/แหล่งภาพ/สถานี) และ `status-group-meta` (ดิสก์/เวอร์ชัน/อัปเดต/credit/License); เวอร์ชันไม่ถูกย่อ (`status-fixed`)
  - `src/styles.css`: `.status-bar` เป็น `flex-wrap: wrap` — พื้นที่พอแสดงบรรทัดเดียว ไม่พอให้กลุ่ม meta ขึ้นบรรทัดที่ 2 แทนการตัดทิ้ง (เอา `overflow-x: clip` ที่ตัว bar ออก, ลบ `.status-spacer`), ข้อความตัดเฉพาะแนวนอน (`overflow-x: clip; overflow-y: visible; text-overflow: ellipsis`) ไม่ตัดสระ/วรรณยุกต์ไทยแนวตั้ง, ลบ hack `margin-block` ติดลบ
- ผลตรวจจริง (verified):
  - `npm test` — 85 passed, 0 failed
  - `npm run build` — passed (`index-CXqiKzMX.css` 35.81 kB, `index-kAF1a6Zk.js` 378.97 kB)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 133 passed, 0 failed (รวม `main_window_*` 3 ตัว)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` (macOS host) — passed; ยังไม่ได้รัน `cargo xwin clippy` target Windows
  - Vite dev `?mock` ใน browser: 1440×860 / 960×640 แสดงบรรทัดเดียว, 720×520 และ 400×520 wrap เป็น 2 บรรทัด, `footer.bottom == innerHeight` และไม่มี horizontal scroll ทุกขนาด


## [2026-12-05] Antigravity | feat(issue-report): เพิ่มระบบแนบรูปภาพส่งรายงานปัญหา (เลือกไฟล์ / ลากวาง / Ctrl+V) + เก็บบน Cloudflare KV — S79 ผ่าน (รอทดสอบบน Windows จริง: S74)
- Frontend (`src/lib/imageAttachment.js`, `src/lib/issueReport.js`, `src/lib/issueReport.test.js`, `src/components/ReportIssueDialog.jsx`, `src/components/Icon.jsx`, `src/styles.css`, `src/dev/tauriMock.js`):
  - แนบได้สูงสุด 3 รูป (PNG/JPEG/WebP ≤ 1.5 MiB/รูป) ผ่านปุ่มเลือกไฟล์, ลากวาง (Drag & Drop) และ `Ctrl+V`/`Cmd+V` วางภาพหน้าจอจากคลิปบอร์ด
  - ย่อขนาดไม่เกิน `1600px` และบีบอัด/ลบ EXIF ผ่าน `<canvas>` บนเครื่องก่อนส่ง พร้อมแสดงภาพตัวอย่างด้วย `data:` URL ตาม Strict CSP (ไม่ใช้ `URL.createObjectURL` / inline `style=`)
  - อัปเดต `preview_issue_report` mock และข้อความผลส่งใน `describeSubmitResult` ให้ระบุจำนวนภาพแนบ (`attachmentCount`)
- Backend Rust (`src-tauri/src/issue_report.rs`):
  - เพิ่ม `ReportAttachment` (`attachments` ใน `ReportRequest`) และ `SubmitResult.attachment_count`, ขยาย `MAX_RELAY_PAYLOAD_BYTES` เป็น ~6.5 MiB (`6_815_744` bytes)
  - เขียนตัวถอดรหัส base64 แบบไม่เพิ่ม crate ใหม่ + ตรวจ magic bytes จริง (PNG/JPEG/WebP) ให้ตรงกับ `mimeType`, สรุป `## ภาพแนบ` ใน preview โดยไม่ใส่ raw base64, บันทึกสำเนา `report-*-imgN.<ext>` และเก็บกวาดใน `prune_old_reports_in`, พร้อมแจ้ง `warning` เมื่อส่งแบบ direct PAT (`api`) และระบุคำแนะนำลากไฟล์รูปเมื่อส่งแบบ `browser`
- Cloudflare Worker (`relay/cloudflare-worker/src/index.js`, `wrangler.toml`, `test/index.test.mjs`, `docs/03-api.md`, `docs/13-issue-relay-setup.md`):
  - รับ `attachments` (ขยาย limit stream เป็น ~6.5 MiB), ตรวจ base64 + magic bytes, เก็บลง Cloudflare KV (`ISSUE_ATTACHMENTS`, TTL 180 วัน), ฝัง Markdown `![ภาพแนบ ...]` ลงใน Issue (หรือย้ายไป comment หากเกิน 65,000 ตัวอักษร), และเปิด route `GET`/`HEAD /v1/attachments/<id>.<ext>` พร้อม `Content-Security-Policy: default-src 'none'; sandbox` และ `X-Content-Type-Options: nosniff`
- Deployment & ผลตรวจจริง (verified):
  - `npm test` — 87 passed, 0 failed
  - `npm run test:relay` — 27 passed, 0 failed
  - `npm run build` (`vite build`) — passed (69 modules)
  - Rust: ตรวจ static Clippy `-D warnings` (แก้ `clippy::useless_vec` + ลบ no-op `#[serde(default)]`) และคอมไพล์/รัน pure-Rust helper test (`rustc 1.100.0 --edition=2021 --test -D warnings`) ผ่าน 0 warnings (ยังรอ Windows CI รัน `cargo clippy` / `cargo test` เต็มชุด)
  - Cloudflare KV & Live Smoke Test: สร้าง KV namespace `packing-cam-issue-attachments` (`b0dafd7495af4bc4b594276cde235f9e`), deploy Worker รอบใหม่ (คง Secret `GITHUB_TOKEN`), ยิง `POST /v1/report` พร้อม PNG 1×1 → `HTTP/2 201` สร้าง `https://github.com/Korraphol/Packing-Cam/issues/2` (`attachmentCount: 1`), `HEAD` URL รูปภาพจาก KV คืน `HTTP/2 200` (`image/png`, `content-security-policy: default-src 'none'; sandbox`), และปิด issue `#2` แล้ว

## [2026-12-05] Claude Code | รีวิวรวมทุกด้าน รอบ 9 (v1.0.20 @ `735b885` + working tree) + แผนปรับปรุง — รายงานเสร็จ, ยังไม่ได้แก้โค้ด

- เอกสาร: [`docs/14-full-review-round9-and-improvement-plan.md`](docs/14-full-review-round9-and-improvement-plan.md) — ข้อค้นพบ `T1–T51` (High 7, Medium 22, Low 18, Info 4), ตรวจสถานะงานรอบ 8 (`R1–R58`), แผน Phase 0–4 และการตัดสินใจ D8–D13
- TODO: เพิ่มส่วน "รีวิวรวมทุกด้าน รอบ 9" เป็น `S80–S95` (ไม่ได้แก้สถานะรายการเดิม)
- ผลตรวจจริง (macOS, Node v26.13.1, Rust 1.100.0):
  - `npm ci --ignore-scripts` / `npm audit --audit-level=high` — 0 vulnerabilities
  - `npm test` — 87 passed, 0 failed · `npm run test:relay` — 27 passed, 0 failed
  - `npm run build` — ผ่าน
  - `cargo test --locked` — 138 passed, 0 failed
  - `cargo clippy --locked --all-targets -- -D warnings` (mac + xwin Windows target) — **fail 2 errors** ในงาน S79 ที่ยังไม่ commit (`issue_report.rs:1169`, `:4505`)
  - สคริปต์ขับ `createScanController` จริง: ฉาก A1–A5 ของรอบ 8 ผ่าน, พบฉากใหม่ P1/P2/P3/P5 ไม่ผ่าน
  - `gh` อ่านอย่างเดียว: release v1.0.15–v1.0.20 ไม่มี Authenticode, `windows-signing` ไม่มี protection rule, ไม่มี ruleset/branch protection, immutable releases ปิด
- ยังไม่ได้ทำ: `cargo audit` (ไม่ได้ติดตั้งบนเครื่อง), ทดสอบบน Windows/กล้อง/เครื่องสแกนจริง, ไม่ได้ยิงคำขอไปยัง relay ที่ deploy อยู่


## [2026-12-05] Antigravity | refactor(issue-report): ตัดระบบแนบรูปภาพ (S79) ออกทั้งหมด และลบ Cloudflare KV Namespace (ปิดช่องโหว่ T2) — ผ่าน
- ย้อนกลับไฟล์ระบบแนบรูปภาพ (`S79`) ที่ยังไม่ commit ทั้งหมดกลับสู่ `HEAD` (`735b885`): `src-tauri/src/issue_report.rs`, `src/lib/issueReport.js`, `src/lib/issueReport.test.js`, `src/components/ReportIssueDialog.jsx`, `src/components/Icon.jsx`, `src/dev/tauriMock.js`, `relay/cloudflare-worker/{src/index.js,test/index.test.mjs,wrangler.toml}`, `docs/03-api.md`, `docs/13-issue-relay-setup.md`; ลบ `src/lib/imageAttachment.js` และลบ block `.report-attachments` ออกจาก `src/styles.css` (คงระบบส่งรายงานข้อความ/log และงานแก้ footer `S77` ไว้ทั้งหมด)
- Cloudflare: deploy Worker `packing-cam-issue-relay` กลับเป็นรุ่นไม่มี KV binding (คง Secret `GITHUB_TOKEN` ไว้ครบ) และลบ KV namespace `packing-cam-issue-attachments` (`b0dafd7495af4bc4b594276cde235f9e`) เรียบร้อยแล้ว (`remainingKvCount: 0`)
- อัปเดต `TODO.md` (`S79`, `S74`, `S80`, `S82`)
- ผลตรวจจริง (verified):
  - `npm test` — 85 passed, 0 failed
  - `npm run test:relay` — 19 passed, 0 failed
  - `npm run build` (`vite build`) — passed (68 modules, 446ms)
  - `GET https://packing-cam-issue-relay.packing-cam-relay.workers.dev/health` → `HTTP/2 200` (`{"ok":true,"service":"packing-cam-issue-relay"}`)
  - `GET https://packing-cam-issue-relay.packing-cam-relay.workers.dev/v1/attachments/f7747309-7bf1-4c6e-8924-6a5e8af2cfab-fa071ba18fbd8dbd.png` → `HTTP/2 404` (`{"error":"Not found","code":"not_found"}`)


## [2026-12-05] Antigravity | security & reliability round 9 fixes (`S80–S95` / `T1–T51`) — ผ่านทุกชุดทดสอบและ clippy (รอตั้งค่า GitHub Admin UI + ทดสอบ Windows จริง)

- **Issue Relay (`relay/cloudflare-worker/` — `T1`, `T36`, `T39`, `S82`):** รองรับ GitHub App (`RS256` JWT + installation access token cache) พร้อม fallback `GITHUB_TOKEN`, เพิ่ม `neutralizeMarkdown` (`@\u200B`, `#\u200B123`, defang URL) + `UNAUTHENTICATED_BANNER`, `DAILY_REPORT_LIMIT` (100/UTC day), `RATE_LIMITER_WINDOW_SEC` + IPv6 `/64` normalization, idempotency ด้วย `reportId`, และจำกัดการ retry ไม่ใส่ labels เฉพาะ `422`/label-permission `403` (คงการถอด KV รูปแนบไว้สมบูรณ์)
- **Updater, Uninstall & CI (`src-tauri/src/{updater,uninstall}.rs`, `src-tauri/Cargo.toml`, `scripts/release-signing-key.*`, `.github/workflows/build-windows.yml` — `T3`, `T19`–`T21`, `T40`, `T46`, `S81`, `S88`, `S92`):** รองรับ Ed25519 multi-key (`PACKING_CAM_UPDATE_PUBLIC_KEY` + `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY`), normalize thumbprint ที่มี `-`, ปฏิเสธ unknown `InstallMethod`, ถือ `OwnedProcessHandle` + lock (`msi-lock-guard`) จน `msiexec` จบ, ล้าง token/updates เมื่อถอน MSI, เพิ่ม `rust-version = "1.88"`, `sign_release` ลงนามเฉพาะ `refs/tags/v<version>`, tag build fail เมื่อไม่มี key/`.sig`, และเพิ่มความลึก `smoke-test-windows`
- **Frontend & Scan State Machine (`src/` — `T9`–`T11`, `T14`, `T16`, `T17`, `T23`–`T25`, `T28`, `T30`, `T33`, `T36`, `T39`, `T42`, `T43`, `T48`, `S83`, `S84`, `S89`–`S91`):** ยกเลิก auto-open modal หลังจบคลิป (เปลี่ยนเป็น InfoBar + NavRail badge), เพิ่ม `reqEpoch` guard รอบ `await` และกัน `lastStopCode` ตลอด `stopping` ใน `scanMachine.js` (พร้อม regression test P1–P5), `kedmanee.js` ปฏิเสธข้อความผสมไทย-ASCII, แสดงป้ายแจ้งเตือนสาธารณะ + checkbox ยินยอม + `reportId` ใน `ReportIssueDialog.jsx`, ยืนยันก่อนปิด `issueRedact`/ตั้ง custom endpoint, แสดงธง `missing`/`origin`/`Unverifiable` ใน History/Detail, ป้องกัน `reconnectingRef` ชนกัน, แสดงแถบเตือน `configLoadDegraded` และ retry `get_runtime_info`, ลบ `saveWorkUrl` ที่ไม่ได้ใช้ (คงงาน `S77` footer ครบ)
- **Recorder, Retention & Config (`src-tauri/src/{recorder,retention,config,commands,lib}.rs` — `T4`, `T12`–`T15`, `T30`–`T34`, `R14`, `S85`, `S87`):** ใช้ basic `MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING` + ตั้ง native media type ก่อนขอ RGB32 + enum โหมดจน `MF_E_NO_MORE_TYPES`, deadline เผื่อ 3 วินาที + abort เมื่อ `StartRecording` reply หลุด, `PendingPersistTracker` กันปิดแอป/shutdown จนบันทึก DB เสร็จ, ส่ง `recording-stopped` ทันทีและแยก `recording-finalize-late`, `ActiveRecording::Drop` Finalize + `catch_unwind`/respawn/retry + recycling buffer ของ CCTV, ย้าย/กวาด `.pcam-meta.json` sidecar ค้าง, และบล็อก `start_recording` เมื่อ `configLoadDegraded`
- **Database & Integrity (`src-tauri/src/{db,integrity,commands,lib}.rs` — `T5`, `T6`, `T8`, `T22`–`T26`, `T41`, `S86`):** อัปเกรด schema v4 (`origin`), MAC v2 ครอบ `id`+`origin`, สร้าง `signing_cutoff_id` + signed `legacy_manifest` เฉพาะ DB ที่ยังไม่เคยลงนาม/audit, เพิ่ม signed `audit_hwm` + cross-check `videos` (`orphanedRecords`), ไม่เขียนทับ `record-keyring.bin` เมื่อ I/O ล้มเหลวชั่วคราว, แยก `RecordSignature::Unverifiable` (`ensure_current_key_registered`) ออกจาก `Invalid`, คืนแถว `missing` แทนการซ่อน + ชี้ `base_dir` ใหม่เมื่อ SHA-256 ตรงกัน, แคชปฏิทิน `DirListingCache` + TTL 5s + auto-invalidate, `key_rotated` fail-fast ตอนเปิดแอป, และตรวจ layout ใน `import_legacy_sidecars`
- **Issue Report Module Split (`src-tauri/src/issue_report/{mod,incidents,watchdog,redact,report,submit}.rs` — `S95`, `T17`, `T35`, `T36`, `T38`, `T49`):** แยกโมดูลจาก `issue_report.rs` เดิม, เพิ่ม pattern redaction สำหรับออเดอร์ที่ยังไม่เข้า DB/`activeOrder`/`queuedOrder`/query credentials (`?pwd=`), `SharedReportPayload`, `pause_watchdog_for_shutdown`, และ `build_prefill_issue_url` ตัด title boundary ภาษาไทย
- **Docs, Notices, Hygiene & TODO (`T29`, `T44`, `T45`, `S44b`, `S61`, `S64`, `S68`, `S93`, `S94`):** อัปเดต `.gitignore` (`.claude/settings.local.json`, `.dev.vars`, `.wrangler/`, `.env.*`), ล้าง allow rule กว้างใน `.claude/settings.local.json`, อัปเดต `THIRD_PARTY_NOTICES.md` (541 `Cargo.lock` crates + 128 `package-lock.json` packages, IJG + FFmpeg LGPL v2.1 written offer) พร้อม `scripts/check-notices.mjs` & `scripts/check-notices.test.mjs`, ปรับ `README.md`, `AGENTS.md`, `RULES.md`, `docs/01`–`05`, `docs/13` (คู่มือ GitHub App/backup key/runbook อัปเกรด `<= v1.0.15`), และ `TODO.md` (`S44b`, `S61`, `S64`, `S68`, `S80`–`S95`)
- **ผลตรวจจริง (verified โดย `@verifier` หลังแก้ไฟล์ทั้งหมด):**
  - `npm test` — 101 passed, 0 failed, 0 skipped (`src/lib/*.test.js` + `scripts/*.test.mjs`)
  - `npm run test:relay` — 28 passed, 0 failed (3 suites)
  - `npm run build` (`vite build`) — passed (68 modules transformed, 0 errors)
  - `node scripts/check-notices.mjs` — OK (541 `Cargo.lock` crates, 128 `package-lock.json` packages)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 163 passed, 0 failed, 0 ignored (lib); 0 passed, 0 failed (`main.rs` + doc-tests)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)
- **งานค้างฝั่งเจ้าของโปรเจกต์:** ตั้งค่า GitHub Admin UI (`S81`: `windows-signing` reviewer + `v*` rule, tag ruleset, `main` branch protection, immutable releases, `REQUIRE_SIGNED_RELEASE=true`, ลบ `TAURI_SIGNING_*`), deploy Relay รุ่นใหม่ + GitHub App บน Cloudflare (`S82`), และทดสอบบนเครื่องสถานี Windows จริง + อัปเกรดเครื่อง `<= v1.0.15` (`S63`, `S74`, `S78`, `S92`, `S94`)

## [2026-12-06] Antigravity | ops(relay,github): deploy hardened Cloudflare Issue Relay และตั้งค่า GitHub Security (`S81`, `S61`, `S82`) — ผ่าน

- **Cloudflare Worker (`packing-cam-issue-relay` — `S82`):**
  - อัปโหลด `relay/cloudflare-worker/src/index.js` รุ่นใหม่ขึ้น Cloudflare account `3121b87b58fcefa84c0f1339d9c00cc3` พร้อม bindings: `GITHUB_REPO=Korraphol/Packing-Cam`, `RATE_LIMIT_MAX=5`, `RATE_LIMIT_WINDOW_SEC=600`, `RATE_LIMITER_WINDOW_SEC=60`, `DAILY_REPORT_LIMIT=100` และ `keep_bindings: ["secret_text"]` (ตรวจจาก `settings` API แล้วว่า `GITHUB_TOKEN` ยังอยู่ครบและไม่มี KV binding)
  - ตรวจยิงจริง: `GET https://packing-cam-issue-relay.packing-cam-relay.workers.dev/health` → `HTTP/2 200` (`{"ok":true,"service":"packing-cam-issue-relay"}`); `POST /v1/report` (`{"schemaVersion":99}`) → `HTTP/2 400` (`{"error":"Unsupported schemaVersion (expected 1)","code":"invalid_payload"}`)
- **GitHub Admin Security (`Korraphol/Packing-Cam` — `S81`, `S61`):**
  - Environment `windows-signing`: ตั้ง `required_reviewers` (`Korraphol`) + `deployment_branch_policy` เฉพาะ tag `v*` (คง secret `PACKING_CAM_UPDATE_SIGNING_KEY` ไว้ครบ)
  - Repository Rulesets: สร้าง `Protect release tags v*` (`refs/tags/v*` ห้าม deletion/update/non_fast_forward) และ `Protect main branch` (`refs/heads/main` ห้าม deletion/non_fast_forward)
  - เปิด `immutable-releases` (`enabled: true`), ตั้ง Repository Variable `REQUIRE_SIGNED_RELEASE=true`, และลบ legacy secrets `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` เรียบร้อยแล้ว
- **เอกสาร/ติดตามงาน:** อัปเดต [`TODO.md`](TODO.md) (`S61`, `S81`, `S82`) และ [`docs/05-self-signed-code-signing.md`](docs/05-self-signed-code-signing.md)
- **งานค้างกลุ่มแรกฝั่งเครื่องสถานี:** ทดสอบจริงบนเครื่อง Windows 10/11 (`S63`, `S78` — กล้อง USB `T4`, footer DPI สูง `S77`, สแกนต่อเนื่อง `T9`–`T11`)


## [2026-12-06] Antigravity | release v1.0.21 — Third-Party Notices ในหน้า License (`S64`), ล้าง dead code (`T48`), ignore `.claude/` และอัปเวอร์ชัน `1.0.21` — ผ่าน

- **LicenseModal Third-Party Notices (`src/components/LicenseModal.jsx`, `src/styles.css` — `S64`):**
  - เพิ่ม `../../THIRD_PARTY_NOTICES.md?raw` คู่กับ `../../LICENSE?raw` พร้อมแถบสลับ 2 แท็บ (`ลิขสิทธิ์ (MIT)` / `Third-Party Notices`) ที่รองรับ keyboard accessibility (`role="tablist"`, `role="tab"`, `aria-selected`, `aria-controls`, `role="tabpanel"`, `ArrowLeft`/`ArrowRight`/`Home`/`End`, รีเซ็ต scroll และกลับแท็บ MIT เมื่อเปิดใหม่) และสไตล์ Fluent `.license-tabs`/`.license-tab` (คง `StatusBar.jsx` และ `.status-*` footer styles ของ `S77` ไว้ครบ)
- **Dead-code audit (`src/lib/workUrl.js`, `src/lib/workUrl.test.js` — `T48`):**
  - ตรวจไฟล์และ export ภายใต้ `src/` ทั้งหมด, ลบ `isEflowUrl` ที่ไม่ได้ใช้งานใน `src/lib/workUrl.js`, และอัปเดต `src/lib/workUrl.test.js` ให้ทดสอบ `isAllowedWorkHost` พร้อมตรวจยืนยันว่าไม่มี `saveWorkUrl` และ `isEflowUrl`
- **Hygiene, Version Bump & Tracking (`v1.0.21`):**
  - อัปเดต `.gitignore` ให้ ignore โฟลเดอร์ `.claude/` ทั้งหมด (แทน `.claude/settings.local.json`)
  - ปรับเวอร์ชัน `1.0.20` → `1.0.21` ใน `package.json`, `package-lock.json` (root และ `packages[""]`), `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` (เฉพาะ package `packing-cam`), `src-tauri/tauri.conf.json`, และ `README.md`
  - อัปเดต `TODO.md` (`S64`) ให้ระบุว่า bundle และแสดง `THIRD_PARTY_NOTICES.md` ใน `LicenseModal.jsx` แล้ว (เหลือเพียงวางซอร์ส FFmpeg ใน release mirror)
- **ผลตรวจจริง (verified โดย `@verifier` หลังแก้ไฟล์ทั้งหมด):**
  - `npm test` — 101 passed, 0 failed, 0 skipped (`src/lib/*.test.js` + `scripts/*.test.mjs`)
  - `npm run test:relay` — 28 passed, 0 failed (3 suites)
  - `npm run build` (`vite build`) — passed (69 modules transformed, `dist/index.html` 0.40 kB, `dist/assets/index-BSk-eRxd.css` 37.90 kB, `dist/assets/index-CwNaGxEv.js` 450.45 kB, 0 errors)
  - `node scripts/check-notices.mjs` — OK (541 `Cargo.lock` crates, 128 `package-lock.json` packages)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 163 passed, 0 failed, 0 ignored (lib); 0 passed, 0 failed (`main.rs` + doc-tests)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)

## [2026-12-06] Claude Code | เคลียไฟล์ temp/ไฟล์ขยะของโปรเจกต์ — ลบเสร็จ, ไม่แตะซอร์สโค้ด

- ลบ: โฟลเดอร์ temp ว่างจาก `cargo test` (`$TMPDIR/pcam-issue-watchdog-*` 2 โฟลเดอร์), `/tmp/pcam-shots` (ว่าง), `.git/.DS_Store`, scratchpad ของ Claude Code เซสชันก่อน ๆ ของโปรเจกต์นี้ (27 โฟลเดอร์ ~124 KB รวมสคริปต์ probe ของรีวิวรอบ 9)
- ตรวจแล้วไม่พบ: `dist/`, `src-tauri/target/`, `src-tauri/gen/`, `.wrangler/`, ไฟล์ `*.log`/`*.tmp`/`*.bak`/`*.orig` ใน repo และไม่มีไฟล์ใน `src/` ที่ไม่ถูก import
- คงไว้: `node_modules/` (59 MB, ใช้รัน test/build), `.claude/launch.json` + `settings.local.json`, ประวัติเซสชันใน `~/.claude/projects/` (48 MB), เอกสารรีวิวเก่าใน `docs/`
- ข้อสังเกต: `Recorder::set_completion_callback` (`src-tauri/src/recorder.rs`) ไม่มีผู้เรียกแล้ว — เป็นโค้ดค้าง ไม่ใช่ไฟล์ จึงไม่ได้ลบ

## [2026-12-06] Antigravity | fix(integrity): แก้เทสต์ `t22` บน Windows (unprotect DPAPI key) และออก release `v1.0.22` — ผ่าน

- **สาเหตุ & การแก้ไข (`src-tauri/src/integrity.rs#L1013`):** ในเทสต์ `t22_transient_io_on_keyring_refuses_overwrite_and_preserves_prior_keys` อ่าน `record-key.bin` ตรง ๆ เพื่อแปลงเป็น `[u8; 32]` ซึ่งบน Windows ไฟล์ถูกเข้ารหัสด้วย DPAPI จึง panic; แก้ให้เรียก `unprotect(&fs::read(&key_path).unwrap())` ก่อนแปลง (สอดคล้องกับ production path)
- **เวอร์ชัน:** ปรับเวอร์ชันเป็น `1.0.22` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, และ `README.md` (เพราะ tag ruleset `Protect release tags v*` ห้ามแก้/ลบ `v1.0.21`)
- **ผลตรวจจริง (verified หลังแก้ทั้งหมด):**
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 163 passed, 0 failed, 0 ignored (lib); 0 failed (`main.rs` + doc-tests)
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)
  - `npm test` — 101 passed, 0 failed, 0 skipped · `npm run test:relay` — 28 passed, 0 failed

## [2026-12-06] Antigravity | fix(ci): ใช้ `/S /UPDATE` พร้อม timeout ใน NSIS smoke test และออก release `v1.0.23` — ผ่าน

- **สาเหตุ (`v1.0.22` `smoke-test-windows`):** `SHA256SUMS.txt` และลายเซ็น Ed25519 รวมถึงการติดตั้งใหม่และตรวจ startup log ผ่านแล้ว แต่ขั้นตอนอัปเกรดใช้ `/P /UPDATE /R` บน Windows CI แบบ headless (โหมด passive GUI + `RunAsUser` ไม่มีหน้าจอโต้ตอบ และ `-Wait` ไม่มี timeout) ทำให้ค้างจนครบ timeout 20 นาที
- **การแก้ไข (`.github/workflows/build-windows.yml`):** เพิ่ม `Invoke-NsisWithTimeout` (timeout 180 วินาที) ใช้กับการติดตั้ง (`/S`), อัปเกรดแบบ headless (`/S /UPDATE` แล้วค่อยเปิด `packing-cam.exe` ตรวจ startup log), และถอนการติดตั้ง (`/S`)
- **เวอร์ชัน:** ขยับเวอร์ชันเป็น `1.0.23` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, และ `README.md`


## [2026-12-08] Antigravity | feat(recorder,ui): ปรับแต่งการบีบอัด H.264 VBR (`videoQuality`) และควบคุมโฟกัสกล้อง USB Auto/Manual (`IAMCameraControl`) — ผ่าน

- **Backend (`src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/capabilities/default.json`, `src-tauri/src/{config,recorder,commands,lib}.rs`):**
  - เพิ่ม `videoQuality` (`"compact"` | `"balanced"` | `"high"`, ค่าเริ่มต้น `"balanced"`), `cameraFocusMode` (`"auto"` | `"manual"`, ค่าเริ่มต้น `"auto"`), และ `cameraFocusValue` (`Option<i32>`) ใน `AppConfig` และ `RuntimeInfo` พร้อม normalization/validation และบันทึกแบบ transaction
  - เพิ่ม `EncodingProfile` และ `compute_encoding_profile(width, height, fps, quality)` ใน `recorder.rs` พร้อมปรับจูน `IMFSinkWriter` ใช้ `MF_MT_AVG_BITRATE`, `MF_MT_MPEG2_PROFILE = eAVEncH264VProfile_High` (มี fallback ลบ attribute เมื่อไม่รองรับ) และ `SetInputMediaType` encoder attributes (`PeakConstrainedVBR`, `CODECAPI_AVEncCommonMaxBitRate`, `CODECAPI_AVEncMPVGOPSize` 2 วินาที พร้อม fallback `None`)
  - เพิ่ม feature `Win32_Media_DirectShow` ใน `Cargo.toml`, `CameraFocusState`, `clamp_focus_value`, คง `IMFMediaSource` ใน `ActiveSource::Usb`, และรองรับ `IAMCameraControl` query/set โฟกัสบน Windows (พร้อม non-Windows stubs) รวมถึงคืนค่าโฟกัสที่บันทึกไว้แบบ best-effort เมื่อเปิดกล้อง USB
  - เพิ่มและลงทะเบียน Tauri commands `set_video_quality`, `get_camera_focus`, `set_camera_focus` (ปฏิเสธการแก้ไขขณะ shutdown หรือกำลังอัด/finalize) และแนบ `focus: CameraFocusState` ใน `ActualCameraFormat` จาก `start_camera`
- **Frontend (`src/lib/{api,recordingStatus,recordingStatus.test}.js`, `src/dev/tauriMock.js`, `src/App.jsx`, `src/components/{SettingsView,StatusBar}.jsx`, `src/styles.css`):**
  - เพิ่ม `setVideoQuality`, `getCameraFocus`, `setCameraFocus` ใน `api.js` และรองรับใน `tauriMock.js`
  - เพิ่ม `VIDEO_QUALITY_OPTIONS`, `computeTargetBitrateBps` (สูตรเดียวกับ Rust), `formatEstimatedBitrate`, และอัปเดต `estimateRemainingRecordingHours` / `formatRemainingHours` ให้รองรับ `fps` และ `videoQuality` พร้อม unit tests
  - เพิ่มตัวเลือก `20` FPS, เมนูเลือก **คุณภาพและขนาดวิดีโอ** พร้อมประมาณการขนาดไฟล์/คำแนะนำ 1080p @ 15–20 fps, และส่วน **โหมดโฟกัสกล้อง** (สลับ Auto/Manual, slider ปรับค่าแบบ throttle, ปุ่มค่าเริ่มต้น, กรอบ preview ขนาดเล็กเมื่อมี `previewUrl`, และล็อกการแก้ไขขณะอัดคลิป) โดยใช้ CSS classes ใน `styles.css` ตาม Strict CSP
- **เอกสาร & ติดตามงาน (`docs/03-api.md`, `TODO.md`):**
  - อัปเดต `docs/03-api.md` สำหรับ `set_video_quality`, `get_camera_focus`, `set_camera_focus`, ฟิลด์ใหม่ใน `RuntimeInfo` / `ActualCameraFormat`, โครงสร้าง `CameraFocusState`, และค่าใน `config.json`
  - เพิ่มรายการเสร็จแล้วและรายการรอทดสอบจริงบน Windows 10/11 + ฮาร์ดแวร์จริงใน `TODO.md`
- **ผลตรวจจริง (verified โดย `@verifier` หลังแก้ไฟล์ทั้งหมด):**
  - `npm test` — 104 passed, 0 failed
  - `npm run test:relay` — 28 passed, 0 failed
  - `npm run build` — passed (69 modules transformed, built in 357ms)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 167 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)

## [2026-12-08] Antigravity | release(v1.0.24): ขยับเวอร์ชันเตรียมออกตัวติดตั้งทดสอบ H.264 VBR และ Auto/Manual Focus — ผ่าน

- **เวอร์ชัน:** ขยับเวอร์ชันเป็น `1.0.24` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, และ `README.md`
- **ผลตรวจหลังขยับเวอร์ชัน:**
  - `npm test` — 104 passed, 0 failed
  - `npm run test:relay` — 28 passed, 0 failed
  - `npm run build` — passed (69 modules transformed, built in 366ms)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 167 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)

## [2026-12-08] Antigravity | fix(security): อัปเกรด `serde_json` เป็น `1.0.157` แก้ RustSec advisories และ release `v1.0.25` — ผ่าน

- **การแก้ไข (`src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `THIRD_PARTY_NOTICES.md`):**
  - อัปเกรด `serde_json` จาก `1.0.154` เป็น `1.0.157` เพื่อปิดช่องโหว่ใน `cargo audit` (`RUSTSEC-2026-0649`, `RUSTSEC-2026-0650`, `RUSTSEC-2026-0659`) และอัปเดตเวอร์ชันใน `THIRD_PARTY_NOTICES.md`
  - ขยับเวอร์ชันเป็น `1.0.25` ใน `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, และ `README.md`
- **ผลตรวจจริง:**
  - `npm test` — 104 passed, 0 failed
  - `npm run test:relay` — 28 passed, 0 failed
  - `npm run build` — passed (69 modules transformed, built in 396ms)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 167 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)

## [2026-12-26] Antigravity | feat(work-site): รองรับหลายเว็บงานและเปิดรับทุกเว็บ HTTPS พร้อมโหมดจำกัดโดเมนแบบเลือกเปิดได้ — ผ่าน

- **Backend (`src-tauri/src/{config,commands,lib}.rs`, `src-tauri/build.rs`, `src-tauri/capabilities/default.json`, `docs/03-api.md`):**
  - เพิ่ม `WorkSite` (`id`, `name`, `url`), ค่าคงที่ (`MAX_WORK_SITES = 20`, `MAX_ALLOWED_WORK_HOSTS = 50`, `MAX_WORK_SITE_NAME_CHARS = 48`, `MAX_WORK_URL_CHARS = 2048`), และฟิลด์ `workSites` กับ `restrictWorkHosts` (ค่าเริ่มต้น `false` เพื่อรองรับ `https://` สาธารณะได้ทุกโดเมน) ใน `AppConfig` และ `RuntimeInfo`
  - อัปเดต `validate_work_url(..., restrict_hosts)` ให้บังคับ security invariants เสมอทั้งสองโหมด (`https://` เท่านั้น, ห้าม control chars / userinfo / `localhost` / `.localhost` / `.local` / IPv4-IPv6 / single-label host, TLD สาธารณะ >= 2 ตัวอักษรไม่เป็นตัวเลขล้วน, และจำกัดความยาว `<= 2048` ทั้งก่อนและหลัง percent-encoding), เพิ่ม `parse_allowed_host`, `validate_allowed_hosts_list`, `validate_work_sites`, และย้าย `workUrl` เดิมเป็น `workSites[0]` (`site-1`) อัตโนมัติใน `AppConfig::load()`
  - เพิ่มและลงทะเบียนคำสั่ง `set_work_site_settings` ใน `lib.rs`, `build.rs` (`AppManifest`), และ `capabilities/default.json` (เฉพาะ webview `"main"`, ไม่ให้ IPC capability กับ `"work-site"`) แบบ transactional พร้อมปฏิเสธ allowlist ว่างเมื่อเปิดจำกัดโดเมน และปิด `"work-site"` webview ทันทีหากหน้าปัจจุบันผิดนโยบายที่เปิดใหม่
  - อัปเดต `sync_work_webview` ให้อ่านนโยบายสดจาก `state.config` ใน `.on_navigation` และ `.on_new_window` (ไม่ใช้ snapshot เก่า), ปิด webview เดิมเมื่อ URL ไม่ผ่านการตรวจสอบ, คง `PermissionResponse::Deny` และ `on_download` เป็น `false`, พร้อมอัปเดต `docs/03-api.md`
- **Frontend (`src/lib/{workUrl,workUrl.test,api}.js`, `src/dev/tauriMock.js`, `src/components/{BrowserPanel,WorkSiteSettings,SettingsView,AppMaintenanceSettings}.jsx`, `src/App.jsx`, `src/styles.css`):**
  - อัปเกรด `workUrl.js` ให้สอดคล้องกับ backend (`<= 2048`, TLD สาธารณะ, `restrictHosts`, `normalizeAllowedHost`, `getWorkSiteLabel`, `WORK_SITE_PRESETS`) พร้อม unit tests
  - เพิ่ม `setWorkSiteSettings` ใน `api.js` และรองรับเต็มรูปแบบใน `tauriMock.js`
  - อัปเกรด `BrowserPanel.jsx` ด้วยแถบสลับบุ๊กมาร์กหลายเว็บงาน (`.browser-bookmarks`), ชื่อเว็บปัจจุบัน, สถานะถูกบล็อกพร้อมปุ่มเปิดตั้งค่า, และ re-sync bounds อัตโนมัติ
  - อัปเกรด `WorkSiteSettings.jsx` ให้จัดการบุ๊กมาร์กได้สูงสุด 20 เว็บ (เพิ่ม/แก้ไข/ลบ/presets, `maxLength = 48`), สลับโหมดเปิดทุกเว็บ HTTPS / จำกัดโดเมน (`Segmented`), แก้รายการ `allowedWorkHosts` แบบ chip และนำเข้าโดเมนจากบุ๊กมาร์กที่บันทึกไว้ พร้อมเชื่อมใน `App.jsx`, `SettingsView.jsx`, `AppMaintenanceSettings.jsx`, และธีมสว่าง/มืดใน `styles.css`
- **ผลตรวจจริง (verified โดย `@verifier` หลังแก้ไฟล์ทั้งหมด):**
  - `npm test` — 108 passed, 0 failed (รวม `scripts/check-notices.test.mjs`)
  - `npm run test:relay` — 28 passed, 0 failed
  - `npm run build` — passed (`vite build`, 369ms)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 171 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)


## [2026-12-26] Antigravity | fix(deps): อัปเดต serde/serde_core/serde_derive จาก 1.0.229 (yanked) เพื่อผ่าน cargo audit — ผ่าน

- **สาเหตุ:** `verify-windows` CI บน PR #3 ตกที่ขั้น `cargo audit -f src-tauri/Cargo.lock --deny unsound --deny yanked` เนื่องจาก `serde`, `serde_core`, และ `serde_derive` `1.0.229` ถูก yank บน crates.io
- **การแก้ไข (`src-tauri/Cargo.lock`, `THIRD_PARTY_NOTICES.md`):**
  - อัปเดต `serde`, `serde_core`, และ `serde_derive` จาก `1.0.229` → `1.0.230` (รวมการ re-resolve dependency `cssparser-macros` ไป `syn 2.0.119`)
  - อัปเดตเวอร์ชันใน `THIRD_PARTY_NOTICES.md` ให้ตรงกับ `Cargo.lock`
- **ผลตรวจจริง:**
  - `npm test` — 108 passed, 0 failed (รวม `scripts/check-notices.test.mjs`)
  - `npm run test:relay` — 28 passed, 0 failed
  - `npm run build` — passed (`vite build`, 373ms)
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked` — 171 passed, 0 failed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` — passed (0 warnings)
  - `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` — passed (0 warnings)
  - หมายเหตุ: เครื่องนี้ไม่ได้ติดตั้ง `cargo-audit` — ให้ CI บน PR #3 ตรวจยืนยัน `cargo audit --deny unsound --deny yanked` ต่อหลัง push

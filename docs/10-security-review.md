# 10 — Security & Code Review Round 5 (v1.0.10)

> วันที่รีวิว: 2026-11-30 · ขอบเขต: repo `Packing-Cam` ที่ commit `3a0a36f` (v1.0.10 — หลังแก้รอบ 4 `S17–S24`, ฝังเว็บงานในหน้าต่างหลัก `525eb65`, และแก้ Uninstaller `6439d93`)
> วิธี: ตรวจยืนยันการแก้ไขรอบ 4 ([`docs/09-security-review.md`](09-security-review.md)), อ่านโค้ดทุกไฟล์ใน `src-tauri/src/`, `src/`, CI, NSIS hooks และสคริปต์เซ็นโค้ด, รัน `npm test` / `npm audit` / `npm run build`, และทดสอบสมมติฐานสำคัญด้วยการรันจริง (FFmpeg CLI, การตรวจ URL กล้อง CCTV)
> สถานะ: รายงานรีวิวเดิมไม่ได้แก้โค้ด — การแก้ไขที่ตามมาในวันเดียวกันสรุปไว้ใน [§7 สถานะการแก้ไข](#7-สถานะการแก้ไข-2026-11-30)

---

## 1. สรุปผู้บริหาร

- **การแก้ไขรอบ 4 ส่วนใหญ่ยังอยู่ครบ** (`S18`, `S20–S24`) แต่ commit `525eb65` (ฝังเว็บงาน + ยุบช่อง CCTV เป็น URL ช่องเดียว) **ย้อนการแก้ `S17` (F1)** — รหัสผ่านกล้อง CCTV กลับไปอยู่ใน `config.json` แบบ plaintext, ถูกส่งกลับให้ WebView, แสดงในช่องกรอกแบบเปิดเผย และอยู่บน command line ของ `ffmpeg.exe` ขณะที่ `TODO.md` ยังทำเครื่องหมายว่าแก้แล้ว
- **พบบั๊กที่ทำให้ฟีเจอร์ใช้งานไม่ได้:** option `-follow_redirects 0` ที่เพิ่มใน `S19` **ไม่มีอยู่จริงใน FFmpeg** → ทดสอบแล้ว FFmpeg ปฏิเสธทันที (`Unrecognized option 'follow_redirects'`) ทำให้ **กล้อง CCTV แบบ `http://` / `https://` เชื่อมต่อไม่ได้ทุกกรณี**
- **ความเสี่ยงหลักที่เหลือเป็นเรื่องความครบถ้วนของคลิปหลักฐาน:** มีหลายเส้นทางที่ไฟล์คลิปถูกลบหรือหายจาก UI (rename ล้มเหลวชั่วคราวแล้วลบไฟล์ทิ้ง, ปิดเครื่องระหว่างอัด, USB หลุดโดยไม่แจ้ง, ไม่มีเพดานความยาวคลิป) และคำสั่งหนัก ๆ รันบน UI thread ทำให้หน้าต่างค้างทุกครั้งที่จบคลิป

| ระดับ | จำนวน | เรื่องหลักที่พบในรอบ 5 |
|---|---:|---|
| 🔴 Critical | 0 | — |
| 🔴 High | 2 (`G1`, `G2`) | รหัสผ่าน CCTV กลับมาเป็น plaintext (regression ของ F1/S17); `-follow_redirects` ทำให้โหมด CCTV HTTP/HTTPS พังทั้งหมด |
| 🟠 Medium | 5 (`G3–G7`) | คลิปหลักฐานถูกลบ/หายเมื่อ rename/Finalize/ปิดเครื่องผิดพลาด; คำสั่ง sync รันบน main thread (UI ค้าง); USB หลุดไม่ถูกตรวจจับ + fallback กล้องผิดตัวเงียบ ๆ; ไม่มีเพดานเวลาอัด + สแกนเนอร์หลุดโฟกัสไปเว็บงาน; SHA-256 ตรวจได้แค่ไฟล์เสีย ไม่กันการแก้ไขโดยเจตนา |
| 🟡 Low | 9 (`G8–G16`) | โมเดล code signing; bypass บล็อก loopback ของ CCTV URL; work-site ไม่คุม download; ลำดับลบใน retention; startup ช้า + crash เงียบ; ไม่มี log file; preview กิน CPU ที่ 4K; โมเดลเวลาใน DB; เอกสาร/License/`.gitignore` ไม่ตรงกับของจริง |

### Top 5 ที่ควรแก้ก่อนออกเวอร์ชันถัดไป

1. **G2** — เปลี่ยน `-follow_redirects 0` เป็น `-max_redirects 0` และเพิ่ม smoke test ใน CI ที่รัน `ffmpeg.exe` ตัวที่ bundle ด้วยชุด argument เดียวกับโค้ดจริง
2. **G1** — คืนช่องรหัสผ่านแยก (`type="password"`) + เก็บใน Windows Credential Manager / DPAPI + ไม่ส่งรหัสผ่านกลับ Frontend และแก้สถานะ `S17` ใน `TODO.md`
3. **G3** — ห้ามลบไฟล์คลิปที่ Finalize แล้ว: ใช้ `rename_with_retry`, Finalize คลิปตอน Shutdown, และกระทบยอดไฟล์ที่ไม่อยู่ใน DB ตอนเปิดแอป
4. **G4** — ย้าย `stop_recording`, `start_camera`, `list_cameras`, `set_video_dir`, `get_runtime_info` ไปเป็น async + `spawn_blocking`
5. **G5 / G6** — ตรวจจับ USB หลุดจาก `ReadSample` flags, ไม่ fallback กล้องตัวอื่นเงียบ ๆ, เพดานเวลาอัด + เช็กดิสก์ระหว่างอัด, และแสดงสถานะเมื่อช่องสแกนเสียโฟกัส

---

## 2. ขอบเขตและหลักฐานการตรวจสอบ

| การตรวจสอบ | ผลลัพธ์จริงที่รันในรอบนี้ |
|---|---|
| `npm ci --ignore-scripts` | ✅ ติดตั้ง 68 packages, **0 vulnerabilities** |
| `npm test` | ✅ **7 passed, 0 failed** (`cctvUrl`, `maintenance`, `tauri`, `workUrl`) |
| `npm audit --audit-level=high` | ✅ **0 vulnerabilities** |
| `npm run build` | ✅ ผ่าน (`dist/assets/index-*.js` 256.51 kB) |
| ทดสอบ FFmpeg CLI ด้วยชุด argument จาก `recorder.rs` (FFmpeg 9.0.1 ในเครื่อง, input เป็นไฟล์ที่ไม่มีอยู่ ไม่ออกเครือข่าย) | ❌ ชุด HTTP: `Unrecognized option 'follow_redirects'. Error splitting the argument list: Option not found` (exit 8) · ✅ ชุด RTSP (`-rtsp_transport tcp -timeout 8000000`) parse ผ่าน · ✅ `-max_redirects 0` parse ผ่าน (`ffmpeg -h protocol=http` แสดง `-max_redirects`) |
| ทดสอบ `validateCctvUrl()` (`src/lib/cctvUrl.js`) ด้วย Node 26 | ⚠️ `rtsp://127.1/`, `rtsp://2130706433/`, `rtsp://0x7f000001/`, `rtsp://0177.0.0.1/`, `rtsp://127.0.0.1.nip.io/` **ผ่านการตรวจ**; ขณะที่ `getaddrinfo("127.1")` และ `getaddrinfo("2130706433")` ได้ `127.0.0.1` |
| Secret scan (`git grep` หา private key / token / password literal) | ✅ ไม่พบ secret ใน repo; ไม่มีไฟล์ `.pfx/.cer/.b64` ถูก track |
| `cargo test` / `cargo clippy` | ℹ️ **ไม่ได้รัน** — เครื่องนี้ไม่มี Rust toolchain (`cargo`/`rustc` ไม่อยู่ใน PATH และ `~/.cargo/registry` ถูกล้างไว้ตาม `WORKLOG.md`) ผลล่าสุดตาม `WORKLOG.md`: `cargo test --locked` 23/23, `clippy` 0 warnings |

**สิ่งที่ยังต้องทดสอบบน Windows 10/11 จริง:** การดึงสาย USB ระหว่างอัด, การ rename ตอนมี AV/Windows Search จับไฟล์, ปิดเครื่อง/Sign out ระหว่างอัด, CCTV แบบ HTTP หลังแก้ G2, ระยะเวลาหน้าต่างค้างตอนจบคลิปยาว 1080p/4K, และพฤติกรรมเครื่องสแกนเมื่อโฟกัสอยู่ในเว็บงาน

---

## 3. ผลตรวจสอบยืนยันการแก้ไขรอบ 4 (`S17–S24`)

| รายการ | สถานะ | หมายเหตุหลังตรวจโค้ดจริง |
|---|---|---|
| `S17` Redact stderr + เก็บรหัส CCTV ใน Credential Manager | ❌ **ถูกย้อนกลับบางส่วน** | `redact_url_credentials` สแกนทุก URL ในข้อความได้จริงและมี unit test ✅ แต่ `525eb65` ลบ `credentials.rs`, ช่อง Username/Password แยก และกลับไปเก็บ `cctvUrl` เต็มใน `config.json` (ดู **G1**) |
| `S18` ล็อก `find_ffmpeg_binary` + เซ็น FFmpeg | ✅ แก้แล้ว | release ใช้เฉพาะ `<exe_dir>\ffmpeg\ffmpeg.exe` ผ่าน `safe_exe_in_dir`; CI เซ็น `ffmpeg.exe` + `*.dll` |
| `S19` Harden CCTV/FFmpeg | ⚠️ **แก้แล้วบางส่วน + มีบั๊ก** | IPv4-mapped IPv6 ✅, แยก `protocol_whitelist` ✅, `-timeout` RTSP ✅, Job Object ✅, `RunEvent::Exit` ✅, `camera-disconnected` (เฉพาะ CCTV) ✅, monotonic ts ✅ แต่ `-follow_redirects` ไม่มีจริง → HTTP/HTTPS ใช้ไม่ได้ (ดู **G2**) และ Shutdown ไม่ Finalize คลิป (ดู **G3**) |
| `S20` `export_video_as` กันทับต้นฉบับ/symlink | ✅ แก้แล้ว | `validate_export_destination` + tmp + `rename_with_retry` + unit test |
| `S21` CI: ย้ายโหลด FFmpeg + Environment | ✅ แก้แล้ว | โหลด FFmpeg ใน `build-windows`, `sign-and-bundle` ผูก `environment: windows-signing` (กฎ protection ของ Environment ตรวจจาก repo ไม่ได้ ต้องยืนยันใน GitHub Settings) |
| `S22` Uninstaller & NSIS | ✅ แก้แล้ว | `ShellExecuteExW` + `runas` fallback, บังคับ `Publisher`, NSIS ไม่เขียน `video-dir.txt` เมื่อกด No (ข้อความในกล่องยังไม่ตรง path จริง — ดู **G16**) |
| `S23` Allowed hosts / config size / popup | ✅ แก้แล้ว | `is_valid_allowed_host`, `MAX_CONFIG_BYTES`, popup ของ `work-site` ถูก navigate ในตัวเองแล้ว `Deny` |
| `S24` localStorage / `ShellExecuteW` / TOCTOU / version | ✅ แก้แล้ว | `clearWorkUrl()` หลัง migrate, `win_open_dir_in_shell`, `media_server` เปิดไฟล์ใน `spawn_blocking`, ใช้ `runtimeInfo.appVersion` |

---

## 4. ผลการตรวจพบใหม่ (Round 5 — G1 ถึง G16)

### 🔴 G1 (High — Regression ของ F1/S17) — รหัสผ่านกล้อง CCTV กลับมาเก็บ/แสดง/ส่งต่อแบบ plaintext

**ไฟล์:** [`src-tauri/src/config.rs`](../src-tauri/src/config.rs#L33-L34) · [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs#L132-L153) · [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L625-L640) · [`src/App.jsx`](../src/App.jsx#L586-L597) · [`src/App.jsx`](../src/App.jsx#L158-L159)

หลัง commit `525eb65` URL กล้องเก็บ `user:password` รวมอยู่ในช่องเดียว ทำให้ข้อมูลรับรองรั่ว 4 ทางเหมือนก่อนแก้ F1:

1. **`config.json` plaintext** — `AppConfig.cctv_url` ถูก serialize ลง `%APPDATA%\PackingCam\PackingCam\config\config.json` (โฟลเดอร์ **Roaming** — ในโดเมนที่เปิด roaming profile ไฟล์นี้จะถูกซิงก์ไปเซิร์ฟเวอร์โปรไฟล์ด้วย)
2. **ส่งกลับเข้า WebView** — `get_runtime_info` คืน `cctv_url` เต็ม (`commands.rs:151`) และ `App.jsx` เก็บไว้ใน state ทั้ง `cctvUrl` และ `cctvUrlInput`
3. **ช่องกรอกเปิดเผย** — `<input value={cctvUrlInput}>` ไม่ใช่ `type="password"` บนสถานีที่ใช้ร่วมกัน 10–15 คน
4. **Command line ของ `ffmpeg.exe`** — `-i rtsp://user:pass@host/...` (`recorder.rs:630–631`) อ่านได้จาก Task Manager (คอลัมน์ Command line), โปรเซสอื่นของผู้ใช้เดียวกัน, EDR และ Event 4688

นอกจากนี้ `TODO.md` ยังทำเครื่องหมาย `S17` ว่าเสร็จ และ `docs/03-api.md` ไม่ได้ระบุความเสี่ยงนี้ ทำให้ผู้อ่านเข้าใจผิดว่าปิดช่องโหว่แล้ว

**ผลกระทบ:** บัญชีกล้อง/NVR มักใช้ร่วมกันทั้งระบบ — หลุดหนึ่งครั้งเท่ากับเข้าถึงภาพ CCTV ทั้งคลังสินค้าได้

**ข้อเสนอแนะ:**
- คืน UI แบบ 3 ช่อง (URL ไม่มีรหัส / Username / Password `type="password"`) และเก็บรหัสผ่านใน Windows Credential Manager (`CredWriteW`, target เช่น `PackingCam/cctv`) หรือ DPAPI (`CryptProtectData`) — `config.json` เก็บเฉพาะ URL ที่ไม่มี userinfo
- `RuntimeInfo` คืนเฉพาะ URL ที่ redact แล้ว + `hasCctvPassword: bool` ห้ามคืนรหัสผ่าน
- ถ้าต้องการช่องเดียวตาม UX เดิม: รับ URL ช่องเดียวได้ แต่ฝั่ง Rust ต้องแยก userinfo ออกไปเก็บใน Credential Manager ทันทีก่อนบันทึก config
- เชิงปฏิบัติการ: ให้ใช้บัญชีกล้องแบบ **view-only** เฉพาะสถานีแพ็ก
- ระยะกลาง: รับ RTSP ในโปรเซสเดียวกัน (เช่น crate `retina` หรือ FFmpeg libraries) เพื่อไม่ให้รหัสผ่านอยู่บน command line ของโปรเซสภายนอก
- แก้สถานะ `S17` ใน `TODO.md` ให้ตรงกับโค้ดจริง

---

### 🔴 G2 (High — Functional regression) — `-follow_redirects 0` ไม่มีใน FFmpeg ทำให้กล้อง CCTV แบบ HTTP/HTTPS เชื่อมต่อไม่ได้เลย

**ไฟล์:** [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L611-L620)

```rust
cmd.args(["-protocol_whitelist", "tcp,http,https,tls,pipe",
          "-follow_redirects", "0", "-rw_timeout", "8000000"]);
```

ทดสอบจริงด้วย FFmpeg 9.0.1: FFmpeg หยุดตั้งแต่ขั้น parse argument (`Unrecognized option 'follow_redirects'`, exit 8) ก่อนจะเปิด input ใด ๆ ผู้ใช้จะเห็นข้อความ `เชื่อมต่อกล้อง CCTV (...) ไม่สำเร็จ: Unrecognized option ...` ทุกครั้งที่ใช้ `http://`/`https://` (เช่น กล้อง MJPEG) ส่วน `rtsp://`/`rtsps://` ไม่ได้รับผลกระทบ เป้าหมายด้านความปลอดภัยของ F3 (กัน 302 redirect ไป loopback/metadata IP) จึงยังไม่ได้ผลเช่นกัน

**ข้อเสนอแนะ:**
- เปลี่ยนเป็น `-max_redirects 0` (มีใน FFmpeg 9.0.1 — ต้องยืนยันกับ build `n8.1.3` ที่ pin ใน CI อีกครั้ง)
- แยกการสร้าง argument vector เป็นฟังก์ชันบริสุทธิ์ที่มี unit test และเพิ่ม step ใน CI (job `build-windows` ซึ่งมี `ffmpeg.exe` อยู่แล้ว) ให้รัน FFmpeg ด้วย argument ชุดเดียวกันกับ input ปลอมเพื่อจับ option ที่ไม่มีจริงก่อนออก release

---

### 🟠 G3 (Medium — Evidence loss) — คลิปหลักฐานถูกลบหรือหายจาก UI ในหลายเส้นทางความผิดพลาด

**ไฟล์:** [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L970-L1003) · [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L1186-L1194) · [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L1239-L1246) · [`src-tauri/src/retention.rs`](../src-tauri/src/retention.rs#L99-L108) · [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs#L269-L287) · [`src-tauri/src/lib.rs`](../src-tauri/src/lib.rs#L44)

1. **rename ล้มเหลวชั่วคราว = ลบคลิปทั้งไฟล์** — `finish_sink_writer` เรียก `fs::rename` ครั้งเดียว (L979) ถ้าล้มเหลวจะ `remove_file(tmp_path)` ทันที (L980) ทั้งที่ไฟล์ Finalize สมบูรณ์แล้ว บน Windows การที่ Defender/Windows Search/โปรแกรม backup เปิด handle ไฟล์ MP4 ใหม่ชั่วครู่ (`ERROR_SHARING_VIOLATION`) เป็นเรื่องปกติ โปรเจกต์มี `rename_with_retry` อยู่แล้วแต่ไม่ได้ใช้ตรงนี้
2. **Finalize ล้มเหลว = ลบไฟล์** (L974–977) เช่น ดิสก์เต็มกลางคลิป → ไม่เหลือแม้ไฟล์บางส่วนให้กู้
3. **Shutdown ระหว่างอัดไม่ Finalize** — `EngineCommand::Shutdown` แค่ `drop(recording)` (L1188, L1342) เมื่อ Windows ปิดเครื่อง/Sign out หรือ `app.exit()` ระหว่างอัด (Close guard ครอบคลุมแค่การกดปิดหน้าต่าง) จะเหลือ `.pcam-*.tmp.mp4` ที่ไม่มี `moov` (เล่นไม่ได้) และ `cleanup_orphan_temps` จะลบทิ้งหลัง 1 ชั่วโมง
4. **ไฟล์ไม่อยู่ใน DB** — หลัง rename สำเร็จ ถ้า `compute_file_sha256` (L987) หรือ `db.insert_video` (`commands.rs:272`) ล้มเหลว ไฟล์จะอยู่บนดิสก์แต่ไม่โผล่ใน UI, ตรวจ/ส่งออกไม่ได้ และ retention ไม่ลบให้
5. **`WriteSample` ล้มเหลวแบบเงียบ** — log ด้วย `tracing::warn!` เท่านั้น (L1244, L1280) แต่ release build เป็น `windows_subsystem = "windows"` และ `tracing_subscriber::fmt` เขียนลง stdout ที่ไม่มีอยู่ → ไม่มีใครเห็น คลิปอาจขาดเฟรมโดยระบบรายงานว่าสำเร็จ

**ข้อเสนอแนะ:**
- ใช้ `rename_with_retry` ใน `finish_sink_writer` และ **ห้ามลบไฟล์ที่ Finalize แล้ว** — ถ้า rename ไม่สำเร็จให้คงไฟล์ tmp ไว้ แจ้ง path ให้ผู้ใช้ และบันทึกใน DB ด้วยสถานะ `pending`
- ตอน `Shutdown` ให้เรียก `finish_sink_writer` แล้วบันทึก DB ก่อนออก (หรืออย่างน้อย Finalize ไฟล์) และจัดการ `WM_QUERYENDSESSION`/`WM_ENDSESSION`
- พิจารณาใช้ **fragmented MP4** แทน `MF_MPEG4SINK_MOOV_BEFORE_MDAT` เพื่อให้ไฟล์ที่ค้างจากไฟดับ/แครชยังเล่นได้; เปลี่ยน `cleanup_orphan_temps` จาก "ลบ" เป็น "ย้ายไป `recovered/`" แล้วแจ้งใน UI
- ตอนเปิดแอปให้สแกนหา `.mp4` ที่ไม่มีใน DB (reconcile) แล้วนำเข้าพร้อมคำนวณ SHA-256
- นับจำนวน `WriteSample` ที่ล้มเหลวใน `ActiveRecording` และส่ง event ไป UI เมื่อเกิน threshold

---

### 🟠 G4 (Medium — Availability/UX) — คำสั่ง Tauri แบบ sync ที่งานหนักรันบน main (UI) thread

**ไฟล์:** [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs#L132-L287) · [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs#L614-L635) · [`src-tauri/src/uninstall.rs`](../src-tauri/src/uninstall.rs#L263-L270)

ใน Tauri v2 command ที่ไม่ได้ประกาศ `async` จะรันบน main thread คำสั่งต่อไปนี้เป็น sync แต่รอ I/O นาน:

| Command | งานที่บล็อก |
|---|---|
| `stop_recording` | รอ capture thread ทำ `Finalize` (MOOV_BEFORE_MDAT เขียนไฟล์ใหม่ทั้งไฟล์) + SHA-256 ทั้งไฟล์ |
| `start_camera` | โหมด CCTV รอเฟรมแรกได้ถึง 10 วินาที |
| `list_cameras` | `MFEnumDeviceSources` ผ่าน capture thread |
| `set_video_dir` | `ensure_dir_writable` + `import_legacy_sidecars` (คำนวณ SHA-256 ของทุกคลิป legacy ขณะถือ DB mutex) |
| `get_runtime_info` | `uninstall_method_name()` สแกน Registry `Uninstall` ทั้ง HKLM/HKCU × 64/32-bit ทุกครั้ง + `GetDiskFreeSpaceExW` (ถูกเรียกซ้ำหลังทุกคำสั่งตั้งค่าและหลังจบคลิป) |

ผลคือหน้าต่างค้าง ("Not Responding") ทุกครั้งที่จบคลิป โดยเฉพาะคลิปยาว 1440p/4K — ถ้าผู้ใช้กด "Close the program" ตอนนั้นจะเข้าเส้นทาง G3 ข้อ 3

**ข้อเสนอแนะ:** เปลี่ยนเป็น `async fn` + `tokio::task::spawn_blocking` (หรือ `#[tauri::command(async)]`), cache ผล `uninstall_method_name()` ตอนเริ่มแอป, และแสดงสถานะ "กำลังบันทึกไฟล์..." ระหว่างรอ

---

### 🟠 G5 (Medium — Reliability) — USB กล้องหลุด/เปลี่ยน format ไม่ถูกตรวจจับ และ fallback ไปกล้องอื่นแบบเงียบ

**ไฟล์:** [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L1202-L1252) · [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L737-L756)

1. `ReadSample` ล้มเหลว → `sleep(10ms)` แล้ววนต่อไปเรื่อย ๆ (L1249–1251) และไม่ได้ตรวจ `flags` (`MF_SOURCE_READERF_ERROR`, `MF_SOURCE_READERF_ENDOFSTREAM`, `MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED`, `MF_SOURCE_READERF_STREAMTICK`) — ถ้าดึงสาย USB ระหว่างอัด UI ยังแสดง "กำลังบันทึก" แต่คลิปไม่มีเฟรมใหม่ (F3 แก้เฉพาะ CCTV)
2. ถ้า `deviceId` ที่บันทึกไว้หาไม่เจอ (เปลี่ยนพอร์ต USB/ถอดกล้อง) โค้ดเลือกกล้องตัวแรกแทนโดยไม่แจ้ง (L754–756) → อาจอัดจากกล้องโน้ตบุ๊กหรือกล้องผิดมุมทั้งวัน

**ข้อเสนอแนะ:** ตรวจ `flags` และ HRESULT, เมื่อ error/ENDOFSTREAM ให้ปล่อยกล้องและ emit `camera-disconnected` แบบเดียวกับ CCTV; จัดการ `CURRENTMEDIATYPECHANGED` (อ่าน stride/size ใหม่); คืน `label`/`id` ของกล้องที่เปิดจริงใน `ActualCameraFormat` และแจ้งเตือนเมื่อ fallback

---

### 🟠 G6 (Medium — Operational) — ไม่มีเพดานเวลาอัด และสแกนเนอร์พลาดได้เมื่อโฟกัสอยู่ในเว็บงาน

**ไฟล์:** [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs#L250-L254) · [`src/App.jsx`](../src/App.jsx#L345-L396) · [`src/App.jsx`](../src/App.jsx#L838-L843)

1. **ไม่มี max duration และเช็กดิสก์แค่ตอนเริ่ม (500 MB)** — ถ้าลืมสแกนจบที่ 4K (12 Mbps ≈ 5.4 GB/ชม.) คลิปจะยาวจนดิสก์เต็ม แล้วเข้าเส้นทาง G3 ข้อ 2 (Finalize ล้มเหลว → ไฟล์ถูกลบ)
2. **เครื่องสแกนเป็น keyboard wedge** ที่พิมพ์ลง `<input autoFocus>` ของ UI หลัก แต่เว็บงาน (`work-site`) เป็น WebView2 อีกตัวที่วางทับในหน้าต่างเดียวกัน — เมื่อพนักงานคลิกในเว็บงาน การยิงบาร์โค้ดจะไปเข้าเว็บงานแทน คลิปจึงไม่เริ่ม/ไม่จบโดยไม่มีสัญญาณเตือน
3. การสแกนรหัส **ใดก็ได้** ระหว่างอัดจะจบคลิปและรหัสนั้นถูกใช้ไป (ไม่เริ่มคลิปของออเดอร์ใหม่) และระหว่าง `saving` การสแกนถูกทิ้งเงียบ ๆ (`processingRef`) → ออเดอร์ถัดไปไม่มีวิดีโอ

**ข้อเสนอแนะ:** เพิ่มเพดานเวลาอัด (ตั้งค่าได้ เช่น 20–30 นาที) + ตรวจดิสก์เป็นระยะระหว่างอัด + แจ้งเตือน; แสดงแถบเตือนชัดเจนเมื่อช่องสแกนเสียโฟกัส หรือรับเครื่องสแกนผ่าน Raw Input (`RegisterRawInputDevices`)/Serial ฝั่ง Rust (ต่อยอด `L4` ใน TODO); เมื่อสแกนรหัสต่างจากคลิปปัจจุบันให้ "จบคลิปเดิม + เริ่มคลิปใหม่" (เลือกเปิด/ปิดได้) และแจ้งเตือนเมื่อสแกนถูกทิ้งขณะบันทึกไฟล์

---

### 🟠 G7 (Medium — Integrity by design) — SHA-256 ใน SQLite ตรวจได้แค่ไฟล์เสีย ไม่กันการแก้ไขโดยเจตนา และไม่มี audit trail

**ไฟล์:** [`src-tauri/src/db.rs`](../src-tauri/src/db.rs#L186-L226) · [`src-tauri/src/db.rs`](../src-tauri/src/db.rs#L303-L311) · [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs#L509-L525)

ไฟล์วิดีโอ, ฐานข้อมูล และค่า `sha256` อยู่ในโฟลเดอร์ที่ผู้ใช้ Windows คนเดียวกันเขียนได้ทั้งหมด ใครที่เข้าถึงเครื่องได้สามารถแก้ MP4 แล้วอัปเดตคอลัมน์ `sha256` ให้ตรง, แก้ `created_at` ให้เก่าเพื่อให้ retention ลบ, หรือกด "เลิกปักหมุด" คลิปที่เป็นหลักฐานข้อพิพาทได้โดยไม่มีบันทึก ปุ่ม "ตรวจ SHA-256" จึงยืนยันได้เพียงว่าไฟล์ไม่เสียโดยอุบัติเหตุ

**ข้อเสนอแนะ:** ลงลายมือชื่อ record (`rel_path`, `sha256`, `started_at`, `order`, `operator`, `station`) ด้วย HMAC ที่ key ป้องกันด้วย DPAPI หรือ Ed25519 แล้วตรวจตอน verify/export; เพิ่มตาราง audit log แบบ append-only (hash chain) สำหรับ record/pin/unpin/export/delete; พิจารณาส่ง manifest ของ hash ออกนอกเครื่องเป็นระยะ (เซิร์ฟเวอร์/WORM); ผูกกับงาน `L4` (auth/roles) เพื่อให้รู้ว่าใครเป็นผู้กระทำ

---

### 🟡 Low (G8 – G16)

| รหัส | ประเด็น | ไฟล์ | ข้อเสนอแนะ |
|---|---|---|---|
| **G8** | **โมเดล code signing:** ใบรับรอง self-signed ถูกติดตั้งลง `LocalMachine\Root` + `TrustedPublisher` ทุกเครื่อง และ private key อยู่ใน GitHub Secrets (รหัส PFX ขั้นต่ำ 8 ตัว, `Export-PfxCertificate` ใช้ค่า default) — ใครได้ PFX + รหัสไปจะเซ็นมัลแวร์ให้ทุกสถานีเชื่อถือได้; release notes สอนผู้ใช้กด *More info → Run anyway*; job `sign-and-bundle` เซ็น artifact จาก job build โดยไม่มี provenance; `actions/checkout` ไม่ได้ตั้ง `persist-credentials: false` | `scripts/windows-self-sign.ps1` L29, L49, L82–83 · `.github/workflows/build-windows.yml` L18, L135–199, L263 | ระยะยาวใช้ Azure Trusted Signing หรือใบรับรอง OV/EV ใน HSM (key export ไม่ได้ และได้ SmartScreen reputation); ระยะสั้นบังคับรหัส PFX แบบสุ่ม ≥ 16 ตัว + `-CryptoAlgorithmOption AES256_SHA256`, ตรวจว่าใบรับรองมี EKU เฉพาะ Code Signing และ BasicConstraints ไม่ใช่ CA, เพิ่ม `actions/attest-build-provenance` + SBOM, ตั้ง `persist-credentials: false`, และยืนยันว่า Environment `windows-signing` มี Required reviewers + จำกัดเฉพาะ tag `v*` |
| **G9** | **บล็อก loopback ของ CCTV URL ข้ามได้** ด้วย IPv4 รูปแบบย่อ/ฐาน 10/ฐาน 16/ฐาน 8 ใน scheme ที่ไม่ใช่ special (`rtsp`, `rtsps`) และด้วย DNS เช่น `*.nip.io` — ยืนยันแล้วฝั่ง JS; ฝั่ง Rust `url` crate (WHATWG) ก็ถือ host ของ `rtsp://` เป็น opaque host จึง `parse::<IpAddr>()` ไม่ผ่านเช่นกัน (จากการอ่านโค้ด) ผลกระทบจำกัดเพราะผู้ตั้งค่าคือ operator และ FFmpeg ส่งได้แค่ RTSP request | `config.rs` L276–313 · `src/lib/cctvUrl.js` L16–59 | ปฏิเสธ host ที่ไม่ใช่ DNS label ปกติ (ตัวเลขล้วน, `0x…`, จุดไม่ครบ 4 ส่วน), resolve ด้วย `ToSocketAddrs` แล้วตรวจทุก IP (best-effort), ให้กติกา JS/Rust ตรงกัน (Rust ยังไม่บล็อก `0.0.0.0/8` ทั้งช่วง) และระบุในเอกสารว่าเป็น defense-in-depth |
| **G10** | **`work-site` ไม่มี `on_download` handler** → เว็บที่อยู่ใน allowlist (หรือถูกเจาะ) สั่งดาวน์โหลดไฟล์ลง Downloads ได้ตามค่าเริ่มต้นของ WebView2; CSP หลักยังมี `style-src 'unsafe-inline'` | `commands.rs` L774–785 · `tauri.conf.json` L15 | เพิ่ม `.on_download(...)` ที่ปฏิเสธหรือถามผู้ใช้; ระยะยาวพิจารณาเอา `'unsafe-inline'` ออกจาก `style-src` |
| **G11** | **Retention ลบแถว DB ก่อนลบไฟล์** — ถ้าไฟล์ถูกล็อก (กำลังเล่น/AV) แถวหายแต่ไฟล์ค้างถาวร (ดิสก์รั่ว ไม่มีใน UI); ไม่ใช้ transaction; งาน FS ทำใน tokio task ตรง ๆ (ไม่ใช่ `spawn_blocking`) | `retention.rs` L28–52, L119–135 · `db.rs` L313–341 | ลบไฟล์ก่อนแล้วค่อยลบแถว (หรือ mark `deleted_at` แล้ว retry รอบถัดไป), ใช้ transaction, ย้ายงานไป `spawn_blocking` |
| **G12** | **Startup:** `import_legacy_sidecars` คำนวณ SHA-256 ของทุกคลิป legacy **ทุกครั้งที่เปิดแอป** ก่อน `INSERT OR IGNORE` (ถือ DB mutex และทำก่อนหน้าต่างขึ้น); `Database::open(...).expect()` และ media server `.expect()` ทำให้แอป crash เงียบ ๆ ไม่มีกล่องข้อความใน release | `db.rs` L343–443 (L409) · `lib.rs` L51–61 | เช็ก `SELECT 1 ... WHERE rel_path = ?` ก่อนคำนวณ hash (หรือย้ายไป background); แสดง native error dialog (`rfd::MessageDialog`) + เขียน log ก่อนปิด |
| **G13** | **ไม่มี log ถาวร** — `tracing_subscriber::fmt` เขียน stdout ซึ่งไม่มีใน release (`windows_subsystem = "windows"`) ทำให้วิเคราะห์ปัญหาหน้างาน/เหตุการณ์ด้านความปลอดภัยไม่ได้ | `lib.rs` L44 · `main.rs` L1 | ใช้ `tracing-appender` แบบ rolling file ใน `%LOCALAPPDATA%\PackingCam\logs` (redact URL ด้วย `redact_url_credentials`) และจำกัดอายุไฟล์ |
| **G14** | **Preview กิน CPU ที่ 1440p/4K** — encode JPEG เต็มความละเอียด ~15 fps บน capture thread เดียวกับ `ReadSample` (เสี่ยงเฟรมหลุดในคลิป); โหมด CCTV รับ BGRA เต็มเฟรม (4K ≈ 33 MB/เฟรม) และ `frame.clone()` ทุกเฟรม | `recorder.rs` L1221–1231, L1256–1266, L686 | ย่อภาพ preview (เช่น กว้าง ≤ 960 px) ก่อน encode หรือแยก thread; ให้ FFmpeg ส่ง NV12 แทน BGRA; ใช้ buffer pool แทน clone |
| **G15** | **โมเดลเวลาใน DB:** `created_at` = เวลา **จบ** คลิป (UTC) ขณะที่ชื่อไฟล์ใช้เวลาเริ่ม (Local) และ `docs/03-api.md` แสดงตัวอย่างเป็นเวลาเริ่มแบบ `+07:00`; P0-1 กำหนดให้เก็บเวลาเริ่ม/จบ; `duration_ms` วัดจาก wall clock; migration ใช้ `ALTER TABLE` แล้วกลืน error | `recorder.rs` L971, L1000 · `db.rs` L175–182 | เพิ่มคอลัมน์ `started_at`/`ended_at` ชัดเจน, คำนวณ duration จาก timestamp ของ sample, ใช้ `PRAGMA user_version` ทำ migration แบบมีเวอร์ชัน |
| **G16** | **เอกสาร/License/Repo hygiene ไม่ตรงของจริง:** (ก) `TODO.md` ติ๊ก `S17`/`S19` ว่าเสร็จ; (ข) `docs/02-architecture.md`, `docs/01-requirements.md` และ `README.md` ยังอธิบาย `work-site` เป็นหน้าต่างแยก + ปุ่ม "เปิดหน้าต่างเว็บงาน"; (ค) กล่อง NSIS บอกค่าเริ่มต้น `%LOCALAPPDATA%\PackingCam\videos` แต่แอปใช้ `ProjectDirs` → `%LOCALAPPDATA%\PackingCam\PackingCam\data\videos`; (ง) `LICENSE` (1 byte) และ `LICENSE.rtf` ว่าง ขณะที่ตัวติดตั้ง bundle FFmpeg (LGPL-2.1+) และ crates MIT/Apache ซึ่งต้องแนบ notice; (จ) `.gitignore` ไม่มี `*.mp4`, `*.db`, ภาพ หรือ `config.json` ทั้งที่ RULES ห้าม commit ภาพจริง/ข้อมูลลูกค้า; (ฉ) URL FFmpeg ชี้ไป BtbN autobuild ที่จะถูกลบตามเวลา ทำให้ build ซ้ำในอนาคตไม่ได้; (ช) ยกยอด: `L4` auth/roles และย้ายจาก `chrono` | `TODO.md` · `docs/01`, `docs/02` · `README.md` · `src-tauri/nsis/hooks.nsh` L12–13 · `LICENSE` · `.gitignore` · `build-windows.yml` L65 | อัปเดตเอกสารให้ตรงโค้ด; แก้ข้อความ NSIS หรือให้ทั้งสองฝั่งใช้ path เดียวกัน; สร้าง `THIRD_PARTY_NOTICES` (FFmpeg LGPL + ลิงก์ source ของ build ที่ใช้ + license ของ crates/npm) แสดงในตัวติดตั้งและแอป; เพิ่ม pattern media/DB/config ใน `.gitignore`; mirror ไฟล์ FFmpeg zip ไว้ใน release asset ของ repo เอง |

---

## 5. สิ่งที่ทำได้ดีแล้ว ✅

- Capability จำกัดเฉพาะ webview `main` + `"local": true` และ `AppManifest` allowlist ครบทุก command → `work-site` (remote HTTPS) เรียก IPC ไม่ได้
- CSP เข้มงวด (`frame-src 'none'`, `object-src 'none'`, `base-uri 'none'`), `withGlobalTauri: false`, `on_navigation`/`on_new_window`/`on_permission_request(Deny)` ทั้ง `main` และ `work-site`
- Local media server: bind `127.0.0.1:0`, ตรวจ `Host`, token แบบ constant-time, DB-backed lookup + `resolve_safe_video_path`, จำกัด MJPEG 4 streams
- Path handling: canonicalize + containment + ไม่ตาม symlink ใน retention/import/export/Explorer; บล็อก UNC/device namespace/8.3/trailing dot
- `config.json` เขียนแบบ atomic + จำกัดขนาด; `allowed_work_hosts` กัน TLD กว้าง; `export_video_as` กันทับต้นฉบับพร้อม unit test
- FFmpeg ผูก Job Object (`KILL_ON_JOB_CLOSE`), release ใช้เฉพาะ binary ใน `<exe_dir>\ffmpeg`, CI ตรวจ SHA-256 ของ zip และเซ็น `ffmpeg.exe`/`*.dll`
- CI pin action ด้วย commit SHA, แยก job ที่มี signing secret, `npm ci --ignore-scripts`, `tauri bundle --no-binary-patching`, `npm audit` + `rustsec/audit-check` + `clippy -D warnings`, ออก `SHA256SUMS.txt`
- Uninstaller ตรวจ containment ของ `uninstall.exe`, บังคับ `Publisher` สำหรับ MSI ProductCode, ใช้ `%SystemRoot%\System32\msiexec.exe`

---

## 6. แผนแก้ไขที่แนะนำ

| ลำดับ | งาน | รหัส | TODO | แรง |
|---|---|---|---|---|
| **1 (ด่วน)** | เปลี่ยนเป็น `-max_redirects 0` + unit test ของ arg vector + CI smoke test ด้วย `ffmpeg.exe` ที่ bundle | `G2` | `S25` | XS |
| **2 (ด่วน)** | CCTV credentials: ช่อง password แยก + Credential Manager/DPAPI + `RuntimeInfo` ไม่คืนรหัส + แนะนำบัญชี view-only | `G1` | `S26` | M |
| **3 (ด่วน)** | Evidence-safe finalize: `rename_with_retry`, ไม่ลบไฟล์ที่ Finalize แล้ว, Finalize ตอน Shutdown, reconcile ไฟล์ที่ไม่อยู่ใน DB, แจ้ง `WriteSample` error; พิจารณา fragmented MP4 + `recovered/` | `G3` | `S27` | M |
| **4 (ก่อน release ถัดไป)** | ย้ายคำสั่งหนักเป็น async + `spawn_blocking`, cache uninstall method | `G4` | `S28` | S |
| **5 (ก่อน release ถัดไป)** | ตรวจ `ReadSample` flags/HRESULT + event `camera-disconnected` สำหรับ USB + ไม่ fallback กล้องเงียบ ๆ | `G5` | `S29` | S |
| **6 (ก่อน release ถัดไป)** | เพดานเวลาอัด + เช็กดิสก์ระหว่างอัด + เตือนเมื่อช่องสแกนเสียโฟกัส/Raw Input + พฤติกรรมเมื่อสแกนรหัสใหม่ระหว่างอัด | `G6` | `S30` | M |
| **7 (ระยะกลาง)** | Tamper-evident record (HMAC/ลายเซ็น) + audit log แบบ append-only (ร่วมกับ `L4`) | `G7` | `S31` | L |
| **8 (ระยะกลาง)** | ปรับโมเดล code signing (HSM/Trusted Signing หรือ harden PFX), provenance + SBOM, `persist-credentials: false` | `G8` | `S32` | M |
| **9 (ระยะกลาง)** | งาน Low: ตรวจ host CCTV, `on_download`, ลำดับลบ retention, startup import + error dialog, log file, preview downscale, `started_at`/`ended_at` + `user_version` | `G9–G15` | `S33` | M |
| **10 (ระยะกลาง)** | อัปเดตเอกสาร/TODO, ข้อความ NSIS, THIRD_PARTY_NOTICES + LGPL, `.gitignore`, mirror FFmpeg zip | `G16` | `S34` | S |

---

## 7. สถานะการแก้ไข (2026-11-30)

เจ้าของโปรเจกต์ให้ **ยกเว้นเรื่องกล้อง CCTV** (`G1`, `G2`, `G9` และส่วน CCTV ของ `G14`/`G16`) และ **เรื่องการสแกนบาร์โค้ด** (`G6` ข้อ 2–3) ส่วนที่เหลือแก้แล้วดังนี้

| รหัส | สถานะ | สิ่งที่เปลี่ยน |
|---|---|---|
| `G1`, `G2`, `G9` | ⏸ ยกเว้น | เรื่องกล้อง CCTV — ยังเป็นความเสี่ยงที่ยอมรับไว้ (ดู `S25`, `S26` ใน `TODO.md`) |
| `G3` | ✅ | `finish_sink_writer` ใช้ `rename_with_retry_for` และไม่ลบไฟล์ที่บันทึกแล้ว; Finalize ล้มเหลว → `recovered/*.incomplete.mp4`; temp ค้าง → `recovered/*.partial.mp4` (เดิมลบทิ้ง); Shutdown/`RunEvent::Exit` Finalize และบันทึก DB; reconcile ไฟล์ที่ไม่อยู่ใน DB ตอนเปิดแอป; `recording-warning` เมื่อ `WriteSample` ล้มเหลว |
| `G4` | ✅ | ทุก command เป็น async และงานบล็อกรันใน `spawn_blocking`; uninstall method ถูกตรวจครั้งเดียวตอนเปิดแอป |
| `G5` | ✅ | ตรวจ `ReadSample` flags/HRESULT, กล้องหลุด → `camera-disconnected` + จบคลิปอัตโนมัติ; คืน `deviceLabel`/`deviceFallback` และ UI แจ้งเตือนเมื่อใช้กล้องสำรอง |
| `G6` | ✅ บางส่วน | เพดานเวลาอัด `maxRecordingMinutes` (60 นาที), เช็กดิสก์ทุก 10 วินาที (< 200 MB) → `recording-auto-stopped`; ข้อ 2–3 (สแกนเนอร์) ⏸ ยกเว้น |
| `G7` | ✅ | `record_mac` (HMAC-SHA256, กุญแจ DPAPI + key id รองรับการหมุนกุญแจ), `audit_log` แบบ hash chain, command `verify_audit_log`, `verify_video_integrity` คืน `recordSignature`, ส่งออกถูกบล็อกเมื่อ record ถูกแก้ — ข้อจำกัด: ผู้ที่รันโค้ดด้วยบัญชี Windows เดียวกันยังปลอมได้ ต้องมี anchor นอกเครื่อง |
| `G8` | ✅ บางส่วน | รหัส PFX ≥ 16 + AES-256, `persist-credentials: false`, release notes, `docs/05`; Environment rules / HSM / provenance ต้องให้เจ้าของตัดสินใจ |
| `G10` | ✅ | `on_download` ปฏิเสธทั้ง `main` และ `work-site`; ตัด `'unsafe-inline'` ออกจาก `style-src` (ทดสอบ build ใน browser ด้วย CSP เดียวกันแล้ว ไม่มี violation) |
| `G11` | ✅ | retention ลบไฟล์ก่อนแถว, เก็บแถวไว้ลองใหม่เมื่อไฟล์ถูกล็อก/ไดรฟ์ไม่อยู่, รันใน `spawn_blocking`, ลบไฟล์ใน `recovered/` ตามระยะเก็บรักษา |
| `G12` | ✅ | import/reconcile รันเบื้องหลัง, ข้ามการ hash ไฟล์ที่นำเข้าแล้ว, เปิดแอปไม่สำเร็จแสดงกล่องข้อความ; แก้บั๊ก `base_dir` แบบ `\\?\C:\...` ของคลิปที่นำเข้าจาก sidecar ซึ่งเดิมเล่น/ส่งออกไม่ได้ |
| `G13` | ✅ | log file ที่ `%LOCALAPPDATA%\PackingCam\PackingCam\data\logs\packing-cam.log` หมุนที่ 5 MB |
| `G14` | ✅ (USB) | preview ย่อเหลือกว้าง ≤ 960 px ก่อน encode JPEG; ส่วน BGRA/NV12 ของ CCTV ⏸ ยกเว้น |
| `G15` | ✅ | `created_at` = เวลาเริ่ม, เพิ่ม `ended_at`, duration จาก timestamp ของเฟรม, migration ด้วย `PRAGMA user_version` (schema v2) |
| `G16` | ✅ | อัปเดต `docs/01`, `docs/02`, `docs/03`, `docs/05`, `README.md`, ข้อความ path ใน NSIS, `THIRD_PARTY_NOTICES.md`, notice FFmpeg LGPL, `.gitignore`; mirror FFmpeg zip ⏸ ยกเว้น |

**ผลตรวจหลังแก้ (2026-11-30):** `cargo test --locked` 33/33, `cargo clippy -D warnings` (macOS) ผ่าน, `cargo xwin clippy --target x86_64-pc-windows-msvc -D warnings` ผ่าน, `cargo xwin check` ผ่าน, `npm test` 11/11, `npm audit` 0, `npm run build` ผ่าน — **ยังไม่ได้ทดสอบบนเครื่อง Windows 10/11 และกล้องจริง**

---

*รายงานส่วนที่ 1–6 จัดทำเพื่อการตรวจสอบเท่านั้น; ส่วนที่ 7 บันทึกการแก้ไขที่ตามมา*

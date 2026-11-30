# 09 — Security Review Round 4 (v1.0.6+ / CCTV & 3-Part Uninstaller)

> วันที่รีวิว: 2026-11-30 · ขอบเขต: repo `Packing-Cam` ที่ commit `ddf3586` (หลัง v1.0.5, v1.0.6, การแก้ `S1–S16`, ระบบถอนการติดตั้ง 3 ส่วน, และการเพิ่มโหมดกล้อง CCTV + FFmpeg)
> วิธี: ตรวจสอบยืนยันการแก้ไขรอบ 2+3 (`docs/07-security-review.md`, `docs/08-security-review.md`), อ่านโค้ดเชิงลึกทั้ง Rust/Tauri/NSIS/CI/Frontend, รัน `npm audit`, standalone JS unit tests และสแกน `Cargo.lock` ผ่าน OSV.dev (516 crates)
> **รีวิวอย่างเดียว ยังไม่ได้แก้โค้ด** — เอกสารนี้เป็นรายงานตรวจสอบและข้อเสนอแนะเชิงป้องกันเท่านั้น

---

## 1. สรุปผู้บริหาร

- **ผลตรวจสอบการแก้ไขรอบ 2 & 3 (`S1–S16`):** ทำได้ครบถ้วนและเรียบร้อยมาก — ปิดช่องโหว่เดิมทั้งหมดรวมถึง **`CVE-2026-119375` (`libsqlite3-sys`)** ด้วยการอัปเกรด `rusqlite 0.41`, แยก CI `build-windows` กับ `sign-and-bundle`, ปิด `iframe` (`frame-src 'none'`), เพิ่ม `on_new_window`/`on_permission_request(Deny)`, DB-backed media server, `SHOpenFolderAndSelectItems`, `export_video_as`, `verify_video_integrity`, และ `CloseRequested` guard
- **ความเสี่ยงใหม่จากฟีเจอร์ที่เพิ่งเพิ่ม (`v1.0.6` → `ddf3586`):** การนำ **CCTV URL + FFmpeg** และ **3-part Uninstaller** เข้ามาได้เพิ่ม attack surface ใหม่ที่ต้องเร่งอุดก่อนปล่อย v1.0.7 โดยเฉพาะ **รหัสผ่านกล้อง CCTV รั่วผ่าน stderr/CLI/config/UI**, **untrusted `ffmpeg.exe` search path + ไม่ได้ sign FFmpeg**, **SSRF/redirect และ orphan `ffmpeg.exe` process**, รวมถึง **บั๊ก `export_video_as` เมื่อเซฟทับต้นฉบับ** และ **UAC / Per-Machine path ใน Uninstaller & NSIS**

| ระดับ | จำนวน | เรื่องหลักที่พบในรอบ 4 |
|---|---:|---|
| 🔴 Critical | 0 | — |
| 🔴 High | 1 (`F1`) | รหัสผ่าน CCTV รั่วใน UI error (บั๊ก `redact_url_credentials` กับ stderr ของ FFmpeg), CLI argument ของ `ffmpeg.exe`, plaintext `config.json` และช่องกรอกที่ไม่ซ่อนรหัส |
| 🟠 Medium | 5 (`F2–F6`) | `find_ffmpeg_binary()` ค้นหาจาก path ที่ user เขียนได้ + FFmpeg ไม่ถูก sign; FFmpeg redirect/IPv4-mapped IPv6/orphan process/silent disconnect; `export_video_as` ไม่เช็ก symlink & ทับไฟล์ต้นฉบับเหลือ 0 byte; CI โหลด FFmpeg ใน job ที่มี signing secret + ไม่มี Environment approval; Uninstaller UAC error 740 / `HKCU` Registry spoofing / Per-Machine NSIS `$LOCALAPPDATA` ของ Admin |
| 🟡 Low | 4 (`F7–F10`) | `sanitize_allowed_hosts` ยอมรับ TLD กว้าง ๆ (`"com"`) + `config.json` retry/size cap; `work-site` popup `NewWindowResponse::Allow` ไม่สืบทอด guard; CCTV monotonic timestamp & USB width clamp; UX/TOCTOU/long-term items (`L4`, `chrono`) |

### Top 5 ที่ควรแก้ก่อนปล่อย v1.0.7

1. **F1** — แก้ `redact_url_credentials()` ให้ redact URL ในข้อความอิสระ (stderr) ได้จริง, แยกช่องรหัสผ่าน (`type="password"`) และเก็บด้วย Windows Credential Manager / DPAPI แทน plaintext `config.json`
2. **F2** — ใน release build ให้ใช้เฉพาะ `<exe_dir>\ffmpeg\ffmpeg.exe` (canonicalize + ไม่เป็น symlink) และเซ็น `ffmpeg.exe` + `*.dll` ใน CI ด้วย `signtool`
3. **F3** — ผูก `ffmpeg.exe` กับ Windows Job Object (`KILL_ON_JOB_CLOSE`) + shutdown ตอนปิดแอป, แยก `-protocol_whitelist` ตาม scheme + ปิด HTTP redirect + บล็อก IPv4-mapped IPv6 + แจ้ง UI เมื่อสัญญาณ CCTV หลุด
4. **F4** — แก้ `export_video_as` ป้องกัน `dest == source_path` (กันคลิปหลักฐานถูก truncate เหลือ 0 byte) และปฏิเสธ destination symlink
5. **F6** — ใช้ `ShellExecuteW` สำหรับ `uninstall.exe` (รองรับ UAC), บังคับตรวจ `Publisher` ใน `find_msi_product_code`, และแก้ NSIS `hooks.nsh` ไม่ให้เขียน `$LOCALAPPDATA` ของ Admin ลง `video-dir.txt` ตอนติดตั้งแบบ Per-Machine

---

## 2. ขอบเขตและหลักฐานการตรวจสอบ

| การตรวจสอบ | ผลลัพธ์จริงที่รันในรอบนี้ |
|---|---|
| `npm audit` | ✅ **0 vulnerabilities** |
| OSV.dev advisory scan (`src-tauri/Cargo.lock`, 516 crates.io packages) | ✅ **0 CVEs / 0 soundness issues** — `CVE-2026-119375` (`libsqlite3-sys`) และ `RUSTSEC-2024-0429` (`glib`) หายไปแล้ว เหลือเฉพาะ 4 `unmaintained` advisories (`chrono 0.4.45`, `zbus_names`, `zvariant`, `zvariant_derive`) |
| Standalone JS unit tests (`cctvUrl.test.js`, `maintenance.test.js`, `workUrl.test.js`) | ✅ **4 passed, 0 failed** |
| Full `npm test` / `cargo test` | ℹ️ ยังไม่ได้รันเต็มชุดในรอบนี้เนื่องจาก build caches (`node_modules/`, `src-tauri/target/`, `~/.cargo/registry`) ถูกล้างไว้ตาม `WORKLOG.md` (ผลล่าสุดที่ commit `ddf3586`: `npm test` 7/7, `cargo test --locked` 20/20, `cargo clippy` 0 warnings, `cargo xwin check` 0 errors) |

**สิ่งที่ยังต้องทดสอบบน Windows 10/11 จริง:**
- การเชื่อมต่อและอัดคลิปจากกล้อง USB และกล้อง CCTV (RTSP/HTTP) ผ่าน FFmpeg ที่ bundle ในตัวติดตั้ง
- การติดตั้ง/อัปเกรดทับ/ถอนการติดตั้งทั้งแบบ Per-User และ Per-Machine (ทดสอบ UAC, Start Menu shortcut และ `video-dir.txt`)
- การตรวจสอบลายเซ็นของ `packing-cam.exe`, `ffmpeg.exe`, `*.dll` และตัวติดตั้ง `.exe`/`.msi`

---

## 3. ผลตรวจสอบยืนยันการแก้ไขรอบ 2 & 3 (`S1–S16`)

| รายการ | สถานะ | หมายเหตุหลังตรวจโค้ดจริง |
|---|---|---|
| `S1` Main navigation + ตัด iframe | ✅ แก้แล้ว | `lib.rs:20–40`, `tauri.conf.json:15` (`frame-src 'none'`), `BrowserPanel.jsx` |
| `S2` แยก CI build/sign + HTTPS timestamp + `SHA256SUMS` | ⚠️ แก้แล้วบางส่วน | แยก job และใช้ `https://timestamp.digicert.com` แล้ว แต่เพิ่มการโหลด FFmpeg ใน job `sign-and-bundle` และยังไม่ได้เซ็น FFmpeg (ดู **F2**, **F5**) |
| `S3` Containment + symlink + `SHOpenFolderAndSelectItems` | ✅ แก้แล้ว | `resolve_safe_video_path` ใช้ทั้งใน `media_server.rs` และ `commands.rs` |
| `S4` Domain allowlist `allowed_work_hosts` | ⚠️ แก้แล้ว (มี edge case) | ควร harden `sanitize_allowed_hosts` กัน TLD กว้างเกินไป (ดู **F7**) |
| `S5` SHA-256 verify + `export_video_as` | ⚠️ แก้แล้ว (พบบั๊กใน `export_video_as`) | ปุ่มตรวจ SHA-256 ทำงานดี แต่ `export_video_as` ยังไม่เช็ก `dest == source_path` และ destination symlink (ดู **F4**) |
| `S6`, `S8`, `S9`, `S10` Sidecar / Retention / `db_file` / `rusqlite 0.41` | ✅ แก้แล้ว | ยืนยันผ่าน OSV.dev แล้วว่า `CVE-2026-119375` หมดไป |
| `S7` `rustsec/audit-check` + `cargo clippy` ใน CI | ✅ แก้แล้ว | ควรลบ ignore เก่าที่ไม่อยู่ใน `Cargo.lock` แล้วออก (`RUSTSEC-2024-0429`, `RUSTSEC-2024-0370`) |
| `S11` `on_new_window` + `on_permission_request(Deny)` + URL userinfo/IP | ⚠️ แก้แล้ว (มี edge case) | `NewWindowResponse::Allow` ใน `open_work_window` ไม่สืบทอด guard ให้หน้าต่าง popup (ดู **F8**) |
| `S12` `recorder.rs` COM/TempFileGuard/bounds/recording guard + `RPC_E_CHANGED_MODE` | ✅ แก้แล้ว | เหลือจุดเล็กน้อยในโหมด CCTV (ดู **F3**, **F9**) |
| `S13`, `S14`, `S15`, `S16` NSIS / Media server / SQLite / Close & Disk guard | ✅ แก้แล้ว | พบ edge case ของ NSIS Per-Machine เมื่อติดตั้งด้วยบัญชี Admin แยก (ดู **F6**) |

---

## 4. ผลการตรวจพบใหม่ (Round 4 — F1 ถึง F10)

### 🔴 F1 (High) — รหัสผ่านกล้อง CCTV รั่วผ่าน Error UI (`redact_url_credentials` พังกับ stderr), Process Command Line, `config.json` และช่องกรอก UI

**ไฟล์:** [`src-tauri/src/config.rs`](../src-tauri/src/config.rs#L227-L236) · [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L534-L535) · [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L610-L625) · [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs#L149) · [`src/App.jsx`](../src/App.jsx#L565-L576)

พบการรั่วไหลของข้อมูลรับรอง (credentials) กล้อง CCTV 4 ชั้นซ้อนกัน:

1. **บั๊ก `redact_url_credentials()` ไม่เซนเซอร์ `ffmpeg stderr` (`recorder.rs:613`):**
   `config.rs:228` พยายาม parse ทั้งข้อความด้วย `url::Url::parse(raw.trim())` แต่ข้อความ stderr ของ FFmpeg เป็น log ยาว เช่น
   `[rtsp @ 0000...] rtsp://admin:supersecret@192.168.1.100:554/stream1: 401 Unauthorized`
   ซึ่ง `Url::parse` จะคืน `Err` เสมอแล้วคืนข้อความดิบ (`raw.to_string()`) ที่มี **username:password เต็ม ๆ** กลับไปแสดงบนหน้าจอ UI (`recorder.rs:623`)
2. **Command-line Credential Exposure (`recorder.rs:534–535`):**
   ส่ง `-i rtsp://admin:pass@192.168.1.100/...` บน CLI ของ `ffmpeg.exe` ทำให้โปรเซสอื่นในเครื่อง, Task Manager, EDR หรือ Windows Event 4688 อ่านรหัสผ่านกล้อง CCTV เป็น plaintext ได้ตลอดเวลา
3. **Plaintext ใน `config.json` และส่งกลับใน `RuntimeInfo` (`commands.rs:149`):**
   `config.json` เก็บ `cctvUrl` พร้อมรหัสผ่านเป็น plaintext และ `get_runtime_info` ส่งค่าเต็มกลับเข้า WebView memory
4. **ช่องกรอกใน UI ไม่ซ่อนรหัสผ่าน (`src/App.jsx:565–576`):**
   `<input value={cctvUrlInput} />` แสดงรหัสผ่านกล้องแบบเปิดเผยบนหน้าจอสถานีแพ็ก (shoulder surfing)

**ข้อเสนอแนะ:**
- แก้ `redact_url_credentials` ให้สแกนและแทนที่ credential ของทุก URL token ในข้อความอิสระ (เช่น ทุก substring ที่มี `scheme://user:pass@host`) พร้อมเพิ่ม unit test ด้วยตัวอย่าง stderr ของ FFmpeg จริง
- แยก UI เป็น 3 ช่อง: **URL กล้อง (ไม่ใส่รหัส)**, **Username**, และ **Password (`type="password"`)**
- เก็บ CCTV password ใน **Windows Credential Manager (`CredWriteW`)** หรือเข้ารหัสด้วย **DPAPI (`CryptProtectData`)** ผูกกับผู้ใช้ปัจจุบัน แทนการเก็บ plaintext ใน `config.json` และไม่ส่ง password กลับไปยัง Frontend ใน `RuntimeInfo`
- ระยะยาว: พิจารณารับ RTSP/H.264 ผ่าน Rust crate ในโปรเซส (เช่น `retina`) เพื่อลดการวางรหัสผ่านบน CLI ของโปรเซสภายนอก

---

### 🟠 F2 (Medium-High) — `find_ffmpeg_binary()` ค้นหาจาก Path ที่ไม่น่าเชื่อถือ + FFmpeg ในตัวติดตั้งไม่ได้ถูก Code-Sign

**ไฟล์:** [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L439-L476) · [`.github/workflows/build-windows.yml`](../.github/workflows/build-windows.yml#L104-L180)

1. **Untrusted Binary Search Path (`recorder.rs:452–474`):**
   หากไม่พบ `<exe_dir>\ffmpeg\ffmpeg.exe` โค้ดจะ fallback ไปหาใน `%LOCALAPPDATA%\PackingCam\ffmpeg\ffmpeg.exe`, `%LOCALAPPDATA%\Microsoft\WinGet\Links\ffmpeg.exe`, และทุกโฟลเดอร์ใน `PATH` โดย **ไม่ตรวจ `symlink_metadata`** — ทำให้แม้แอปจะติดตั้งแบบ Per-Machine ใน `C:\Program Files\Packing Cam` ก็ยังเสี่ยง Binary Hijacking หากผู้ใช้/โปรแกรมอื่นวาง `ffmpeg.exe` ปลอมใน `%LOCALAPPDATA%` หรือ `PATH`
2. **Bundled FFmpeg ไม่ได้ถูกเซ็น (`build-windows.yml:167–179`):**
   CI เซ็นเฉพาะ `packing-cam.exe` และตัวติดตั้ง `.exe`/`.msi` แต่ไม่ได้เซ็น `src-tauri/resources/ffmpeg/ffmpeg.exe` และ `*.dll` ทำให้บนเครื่ององค์กรที่บังคับใช้ AppLocker/WDAC หรือ SmartScreen อาจบล็อกการรันโหมด CCTV

**ข้อเสนอแนะ:**
- ใน release build (`#[cfg(not(debug_assertions))]`) ให้อนุญาต **เฉพาะ `<exe_dir>\ffmpeg\ffmpeg.exe`** โดยตรวจ `symlink_metadata` ไม่เป็น symlink และ `canonicalize` อยู่ใต้ `exe_dir` เท่านั้น (จำกัด fallback `PATH`/WinGet เฉพาะ `debug_assertions`)
- ใน CI ให้เซ็น `src-tauri/resources/ffmpeg/ffmpeg.exe` และ `*.dll` ด้วย `signtool` ก่อนสั่ง `tauri bundle`

---

### 🟠 F3 (Medium) — ช่องโหว่และปัญหาเสถียรภาพในโหมด CCTV / FFmpeg (`validate_cctv_url`, `open_cctv_camera`, `run_capture_loop`)

**ไฟล์:** [`src-tauri/src/config.rs`](../src-tauri/src/config.rs#L195-L225) · [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L506-L545) · [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs#L1148-L1152) · [`src-tauri/src/lib.rs`](../src-tauri/src/lib.rs#L81-L94)

1. **SSRF / Redirect Bypass & IPv4-Mapped IPv6:**
   - `validate_cctv_url` ไม่ได้ตรวจ `IpAddr::V6(v6)` กรณี IPv4-mapped เช่น `[::ffff:127.0.0.1]` หรือ `[::ffff:169.254.169.254]` (`v6.to_ipv4_mapped()`)
   - `-protocol_whitelist` เปิดรวม `tcp,udp,rtp,rtsp,rtsps,http,https,tls,crypto,pipe` ทุกครั้ง และไม่ได้ปิด HTTP redirect (`-follow_redirects 0`) ทำให้ URL `http://...` สามารถ 302 redirect เข้า `http://127.0.0.1:<port>` หรือ metadata IP ได้
2. **Orphan `ffmpeg.exe` Process เมื่อปิดแอป:**
   `packing-cam-capture` thread เป็น detached thread และไม่มี `RunEvent::Exit` shutdown command → เมื่อผู้ใช้ปิดหน้าต่างแอปขณะเปิดกล้อง CCTV `CctvReader::drop()` อาจไม่ถูกเรียก ทิ้ง `ffmpeg.exe` ค้างกิน CPU/RAM/network ในเครื่อง
3. **RTSP Timeout และ Silent Disconnect ระหว่างใช้งาน/อัดคลิป:**
   - `-rw_timeout 8000000` ใช้กับ HTTP/HTTPS แต่ RTSP ใน FFmpeg ใช้ `-timeout` (microseconds)
   - หลังเปิดกล้องสำเร็จ หากสัญญาณ CCTV ขาด `recorder.rs:1149–1151` (`RecvTimeoutError::Disconnected`) แค่ `sleep(30ms)` วนไปเรื่อย ๆ โดยไม่แจ้ง UI ทำให้หน้าจอค้างและถ้ากดอัดจะได้ไฟล์ว่าง

**ข้อเสนอแนะ:**
- ตรวจ `v6.to_ipv4_mapped()` ใน `validate_cctv_url` และรองรับ IPv4-mapped IPv6 ใน `src/lib/cctvUrl.js`
- แยก `-protocol_whitelist` ตาม scheme (`rtsp`/`rtsps` → `tcp,udp,rtp,rtsp,rtsps,tls,pipe`; `http`/`https` → `tcp,http,https,tls,pipe` พร้อม `-follow_redirects 0`), ใส่ `-timeout 8000000` สำหรับ RTSP และจำกัด `-threads 2`
- ผูก child `ffmpeg.exe` กับ Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) และเรียก `stop_camera()` ตอน `RunEvent::Exit`
- เมื่อ `CctvReader` disconnect ให้ emit event แจ้ง UI (`camera-disconnected`) เพื่อแสดงสถานะและเตือนพนักงานทันที

---

### 🟠 F4 (Medium) — `export_video_as` ไม่ตรวจ Destination Symlink และเสี่ยงทำลายไฟล์ต้นฉบับ (0 byte) หากเซฟทับไฟล์เดิม

**ไฟล์:** [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs#L423-L431)

```rust
validate_video_dir(&dest)?;
tokio::task::spawn_blocking(move || std::fs::copy(&copy_src, &copy_dest))
```

1. **เซฟทับไฟล์ต้นฉบับ = คลิปหลักฐานหายทันที:** หากผู้ใช้เลือกส่งออกทับไฟล์ `.mp4` ตัวเดิมในโฟลเดอร์วิดีโอ `std::fs::copy(src, src)` จะเปิดปลายทางแบบ truncate ก่อนอ่าน ทำให้ไฟล์ต้นฉบับกลายเป็น **0 byte**
2. **ไม่ตรวจ Symlink ปลายทาง:** `validate_video_dir(&dest)` ไม่ได้เช็ก `symlink_metadata(&dest)` หากมี symlink ชื่อเดียวกันอยู่ปลายทาง `fs::copy` จะเขียนทับเป้าหมายของ symlink

**ข้อเสนอแนะ:**
- ตรวจ `dest.parent()` ด้วย `validate_video_dir`, ปฏิเสธถ้า `symlink_metadata(&dest)` เป็น symlink, และเปรียบเทียบ canonical parent + filename เพื่อปฏิเสธกรณี `dest == source_path`
- เพื่อความปลอดภัยสูงสุด ให้ copy ลงไฟล์ชั่วคราวในโฟลเดอร์ปลายทางแล้วค่อย `rename`

---

### 🟠 F5 (Medium) — CI Supply Chain: ดาวน์โหลด FFmpeg ใน Job ที่มี Signing Secrets และยังไม่มี Environment Approval Gate

**ไฟล์:** [`.github/workflows/build-windows.yml`](../.github/workflows/build-windows.yml#L49-L190) · [`src-tauri/audit.toml`](../src-tauri/audit.toml)

1. Step `Download and verify pinned LGPL FFmpeg runtime` (L104–132) อยู่ใน job `sign-and-bundle` ร่วมกับ signing secrets — แม้จะมีการเช็ก SHA-256 (ดีมาก ✅) แต่การดาวน์โหลดและแตก ZIP จากภายนอกควรทำใน `build-windows` (job ที่ไม่มี secrets) แล้วส่งเป็น artifact มาที่ `sign-and-bundle`
2. Job `sign-and-bundle` ยังไม่มี `environment: release` (Required Reviewers / tag-only protection) ทำให้ `workflow_dispatch` จาก branch อื่นเข้าถึง signing secrets ได้
3. รายการ `ignore` ใน `build-windows.yml:54` ยังมี `RUSTSEC-2024-0429` และ `RUSTSEC-2024-0370` ที่ไม่อยู่ใน `Cargo.lock` แล้ว และไม่สอดคล้องกับ `src-tauri/audit.toml`

**ข้อเสนอแนะ:**
- ย้าย step ดาวน์โหลด + ตรวจ SHA-256 ของ FFmpeg ไปยัง `build-windows` แล้ว upload ไปกับ artifact `packing-cam-compiled-x64`
- ผูก `WINDOWS_SIGN_PFX_*` กับ GitHub Environment (เช่น `windows-signing`) ที่มี Required Reviewers หรือจำกัดเฉพาะ tag `v*`
- รวม ignore list ไปไว้ที่ `src-tauri/audit.toml` ที่เดียวและลบ advisory ที่ไม่อยู่ใน `Cargo.lock` ออก

---

### 🟠 F6 (Medium) — Uninstaller & NSIS Edge Cases บน Windows (UAC Error 740, Registry Spoofing, Admin `$LOCALAPPDATA`)

**ไฟล์:** [`src-tauri/src/uninstall.rs`](../src-tauri/src/uninstall.rs#L195-L216) · [`src-tauri/src/uninstall.rs`](../src-tauri/src/uninstall.rs#L285-L307) · [`src-tauri/nsis/hooks.nsh`](../src-tauri/nsis/hooks.nsh#L12-L48)

1. **`uninstall.exe` ล้มเหลวเมื่อติดตั้งแบบ Per-Machine (`uninstall.rs:293`):**
   `std::process::Command::new(path).spawn()` ใช้ `CreateProcessW` ซึ่งหาก `uninstall.exe` มี manifest ขอสิทธิ์ Admin (`Program Files`) และแอปกำลังรันในสิทธิ์ User ธรรมดา Windows จะคืน `ERROR_ELEVATION_REQUIRED (740)` ทันที ต้องใช้ `ShellExecuteW` กับ verb `"open"` เพื่อให้แสดงหน้าต่าง UAC ได้ (และควรตรวจ canonical containment ว่า `uninstall.exe` อยู่ใต้ `exe_dir` จริง)
2. **`find_msi_product_code` ยอมรับ Registry Entry ที่ไม่มี `Publisher` (`uninstall.rs:201–207`):**
   โค้ดสแกน `HKCU` ก่อน `HKLM` และหาก key ใน `HKCU\...\Uninstall` ตั้ง `DisplayName = "Packing Cam"` โดย **ไม่ใส่ `Publisher` หรือใส่เป็นค่าว่าง** โค้ดจะยอมรับและส่ง `{GUID}` นั้นให้ `msiexec.exe /x`! ควรบังคับว่า `Publisher` ต้องมีอยู่และตรงกับ `"Korraphol Dararattanasilp"` เสมอ
3. **NSIS Per-Machine เขียน `$LOCALAPPDATA` ของบัญชี Admin ลง `video-dir.txt` (`hooks.nsh:12–26`):**
   หาก IT Admin กด Run as Administrator ด้วยบัญชี Admin แยกเพื่อติดตั้งแบบ All Users แล้วกด No (ใช้ค่าเริ่มต้น) `hooks.nsh` จะเขียน `C:\Users\ITAdmin\AppData\Local\PackingCam\videos` ลง `C:\Program Files\Packing Cam\video-dir.txt` → พอพนักงานแพ็ก (`C:\Users\Packer`) เปิดแอป แอปจะชี้ไปโฟลเดอร์ของ ITAdmin ที่พนักงานไม่มีสิทธิ์เขียน!
   *แนวทางแก้:* หากผู้ใช้ไม่ได้เลือกโฟลเดอร์เอง (กด No) ไม่ต้องเขียน `video-dir.txt` เลย — ให้ `AppConfig::load()` ของแต่ละ Windows user ใช้โฟลเดอร์ `%LOCALAPPDATA%` ของ user นั้นเองโดยอัตโนมัติ

---

### 🟡 Low (F7 – F10)

| รหัส | ประเด็น | ไฟล์ | ข้อเสนอแนะ |
|---|---|---|---|
| **F7** | `sanitize_allowed_hosts` ยอมรับ TLD กว้างเกินไป (เช่น `"com"` ทำให้เปิดทุกเว็บ `.com` ได้); `AppConfig::load()` อ่าน `config.json` ไม่จำกัดขนาด; `AppConfig::save()` ใช้ `fs::rename` ครั้งเดียวโดยไม่มี retry หาก AV ล็อกไฟล์บน Windows | `config.rs` L49, L127, L139–150 | บังคับ host ใน `allowed_work_hosts` ต้องมี `.` อย่างน้อย 1 จุด, เป็น valid hostname และไม่ใช่ IP/localhost; จำกัดขนาด `config.json` <= 256 KB; เพิ่ม retry สั้น ๆ ตอน `fs::rename` |
| **F8** | `open_work_window` คืน `NewWindowResponse::Allow` (`commands.rs:612`) ทำให้หน้าต่าง popup ที่ WebView2 สร้างเอง **ไม่สืบทอด** `on_navigation` และ `on_permission_request(Deny)` ของ `work-site` | `commands.rs` L610–617 | เปลี่ยนเป็น `NewWindowResponse::Create { window }` ที่สร้าง `WebviewWindowBuilder` พร้อม `on_navigation` + `on_permission_request(Deny)` เดียวกัน (หรือ navigate ในหน้าต่าง `work-site` เดิม) |
| **F9** | โหมด CCTV คำนวณ `rel_ts` จาก `elapsed()` โดยไม่บังคับ strictly monotonic (เสี่ยง MFT reject เฟรมที่ timestamp ชนกัน); `open_usb_camera` L720 ใช้ `(width * 4) as i32` แบบ unchecked จากค่าไดรเวอร์กล้อง | `recorder.rs` L720, L1133 | เก็บ `last_ts` ใน `ActiveRecording` ให้ `rel_ts = rel_ts.max(last_ts + 1)` และ clamp `width`/`height` หลังอ่าน `MF_MT_FRAME_SIZE` + ใช้ `saturating_mul(4)` |
| **F10** | (ก) `App.jsx` ยังเขียน `workUrl` ซ้ำลง `localStorage` หลัง migrate แล้ว; (ข) fallback version ใน `App.jsx:1039` และ `AppMaintenanceSettings.jsx:37` hardcode `'1.0.6'`; (ค) `open_video_dir` (`commands.rs:489`) ยังใช้ `Command::new("explorer")` แทน `ShellExecuteW`; (ง) `media_server.rs` เปิดไฟล์แยกจาก `resolve_safe_video_path` (TOCTOU เล็กน้อย — เปิด `File` ใน `spawn_blocking` แล้วแปลงเป็น `tokio::fs::File::from_std` ได้); (จ) ระยะกลาง: `L4` (auth/roles/audit log/PDPA) และย้ายจาก `chrono` (`unmaintained`) ไป `jiff`/`time` | `App.jsx`, `AppMaintenanceSettings.jsx`, `commands.rs`, `media_server.rs`, `Cargo.toml` | ลบ legacy `localStorage` key หลัง migrate, แสดง version จาก `runtimeInfo`, ใช้ `ShellExecuteW` กับ `open_video_dir`, เปิดไฟล์ใน `spawn_blocking`, และวางแผน `L4` + ย้าย `chrono` |

---

## 5. แผนแก้ไขที่แนะนำ (ก่อนออก v1.0.7)

| ลำดับ | งาน | รหัส | แรง |
|---|---|---|---|
| **1 (ด่วน)** | แก้ `redact_url_credentials` ให้เซนเซอร์ stderr จริง + แยกช่อง password (`type="password"`) + เก็บใน Windows Credential Manager / DPAPI ไม่ส่งกลับ UI | `F1` | M |
| **2 (ด่วน)** | ล็อก `find_ffmpeg_binary()` ใน release เฉพาะ `<exe_dir>\ffmpeg\ffmpeg.exe` (non-symlink) + เซ็น `ffmpeg.exe`/`*.dll` ใน CI | `F2` | S |
| **3 (ด่วน)** | แก้ `export_video_as` กัน `dest == source_path` และ destination symlink | `F4` | XS |
| **4 (ก่อน v1.0.7)** | CCTV/FFmpeg hardening: IPv4-mapped IPv6, แยก `protocol_whitelist` + `-follow_redirects 0` + `-timeout`, Windows Job Object (`KILL_ON_JOB_CLOSE`) + `RunEvent::Exit`, แจ้ง UI เมื่อกล้องหลุด, monotonic `rel_ts` | `F3`, `F9` | M |
| **5 (ก่อน v1.0.7)** | Uninstaller & NSIS: `ShellExecuteW` สำหรับ UAC, บังคับ `Publisher` ใน Registry lookup, ไม่เขียน `$LOCALAPPDATA` ของ Admin ลง `video-dir.txt` | `F6` | S |
| **6 (ก่อน v1.0.7)** | CI & Config/Popup: ย้ายโหลด FFmpeg ไป `build-windows`, เพิ่ม GitHub Environment สำหรับ signing, harden `sanitize_allowed_hosts` + `NewWindowResponse::Create` | `F5`, `F7`, `F8` | S–M |
| **7 (ระยะกลาง)** | Auth/roles/operator identity/audit log (`L4`), ย้ายจาก `chrono` ไป `jiff`/`time`, ทดสอบฮาร์ดแวร์จริงบน Windows 10/11 | `F10` | L |

---

*รายงานนี้จัดทำขึ้นเพื่อการตรวจสอบและปรับปรุงความปลอดภัยเท่านั้น — ไม่ได้แก้ไขโค้ดใด ๆ ใน repo*

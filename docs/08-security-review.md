# 08 — Security Verification & Round 3 Review (v1.0.4)

> วันที่รีวิว: 2026-11-28 · ขอบเขต: repo `Packing-Cam` v1.0.4 (commit `7f875bc`)
> วิธี: ตรวจสอบยืนยันผลรีวิวรอบ 2 (`docs/07-security-review.md`), อ่านโค้ดเชิงลึก (Rust/Tauri v2/Windows/NSIS/CI/Frontend), รัน `npm test`, `npm audit`, `cargo test --locked`, ตรวจ dependency ใน `Cargo.lock` ผ่าน OSV.dev (543 crates), และรัน isolated unit-test verification นอก repo
> **รีวิวอย่างเดียว ยังไม่ได้แก้โค้ด** — เอกสารนี้เป็นรายงานตรวจสอบและข้อเสนอแนะเชิงป้องกันเท่านั้น

---

## 1. สรุปผู้บริหาร

- **สถานะข้อค้างจากรอบ 2 (`docs/07-security-review.md`):** ข้อ `M1–M4` และ `L1–L4` (`S1–S7` ใน `TODO.md`) **ยังเปิดอยู่ทั้งหมด** ใน v1.0.4 (commit `7f875bc` เพิ่มเฉพาะ `LICENSE`, `src-tauri/LICENSE.rtf`, `src/components/LicenseModal.jsx` และบันทึก `docs/07-security-review.md`)
- **การตรวจไฟล์ใหม่ใน v1.0.4:** `LicenseModal.jsx` render ข้อความด้วย `<pre className="license-text">{licenseText}</pre>` (React escape อัตโนมัติ ไม่มี `dangerouslySetInnerHTML`) และ `src-tauri/LICENSE.rtf` เป็น Pure ASCII RTF ที่ไม่มี embedded OLE object จึง **ไม่พบช่องโหว่ใหม่จากฟีเจอร์ License**
- **ผลตรวจรอบ 3:** พบประเด็นใหม่เพิ่มเติม (ส่วนใหญ่เป็น vulnerability ด้าน data/evidence integrity, dependency CVE, Windows runtime stability และ Tauri/WebView2 hardening)

| ระดับ | รอบ 2 (คงค้าง) | รอบ 3 (พบเพิ่ม) | เรื่องหลักที่พบเพิ่ม |
|---|---:|---:|---|
| 🔴 Critical / High | 0 | 0 | — |
| 🟠 Medium | 4 (`M1–M4`) | 5 (`N1–N5`) | Sidecar `created_at`/hash ไม่ validate, `retention_days` overflow panic, SQLite `CVE-2026-119375`, ขาด `on_new_window`/WebView2 permission/URL userinfo guard, บั๊กเสถียรภาพและความสมบูรณ์ของข้อมูลใน `recorder.rs` |
| 🟡 Low | 4 (`L1–L4`) | 4 (`N6–N9`) | NSIS default `$INSTDIR\videos` ชน `validate_video_dir` (Per-Machine), bypass `is_blocked_system_dir` ด้วย 8.3/trailing dot, media server & cross-origin `<a download>` bug, SQLite/config hardening |
| ℹ️ Info / ปรับปรุงต่อยอด | 3 | 8 (`N10`) | Close guard ขณะอัดคลิป, เช็กพื้นที่ดิสก์ก่อนอัด, UI error styling, pagination, single source of truth ของ work URL, dead code cleanup, CI `clippy`/`SHA256SUMS` |

---

## 2. ขอบเขตและหลักฐานการตรวจสอบ

| การตรวจสอบ | ผลลัพธ์จริงที่รันในรอบนี้ |
|---|---|
| `npm test` | ✅ **5 passed, 0 failed** (`src/lib/tauri.test.js`, `src/lib/workUrl.test.js`) |
| `npm audit` | ✅ **0 vulnerabilities** |
| `cargo test --manifest-path src-tauri/Cargo.toml --locked` | ✅ **11 passed, 0 failed** (รันบน macOS `aarch64-apple-darwin`) |
| OSV.dev advisory scan (`src-tauri/Cargo.lock`, 543 crates.io packages) | ⚠️ พบ **7 affected crates**: `libsqlite3-sys 0.30.1` (`RUSTSEC-2026-0459` / `CVE-2026-119375`), `glib 0.18.5` (`RUSTSEC-2024-0429`, Linux/GTK only), และ unmaintained 5 crates (`chrono 0.4.45`, `proc-macro-error`, `zbus_names`, `zvariant`, `zvariant_derive`) |
| Isolated unit-test verification (scratch copy นอก repo) | ✅ ยืนยัน `N1` (sidecar `created_at`/fake `sha256` ทำให้ลบคลิปทันที/ข้าม retention), `N2` (`retention_days = u32::MAX` panic ใน `retention.rs`), `N7` (`C:\Windows.\Temp` / `C:\PROGRA~1\PackingCam` ผ่าน `is_blocked_system_dir`) |

**สิ่งที่ยังไม่สามารถทดสอบบนเครื่องนี้ (ต้องยืนยันบน Windows 10/11 จริง):**
- การเปิดกล้อง USB และบันทึก H.264 MP4 ผ่าน Windows Media Foundation (`IMFSinkWriter`)
- พฤติกรรมจริงของ WebView2 สำหรับ `on_navigation` (iframe navigation vs top-level navigation), `on_new_window` และ cross-origin `<a download>`
- การติดตั้ง NSIS แบบ Per-Machine (`C:\Program Files\Packing Cam`) และขั้นตอน Code Signing ด้วย `.pfx` จริง

---

## 3. ผลตรวจสอบยืนยันรายงานรอบ 2 (`docs/07-security-review.md`)

| รหัส | หัวข้อจากรอบ 2 | สถานะใน v1.0.4 | จุดเพิ่มเติมและข้อควรระวังที่พบในการตรวจรอบ 3 |
|---|---|---|---|
| **M1** | Main window navigation guard ยอมรับ `https:` ทุกโดเมน (`lib.rs` L15–35) | ❌ ยังเปิดอยู่ | **(ก)** ต้องตรวจสอบบน Windows WebView2 ว่า `on_navigation` ดัก iframe navigation ด้วยหรือไม่ ก่อนตัด `scheme == "https"` ทิ้ง (อาจทำให้ iframe เว็บงานไม่โหลด ถ้า WebView2 ส่ง iframe navigation เข้า handler นี้ — ควรเช็กควบคู่กับ `is_main_frame` หรือย้ายเว็บงานไปหน้าต่าง/WebView แยก); **(ข)** ปุ่มดาวน์โหลด `<a href={lastVideo.url} download>` (`src/App.jsx` L595) เป็น **cross-origin** (`tauri.localhost` → `127.0.0.1:<port>`) ตาม HTML spec เบราว์เซอร์จะละเว้น `download` และกลายเป็น navigation ไป `http://127.0.0.1:<port>/...` ซึ่งถูก `is_allowed_main_navigation` บล็อกอยู่แล้ว → ควรเปลี่ยนเป็น Tauri command `export_video_as` แทน |
| **M2** | Work-site URL / iframe ไม่มี domain allowlist (`commands.rs` L338–361, `tauri.conf.json` L15, `BrowserPanel.jsx`) | ❌ ยังเปิดอยู่ | นอกเหนือจาก allowlist โดเมนแล้ว ยังขาดการปฏิเสธ URL userinfo (`https://eflow@evil.example`) และ private/loopback IP (`127.0.0.1`, `10.0.0.0/8`, `192.168.0.0/16` ฯลฯ) รวมถึงยังไม่มี `on_new_window` และ permission restriction บน WebView2 (ดูรายละเอียดใน **N4**) |
| **M3** | Signing secrets อยู่ใน build job ของ CI (`.github/workflows/build-windows.yml` L51–107) | ❌ ยังเปิดอยู่ | พบจุดปรับปรุงเพิ่มเติมใน workflow ที่รอบ 2 ยังไม่ได้ระบุ: **(ก)** L86, L96 ใช้ timestamp server แบบ plaintext `http://timestamp.digicert.com` → ควรเปลี่ยนเป็น `https://timestamp.digicert.com`; **(ข)** L82–90 รัน `tauri build --no-bundle` → sign `packing-cam.exe` → รัน `tauri build` อีกรอบโดยไม่มี `--no-build` หรือ `signCommand` ของ Tauri ดังนั้นถ้าแยก job build กับ job sign ต้องมั่นใจว่า `packing-cam.exe` ภายใน NSIS/MSI ถูก sign ด้วย (ไม่ใช่ sign เฉพาะตัว installer ภายนอก) เช่นใช้ `bundle.windows.signCommand` หรือ repack หลัง sign; **(ค)** ยังไม่มีไฟล์ `SHA256SUMS.txt` / GitHub artifact attestation สำหรับให้หน้างานตรวจความถูกต้องของตัวติดตั้ง |
| **M4** | Media server / Explorer ไม่ตรวจ symlink และ canonical containment (`media_server.rs` L144–151, `commands.rs` L244–258) | ❌ ยังเปิดอยู่ | พบจุดสำคัญเพิ่มเติม 3 ข้อ: **(ก)** `db.find_base_dir(&rel_str)` ดึง `base_dir` จาก SQLite มา `PathBuf::from(base).join(...)` โดยไม่ผ่าน `validate_video_dir` ซ้ำ (หาก DB ถูกแก้เป็น UNC path อาจเกิด outbound SMB/NTLM); **(ข)** `commands.rs` L256–257 ใช้ `explorer /select,<path>` ซึ่งบน Windows จะพังหาก path มีเครื่องหมาย `,` (comma) — ควรใช้ Win32 `SHOpenFolderAndSelectItems` แทน; **(ค)** `media_server.rs` L149 fallback ไป `current_dir.join(&clean_rel)` โดยไม่เช็กว่ามี record ใน DB หรือไม่ ทำให้ไฟล์ `.mp4`/`.webm` ที่ไม่ได้ลงทะเบียน (รวมถึง `.tmp.mp4`) ถูกเสิร์ฟได้ |
| **L1** | SHA-256 ถูกเก็บแต่ไม่ถูกตรวจตอนเล่น/ดาวน์โหลด (`recorder.rs` L556, `media_server.rs`) | ❌ ยังเปิดอยู่ | เพิ่มเติม: `recorder.rs` L556 ใช้ `compute_file_sha256(...).unwrap_or_default()` กลืน error เงียบ ๆ ทำให้บันทึกค่าว่างลง DB ได้โดยไม่รู้ตัว ควรคืน error หรือแจ้งเตือนหากคำนวณ hash ไม่สำเร็จ |
| **L2** | `cleanup_orphan_temps` ลบ `.tmp.mp4` / `.source.webm` ของแอปอื่นได้ (`retention.rs` L61–103) | ❌ ยังเปิดอยู่ | และพบว่าแอปปัจจุบันไม่ได้สร้าง `.source.webm` แล้ว (ตัด ffmpeg ออกแล้ว) แต่ยังไล่ลบ `.source.webm` ในโฟลเดอร์ที่ผู้ใช้เลือก |
| **L3** | `db_file` จาก `config.json` ไม่ถูก validate (`config.rs` L25–36) | ❌ ยังเปิดอยู่ | ยิ่งอันตรายขึ้นเมื่อประกอบกับ `CVE-2026-119375` ใน `libsqlite3-sys 0.30.1` (**N3**) เพราะเปิดโอกาสให้โหลด DB + `-wal` จากตำแหน่งที่ไม่น่าเชื่อถือ |
| **L4** | ไม่มี auth / roles / audit log และความคุ้มครองข้อมูล PDPA (`commands.rs`, `db.rs`) | ❌ ยังเปิดอยู่ | operator เป็น free text, ไม่มี access/export audit log, ไฟล์วิดีโอ/SQLite ไม่ได้เข้ารหัสในระดับแอป (ต้องพึ่ง BitLocker + NTFS ACL) |

---

## 4. ช่องโหว่และบั๊กใหม่ที่พบเพิ่ม (Round 3 — N1 ถึง N9)

### 🟠 N1 (Medium) — `import_legacy_sidecars` ไม่ตรวจสอบ `created_at` / `sha256` / ขนาดไฟล์ JSON

**ไฟล์:** [`src-tauri/src/db.rs`](../src-tauri/src/db.rs#L314-L376) · [`src-tauri/src/retention.rs`](../src-tauri/src/retention.rs#L22-L23)

1. **`created_at` ไม่ถูกตรวจสอบรูปแบบ:** `LegacySidecar` อ่าน `created_at` เป็น `String` (ค่าเริ่มต้น `""`) แล้วนำไปเปรียบเทียบใน SQLite แบบ lexicographical string (`WHERE pinned = 0 AND created_at < ?1`)
   - หาก sidecar มี `"created_at": ""` หรือ `"0"` หรือวันที่รูปแบบอื่นที่น้อยกว่า ISO UTC (เช่น `"01/01/2026"`) **ไฟล์วิดีโอจริงในโฟลเดอร์จะถูกลบทิ้งทันทีใน tick แรกของ retention task** (ยืนยันด้วย PoC test: `removed=1, file_exists=false`)
   - หากมี `"created_at": "9999-12-31T00:00:00Z"` หรือข้อความที่เรียงลำดับมากกว่า (เช่น `"z"`) คลิปจะไม่หมดอายุเลยตลอดไป
2. **`sha256` จากไฟล์ JSON ถูกเชื่อถือโดยไม่คำนวณเทียบกับไฟล์วิดีโอจริง:** หากฝั่ง web เดิมไม่มี hash หรือ sidecar ถูกแก้/สร้างปลอม `db.rs` จะบันทึก `meta.sha256` ลงฐานข้อมูลตรง ๆ แล้ว UI จะแสดงเป็นค่า SHA-256 ของหลักฐาน
3. **`fs::read_to_string(&path)` ไม่จำกัดขนาดไฟล์:** ไฟล์ `.json` ขนาดใหญ่มากในโฟลเดอร์วิดีโออาจทำให้ใช้หน่วยความจำสูงระหว่างเปิดแอป

**ข้อเสนอแนะ:**
- ตรวจสอบ `meta.created_at` ด้วย `chrono::DateTime::parse_from_rfc3339` แล้วแปลงเป็น UTC (`to_rfc3339()`); หาก parse ไม่ได้ ให้ fallback ไปใช้วันที่ `modified()` ของไฟล์ `.mp4` (หรือเวลาปัจจุบัน) แทนค่าว่าง/ขยะ
- เมื่อ import sidecar ให้คำนวณ `compute_file_sha256(&canon_file)` ใหม่เสมอ (หรืออย่างน้อยตรวจ format 64-hex และ verify เทียบกับไฟล์จริงก่อนบันทึก)
- จำกัดขนาดไฟล์ `.json` ที่อ่าน (เช่น `<= 64 KB`)

---

### 🟠 N2 (Medium) — `retention_days` ใน `config.json` ไม่จำกัดขอบเขต ทำให้ retention task panic เงียบ ๆ

**ไฟล์:** [`src-tauri/src/retention.rs`](../src-tauri/src/retention.rs#L22) · [`src-tauri/src/config.rs`](../src-tauri/src/config.rs#L25-L36)

```rust
let cutoff = (Utc::now() - ChronoDuration::days(i64::from(retention_days))).to_rfc3339();
```

`AppConfig::load()` อ่าน `retention_days: u32` จาก `config.json` โดยไม่ตรวจสอบค่า หากตั้งค่าสูงเกินไป (เช่น `u32::MAX` หรือค่าที่ทำให้ `DateTime - TimeDelta` overflow) จะเกิด **panic** ใน background tokio task (`spawn_retention_task` ไม่มี supervision/restart)
ผลคือ task ลบไฟล์เก่าจะตายเงียบ ๆ และไม่ทำงานอีกตลอดอายุ process ทำให้ดิสก์เต็มได้ (ยืนยันด้วย PoC test: `` `DateTime - TimeDelta` overflowed ``)

**ข้อเสนอแนะ:**
- จำกัดช่วง `retention_days` ใน `AppConfig::load()` (เช่น `0..=3650`)
- ใช้ `Utc::now().checked_sub_signed(ChronoDuration::days(i64::from(retention_days)))` และคืน `Err` แทนการ panic

---

### 🟠 N3 (Medium) — Dependency CVE ใน `Cargo.lock`: `libsqlite3-sys 0.30.1` ติด `CVE-2026-119375`

**ไฟล์:** [`src-tauri/Cargo.toml`](../src-tauri/Cargo.toml#L24-L25) · [`src-tauri/Cargo.lock`](../src-tauri/Cargo.lock)

จากการสแกน 543 crates ใน `Cargo.lock` เทียบกับฐานข้อมูล OSV.dev:

| Crate | เวอร์ชัน | Advisory | ความหมายและผลกระทบต่อ Packing Cam |
|---|---|---|---|
| `libsqlite3-sys` (จาก `rusqlite 0.32.1`, feature `bundled`) | `0.30.1` | **`RUSTSEC-2026-0459`** / `CVE-2026-119375` | SQLite < 3.54.0 อาจคืนค่า uninitialized page-cache memory เมื่อเปิด DB ร่วมกับไฟล์ `-wal` ที่ page size ต่างกัน แอปเปิด `PRAGMA journal_mode = WAL` (`db.rs:98`) และยังไม่ validate `db_file` (`L3`) แก้ไขใน `libsqlite3-sys >= 0.39.0` (`rusqlite >= 0.41`) |
| `glib` | `0.18.5` | `RUSTSEC-2024-0429` (unsound) | เฉพาะ Linux/GTK target (ไม่มีผลกับ binary Windows) |
| `chrono` | `0.4.45` | `RUSTSEC-2026-0543` (`unmaintained`) | Direct dependency ของโปรเจกต์; ควรวางแผนย้ายไป `jiff` หรือ `time` ในระยะกลาง |
| `proc-macro-error`, `zbus_names`, `zvariant`, `zvariant_derive` | 1.0.4 / 4.3.5 / 5.15.1 | `RUSTSEC-2024-0370`, `RUSTSEC-2026-0370..0372` (`unmaintained`) | Transitive dependencies (ส่วนใหญ่จากฝั่ง Linux/GTK ของ Tauri) |

**ข้อเสนอแนะ:** อัปเกรด `rusqlite` เป็น `0.41+` (หรือเวอร์ชันที่ดึง `libsqlite3-sys >= 0.39.0`), เพิ่ม `cargo audit` ใน CI, และตรวจสอบสิทธิ์โฟลเดอร์ `%LOCALAPPDATA%\PackingCam` ไม่ให้ผู้ใช้อื่นเขียนไฟล์ `-wal` ได้

---

### 🟠 N4 (Medium) — ขาด `.on_new_window()` guard, ไม่จำกัด WebView2 permissions และ URL userinfo/private-IP

**ไฟล์:** [`src-tauri/src/lib.rs`](../src-tauri/src/lib.rs#L89-L95) · [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs#L338-L360) · [`src/components/BrowserPanel.jsx`](../src/components/BrowserPanel.jsx#L95) · [`src/lib/workUrl.js`](../src/lib/workUrl.js#L4-L20)

1. **ขาด `.on_new_window()` ทั้งบน `main` และ `work-site`:** `iframe` มี `sandbox="... allow-popups"` และหน้าต่าง `work-site` ไม่มี `on_new_window` handler จึงควรกำหนดนโยบายให้ชัดเจน (เช่น `main` deny ทั้งหมด, `work-site` อนุญาตเฉพาะ `https://` ใน allowlist หรือเปิดในแท็บเดียวกันแทน) เพื่อป้องกัน popup phishing หรือ bypass navigation policy บน WebView2
2. **ไม่จำกัด WebView2 `PermissionRequested`:** หน้าเว็บใน `work-site` (หรือ iframe) หากถูกหลอกเปิดเว็บภายนอก อาจขอสิทธิ์ clipboard, geolocation, microphone หรือ notifications ผ่าน WebView2 ได้ (ควร deny สิทธิ์ที่ไม่จำเป็นสำหรับเว็บงานใน Windows WebView2 handler)
3. **URL userinfo และ private/loopback IP:** ทั้ง `normalizeUrl()` (`workUrl.js`) และ `open_work_window` (`commands.rs`) ยอมรับ `https://eflow.company@evil.example` (userinfo spoofing ใน UI) และ `https://127.0.0.1:...` / `https://192.168.x.x` (เข้าถึงบริการภายในเครื่อง/LAN ผ่านหน้าต่างแอป)

**ข้อเสนอแนะ:**
- เพิ่ม `.on_new_window(...)` ใน `WebviewWindowBuilder` ทั้ง `main` (`NewWindowResponse::Deny`) และ `work-site` (allow เฉพาะ origin ใน allowlist)
- ปฏิเสธ URL ที่มี `username()` / `password()` ไม่ว่าง และปฏิเสธ loopback / link-local / private IP (ยกเว้นกรณี config อนุญาต explicitly สำหรับ WMS ภายใน)
- บน Windows ใช้ `with_webview` ผูก `PermissionRequested` ของ `ICoreWebView2` เพื่อปฏิเสธ permission ที่ไม่เกี่ยวข้อง (เช่น camera/mic/geolocation ในหน้าต่าง `work-site`)

---

### 🟠 N5 (Medium — Stability & Integrity) — บั๊กสำคัญใน `recorder.rs` และ `commands.rs` บน Windows

**ไฟล์:** [`src-tauri/src/recorder.rs`](../src-tauri/src/recorder.rs) · [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs#L177-L199)

พบ 5 จุดที่กระทบความเสถียรและความสมบูรณ์ของหลักฐานวิดีโอโดยตรงบน Windows:

1. **COM reference / memory leak ใน `list_cameras` (L287–300) และ `open_camera` (L330–358):**
   `MFEnumDeviceSources` คืน array ของ COM pointers ที่มี refcount แต่โค้ดสร้าง `slice::from_raw_parts(ptr, count)` ซึ่งเป็น shared borrow จึงไม่เคย `drop` (`Release`) `IMFActivate` ทุกตัวใน array และที่ L357 ถ้า `ActivateObject()` คืน `Err` ก่อนถึง `CoTaskMemFree` จะ leak ทั้ง array (แนะนำให้ห่อด้วย `Vec<Option<IMFActivate>>` หรือ `ManuallyDrop` + guard เพื่อ `Release` และ `CoTaskMemFree` ทุกเส้นทาง)
2. **Pre-create ไฟล์ `.tmp.mp4` 0-byte ก่อน `MFCreateSinkWriterFromURL` (L443–462):**
   โค้ดเปิดและปิดไฟล์ `.tmp.mp4` เพื่อจองชื่อ จากนั้นค่อยเรียก `MFCreateSinkWriterFromURL` ทับลงไป — หาก step ระหว่าง L457–L525 error ไฟล์ 0-byte จะค้างอยู่ (ไม่มี cleanup ใน error path) และบน Windows การเปิด/ปิดไฟล์ทันทีอาจชน Windows Defender file lock ทำให้ `MFCreateSinkWriterFromURL` ล้มเหลวเป็นครั้งคราวได้
3. **คลิปหายจาก SQLite เมื่อสั่ง `StopCamera` / `StartCamera` ระหว่างกำลังอัด (L641–643, L657–659):**
   `run_capture_loop` เรียก `finish_sink_writer(rec)` และทิ้งผลลัพธ์ (`let _ = ...`) โดย **ไม่ insert ลง SQLite** ทำให้ไฟล์ `.mp4` อยู่บนดิสก์แต่ไม่มีประวัติใน DB และไม่มีผลบังคับ retention/pin
4. **ความเสี่ยง Panic / Out-of-bounds ใน `encode_preview_jpeg` (L590–610) และ `.unwrap()` (L362, L458):**
   L604 slice `[src_y * row_bytes .. src_y * row_bytes + (width as usize) * 4]` **ไม่ได้ตรวจว่า `row_bytes >= width * 4`** และ `width * height * 3` (L596) ไม่ได้ใช้ `checked_mul` — หากกล้อง/driver ส่ง stride หรือขนาดผิดปกติจะ panic จน thread จับภาพดับถาวรทั้งโปรแกรม
5. **`base_dir` race condition ใน `stop_recording` (`commands.rs` L179–183):**
   `stop_recording` อ่าน `state.video_dir` ตอนจบคลิปแทนที่จะเก็บ `base_dir` ไว้ใน `RecordingMeta` ตอนเริ่มอัด และ `set_video_dir` (`commands.rs` L318) ไม่ได้บล็อกการทำงานขณะกำลังอัด (พึ่งพาแค่ `disabled` บน UI)

**ข้อเสนอแนะ:**
- แก้การจัดการ COM array ใน `list_cameras`/`open_camera` ให้ release ทุก element และ free buffer เสมอ
- ใช้ guard ลบ `.tmp.mp4` หาก `begin_sink_writer` ล้มเหลว
- ปฏิเสธ `start_camera` / `stop_camera` / `set_video_dir` ใน backend หากกำลังอัดอยู่ (หรือบันทึกผล `CompletedRecording` ลง DB เมื่อจำเป็น)
- เพิ่มตรวจ `row_bytes >= (width as usize) * 4` และ `checked_mul` ใน `encode_preview_jpeg` และแทน `.unwrap()` ด้วย `ok_or_else`
- เก็บ `base_dir` ใน `RecordingMeta` ตั้งแต่ `start_recording`

---

### 🟡 N6 (Low–Medium) — ค่าเริ่มต้น `$INSTDIR\videos` ของ NSIS ขัดแย้งกับ `validate_video_dir` เมื่อติดตั้งแบบ Per-Machine

**ไฟล์:** [`src-tauri/nsis/hooks.nsh`](../src-tauri/nsis/hooks.nsh#L7-L21) · [`src-tauri/src/config.rs`](../src-tauri/src/config.rs#L40-L49)

ใน `tauri.conf.json` ตั้ง `"installMode": "both"` เมื่อผู้ใช้เลือกติดตั้งแบบทั้งเครื่อง (Per-Machine) `$INSTDIR` จะเป็น `C:\Program Files\Packing Cam`
ตัวติดตั้ง `hooks.nsh` ตั้งค่าเริ่มต้น `$R1 = "$INSTDIR\videos"`, สร้างโฟลเดอร์ด้วยสิทธิ์ Admin และเขียนลง `video-dir.txt`
แต่เมื่อเปิดโปรแกรม `AppConfig::load()` เรียก `validate_video_dir(&installer_dir)` ซึ่ง **บล็อก `/program files`** (`config.rs:123`) และ fallback กลับไป `%LOCALAPPDATA%\PackingCam\videos` เงียบ ๆ (ทำให้โฟลเดอร์ที่ผู้ใช้เห็นในตัวติดตั้งไม่ตรงกับที่แอปใช้จริง และทิ้งโฟลเดอร์เปล่าใน Program Files)

**ข้อเสนอแนะ:** เปลี่ยนค่าเริ่มต้นใน `hooks.nsh` เป็น `$LOCALAPPDATA\PackingCam\videos` (หรือ `C:\PackingCam\videos` / แจ้งเตือนใน NSIS หากผู้ใช้เลือกโฟลเดอร์ภายใต้ Program Files/Windows)

---

### 🟡 N7 (Low) — `is_blocked_system_dir` ใช้ string prefix ทำให้ข้ามได้ด้วย Windows 8.3 name / trailing dot / junction

**ไฟล์:** [`src-tauri/src/config.rs`](../src-tauri/src/config.rs#L112-L165)

ยืนยันด้วย unit test แล้วว่า `is_blocked_system_dir` คืน `false` สำหรับ `C:\Windows.\Temp`, `C:\PROGRA~1\PackingCam`, และ `C:\Documents and Settings\All Users\x` เพราะเทียบแค่ lowercase string prefix โดยไม่ได้ canonicalize ancestor ที่อยู่จริงบนดิสก์

**ข้อเสนอแนะ:** หา ancestor directory แรกที่มีอยู่จริงแล้ว `fs::canonicalize` ก่อนเปรียบเทียบกับ path ของโฟลเดอร์ระบบที่ `canonicalize` แล้วเช่นกัน

---

### 🟡 N8 (Low) — Local Media Server Hardening และ Cross-Origin Download Bug

**ไฟล์:** [`src-tauri/src/media_server.rs`](../src-tauri/src/media_server.rs) · [`src/App.jsx`](../src/App.jsx#L595)

1. Token check (`token != state.token` ที่ L76, L130) ไม่ใช่ constant-time และไม่ตรวจ `Host` header (ควรตรวจ `127.0.0.1:<port>`)
2. ไม่มี limit จำนวน client ที่เปิด MJPEG stream พร้อมกัน (L72)
3. Lock poison fallback ที่ L142 (`retention.rs:118` เช่นเดียวกัน) ตกไปใช้ `PathBuf::from(".")` (working directory ปัจจุบัน) แทนที่จะคืน error
4. L149 fallback ไปเสิร์ฟไฟล์ใน `current_dir` แม้ไม่มีใน SQLite (รวมถึง `.tmp.mp4` ที่กำลังอัด หรือไฟล์นอกรายการ DB)
5. **Cross-origin `<a href={lastVideo.url} download>` (`App.jsx` L595):** Origin ของหน้าหลัก (`tauri.localhost`) กับ Media Server (`127.0.0.1:<port>`) เป็นคนละ origin เมื่อกดลิงก์อาจไม่ดาวน์โหลดหรือถูก navigation guard บล็อก ควรเปลี่ยนเป็นปุ่มเรียก Tauri command `export_video_as` (เปิด Save dialog ด้วย `rfd` + copy ไฟล์จากฝั่ง Rust)

---

### 🟡 N9 (Low) — SQLite & Config Hardening

**ไฟล์:** [`src-tauri/src/db.rs`](../src-tauri/src/db.rs#L97-L119) · [`src-tauri/src/config.rs`](../src-tauri/src/config.rs#L55-L63)

1. **`LIKE` wildcard injection (ไม่ใช่ SQLi):** `db.rs` L216–221 นำ query ไปต่อ `%...%` โดยไม่ได้ escape `%` และ `_` (เช่นค้นหา `_` จะได้คลิปทั้งหมดไม่เกิน limit)
2. **ขาด `PRAGMA busy_timeout = 5000;`:** มีเฉพาะ `WAL` หาก background retention ทำงานชนกับการค้นหา/บันทึก อาจได้ `SQLITE_BUSY`
3. **`AppConfig::save()` ไม่ atomic:** ใช้ `fs::write` ทับ `config.json` ตรง ๆ หากไฟดับระหว่างเขียนไฟล์ config จะเสียหาย (ควรเขียน tmp + rename)
4. **Blocking DB บน Tokio async worker:** `media_server.rs` (async handler) เรียก `state.db.find_base_dir` ซึ่งล็อก `std::sync::Mutex` แบบ synchronous

---

## 5. จุดปรับปรุงต่อยอดสำหรับ Production (`N10`)

1. **ป้องกันปิดหน้าต่างระหว่างกำลังอัด:** เพิ่ม `on_window_event(CloseRequested)` แจ้งเตือนหรือจบคลิปก่อนปิดแอป เพื่อไม่ให้ไฟล์ `.tmp.mp4` ค้างและคลิปหลักฐานหาย
2. **ตรวจพื้นที่ดิสก์ขั้นต่ำก่อน/ระหว่างอัด:** มี `disk_free_bytes` อยู่แล้ว แต่ยังไม่เตือนหรือบล็อกเมื่อพื้นที่เหลือน้อย (เช่น เตือน < 2 GB, ป้องกันอัด < 500 MB)
3. **แสดงข้อความ error ของช่องโฟลเดอร์ให้ถูกต้อง:** `src/App.jsx` L520 แสดง `videoDirMessage` ด้วยคลาส `work-site-ok` (สีเขียว) แม้ตอนเกิด error
4. **ค้นหา/ดูคลิปย้อนหลังแบบ pagination / กรองวันที่:** ปัจจุบัน `refreshHistory` ดึงสูงสุด 30 รายการ (`App.jsx:205`) ถ้าวันหนึ่งแพ็กเกิน 30 กล่องจะเลื่อนดูรายการเก่ากว่าโดยไม่ค้นเลขออเดอร์ไม่ได้
5. **ย้าย `workUrl` และ allowlist เข้า `AppConfig`:** ปัจจุบัน `workUrl` เก็บใน `localStorage` แยกจาก `config.json` ทำให้ควบคุมจากฝั่งองค์กร/IT deploy ได้ยาก
6. **ลบ dead code ยุคเว็บใน `src/App.jsx`:** `CAMERA_STOP_COOLDOWN_MS` (L19) และเงื่อนไข `if (source === 'camera')` (L223) ไม่ถูกใช้งานแล้วในโหมด Desktop
7. **เพิ่มคุณภาพ CI:** เพิ่ม `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`, `cargo audit` และสร้างไฟล์ `SHA256SUMS.txt` ใน Release
8. **ยืนยันหลักฐาน Hash ใน UI:** มีปุ่ม/สถานะตรวจสอบ `sha256` ของคลิปที่เลือกเทียบกับไฟล์จริงในเครื่อง (ต่อยอดจาก `S5`)

---

## 6. แผนแก้ไขเรียงลำดับความสำคัญ (รวมรอบ 2 + รอบ 3)

| ระยะ | งาน | รหัสอ้างอิง | แรง |
|---|---|---|---|
| **Phase 1 — ก่อนออก v1.0.5** | แก้ `import_legacy_sidecars` validate `created_at` + recompute `sha256` + cap JSON size | `N1` | S |
| | clamp `retention_days` + `checked_sub_signed` ใน `retention.rs` | `N2` | XS |
| | อัปเกรด `rusqlite` เป็น `0.41+` (`libsqlite3-sys >= 0.39.0`, แก้ `CVE-2026-119375`) | `N3` | S |
| | จำกัด `main` navigation + allowlist `work-site` URL/CSP + `.on_new_window` + ปฏิเสธ userinfo/private IP + WebView2 permissions | `S1`, `S4`, `N4` | M |
| | canonicalize + symlink/containment + `validate_video_dir` ใน `media_server.rs` และ `open_video_in_explorer` (+ `SHOpenFolderAndSelectItems`) | `S3` | S |
| | ปรับ default path ใน `hooks.nsh` ให้สอดคล้องกับ `validate_video_dir` | `N6` | XS |
| **Phase 2 — เสถียรภาพ Windows & CI** | แก้ COM release, `encode_preview_jpeg` bounds, orphan clip DB insert, `.tmp.mp4` guard, `RecordingMeta.base_dir` | `N5` | M |
| | แยก CI `build` กับ `sign` job + ใช้ `https://timestamp.digicert.com` + `cargo audit` + `cargo clippy` + `SHA256SUMS` | `S2`, `S7`, `N10` | M |
| | เพิ่ม `export_video_as` แทน `<a download>` + ตรวจ SHA-256 ตอนเล่น/ตรวจสอบหลักฐาน | `S5`, `N8` | M |
| | validate `db_file`, cleanup เฉพาะไฟล์แอป, `N7` canonical system dir check, `N9` SQLite `busy_timeout`/LIKE escape/atomic config save | `S6`, `N7`, `N8`, `N9` | S–M |
| **Phase 3 — Production Ops** | Auth/roles + operator identity + audit log + BitLocker/NTFS ACL/PDPA + ย้ายจาก `chrono` ไป `jiff`/`time` + ทดสอบ Windows 10/11 จริง | `L4`, `S7`, `N3` | L |

---

*รายงานนี้จัดทำขึ้นเพื่อการตรวจสอบและปรับปรุงความปลอดภัยเท่านั้น — ไม่ได้แก้ไขโค้ดใด ๆ ใน repo*

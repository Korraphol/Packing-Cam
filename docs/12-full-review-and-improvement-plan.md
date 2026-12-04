# 12 — รีวิวรวมทุกด้าน รอบ 8 (v1.0.14) และแผนปรับปรุง

> วันที่รีวิว: 2026-12-04 · ขอบเขต: repo `Packing-Cam` ที่ commit `65ebdd0` (v1.0.14 — โฟลเดอร์คลิปแบบเดือน/วันที่, ปฏิทินคลิป, ตัวอัปเดตในโปรแกรม, MIT license)
> วิธี: แบ่งรีวิวเป็น 5 ด้านแล้วอ่านโค้ดทุกไฟล์ในด้านนั้น ได้แก่ (1) การบันทึกวิดีโอ `recorder.rs` / `overlay.rs` (2) ข้อมูลและหลักฐาน `db.rs` / `integrity.rs` / `retention.rs` / `config.rs` (3) IPC, media server, ตัวอัปเดต, ตัวถอนการติดตั้ง, NSIS, capability (4) หน้าจอ React ทั้ง `src/` (5) CI/release, dependency, license, เอกสาร และกระบวนการทำงาน
> จากนั้นตรวจซ้ำข้อค้นพบระดับ High ทุกข้อกับโค้ดจริง รัน test/build/lint และใช้สคริปต์ Node ขับ `createScanController` ตัวจริงกับ IPC จำลองเพื่อยืนยันบั๊กการสแกน
> สถานะ: **รายงานและแผนเท่านั้น — รอบนี้ไม่ได้แก้โค้ด** งานแก้ไขเพิ่มใน [`TODO.md`](../TODO.md) เป็น `S50–S71`
> รหัสข้อค้นพบรอบนี้ใช้ `R1–R58` (รอบก่อนใช้ `H/M/L/I`, `N`, `F`, `G`, `B`)

---

## 1. สรุปผู้บริหาร

- **ฐานโค้ดอยู่ในสภาพดี** test/build/lint ผ่านทั้งหมดทั้งบน macOS และการตรวจชนิดข้อมูลของโค้ด Windows (`cargo xwin clippy`) ส่วน CI ของ v1.0.14 บน `windows-latest` ผ่าน งานรอบ 6–7 (`S35–S48`) ส่วนใหญ่ยังอยู่ครบและทำงานตามที่บันทึกไว้
- **ความเสี่ยงหลักย้ายมาอยู่ที่ฟีเจอร์ใหม่ของ v1.0.14 ซึ่งยังไม่เคยผ่านรีวิว:**
  - **ตัวอัปเดตในโปรแกรมรันตัวติดตั้งโดยไม่ตรวจว่าใครเป็นผู้เซ็น** (`R1`) ค่า SHA-256 มาจาก `SHA256SUMS.txt` ใน release เดียวกัน จึงยืนยันได้แค่ว่าไฟล์ไม่เสียระหว่างดาวน์โหลด ไม่ได้ยืนยันว่ามาจากเจ้าของโปรเจกต์
    - v1.0.14 ถูกปล่อยออกไป **โดยไม่ได้เซ็น** เพราะไม่ได้ตั้ง secret ไว้
    - ผู้ใช้หน้าเครื่องคนใดก็เปลี่ยน repo ที่ใช้อัปเดตได้จากหน้าตั้งค่า
  - **การนำเข้าคลิปที่ไม่อยู่ในฐานข้อมูล (reconcile) รับไฟล์ `.mp4` ใดก็ได้ที่ลึก 2–3 ชั้น** (`R2`) ถ้าเลือกโฟลเดอร์วิดีโอเป็นโฟลเดอร์ที่มีไฟล์ของผู้ใช้อยู่แล้ว ระบบลบอัตโนมัติจะ **ลบวิดีโอส่วนตัวเหล่านั้นทิ้ง**
- **บั๊กที่กระทบคลิปหลักฐานโดยตรง:**
  - **สแกนจบคลิปซ้ำ** (เครื่องสแกนยิงเบิ้ล หรือพนักงานสแกนซ้ำระหว่างบันทึกไฟล์) → ระบบอัดคลิปซ้ำของออเดอร์เดิม และ **ออเดอร์ถัดไปไม่ถูกอัด** (`R4`) ยืนยันแล้วด้วยการขับ state machine ตัวจริง
  - **ลืมสแกนจบแล้วสแกนออเดอร์ใหม่** → คลิปเดิมหยุด แต่ออเดอร์ใหม่ไม่เริ่ม และไม่มีข้อความเตือน (`R7`)
  - **การล้างคลิปเมื่อดิสก์ใกล้เต็ม** (ต้องเปิดใช้เอง) ลบคลิปที่ไม่ได้ปักหมุดได้ **ทั้งหมด** รวมถึงคลิปของวันนี้ (`R3`)
  - **หยุดอัดแล้วหมดเวลารอ 60 วินาที** → ผลการบันทึกถูกทิ้ง คลิปกลับเข้าฐานข้อมูลตอนเปิดโปรแกรมครั้งหน้าด้วย **เลขออเดอร์ที่ถูกตัดทอน และไม่มีชื่อผู้แพ็ก/สถานี** (`R6`)
- **การตรวจจับการแก้ไขข้อมูล (S31) ยังข้ามได้** โดยแก้ไฟล์ SQLite ตรง ๆ แล้วล้างค่า `record_mac` หรือใส่ key id ปลอม ระบบจะแสดงเป็น "คลิปรุ่นเก่า" หรือ "ตรวจไม่ได้" แทนที่จะเป็น "ถูกแก้ไข" และยังส่งออกไฟล์ได้ (`R5`)
- **ยังไม่เคยทดสอบบน Windows 10/11 จริงกับกล้องและเครื่องสแกนจริง** ทั้งที่ออกมาแล้ว 14 เวอร์ชัน และ release ขึ้นเป็น "Latest" ทันทีที่ติด tag ซึ่งตัวอัปเดตในโปรแกรมจะเห็นทันที (`R23`)

| ระดับ | จำนวน | เรื่องหลัก |
|---|---:|---|
| 🔴 Critical | 0 | — |
| 🔴 High | 6 (`R1–R6`) | ตัวอัปเดตไม่ตรวจผู้เซ็น + release ไม่ได้เซ็น; reconcile นำเข้า/ลบวิดีโอที่ไม่ใช่คลิป; ล้างคลิปตอนดิสก์ต่ำลบได้ทั้งหมด; สแกนซ้ำตอนจบคลิปทำให้อัดผิดออเดอร์; ข้ามการตรวจลายเซ็น record/audit ได้; ผลจบคลิปหายเมื่อหมดเวลา |
| 🟠 Medium | 18 (`R7–R24`) | ฉากสแกนอื่น ๆ (สแกนรหัสใหม่ระหว่างอัด, ข้อมูลสถานะเก่าทับสถานะใหม่, แป้นพิมพ์ไทย); การเลือกโหมดกล้อง USB (fps ต่ำ, 29.97); hash บน capture thread; ปิดเครื่องระหว่างบันทึกไฟล์; ภาระประมวลผลต่อเฟรม; ปักหมุดถูกข้ามได้; หมุนกุญแจเมื่ออ่านไม่สำเร็จ; ตั้งค่าเปลี่ยนแม้บันทึกล้มเหลว; TOCTOU/timeout ของตัวอัปเดต; ขั้นตอนเซ็นโค้ดใน CI; license ของ FFmpeg และ third-party; ไม่มีการทดสอบบน Windows จริง; ช่องว่างของชุดทดสอบ |
| 🟡 Low | 30 (`R25–R54`) | ความทนทานของข้อมูล/กล้อง/CCTV, ตัวติดตั้ง/ถอนการติดตั้ง, log, หน้าจอและการเข้าถึง, CI/เอกสาร/dependency |
| ℹ️ Info | 4 (`R55–R58`) | ความเป็นส่วนตัวของ repo สาธารณะ, ขนาดไฟล์/โค้ดตาย, ตัวกรองวันที่, permission ที่กว้างเกินจำเป็น |

### สิ่งที่ควรทำก่อนออกเวอร์ชันถัดไป (Phase 0)

1. **R1** — ให้ตัวอัปเดตตรวจลายเซ็น Authenticode กับ thumbprint ผู้เซ็นที่ฝังไว้ตอน build (หรือใช้ minisign), ล็อก repo ที่ใช้อัปเดต, และให้ CI **ไม่ยอม build tag ที่ไม่มีใบรับรอง**
   - ระหว่างที่ยังแก้ไม่เสร็จ ให้ปิดปุ่ม "อัปเดตเลย" ไว้ก่อน
2. **R2** — reconcile นำเข้าเฉพาะไฟล์ที่ชื่อโฟลเดอร์และชื่อไฟล์ตรงรูปแบบที่โปรแกรมสร้างเท่านั้น
3. **R4 + R7** — แก้ state machine การสแกน: กันรหัสซ้ำหลังสั่งจบคลิป, เริ่มออเดอร์ที่รอคิวก่อน refresh รายการ, และกำหนดพฤติกรรมเมื่อสแกนรหัสใหม่ระหว่างอัด (ต้องให้เจ้าของโปรเจกต์ตัดสินใจ)
4. **R3** — จำกัดการล้างคลิปตอนดิสก์ต่ำ: เฉพาะไดรฟ์เดียวกัน, อายุคลิปขั้นต่ำ, และเพดานจำนวนต่อรอบ
5. **R6** — บันทึกผลลงฐานข้อมูลแม้ผู้เรียกเลิกรอไปแล้ว และเขียนไฟล์ข้อมูลประกอบ (sidecar) ตั้งแต่เริ่มอัด เพื่อให้ reconcile กู้เลขออเดอร์/ผู้แพ็กกลับมาได้ครบ

---

## 2. ขอบเขตและหลักฐานการตรวจสอบ

| การตรวจสอบ | ผลลัพธ์จริงที่รันในรอบนี้ (macOS, Node v26.13.1, Rust 1.100.0) |
|---|---|
| `npm ci --ignore-scripts` | ✅ ติดตั้ง 68 แพ็กเกจ, 0 vulnerabilities |
| `npm test` | ✅ **36 passed, 0 failed** |
| `npm audit --audit-level=high` | ✅ **0 vulnerabilities** |
| `npm run build` | ✅ ผ่าน (`dist/assets/index-*.js` 329.04 kB / gzip 100.04 kB, CSS 32.21 kB) |
| `cargo test --manifest-path src-tauri/Cargo.toml --locked` | ✅ **59 passed, 0 failed** — เป็น build ฝั่ง macOS จึง **ไม่ได้คอมไพล์โค้ดเฉพาะ Windows** |
| `cargo clippy --locked --all-targets -- -D warnings` (macOS) | ✅ ผ่าน |
| `cargo xwin clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` | ✅ ผ่าน (ตรวจชนิดข้อมูลของโค้ด Windows ได้ แต่ไม่ได้รัน) |
| `cargo audit` | ℹ️ ไม่ได้รันบนเครื่อง (ไม่ได้ติดตั้ง) — CI ของ v1.0.14 รันผ่านโดย ignore 4 รายการ |
| `cargo tree -d` (target Windows) | มี crate ซ้ำหลายเวอร์ชัน 44 ตัว เช่น `windows` 0.58 (ของแอป) กับ 0.62 (ของ Tauri) และ `sha2` 0.10 กับ 0.11 (ดู `R54`) |
| GitHub Actions (`gh`, อ่านอย่างเดียว) | ✅ release run `46606477796` และ CI run `46606471191` ของ v1.0.14 ผ่านทุก job (บน Windows: JS 36 / Rust 59 tests)<br>⚠️ log ของ job `sign-and-bundle` แสดง `No WINDOWS_SIGN_PFX_BASE64 secret configured; bundling unsigned installers.` → **ตัวติดตั้ง v1.0.14 ไม่ได้เซ็น**<br>⚠️ Environment `windows-signing` ไม่มี protection rule และ `main` ไม่มี branch protection |
| สคริปต์ Node ขับ `createScanController` ตัวจริง (`src/lib/scanMachine.js`) กับ IPC จำลอง (backend มีคิวเดียว และปฏิเสธการเริ่มอัดซ้อน) | ❌ ยืนยันบั๊ก 5 ฉาก — ดู [ภาคผนวก A](#ภาคผนวก-a--ฉากทดสอบการสแกนที่ยืนยันแล้ว) |
| ทดสอบบน Windows 10/11 กับกล้อง USB / CCTV / เครื่องสแกนจริง | ℹ️ **ไม่ได้ทำ** — ข้อที่ต้องยืนยันบน Windows ระบุไว้ในแต่ละข้อ |

**ข้อจำกัดของหลักฐาน:**
- ข้อค้นพบที่เกี่ยวกับ Media Foundation, GDI, NSIS/MSI, UAC และการปิดเครื่อง วิเคราะห์จากโค้ดและพฤติกรรมของ API เท่านั้น
- ฉากการสแกนใช้ state machine ตัวจริง แต่เวลาตอบสนองของ backend เป็นค่าที่ตั้งขึ้นเพื่อทดสอบ

---

## 3. ผลตรวจสอบยืนยันงานรอบก่อน (`S35–S48`) และฟีเจอร์ v1.0.14

| รายการ | สถานะ | หมายเหตุหลังตรวจโค้ดจริง |
|---|---|---|
| `S35` sync สถานะการอัด | ✅ ยังอยู่ | สแกนระหว่าง `starting` ถูกปฏิเสธพร้อมข้อความ; sync `activeRecording` ตอน mount; ปุ่ม "จบคลิป" เรียก `stopRecordingNow()` ตรง; F5/Ctrl+R ถูกบล็อก — แต่ยังมีช่อง (`R8`, `R50`) |
| `S36` ฟอร์มสแกน | ⚠️ บางส่วน | Enter submit ได้เสมอ, ล้างช่อง, คิวระหว่าง `stopping` ทำงาน — แต่ตัวกันรหัสซ้ำ 1.5 วินาทีครอบเฉพาะหลังเริ่มอัด ไม่ครอบหลังสั่งจบ (`R4`) และสแกนรหัสใหม่ระหว่างอัดถูกทิ้งเงียบ ๆ (`R7`) |
| `S37` ถอด `MOOV_BEFORE_MDAT` + `ShutdownBlockReasonCreate` | ✅ ส่วนโค้ดอยู่ / ⏳ ยังไม่ได้วัดบน Windows | `tao` ไม่จัดการ `WM_QUERYENDSESSION` จึงอาจกัน Windows ปิดเครื่องไม่ได้ (`R13`) |
| `S38` single-instance + `Immediate` transaction | ✅ ยังอยู่ | จุดอ่อนเล็กน้อยของการหาหน้าต่างเดิม (`R40`) |
| `S39` เลือกรูปแบบภาพกล้อง USB | ⚠️ บางส่วน | อ่าน native type + fallback + ส่ง stride ได้จริง — แต่ลำดับการเลือกโหมดผิด (`R10`) และปัด fps แบบเศษส่วน (`R11`) |
| `S40` ประมาณการพื้นที่ + ล้างคลิปตอนดิสก์ต่ำ | ⚠️ ทำงานได้แต่เสี่ยง | ไม่มีอายุคลิปขั้นต่ำและไม่ตรวจไดรฟ์ (`R3`) |
| `S41` CI/mirror FFmpeg | ✅ ยังอยู่ | mirror ตรง hash; ตรวจ hash ก่อนแตกไฟล์ทั้ง mirror และ fallback |
| `S42` reconnect + `recv_timeout` | ⚠️ บางส่วน | timeout ทำให้ UI ไม่ค้าง แต่ผลที่มาหลัง timeout ถูกทิ้ง (`R6`) และตัวตั้งเวลา reconnect ยกเลิกความพยายามที่ยังไม่จบ (`R43`) |
| `S43` NSIS hooks | ✅ ยังอยู่ | โหมด per-machine ยังเปิดโฟลเดอร์ผิด context (`R39`) |
| `S44` งาน Low รอบ 6 | ✅ ยังอยู่ | ตรวจ panic hook, `.bad` backup, cursor paging, pin check ใน retention, Range clamp แล้ว |
| `S45` แยก `scanMachine.js` + test | ✅ ยังอยู่ | test ยังไม่ครอบคลุมฉากที่พบในรอบนี้ (`R24`) |
| `S46–S48` UI รอบ 7 | ✅ ยังอยู่ | ไม่มี inline style / `eval` / URL ภายนอก; mock ไม่อยู่ใน production bundle |
| v1.0.14 โฟลเดอร์ `YYYY-MM_Month/YYYY-MM-DD` | ✅ ส่วนใหญ่ถูกต้อง | ชื่อเดือนเป็นรายการภาษาอังกฤษตายตัว (ไม่ขึ้นกับ locale), กันชื่อซ้ำด้วย ms + hex8 — แต่การขยาย reconcile เป็นลึก 2–3 ชั้นเปิดช่อง `R2` และ path ยาวขึ้น (`R27`) |
| v1.0.14 ตัวอัปเดตในโปรแกรม | ❌ ยังไม่เคยรีวิวมาก่อน | พื้นฐานดี (HTTPS-only, allowlist ทุก redirect, token เก็บด้วย DPAPI, ไม่ยอม downgrade, จำกัดขนาด) แต่ขาดการยืนยันผู้เผยแพร่ (`R1`, `R18`, `R19`, `R33`, `R37`, `R38`, `R42`) |
| `S44b` ข้อความ LICENSE | ✅ ควรปิดรายการ | `LICENSE` / `LICENSE.rtf` เป็นข้อความ MIT จริงแล้ว แต่ใน `TODO.md` ยังไม่ได้ติ๊ก (`R53`) |
| `S25`, `S26`, `G9`, สแกนเนอร์หลุดโฟกัส/Raw Input | ⏸ ยกเว้นตามเจ้าของโปรเจกต์ | ไม่ได้ประเมินซ้ำ |

---

## 4. ข้อค้นพบ

### 🔴 High

#### R1 — ตัวอัปเดตรันตัวติดตั้งโดยไม่ยืนยันผู้เผยแพร่ และ release ไม่ได้เซ็นก็ถูกปล่อยออกไปได้

**ไฟล์:**
- [`updater.rs#L659-L669`](../src-tauri/src/updater.rs#L659-L669), [`updater.rs#L683-L725`](../src-tauri/src/updater.rs#L683-L725)
- [`commands.rs#L1221-L1253`](../src-tauri/src/commands.rs#L1221-L1253), [`commands.rs#L1320-L1364`](../src-tauri/src/commands.rs#L1320-L1364)
- [`build-windows.yml#L160-L164`](../.github/workflows/build-windows.yml#L160-L164), [`build-windows.yml#L283-L288`](../.github/workflows/build-windows.yml#L283-L288)

**ปัญหา:**
- หลัง `if !constant_time_eq(&actual_sha, &expected_sha)` โค้ดไปที่ `spawn_update_installer` → `launch_with_elevation_fallback` ทันที โดยไม่มี `WinVerifyTrust` และไม่มี thumbprint ผู้เซ็นที่ฝังไว้
- `expected_sha` มาจาก `SHA256SUMS.txt` ใน release เดียวกับตัวติดตั้ง จึงยืนยันได้แค่ว่าไฟล์ไม่เสียระหว่างทาง (integrity) ไม่ได้ยืนยันว่าใครเป็นผู้ปล่อย (authenticity)
- workflow ยอม bundle แบบไม่เซ็นเมื่อไม่มี secret และสร้าง release เป็น "Latest" ทันที ซึ่งเกิดขึ้นจริงกับ v1.0.14
- `set_update_settings` บันทึก `owner/repo` ใดก็ได้ลง `config.json` จาก UI โดยโปรแกรมไม่มีการยืนยันตัวตนผู้ใช้ ขณะที่ `allowed_work_hosts` แก้ได้เฉพาะในไฟล์
- release notes และ README บอกผู้ใช้ให้ "อย่ารันไฟล์ที่ไม่มีลายเซ็น" แต่ไฟล์ทางการของ v1.0.14 เองไม่มีลายเซ็น

**ผลกระทบ:** ผู้ที่มีสิทธิ์เขียน release ได้ จะรันโค้ดใดก็ได้บนทุกสถานีที่กด "อัปเดตเลย" และได้สิทธิ์ admin ด้วยเมื่อติดตั้งแบบ per-machine (UAC) ผู้ที่ทำได้มีดังนี้:
- ผู้ที่มีสิทธิ์ push tag `v*`
- ผู้ที่ได้ PAT ที่รั่ว
- ผู้ใช้หน้าเครื่องที่เปลี่ยน repo เป็น `attacker/x` แล้วรอให้ admin มากดอัปเดต

**ข้อเสนอ:**
1. ตรวจ Authenticode ด้วย `WinVerifyTrust` และเทียบ thumbprint/ชื่อผู้เซ็นกับค่าที่ฝังตอน build หรือเซ็น `SHA256SUMS.txt` ด้วย minisign แล้วฝัง public key ไว้ในโปรแกรม
2. ล็อก repo อัปเดตให้เป็นค่าคงที่ตอน build หรือแก้ได้เฉพาะในไฟล์ (เหมือน `allowed_work_hosts`)
3. CI ต้อง fail เมื่อ build tag แต่ไม่มีใบรับรอง และสร้าง release แบบ draft ก่อน publish ด้วยมือ (`R23`)
4. ระหว่างที่ยังไม่เสร็จ: ปิดปุ่ม "อัปเดตเลย" หรือแสดงคำเตือนชัดเจนเมื่อไฟล์ไม่มีลายเซ็นที่คาดไว้

**ความมั่นใจ:** ยืนยันจากโค้ดและ log CI

#### R2 — reconcile นำเข้าไฟล์ `.mp4` ใดก็ได้ที่ลึก 2–3 ชั้น แล้ว retention ลบไฟล์ของผู้ใช้ทิ้ง

**ไฟล์:** [`db.rs#L445-L465`](../src-tauri/src/db.rs#L445-L465), [`db.rs#L1180-L1198`](../src-tauri/src/db.rs#L1180-L1198), [`db.rs#L247-L251`](../src-tauri/src/db.rs#L247-L251), [`retention.rs#L103-L116`](../src-tauri/src/retention.rs#L103-L116), [`commands.rs#L283-L310`](../src-tauri/src/commands.rs#L283-L310), [`commands.rs#L883`](../src-tauri/src/commands.rs#L883)

**ปัญหา:**
- ใน v1.0.14 เงื่อนไขเปลี่ยนเป็น `(2..=RECONCILE_MAX_DEPTH).contains(&depth)` (เดิม `depth == 3`) โดยไม่ตรวจชื่อโฟลเดอร์
- ถ้าชื่อไฟล์ไม่ตรงรูปแบบของโปรแกรม `parse_clip_file_stem` จะ fallback เป็น `(clean_text(stem), None)` ทำให้ `created_at` กลายเป็นเวลาแก้ไขไฟล์ (`modified`)
- `set_video_dir` เรียก `spawn_background_import` ทันที

**ฉากความเสียหาย:** ผู้ใช้เลือกโฟลเดอร์วิดีโอเป็น `D:\Videos` ที่มี `Family\2019\trip.mp4` อยู่แล้ว
1. ระบบนำเข้า `trip.mp4` เป็นคลิปลงวันที่ปี 2019
2. retention รอบถัดไป (ไม่เกิน 6 ชั่วโมง) ลบ `trip.mp4` และ `trip.json` แล้วลบโฟลเดอร์ที่ว่าง

ไฟล์ที่ผู้ใช้ส่งออกไว้ภายในโฟลเดอร์วิดีโอก็โดนแบบเดียวกัน และถ้าเปลี่ยนโฟลเดอร์ไปเป็นโฟลเดอร์แม่ของที่เดิม คลิปทั้งหมดจะถูกนำเข้าซ้ำเป็นแถวใหม่

**ข้อเสนอ:** นำเข้าเฉพาะเมื่อครบทุกข้อต่อไปนี้ ไฟล์อื่นให้ข้ามและเขียน log
- ชื่อโฟลเดอร์ตรง `^\d{4}-\d{2}_[A-Za-z]+$` / `^\d{4}-\d{2}-\d{2}$` หรือ `^\d{4}$` / `^\d{2}$` / `^\d{2}$`
- `parse_clip_file_stem` แยกชื่อไฟล์สำเร็จ (มี hex8)

**ความมั่นใจ:** ยืนยันจากโค้ด

#### R3 — การล้างคลิปตอนดิสก์ต่ำลบคลิปที่ไม่ได้ปักหมุดได้ทั้งหมด รวมถึงคลิปวันนี้และคลิปบนไดรฟ์อื่น (opt-in)

**ไฟล์:** [`retention.rs#L143-L206`](../src-tauri/src/retention.rs#L143-L206), [`db.rs#L892-L913`](../src-tauri/src/db.rs#L892-L913)

**ปัญหา:**
- ลูป `while let Some(free) = disk_free_bytes(video_dir)` ลบจาก `list_oldest_unpinned(20)` ของทุก `base_dir` ไปเรื่อย ๆ จนพื้นที่ว่างถึงเกณฑ์หรือไม่มีคลิปเหลือ
- ไม่มีอายุคลิปขั้นต่ำ ไม่ตรวจว่าคลิปอยู่ไดรฟ์เดียวกับ `video_dir` และไม่เทียบเกณฑ์ (สูงสุด 500 GB) กับขนาดดิสก์

**ฉากความเสียหาย:**
- ตั้งเกณฑ์ 50 GB บนดิสก์ 256 GB ที่มีข้อมูลอื่นกินจนเหลือว่าง 40 GB → ทุก 6 ชั่วโมงระบบลบคลิปที่ไม่ได้ปักหมุดทั้งหมด รวมคลิปที่เพิ่งอัดไม่กี่นาที
- หลังย้ายโฟลเดอร์จาก E: ไป D: → D: เต็มแต่ระบบลบคลิปเก่าบน E: ก่อน ซึ่งไม่ได้คืนพื้นที่ให้ D: เลย

**ข้อเสนอ:**
- ลบเฉพาะคลิปบนไดรฟ์เดียวกันและอายุเกินขั้นต่ำ (เช่น ≥ 3 วัน และไม่ลบคลิปของวันนี้)
- หยุดเมื่อลบแล้วพื้นที่ว่างไม่เพิ่ม และจำกัดจำนวนที่ลบต่อรอบ
- แจ้งเตือนใน UI เมื่อเกณฑ์สูงเกินสัดส่วนของดิสก์

**ความมั่นใจ:** ยืนยันจากโค้ด

#### R4 — สแกนซ้ำตอนจบคลิปทำให้อัดคลิปซ้ำของออเดอร์เดิม และออเดอร์ถัดไปไม่ถูกอัด

**ไฟล์:** [`scanMachine.js#L133-L149`](../src/lib/scanMachine.js#L133-L149), [`scanMachine.js#L186-L199`](../src/lib/scanMachine.js#L186-L199), [`App.jsx#L175-L177`](../src/App.jsx#L175-L177)

**ปัญหา:**
- ตัวกันรหัสซ้ำ 1.5 วินาทีใช้เฉพาะหลังเริ่มอัด: `if (code === state.activeOrder && now() - state.startedAt < debounceMs)`
- ในเฟส `stopping` รหัสใดก็ตามถูกเข้าคิว **รวมถึงรหัสของคลิปที่กำลังบันทึกอยู่** และในเฟส `idle` ก็ไม่มีตัวกันเลย
- หลังสั่งหยุดสำเร็จ state กลับเป็น `idle` และล้าง `queuedOrder` ทันที (หน้าจอขึ้น "พร้อมสแกน") แต่รหัสที่รอคิวยังถูกเก็บไว้ในตัวแปร แล้วรอ `await onClipSaved(video)` ซึ่งเรียก IPC 4 ครั้ง ก่อนจะส่งเข้า `submitScan` แบบสลับเริ่ม/หยุด

**ฉากความเสียหาย (ยืนยันด้วยสคริปต์ — ภาคผนวก A ฉาก 1, 3, 4):**
- **ฉาก 1:** สแกน `ORD-1` เพื่อจบคลิป แล้วเครื่องสแกนยิงเบิ้ล → ผล `start:ORD-1 stop:ORD-1 start:ORD-1`: ระบบอัดคลิปใหม่ของ `ORD-1` ต่อทันที เมื่อสแกน `ORD-2` (กล่องถัดไป) ก็แค่หยุดคลิปซ้ำนี้ ส่วน `ORD-2` ไม่ถูกอัดเลย
- **ฉาก 3:** ระหว่างที่การ refresh รายการยังไม่เสร็จ พนักงานเห็น "พร้อมสแกน" จึงสแกน `ORD-2` ใหม่ → รหัสในคิวที่มาถึงทีหลัง **หยุด** `ORD-2` (`start:ORD-2 stop:ORD-2`)
- **ฉาก 4:** ถ้าสแกน `ORD-3` ในช่วงเดียวกันนั้น `ORD-3` จะถูกหยุดแทน และ `ORD-2` ไม่ได้เริ่ม

**ข้อเสนอ:**
- เก็บ `lastStopCode`/`lastStopAt` และไม่รับรหัสเดียวกับที่เพิ่งสั่งจบภายในช่วง debounce ทั้งในเฟส `stopping` และ `idle`
- คงเฟสไว้ (แสดง `queuedOrder`) จนกว่าจะส่งคำสั่งเริ่มของออเดอร์ในคิวแล้ว
- เริ่มออเดอร์ในคิว **ก่อน** refresh รายการ โดยไม่ต้อง await
- ส่งรหัสในคิวผ่านเส้นทาง "เริ่มอย่างเดียว" ไม่ใช่ตัวสลับเริ่ม/หยุด
- เพิ่มปุ่ม "ยกเลิกออเดอร์ที่รอ"

**ความมั่นใจ:** ยืนยันด้วยสคริปต์ที่ขับ state machine ตัวจริง

#### R5 — ข้ามการตรวจจับการแก้ไข record/audit log ได้โดยแก้ไฟล์ SQLite ตรง ๆ

**ไฟล์:** [`db.rs#L971-L983`](../src-tauri/src/db.rs#L971-L983), [`db.rs#L987-L1037`](../src-tauri/src/db.rs#L987-L1037), [`integrity.rs#L152-L159`](../src-tauri/src/integrity.rs#L152-L159), [`commands.rs#L645-L664`](../src-tauri/src/commands.rs#L645-L664), [`recordingStatus.js#L22-L23`](../src/lib/recordingStatus.js#L22-L23)

**ปัญหา:**
- `if record.record_mac.trim().is_empty() { return RecordSignature::Unsigned; }`
- key id เป็นข้อความในแถวที่ผู้แก้เลือกเองได้ ถ้าไม่ตรงกุญแจปัจจุบันจะคืน `OtherKey` → `Unverifiable`
- การส่งออกบล็อกเฉพาะ `== RecordSignature::Invalid` และข้ามการตรวจ hash เมื่อ `rec.sha256` ว่าง
- UI แสดง `unsigned` เป็น ok ("คลิปรุ่นเก่าที่บันทึกก่อนมีระบบลงนามข้อมูล") และแสดง `unverifiable` เป็นแค่คำเตือน
- audit chain มีช่องเดียวกัน: แก้หรือลบรายการ k แล้วเขียนรายการ k..ท้ายใหม่ด้วย MAC ที่อ้าง key id อื่น → ผลเป็น `valid: true` พร้อมข้อความ "N รายการลงนามด้วยกุญแจเดิม"

**ฉากความเสียหาย:** ผู้ที่เข้าถึงไฟล์ `.db` ได้ เปิดด้วย DB Browser แก้ `order_code` หรือ `sha256` แล้วตั้ง `record_mac = ''` → การตรวจแสดง "คลิปรุ่นเก่า" และส่งออกได้ตามปกติ โดยไม่ต้องเข้าถึงกุญแจ DPAPI เลย ข้อรับประกันของ `S31` จึงยังไม่จริง

**ข้อเสนอ:**
- บันทึก "จุดเริ่มลงนาม" (id สูงสุดของคลิปรุ่นเก่าตอน migrate) และรายการ key id ที่เคยใช้ลงใน audit entry ที่ลงนามแล้ว
- แถวที่ไม่มี MAC หลังจุดนั้น หรือมี key id ที่ไม่รู้จัก ให้ถือเป็น `Invalid`
- ใน `verify_audit_chain` ยอมให้ key id เปลี่ยนเฉพาะที่รายการ `key_rotated` และรายการสุดท้ายต้องลงนามด้วยกุญแจปัจจุบัน
- ระยะยาว: anchor นอกเครื่องร่วมกับ `L4`

**ความมั่นใจ:** ยืนยันจากโค้ด

#### R6 — หยุดอัดแล้วหมดเวลารอ → ผลการบันทึกถูกทิ้ง คลิปกลับมาพร้อมเลขออเดอร์ที่ถูกตัดทอนและไม่มีผู้แพ็ก/สถานี

**ไฟล์:** [`recorder.rs#L1734`](../src-tauri/src/recorder.rs#L1734), [`recorder.rs#L354-L362`](../src-tauri/src/recorder.rs#L354-L362), [`db.rs#L1180-L1198`](../src-tauri/src/db.rs#L1180-L1198), [`config.rs#L809-L828`](../src-tauri/src/config.rs#L809-L828)

**ปัญหา:**
- `stop_recording` รอผลด้วย `recv_timeout` 60 วินาที แต่ capture thread ยังทำ Finalize, rename และ hash ต่อจนเสร็จ แล้ว `let _ = reply.send(res);` ทิ้งผลไปเงียบ ๆ เพราะไม่มีใครรอแล้ว
- กรณีหมดเวลาตอนปิดโปรแกรม หรือ hash/`persist_completed` ล้มเหลว ก็ทิ้งผลแบบเดียวกัน
- คลิปจะกลับเข้าฐานข้อมูลผ่าน reconcile ตอนเปิดโปรแกรมครั้งถัดไปเท่านั้น (สถานีมักเปิดค้างหลายวัน) และ reconcile สร้างเลขออเดอร์กลับจากชื่อไฟล์ที่ผ่าน `safe_order` แล้ว:
  - เหลือเฉพาะ `[A-Za-z0-9._-]` และไม่เกิน 48 ตัวอักษร
  - ออเดอร์ที่เป็นภาษาไทยทั้งหมดกลายเป็น `"order"`
  - `operator`/`station` เป็นค่าว่าง

**ฉากความเสียหาย:** สแกน `SO#12/7` อัดคลิป 4K ยาวลง HDD แล้วการจบคลิปหมดเวลา → หลังรีสตาร์ท คลิปถูกบันทึกเป็น `SO-12-7` และค้นหาด้วยเลขออเดอร์จริงไม่เจอ

**ข้อเสนอ:**
- ถ้า `reply.send` ล้มเหลว ให้ capture thread บันทึกผลเองผ่านเส้นทางเดียวกับ auto-stop
- เขียนไฟล์ sidecar ขนาดเล็ก (order, operator, station, เวลาเริ่ม) คู่กับ temp ตั้งแต่ `begin_sink_writer` และให้ reconcile ใช้ข้อมูลจาก sidecar ก่อนชื่อไฟล์
- ย้ายการ hash ออกจาก capture thread (`R12`) เพื่อลดโอกาสหมดเวลา

**ความมั่นใจ:** ยืนยันจากโค้ด (เกิดได้ไม่บ่อย)

---

### 🟠 Medium

#### R7 — สแกนรหัสใหม่ระหว่างอัด: คลิปเดิมหยุด แต่รหัสใหม่ถูกทิ้งโดยไม่มีข้อความ

**ไฟล์:** [`scanMachine.js#L193-L199`](../src/lib/scanMachine.js#L193-L199), [`scanMachine.js#L128-L131`](../src/lib/scanMachine.js#L128-L131)

- **ฉากความเสียหาย:** พนักงานลืมสแกนจบ `ORD-1` แล้วสแกน `ORD-2` เพื่อเริ่มกล่องใหม่ → `ORD-1` หยุด แต่ `ORD-2` ไม่เริ่ม และไม่มีข้อความแจ้ง (ภาคผนวก A ฉาก 2) การแพ็ก `ORD-2` จึงไม่ถูกอัด ซึ่งขัดกับเป้าหมายของ `S36`
- **ข้อเสนอ:** เข้าคิว `ORD-2` ให้เริ่มหลังบันทึกเสร็จ (มีกลไกคิวอยู่แล้ว) หรืออย่างน้อยแสดง "หยุด ORD-1 แล้ว — สแกน ORD-2 อีกครั้งเพื่อเริ่ม" — **ต้องให้เจ้าของโปรเจกต์เลือกพฤติกรรม**

#### R8 — ผลของ `get_runtime_info` ที่มาช้าทับสถานะการอัดที่ใหม่กว่า

**ไฟล์:** [`scanMachine.js#L93-L111`](../src/lib/scanMachine.js#L93-L111), [`App.jsx#L231-L237`](../src/App.jsx#L231-L237), [`App.jsx#L380-L393`](../src/App.jsx#L380-L393)

- **ปัญหา:** `refreshRuntimeInfo` (เรียกจาก event `videos-imported` / `recording-auto-stopped`) นำ `activeRecording` ไปใช้โดยไม่ตรวจลำดับ ขณะที่ backend ถ่ายภาพสถานะก่อนทำ I/O ดิสก์แล้วค่อยตอบ
- **ฉากความเสียหาย:**
  - คำตอบ `null` ที่มาถึงหลังการเริ่มอัดครั้งใหม่ ทำให้ UI กลับเป็น idle ทั้งที่ backend ยังอัดอยู่ การสแกนจบจึงกลายเป็นการสั่งเริ่ม ซึ่ง backend ปฏิเสธ ทำให้คลิปอัดเลยไปถึงกล่องถัดไป (ภาคผนวก A ฉาก 5)
  - คำตอบที่มาระหว่าง `stopping` ทำให้ UI กลับไปเป็น `recording`
- **ข้อเสนอ:** เพิ่มตัวนับ phase/epoch ใน controller และไม่ใช้ `activeRecording` จากคำขอที่ส่งก่อนการเปลี่ยนเฟสล่าสุด

#### R9 — แป้นพิมพ์ภาษาไทยหรือ CapsLock ทำให้รหัสที่สแกนผิดเพี้ยนโดยไม่มีการตรวจจับ

**ไฟล์:** [`App.jsx#L675-L680`](../src/App.jsx#L675-L680), [`scanMachine.js#L177`](../src/lib/scanMachine.js#L177)

- **ปัญหา:** เครื่องสแกนแบบ keyboard-wedge พิมพ์ผ่าน layout ที่เปิดอยู่ ถ้าเครื่องค้างที่ภาษาไทย (Kedmanee) `ORD-123` จะเข้ามาเป็นอักษรไทย และ backend รับข้อความใดก็ได้ที่ไม่ใช่ control char
- **ฉากความเสียหาย:** คลิปถูกบันทึก ลงนาม และฝังข้อความในภาพด้วยเลขที่ค้นหาไม่เจอ เกิดได้บ่อยเพราะพนักงานสลับภาษาไทยเพื่อพิมพ์ชื่อผู้แพ็กอยู่แล้ว
- **ข้อเสนอ:** ปฏิเสธหรือเตือนเมื่อรหัสมีอักษรในช่วง U+0E00–U+0E7F หรือแปลงปุ่ม Kedmanee กลับเป็น QWERTY อัตโนมัติ (ต้องเลือก) เรื่องนี้แยกจากรายการสแกนเนอร์หลุดโฟกัส/Raw Input ที่ยกเว้นไว้
- **ความมั่นใจ:** ต้องทดสอบด้วยมือ

#### R10 — การเลือกโหมดกล้อง USB เลือก 5 fps แทน 30 fps และให้ความละเอียดสำคัญกว่า fps เสมอ

**ไฟล์:** [`recorder.rs#L80-L92`](../src-tauri/src/recorder.rs#L80-L92)

- **ปัญหา:** คีย์จัดลำดับคือ `(exact_res, area_diff, fps_above, fps_diff)`
  - โหมดที่ fps ต่ำกว่าเป้าชนะโหมดที่ fps สูงกว่าเป้าเสมอ ไม่ว่าจะต่ำกว่าแค่ไหน
  - ความละเอียดที่ตรงพอดีชนะทุกอย่าง
- **ฉากความเสียหาย:**
  - ตั้ง 15 หรือ 24 fps กับเว็บแคมทั่วไปที่มี MJPG 1080p@30 และ YUY2 1080p@5 → ได้ 5 fps
  - ขอ 1080p กับกล้องที่ 1080p ได้แค่ 5 fps → ได้ 1080p@5 แทน 720p@30
- **ข้อเสนอ:**
  - เลือก fps ที่น้อยที่สุดที่ ≥ เป้า ถ้าไม่มีให้เลือกตัวที่สูงที่สุดที่ต่ำกว่าเป้า
  - กำหนด fps ขั้นต่ำที่รับได้ (เช่น 15) ไว้ก่อนเงื่อนไขความละเอียดตรง
  - เพิ่ม test ของฉากนี้

#### R11 — กล้องที่รายงาน fps แบบเศษส่วน (30000/1001) ถูกปัดเป็น 29 แล้วเปิดโหมดผิด

**ไฟล์:** [`recorder.rs#L965-L972`](../src-tauri/src/recorder.rs#L965-L972), [`recorder.rs#L994-L997`](../src-tauri/src/recorder.rs#L994-L997), [`recorder.rs#L1068-L1085`](../src-tauri/src/recorder.rs#L1068-L1085)

- **ปัญหา:** `(num / den)` ปัด 29.97 เป็น `29` แล้วขอ `29/1` ซึ่ง source reader แปลง frame rate ไม่ได้ `SetCurrentMediaType` จึงน่าจะล้มเหลว แล้ว fallback ไปขอแค่ RGB32 และได้โหมดเริ่มต้นของอุปกรณ์ (มักเป็น 640×480)
- **ใครโดน:** HDMI capture dongle มักรายงาน 30000/1001 หรือ 60000/1001
- **ข้อเสนอ:** คัดลอก attribute ทั้งหมดจาก native type แล้วเปลี่ยนเฉพาะ subtype เป็น RGB32 หรือใช้ `MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING`
- **ความมั่นใจ:** ต้องทดสอบบน Windows

#### R12 — การคำนวณ SHA-256 ของทั้งคลิปทำบน capture thread

**ไฟล์:** [`recorder.rs#L1364`](../src-tauri/src/recorder.rs#L1364) (เรียกจาก L1617, L1732, L1737)

- **ปัญหา:**
  - ระหว่าง stop / auto-stop / shutdown ลูปจับภาพหยุดทำงานจนกว่าจะ hash เสร็จ ภาพ preview จึงค้าง ไม่มีการอ่านเฟรม และคำสั่งอื่นต้องเข้าคิวรอ
  - คลิป 4K ยาว 60 นาที (~5.4 GB) บน HDD ใช้เวลาหลายสิบวินาที ซึ่งดันเข้าใกล้ timeout 60 วินาที (`R6`) และกินเวลาตอน Windows ปิดเครื่อง (`R13`)
  - คำสั่งที่ผู้เรียกเลิกรอแล้วยังถูกทำทีหลัง เช่น `start_recording` ที่หมดเวลา 20 วินาทีอาจเริ่มอัดจริง ทั้งที่ UI เข้าใจว่าล้มเหลว
- **ข้อเสนอ:**
  - ตอบกลับทันทีหลัง Finalize + rename แล้วให้ฝั่งผู้เรียก hash ใน blocking task
  - ใส่ deadline ให้แต่ละคำสั่ง และข้าม `StartRecording` ที่หมดอายุแล้ว

#### R13 — การปิดเครื่อง/Sign out อาจไม่รอให้บันทึกไฟล์เสร็จ (ต่อจาก `S37`)

**ไฟล์:** [`recorder.rs#L647-L671`](../src-tauri/src/recorder.rs#L647-L671), [`lib.rs#L293-L307`](../src-tauri/src/lib.rs#L293-L307)

- **ปัญหา:**
  - `tao` 0.38 ไม่จัดการ `WM_QUERYENDSESSION` (มีคอมเมนต์ในซอร์สของ `tao` ระบุไว้) ค่าตอบเริ่มต้นของ Windows คือ "ยอม" ดังนั้น `ShutdownBlockReasonCreate` อย่างเดียวอาจกันไม่อยู่
  - เวลารอ 30 วินาทีตอนออกจากโปรแกรมรวมเวลา hash ไว้ด้วย Windows จึงอาจ kill process ก่อนบันทึกเสร็จ
- **ข้อเสนอ:**
  - subclass หน้าต่างหลักให้ตอบ "ไม่" ต่อ `WM_QUERYENDSESSION` ระหว่างอัด/บันทึกไฟล์
  - ตอบคำสั่ง Shutdown ก่อน hash (`R12`)
  - ทดสอบ "Shut down anyway" และ Sign out บนเครื่องจริง
- **ความมั่นใจ:** ต้องทดสอบบน Windows

#### R14 — ภาระประมวลผลต่อเฟรมสูงที่ 1080p60 / 4K

**ไฟล์:** [`recorder.rs#L1050-L1052`](../src-tauri/src/recorder.rs#L1050-L1052), [`recorder.rs#L1246`](../src-tauri/src/recorder.rs#L1246), [`recorder.rs#L899`](../src-tauri/src/recorder.rs#L899), [`recorder.rs#L1464-L1484`](../src-tauri/src/recorder.rs#L1464-L1484)

- **กล้อง USB:** ทุกขั้นทำต่อกันบน capture thread เดียว
  - decode MJPEG และแปลง YUV → RGB32 ด้วยซอฟต์แวร์ (ไม่ได้ผูก D3D device)
  - วาด overlay
  - ย่อภาพและเข้ารหัส JPEG สำหรับ preview ทุก 66 ms
  - sink writer แปลง RGB32 → NV12 ด้วยซอฟต์แวร์ก่อนเข้า encoder
- **CCTV:** แต่ละเฟรมถูกจองและคัดลอก 2 ครั้ง (clone แม้ช่องรับเต็มและเฟรมถูกทิ้ง) ที่ 4K คือ ~33 MB ต่อครั้ง หรือราว 2 GB/s ที่ 30 fps
- **ข้อเสนอ:**
  - นำ buffer กลับมาใช้ซ้ำผ่าน channel คืน และ clone เฉพาะเมื่อช่องรับยังมีที่
  - พิจารณา NV12 ตลอดสาย (วาด overlay บน luma plane) หรือ D3D11 + advanced video processing
  - วัดบนเครื่องจริง (เป็นรายการทดสอบที่เปิดอยู่แล้วใน `TODO.md`)

#### R15 — การปักหมุดถูกแข่งเวลา (race) ได้ และเชื่อแถว audit โดยไม่ตรวจ MAC

**ไฟล์:** [`retention.rs#L104-L116`](../src-tauri/src/retention.rs#L104-L116), [`retention.rs#L173-L187`](../src-tauri/src/retention.rs#L173-L187), [`db.rs#L158-L170`](../src-tauri/src/db.rs#L158-L170), [`db.rs#L933-L947`](../src-tauri/src/db.rs#L933-L947)

- **ปัญหา:**
  - ลำดับการทำงานคือ ตรวจ pin → ลบไฟล์ → ค่อยตรวจ `pinned` อีกครั้งใน `delete_video_row` และค่า `false` ที่คืนมาถูกละเลย (`report.removed += 1` ทุกกรณี)
  - `is_pinned_in_audit_tx` ใช้แถว pin/unpin ล่าสุดโดยไม่ตรวจ MAC
- **ฉากความเสียหาย:**
  - ผู้ใช้ปักหมุดคลิปอายุวันที่ 30 ระหว่างที่ retention ทำงาน → ไฟล์หายไป แต่แถวยังขึ้นว่าปักหมุด และไม่มี log
  - ผู้แก้ไฟล์ DB เพิ่มแถว `unpin` ปลอมแล้วตั้ง `pinned=0` → retention ลบคลิปภายใต้ `retention_delete` ที่ดูปกติ
- **ข้อเสนอ:**
  - ทำเครื่องหมาย "กำลังลบ" ใน Immediate transaction ก่อนลบไฟล์ และให้ `set_pinned` ปฏิเสธแถวในสถานะนั้น
  - เขียน log เมื่อการลบแถวคืน `false`
  - ตรวจ MAC ของแถว pin และถ้าตรวจไม่ได้ให้ถือว่าปักหมุดอยู่

#### R16 — กุญแจลงนามถูกหมุนใหม่เมื่ออ่านไม่สำเร็จด้วยเหตุใดก็ตาม และไฟล์กุญแจที่หายถูกสร้างใหม่เงียบ ๆ

**ไฟล์:** [`integrity.rs#L79-L135`](../src-tauri/src/integrity.rs#L79-L135), [`lib.rs#L155-L164`](../src-tauri/src/lib.rs#L155-L164)

- **ปัญหา:**
  - `load_or_rotate` ย้ายไฟล์กุญแจออกเมื่อเจอ error ใดก็ได้ รวมถึง sharing violation ชั่วคราวจาก antivirus และไม่เคยลองอ่านกุญแจที่ย้ายออกไป (`*.unreadable-*`) อีก
  - ไฟล์กุญแจหาย (NotFound) → สร้างใหม่โดยไม่มีรายการ `key_rotated` ใน audit log
- **ฉากความเสียหาย:** Defender ล็อก `record-key.bin` ตอนบูต → record และ audit เดิมทั้งหมดกลายเป็น "ตรวจไม่ได้" ถาวร ซึ่งยังช่วยเปิดช่อง `R5` ด้วย
- **ข้อเสนอ:**
  - retry การอ่าน และหมุนกุญแจเฉพาะเมื่อ DPAPI ล้มเหลวแน่นอนหรือความยาวกุญแจผิด
  - เก็บ keyring ของกุญแจเก่าไว้ใช้ตรวจ
  - บันทึก `key_rotated` พร้อม key id เก่า/ใหม่

#### R17 — การตั้งค่ามีผลในหน่วยความจำแม้บันทึก `config.json` ล้มเหลว

**ไฟล์:** [`commands.rs#L861-L868`](../src-tauri/src/commands.rs#L861-L868) (`set_video_dir`), [`commands.rs#L1002-L1011`](../src-tauri/src/commands.rs#L1002-L1011) (`set_recording_policy`) และ setter อื่นที่ L897-L908, L950-L957

- **ปัญหา:** คำสั่งเหล่านี้แก้ `cfg` ก่อนแล้วค่อยเรียก `cfg.save()?` ถ้าบันทึกล้มเหลว config ที่ใช้ร่วมกันยังเก็บค่าใหม่ไว้
- **ฉากความเสียหาย:**
  - ลด retention เป็น 3 วันแล้วบันทึกล้มเหลว → UI แสดง error แต่ retention รอบถัดไปยังลบคลิปที่เก่ากว่า 3 วัน
  - `set_video_dir` ล้มเหลวตอนบันทึก → คลิปถูกอัดลงโฟลเดอร์ใหม่ แต่หลังรีสตาร์ทโปรแกรมกลับไปใช้โฟลเดอร์เดิม
- **ข้อเสนอ:** แก้บนสำเนา บันทึกให้สำเร็จก่อน แล้วค่อยแทนที่ config ที่ใช้ร่วมกัน

#### R18 — ไฟล์ตัวติดตั้งถูกสลับได้ระหว่างตรวจ hash กับตอนรันแบบ elevated (TOCTOU)

**ไฟล์:** [`updater.rs#L659-L724`](../src-tauri/src/updater.rs#L659-L724), [`uninstall.rs#L365-L378`](../src-tauri/src/uninstall.rs#L365-L378)

- **ปัญหา:** ไฟล์ถูก hash ผ่าน path แล้วปิด handle จากนั้น rename และรันผ่าน path อีกครั้ง โดยอยู่ใน `%LOCALAPPDATA%\...\updates` ซึ่งผู้ใช้เขียนได้
- **ฉากโจมตี:** process ของผู้ใช้เดียวกัน (medium integrity) สลับไฟล์หลังตรวจเสร็จ แล้วไฟล์ที่สลับเข้ามาได้รันแบบ elevated
- **ข้อเสนอ:** เปิด handle เดียวแบบ `FILE_SHARE_READ` แล้ว hash ผ่าน handle นั้นและถือไว้จนรันเสร็จ หรือคัดลอกไปไว้ในโฟลเดอร์ที่เขียนได้เฉพาะ admin (`R1` ที่ตรวจ Authenticode ทันทีก่อนรันจะช่วยลดความเสี่ยงนี้ด้วย)

#### R19 — timeout รวม 300 วินาทีครอบเวลาดาวน์โหลดทั้งไฟล์

**ไฟล์:** [`updater.rs#L400-L406`](../src-tauri/src/updater.rs#L400-L406), [`updater.rs#L533`](../src-tauri/src/updater.rs#L533)

- **ปัญหา:** `reqwest` `.timeout()` เป็น deadline ของทั้งคำขอจนอ่าน body เสร็จ
- **ผลกระทบ:** ตัวติดตั้ง ~50 MB ต้องใช้ความเร็วต่อเนื่อง ≥ ~1.4 Mbps การอัปเดตจึงล้มเหลวบน Wi-Fi คลังสินค้าที่สัญญาณอ่อน
- **ข้อเสนอ:** ใช้ `read_timeout` (ต่อช่วงที่ไม่มีข้อมูลเข้า) ร่วมกับ `connect_timeout`

#### R20 — Environment `windows-signing` ไม่มีการป้องกัน และ `docs/05` แนะนำให้ใส่เป็น repository secret

**ไฟล์:** การตั้งค่า Environment บน GitHub, [`docs/05-self-signed-code-signing.md#L32-L37`](05-self-signed-code-signing.md), [`build-windows.yml#L3-L4`](../.github/workflows/build-windows.yml#L3-L4) (สั่งรันด้วยมือจาก branch ใดก็ได้)

- **ผลกระทบ:** secret ที่ใส่ตาม `docs/05` workflow ใดก็อ่านได้จากทุก branch ตัวกั้นด้วย Environment ตาม `S21`/`S32` จึงไม่มีผลจริง ข้อนี้จะเริ่มมีผลเมื่อใส่ secret
- **ข้อเสนอ:**
  - ใส่ secret เป็น environment secret
  - ตั้ง Required reviewers และจำกัด Environment ให้รันเฉพาะ tag `v*`
  - แก้ `docs/05` ให้ตรงกัน

#### R21 — กุญแจเซ็นโค้ดถูกโหลดค้างไว้ระหว่างที่เครื่องมือที่ดาวน์โหลดมาทำงาน

**ไฟล์:** [`build-windows.yml#L179-L203`](../.github/workflows/build-windows.yml#L179-L203)

- **ปัญหา:** ใบรับรองถูก import ก่อน `npx tauri bundle` ซึ่งดาวน์โหลด NSIS, `nsis_tauri_utils`, WebView2 bootstrapper และ WiX ระหว่างที่กุญแจยังใช้ได้
- **ผลกระทบ:** ถ้าเครื่องมือใดถูก compromise จะเซ็นอะไรก็ได้ด้วยใบรับรองที่ `docs/05` ให้ติดตั้งเป็น trusted root ทุกสถานี ซึ่งลบล้างเหตุผลของการแยก job ตาม `S2`
- **ข้อเสนอ:** เรียงขั้นตอนใหม่ดังนี้
  1. เซ็นแอปและ FFmpeg
  2. ลบกุญแจออก
  3. bundle
  4. import กุญแจกลับมาแล้วเซ็นเฉพาะตัวติดตั้ง

  และดาวน์โหลด NSIS/WiX ล่วงหน้าพร้อมตรวจ hash ที่ pin ไว้

#### R22 — ภาระตาม license ของ FFmpeg (LGPL) และ third-party ทำได้ไม่ครบ

**ไฟล์:** [`resources/ffmpeg/README.txt#L13-L15`](../src-tauri/resources/ffmpeg/README.txt), [`build-windows.yml#L97-L99`](../.github/workflows/build-windows.yml#L97-L99), [`tauri.conf.json#L29-L31`](../src-tauri/tauri.conf.json#L29-L31), [`LICENSE.rtf`](../src-tauri/LICENSE.rtf), [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md), [`LicenseModal.jsx`](../src/components/LicenseModal.jsx)

- **ปัญหา:**
  - README ของ FFmpeg ชี้แค่ git ต้นทาง ส่วน release mirror มีแค่ zip ไบนารี ไม่มีซอร์สหรือ written offer จากที่เดียวกัน (LGPL-2.1 §4/§6)
  - DLL ของ BtbN รวม library อื่นที่ไม่มี notice
  - `LICENSE.txt` ถูกคัดลอกเฉพาะเมื่อมีอยู่ ทั้งที่ README.txt บอกว่ามีเสมอ
  - ตัวติดตั้ง bundle เฉพาะโฟลเดอร์ FFmpeg: `THIRD_PARTY_NOTICES.md` ที่ `LICENSE.rtf` อ้างถึงไม่ได้ถูกแจกไปด้วย และหน้า License ในแอปแสดงเฉพาะ LICENSE ของโปรเจกต์
  - MIT/BSD-3/Apache-2.0/Unicode-3.0 กำหนดให้แนบข้อความ license ไปกับไบนารี และ `jpeg-encoder` (IJG) กำหนดให้มีข้อความ "based in part on the work of the Independent JPEG Group"
- **ข้อเสนอ:**
  - แนบซอร์ส FFmpeg (commit `8524289d26`) และสคริปต์ build ของ BtbN ไว้ใน release mirror
  - สร้างข้อความ license ฉบับเต็มใน CI (เช่น `cargo-about` + เครื่องมือฝั่ง npm) แล้ว bundle และแสดงในหน้า License
  - ให้ CI fail เมื่อไม่มี `LICENSE.txt`
- **ความมั่นใจ:** การตีความทางกฎหมายเป็นระดับ Plausible ส่วนรายการ `THIRD_PARTY_NOTICES.md` ตรงกับ `Cargo.lock` ครบ 321 รายการ

#### R23 — ไม่เคยทดสอบบน Windows จริง และ release ถูก publish ทันที

**ไฟล์:** [`TODO.md`](../TODO.md) (รายการทดสอบ Windows ที่เปิดอยู่ตั้งแต่ 2026-11-27), [`ci.yml`](../.github/workflows/ci.yml), [`build-windows.yml#L283-L288`](../.github/workflows/build-windows.yml#L283-L288)

- **ปัญหา:**
  - CI รันแค่ unit test + clippy ส่วน NSIS hooks, MSI และการ build แอปเต็มทำเฉพาะตอนติด tag
  - ไม่มี smoke test ติดตั้ง / อัปเกรด / ถอนการติดตั้ง
  - release ขึ้นเป็น Latest ทันที และตัวอัปเดตเช็กตอนเปิดโปรแกรม ทุก build ที่ยังไม่ได้ทดสอบจึงไปถึงสถานี
- **ข้อเสนอ:**
  - ใน CI: ติดตั้ง `.exe`/`.msi` แบบ silent, เปิดแอปสั้น ๆ, ถอนการติดตั้ง และทดสอบอัปเกรดจาก release ก่อนหน้า
  - เพิ่ม `tauri build --no-bundle` ใน PR
  - สร้าง release เป็น draft แล้ว publish ด้วยมือหลังทดสอบบนสถานีจริง (ดูแผน Phase 2)

#### R24 — ช่องว่างของชุดทดสอบ

- **Frontend:**
  - `scanMachine.test.js` ยังไม่ครอบคลุม `handleAutoStopped`, stop ล้มเหลวทั้ง 2 แบบ, คิวตอนกล้องไม่พร้อม, รหัสใหม่ระหว่างอัด, รหัสเดิมระหว่าง `stopping` และ sync ข้อมูลเก่า
  - ตรรกะใน `App.jsx` (`loadSettings`, keydown redirect, คิวคำสั่งกล้อง, migrate work URL) ทดสอบไม่ได้ และไม่มี component test
- **Rust:**
  - ยังไม่มี test ของ `cleanup_for_low_disk` (ฉีดค่าพื้นที่ว่างไม่ได้), reconcile ที่ต้องปฏิเสธไฟล์ไม่ใช่คลิป, เส้นทาง `OtherKey`/`Unverifiable`, migration schema v1, `AppConfig::save` (ผูกกับโฟลเดอร์ config จริง) และ setter ตอนบันทึกล้มเหลว
  - โค้ดเฉพาะ Windows (ffmpeg args, monotonic timestamp, preview encoder, state machine คำสั่ง) ไม่มี test เลย
  - ตัวอัปเดต: ยังไม่มี test ของ download/redirect policy, ขอบเขตของ `parse_range` และการตรวจเวอร์ชันให้ตรงกันระหว่าง tag / `Cargo.toml` / `tauri.conf.json`
- **ข้อเสนอ:**
  - นำฉากในภาคผนวก A มาเป็น regression test
  - แยกตรรกะที่ไม่ผูกกับ Windows ออกจาก `cfg(windows)` เพื่อให้ test บน macOS/Linux ได้
  - ฉีดค่าพื้นที่ว่างและ path ของ config ผ่าน trait/parameter

---

### 🟡 Low

| รหัส | เรื่อง | ไฟล์หลัก | สรุปปัญหา · ข้อเสนอ |
|---|---|---|---|
| `R25` | `config.json` อ่านไม่สำเร็จชั่วคราว → ใช้ค่าเริ่มต้นทั้งหมด | [`config.rs#L95-L190`](../src-tauri/src/config.rs#L95-L190) | error ตอนอ่าน/stat ถูกจัดการแบบเดียวกับ JSON เสีย ทำให้ตำแหน่ง DB เปลี่ยน ประวัติคลิปดูเหมือนหาย และการแก้ตั้งค่าครั้งแรกเขียนทับไฟล์จริง · retry การอ่าน ถ้ายังล้มเหลวให้ห้าม `save()` และแจ้งผู้ใช้ |
| `R26` | ประสิทธิภาพ audit log และงาน DB บน async worker | [`db.rs#L158-L170`](../src-tauri/src/db.rs#L158-L170), [`db.rs#L987-L1037`](../src-tauri/src/db.rs#L987-L1037), [`commands.rs#L462`](../src-tauri/src/commands.rs#L462) | ไม่มี index `audit_log(video_id)` จึงสแกนทั้งตารางทุกครั้งที่ตรวจ pin; log โตไม่จำกัด; `verify_audit_chain`/`video_calendar` ถือ lock ของ connection เดียวตลอด; `persist_completed` และคำสั่งบางตัว (L576/L644/L718/L732) ทำงานบล็อกบน async worker (`S28` ยังไม่ครบ) · เพิ่ม index, ใช้ read-only connection แยก, ห่อด้วย `run_blocking` |
| `R27` | path ยาวขึ้นจากโครงสร้างโฟลเดอร์ใหม่ | [`config.rs#L845-L858`](../src-tauri/src/config.rs#L845-L858), [`recorder.rs#L1174-L1201`](../src-tauri/src/recorder.rs#L1174-L1201) | temp path = โฟลเดอร์ + ~119 ตัวอักษร (เพิ่มจากเดิม 17) แต่ MF รับ path ปกติที่จำกัด 260 ตัวอักษร: โฟลเดอร์ที่ยาวเกิน ~145 ตัวอักษรจะล้มเหลวตอนเริ่มอัด · จำกัดความยาวใน `validate_video_dir` หรือใช้ `\\?\` |
| `R28` | แถวผูกกับ `base_dir` เดิมตลอดไป | [`commands.rs#L169`](../src-tauri/src/commands.rs#L169), [`retention.rs#L111`](../src-tauri/src/retention.rs#L111) | คัดลอกคลิปไปไดรฟ์ใหม่แล้วลบโฟลเดอร์เดิม → เล่น/ส่งออกไม่ได้ และ retention ได้ `Failed` แล้วเลื่อนไปเรื่อย ๆ · ถ้าไม่พบไฟล์ใน base เดิม ให้ลองหาใน `video_dir` ปัจจุบันพร้อมตรวจ containment |
| `R29` | path `Unsafe` → ลบแถวแต่ไฟล์ยังอยู่ | [`retention.rs#L124-L130`](../src-tauri/src/retention.rs#L124-L130) | `canonicalize` ล้มเหลวครั้งเดียวก็ทำให้ order/operator/ลายเซ็น/hash หายไป แต่ไฟล์ยังอยู่ · คงแถวไว้และติดธง |
| `R30` | คลิปที่กู้คืนไม่ถูก hash/audit และไม่ถูกนำเข้า | [`retention.rs#L137`](../src-tauri/src/retention.rs#L137), [`retention.rs#L311`](../src-tauri/src/retention.rs#L311), [`recorder.rs#L1345-L1355`](../src-tauri/src/recorder.rs#L1345-L1355) | ไฟล์ที่ Finalize สำเร็จแต่ rename ไม่ได้ (AV ล็อก > 2 วินาที) ถูกย้ายไป `recovered/*.partial.mp4` ซึ่งชื่อสื่อผิดว่าไฟล์ไม่ครบ และ reconcile ไม่นำเข้า · retry rename เบื้องหลัง, นำเข้าโดยใช้ sidecar (`R6`), เขียน audit `recovered`/delete |
| `R31` | capture thread panic → คลิปเสียและ engine ตาย | [`recorder.rs#L222-L256`](../src-tauri/src/recorder.rs#L222-L256) | sink writer ถูกปล่อยโดยไม่ Finalize (MP4 ไม่มี moov), thread ไม่ถูกเริ่มใหม่, ข้อความบอกให้กดเชื่อมต่อใหม่ซึ่งไม่ได้ผล และ shutdown-block ไม่ถูกล้าง · Finalize แบบ best-effort ตอน drop, restart thread, ล้าง block reason |
| `R32` | stride เปลี่ยนกลางสตรีมไม่ถูกส่งต่อ | [`recorder.rs#L1846-L1853`](../src-tauri/src/recorder.rs#L1846-L1853), [`recorder.rs#L1979-L1987`](../src-tauri/src/recorder.rs#L1979-L1987) | stride เก็บไว้ 2 ที่ ถ้าเครื่องหมายกลับด้าน คลิปปัจจุบันและคลิปต่อ ๆ ไปจะกลับหัวหรือภาพเพี้ยน · เก็บ field เดียว และถ้าเปลี่ยนระหว่างอัดให้ auto-stop |
| `R33` | อัปเดต/ถอนการติดตั้งตัดคลิปที่กำลังบันทึก และยกเลิก UAC แล้วสถานีค้างครึ่งทาง | [`commands.rs#L1128-L1172`](../src-tauri/src/commands.rs#L1128-L1172), [`commands.rs#L1343-L1366`](../src-tauri/src/commands.rs#L1343-L1366) | `start_recording` ไม่ดู `update_in_progress`, รอ shutdown แค่ 800 ms + บังคับออกหลัง 1.5 วินาที, ไม่สน `stop_camera` ที่ล้มเหลว; ปิดกล้องและ `work-site` ก่อนรันตัวติดตั้ง ถ้ายกเลิก UAC แล้ว preview และ EFLOW ค้างโดย UI ไม่รู้ · เพิ่มธง "กำลังปิด" ใน engine และ teardown หลังรันตัวติดตั้งสำเร็จเท่านั้น |
| `R34` | CCTV: ไม่มี watchdog เฟรม / ข้อความ error หาย | [`recorder.rs#L882`](../src-tauri/src/recorder.rs#L882), [`recorder.rs#L930-L935`](../src-tauri/src/recorder.rs#L930-L935), [`recorder.rs#L1923-L1967`](../src-tauri/src/recorder.rs#L1923-L1967) | สตรีมค้างแต่ ffmpeg ยังอยู่ → อัดภาพนิ่งโดยไม่เตือน; คลิป 0 เฟรมขึ้นเป็น "ปิดไฟล์ MP4 ไม่สำเร็จ"; อ่าน stderr ก่อน thread เก็บเสร็จ และเก็บ 4 KB แรกแทน 4 KB ท้าย · ไม่มีเฟรม N วินาที = disconnect, join ก่อนอ่าน, เก็บ tail |
| `R35` | ไม่บันทึกตัวชี้วัดคุณภาพหลักฐาน | [`commands.rs#L221-L244`](../src-tauri/src/commands.rs#L221-L244), [`recorder.rs#L626`](../src-tauri/src/recorder.rs#L626) | จำนวนเฟรมที่ encoder ปฏิเสธ และจำนวนเฟรมที่ไม่ได้ฝัง overlay ไม่ถูกเก็บ คลิปที่เฟรมหายจึงดูเหมือนคลิปปกติ; `recording-warning` ถูกล้างตอนหยุดและไม่ผูกกับคลิป · เก็บเป็น field ใน record และรวมใน HMAC |
| `R36` | รายการย่อยของ recorder | [`recorder.rs#L1486-L1495`](../src-tauri/src/recorder.rs#L1486-L1495), [`recorder.rs#L1104`](../src-tauri/src/recorder.rs#L1104), [`recorder.rs#L674`](../src-tauri/src/recorder.rs#L674), [`recorder.rs#L1031-L1055`](../src-tauri/src/recorder.rs#L1031-L1055), [`commands.rs#L358-L363`](../src-tauri/src/commands.rs#L358-L363) | timestamp ย้อนหลังถูกดันต่อกันทีละ tick (นาฬิกา overlay ค้าง); `config.fps.max(30)` เปลี่ยน 15 เป็น 30; buffer device id ขนาดตายตัว 512; ไม่ shutdown media source เมื่อ error กลางทาง; ขนาดภาพ CCTV เลขคี่ผ่าน validation; auto-reconnect อาจเปิดกล้องตัวอื่น (เช่นกล้องในตัวที่หันหาพนักงาน) · แก้ทีละจุด |
| `R37` | อัปเดตแบบ MSI ไม่เปิดโปรแกรมกลับ/อาจรีบูต และ fallback ข้ามชนิดตัวติดตั้ง | [`updater.rs#L338-L350`](../src-tauri/src/updater.rs#L338-L350), [`updater.rs#L702`](../src-tauri/src/updater.rs#L702) | `msiexec /passive` ไม่มี `/norestart` และไม่เปิดแอปกลับ แต่ข้อความบอกว่า "รีสตาร์ทอัตโนมัติ"; ถ้า release ไม่มีชนิดที่ติดตั้งอยู่ จะใช้อีกชนิด → ติดตั้งซ้ำ 2 ชุด · เพิ่ม flag/แก้ข้อความ และปฏิเสธการข้ามชนิด |
| `R38` | ถอนการติดตั้งแบบ "ลบตั้งค่า" ไม่ลบ token อัปเดต | [`hooks.nsh#L51-L55`](../src-tauri/nsis/hooks.nsh#L51-L55) | `data\update-token.bin` และ `data\updates` (สูงสุด 512 MB) ยังอยู่ · ลบทั้งสองอย่าง แต่คง DB และ `record-key.bin` |
| `R39` | `POSTINSTALL` โหมด per-machine ใช้ context ผิด | [`hooks.nsh#L13-L18`](../src-tauri/nsis/hooks.nsh#L13-L18), [`tauri.conf.json`](../src-tauri/tauri.conf.json) (`installMode: both`) | MultiUser ตั้ง context เป็น all-users ทำให้ `$APPDATA`/`$LOCALAPPDATA` ชี้ไป ProgramData: ตรวจการติดตั้งครั้งแรกผิด และเสนอโฟลเดอร์วิดีโอที่ผู้ใช้ทุกคนอ่านได้ · `SetShellVarContext current` ก่อนตรวจ |
| `R40` | log และ single-instance | [`logging.rs#L51-L66`](../src-tauri/src/logging.rs#L51-L66), [`lib.rs#L59-L69`](../src-tauri/src/lib.rs#L59-L69), [`lib.rs#L145-L147`](../src-tauri/src/lib.rs#L145-L147) | rename ล้มเหลวแล้ว truncate log ทิ้ง ~5 MB; ตั้ง log ก่อนตรวจ single-instance (instance ที่สองหมุน log ของตัวแรก); `FindWindowW` ด้วย title อาจเจอหน้าต่าง Explorer; `SW_RESTORE` ทำให้หน้าต่างที่ maximize อยู่ย่อลง; mutex ของ instance ที่ elevated → access denied แล้วเปิดตัวที่สองได้ · แก้ลำดับและตรวจ window class |
| `R41` | Windows path/โปรแกรมระบบ | [`commands.rs#L551-L553`](../src-tauri/src/commands.rs#L551-L553), [`commands.rs#L657-L715`](../src-tauri/src/commands.rs#L657-L715), [`uninstall.rs#L340-L348`](../src-tauri/src/uninstall.rs#L340-L348) | ตัด `\\?\` จาก `\\?\UNC\...` เหลือ `UNC\...` ทำให้เปิด Explorer บน mapped drive ไม่ได้; export hash กับ copy แยก 2 รอบ; ใช้ path `msiexec` จาก `%SystemRoot%` · ใช้ `dunce`, hash ระหว่าง copy, `GetSystemDirectoryW` |
| `R42` | ช่องเล็ก ๆ ของตัวอัปเดต | [`updater.rs#L455`](../src-tauri/src/updater.rs#L455), [`updater.rs#L549`](../src-tauri/src/updater.rs#L549) | อ่าน `bytes()`/`json()` แบบไม่จำกัดขนาด; ข้อความ error แสดง URL CDN ที่มีลายเซ็น; รายชื่อโฮสต์ redirect ตายตัว (ถ้า GitHub เปลี่ยน CDN การอัปเดตจะพังถาวร); CI ไม่ตรวจว่าเวอร์ชันใน tag / `Cargo.toml` / `tauri.conf.json` ตรงกัน · จำกัดขนาด, `without_url()`, เพิ่ม check ใน CI |
| `R43` | ตัวตั้งเวลา auto-reconnect ยกเลิกความพยายามที่ยังไม่จบ | [`App.jsx#L509-L517`](../src/App.jsx#L509-L517) | ถ้าเปิดกล้องนานกว่า 5 วินาที รอบถัดไปจะปิดกล้องที่เพิ่งเปิด · ไม่ตั้งเวลาใหม่ระหว่าง `reconnecting` |
| `R44` | re-render ทั้งแอปและ IPC ต่อเฟรม | [`App.jsx#L527-L531`](../src/App.jsx#L527-L531), [`BrowserPanel.jsx#L45-L59`](../src/components/BrowserPanel.jsx#L45-L59) | `setElapsed` ทุก 500 ms render App ทั้งหมด (รวมทุกแถวของ HistoryView); scroll listener ส่ง `sync_work_webview` ทุก animation frame แม้ซ่อนอยู่ · แยก `<Elapsed>` และข้ามเมื่อค่าไม่เปลี่ยน |
| `R45` | error ใช้ช่องเดียวร่วมกันจนข้อความหาย | [`App.jsx#L420`](../src/App.jsx#L420), [`scanMachine.js#L144`](../src/lib/scanMachine.js#L144) | "กล้องยังไม่พร้อม" ทับ error จริงของกล้อง; reconnect ล้างข้อความ "กรุณาสแกนอีกครั้ง" · แยกช่องกล้อง/สแกน/คำเตือนคลิป |
| `R46` | หน้าประวัติใช้ข้อความค้นหาที่พิมพ์แต่ยังไม่กดค้นหา | [`App.jsx#L143-L145`](../src/App.jsx#L143-L145), [`App.jsx#L589-L595`](../src/App.jsx#L589-L595) | "โหลดเพิ่มเติม" อาจต่อผลจากตัวกรองอื่น; คำขอไม่มีลำดับ · เก็บ query ที่ใช้จริงแยก + request id |
| `R47` | เงื่อนไข "กำลังทำงาน" ไม่ตรงกัน / เลือก CCTV ตอนยังไม่มี URL | [`SettingsView.jsx#L94-L98`](../src/components/SettingsView.jsx#L94-L98), [`SettingsView.jsx#L533`](../src/components/SettingsView.jsx#L533), [`AppMaintenanceSettings.jsx#L47`](../src/components/AppMaintenanceSettings.jsx#L47) | ไม่นับ `starting`; เลือก CCTV ที่ยังไม่มี URL หยุดกล้อง USB แต่ไม่บันทึก แล้ว UI เด้งกลับ · ใช้ `phase !== 'idle'` ทุกที่ และอย่าเปลี่ยน source จนกว่าจะบันทึก URL |
| `R48` | การเข้าถึง (accessibility) | [`styles.css#L1461-L1494`](../src/styles.css#L1461-L1494), [`CapturePanel.jsx#L73-L79`](../src/components/CapturePanel.jsx#L73-L79), [`LicenseModal.jsx`](../src/components/LicenseModal.jsx), [`HistoryView.jsx#L193`](../src/components/HistoryView.jsx#L193) | ตัวอักษรขาวบน accent ในธีมมืด ~1.8:1, `--text-3` ~3.4:1; live region มีตัวจับเวลา (screen reader อ่านทุกวินาที); modal ไม่มี focus trap; radiogroup ไม่รองรับลูกศร; `role="grid"` ไม่มี row/gridcell |
| `R49` | วันที่/ข้อความภาษาไทยไม่สม่ำเสมอ | [`format.js#L24-L30`](../src/lib/format.js#L24-L30), [`calendarBrowser.js#L30`](../src/lib/calendarBrowser.js#L30), [`StatusBar.jsx#L63-L66`](../src/components/StatusBar.jsx#L63-L66) | ตารางใช้ พ.ศ. 2 หลัก ("4/12/69") แต่ปฏิทิน/โฟลเดอร์ใช้ ค.ศ.; StatusBar เขียน "All rights reserved" ขัดกับ MIT; ป้าย "License" เป็นภาษาอังกฤษ · เลือกรูปแบบเดียว |
| `R50` | ช่องโหว่ reload / เปิดโปรแกรมล้มเหลวเงียบ / สถานะอัดมองยาก | [`App.jsx#L319-L323`](../src/App.jsx#L319-L323), [`App.jsx#L268-L272`](../src/App.jsx#L268-L272), [`styles.css#L1140-L1168`](../src/styles.css#L1140-L1168) | คลิกขวาบนข้อความ `.selectable` อาจเปิดเมนู WebView2 ที่มี Refresh; `get_runtime_info` ล้มเหลวตอนเปิดโปรแกรมแล้วไม่มีข้อความและไม่ retry; สถานะพร้อม/กำลังอัดแสดงด้วยป้าย 12px ในแผงข้าง มองจากระยะไกลยาก · ปิด context menu/accelerator ฝั่ง backend, retry + แจ้ง, เพิ่มแถบสถานะใหญ่ |
| `R51` | CI: `--locked` และ `cargo-audit` | [`ci.yml#L56-L65`](../.github/workflows/ci.yml#L56-L65), [`build-windows.yml#L54-L63`](../.github/workflows/build-windows.yml#L54-L63), [`src-tauri/audit.toml`](../src-tauri/audit.toml) | clippy และ `tauri build` ไม่ใช้ `--locked` (lockfile ที่ไม่ตรงถูกแก้เงียบ ๆ); `cargo-audit` ไม่ pin เวอร์ชัน; `cargo audit` อ่านแค่ `.cargo/audit.toml` ไฟล์นี้จึงไม่ถูกใช้ (ทุกวันนี้ตรงกันโดยบังเอิญ); ไม่ deny `unsound`/`yanked` |
| `R52` | การป้องกัน repo และความสามารถในการ build ซ้ำ | การตั้งค่า GitHub, [`build-windows.yml#L285`](../.github/workflows/build-windows.yml#L285) | tag/release แก้ทับได้ (`--clobber`, v1.0.12 เคยย้าย tag); ไม่มี branch protection/ruleset; ยังมี secret `TAURI_SIGNING_PRIVATE_KEY` ของตัวอัปเดตเดิมค้างอยู่; action รุ่น Node 20; ไม่ pin เวอร์ชัน Rust/Node, WebView2 bootstrapper เป็นลิงก์ลอย; ไม่มี `concurrency`/`timeout-minutes` |
| `R53` | เอกสารและกระบวนการไม่ตรงกับความจริง | [`RULES.md#L19`](../RULES.md), [`README.md`](../README.md), [`WORKLOG.md`](../WORKLOG.md), [`TODO.md`](../TODO.md), [`AGENTS.md#L33`](../AGENTS.md), [`docs/02-architecture.md`](02-architecture.md), [`docs/03-api.md`](03-api.md), [`docs/04-windows-rust-port-plan.md`](04-windows-rust-port-plan.md) | RULES กำหนดแค่ `npm test` ทั้งที่ต้องมี `cargo test`/clippy/audit; README L83 และ `docs/05` มีคำสั่งที่ยังไม่เคยรัน (ขัด RULES L37); WORKLOG 6 รายการล่าสุดผิดรูปแบบ `## [YYYY-MM-DD] ใคร \| …` และ 4 รายการของ v1.0.14 ไม่มีหลักฐานผลรัน; L575 มีลิงก์ `file:///Users/...`; `S44b` ยังไม่ติ๊ก; TODO ไม่มีรายการของตัวอัปเดต/โครงสร้างโฟลเดอร์ใหม่; ตัวอย่างใน `docs/03`, `AGENTS.md`, `docs/02` ยังเป็น `YYYY/MM/DD`; `docs/04` ยังบอกว่าไม่มี FFmpeg; README บอกว่า CI รันทุก push แต่จริง ๆ รันเฉพาะ `main`/PR |
| `R54` | dependency | [`Cargo.toml`](../src-tauri/Cargo.toml), [`package.json`](../package.json), [`integrity.rs#L19`](../src-tauri/src/integrity.rs#L19) | `axum` 0.7 (ล่าสุด 0.8), `windows` 0.58 ซ้ำกับ 0.62 ของ Tauri (คอมไพล์นาน/ไบนารีใหญ่), `directories` 5; feature `unstable` ของ Tauri (child webview) เปลี่ยนได้ข้าม minor แต่ range `"2"` / `^2.13.0` ปล่อยให้ขึ้น minor เอง → pin `~2.13` ทั้ง 3 ตัว; HMAC เขียนเอง (มี test vector RFC 4231) พิจารณาใช้ crate `hmac` |

### ℹ️ Info

| รหัส | เรื่อง | สรุป |
|---|---|---|
| `R55` | ความเป็นส่วนตัวของ repo สาธารณะ | มี 34 commit ที่ใช้อีเมลส่วนตัวเป็นผู้เขียน (ควรใช้ noreply ต่อจากนี้); ค่าเริ่มต้น `cloudapp.eflowsys.com` เปิดเผยผู้ให้บริการระบบคลังสินค้า; เอกสารรีวิวสาธารณะบรรยายจุดอ่อน `S25`/`S26` ที่ยังเปิดอยู่ — **ต้องให้เจ้าของโปรเจกต์ตัดสินใจ** (สแกนทั้ง working tree และประวัติ git แล้ว ไม่พบ key/token/ใบรับรอง) |
| `R56` | ขนาดไฟล์และโค้ดที่ไม่ได้ใช้ | `recorder.rs` 2,114 บรรทัด, `db.rs` 1,709, `commands.rs` 1,399, `App.jsx` 933 (~35 `useState`; SettingsView รับ ~30 props); โค้ดที่ไม่ได้ใช้: `saveWorkUrl` (ตัวเขียน localStorage เดิม เสี่ยงทำให้ `S24` กลับมา), `isEflowUrl` (ใช้แค่ใน test), `Database::list_videos` (ใช้แค่ใน test), `LegacySidecar.sha256`; `map_video_row` อ่านเป็น `u32` → แถวที่ถูกแก้แถวเดียวทำให้ list/calendar ล่มทั้งหน้า; ไม่มี ESLint `react-hooks/exhaustive-deps` |
| `R57` | ตัวกรองวันที่ | `.earliest()?` คืน None ในช่วง DST gap แล้วตัวกรองถูกทิ้งเงียบ ๆ; ค่าที่ parse ไม่ได้ถูกละเลย; `LOWER()` ของ SQLite (ASCII) ไม่ตรงกับ `to_lowercase()` ของ Rust ([`db.rs#L134-L156`](../src-tauri/src/db.rs#L134-L156), [`db.rs#L686-L714`](../src-tauri/src/db.rs#L686-L714)) |
| `R58` | permission/โฟกัส | `core:default` ดึง permission ของ tray/menu/image/resources/path ที่ไม่ได้ใช้; `work-site` webview ไม่ได้ตั้ง `.focused(false)` จึงอาจแย่งโฟกัสตอนเปิดโปรแกรม (เกี่ยวกับรายการสแกนเนอร์หลุดโฟกัสที่ยกเว้นไว้ — แจ้งไว้เท่านั้น) |

### รายการเดิมที่ยังเปิดอยู่ (ไม่ใช่ข้อค้นพบใหม่)

- `S25`, `S26` (CCTV) และ `G9`, สแกนเนอร์หลุดโฟกัส/Raw Input — ⏸ ยกเว้นตามเจ้าของโปรเจกต์
  - ข้อสังเกต: รหัสผ่าน CCTV ยังปรากฏใน command line ของ `ffmpeg.exe` ซึ่งผู้ใช้อื่นในเครื่องดูได้
- รายการทดสอบบน Windows จริง: overlay, ติดตั้ง `.exe`/`.msi`, งานรอบ 5, `S37`, `S49` — รวมไว้ใน Phase 2
- `L4` auth & roles — เกี่ยวข้องโดยตรงกับ `R1` (ใครก็เปลี่ยน repo อัปเดตได้) และ `R5`/`R15` (การแก้ไฟล์ในเครื่อง)

---

## 5. สิ่งที่ทำได้ดีอยู่แล้ว

- **ความปลอดภัยของ WebView:**
  - CSP เข้มงวด (`style-src 'self'`) และไม่มี inline style / `eval` / `dangerouslySetInnerHTML` / URL ภายนอก
  - release notes แสดงเป็นข้อความธรรมดา
  - guard ของ navigation / new-window / permission / download อยู่ครบทั้ง `main` และ `work-site` โดย `work-site` ไม่มี IPC capability
- **รายชื่อคำสั่ง IPC ตรงกันทุกที่:** 24 คำสั่งใน `build.rs`, `generate_handler!`, `capabilities/default.json`, ไฟล์ `.toml` และ `docs/03-api.md`
- **Media server:** ตรวจ `Host`, เทียบ token แบบ constant-time, จำกัด MJPEG 4 ช่อง, หาไฟล์จาก DB พร้อมตรวจ containment และ clamp Range
- **การบันทึกไฟล์คลิปแบบปลอดภัยต่อหลักฐาน (`S27`):** rename retry, `recovered/` แทนการลบ, Finalize ตอน Shutdown/Exit และการจับคู่เริ่ม/ปิด COM/MF อยู่ครบ
- **Overlay:**
  - คืน DC/font/bitmap ทุกเส้นทาง และ index ไม่เกินขอบเขต
  - จัดการภาพ bottom-up สอดคล้องกันทั้ง overlay, preview และ writer
  - วาดบรรทัดเวลาใหม่วินาทีละครั้ง จึงกินแรงน้อย
- **โครงสร้างโฟลเดอร์ใหม่:**
  - ชื่อเดือนไม่ขึ้นกับ locale และเรียงตามวันที่ได้
  - `safe_order` ป้องกันชื่อไฟล์อันตราย และ ms + hex8 ป้องกันชื่อชน
  - containment ของ retention และการนำเข้าแบบเก่าไม่ได้รับผลกระทบ
- **ตัวอัปเดต (ส่วนพื้นฐาน):**
  - HTTPS-only และตรวจ allowlist ทุก redirect
  - `reqwest` ตัด `Authorization` เมื่อ redirect ข้ามโฮสต์
  - token เก็บด้วย DPAPI และไม่ถูกเขียนลง log
  - ไม่ยอม downgrade, จำกัดขนาด และลบ temp
  - บล็อกการอัปเดตระหว่างอัดทั้งก่อนและหลังดาวน์โหลด
- **CI:**
  - pin action ด้วย commit SHA ที่ตรงกับ tag จริง
  - สิทธิ์เริ่มต้น read-only
  - job build ไม่มี secret ของการเซ็น
  - ตรวจ hash ของ FFmpeg ก่อนแตกไฟล์
  - release ออกไม่ได้ถ้า test/clippy/audit ไม่ผ่าน
  - `SHA256SUMS.txt` คำนวณจากไฟล์ตัวติดตั้งสุดท้าย
- **การเก็บไฟล์ใน repo:** ไม่พบ secret, ใบรับรอง หรือสื่อจริงทั้งใน working tree และประวัติ git; `.gitignore` ครอบคลุม media/DB/config/FFmpeg; `WORKLOG.md` ไม่เคยถูกลบบรรทัดใน git history

---

## 6. แผนปรับปรุง

ขนาดงาน: S = ไม่เกินครึ่งวัน, M = 1–2 วัน, L = มากกว่านั้น · รายการ TODO ใหม่คือ `S50–S71` ใน [`TODO.md`](../TODO.md)

### Phase 0 — ด่วน (ก่อนออกเวอร์ชันถัดไป เป้าหมาย v1.0.15)

| TODO | งาน | ข้อค้นพบ | ขนาด | เกณฑ์ว่าเสร็จ |
|---|---|---|---|---|
| `S50` | ยืนยันผู้เผยแพร่ในตัวอัปเดต | `R1` | M–L | ทำครบทุกข้อต่อไปนี้: (1) ตรวจ `WinVerifyTrust` + thumbprint/ชื่อผู้เซ็นที่ฝังตอน build (หรือใช้ minisign) ก่อนรันทุกครั้ง (2) repo อัปเดตแก้จาก UI ไม่ได้ (3) CI fail เมื่อ build tag แต่ไม่มีใบรับรอง (4) release เป็น draft · มี test ว่าไฟล์ที่ไม่ได้เซ็นหรือเซ็นด้วยใบอื่นถูกปฏิเสธ |
| `S51` | จำกัด reconcile ให้นำเข้าเฉพาะไฟล์รูปแบบของโปรแกรม | `R2` | S | test: `Family/2019/trip.mp4`, `export.mp4` ที่ root และคลิปชื่อผิดรูปแบบไม่ถูกนำเข้า ส่วนคลิปทั้ง 2 layout ถูกนำเข้า |
| `S52` | ป้องกันการล้างคลิปตอนดิสก์ต่ำ | `R3` | S | ลบเฉพาะไดรฟ์เดียวกัน + อายุ ≥ N วัน + เพดานต่อรอบ + หยุดเมื่อพื้นที่ไม่เพิ่ม · ฉีดค่าพื้นที่ว่างใน test ได้ |
| `S53` | แก้ state machine การสแกน | `R4`, `R7`, `R8` | M | ฉาก 1–5 ในภาคผนวก A เป็น regression test ที่ผ่านทั้งหมด · พฤติกรรมเมื่อสแกนรหัสใหม่ระหว่างอัดเป็นไปตามที่เจ้าของโปรเจกต์เลือก |
| `S54` | ไม่ทิ้งผลการจบคลิป + sidecar ข้อมูลออเดอร์ | `R6` (และส่วนหนึ่งของ `R30`) | M | จำลอง reply channel ปิดก่อนส่งผลแล้วแถวยังถูกบันทึกครบ · reconcile ใช้ order/operator/station จาก sidecar |

**ทางเลือกชั่วคราวระหว่างทำ `S50`:** ซ่อนปุ่ม "อัปเดตเลย" (เหลือแค่แจ้งว่ามีเวอร์ชันใหม่ + ลิงก์หน้า release) จะปิดความเสี่ยงหลักของ `R1` ได้ภายในไม่กี่ชั่วโมง

### Phase 1 — ภายใน 1–2 สัปดาห์ (v1.0.16)

| TODO | งาน | ข้อค้นพบ | ขนาด |
|---|---|---|---|
| `S55` | เสริมความแข็งแรงของลายเซ็น record/audit: จุดเริ่มลงนาม, key id ที่ไม่รู้จัก = Invalid, `key_rotated` เท่านั้นที่เปลี่ยน key ได้, keyring กุญแจเก่า, หมุนกุญแจเฉพาะเมื่อล้มเหลวแน่นอน, ตรวจ MAC ของแถว pin, สถานะ "กำลังลบ" | `R5`, `R15`, `R16` | L |
| `S56` | ตรวจจับรหัสจากแป้นพิมพ์ไทย/CapsLock (ปฏิเสธหรือแปลงกลับ ตามที่เจ้าของเลือก) | `R9` | S |
| `S57` | เลือกโหมดกล้อง USB ใหม่ (ลำดับ fps, fps เศษส่วน, คัดลอก native type, stride field เดียว) | `R10`, `R11`, `R32` | M |
| `S58` | ย้าย hash ออกจาก capture thread, deadline ของคำสั่ง, จัดการ `WM_QUERYENDSESSION` | `R12`, `R13` | M |
| `S59` | อัปเดต config แบบ transaction + จัดการ error ตอนอ่าน `config.json` | `R17`, `R25` | S |
| `S60` | ความทนทานของตัวอัปเดต/ถอนการติดตั้ง (handle-held verify, `read_timeout`, ธง "กำลังปิด", teardown หลัง UAC สำเร็จ, flag ของ MSI, ห้ามข้ามชนิดตัวติดตั้ง, ลบ token ตอนถอน, จำกัดขนาดคำตอบ, ตรวจเวอร์ชันใน CI) | `R18`, `R19`, `R33`, `R37`, `R38`, `R42` | M |
| `S61` | เสริมขั้นตอนเซ็นโค้ดและ CI (environment secrets + reviewers + tag rule, เซ็นก่อน/หลัง bundle, pin NSIS/WiX, `--locked` ทุก step, pin `cargo-audit` + `.cargo/audit.toml` + `--deny unsound --deny yanked`, immutable releases, branch protection, ลบ secret เก่า) | `R20`, `R21`, `R51`, `R52` | M (บางข้อเจ้าของต้องตั้งค่าบน GitHub เอง) |

### Phase 2 — ทดสอบบน Windows จริง และ smoke test ใน CI

| TODO | งาน | ข้อค้นพบ | ขนาด |
|---|---|---|---|
| `S62` | smoke test ใน CI: ติดตั้ง `.exe`/`.msi` แบบ silent → เปิดแอป → ถอนการติดตั้ง → อัปเกรดจาก release ก่อนหน้า; `tauri build --no-bundle` ใน PR; publish release ด้วยมือหลังผ่านสถานีทดสอบ | `R23` | M |
| `S63` | ชุดทดสอบบนสถานีจริง (รวมรายการเดิมที่เปิดอยู่ + ของรอบนี้) — ดูรายการด้านล่าง | `R11`, `R13`, `R14`, `R39`, `R41`, `R37`, `R9` | M |

**รายการทดสอบบนสถานีจริง (`S63`):**
1. กล้อง USB อย่างน้อย 2 รุ่น + HDMI dongle (29.97/59.94): เลือก 15/24/30/60 fps แล้วตรวจ fps/ความละเอียดจริงในไฟล์ (`R10`, `R11`)
2. 1080p60 และ 4K30: CPU, fps ที่ตกหล่น, เวลา Finalize + hash ของคลิป 60 นาทีบน SSD/HDD (`R12`, `R14`, `S37`)
3. ระหว่างบันทึกไฟล์: Shut down / Sign out / "Shut down anyway" (`R13`)
4. ดึงสาย USB ระหว่างอัด, AV ล็อกไฟล์ตอน rename, ดิสก์ใกล้เต็ม (รายการรอบ 5)
5. เครื่องสแกนจริง: ยิงเบิ้ล, สแกนระหว่างบันทึกไฟล์, layout ภาษาไทยค้าง, CapsLock (`R4`, `R7`, `R9`)
6. ติดตั้งแบบ per-user และ per-machine, อัปเกรดผ่านตัวอัปเดตทั้ง NSIS/MSI, ยกเลิก UAC (`R33`, `R37`, `R39`)
7. โฟลเดอร์วิดีโอบน mapped drive / path ยาว / ชื่อไทย (`R27`, `R41`)
8. overlay ภาษาไทย, title bar ตามธีม, DPI 125–150%, `work-site` (รายการ `S49` เดิม)

### Phase 3 — ระยะกลาง (คุณภาพและความครบถ้วน)

| TODO | งาน | ข้อค้นพบ | ขนาด |
|---|---|---|---|
| `S64` | license: ซอร์ส FFmpeg + written offer ใน release mirror, bundle ข้อความ license ของ third-party ทั้งหมด + แสดงในหน้า License, ข้อความ IJG | `R22` | M |
| `S65` | งาน Low ของข้อมูลและ recorder | `R26–R31`, `R34–R36` | M |
| `S66` | งาน Low ของตัวติดตั้ง/OS (`SetShellVarContext`, log rotation, single-instance, UNC, export hash ระหว่าง copy, path `msiexec`) | `R39–R41` | S–M |
| `S67` | งาน Low ของหน้าจอ + accessibility (reconnect timer, re-render, ช่อง error, query ประวัติ, busy check, CCTV source, contrast/ARIA/focus trap, วันที่ไทย, context menu, แถบสถานะใหญ่) | `R43–R50` | M |
| `S68` | ทำเอกสาร/กระบวนการให้ตรงกับความจริง: RULES ให้รวม `cargo test`/clippy, ลบคำสั่งที่ยังไม่ทดสอบ, แก้รูปแบบ WORKLOG, ปิด `S44b`, เพิ่มรายการตัวอัปเดตใน TODO, อัปเดต `docs/02`–`04`, `AGENTS.md`, README | `R53` | S |

### Phase 4 — ระยะยาว (โครงสร้างและการบำรุงรักษา)

| TODO | งาน | ข้อค้นพบ | ขนาด |
|---|---|---|---|
| `S69` | refactor + โครงสร้างพื้นฐานของ test:<br>• แยก `App.jsx` เป็น hooks (`useCameraSession`, `useHistoryQuery`, `useUpdater`, `useBackendEvents`)<br>• แยก `recorder.rs` เป็น engine/usb/cctv/sink/preview และย้ายตรรกะล้วนออกจาก `cfg(windows)`<br>• แยก `commands.rs` ตามหมวด<br>• ESLint `react-hooks`<br>• component test<br>• ลบโค้ดที่ไม่ได้ใช้ | `R24`, `R56` | L |
| `S70` | อัปเกรด dependency: `axum` 0.8, `windows` 0.62 (ให้ตรงกับ Tauri), `directories` 6, pin Tauri `~2.13`, crate `hmac`, แผนย้ายจาก `chrono` เดิม | `R54` | M |
| `S71` | ตัดสินใจเรื่องความเป็นส่วนตัวของ repo สาธารณะ (อีเมล commit, โฮสต์เริ่มต้น, เอกสารรีวิว) | `R55` | S |
| (เดิม) `L4` | auth & roles — ช่วยปิด `R1` (ใครแก้ตั้งค่าอัปเดตได้) และลดผลกระทบของ `R5`/`R15` | — | L |

### การตัดสินใจที่ต้องได้จากเจ้าของโปรเจกต์

| # | เรื่อง | ทางเลือก | ผลต่อแผน |
|---|---|---|---|
| D1 | ใบรับรองเซ็นโค้ด | (ก) self-signed ตาม `docs/05` + pin thumbprint ในแอป (ข) ใบรับรอง OV/EV จริง (ค) Azure Trusted Signing | กำหนดวิธีของ `S50`/`S61` และว่าจะต้องติดตั้ง `.cer` บนทุกสถานีหรือไม่ |
| D2 | repo อัปเดต | (ก) ค่าคงที่ตอน build (ข) แก้ได้เฉพาะในไฟล์ (ค) ต้องเป็นผู้ดูแลหลังมี `L4` | `S50` |
| D3 | สแกนรหัสใหม่ระหว่างอัด | (ก) หยุดคลิปเดิมแล้วเริ่มรหัสใหม่อัตโนมัติ (ข) หยุดแล้วเตือนให้สแกนอีกครั้ง | `S53` |
| D4 | รหัสจากแป้นพิมพ์ไทย | (ก) ปฏิเสธพร้อมเตือน (ข) แปลง Kedmanee → QWERTY อัตโนมัติ | `S56` |
| D5 | อายุขั้นต่ำก่อนให้ล้างคลิปตอนดิสก์ต่ำ | เช่น 3 วัน / 7 วัน / ไม่ต่ำกว่าครึ่งหนึ่งของ `retentionDays` | `S52` |
| D6 | ขั้นตอนออก release | draft + publish ด้วยมือหลังทดสอบบนสถานีจริง หรือ publish อัตโนมัติแบบเดิม | `S50`, `S62` |
| D7 | ความเป็นส่วนตัวของ repo สาธารณะ | ตามรายการใน `R55` | `S71` |

---

## ภาคผนวก A — ฉากทดสอบการสแกนที่ยืนยันแล้ว

**วิธีทดสอบ:** สคริปต์ Node เรียก `createScanController` จาก `src/lib/scanMachine.js` ตัวจริง กับ IPC จำลองที่มีพฤติกรรมดังนี้
- backend มีคิวเดียว และปฏิเสธ `start_recording` ขณะกำลังอัด
- `stop_recording` ถูกหน่วงด้วย gate
- `onClipSaved` ปรับให้ช้าได้

ใช้นาฬิกาจำลอง (`now`) ผลลัพธ์ด้านล่างเป็นผลรันจริงในรอบนี้ ควรนำทุกฉากไปเป็น regression test ใน `scanMachine.test.js` (`S53`)

| ฉาก | ลำดับเหตุการณ์ | ผลที่ได้ (ลำดับ IPC / สถานะสุดท้าย) | ผลที่ควรเป็น |
|---|---|---|---|
| 1 | สแกน `ORD-1` → 60 วินาที → สแกน `ORD-1` (จบ) → 300 ms → `ORD-1` ซ้ำระหว่างบันทึกไฟล์ | `start:ORD-1 stop:ORD-1 start:ORD-1` · `recording ORD-1` | `start:ORD-1 stop:ORD-1` · `idle` + ข้อความ "สแกนซ้ำ" |
| 2 | สแกน `ORD-1` → 60 วินาที → สแกน `ORD-2` | `start:ORD-1 stop:ORD-1` · `idle`, notice ว่าง | ตาม D3: เริ่ม `ORD-2` หลังบันทึกเสร็จ หรือมีข้อความให้สแกนอีกครั้ง |
| 3 | จบ `ORD-1` แล้วสแกน `ORD-2` ระหว่างบันทึกไฟล์ (เข้าคิว) → ระหว่าง refresh รายการ (หน้าจอขึ้น "พร้อม", `queuedOrder` ว่าง) สแกน `ORD-2` อีกครั้ง → refresh เสร็จหลัง 2 วินาที | `start:ORD-1 stop:ORD-1 start:ORD-2 stop:ORD-2` · `idle`, backend ไม่ได้อัด | `ORD-2` ถูกเริ่มครั้งเดียวและยังอัดอยู่ |
| 4 | เหมือนฉาก 3 แต่สแกน `ORD-3` แทนในช่วง refresh | `start:ORD-1 stop:ORD-1 start:ORD-3 stop:ORD-3` · `idle` | `ORD-2` (ในคิว) เริ่มก่อน แล้วจัดการ `ORD-3` ตามกติกาเดียวกับฉาก 2 |
| 5 | คำตอบ `get_runtime_info` ที่ขอไว้ก่อนเริ่มอัด (`activeRecording: null`) มาถึงหลังเริ่ม `ORD-1` แล้ว | UI `idle` · backend ยังอัด `ORD-1` | ไม่ใช้คำตอบที่เก่ากว่าการเปลี่ยนเฟสล่าสุด |

---

*รายงานนี้จัดทำเพื่อการตรวจสอบและวางแผนเท่านั้น ไม่ได้แก้โค้ด ข้อค้นพบที่ระบุว่า "ต้องทดสอบบน Windows" ยังไม่ได้ทดสอบบนเครื่องและกล้องจริง ส่วนรายการที่เกี่ยวกับการตั้งค่า GitHub (`R20`, `R52`) ตรวจด้วย `gh` แบบอ่านอย่างเดียว ณ วันที่รีวิว*

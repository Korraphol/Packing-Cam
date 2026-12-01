# 11 — Bug & Code Review Round 6 (v1.0.12)

> วันที่รีวิว: 2026-12-01 · ขอบเขต: repo `Packing-Cam` ที่ commit `aa2b6a3` (v1.0.12 — หลังแก้รอบ 5 `S27–S34`, burn-in overlay และ `sha2` 0.11.3)
> วิธี: อ่านโค้ดทุกไฟล์ใน `src-tauri/src/`, `src/`, CI, NSIS hooks และ config; รัน `npm test` / `npm audit` / `npm run build` / `cargo test` / `cargo clippy`; และทดสอบสมมติฐานฝั่ง Frontend ด้วยการรัน bundle จริงใน Chrome แบบ headless (ส่งปุ่มแบบ trusted) กับ backend จำลอง
> สถานะ: **รายงานเพื่อการตรวจสอบเท่านั้น — รอบนี้ไม่ได้แก้โค้ด** งานแก้ไขถูกเพิ่มใน [`TODO.md`](../TODO.md) เป็น `S35–S45`
> รหัสข้อค้นพบรอบนี้ใช้ `B1–B19` (รอบก่อนใช้ `H/M/L/I`, `N`, `F`, `G`)

---

## 1. สรุปผู้บริหาร

- **งานรอบ 5 ยังอยู่ครบ** (`S27–S34`) ส่วน `S25`, `S26` ยังเปิดอยู่ตามที่เจ้าของโปรเจกต์ยกเว้นไว้ (CCTV)
- **พบบั๊กที่ทำซ้ำได้ 2 เรื่องในขั้นตอนสแกน** ซึ่งกระทบคลิปหลักฐานโดยตรง:
  - สแกนซ้ำเร็ว ๆ ตอนเริ่มอัด หรือหน้าจอหลักถูก reload ระหว่างอัด → หน้าจอกับ backend เข้าใจสถานะไม่ตรงกัน **จบคลิปไม่ได้และปิดโปรแกรมไม่ได้** จนกว่าจะครบเวลาสูงสุด 60 นาที (`B1`)
  - สแกนออเดอร์ถัดไปขณะคลิปก่อนหน้ายังบันทึกไฟล์ไม่เสร็จ หรือขณะกล้องยังไม่พร้อม → รหัสค้างในช่องสแกนและ **ต่อกับการสแกนครั้งถัดไป** คลิปจึงถูกอัดด้วยเลขออเดอร์ผิด เช่น `ORD-2ORD-2` ทั้งในชื่อไฟล์ ฐานข้อมูล และข้อความที่ฝังในภาพ (`B2`)
- **การออก release จะล้มเหลวราววันที่ 13 ธ.ค. 2026** เพราะ CI โหลด FFmpeg จาก autobuild รายวันของ BtbN ซึ่งเก็บไว้เพียง 14 build ล่าสุด (`B7`) — เรื่องนี้เคยถูกยกเว้นในฐานะงาน CCTV แต่กระทบการ build ทุกครั้ง
- ข้อค้นพบที่เหลือเป็นความทนทานบนเครื่องจริง (Finalize ไฟล์, เปิดโปรแกรมซ้อน, การเลือกรูปแบบภาพของกล้อง USB, ดิสก์เต็มก่อนครบ 30 วัน) ซึ่ง **ยังยืนยันไม่ได้จนกว่าจะทดสอบบน Windows 10/11 กับกล้องจริง**

| ระดับ | จำนวน | เรื่องหลักที่พบในรอบ 6 |
|---|---:|---|
| 🔴 Critical | 0 | — |
| 🔴 High | 2 (`B1`, `B2`) | สถานะการอัดของหน้าจอไม่ตรงกับ backend → จบคลิป/ปิดโปรแกรมไม่ได้; รหัสสแกนถูกกลืนแล้วต่อกันเป็นเลขออเดอร์ผิด |
| 🟠 Medium | 6 (`B3–B8`) | `MOOV_BEFORE_MDAT` ทำให้ Finalize ช้าและเสี่ยงตอนดิสก์ใกล้เต็ม/ปิดเครื่อง; ไม่กันเปิดโปรแกรมซ้อน; กล้อง USB ไม่มี fallback รูปแบบภาพ; ดิสก์เต็มก่อนครบอายุเก็บ; pipeline release เปราะ; กู้กล้องหลุดต้องไปกดในแท็บตั้งค่า |
| 🟡 Low | 11 (`B9–B19`) | ลำดับอัปเกรดของ NSIS; ป้ายสถานะ "กำลังบันทึกไฟล์" ไม่แสดง; race ตอนสลับกล้อง; `config.json` เสียแล้วรีเซ็ตเงียบ; บล็อกโฟลเดอร์ผิดบน Windows; ไม่มี panic hook; ขอบเขต HMAC; Range/preview; หน้าประวัติ; งานเก็บกวาด; ช่องว่างของชุดทดสอบ |

### Top 5 ที่ควรแก้ก่อนออกเวอร์ชันถัดไป

1. **B1** — กันสแกนซ้อนตอนเริ่มอัด, ให้ backend เป็นแหล่งความจริงของสถานะการอัด และให้ปุ่ม "จบคลิป" สั่งหยุดได้เสมอ
2. **B2** — ไม่ใช้ `disabled` ของปุ่ม "สแกน" เป็นตัวกั้นการ submit; ล้างช่องและแจ้งผู้ใช้ทุกครั้งที่การสแกนไม่ถูกนำไปใช้
3. **B7** — mirror ไฟล์ FFmpeg zip ที่ pin ไว้ก่อน 13 ธ.ค. 2026 และแก้ขั้นตอน audit ที่ล้มเพราะสิทธิ์ `checks: write`
4. **B3** — วัดเวลา Finalize บน Windows แล้วตัดสินใจถอด `MF_MPEG4SINK_MOOV_BEFORE_MDAT` + เพิ่มการกัน Windows ปิดเครื่องระหว่างบันทึกไฟล์
5. **B4** — single-instance guard + `BEGIN IMMEDIATE` สำหรับ `audit_log`

---

## 2. ขอบเขตและหลักฐานการตรวจสอบ

| การตรวจสอบ | ผลลัพธ์จริงที่รันในรอบนี้ (macOS, Node 26.13.1) |
|---|---|
| `npm ci --ignore-scripts` | ✅ ติดตั้งสำเร็จ |
| `npm test` | ✅ **11 passed, 0 failed** |
| `npm audit --audit-level=high` | ✅ **0 vulnerabilities** |
| `npm run build` | ✅ ผ่าน (`dist/assets/index-*.js` 261.77 kB) |
| `cargo test --manifest-path src-tauri/Cargo.toml --locked` | ✅ **44 passed, 0 failed** — เป็น build ฝั่ง macOS จึง **ไม่ได้คอมไพล์โค้ดเฉพาะ Windows** (`recorder.rs` ส่วน `platform`, `uninstall.rs`, GDI overlay) |
| `cargo clippy --locked --all-targets -- -D warnings` (macOS) | ✅ ผ่าน |
| `cargo xwin clippy --target x86_64-pc-windows-msvc` | ℹ️ **ไม่ได้รัน** ในรอบนี้ (ผลล่าสุดตาม `WORKLOG.md` 2026-12-01: ผ่าน) |
| รัน bundle จาก `npm run build` ใน Google Chrome headless ส่งปุ่มผ่าน CDP `Input.dispatchKeyEvent` (trusted) กับ `__TAURI_INTERNALS__` จำลองที่เลียนแบบ `handle_command` ใน `recorder.rs` (คิวเดียว, `StartRecording` ซ้ำถูกปฏิเสธ, `StartCamera` ถูกปฏิเสธขณะอัด) | ❌ **ฉาก A** สแกน `ORD-1` สองครั้งภายใน 400 ms: backend อัดอยู่, หน้าจอขึ้น `เริ่มบันทึกไม่สำเร็จ: กำลังอัดวิดีโออยู่แล้ว`; กดปุ่ม "จบคลิป" และสแกนอีกครั้ง → ส่ง `start_recording` ซ้ำทั้งสองครั้ง ไม่มี `stop_recording` ถูกส่งเลย · ❌ **ฉาก B** reload หน้าระหว่างอัด: หน้าจอกลับเป็น "พร้อมสแกน" + `เปิดกล้องไม่ได้: กรุณาจบคลิปก่อนเปลี่ยนกล้องหรือความละเอียด`, backend ยังอัดอยู่, การสแกนไม่ถูกส่งไป backend · ❌ **ฉาก C** สแกน `ORD-2` ระหว่างที่ `stop_recording` ใช้เวลา 2 วินาที แล้วสแกน `ORD-2` อีกครั้ง → backend ได้ `start_recording` ด้วย order `ORD-2ORD-2` |
| ตรวจการ submit ด้วย Enter บน dev server (`vite`) ด้วยปุ่ม trusted เดียวกัน | ฟอร์มค้นหา (ปุ่มเปิดอยู่) submit ตามปกติ · ฟอร์มสแกนที่ปุ่ม "สแกน" ถูก `disabled` **ไม่ submit** และค่าในช่องกลายเป็น `ORD-1ORD-2` |
| อ่าน template NSIS ที่ฝังใน `@tauri-apps/cli` 2.13.0 (`strings` จากไฟล์ `.node`) | ยืนยันลำดับใน `PageLeaveReinstall` / `Section Uninstall`: ตัวเลือกแรก "ถอนการติดตั้งก่อนติดตั้ง" ถูกเลือกไว้เป็นค่าเริ่มต้น และเรียก `uninstall.exe` เดิมโดยไม่มี `/S`, `/P` หรือ `/UPDATE` (ดู `B9`) |
| URL FFmpeg ใน CI + นโยบายเก็บไฟล์ของ BtbN (`README.md` ของ `BtbN/FFmpeg-Builds`) | URL ที่ pin ยังโหลดได้ (HTTP 200 ณ 2026-12-01) · README ระบุ "The last build of each month is kept for two years. The last 14 daily builds are kept." |
| ทดสอบบน Windows 10/11 กับกล้อง USB / เครื่องสแกนจริง | ℹ️ **ไม่ได้ทำ** — ข้อค้นพบที่ต้องยืนยันบน Windows ระบุไว้ในแต่ละหัวข้อ |

**ข้อจำกัดของหลักฐาน:** ฉาก A–C ใช้ Frontend จริงแต่ backend เป็นตัวจำลอง ระยะเวลา 400 ms / 2 วินาทีเป็นค่าที่ตั้งขึ้นเพื่อทดสอบ ไม่ใช่ค่าที่วัดจาก `IMFSinkWriter` จริง — โอกาสเกิดบนเครื่องจริงขึ้นกับเวลาที่ `start_recording` / `stop_recording` ใช้จริงบน Windows

---

## 3. ผลตรวจสอบยืนยันงานรอบ 5 (`S25–S34`)

| รายการ | สถานะ | หมายเหตุหลังตรวจโค้ดจริง |
|---|---|---|
| `S25` `-follow_redirects` → `-max_redirects` | ⏸ ยังเปิด (ยกเว้น: CCTV) | ยังเป็น `"-follow_redirects", "0"` ที่ [`recorder.rs#L673`](../src-tauri/src/recorder.rs#L673) |
| `S26` รหัสผ่าน CCTV | ⏸ ยังเปิด (ยกเว้น: CCTV) | `cctv_url` ยังอยู่ใน `config.json` และถูกส่งกลับใน `RuntimeInfo` |
| `S27` Evidence-safe finalize | ✅ ยังอยู่ | `rename_with_retry_for`, `recovered/*.incomplete.mp4` / `*.partial.mp4`, Finalize ตอน `Shutdown`, reconcile ตอนเปิดแอป — fragmented MP4 ยังไม่ได้ทำ (เกี่ยวกับ `B3`) |
| `S28` async + `spawn_blocking` | ✅ ยังอยู่ | เหลืองานบล็อกเล็กน้อยบน async worker (ดู `B18`) |
| `S29` ตรวจ `ReadSample` | ✅ ยังอยู่ | ตรวจได้เมื่อ `ReadSample` คืนค่า; กรณีค้างไม่คืนค่ายังไม่มี watchdog (ดู `B8`) |
| `S30` เพดานเวลา + เช็กดิสก์ | ✅ ยังอยู่ | ส่วนสแกนเนอร์หลุดโฟกัส ⏸ ยกเว้น |
| `S31` HMAC + audit chain | ✅ ยังอยู่ | ขอบเขตของ MAC และ transaction ดู `B4`, `B15` |
| `S32`–`S34` | ✅ ยังอยู่ | mirror FFmpeg zip ⏸ ยกเว้น — ควรทบทวนตาม `B7` |
| ทดสอบบน Windows จริง (หลายรายการใน `TODO.md`) | ⏳ ยังไม่ได้ทำ | เป็นเงื่อนไขของข้อค้นพบ `B3`, `B5`, `B8` |

---

## 4. ข้อค้นพบ

### 🔴 High

#### B1 — สถานะการอัดของหน้าจอกับ backend ไม่ตรงกัน → จบคลิปไม่ได้ ปิดโปรแกรมไม่ได้

**ไฟล์:** [`src/App.jsx#L385-L436`](../src/App.jsx#L385-L436), [`src/App.jsx#L897-L906`](../src/App.jsx#L897-L906), [`src-tauri/src/recorder.rs#L1437-L1441`](../src-tauri/src/recorder.rs#L1437-L1441), [`src-tauri/src/commands.rs#L39-L54`](../src-tauri/src/commands.rs#L39-L54), [`src-tauri/src/lib.rs#L121-L131`](../src-tauri/src/lib.rs#L121-L131)

**สถานะหลักฐาน:** ทำซ้ำได้ด้วย Frontend จริง + backend จำลอง (ฉาก A, B ใน §2) · ยังไม่ได้ทำซ้ำบน Windows

- เส้นทาง "เริ่มอัด" ของ `handleScan` ไม่ตั้ง `processingRef` (ตั้งเฉพาะเส้นทาง "จบคลิป") การสแกนครั้งที่ 2 ที่มาถึงก่อน `start_recording` ครั้งแรกตอบกลับ จึงส่ง `start_recording` ซ้ำ
- backend ตอบครั้งแรกสำเร็จ และปฏิเสธครั้งที่สองด้วย "กำลังอัดวิดีโออยู่แล้ว" → `catch` ตั้ง `recordingRef.current = false` ทั้งที่ backend กำลังอัดอยู่ ขณะที่ state `recording` ยังเป็น `true`
- หลังจากนั้นทั้งการสแกนและปุ่ม "จบคลิป" (ซึ่งเรียก `handleScan` เหมือนกัน) จะเข้าเส้นทาง "เริ่มอัด" และถูกปฏิเสธทุกครั้ง ไม่มีทางส่ง `stop_recording`
- `CloseRequested` ถูกกันไว้ขณะอัด ผู้ใช้จึงปิดหน้าต่างไม่ได้เช่นกัน ทางออกมีเพียงรอ `maxRecordingMinutes` (60 นาที) หรือ kill process ซึ่งทำให้ไฟล์ไม่ถูก Finalize
- อาการเดียวกันเกิดเมื่อ WebView หลักถูก reload ระหว่างอัด เพราะ `RuntimeInfo` ไม่มีสถานะการอัด หน้าจอจึงเริ่มใหม่เป็น "พร้อมสแกน", `start_camera` ถูกปฏิเสธ และการสแกนถูกกลืน (ดู `B2`) — **ต้องยืนยันบน Windows** ว่า F5 / Ctrl+R / เมนูคลิกขวา "Refresh" ของ WebView2 ใช้ได้ใน build release หรือไม่ (โค้ดไม่ได้ปิดไว้)

**ข้อเสนอแนะ:**
1. ตั้ง `processingRef.current = true` ตลอดช่วงรอ `start_recording` และไม่รีเซ็ต `recordingRef` ใน `catch` โดยไม่ตรวจสถานะจริง
2. เพิ่มสถานะการอัด (`order`, `startedAt`) ใน `get_runtime_info` หรือ command ใหม่ แล้วให้หน้าจอ sync ตอน mount และทุกครั้งที่ start/stop ล้มเหลว (ถ้าเพิ่ม command ต้องประกาศใน `build.rs`, `capabilities/default.json` และ `docs/03-api.md`)
3. ให้ปุ่ม "จบคลิป" เรียก `stop_recording` โดยตรง ไม่ผ่านตรรกะสลับสถานะของ `handleScan`
4. ปิดปุ่มลัด reload และเมนูคลิกขวาของ WebView หลัก (หลังยืนยันว่าเข้าถึงได้จริง)
5. ย้าย state machine การสแกนไปไว้ใน `src/lib/` พร้อม unit test (ดู `B19`)

#### B2 — รหัสสแกนถูกกลืนเมื่อปุ่ม "สแกน" ถูกปิด แล้วไปต่อกับการสแกนครั้งถัดไป → อัดด้วยเลขออเดอร์ผิด

**ไฟล์:** [`src/App.jsx#L879-L896`](../src/App.jsx#L879-L896), [`src/App.jsx#L412-L415`](../src/App.jsx#L412-L415)

**สถานะหลักฐาน:** ทำซ้ำได้ (ฉาก C และการตรวจ Enter ใน §2) · ยังไม่ได้ทำซ้ำใน WebView2 บน Windows (เป็น Chromium เช่นเดียวกับ Chrome ที่ใช้ทดสอบ)

- ปุ่ม submit ของฟอร์มสแกนเป็น `disabled={saving || !ready}` — เบราว์เซอร์ **ไม่ submit ฟอร์มด้วย Enter เมื่อปุ่ม submit เริ่มต้นถูกปิด** ดังนั้น `onSubmit` ไม่ถูกเรียก, ช่องไม่ถูกล้าง และไม่มีข้อความแจ้งใด ๆ
- เครื่องสแกนพิมพ์รหัสแล้วตามด้วย Enter: รหัสจึงค้างในช่อง การสแกนครั้งถัดไปพิมพ์ต่อท้าย และเมื่อปุ่มกลับมาเปิด Enter จะส่งรหัสที่ต่อกัน เช่น `ORD-2ORD-2` หรือ `ORD-1ORD-2`
- เกิดได้ 2 ช่วง: (ก) `saving` — พนักงานสแกนออเดอร์ถัดไปทันทีหลังสแกนจบคลิปก่อนหน้า ซึ่งช่วงนี้ยาวตามเวลา Finalize + SHA-256 ของทั้งไฟล์ (ดู `B3`) (ข) `!ready` — กล้องกำลังเปิดหรือเพิ่งหลุด
- ผล: เลขออเดอร์ผิดถูกใช้เป็นชื่อไฟล์, บันทึกลง SQLite (ลงนาม HMAC แล้ว) และ **ฝังลงในภาพทุกเฟรม** ค้นหาด้วยเลขออเดอร์จริงจะไม่พบคลิป
- ข้อความ "กล้องยังไม่พร้อม — รอสักครู่แล้วลองใหม่" ที่ L412–L415 จึงไม่มีทางแสดงจากการสแกน

**หมายเหตุขอบเขต:** หัวข้อที่เจ้าของยกเว้นไว้คือ `G6` ข้อ 2–3 (สแกนเนอร์หลุดโฟกัส / Raw Input) เรื่องนี้เป็นบั๊กตรรกะของฟอร์ม ไม่ใช่เรื่องโฟกัส จึงรายงานเป็นข้อใหม่ — ให้เจ้าของโปรเจกต์ตัดสินว่าจะรวมในข้อยกเว้นหรือไม่

**ข้อเสนอแนะ:**
1. ไม่ใช้ `disabled` กับปุ่ม submit เป็นตัวกั้น ให้ `onSubmit` ทำงานเสมอ ล้างช่องทุกครั้ง และแสดงข้อความชัดเจนเมื่อการสแกนไม่ถูกนำไปใช้ (กำลังบันทึกไฟล์ / กล้องยังไม่พร้อม)
2. พิจารณาเก็บการสแกน 1 รายการไว้รอระหว่าง `saving` แล้วเริ่มคลิปถัดไปอัตโนมัติเมื่อบันทึกเสร็จ
3. กันรหัสเดียวกันที่มาซ้ำภายในช่วงสั้น ๆ (เช่น 1–2 วินาที) เพื่อไม่ให้การยิงเบิ้ลจบคลิปทันที

### 🟠 Medium

#### B3 — `MF_MPEG4SINK_MOOV_BEFORE_MDAT` ทำให้การจบคลิปมีต้นทุนตามขนาดไฟล์ และไม่มีการกัน Windows ปิดเครื่องระหว่าง Finalize

**ไฟล์:** [`src-tauri/src/recorder.rs#L975`](../src-tauri/src/recorder.rs#L975), [`src-tauri/src/recorder.rs#L301`](../src-tauri/src/recorder.rs#L301), [`src-tauri/src/lib.rs#L26`](../src-tauri/src/lib.rs#L26), [`src-tauri/src/lib.rs#L190-L204`](../src-tauri/src/lib.rs#L190-L204)

**สถานะหลักฐาน:** อ่านโค้ด — **ต้องวัดบน Windows** (ตรงกับรายการทดสอบ "หน้าต่างไม่ค้างตอนจบคลิปยาว" ที่ค้างใน `TODO.md`)

- ตาราง `moov` รู้ขนาดได้เมื่อจบคลิปเท่านั้น การสั่งให้ `moov` อยู่ก่อน `mdat` จึงบังคับให้ MP4 sink ต้องจัดเรียงข้อมูลใหม่ตอน `Finalize` เวลาและพื้นที่ที่ใช้เพิ่มตามขนาดคลิป (1080p ที่ 5 Mbps ≈ 2.25 GB ต่อชั่วโมง)
- ผลต่อเนื่อง: (ก) ช่วง `saving` ยาวขึ้น ซึ่งขยายช่องโหว่ของ `B2` (ข) การจบคลิปอัตโนมัติเมื่อดิสก์เหลือ < 200 MB อาจเหลือพื้นที่ไม่พอให้ Finalize (ค) `EXIT_FINALIZE_TIMEOUT` 30 วินาทีและเวลาที่ Windows ให้ตอนปิดเครื่อง/Sign out อาจไม่พอสำหรับคลิปยาว และโค้ดไม่ได้เรียก `ShutdownBlockReasonCreate` / จัดการ `WM_QUERYENDSESSION`
- คลิปเล่นผ่าน media server ในเครื่องที่รองรับ Range อยู่แล้ว จึงไม่จำเป็นต้องมี `moov` อยู่ต้นไฟล์
- ไฟล์ยังไม่ใช่ fragmented MP4 (ค้างจาก `S27`): ถ้าไฟดับหรือ process ถูก kill ระหว่างอัด ไฟล์ `*.partial.mp4` จะไม่มี `moov` และเล่นไม่ได้

**ข้อเสนอแนะ:** วัดเวลา `Finalize` ของคลิป 10/30/60 นาทีทั้งแบบมีและไม่มี attribute นี้ → ถอด attribute ถ้าไม่มีเหตุจำเป็น, เพิ่ม `ShutdownBlockReasonCreate` ขณะอัด/บันทึกไฟล์, และประเมิน fragmented MP4 สำหรับกรณีไฟดับ

#### B4 — ไม่กันการเปิดโปรแกรมซ้อน (single instance)

**ไฟล์:** [`src-tauri/src/lib.rs#L66-L118`](../src-tauri/src/lib.rs#L66-L118), [`src-tauri/Cargo.toml`](../src-tauri/Cargo.toml), [`src-tauri/src/db.rs#L314-L351`](../src-tauri/src/db.rs#L314-L351), [`src-tauri/src/db.rs#L711-L721`](../src-tauri/src/db.rs#L711-L721)

**สถานะหลักฐาน:** อ่านโค้ด (ไม่มี mutex / `tauri-plugin-single-instance`)

- ดับเบิลคลิกไอคอนซ้ำจะได้ 2 process ที่ใช้ `config.json`, ฐานข้อมูล และโฟลเดอร์วิดีโอเดียวกัน: ตัวที่สองแย่งกล้อง, retention/reconcile รันพร้อมกัน, และ `AppConfig::save()` เขียนทับกัน
- `append_audit` อ่าน `entry_mac` ล่าสุดแล้วค่อย `INSERT` โดยไม่ได้ถือ write lock ตั้งแต่ต้น (`log_event` เป็น autocommit, ที่อื่นใช้ deferred transaction) สอง process จึงเขียนรายการที่มี `prev_mac` เดียวกันได้ → `verify_audit_log` รายงานว่า chain ขาด ทั้งที่ไม่มีใครแก้ข้อมูล

**ข้อเสนอแนะ:** เพิ่ม single-instance guard (เช่น `tauri-plugin-single-instance` หรือ named mutex) ที่ดึงหน้าต่างเดิมขึ้นมาแทน และใช้ `TransactionBehavior::Immediate` กับทุกเส้นทางที่เรียก `append_audit`

#### B5 — กล้อง USB: ไม่มี fallback เมื่อกล้องไม่รองรับความละเอียด/FPS ที่เลือก และ stride ไม่ถูกส่งต่อให้ตัวเขียนไฟล์

**ไฟล์:** [`src-tauri/src/recorder.rs#L844-L866`](../src-tauri/src/recorder.rs#L844-L866), [`src-tauri/src/recorder.rs#L872-L886`](../src-tauri/src/recorder.rs#L872-L886), [`src-tauri/src/recorder.rs#L1033-L1037`](../src-tauri/src/recorder.rs#L1033-L1037)

**สถานะหลักฐาน:** อ่านโค้ด — พฤติกรรมจริงขึ้นกับกล้องและไดรเวอร์ **ต้องยืนยันบน Windows**

- `open_usb_camera` ขอ RGB32 + ขนาดภาพ + FPS ครั้งเดียวผ่าน `SetCurrentMediaType` โดยไม่ไล่ดู `GetNativeMediaType` และไม่มีทางเลือกสำรอง ถ้ากล้องไม่มีโหมดที่ตรง (UI ให้เลือกได้ถึง 4K และ 60 fps) การเปิดกล้องล้มเหลวด้วยข้อความ "ตั้งค่ารูปแบบวิดีโอกล้องไม่สำเร็จ" โดยไม่บอกว่าควรเลือกค่าใด
- ถ้าขนาดจริงอยู่นอกช่วง 160–4096 × 120–2160 โค้ดแทนค่าเป็น 1280×720 เงียบ ๆ ซึ่งอาจไม่ตรงกับ buffer จริง
- input type ของ `IMFSinkWriter` ตั้ง `MF_MT_DEFAULT_STRIDE` เฉพาะ CCTV ส่วน USB ไม่ได้ส่ง stride ที่อ่านจาก reader ไปให้ จึงมีความเสี่ยงที่ภาพในไฟล์กลับหัวไม่ตรงกับ preview (ตรงกับรายการทดสอบ "ข้อความไม่กลับหัวในไฟล์ MP4" ที่ค้างใน `TODO.md`)

**ข้อเสนอแนะ:** ไล่ native media type แล้วเลือกโหมดที่ใกล้ที่สุด, fallback เป็นค่าเริ่มต้นของกล้องพร้อมแจ้งผู้ใช้, ปฏิเสธแทนการแทนค่าขนาดภาพ, และสร้าง input type ของ writer จาก media type จริงของ reader

#### B6 — ดิสก์เต็มได้ก่อนครบอายุเก็บ 30 วัน และตั้งค่าที่เกี่ยวข้องผ่าน UI ไม่ได้

**ไฟล์:** [`src-tauri/src/retention.rs#L62-L110`](../src-tauri/src/retention.rs#L62-L110), [`src-tauri/src/commands.rs#L375-L380`](../src-tauri/src/commands.rs#L375-L380), [`src-tauri/src/recorder.rs#L980-L988`](../src-tauri/src/recorder.rs#L980-L988)

**สถานะหลักฐาน:** อ่านโค้ด

- retention ลบตามอายุอย่างเดียว เมื่อพื้นที่เหลือ < 500 MB การเริ่มอัดจะถูกปฏิเสธจนกว่าจะมีคนลบไฟล์เอง และในแอปไม่มีปุ่มลบคลิป
- bitrate ตามโค้ดคือ 3 / 5 / 8 / 12 Mbps (≈ 1.35 / 2.25 / 3.6 / 5.4 GB ต่อชั่วโมงของการอัด) สถานีที่อัดวันละหลายชั่วโมงใช้พื้นที่หลักร้อย GB ภายใน 30 วัน
- `retentionDays` และ `maxRecordingMinutes` แก้ได้เฉพาะใน `config.json`

**ข้อเสนอแนะ:** แสดงประมาณการ "อัดได้อีกกี่ชั่วโมง" จากพื้นที่ว่าง, เพิ่มตัวเลือกลบคลิปเก่าสุดที่ไม่ได้ปักหมุดเมื่อพื้นที่ต่ำกว่าเกณฑ์ (ต้องให้เจ้าของตัดสินเพราะเป็นการลบหลักฐานก่อนกำหนด), และเพิ่มช่องตั้งค่าใน UI

#### B7 — Pipeline release เปราะ: FFmpeg zip จะหายจากต้นทาง, ขั้นตอน audit ล้มเพราะสิทธิ์, ไม่มี CI ก่อนติด tag

**ไฟล์:** [`.github/workflows/build-windows.yml#L3-L10`](../.github/workflows/build-windows.yml#L3-L10), [`.github/workflows/build-windows.yml#L51-L56`](../.github/workflows/build-windows.yml#L51-L56), [`.github/workflows/build-windows.yml#L64-L68`](../.github/workflows/build-windows.yml#L64-L68)

**สถานะหลักฐาน:** (ก) ยืนยันนโยบายจาก README ของ BtbN และ URL ยังใช้ได้ ณ วันรีวิว · (ข) ตามที่บันทึกใน `WORKLOG.md` 2026-12-01 · (ค) อ่าน workflow

- **(ก)** CI โหลด `autobuild-2026-11-29-12-41` ซึ่งเป็น build รายวัน ไม่ใช่ build สุดท้ายของเดือน BtbN เก็บ build รายวันเพียง 14 รายการล่าสุด จึงคาดว่าไฟล์นี้จะถูกลบ **ราววันที่ 13 ธ.ค. 2026** หลังจากนั้น job `build-windows` จะล้มที่ขั้นตอนโหลด **ทุก release** ไม่เฉพาะโหมด CCTV (รายการ mirror ใน `S34` ถูกยกเว้นไว้ในฐานะงาน CCTV)
- **(ข)** `rustsec/audit-check` พยายามสร้าง check run แต่ workflow มีสิทธิ์แค่ `contents: read` → job ล้มทุกครั้งที่มี warning ใหม่ แม้ไม่มีช่องโหว่ (เป็นสาเหตุที่ต้อง re-tag `v1.0.12`)
- **(ค)** workflow ทำงานเฉพาะ `workflow_dispatch` และ tag `v*` ชุดทดสอบและ clippy ฝั่ง Windows จึงรันครั้งแรกหลังติด tag แล้ว ประวัติมีการ re-tag หลายครั้ง (v1.0.3, v1.0.5, v1.0.6, v1.0.12)

**ข้อเสนอแนะ:** เก็บ zip ที่ pin ไว้ (SHA-256 เดิม) เป็น release asset ของ repo นี้แล้วชี้ URL ไปที่นั่น; เปลี่ยนขั้นตอน audit เป็น `cargo audit` CLI หรือให้สิทธิ์ `checks: write` เฉพาะ job; เพิ่ม workflow สำหรับ push/PR ที่รัน test + clippy บน `windows-latest`

#### B8 — กล้องหลุดแล้วกู้คืนต้องไปกดในแท็บตั้งค่า และ `ReadSample` ที่ค้างไม่มี watchdog

**ไฟล์:** [`src/App.jsx#L223-L230`](../src/App.jsx#L223-L230), [`src/App.jsx#L683-L689`](../src/App.jsx#L683-L689), [`src-tauri/src/recorder.rs#L1529-L1538`](../src-tauri/src/recorder.rs#L1529-L1538), [`src-tauri/src/recorder.rs#L229-L235`](../src-tauri/src/recorder.rs#L229-L235)

**สถานะหลักฐาน:** อ่านโค้ด — กรณี `ReadSample` ค้าง **ต้องยืนยันบน Windows**

- เมื่อได้ `camera-disconnected` หน้าจอตั้ง `ready=false` และแสดงข้อความ "กรุณา…กด ลองใหม่" แต่ปุ่ม "ลองใหม่" อยู่ในแท็บ ตั้งค่า ไม่มีการเชื่อมต่อใหม่อัตโนมัติ และระหว่างนั้นการสแกนถูกกลืน (`B2`)
- `ReadSample` เป็นแบบ synchronous บน capture thread คำสั่ง `StopRecording` ถูกประมวลผลได้เฉพาะระหว่างเฟรม ถ้ากล้องค้างโดยไม่คืน error `stop_recording` จะรอไม่สิ้นสุดเพราะ `reply_rx.recv()` ไม่มี timeout

**ข้อเสนอแนะ:** ปุ่ม "เชื่อมต่อกล้องใหม่" บนหน้ากล้อง + ลองเชื่อมต่ออัตโนมัติเป็นระยะ, และใช้ `recv_timeout` พร้อมข้อความที่บอกผู้ใช้ว่าไฟล์จะถูกกู้ตอนเปิดโปรแกรมครั้งถัดไป (หรือเปลี่ยนเป็น source reader แบบ async callback)

### 🟡 Low

| รหัส | เรื่อง | ไฟล์ | รายละเอียด / ข้อเสนอแนะ |
|---|---|---|---|
| `B9` | ลำดับอัปเกรดของ NSIS | [`hooks.nsh#L29-L47`](../src-tauri/nsis/hooks.nsh#L29-L47), [`hooks.nsh#L9-L10`](../src-tauri/nsis/hooks.nsh#L9-L10), [`config.rs#L110-L124`](../src-tauri/src/config.rs#L110-L124) | ติดตั้งเวอร์ชันใหม่ทับแบบปกติ ตัวเลือกเริ่มต้นจะรัน `uninstall.exe` เดิมแบบไม่ silent → hook `POSTUNINSTALL` ลบ `video-dir.txt` และถาม "ต้องการลบไฟล์ตั้งค่า…หรือไม่" กลางการอัปเกรด จากนั้นตัวติดตั้งใหม่ถามเลือกโฟลเดอร์วิดีโออีกครั้ง แต่ `AppConfig::load()` อ่าน `video-dir.txt` เฉพาะเมื่อไม่มี `config.json` คำตอบจึงไม่มีผล (ยืนยันจาก template ของ Tauri CLI 2.13.0 — ยังไม่ได้รันตัวติดตั้งจริง) · เสนอ: ข้าม hook เมื่อ `$UpdateMode`/`$PassiveMode` และตรวจการอัปเกรดจาก registry ก่อนถาม, ให้ prompt เลือกโฟลเดอร์แสดงเฉพาะการติดตั้งครั้งแรก |
| `B10` | ป้าย "กำลังบันทึกไฟล์" ไม่เคยแสดง | [`App.jsx#L440-L446`](../src/App.jsx#L440-L446), [`App.jsx#L859-L865`](../src/App.jsx#L859-L865), [`App.jsx#L347-L358`](../src/App.jsx#L347-L358) | เงื่อนไขตรวจ `recording` ก่อน `saving` และ `recording` ยังเป็น `true` ตลอดช่วงบันทึกไฟล์ (ฉาก C: ป้ายยังเป็น "กำลังบันทึก") ตัวจับเวลาก็เดินต่อ · เสนอ: ตรวจ `saving` ก่อน และหยุดตัวจับเวลาเมื่อเริ่มบันทึกไฟล์ |
| `B11` | Race ตอนสลับ/เริ่มกล้องจากหน้าจอ และภาพ preview ค้าง | [`App.jsx#L292-L295`](../src/App.jsx#L292-L295), [`App.jsx#L317-L320`](../src/App.jsx#L317-L320), [`App.jsx#L341-L344`](../src/App.jsx#L341-L344), [`recorder.rs#L1429-L1436`](../src-tauri/src/recorder.rs#L1429-L1436) | `stopNativeCamera()` ถูกเรียกทั้งใน cleanup และหลัง start ที่ถูกยกเลิก คำสั่งหยุดตัวที่สองอาจเข้าคิวหลัง `start_camera` รอบใหม่ (เห็นชัดในโหมด CCTV ที่ไม่มี `list_cameras` คั่น — อยู่ในขอบเขตที่ยกเว้น) → หน้าจอขึ้นพร้อมแต่กล้องปิด; และเมื่อกล้องหยุด ช่อง preview ไม่ถูกล้าง จึงค้างเฟรมสุดท้าย · เสนอ: คิวคำสั่งกล้องแบบมี generation id และส่งเฟรมว่างเมื่อกล้องปิด |
| `B12` | `config.json` อ่านไม่ได้แล้วรีเซ็ตเงียบ | [`config.rs#L29-L32`](../src-tauri/src/config.rs#L29-L32), [`config.rs#L64-L66`](../src-tauri/src/config.rs#L64-L66), [`config.rs#L110-L124`](../src-tauri/src/config.rs#L110-L124) | JSON เสีย หรือขาด `video_dir` / `retention_days` / `db_file` (ไม่มี `#[serde(default)]`) → ใช้ค่าเริ่มต้นทั้งชุดโดยไม่ log และอาจเขียนทับไฟล์เดิม ผู้ใช้จะเห็นว่าคลิปเก่า "หาย" เพราะชี้ไปฐานข้อมูล/โฟลเดอร์เริ่มต้น · เสนอ: log สาเหตุ, สำรองไฟล์เดิมเป็น `config.json.bad`, ใส่ default รายฟิลด์ |
| `B13` | บล็อกโฟลเดอร์ผิดบน Windows | [`config.rs#L535-L562`](../src-tauri/src/config.rs#L535-L562) | รายการ prefix แบบ Unix/macOS (`/system`, `/bin`, `/usr`, `/etc`, `/library`, `/applications`) ถูกเทียบกับ path ของทุกไดรฟ์ เช่น `D:\Applications\PackingCam` หรือ `E:\Library\clips` ถูกปฏิเสธว่าเป็นโฟลเดอร์ระบบ · เสนอ: แยกรายการตาม `cfg(target_os)` |
| `B14` | ไม่มี panic hook และ log หมุนเฉพาะตอนเปิดแอป | [`logging.rs#L13-L31`](../src-tauri/src/logging.rs#L13-L31), [`recorder.rs#L147-L152`](../src-tauri/src/recorder.rs#L147-L152) | ถ้า capture thread panic จะไม่มีอะไรใน log และทุกคำสั่งกล้องตอบ "capture thread หยุดทำงานแล้ว" จนกว่าจะเปิดแอปใหม่; แอปที่เปิดค้างหลายวันจะมี log โตเกิน 5 MB ได้ · เสนอ: `std::panic::set_hook` ที่ log + แจ้ง UI, ตรวจขนาด log เป็นระยะ |
| `B15` | ขอบเขตของ HMAC | [`db.rs#L205-L223`](../src-tauri/src/db.rs#L205-L223) | `record_mac` ไม่ครอบคลุม `pinned` และ `base_dir` — การแก้ `pinned = 0` ในฐานข้อมูลโดยตรงทำให้ retention ลบคลิปที่ปักหมุดไว้โดย `verify_video_integrity` ไม่พบความผิดปกติ (audit log ยังมีรายการ `retention_delete`) · เสนอ: ให้ retention ตรวจรายการ `pin`/`unpin` ล่าสุดใน audit log หรือรวม `pinned` ในข้อความที่ลงนาม |
| `B16` | รายละเอียด media server | [`media_server.rs#L293-L318`](../src-tauri/src/media_server.rs#L293-L318), [`media_server.rs#L114-L124`](../src-tauri/src/media_server.rs#L114-L124) | `parse_range` ตอบ 416 เมื่อ `end >= size` แทนที่จะตัดให้เหลือท้ายไฟล์ตาม RFC 9110; MJPEG ส่งเฟรมล่าสุดที่ค้างในช่องเป็นเฟรมแรกแม้กล้องปิดไปแล้ว · เสนอ: clamp `end` และล้างเฟรมเมื่อกล้องปิด (ร่วมกับ `B11`) |
| `B17` | หน้าประวัติคลิป | [`db.rs#L615`](../src-tauri/src/db.rs#L615), [`App.jsx#L1084`](../src/App.jsx#L1084), [`App.jsx#L1105`](../src/App.jsx#L1105), [`App.jsx#L375-L377`](../src/App.jsx#L375-L377) | ค้นได้เฉพาะเลขออเดอร์ (ไม่มีกรองวันที่/ผู้แพ็ก/สถานี); "โหลดเพิ่มเติม" ใช้ `history.length` เป็น offset จึงซ้ำเมื่อมีคลิปใหม่เข้ามาระหว่างหน้า; รายการไม่รีเฟรชหลัง import เบื้องหลังเสร็จ; ข้อความ "ลบคลิปอัตโนมัติหลัง 30 วัน" ตายตัว ไม่ใช้ `retentionDays` · เสนอ: paging แบบ cursor (`id <`), ตัวกรองวันที่, ใช้ค่าจาก `runtimeInfo` |
| `B18` | งานเก็บกวาด | [`retention.rs#L170-L176`](../src-tauri/src/retention.rs#L170-L176), [`commands.rs#L278-L280`](../src-tauri/src/commands.rs#L278-L280), [`commands.rs#L407-L437`](../src-tauri/src/commands.rs#L407-L437), [`commands.rs#L851-L930`](../src-tauri/src/commands.rs#L851-L930), [`open_work_window.toml`](../src-tauri/permissions/autogenerated/open_work_window.toml), [`LICENSE`](../LICENSE) | โฟลเดอร์ `YYYY/MM/DD` ที่ว่างไม่ถูกลบ; temp ค้างถูกกู้เฉพาะใน `video_dir` ปัจจุบัน (ไม่รวมโฟลเดอร์เดิมหลังเปลี่ยนที่เก็บ); `get_runtime_info` / `list_videos` / `toggle_pin_video` ทำงาน fs/DB บน async worker โดยตรง; การสร้าง webview `work-site` ไม่ได้ serialize (`get_webview` → `add_child`); กล่อง dialog ของ `rfd` ไม่มี parent window; ไฟล์ permission `open_work_window.toml` ของ command ที่ลบไปแล้วยังถูก track (ไม่ถูกอ้างใน capability); `LICENSE` / `LICENSE.rtf` เป็น placeholder ว่างตั้งแต่ v1.0.9 ตัวติดตั้งและหน้า License ในแอปจึงแสดงกล่องว่าง และไม่มีรายการใน `TODO.md` ติดตามการใส่ข้อความกลับ; `README.md` (L78–L79) ลิงก์ไป `docs/04-security.md` และ `docs/05-deployment.md` ซึ่งไม่มีอยู่ — ไฟล์จริงคือ `docs/04-windows-rust-port-plan.md` และ `docs/05-self-signed-code-signing.md` |
| `B19` | ช่องว่างของชุดทดสอบ | [`package.json`](../package.json), [`build-windows.yml#L45-L62`](../.github/workflows/build-windows.yml#L45-L62) | `npm test` ครอบคลุมเฉพาะ `src/lib/*.test.js`; state machine การสแกน/อัดใน `App.jsx` ไม่มี test (บั๊ก `B1`, `B2`, `B10` อยู่ตรงนี้ทั้งหมด); `cargo test` บนเครื่องนักพัฒนา (macOS) ไม่คอมไพล์โค้ดเฉพาะ Windows · เสนอ: แยกตรรกะสแกนเป็นโมดูลใน `src/lib/` พร้อม test ของฉาก A–C และรัน test บน `windows-latest` ทุก push (ร่วมกับ `B7`) |

### รายการเดิมที่ยังเปิดอยู่ (ไม่ใช่ข้อค้นพบใหม่)

- `S25` (`-follow_redirects`), `S26` (รหัสผ่าน CCTV) — ⏸ ยกเว้นตามเจ้าของโปรเจกต์ (CCTV)
- `G6` ข้อ 2–3 สแกนเนอร์หลุดโฟกัส / Raw Input — ⏸ ยกเว้นตามเจ้าของโปรเจกต์ (สังเกตเพิ่ม: หลังคลิกปุ่มใดก็ตามในหน้าหลัก ช่องสแกนที่ใช้ `autoFocus` จะไม่ได้โฟกัสคืนเอง)
- รายการทดสอบบน Windows 10/11 จริง และ `L4` ใน `TODO.md`

---

## 5. สิ่งที่ทำได้ดีอยู่แล้ว

- ไฟล์คลิปที่บันทึกแล้วไม่ถูกลบในทุกเส้นทางที่ตรวจ (rename ล้มเหลว → `recovered/`, retention ลบไฟล์ก่อนแถว)
- ทุก command ถูกประกาศครบทั้ง `build.rs`, `capabilities/default.json` และ `generate_handler!` ตรงกัน 19 รายการ; `work-site` ไม่มี capability
- ไม่พบ secret, ไฟล์ใบรับรอง หรือสื่อจริงใน repo; `.gitignore` ครอบคลุม media/DB/config
- CI pin action ด้วย commit SHA, ตรวจ SHA-256 ของ FFmpeg, แยก job เซ็นโค้ดไว้ใน Environment
- เอกสาร `docs/01`–`docs/03` ตรงกับโค้ดปัจจุบัน (ตรวจ `RuntimeInfo`, `VideoItemDto`, รายชื่อ command และ event)

---

## 6. แผนแก้ไขที่แนะนำ

ขนาดงาน: S = ไม่เกินครึ่งวัน, M = 1–2 วัน, L = มากกว่านั้น

| ลำดับ | งาน | ข้อค้นพบ | TODO | ขนาด |
|---|---|---|---|---|
| **1 (ด่วน)** | กันสแกนซ้อนตอนเริ่มอัด, sync สถานะการอัดจาก backend, ปุ่ม "จบคลิป" สั่งหยุดโดยตรง, ปิดการ reload ของ WebView หลัก | `B1` | `S35` | M |
| **2 (ด่วน)** | ฟอร์มสแกนรับ Enter เสมอ ล้างช่องและแจ้งผู้ใช้เมื่อไม่ถูกนำไปใช้, กันรหัสซ้ำในช่วงสั้น | `B2` | `S36` | S |
| **3 (ด่วน — ก่อน 13 ธ.ค. 2026)** | mirror FFmpeg zip, แก้ขั้นตอน audit, เพิ่ม CI สำหรับ push/PR | `B7` | `S41` | S |
| **4 (ก่อน release ถัดไป)** | วัดและตัดสินใจเรื่อง `MOOV_BEFORE_MDAT`, `ShutdownBlockReasonCreate`, ประเมิน fragmented MP4 | `B3` | `S37` | M |
| **5 (ก่อน release ถัดไป)** | Single-instance guard + `BEGIN IMMEDIATE` สำหรับ audit log | `B4` | `S38` | S |
| **6 (ก่อน release ถัดไป)** | เลือกรูปแบบภาพกล้อง USB จาก native type + fallback + ส่ง stride ให้ writer | `B5` | `S39` | M |
| **7 (ก่อน release ถัดไป)** | ปุ่มเชื่อมต่อกล้องใหม่บนหน้ากล้อง + auto-reconnect + timeout ของ `stop_recording` | `B8` | `S42` | M |
| **8 (ระยะกลาง)** | ประมาณการพื้นที่, นโยบายเมื่อดิสก์ใกล้เต็ม, ช่องตั้งค่า `retentionDays` / `maxRecordingMinutes` | `B6` | `S40` | M |
| **9 (ระยะกลาง)** | แก้ลำดับอัปเกรดใน NSIS hooks | `B9` | `S43` | S |
| **10 (ระยะกลาง)** | งาน Low: ป้ายสถานะ, race กล้อง + preview ค้าง, config เสีย, บล็อกโฟลเดอร์, panic hook + log, ขอบเขต HMAC, Range, หน้าประวัติ, เก็บกวาด | `B10–B18` | `S44` | M |
| **11 (ระยะกลาง)** | แยก state machine การสแกนเป็นโมดูลพร้อม test | `B19` | `S45` | M |

---

*รายงานนี้จัดทำเพื่อการตรวจสอบเท่านั้น ไม่ได้แก้โค้ด; ข้อค้นพบที่ระบุว่า "ต้องยืนยันบน Windows" ยังไม่ได้ทดสอบบนเครื่องและกล้องจริง*

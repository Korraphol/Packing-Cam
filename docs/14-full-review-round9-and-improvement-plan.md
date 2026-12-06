# 14 — รีวิวรวมทุกด้าน รอบ 9 (v1.0.20 + งานที่ยังไม่ commit) และแผนปรับปรุง

> **วันที่รีวิว:** 2026-12-05
>
> **ขอบเขต:** working tree ของ repo `Packing-Cam` ตามที่เป็นอยู่จริง
> - HEAD `735b885` (v1.0.20)
> - บวกงานที่ยังไม่ commit ของเจ้าของโปรเจกต์ ได้แก่ การแนบรูปภาพในรายงานปัญหา (`S79`) และไฟล์ `src/lib/imageAttachment.js` ที่ยังไม่ถูก track
> - ตั้งแต่รอบ 8 ([`docs/12`](12-full-review-and-improvement-plan.md) ที่ `65ebdd0`) มี 11 commit เพิ่มโค้ดราว 18,600 บรรทัด:
>   - งานแก้ตามแผน Phase 0–2 (`S50–S62`)
>   - ลงนาม release ด้วย Ed25519
>   - ระบบรายงานปัญหาพร้อม Cloudflare Worker relay
>   - export log
>   - ซ่อนคลิปที่ไม่มีไฟล์
>   - แก้ footer
>
> **วิธี:** แบ่งรีวิวเป็น 5 ด้าน แต่ละด้านอ่านโค้ดทุกไฟล์ของตัวเอง และใช้ `git diff 65ebdd0` ตรวจว่างานแก้รอบ 8 ถูกต้องจริง
> 1. การบันทึกวิดีโอ (`recorder.rs`, `overlay.rs`, `commands.rs`, `lib.rs`)
> 2. ข้อมูลและหลักฐาน (`db.rs`, `integrity.rs`, `retention.rs`, `config.rs`)
> 3. ตัวอัปเดต / CI / dependency / เอกสาร
> 4. ระบบรายงานปัญหา + relay (ยังไม่เคยรีวิว)
> 5. หน้าจอ React
>
> จากนั้นตรวจซ้ำข้อ High ทุกข้อกับโค้ดจริง รัน test/build/lint และรันสคริปต์ที่ขับ `createScanController` ตัวจริงกับ backend จำลอง
>
> **สถานะ:** รายงานและแผนเท่านั้น รอบนี้ไม่ได้แก้โค้ด งานใหม่ถูกเพิ่มใน [`TODO.md`](../TODO.md) เป็น `S80–S95`
>
> **รหัสข้อค้นพบรอบนี้:** `T1–T51` (รอบ 8 ใช้ `R1–R58`)
>
> **หมายเหตุเลขเอกสาร:** เลข `13` ถูกใช้แล้วโดย [`docs/13-issue-relay-setup.md`](13-issue-relay-setup.md)

---

## 1. สรุปผู้บริหาร

**งานแก้รอบ 8 ส่วนใหญ่ทำจริงและถูกต้อง**
- reconcile นำเข้าเฉพาะไฟล์รูปแบบของโปรแกรม (`R2`)
- การล้างคลิปตอนดิสก์ต่ำมีอายุขั้นต่ำและตรวจไดรฟ์ (`R3`)
- ตั้งค่าแบบ transaction (`R17`)
- เลือกโหมดกล้อง USB ตามเกณฑ์ fps ใหม่ (`R10`)
- hash ออกจาก capture thread (`R12`)
- `WM_QUERYENDSESSION` subclass ถูกต้องตามหลัก Win32
- ตัวอัปเดตปฏิเสธการติดตั้งเมื่อไม่มีกุญแจ (fail closed) และใช้ลายเซ็น Ed25519
- ฉากสแกน 1–5 ของรอบ 8 ผ่านทั้งหมด
- test เพิ่มจาก 36 → 87 (JS), 59 → 138 (Rust) และ relay อีก 27

**ความเสี่ยงใหม่ที่ใหญ่ที่สุดมาจากระบบรายงานปัญหาที่เพิ่มเข้ามา**
- **Relay บน Cloudflare เป็นท่อสาธารณะที่ใครก็โพสต์ Issue ในนามบัญชี GitHub ของเจ้าของได้** (`T1`)
  - intake key ถูกฝังในโปรแกรมสาธารณะ จึงดึงออกมาได้
  - rate limit นับแยกตาม isolate และไม่มีเพดานรายวัน
  - relay ไม่ทำให้ `@mention` เป็นข้อความธรรมดา
- **KV ที่เก็บรูปกลายเป็นที่ฝากไฟล์สาธารณะ 180 วัน** (`T2`)
  - ตรวจแค่ magic bytes
  - เขียน KV **ก่อน** สร้าง Issue และไม่ลบเมื่อสร้างไม่สำเร็จ
- **ผู้ใช้ไม่ได้รับการบอกชัดว่ารายงานและภาพหน้าจอจะเป็นสาธารณะ** (`T16`) และการปิดบังข้อมูลยังพลาดเลขออเดอร์ที่ยังไม่อยู่ใน DB รวมถึงรหัสผ่าน CCTV ใน query string (`T17`)

**ช่องที่เหลือของห่วงโซ่ความเชื่อใจของการอัปเดตอยู่ที่การตั้งค่า GitHub ไม่ใช่โค้ด** (`T3`)
- Environment `windows-signing` ไม่มี reviewer และไม่จำกัด tag
- `main` ไม่มี branch protection, tag ถูกย้ายมาแล้ว 4 ครั้ง และ immutable releases ปิดอยู่
- ผู้ที่มีสิทธิ์ push (หรือ token ที่รั่ว) จึงสร้าง release ที่ลงนามถูกต้องได้ แล้วทุกสถานีจะติดตั้งให้
- **สถานีที่ยังใช้ v1.0.14 หรือเก่ากว่าใช้ตัวอัปเดตแบบเดิมที่ตรวจแค่ SHA-256** จึงติดตั้ง release ล่าสุดเสมอ ต้องอัปเกรดสถานีเหล่านี้ด้วยมือ (`T50`)

**การตรวจจับการแก้ไขข้อมูล (`S55`) ยังถูกข้ามได้** โดยผู้ที่แก้ไฟล์ `.db` ได้ มี 3 ช่อง:
- ตั้ง `PRAGMA user_version=0` แล้วโปรแกรมจะสร้าง "จุดเริ่มลงนาม" ใหม่และลงนามให้เอง (`T5`)
- MAC ไม่ครอบคลุม `id` จึงย้ายแถวไป id ติดลบหรือ id ใหม่เพื่อหลบทั้งการตรวจลายเซ็นและการปักหมุดได้ (`T6`)
- audit log ที่ว่างหรือถูกตัดท้ายยังแสดงว่า "ถูกต้อง" (`T8`)

**บั๊กที่ทำให้กล่องไม่ถูกอัด (ยืนยันด้วยสคริปต์หรือโค้ด)**
- หน้าต่างรายงานปัญหาเด้งขึ้นเองทันทีหลังจบคลิปและดึงโฟกัสไป ทำให้ **การสแกนของกล่องถัดไปหายไป** (`T9`)
- เมื่อ auto-stop มาชนกับการสั่งหยุด/เริ่ม UI กับ backend จะเข้าใจสถานะไม่ตรงกัน (`T10`)
- สแกนรหัสเดิมซ้ำหลัง 1.5 วินาทีระหว่างที่ไฟล์ยังบันทึกอยู่ จะอัดคลิปซ้ำ (`T11`)

**กล้อง USB อาจอัดภาพความละเอียดต่ำที่ถูกขยายขึ้น โดยรายงานว่าได้ความละเอียดที่ขอ** (`T4`) — ต้องทดสอบบน Windows
- สาเหตุคือการเปิด `MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING` เพื่อแก้ `R11`
- ผลคือ source reader อาจย่อ/ขยายและแปลง fps จากโหมดเริ่มต้นของกล้อง แทนการเลือกโหมดของอุปกรณ์จริง

**งานที่ยังไม่ commit (`S79`) ไม่ผ่าน `cargo clippy -D warnings`** (2 จุดใน `issue_report.rs`) ถ้า commit ตามนี้ CI จะ fail (`T7`) นอกจากนี้ `TODO.md` ติ๊ก `S79` ว่าเสร็จแล้ว ทั้งที่ไฟล์ยังไม่ถูก track

| ระดับ | จำนวน | เรื่องหลัก |
|---|---:|---|
| 🔴 Critical | 0 | — |
| 🔴 High | 7 (`T1–T6`, `T9`) | relay ถูกใช้ในทางที่ผิด; KV ฝากไฟล์สาธารณะ; การเซ็น release พึ่งสิทธิ์เขียน repo อย่างเดียว; กล้อง USB อาจอัดภาพที่ถูกขยาย; สร้างจุดเริ่มลงนามใหม่ได้; MAC ไม่ครอบ id; หน้าต่างรายงานกลืนการสแกน |
| 🟠 Medium | 22 (`T7`, `T8`, `T10–T29`) | clippy fail; audit log ว่างผ่าน; race ของการสแกน; ตัวกันสแกนซ้ำหมดอายุ; เริ่มอัดหลัง timeout; คลิปที่ยังไม่บันทึก DB ไม่ถูกกันตอนปิด; แจ้ง auto-stop ช้า; panic ทำคลิปเสีย; ความยินยอม/การปิดบังข้อมูลของรายงาน; CPU limit ของ Worker; ไม่มีกุญแจสำรอง; MSI TOCTOU; smoke test ตื้น; keyring ถูกเขียนทับ; กุญแจหายแล้วทุกคลิปกลายเป็น Invalid; คลิปจาก reconcile ถูกลงนามเหมือนของจริง; ประวัติซ่อนคลิปที่หาย; ปฏิทิน stat ทุกแถว; ลากวางรูปน่าจะใช้ไม่ได้; reconnect วน; license |
| 🟡 Low | 18 (`T30–T47`) | config degraded, sidecar ค้าง, recorder/updater/relay รายการย่อย, Kedmanee แปลงข้อความผสม, เอกสาร/TODO, `.gitignore` / `.claude/`, รายการ Low เดิมที่ยังเปิด |
| ℹ️ Info | 4 (`T48–T51`) | ขนาดไฟล์/โค้ดที่ไม่ได้ใช้, ช่องว่าง test, สถานีเวอร์ชันเก่า + ความเป็นส่วนตัว, โค้ดซ้ำกับฟีเจอร์ของ Tauri |

### สิ่งที่ควรทำก่อนออกเวอร์ชันถัดไป (Phase 0)

1. **`T7`** — แก้ clippy 2 จุดในงาน `S79` ก่อน commit และแก้ `TODO.md` ให้ติ๊กหลัง commit + test จริงเท่านั้น
2. **`T3`** (งานตั้งค่า GitHub ที่เจ้าของต้องทำเอง ใช้เวลาประมาณ 15 นาที):
   - ตั้ง Required reviewer และ tag rule `v*` ให้ `windows-signing`
   - สร้าง tag ruleset ห้ามแก้/ลบ `v*`
   - เปิด immutable releases
   - ตั้ง `REQUIRE_SIGNED_RELEASE=true`
   - ลบ secret `TAURI_SIGNING_*`
   - ให้ `sign_release` ลงนามเฉพาะเมื่อ `github.ref` เป็น tag ที่ตรงกับเวอร์ชันใน `package.json`
3. **`T1`, `T2`, `T16`, `T17`** — ระหว่างที่ relay ยังไม่ถูกเสริมความปลอดภัย ให้ปิดการแนบรูปฝั่ง relay (ถอด binding `ISSUE_ATTACHMENTS` ออกจาก Worker ที่ deploy อยู่ — ตาม WORKLOG 2026-12-05 KV ถูกสร้างและ deploy ใช้งานจริงแล้ว) และเพิ่มข้อความยินยอมว่า "รายงานจะเผยแพร่สาธารณะบน github.com"
   - จากนั้นย้ายไปใช้ GitHub App, ใส่เพดานรายวัน, เขียน KV หลังสร้าง Issue สำเร็จ และปิดบังข้อมูลด้วยรูปแบบ (pattern) เพิ่มเติม
4. **`T9`, `T10`, `T11`** — ห้ามเปิด modal อัตโนมัติบนหน้าสถานี, ใส่ epoch guard หลัง `await`, และปฏิเสธรหัสที่เพิ่งสั่งจบตลอดช่วง `stopping`
5. **`T4`** — กลับไปใช้ basic video processing (หรือเลือก native mode ของอุปกรณ์ก่อนอย่างชัดเจน) จนกว่าจะทดสอบกับกล้องจริงบน Windows
6. **`T5`, `T6`, `T8`** — ให้ MAC ครอบ `id`, สร้างจุดเริ่มลงนามเฉพาะเมื่อ audit log ว่างและยังไม่มีแถวที่ลงนาม, และเก็บ high-water mark ของ audit log แบบลงนาม

---

## 2. ขอบเขตและหลักฐานการตรวจสอบ

| การตรวจสอบ | ผลลัพธ์จริงที่รันในรอบนี้ (macOS, Node v26.13.1, Rust 1.100.0) |
|---|---|
| `npm ci --ignore-scripts` | ✅ 0 vulnerabilities |
| `npm test` (`src/lib/*.test.js` + `scripts/*.test.mjs`) | ✅ **87 passed, 0 failed** |
| `npm run test:relay` | ✅ **27 passed, 0 failed** |
| `npm audit --audit-level=high` | ✅ 0 vulnerabilities |
| `npm run build` | ✅ ผ่าน (JS 388.63 kB / gzip 116.38 kB, CSS 37.49 kB) |
| `cargo test --manifest-path src-tauri/Cargo.toml --locked` | ✅ **138 passed, 0 failed** (macOS: ไม่ได้คอมไพล์โค้ดเฉพาะ Windows) |
| `cargo clippy --locked --all-targets -- -D warnings` (macOS) | ❌ **fail 2 errors** ทั้งคู่อยู่ในโค้ดที่ยังไม่ commit:<br>• `issue_report.rs:1169` `clippy::manual_chunks_exact`-type lint (`chunks_exact(4)` ขนาดคงที่)<br>• `issue_report.rs:4505` `MutexGuard` ถูกถือข้าม `.await` (ใน test) |
| `cargo xwin clippy ... --target x86_64-pc-windows-msvc -- -D warnings` | ❌ fail 2 errors เดียวกัน |
| `cargo audit` | ℹ️ ไม่ได้รันบนเครื่อง (ไม่ได้ติดตั้ง) — CI ใช้ `cargo-audit 0.23.0` + `--deny unsound --deny yanked` |
| สคริปต์ Node ขับ `createScanController` ตัวจริง + `kedmanee.js` (backend จำลองมีช่องอัดเดียว, ปฏิเสธการเริ่มซ้อน, หยุดแบบหน่วงได้) | ✅ ฉาก A1–A5 ของรอบ 8 ผ่านทั้งหมด · ❌ พบฉากใหม่ P1, P2, P3, P5 (ดู[ภาคผนวก A](#ภาคผนวก-a--ฉากทดสอบการสแกนรอบ-9)) |
| `gh` (อ่านอย่างเดียว) | **Release:** v1.0.15–v1.0.20 ถูก publish แล้ว (ไม่ใช่ draft); v1.0.16 ขึ้นไปมี `SHA256SUMS.txt.sig` แต่ **ไม่มี release ใดเซ็น Authenticode**<br>**Environment `windows-signing`:** `protection_rules: []` และไม่จำกัด branch/tag<br>**Repo:** ไม่มี ruleset / branch protection และ immutable releases ปิด<br>**Tag ถูกย้าย:** v1.0.15, v1.0.16, v1.0.17, v1.0.19<br>**Secret เดิมยังค้าง:** `TAURI_SIGNING_PRIVATE_KEY` |
| ทดสอบบน Windows 10/11 จริง | ℹ️ ไม่ได้ทำ (`S63`, `S74`, `S78` ยังเปิด) |

**ข้อจำกัดของหลักฐาน**
- ข้อที่เกี่ยวกับ Media Foundation, Win32, MSI/NSIS, WebView2 drag-drop และขีดจำกัดของ Cloudflare วิเคราะห์จากโค้ดและเอกสาร API เท่านั้น
- ตัวเลขโควตา Cloudflare (KV writes, CPU time) มาจากความเข้าใจในเอกสารของ Cloudflare ยังไม่ได้ทดสอบกับบัญชีจริง
- **ไม่มีการส่งคำขอใด ๆ ไปยัง relay ที่ deploy อยู่หรือไปยัง GitHub API นอกจากการอ่านด้วย `gh`**

---

## 3. ผลตรวจสอบงานแก้รอบ 8 (`R1–R58` / `S50–S62`)

| รหัส | สถานะ | หลักฐานหลังตรวจโค้ด |
|---|---|---|
| `R1` ผู้เผยแพร่การอัปเดต | ⚠️ ส่วนโค้ดเสร็จ / ส่วนตั้งค่ายังไม่เสร็จ | ฝั่งโค้ด:<br>• ไม่มีกุญแจหรือ thumbprint ฝังไว้ → ปิดการติดตั้งในแอป<br>• ลายเซ็นครอบ `version=X.Y.Z`<br>• ยอมเฉพาะเวอร์ชันที่ใหม่กว่า<br>• แก้ repo จาก UI ไม่ได้<br>ที่ยังขาดเป็นการตั้งค่า GitHub (`T3`), กุญแจสำรอง (`T19`) และ `REQUIRE_SIGNED_RELEASE` ยังไม่ได้ตั้ง |
| `R2` reconcile | ✅ แก้แล้ว | `db.rs:1893-1904` ตรวจรูปแบบโฟลเดอร์และชื่อไฟล์ — แต่ `import_legacy_sidecars` ยังไม่ตรวจรูปแบบ (`T41`) |
| `R3` ล้างคลิปตอนดิสก์ต่ำ | ✅ แก้แล้ว | `retention.rs:197-352` ตรวจ volume เดียวกัน, อายุ ≥ 3 วัน, ไม่ลบคลิปวันนี้, เพดาน 50, หยุดเมื่อพื้นที่ไม่เพิ่ม |
| `R4` สแกนซ้ำตอนจบคลิป | ⚠️ บางส่วน | ฉาก 1/3/4 ผ่าน แต่ตัวกันยังผูกกับเวลา 1.5 วินาที (`T11`) |
| `R5` ข้ามการตรวจลายเซ็น | ⚠️ บางส่วน | มี cutoff + keyring + key id ที่ไม่รู้จักให้ถือว่า Invalid แล้ว แต่ยังข้ามได้ด้วย `T5`, `T6`, `T8` |
| `R6` ผลจบคลิปหาย | ⚠️ บางส่วน | มี background worker + sidecar แล้ว แต่ hash/DB ที่ล้มเหลวในเส้นทางปกติยังไม่ retry และยังมี race ช่วงสั้น (`T32`) |
| `R7`, `R8`, `R9` | ✅ แก้แล้ว | ฉาก A2, A5 ผ่าน; Kedmanee แปลงครบ 94 คีย์ — แต่แปลงข้อความผสมผิด (`T42`) และเส้นทางหลัง `await` ยังไม่มี epoch (`T10`) |
| `R10` ลำดับ fps | ✅ แก้แล้ว | `recorder.rs:129-147` + test |
| `R11` fps เศษส่วน | ⚠️ อาจถดถอย | เก็บ `fps_num/fps_den` แล้ว แต่การเปิด advanced video processing ก่อให้เกิด `T4` |
| `R12` hash บน capture thread | ✅ แก้แล้ว | มี deadline ของคำสั่ง แต่ `StartRecording` ยังมีช่อง (`T12`) |
| `R13` ปิดเครื่องระหว่างบันทึก | ⚠️ บางส่วน | subclass ถูกต้อง แต่ไม่ครอบช่วง hash + บันทึก DB (`T13`) — ต้องทดสอบบน Windows |
| `R14` ภาระต่อเฟรม | ❌ ยังไม่แก้ | CCTV ยัง clone ทุกเฟรมแม้ช่องเต็ม (`recorder.rs:1315`) |
| `R15`, `R16` | ⚠️ บางส่วน | มีสถานะ `deleting` + ตรวจ MAC ของ pin + ไม่หมุนกุญแจเมื่อ error ชั่วคราวแล้ว แต่ยังหลบได้ด้วยการเปลี่ยน id (`T6`) และ keyring ถูกเขียนทับ (`T22`) |
| `R17` ตั้งค่าแบบ transaction | ✅ แก้แล้ว | `commands.rs:1078-1095` ใช้กับ setter ทุกตัว |
| `R18` TOCTOU | ⚠️ บางส่วน | NSIS แก้แล้ว แต่ MSI ยังมีช่อง (`T20`) |
| `R19` timeout | ✅ แก้แล้ว | `connect_timeout` + `read_timeout` |
| `R20` Environment การเซ็น | ❌ ยังไม่แก้ | ไม่มี reviewer หรือ tag rule (`T3`) |
| `R21` กุญแจระหว่าง bundle | ✅ PFX แก้แล้ว / ⚠️ บางส่วน | Ed25519 ยังถูกโหลดบน runner เดียวกันหลัง bundler ทำงาน |
| `R22` license | ❌ ยังไม่แก้ | `THIRD_PARTY_NOTICES.md` ไม่ได้อัปเดตตั้งแต่ v1.0.14 (ขาด `ed25519-dalek` 3.0.0 และอื่น ๆ) (`T29`) |
| `R23` ทดสอบบน Windows | ⚠️ บางส่วน | มี draft + smoke test แล้ว แต่ publish ภายใน 12–37 นาทีโดยไม่ผ่าน `S63` และ smoke test ตื้น (`T21`) |
| `R25` config อ่านไม่ได้ | ⚠️ บางส่วน | ห้าม `save()` แล้ว แต่ session ยังทำงานบน DB/โฟลเดอร์ค่าเริ่มต้น (`T30`) |
| `R26` audit log | ⚠️ บางส่วน | มี index แล้ว แต่ `verify_audit_chain` ยังถือ lock ตลอด และยังมีงานบล็อกบน async worker |
| `R27`, `R28`, `R29`, `R30`, `R34`, `R35` | ❌ ยังไม่แก้ | ดู `T47` (`R28` แย่ลงเพราะ `T25`) |
| `R31` capture thread panic | ⚠️ บางส่วน | ล้าง flag/shutdown block แล้ว แต่คลิปยังไม่ถูก Finalize (`T15`) |
| `R32`, `R33`, `R37`, `R42`, `R51` | ✅ แก้แล้ว | `R37`: MSI ใส่ `/norestart` และห้ามข้ามชนิดตัวติดตั้งแล้ว — แต่ install method ที่ไม่รู้จักยัง fallback ไป NSIS (`T40`) |
| `R36` | ⚠️ บางส่วน | `fps.max(30)` แก้แล้ว ส่วนอื่นยังเปิด |
| `R38` | ✅ แก้แล้วเฉพาะ NSIS | ถอนการติดตั้ง MSI ยังไม่ลบ token |
| `R43–R50` (หน้าจอ) | ❌ ส่วนใหญ่ยังไม่แก้ | `R48` แก้เฉพาะสีตัวอักษรบน accent; `R46`/`R47` แก้บางส่วน — ดู `T28`, `T47` |
| `R52` | ⚠️ บางส่วน | มี `concurrency`/`timeout-minutes`/SHA pin แล้ว แต่ยังไม่มี branch protection / ruleset / immutable releases |
| `R54` dependency | ❌ ยังไม่แก้ | crate ซ้ำ 44 ตัว; `sha2` 0.10 (แอป) กับ 0.11 (ผ่าน `ed25519-dalek`) |
| `R56` ขนาดไฟล์ | ❌ แย่ลง | `issue_report.rs` 4,528 บรรทัด, `db.rs` 3,115, `recorder.rs` 2,981, `App.jsx` 1,378 |
| `R57` | ❌ ยังไม่แก้ | — |
| `S77` footer | ✅ แก้แล้ว | `main_window_sizes` ถูกต้อง (ดู `T51`) |

---

## 4. ข้อค้นพบ

### 🔴 High

#### T1 — Relay เป็นท่อสาธารณะที่ใครก็โพสต์ Issue ในนามบัญชี GitHub ของเจ้าของได้

**ไฟล์:** [`relay/cloudflare-worker/src/index.js#L782-L835`](../relay/cloudflare-worker/src/index.js#L782-L835), [`index.js#L951-L954`](../relay/cloudflare-worker/src/index.js#L951-L954), [`index.js#L972-L990`](../relay/cloudflare-worker/src/index.js#L972-L990), [`issue_report.rs#L2112-L2117`](../src-tauri/src/issue_report.rs#L2112-L2117), [`wrangler.toml`](../relay/cloudflare-worker/wrangler.toml)

**ปัญหา:**
- relay ตรวจ schema แต่ไม่ตรวจเนื้อหา ทั้ง title, body และ comment อีก 3 รายการ (รายการละ 64k ตัวอักษร) ถูกส่งไป GitHub ด้วย PAT ของเจ้าของ
- `PACKING_CAM_ISSUE_INTAKE_KEY` ฝังด้วย `option_env!` ในตัวติดตั้งสาธารณะ จึงดึงออกได้ด้วย `strings` (เอกสารยอมรับไว้แล้วว่าเป็นแค่ตัวกันเบื้องต้น)
- rate limit (`RATE_LIMIT_MAX = "5"` ต่อ 600 วินาที) เป็น `Map` ในหน่วยความจำของแต่ละ isolate:
  - ไม่แชร์ข้าม location
  - IPv6 แต่ละ /128 ได้ถังแยกกัน
  - ไม่มีเพดานรวมต่อวัน
- ฝั่งแอปเปลี่ยน `@` เป็น `@\u200B` แล้ว แต่ relay เองไม่ทำ และใส่ `item.name` ลงหัวข้อตรง ๆ: `` `### ${idx + 1}. ${item.name}\n![...]` ``

**ฉากความเสียหาย:**
- สคริปต์ยิง Issue ที่มี `@user`, ลิงก์ฟิชชิ่ง หรือ `#123` เข้า repo สาธารณะ
- Issue ทั้งหมดปรากฏว่าเขียนโดยบัญชีส่วนตัวของเจ้าของ และ GitHub ส่ง notification ในนามเจ้าของ
- บัญชีเสี่ยงถูกตั้งธงว่าใช้งานผิดวัตถุประสงค์ (abuse)
- secondary rate limit ของ token ถูกใช้หมด รายงานจริงจากสถานีจึงส่งไม่ได้

**ข้อเสนอ:**
- สร้าง Issue ด้วย GitHub App installation token (ตัวตนแบบ bot) แทน PAT ส่วนตัว
- ใน relay: ทำให้ `@` / ลิงก์ / ชื่อไฟล์เป็นข้อความธรรมดา และเติมแบนเนอร์ "รายงานจากผู้ส่งที่ไม่ได้ยืนยันตัวตน"
- ใส่เพดานรวมต่อวันด้วย native rate-limit binding หรือ KV/Durable Object และนับต่อ IPv6 /64

**ความมั่นใจ:** ยืนยันจากโค้ด

#### T2 — KV ของรูปแนบเป็นที่ฝากไฟล์สาธารณะ 180 วัน และใช้โควตาฟรีหมดได้

**ไฟล์:** [`index.js#L245-L291`](../relay/cloudflare-worker/src/index.js#L245-L291), [`index.js#L756-L765`](../relay/cloudflare-worker/src/index.js#L756-L765), [`index.js#L909-L933`](../relay/cloudflare-worker/src/index.js#L909-L933), [`wrangler.toml#L13`](../relay/cloudflare-worker/wrangler.toml#L13)

**ปัญหา:**
- "รูป" ต้องขึ้นต้นด้วย magic bytes ที่ถูกต้องเท่านั้น ส่วนที่เหลือเป็นข้อมูลอะไรก็ได้ขนาดสูงสุด 1.5 MiB
- เก็บด้วย `expirationTtl` 15,552,000 วินาที (180 วัน) และเสิร์ฟจากโดเมน `workers.dev` ของเจ้าของ พร้อม `Cache-Control: public, max-age=86400, immutable`
- `ISSUE_ATTACHMENTS.put` (L922) ถูกเรียก **ก่อน** สร้าง Issue ถ้า GitHub ตอบ error แล้ว relay ตอบ 502 รูปจะค้างอยู่โดยไม่มีใครลบ
- ไม่มีเส้นทางลบนอกจากใช้ wrangler ด้วยมือ

**ฉากความเสียหาย:**
- IP เดียวที่ส่งไม่เกินเพดานยิงได้ 720 ครั้งต่อวัน (สูงสุด ~3.2 GB)
- โควตาฟรีของ KV (ประมาณ 1,000 writes/วัน และพื้นที่ 1 GB ตามความเข้าใจในเอกสาร Cloudflare) จะหมด หลังจากนั้นรูปแนบจริงส่งไม่ได้นานถึง 180 วัน
- โดเมนของเจ้าของกลายเป็นที่เก็บไฟล์ของผู้โจมตี

**ข้อเสนอ:**
- เขียน KV **หลัง** สร้าง Issue สำเร็จ และลบรูปเมื่อสร้างไม่สำเร็จ
- decode หรือ re-encode รูปจริง (อย่างน้อย parse โครงสร้าง PNG/JPEG/WebP ให้จบไฟล์)
- จำกัดจำนวนไบต์รวมต่อวัน และลด TTL
- บังคับ intake key เฉพาะ route ที่แนบรูป และเพิ่ม route ลบที่ใช้ได้เฉพาะเจ้าของ
- **ระหว่างนี้:** ถอด binding KV ออกจาก Worker ที่ deploy อยู่ (relay จะปฏิเสธรูปแนบเมื่อไม่มี binding) — ตาม WORKLOG 2026-12-05 namespace ถูกสร้าง, Worker ถูก deploy พร้อม KV และทดสอบส่งรูปจริงสำเร็จแล้ว (Issue `#2`) ขณะที่ `wrangler.toml` ใน repo ยังเป็นคอมเมนต์ จึง **ค่าที่ deploy อยู่ไม่ตรงกับ repo** ด้วย

**ความมั่นใจ:** ยืนยันจากโค้ด (ตัวเลขโควตาเป็นระดับ Plausible)

#### T3 — การลงนาม release พึ่งสิทธิ์เขียน repo เพียงอย่างเดียว

**ไฟล์:** [`build-windows.yml#L3-L7`](../.github/workflows/build-windows.yml#L3-L7) (`workflow_dispatch` จาก ref ใดก็ได้), [`build-windows.yml#L212`](../.github/workflows/build-windows.yml#L212), [`build-windows.yml#L350-L466`](../.github/workflows/build-windows.yml#L350-L466) และการตั้งค่า GitHub

**ปัญหา:**
- Environment `windows-signing` ไม่มี protection rule และไม่จำกัด branch/tag
- `sign_release` ลงนาม `SHA256SUMS.txt` ให้เวอร์ชันใดก็ตามที่อยู่ใน `package.json` ของ ref นั้น
- tag ย้ายได้ (เคยย้ายมาแล้ว 4 ครั้ง), immutable releases ปิด และไม่มี branch protection
- ไม่มี release ใดเซ็น Authenticode
- `REQUIRE_SIGNED_RELEASE` ไม่ได้ตั้งไว้ จึงไม่มีอะไรกัน release ที่ไม่ได้ลงนาม (v1.0.15 ไม่มี `.sig`)

**ฉากความเสียหาย:** ผู้ที่มีสิทธิ์ push หรือ PAT ที่รั่วซึ่งมี scope `workflow` สร้าง manifest ที่ลงนามถูกต้องให้ `v9.9.9` แล้ว publish → ทุกสถานีที่ใช้ v1.0.16 ขึ้นไปติดตั้งให้ และได้สิทธิ์ admin ด้วยเมื่อติดตั้งแบบ per-machine การมี Ed25519 จึงยังไม่ได้เพิ่มปัจจัยป้องกันชั้นที่สองจริง

**ข้อเสนอ:**
- **งานที่เจ้าของต้องตั้งค่าบน GitHub:**
  - Required reviewer + deployment rule เฉพาะ tag `v*` ให้ `windows-signing`
  - tag ruleset ห้าม update/delete `v*`
  - เปิด immutable releases และ branch protection ของ `main`
  - ตั้ง `REQUIRE_SIGNED_RELEASE=true`
  - ลบ `TAURI_SIGNING_*`
- **ฝั่ง workflow:** ให้ `sign_release` ปฏิเสธเมื่อ `github.ref != refs/tags/v<package.json version>`

**ความมั่นใจ:** ยืนยันจาก workflow และผลอ่านด้วย `gh`

#### T4 — กล้อง USB อาจอัดภาพความละเอียดต่ำที่ถูกขยาย โดยรายงานว่าได้โหมดที่ขอ (ถดถอยจากการแก้ `R11`)

**ไฟล์:** [`recorder.rs#L1455-L1480`](../src-tauri/src/recorder.rs#L1455-L1480), [`recorder.rs#L1530-L1534`](../src-tauri/src/recorder.rs#L1530-L1534), [`recorder.rs#L1576-L1616`](../src-tauri/src/recorder.rs#L1576-L1616)

**ปัญหา:**
- รอบ 8 ใช้ `MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING` แต่ตอนนี้วนลองตามลำดับ `[&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, &MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING]`
- เมื่อเปิด advanced processing ตัว Video Processor MFT **ย่อ/ขยายภาพและแปลง frame rate ได้** ดังนั้น `SetCurrentMediaType(RGB32 @ W×H, num/den)` จะสำเร็จได้แม้ native type ปัจจุบันของกล้องเป็นโหมดเริ่มต้น (มักเป็น 640×480 หรือ YUY2 5 fps) แล้ว reader ก็ขยายภาพหรือเติมเฟรมให้
- `GetCurrentMediaType` คืน type ของ **output** ไม่ใช่ของอุปกรณ์ `format_fallback` จึงเป็น false และ UI แสดง "1080p30"

**ฉากความเสียหาย:** คลิปเป็นภาพ 640×480 ที่ถูกขยายพร้อมเฟรมซ้ำ อ่านฉลากพัสดุไม่ออก และไม่มีใครได้รับคำเตือน อีกทั้ง CPU สูงขึ้น (ทำให้ `R14` แย่ลง)

**ข้อเสนอ:**
- เลือกโหมดของอุปกรณ์ก่อนอย่างชัดเจน: `reader.SetCurrentMediaType(stream, None, native_mt)` หรือใช้ `IMFMediaTypeHandler::SetCurrentMediaType` บน stream descriptor ของ source
- จากนั้นค่อยขอ RGB32 และตรวจผลด้วย `GetNativeMediaType(stream, MF_SOURCE_READER_CURRENT_TYPE_INDEX)`
- **ทางสั้นที่สุด:** กลับไปใช้ basic video processing จนกว่าจะทดสอบกับกล้องจริง

**ความมั่นใจ:** ต้องทดสอบบน Windows (พฤติกรรมนี้เป็นที่รู้จักและเป็นไปได้สูง)

#### T5 — สร้าง "จุดเริ่มลงนาม" ใหม่ได้ด้วยการรีเซ็ต `PRAGMA user_version`

**ไฟล์:** [`db.rs#L776-L815`](../src-tauri/src/db.rs#L776-L815)

**ปัญหา:**
- ทั้ง `PRAGMA user_version` และตาราง `app_meta` อยู่ในไฟล์ `.db` ที่ผู้แก้เขียนได้
- เมื่อ `version < SCHEMA_VERSION` และไม่มี cutoff อยู่ โปรแกรมจะคำนวณ cutoff ใหม่ (กรณี `version < 2`: `SELECT COALESCE(MAX(id), 0) FROM videos WHERE record_mac = ''`) **แล้วลงนามด้วยกุญแจจริงให้เอง**
- ไม่มี audit entry ถูกเขียนตอนสร้าง cutoff

**ฉากโจมตี:**
1. แก้ `order_code`/`sha256` ของคลิป 5000 แล้วตั้ง `record_mac = ''`
2. `DELETE FROM app_meta`
3. `PRAGMA user_version = 0`
4. เปิดโปรแกรม → cutoff = 5000 ที่ลงนามถูกต้อง แถวที่ถูกแก้แสดงเป็น "คลิปรุ่นเก่า" (UI ถือว่า ok) และส่งออกได้เมื่อ `sha256` ตรงกับไฟล์ที่สลับเข้ามา

**ข้อเสนอ:**
- สร้าง cutoff เฉพาะเมื่อ audit log ว่าง **และ** ยังไม่มีแถวที่ลงนามเลย ถ้าไม่เข้าเงื่อนไขให้ fail-safe (ไม่สร้าง cutoff)
- บันทึก cutoff (หรือ digest ของชุด `(id, rel_path)` รุ่นเก่า) ลง audit entry ที่ลงนาม แล้วตรวจเทียบ
- เพิ่ม test การแก้ `user_version`

**ความมั่นใจ:** ยืนยันจากโค้ด

#### T6 — MAC ของ record ไม่ครอบ `id` → ย้ายแถวไป id อื่นเพื่อหลบ cutoff และการปักหมุด

**ไฟล์:** [`db.rs#L491-L511`](../src-tauri/src/db.rs#L491-L511) (`record_message` ไม่มี id), [`db.rs#L1652-L1658`](../src-tauri/src/db.rs#L1652-L1658), [`db.rs#L171-L222`](../src-tauri/src/db.rs#L171-L222)

**ปัญหา:**
- `Some(cutoff) if record.id <= cutoff => RecordSignature::Unsigned` และ id ติดลบผ่านเงื่อนไขนี้เสมอ แม้ cutoff = 0 (ติดตั้งใหม่ตั้งแต่ v1.0.14+ ก็โดน)
- การตรวจ pin ค้นจาก `video_id` อย่างเดียว
- ไม่มีการตรวจว่า `rel_path` ใน audit entry ของ `record`/`pin` ตรงกับแถว

**ฉากโจมตี:**
- `UPDATE videos SET id=-7, record_mac='', order_code='X' WHERE id=5000` → แสดงเป็น "Unsigned" และส่งออกได้
- `UPDATE videos SET id=99999, pinned=0 WHERE id=10` (คลิป 10 ปักหมุดอยู่) → `is_pinned_in_audit_tx(99999)` ไม่พบ pin → retention ลบคลิปภายใต้ `retention_delete` ที่ดูปกติ และ audit chain ยังถูกต้อง

**ข้อเสนอ:**
- ใส่ `id` ใน MAC (ลงนามหลัง insert ภายใน transaction เดียวกัน)
- ยอม "Unsigned" เฉพาะชุด `(id, rel_path)` รุ่นเก่าที่ลงนามไว้
- `is_pinned_in_audit_tx` ให้ค้นด้วย `rel_path` ด้วย และถ้าไม่ตรงกันให้ถือว่าปักหมุด

**ความมั่นใจ:** ยืนยันจากโค้ด

#### T9 — หน้าต่างรายงานปัญหาเด้งเองหลังจบคลิปและกลืนการสแกนของกล่องถัดไป

**ไฟล์:** [`App.jsx#L310-L326`](../src/App.jsx#L310-L326), [`App.jsx#L264`](../src/App.jsx#L264), [`App.jsx#L479`](../src/App.jsx#L479), [`ReportIssueDialog.jsx#L178-L183`](../src/components/ReportIssueDialog.jsx#L178-L183)

**ปัญหา:**
- `canAutoOpenReport({ busy: busyRecording || updating, ... })` เปิด dialog อัตโนมัติทันทีที่ `busyRecording` เป็นเท็จ ซึ่งก็คือ **วินาทีที่คลิปจบ**
- incident ที่เกิดระหว่างอัด (hang watchdog, UI error) จะค้างไว้แล้วเด้งพร้อมกันตอนนั้น
- dialog เรียก `if (auto) cardRef.current?.focus()` และ `modalOpenRef` ปิดการส่งปุ่มที่พิมพ์ได้ไปยังช่องสแกน
- เกิดแบบเดียวกันตอนเปิดโปรแกรมหลังปิดตัวผิดปกติ

**ฉากความเสียหาย:** เครื่องสแกนพิมพ์รหัสของกล่องถัดไปลงใน div ที่ `tabIndex=-1` → รหัสหาย → **กล่องนั้นถูกแพ็กโดยไม่มีวิดีโอ**

**ข้อเสนอ:**
- บนหน้าสถานี ห้ามเปิด modal อัตโนมัติ ใช้ InfoBar หรือ badge บน NavRail แทน
- หรือคงการส่งปุ่มไปยังช่องสแกนไว้ ตราบใดที่ dialog อัตโนมัติยังไม่มีช่องกรอกที่ได้โฟกัส

**ความมั่นใจ:** ยืนยันจากโค้ด

---

### 🟠 Medium

#### T7 — งาน `S79` ที่ยังไม่ commit ไม่ผ่าน clippy และ `TODO.md` ติ๊กว่าเสร็จแล้ว

- **ปัญหา:** `cargo clippy -D warnings` fail 2 จุดในโค้ดที่เพิ่มใหม่
  - [`issue_report.rs#L1169`](../src-tauri/src/issue_report.rs#L1169) — `chunks_exact(4)` ด้วยขนาดคงที่
  - [`issue_report.rs#L4505`](../src-tauri/src/issue_report.rs#L4505) — `MutexGuard` ถูกถือข้าม `.await` ใน test
- **ผลกระทบ:** ถ้า commit ตามนี้ CI (`ci.yml`, `build-windows.yml`) จะ fail และ release ไม่ได้
- **ปัญหาด้านกระบวนการ:** `TODO.md` ติ๊ก `S79` ว่า `[x]` ทั้งที่ `src/lib/imageAttachment.js` ยังไม่ถูก track และยังไม่มี test · WORKLOG ของ `S79` ระบุว่า "ตรวจ static Clippy ผ่าน" โดยคอมไพล์ helper แยกด้วย `rustc --test` ซึ่งไม่ใช่ `cargo clippy --all-targets` ของ crate จริง จึงไม่เจอ 2 จุดนี้ · โค้ดนี้ถูก deploy ขึ้น Worker จริงแล้วก่อน commit/รีวิว
- **ข้อเสนอ:** ใช้ `as_chunks::<4>()` หรือเพิ่ม allow ที่มีเหตุผลกำกับ, ปล่อย lock ก่อน `.await`, เพิ่ม test ของ `imageAttachment.js` แล้วค่อยติ๊ก

#### T8 — audit log ที่ว่างหรือถูกตัดท้ายยังแสดงว่าถูกต้อง และไม่มีการตรวจเทียบกับตาราง videos

- **ไฟล์:** [`db.rs#L1748-L1768`](../src-tauri/src/db.rs#L1748-L1768), [`recordingStatus.js#L63-L72`](../src/lib/recordingStatus.js#L63-L72)
- **ปัญหา:**
  - `DELETE FROM audit_log` → ได้ `valid: true, entries: 0` และ UI แสดง "ต่อเนื่องครบ 0 รายการ"
  - ตัดท้ายกี่รายการก็ตรวจไม่พบ
  - ลบแถว videos ที่ลงนามพร้อมไฟล์ไปแล้ว audit entry `record` ที่ค้างอยู่ก็ไม่ถูกแจ้ง
- **ข้อเสนอ:**
  - เก็บ high-water mark ที่ลงนาม (จำนวน + MAC ล่าสุด) ใน `app_meta` และอัปเดตใน transaction เดียวกับการ append
  - log ว่างทั้งที่มีแถวลงนามแล้ว = Invalid
  - แจ้ง `record` entry ที่ไม่มีทั้งแถวและ delete entry
  - การย้อนทั้ง snapshot ยังต้องอาศัย anchor นอกเครื่อง (`L4`)

#### T10 — โค้ดที่ทำงานต่อหลัง `await` ของการสั่งหยุด/เริ่ม เขียนทับสถานะที่ใหม่กว่า (ไม่มี epoch guard)

- **ไฟล์:** [`scanMachine.js#L209-L236`](../src/lib/scanMachine.js#L209-L236), [`scanMachine.js#L252-L316`](../src/lib/scanMachine.js#L252-L316), [`scanMachine.js#L380-L392`](../src/lib/scanMachine.js#L380-L392)
- **ปัญหา:** หลัง `await stopRecording()` / `await startRecording()` โค้ดใช้ patch โดยไม่ดูว่า `handleAutoStopped` เปลี่ยนเฟสไประหว่างนั้นหรือไม่ และ `handleAutoStopped` ยังทิ้ง `queuedOrder` โดยไม่มีข้อความแจ้ง
- **ฉากความเสียหาย (ยืนยันด้วยสคริปต์ — ภาคผนวก A):**
  - **P3:** auto-stop มาระหว่าง `stopping` ที่มี `ORD-2` รอคิว → พนักงานสแกน `ORD-2` ใหม่และเริ่มอัด → ผล stop ที่มาช้าทำให้ UI กลับเป็น `idle` ขณะ backend ยังอัด `ORD-2` → การสแกนจบกลายเป็นคำสั่งเริ่ม ได้ "already recording" และคลิปอัดต่อไปจนถึงกล่องถัดไป
  - **P5:** auto-stop มาระหว่าง `starting` → UI แสดง `recording` ขณะ backend ไม่ได้อัด
- **ข้อเสนอ:** เก็บ `syncEpoch` ไว้ก่อน `await` ถ้าค่าเปลี่ยนให้ reconcile กับ backend แทนการ patch เฟส/ออเดอร์ และแจ้งเมื่อออเดอร์ในคิวถูกทิ้ง

#### T11 — ตัวกันการสแกนซ้ำหลังสั่งจบหมดอายุระหว่างบันทึกไฟล์นาน

- **ไฟล์:** [`scanMachine.js#L94-L101`](../src/lib/scanMachine.js#L94-L101), [`scanMachine.js#L329-L341`](../src/lib/scanMachine.js#L329-L341)
- **ฉากความเสียหาย (ฉาก P1):** Finalize คลิป 4K บน HDD ใช้ 3 วินาที พนักงานเห็น "กำลังบันทึกไฟล์" จึงสแกน `ORD-1` ซ้ำหลังผ่านไป 2 วินาที → `start:ORD-1 stop start:ORD-1` ได้คลิปซ้ำ ซึ่งเป็นปัญหาเดียวกับ `R4` ในช่วงเวลาที่กว้างขึ้น
- **ข้อเสนอ:** ระหว่าง `stopping` ให้ปฏิเสธ `code === lastStopCode` เสมอ ไม่ขึ้นกับเวลา

#### T12 — `StartRecording` ที่ผู้เรียกหมดเวลาไปแล้วยังเริ่มอัดได้

- **ไฟล์:** [`recorder.rs#L2240-L2296`](../src-tauri/src/recorder.rs#L2240-L2296), [`recorder.rs#L747-L756`](../src-tauri/src/recorder.rs#L747-L756)
- **ปัญหา:** ตรวจ deadline เฉพาะก่อน `begin_sink_writer`, deadline ของ engine เท่ากับ timeout ของผู้เรียก (20 วินาที) และ `let _ = reply.send(Ok(()))` ไม่สนใจว่าส่งสำเร็จหรือไม่
- **ฉากความเสียหาย:** คำสั่งถูกหยิบที่วินาทีที่ 19.7 (คิวรอ finalize นาน) แล้วการสร้าง writer ใช้ 0.5 วินาที → UI ขึ้น "หมดเวลา" และกลับเป็น idle แต่ backend อัด `ORD-2` ต่อไปจนถึงกล่องถัดไป
- **ข้อเสนอ:** ถ้า `reply.send` ล้มเหลวให้ finalize ทันทีและส่ง event แจ้ง และตั้ง deadline ของ engine ให้เผื่อเวลา (timeout ของผู้เรียก − 3 วินาที)

#### T13 — คลิปที่ Finalize แล้วแต่ยังไม่ได้บันทึก DB ไม่ได้รับการป้องกันตอนปิดโปรแกรม/Sign out

- **ไฟล์:** [`recorder.rs#L649-L651`](../src-tauri/src/recorder.rs#L649-L651), [`lib.rs#L57`](../src-tauri/src/lib.rs#L57), [`lib.rs#L340`](../src-tauri/src/lib.rs#L340), [`commands.rs#L669-L673`](../src-tauri/src/commands.rs#L669-L673)
- **ปัญหา:** `is_recording_or_finalizing` ครอบเฉพาะช่วง Finalize + rename แต่ hash + บันทึก DB อาจใช้หลายสิบวินาที และระหว่างนั้นการปิดหน้าต่าง, `WM_QUERYENDSESSION` และ `RunEvent::Exit` ผ่านไปได้หมด
- **ผลกระทบ:** แถวไม่ถูกเขียน คลิปกลับมาจาก sidecar ตอนเปิดโปรแกรมครั้งถัดไป แต่ width/height/fps เป็น 0 และ `write_errors` หายไป
- **ข้อเสนอ:** เพิ่มตัวนับ "งานที่ยังบันทึกไม่เสร็จ" (นับตั้งแต่ Finalize จน `persist_completed` เสร็จ) ใส่ไว้ใน close guard และ shutdown subclass และให้การออกจากโปรแกรมรอ worker โดยมี timeout

#### T14 — UI รู้ว่าเกิด auto-stop ก็ต่อเมื่อ hash + บันทึก DB เสร็จแล้ว

- **ไฟล์:** [`recorder.rs#L2127-L2157`](../src-tauri/src/recorder.rs#L2127-L2157), [`commands.rs#L453-L476`](../src-tauri/src/commands.rs#L453-L476)
- **ผลกระทบ:** กรณี `max_duration` / `disk_low` / `format_changed` หน้าจอยังแสดงตัวจับเวลาการอัดอยู่อีก 30 วินาทีขึ้นไป แล้วการสแกนจบจะได้ "ยังไม่ได้เริ่มอัดวิดีโอ"
- **ข้อเสนอ:** ส่ง event เบา ๆ `recording-stopped {reason, order}` ทันทีใน `auto_stop_recording` ก่อนเข้าคิว แล้วค่อยส่ง event ผลการบันทึกตามมาภายหลัง

#### T15 — capture thread panic ยังทำให้คลิปที่เปิดอยู่เสีย (ส่วนที่เหลือของ `R31`)

- **ไฟล์:** [`recorder.rs#L572-L596`](../src-tauri/src/recorder.rs#L572-L596)
- **ปัญหา:** ตอน unwind `ActiveRecording` ถูก drop โดยไม่เรียก `Finalize` ทำให้ MP4 ไม่มี moov, thread ไม่ถูกเริ่มใหม่ และข้อความยังบอกให้กดเชื่อมต่อใหม่ (ซึ่งไม่ได้ผล)
- **ข้อเสนอ:** ใส่ `Drop` ที่ทำ Finalize + rename แบบ best-effort (ปิดไว้ในเส้นทางปกติ) และ respawn capture loop

#### T16 — ผู้ใช้ไม่ได้รับการบอกว่ารายงานและภาพหน้าจอจะเป็นสาธารณะและถอนคืนไม่ได้

- **ไฟล์:** [`ReportIssueDialog.jsx#L485`](../src/components/ReportIssueDialog.jsx#L485), [`ReportIssueDialog.jsx#L550-L600`](../src/components/ReportIssueDialog.jsx#L550-L600), [`issue_report.rs#L1327-L1340`](../src-tauri/src/issue_report.rs#L1327-L1340)
- **ปัญหา:**
  - ภาพหน้าจอไม่ถูกปิดบังข้อมูลเลย หน้าจอของแอปเองแสดงเลขออเดอร์และชื่อผู้แพ็ก ส่วนภาพจากกล้องอาจเห็นฉลากพัสดุที่มีชื่อ ที่อยู่ และเบอร์โทรลูกค้า
  - ไม่มีข้อความว่า Issue อ่านได้โดยทุกคนบนอินเทอร์เน็ต และ URL ของรูปจะยังใช้ได้ 180 วันแม้ลบ Issue แล้ว
  - ส่วน "ทุกอย่างที่จะถูกส่ง" ยุบไว้เป็นค่าเริ่มต้น และแสดงรูปแค่ชื่อกับขนาด
- **ข้อเสนอ:** แสดงข้อความชัด ๆ ว่า "รายงานจะเผยแพร่สาธารณะบน github.com" และมี checkbox ยินยอมว่า "รูปจะเป็นสาธารณะ 180 วัน" ทุกครั้งที่แนบรูป
- **เกี่ยวข้องกับ:** PDPA เพราะมีข้อมูลลูกค้าปลายทาง

#### T17 — การปิดบังข้อมูลใช้รายการที่ดึงจาก DB จึงพลาดกรณีที่น่าจะรั่วที่สุด

- **ไฟล์:** [`issue_report.rs#L2620-L2640`](../src-tauri/src/issue_report.rs#L2620-L2640), [`issue_report.rs#L1013-L1026`](../src-tauri/src/issue_report.rs#L1013-L1026), [`App.jsx#L1138-L1152`](../src/App.jsx#L1138-L1152), [`scanMachine.js#L125`](../src/lib/scanMachine.js#L125)
- **ปัญหา:**
  - **เลขออเดอร์ที่ยังไม่อยู่ใน DB ไม่ถูกปิดบัง** ได้แก่ รหัสที่กำลังอัด, รหัสที่รอคิวหรือถูกยกเลิก (อยู่ใน `ui.lastNotice`) และออเดอร์ที่ผู้ใช้พิมพ์ในคำอธิบายเพราะอัดไม่สำเร็จ ซึ่งเป็นกรณีที่คนน่าจะรายงานมากที่สุด
  - การเทียบตัวพิมพ์เล็ก/ใหญ่ต้องตรงกันเป๊ะ
  - **รหัสผ่าน CCTV:** `redact_url_credentials` ปิดเฉพาะ `user:pass@` แต่ URL แบบ `...video.cgi?user=admin&pwd=…` จะไปอยู่ใน `lastError` แล้วหลุดเข้า Issue สาธารณะ
  - `COMPUTERNAME`, ชื่อ station และโฟลเดอร์วิดีโอที่อยู่นอก profile (เช่น `D:\<ชื่อร้าน>`) ถูกส่งไปโดยไม่ปิดบัง
- **ข้อเสนอ:**
  - ปิดบังด้วยรูปแบบ (pattern) ของรหัสที่หน้าตาเหมือนออเดอร์ อย่างน้อยกับ `lastNotice`, `lastError` และคำอธิบาย
  - ปิดค่าของ query parameter `password|pwd|pass|token|key|auth` ใน URL ทุกตัว
  - ปิดหรือถามก่อนส่งชื่อเครื่องและ station

#### T18 — รายงานที่มีรูปอาจเกินขีดจำกัด CPU ของ Worker แผนฟรี

- **ไฟล์:** [`index.js#L186-L240`](../relay/cloudflare-worker/src/index.js#L186-L240), [`index.js#L862-L885`](../relay/cloudflare-worker/src/index.js#L862-L885)
- **ปัญหา:** `JSON.parse` ข้อมูลสูงสุด 6.5 MB แล้ว decode base64 สูงสุด 6 MB ด้วยลูป JS ที่เขียนเอง น่าจะเกิน CPU 10 ms ของแผนฟรี
- **ผลกระทบ:** ได้ error 1102 (ไม่ใช่ JSON) และแอปแสดงว่า "relay ล่ม" ทุกครั้งที่แนบรูป test รันบน Node จึงจับปัญหานี้ไม่ได้
- **ข้อเสนอ:** ใช้ `Uint8Array.fromBase64`/`atob`, ทดสอบกับ Worker ที่ deploy จริง หรือระบุในเอกสารว่าต้องใช้แผนเสียเงิน
- **ความมั่นใจ:** Plausible

#### T19 — ไม่มีแผนหมุนหรือกู้กุญแจ Ed25519 ของการอัปเดต

- **ไฟล์:** [`updater.rs#L110-L112`](../src-tauri/src/updater.rs#L110-L112), [`docs/05`](05-self-signed-code-signing.md)
- **ปัญหา:** แต่ละไบนารีเชื่อกุญแจได้ดอกเดียว ไม่มีกุญแจสำรอง วันหมดอายุ หรือการเพิกถอน
- **ผลกระทบ:**
  - กุญแจหาย → ทุกสถานีปฏิเสธ release ใหม่ และต้องติดตั้งใหม่ด้วยมือ
  - กุญแจรั่ว → ทางแก้เดียวคือ release ที่ลงนามด้วยกุญแจดอกเดิมนั้นเอง
- **ข้อเสนอ:** ฝังกุญแจที่ใช้งาน + กุญแจสำรองที่เก็บแบบ offline (ยอมรับทั้งสองดอก) และเขียนขั้นตอนเปลี่ยนกุญแจไว้ในเอกสาร

#### T20 — อัปเดตแบบ MSI ยังมีช่อง TOCTOU ของ `R18`

- **ไฟล์:** [`commands.rs#L1620-L1624`](../src-tauri/src/commands.rs#L1620-L1624), [`updater.rs#L1552-L1557`](../src-tauri/src/updater.rs#L1552-L1557), [`uninstall.rs#L367`](../src-tauri/src/uninstall.rs#L367)
- **ปัญหา:** `ShellExecuteExW` คืนค่าทันทีที่ msiexec เริ่มทำงาน ซึ่งปลดล็อกไฟล์แล้ว จากนั้น msiexec ค่อยเปิด `.msi` และขึ้น UAC เองในโหมด per-machine
- **ฉากโจมตี:** มัลแวร์ของผู้ใช้เดียวกันสลับ `.msi` ระหว่างที่หน้าต่าง UAC ขึ้นอยู่ แล้วได้สิทธิ์ admin
- **ข้อเสนอ:** ถือ lock จน process จบ (หรือใช้ `runas` ขณะยังล็อกอยู่) หรือย้ายไฟล์ไปไว้ในโฟลเดอร์ที่เขียนได้เฉพาะ admin และเซ็น MSI ด้วย Authenticode

#### T21 — smoke test ตื้น และห่วงโซ่การอัปเดตยังไม่เคยรันบน Windows

- **ไฟล์:** [`build-windows.yml#L596-L705`](../.github/workflows/build-windows.yml#L596-L705)
- **ปัญหา:**
  - เกณฑ์ "เปิดอยู่ได้ 5 วินาที" ผ่านได้แม้แอปขึ้นกล่อง error
  - ไม่เคยเปิดไบนารีจาก MSI
  - โหมด silent ข้าม NSIS hooks และติดตั้งแบบ per-machine จึงไม่ได้ทดสอบ per-user
  - ไม่มีการอัปเกรดจาก release ก่อนหน้า และไม่เคยเรียก `install_update`
- **ผลกระทบ:** เส้นทางที่สำคัญที่สุดต่อความปลอดภัย (signature → `WinVerifyTrust` → `/P /UPDATE /R` → MSI `/passive`) ไม่เคยถูกรันจริงเลย แต่ publish ไปแล้ว 6 release
- **ข้อเสนอ:** ใน smoke test ให้ติดตั้ง release ก่อนหน้าแล้วอัปเกรดไปเป็น draft ผ่านจุดเข้าสำหรับ test, ตรวจบรรทัด log ตอนเริ่มโปรแกรม และทำ `S63` ให้เสร็จก่อน publish

#### T22 — keyring ถูกเขียนทับเมื่ออ่านไม่สำเร็จ ทำให้กุญแจเก่าหายถาวร

- **ไฟล์:** [`integrity.rs#L144-L176`](../src-tauri/src/integrity.rs#L144-L176), [`integrity.rs#L366-L373`](../src-tauri/src/integrity.rs#L366-L373)
- **ปัญหา:** ความล้มเหลวใด ๆ ทั้ง stat/read/DPAPI/JSON คืนค่า `Vec::new()` แล้ว `save_keyring_entries` เขียนทับ `record-keyring.bin` ให้เหลือแค่กุญแจปัจจุบัน
- **ฉากความเสียหาย:** antivirus ล็อกไฟล์นานกว่า 200 ms ตอนบูต (หลังเคยหมุนกุญแจมาแล้ว) → record ที่ลงนามด้วยกุญแจเก่ากลายเป็น Invalid ถาวร
- **ข้อเสนอ:** เขียน keyring ใหม่เฉพาะเมื่อไม่พบไฟล์ (NotFound) หรือ parse สำเร็จ กรณีอื่นให้ย้ายไฟล์ออกไปแทนการเขียนทับ

#### T23 — กุญแจหายจริง (DPAPI master key หาย) → ทุกคลิปกลายเป็น "ถูกแก้ไข" และส่งออกไม่ได้

- **ไฟล์:** [`db.rs#L77-L86`](../src-tauri/src/db.rs#L77-L86), [`db.rs#L213-L219`](../src-tauri/src/db.rs#L213-L219), [`db.rs#L1664`](../src-tauri/src/db.rs#L1664), [`commands.rs#L859-L865`](../src-tauri/src/commands.rs#L859-L865)
- **ฉากที่เกิดได้:** รีเซ็ตรหัสผ่าน admin, ย้าย profile หรือย้ายเครื่อง
- **ผลกระทบ:**
  - keyring หายไปพร้อมกัน เพราะใช้ DPAPI ตัวเดียวกัน
  - ทุกคลิปขึ้น "ถูกแก้ไข" และส่งออกจากแอปไม่ได้
  - ทุกคลิปที่เคยปัก/ถอนหมุดถูกถือว่าปักหมุดอยู่ จึงไม่ถูกลบตามอายุ
  - สถานะ `Unverifiable` กลายเป็นโค้ดที่ไม่ได้ใช้
- **ข้อเสนอ:** แยก "key id ที่เคยเห็นใน `key_rotated` ที่ลงนามแล้วแต่ไม่อยู่ใน keyring" (Unverifiable: เตือน แต่ยอมให้ส่งออกหลังตรวจ SHA) ออกจาก "key id ที่ไม่เคยเห็น" (Invalid)

#### T24 — คลิปที่นำเข้าโดย reconcile ถูกลงนามเหมือนคลิปที่อัดจริง

- **ไฟล์:** [`db.rs#L1927-L1977`](../src-tauri/src/db.rs#L1927-L1977)
- **ปัญหา:** ผู้ที่เขียนโฟลเดอร์วิดีโอได้อย่างเดียว สามารถวาง mp4 ที่ตั้งชื่อถูกรูปแบบพร้อม `.pcam-meta.json` ที่ใส่ order/operator อะไรก็ได้ → ระบบลงนามด้วยกุญแจจริง → แสดงเป็น "Valid" มีแค่ audit action `reconcile_import` ที่ต่างออกไป และ UI ไม่ได้แสดงส่วนนั้น
- **ข้อเสนอ:** เก็บคอลัมน์ที่มา (recorded / reconciled / legacy) ไว้ใน MAC และแสดงป้ายแยกใน UI
- **ความมั่นใจ:** Plausible (เป็นเรื่องการออกแบบ)

#### T25 — หน้าประวัติซ่อนคลิปที่ไฟล์หายหรือถูกย้าย แทนที่จะแจ้ง (ผลข้างเคียงของ v1.0.17)

- **ไฟล์:** [`db.rs#L1154-L1212`](../src-tauri/src/db.rs#L1154-L1212), [`db.rs#L1281-L1314`](../src-tauri/src/db.rs#L1281-L1314), [`db.rs#L1906`](../src-tauri/src/db.rs#L1906)
- **ปัญหา:** `query_existing_videos` และ `video_calendar_on_disk` ตัดแถวที่หาไฟล์ไม่เจอทิ้งเงียบ ๆ:
  - ไฟล์หลักฐานที่ถูกลบโดยเจตนาหายไปจากรายการโดยไม่มีร่องรอย
  - ถอด USB drive แล้วประวัติทั้งหมดดูว่างเปล่า
  - คลิปที่คัดลอกไปโฟลเดอร์ใหม่ไม่ถูกชี้ใหม่ (เพราะ `has_rel_path` dedupe ด้วย `rel_path` อย่างเดียว) ทำให้ retention เลื่อนไปเรื่อย ๆ (เกี่ยวกับ `R28`)
- **ข้อเสนอ:** ส่งแถวกลับพร้อมธง `missing` (หรือทำมุมมอง "คลิปที่หาไฟล์ไม่เจอ") และชี้แถวไปยังโฟลเดอร์ปัจจุบันใหม่เมื่อเจอ `rel_path` เดียวกันและ SHA-256 ตรงกัน

#### T26 — ปฏิทิน stat ทุกแถวใน DB ทุกครั้งที่ refresh

- **ไฟล์:** [`db.rs#L1281-L1314`](../src-tauri/src/db.rs#L1281-L1314), [`App.jsx#L226-L229`](../src/App.jsx#L226-L229), [`App.jsx#L378-L389`](../src/App.jsx#L378-L389)
- **ปัญหา:** `list_video_dates` ถูกเรียกหลังบันทึกคลิปทุกครั้งและเมื่อหน้าต่างได้โฟกัส (throttle 1.2 วินาที) แต่ละครั้งเรียก `symlink_metadata` ทุกแถว ซึ่งบน Windows เปิด handle ต่อไฟล์ ที่ 30k–100k แถว ใช้ I/O หลายวินาทีระหว่างที่กำลังอัด
- **ข้อเสนอ:** รวมยอดใน SQL แล้วตรวจการมีอยู่ด้วย `read_dir` ครั้งเดียวต่อโฟลเดอร์วัน หรือ cache ไว้แล้ว invalidate เมื่อเกิด `videos-changed`
- **ความมั่นใจ:** ต้องวัดบน Windows

#### T27 — การลากวางรูปในหน้าต่างรายงานน่าจะใช้ไม่ได้บน Windows

- **ไฟล์:** [`lib.rs#L407-L413`](../src-tauri/src/lib.rs#L407-L413), [`ReportIssueDialog.jsx#L133-L137`](../src/components/ReportIssueDialog.jsx#L133-L137)
- **ปัญหา:** `WebviewBuilder` เปิด native drag-drop handler ของ Tauri ไว้เป็นค่าเริ่มต้น ซึ่งบน Windows ทำให้ `dataTransfer.files` ของ HTML5 ว่างเปล่า
- **ข้อเสนอ:** เรียก `.disable_drag_drop_handler()` (แล้วตรวจว่า `on_navigation` ยังบล็อก `file://`) หรือฟัง event drag-drop ของ Tauri แทน
- **ความมั่นใจ:** ต้องทดสอบบน Windows (`S74`)

#### T28 — reconnect กล้องที่เปิดช้าวนไม่จบ (`R43` ยังเปิด)

- **ไฟล์:** [`App.jsx#L692-L700`](../src/App.jsx#L692-L700)
- **ฉากความเสียหาย:** RTSP ที่ใช้เวลาเปิดเกิน 5 วินาทีไม่มีวันเชื่อมต่อสำเร็จ เพราะรอบถัดไปยกเลิกและปิดกล้องที่เพิ่งเปิด วนแบบนี้ 6 รอบแล้วเลิกไปเงียบ ๆ
- **ข้อเสนอ:** ไม่ตั้งเวลาใหม่ระหว่าง `reconnecting` และตั้งเวลารอบถัดไปหลังความพยายามครั้งก่อนจบแล้วเท่านั้น

#### T29 — license ยังไม่ครบ และ `THIRD_PARTY_NOTICES.md` ล้าสมัย (`R22` / `S64` ยังเปิด)

- **ปัญหา:**
  - ไม่ได้อัปเดตตั้งแต่ v1.0.14: ขาด `ed25519-dalek` 3.0.0, `curve25519-dalek`, `signature`, `subtle`, `fiat-crypto` และ `pin-project-lite` ยังเป็นเวอร์ชันเก่า
  - ยังไม่ได้ bundle notice ไปกับตัวติดตั้ง
  - ยังไม่มีซอร์ส FFmpeg หรือ written offer
- **ข้อเสนอ:** สร้าง notice ใน CI (`cargo-about`) และให้ CI fail เมื่อไม่ตรงกับ `Cargo.lock`

---

### 🟡 Low

| รหัส | เรื่อง | ไฟล์หลัก | สรุปปัญหา · ข้อเสนอ |
|---|---|---|---|
| `T30` | config degraded แล้วอัดลง DB/โฟลเดอร์ค่าเริ่มต้น | [`config.rs#L317-L337`](../src-tauri/src/config.rs#L317-L337), [`lib.rs#L275-L286`](../src-tauri/src/lib.rs#L275-L286) | คลิปของ session นั้นไม่อยู่ใน DB ที่ตั้งไว้ และ reconcile ไม่สแกนโฟลเดอร์นั้น · ห้ามอัด หรือถามผู้ใช้เมื่ออยู่ในโหมด degraded |
| `T31` | sidecar / temp ค้าง | [`recorder.rs#L1871-L1881`](../src-tauri/src/recorder.rs#L1871-L1881), [`retention.rs#L386-L470`](../src-tauri/src/retention.rs#L386-L470) | `.pcam-meta.json` ค้างเมื่อคลิปถูกย้ายไป `recovered/` และ `.pcam-meta-*.tmp` ค้างเมื่อ crash: ข้อมูลส่วนบุคคลอยู่เกินอายุเก็บ และโฟลเดอร์ว่างไม่ถูกลบ · ย้าย sidecar ตามคลิป และกวาดไฟล์ที่เกินอายุ |
| `T32` | ความทนทานของ worker บันทึกคลิป | [`recorder.rs#L388-L433`](../src-tauri/src/recorder.rs#L388-L433), [`recorder.rs#L762-L770`](../src-tauri/src/recorder.rs#L762-L770) | hash/DB ล้มเหลวในเส้นทางปกติแล้วไม่ retry; worker ไม่ `catch_unwind`; race ช่วงสั้นหลัง `recv_timeout` · retry แบบหน่วง, `catch_unwind`, `try_recv` อีกครั้งหลัง timeout |
| `T33` | event `stop_timeout` ที่มาช้ารีเซ็ต UI / ข้อความล้าสมัย | [`commands.rs#L468`](../src-tauri/src/commands.rs#L468), [`recorder.rs#L764`](../src-tauri/src/recorder.rs#L764) | ใช้ `recording-auto-stopped` ซ้ำ ทำให้ UI ที่กำลังอัดคลิปใหม่ถูกบังคับเป็น idle; ข้อความยังบอกให้รีสตาร์ท (ซึ่งจะไปขัดการบันทึกเบื้องหลัง) · แยก event และแก้ข้อความ |
| `T34` | รายการโหมดกล้องถูกจำกัด 128 รายการ | [`recorder.rs#L1372`](../src-tauri/src/recorder.rs#L1372) | กล้องที่มีหลายรูปแบบภาพ (เช่น Brio) อาจไม่ถูกพิจารณาโหมด 1080p/4K · วนจนเจอ `MF_E_NO_MORE_TYPES` |
| `T35` | การตรวจจับ hang/crash มีกรณีพิเศษ | [`issue_report.rs#L311-L315`](../src-tauri/src/issue_report.rs#L311-L315), [`issue_report.rs#L536-L545`](../src-tauri/src/issue_report.rs#L536-L545), [`lib.rs#L458-L472`](../src-tauri/src/lib.rs#L458-L472) | hang ก่อน sleep ค้างอยู่ใน `pending`; hang ที่หายแล้วบัง unclean exit; `RunEvent::Exit` รอ 30 วินาทีจนอาจถูกนับเป็น hang ตอนปิด |
| `T36` | sanitizer 3 ชุด / preview ไม่ใช่ payload จริง / ไม่มี idempotency | [`issue_report.rs#L1244`](../src-tauri/src/issue_report.rs#L1244), [`issueReport.js#L233`](../src/lib/issueReport.js#L233), [`index.js#L304`](../relay/cloudflare-worker/src/index.js#L304) | กฎชื่อไฟล์และขนาดถูกเขียนซ้ำ 3 ที่; preview ส่ง base64 ของรูปผ่าน IPC ทุกครั้งที่พิมพ์ (debounce 300 ms); relay ไม่สน `reportId` → timeout แล้วส่งซ้ำได้ Issue ซ้ำ |
| `T37` | decompression bomb ในตัวเลือกรูป | [`imageAttachment.js#L74-L105`](../src/lib/imageAttachment.js#L74-L105) | จำกัด 25 MB ที่ขนาดไฟล์ ไม่ใช่จำนวนพิกเซล → `drawImage` อาจทำ WebView2 renderer ล่มกลางกะ · ปฏิเสธเมื่อเกิน ~40 MP |
| `T38` | URL fallback ยาวเกินเมื่อเป็นภาษาไทย | [`issue_report.rs#L1991-L2024`](../src-tauri/src/issue_report.rs#L1991-L2024) | ภาษาไทยใช้ 9 ไบต์ต่อตัวอักษรหลัง encode ทำให้หัวข้ออย่างเดียวเกิน 1,900; กรณี `keep == 0` ยังคืน URL ยาวเกิน |
| `T39` | ตั้งค่ารายงานไม่มีการป้องกัน / รายละเอียด rate limit | [`IssueReportSettings.jsx`](../src/components/IssueReportSettings.jsx), [`index.js#L809`](../relay/cloudflare-worker/src/index.js#L809), [`index.js#L987`](../relay/cloudflare-worker/src/index.js#L987) | พนักงานปิดการปิดบังข้อมูลหรือชี้ endpoint ไปโฮสต์ HTTPS ใดก็ได้; `Retry-After` 600 แต่ binding ใช้ 60; retry โดยไม่ใส่ labels ทุกครั้งที่ได้ 403 |
| `T40` | build/ตัวอัปเดตรายการย่อย | [`build-windows.yml#L164-L176`](../.github/workflows/build-windows.yml#L164-L176), [`updater.rs#L41-L56`](../src-tauri/src/updater.rs#L41-L56), [`updater.rs#L715-L724`](../src-tauri/src/updater.rs#L715-L724) | tag build ที่ไม่มีตัวแปร public key ได้ไบนารีที่ปิดการอัปเดตถาวร (เกิดแล้วกับ v1.0.15); thumbprint ที่มี `-` ผ่าน CI แต่ถูกทิ้งใน Rust; install method ที่ไม่รู้จัก fallback ไป NSIS (ติดตั้งซ้อนกับ MSI) |
| `T41` | `key_rotated` ล้มเหลวเงียบ / import legacy ไม่ตรวจ layout | [`lib.rs#L288`](../src-tauri/src/lib.rs#L288), [`db.rs#L1800-L1826`](../src-tauri/src/db.rs#L1800-L1826) | `let _ = db.log_event("key_rotated", ...)`; JSON ใด ๆ ที่ root นำเข้า mp4/webm ได้ แล้ว retention ลบทิ้ง (ช่องที่เหลือของ `R2`) |
| `T42` | Kedmanee แปลงข้อความผสมผิด | [`kedmanee.js#L157-L167`](../src/lib/kedmanee.js#L157-L167) | `ORD-123 ส่งด่วน` → `ORD3123 lj'fj;o` (QR ที่มีภาษาไทยถูกเขียนใหม่เงียบ ๆ); ไม่ตรวจ CapsLock บนผลลัพธ์ที่แปลงแล้ว · แปลงเฉพาะเมื่อไม่มี `[A-Za-z]` และทุกตัวอักษรอยู่ในตาราง ถ้าไม่เข้าเงื่อนไขให้ปฏิเสธพร้อมเตือน |
| `T43` | ประวัติหดเหลือ 200 / runtime info ล้มเหลวแล้วเปิดกล้องผิด | [`App.jsx#L875-L877`](../src/App.jsx#L875-L877), [`App.jsx#L438-L442`](../src/App.jsx#L438-L442) | refresh เงียบ ๆ ตัดรายการที่โหลดไว้ 250 แถวให้เหลือ 200; `get_runtime_info` ล้มเหลวแต่ `runtimeLoaded=true` → สถานี CCTV ไปเปิด USB · retry และบล็อกการเปิดกล้องจนโหลดสำเร็จ |
| `T44` | เอกสาร/TODO ไม่ตรงความจริง | [`README.md#L46-L54`](../README.md), [`docs/01`](01-requirements.md), [`docs/02`](02-architecture.md), [`docs/05#L26`](05-self-signed-code-signing.md), [`TODO.md`](../TODO.md), [`WORKLOG.md`](../WORKLOG.md) | README ยังบอกว่าแก้ repo อัปเดตได้, ตรวจแค่ SHA-256 และให้ดู Digital Signature (ซึ่งไม่มี); `docs/05` บอกว่ามี reviewer และมีคำสั่ง `verify` ที่ไม่มี argument (ซึ่ง throw); `S61` ติ๊กแล้วทั้งที่ส่งตั้งค่า GitHub ยังไม่ทำ + ระบุ `cargo-audit =0.22.2` (จริงคือ 0.23.0); `S44b` ยังไม่ติ๊ก; `S79` ติ๊กแต่ไฟล์ไม่ถูก track; `AGENTS.md`/`docs/04` ยังเป็น `YYYY/MM/DD` และ `tauri-plugin-updater`; RULES ยังกำหนดแค่ `npm test`; WORKLOG รูปแบบผิด/สลับลำดับ |
| `T45` | `.gitignore` และโฟลเดอร์ `.claude/` | [`.gitignore`](../.gitignore) | `.claude/settings.local.json` ถูก ignore จาก global gitignore เท่านั้น; มี allow rule `Bash(gh api *)` ที่รวมคำสั่งเขียน (`-X POST/DELETE`) ด้วย ควรจำกัดให้เป็น GET; `.dev.vars`, `.wrangler/`, `.env.*` (ไฟล์ secret ของ Wrangler) ยังไม่ถูก ignore |
| `T46` | ความสะอาดของ repo/CI | การตั้งค่า GitHub, [`Cargo.toml`](../src-tauri/Cargo.toml) | `TAURI_SIGNING_*` ยังค้าง; ไม่มี `rust-toolchain.toml`/`rust-version` ทั้งที่ใช้ `as_chunks` (ต้องใช้ Rust 1.88+); release build ใช้ `rust-cache`; `cargo-audit` ถูก build ใหม่ทุกรอบ (~6.5 นาที); `sha2` ซ้ำ 0.10/0.11 |
| `T47` | รายการ Low เดิมที่ยังเปิด | ดู §3 | `R14`, `R26–R30`, `R34–R36`, `R44–R50`, `R57` (`S65`–`S67` ยังเปิด) |

### ℹ️ Info

| รหัส | เรื่อง | สรุป |
|---|---|---|
| `T48` | ขนาดไฟล์และโค้ดที่ไม่ได้ใช้ | `issue_report.rs` 4,528 บรรทัด (incident, watchdog, Win32 sysinfo, redaction, base64 เขียนเอง, HTTP client 2 ตัว, 9 คำสั่ง); `db.rs` 3,115; `recorder.rs` 2,981; `App.jsx` 1,378 (41 `useState`); ไม่ได้ใช้: `saveWorkUrl`, `isEflowUrl`, `syncFromRuntimeInfo`, `set_completion_callback` (ใช้แค่ใน test) |
| `T49` | ช่องว่างของ test | ยังไม่มี test ของ:<br>• ฉาก P1/P2/P3/P5<br>• Kedmanee ข้อความผสม<br>• `imageAttachment.js` / `ReportIssueDialog.jsx` / component<br>• migration จาก DB v2 ที่มีแถวลงนาม<br>• `user_version` reset, id ติดลบ, audit log ว่าง, keyring เสีย<br>• การ neutralize markdown ใน relay, การล้าง KV เมื่อ GitHub ล้มเหลว<br>• เส้นทาง production ของ `handle_auto_stopped`, `StartRecording` ที่ reply หลุด |
| `T50` | สถานีเวอร์ชันเก่าและความเป็นส่วนตัว | สถานีที่ยังใช้ ≤ v1.0.14 มีตัวอัปเดตแบบตรวจแค่ SHA-256 และจะติดตั้ง release ล่าสุดเสมอ; v1.0.15 ปิดการอัปเดตในแอปถาวร → ต้องอัปเกรดสถานีเหล่านี้ด้วยมือ; อีก 11 commit ใช้อีเมลส่วนตัว (`R55` ยังเปิด) |
| `T51` | โค้ดปรับขนาดหน้าต่างซ้ำกับฟีเจอร์ของ Tauri | [`lib.rs#L228-L243`](../src-tauri/src/lib.rs#L228-L243) ประมาณกรอบหน้าต่างเอง 16×40 px แต่ Tauri 2.13 มี `WindowBuilder::prevent_overflow()` ที่ใช้ `AdjustWindowRect` จริงอยู่แล้ว |

---

## 5. สิ่งที่ทำได้ดีอยู่แล้ว

- **ตัวอัปเดต (ฝั่งโค้ด):**
  - ปิดการติดตั้งเมื่อไม่มีกุญแจหรือ thumbprint (fail closed)
  - ลายเซ็น Ed25519 ครอบ `version=` และยอมเฉพาะเวอร์ชันที่ใหม่กว่า
  - NSIS ถือ lock ไฟล์ตั้งแต่ hash จนรัน
  - ใช้ `connect_timeout` + `read_timeout` และจำกัดขนาดคำตอบ
  - สคริปต์ `sign` ปฏิเสธกุญแจที่ไม่ตรงกับตัวแปรของ repo
- **การเก็บรักษาและไฟล์ตั้งค่า:** `R2`, `R3` และ `R17` แก้ครบพร้อม test
- **`WM_QUERYENDSESSION` subclass:**
  - ติดตั้งบน thread ของหน้าต่าง และคืน `Arc` ที่ `WM_NCDESTROY`
  - เรียก `DefSubclassProc` ทุกครั้ง
  - การรอใน `WM_ENDSESSION` ไม่ deadlock
- **Background finalize + sidecar:**
  - `insert_video` upsert ด้วย `rel_path` และ reconcile ข้ามไฟล์ที่อายุน้อยกว่า 120 วินาที จึงไม่เกิดแถวซ้ำ
- **ฝั่งแอปของระบบรายงานปัญหา:**
  - token เก็บด้วย DPAPI ไม่คืนค่าให้ UI และไม่ลง log
  - intake key ส่งไปเฉพาะ endpoint ที่ฝังไว้หรือมาจาก env
  - HTTPS-only และไม่ตาม redirect; API GitHub ถูก pin ไว้ที่ `api.github.com`
  - `@` ถูกทำให้เป็นข้อความธรรมดาและ code fence ถูก escape
  - ไฟล์ incident ใช้ id ที่ตรวจแล้ว + เขียนแบบ atomic + ไม่ตาม symlink
  - ถอนการติดตั้งแล้วลบ token/incident/report
- **ฝั่ง relay ที่ถูกต้อง:**
  - route รูปใช้ regex `[0-9a-f-]{32,64}\.(png|jpg|webp)` (ไม่มี path traversal)
  - `nosniff` + CSP `default-src 'none'; sandbox`
  - ตรวจขนาด body บน stream จริง
  - labels เป็น allowlist และ repo ถูก pin ฝั่ง server
  - ไม่มี CORS จึงไม่มีหน้าเว็บอื่นยิงเข้ามาได้
- **Frontend:**
  - ฉาก A1–A5 ผ่าน
  - listener ถูก cleanup ถูกต้องภายใต้ StrictMode
  - ไม่มี inline style / `eval` / `dangerouslySetInnerHTML`
  - `data:` อยู่ใน `img-src` ของ CSP
  - footer ไม่ตัดสระ/วรรณยุกต์
- **CI:**
  - `--locked` ทุก step และ pin `cargo-audit` 0.23.0 + `--deny unsound --deny yanked`
  - มี `concurrency` / `timeout-minutes`
  - action SHA ตรงกับ upstream
  - รายชื่อคำสั่ง IPC ตรงกันทั้ง 33 คำสั่งใน `build.rs`, `capabilities`, `generate_handler!` และ `docs/03`
- **ความปลอดภัยของ repo:** ไม่พบ secret ใน repo (กุญแจ Ed25519 ที่อยู่ใน test เป็น test vector จาก RFC 8032)

---

## 6. แผนปรับปรุง

ขนาดงาน: S = ไม่เกินครึ่งวัน, M = 1–2 วัน, L = มากกว่านั้น · รายการ TODO ใหม่คือ `S80–S95` ใน [`TODO.md`](../TODO.md) · รายการเดิมที่ยังเปิด (`S63–S71`, `S74`, `S78`) ยังคงอยู่

### Phase 0 — ด่วน (ก่อน commit งาน `S79` และก่อนออกเวอร์ชันถัดไป)

| TODO | งาน | ข้อค้นพบ | ขนาด | เกณฑ์ว่าเสร็จ |
|---|---|---|---|---|
| `S80` | แก้ clippy 2 จุดในงาน `S79`, เพิ่ม test ของ `imageAttachment.js`, track ไฟล์, ติ๊ก `S79` ใหม่หลัง commit + test จริง | `T7` | S | `cargo clippy --locked --all-targets -- -D warnings` และ `cargo xwin clippy` ผ่าน |
| `S81` | **(เจ้าของตั้งค่าบน GitHub)** reviewer + tag rule `v*` ของ `windows-signing`, tag ruleset, immutable releases, branch protection `main`, `REQUIRE_SIGNED_RELEASE=true`, ลบ `TAURI_SIGNING_*` · **(โค้ด)** `sign_release` ลงนามเฉพาะ tag ที่ตรงกับเวอร์ชัน, tag build fail เมื่อไม่มี public key/`.sig`, normalize thumbprint | `T3`, `T40`, `T46` | S | `gh api` แสดง protection ครบ · dispatch จาก branch แล้วไม่ได้ `.sig` |
| `S82` | เสริมความปลอดภัย relay: GitHub App แทน PAT, neutralize `@`/ลิงก์/ชื่อไฟล์ + แบนเนอร์, เพดานรวมต่อวัน (native binding/KV), เขียน KV หลังสร้าง Issue + ลบเมื่อล้มเหลว, parse/re-encode รูป, ลด TTL, บังคับ key ตอนแนบรูป, route ลบของเจ้าของ, decode base64 แบบ native — **ระหว่างนี้ถอด binding KV ออกจาก Worker ที่ deploy อยู่** และให้ `wrangler.toml` ใน repo ตรงกับค่าที่ deploy | `T1`, `T2`, `T18`, `T39` | M–L | test ของ relay ครอบคลุมทุกข้อ + ทดสอบกับ Worker จริง (CPU) |
| `S83` | ความยินยอมและการปิดบังข้อมูลของรายงาน: ข้อความว่าเป็นสาธารณะ, checkbox ยินยอมเมื่อแนบรูป, ปิดบังด้วย pattern ของออเดอร์ + query credential + ชื่อเครื่อง/สถานี, preview แสดงเนื้อหาที่ส่งจริง | `T16`, `T17`, `T36` | M | test redaction ของออเดอร์ที่ไม่อยู่ใน DB และ `?pwd=` |
| `S84` | state machine การสแกน: ห้าม modal อัตโนมัติบนหน้าสถานี, epoch guard หลัง `await`, ปฏิเสธ `lastStopCode` ตลอด `stopping`, แจ้งเมื่อออเดอร์ในคิวถูกทิ้ง, Kedmanee แปลงเฉพาะข้อความที่เป็นไทยล้วน | `T9`, `T10`, `T11`, `T42` | M | ฉาก P1/P2/P3/P5 + ข้อความผสมเป็น regression test ที่ผ่าน |
| `S85` | กลับไปใช้ basic video processing หรือเลือก native mode ของอุปกรณ์อย่างชัดเจน + ตรวจ current native type + วนจนเจอ `MF_E_NO_MORE_TYPES` | `T4`, `T34` | M | ทดสอบกับกล้องจริงอย่างน้อย 2 รุ่นใน `S63` |
| `S86` | ลายเซ็นข้อมูลรุ่น 2: MAC ครอบ `id`, สร้าง cutoff เฉพาะเมื่อ DB ยังไม่เคยลงนาม + audit entry, high-water mark ของ audit, log ว่าง = Invalid, ตรวจเทียบ `record` entry, keyring ไม่เขียนทับ, แยก Unverifiable ออกจาก Invalid, เก็บที่มาของคลิป, `key_rotated` ต้องสำเร็จ | `T5`, `T6`, `T8`, `T22`, `T23`, `T24`, `T41` | L | test ฉากโจมตีทุกแบบใน `T5`/`T6`/`T8` + migration จาก DB v1.0.14 และ v1.0.20 |

### Phase 1 — ภายใน 1–2 สัปดาห์

| TODO | งาน | ข้อค้นพบ | ขนาด |
|---|---|---|---|
| `S87` | ความทนทานของ recorder:<br>• reply ของ `StartRecording` หลุด → finalize<br>• deadline เผื่อเวลา<br>• ตัวนับงานที่ยังบันทึกไม่เสร็จใน close guard/shutdown<br>• event `recording-stopped` ทันที<br>• retry hash/DB<br>• worker `catch_unwind`<br>• `Drop` ที่ Finalize + respawn<br>• `try_recv` หลัง timeout<br>• แยก event บันทึกช้า<br>• กวาด sidecar | `T12–T15`, `T31–T33` | M–L |
| `S88` | ตัวอัปเดต: กุญแจสำรอง offline, MSI ถือ lock/ย้ายไปโฟลเดอร์ admin-only, ปฏิเสธ install method ที่ไม่รู้จัก, ถอน MSI แล้วลบ token | `T19`, `T20`, `T40` | M |
| `S89` | ประวัติ: ธง `missing` แทนการซ่อน, ชี้แถวที่ถูกย้ายใหม่ (SHA ตรง), ปฏิทินรวมยอดใน SQL, ไม่ตัดรายการเหลือ 200, config degraded ห้ามอัด, retry runtime info | `T25`, `T26`, `T30`, `T43` | M |
| `S90` | UX ของรายงาน: drag-drop handler, จำกัดจำนวนพิกเซล, ความยาว URL, ป้องกันการตั้งค่ารายงาน, idempotency ด้วย `reportId`, ค่าคงที่ร่วม + contract test, hang/crash detection | `T27`, `T35–T39` | M |
| `S91` | reconnect ไม่วน (`R43`) และคงงาน Low ของหน้าจอที่เหลือไว้ใน `S67` | `T28` | S |

### Phase 2 — ทดสอบบน Windows จริง (เงื่อนไขก่อน publish release)

| TODO | งาน | ข้อค้นพบ | ขนาด |
|---|---|---|---|
| `S92` | smoke test ลึกขึ้น: ติดตั้ง release ก่อนหน้า → อัปเกรดเป็น draft ผ่านเส้นทางของตัวอัปเดต, ตรวจบรรทัด log, เปิดไบนารีจาก MSI, ทดสอบ per-user, ตรวจว่ามีกุญแจฝังอยู่ในไบนารี | `T21` | M |
| (เดิม) `S63`, `S74`, `S78` | ชุดทดสอบบนสถานีจริง เพิ่มหัวข้อ: กล้อง USB ด้วย advanced/basic processing (`T4`), modal หลังจบคลิป (`T9`), ปิดเครื่องระหว่าง hash (`T13`), drag-drop รูป (`T27`), RTSP เปิดช้า (`T28`), MSI update (`T20`) | — | M |

### Phase 3 — ระยะกลาง

| TODO | งาน | ข้อค้นพบ | ขนาด |
|---|---|---|---|
| `S93` | ทำเอกสาร/TODO/WORKLOG ให้ตรงกับความจริง (README การอัปเดต, `docs/01`/`02`/`05`, `AGENTS.md`, `docs/04`, RULES รวม `cargo test`/clippy, แก้สถานะ `S44b`/`S61`/`S79`) + `.gitignore` (`.claude/settings.local.json`, `.dev.vars`, `.wrangler/`, `.env.*`) + จำกัด allow rule ของ `gh api` | `T44`, `T45` | S |
| (เดิม) `S64` | license + `THIRD_PARTY_NOTICES` อัตโนมัติใน CI | `T29` | M |
| (เดิม) `S65`–`S67` | งาน Low ที่เหลือของรอบ 8 | `T47` | M |
| `S94` | แผนอัปเกรดสถานีเวอร์ชันเก่า (≤ v1.0.15) ด้วยมือ + ตัดสินใจเรื่องอีเมลใน commit | `T50` | S |

### Phase 4 — ระยะยาว

| TODO | งาน | ข้อค้นพบ | ขนาด |
|---|---|---|---|
| `S95` | แยก `issue_report.rs` เป็นโมดูล (`incidents`, `watchdog`, `redact`, `report`, `attachments`, `submit`) และเติม test ตาม `T49` | `T48`, `T49` | L |
| (เดิม) `S69`, `S70` | refactor `App.jsx`/`recorder.rs`/`commands.rs`/`db.rs` + อัปเกรด dependency (`sha2` 0.11, `windows` 0.62, `axum` 0.8) | `T48`, `T46` | L |

### การตัดสินใจที่ต้องได้จากเจ้าของโปรเจกต์

| # | เรื่อง | ทางเลือก | ผลต่อแผน |
|---|---|---|---|
| D8 | ตัวตนที่ relay ใช้สร้าง Issue | (ก) GitHub App (bot) (ข) PAT แบบ fine-grained ของบัญชีแยก (ค) คง PAT เดิม | `S82` |
| D9 | relay สาธารณะแบบไม่ยืนยันตัวตน | (ก) คงไว้ + เพดานรายวัน (ข) ต้องมี token ต่อสถานี (ค) ปิด relay แล้วใช้ export log + เปิดเบราว์เซอร์ | `S82`, `T1` |
| D10 | รูปแนบบน repo สาธารณะ | (ก) ปิดฟีเจอร์ (ข) เปิดพร้อมความยินยอม + TTL สั้น (ค) ส่งไปที่ส่วนตัว (repo/storage ที่ไม่สาธารณะ) | `S82`, `S83` |
| D11 | การประมวลผลวิดีโอของกล้อง USB | (ก) กลับไปใช้ basic ทันที (ข) เลือก native mode เองแล้วทดสอบ | `S85` |
| D12 | เงื่อนไขก่อน publish release | (ก) ต้องผ่าน `S63` บนสถานีจริงทุกครั้ง (ข) เฉพาะ release ที่แตะ recorder/updater | `S81`, `S92` |
| D13 | สถานีเวอร์ชันเก่า | วิธีและกำหนดเวลาอัปเกรดสถานี ≤ v1.0.15 ด้วยมือ | `S94` |

---

## ภาคผนวก A — ฉากทดสอบการสแกนรอบ 9

**วิธีทดสอบ:** สคริปต์ Node เรียก `createScanController` และ `kedmanee.js` ตัวจริง กับ backend จำลองดังนี้
- มีช่องอัดเดียว และปฏิเสธการเริ่มขณะอัดอยู่
- `stop_recording` ถูกหน่วงด้วย gate
- ใช้นาฬิกาจำลอง

ผลด้านล่างเป็นผลรันจริงในรอบนี้

| ฉาก | ลำดับเหตุการณ์ | ผลที่ได้ (IPC / สถานะสุดท้าย) | ผลที่ควรเป็น |
|---|---|---|---|
| A1 (รอบ 8 ฉาก 1) | จบ `ORD-1` แล้ว `ORD-1` ซ้ำหลัง 300 ms | `start:ORD-1 stop` · idle + "สแกนซ้ำ — ข้าม…" | ✅ ตรง |
| A2 (ฉาก 2) | อัด `ORD-1` แล้วสแกน `ORD-2` | `start:ORD-1 stop` · idle + "กรุณาสแกน ORD-2 อีกครั้ง" | ✅ ตรง (D3 ข) |
| A3 (ฉาก 3) | `ORD-2` ในคิวเริ่มแล้ว สแกน `ORD-2` ซ้ำหลัง 500 ms | `… start:ORD-2` · ยังอัด `ORD-2` | ✅ ตรง |
| A4 (ฉาก 4) | `ORD-3` หลัง `ORD-2` ในคิวเริ่มแล้ว | `… start:ORD-2 stop` · idle + ข้อความ D3 | ✅ ตรง |
| A5 (ฉาก 5) | runtime info `null` ที่มาช้า | ยังอัด `ORD-1` | ✅ ตรง |
| **P1** | สแกน `ORD-1` ซ้ำ 2 วินาทีระหว่าง stop ที่ช้า | `start:ORD-1 stop start:ORD-1` · **อัด `ORD-1` ซ้ำ** | idle + "สแกนซ้ำ" (`T11`) |
| **P2** | auto-stop ระหว่าง `stopping` ที่มี `ORD-2` ในคิว → สแกน `ORD-2` ใหม่ → stop ที่มาช้า reject | `start:ORD-1 stop start:ORD-2` · อัด `ORD-2` + error ปลอม "จบคลิปไม่สำเร็จ: not recording" | ไม่มี error ปลอม และแจ้งว่าคิวถูกทิ้ง (`T10`) |
| **P3** | เหมือน P2 แต่ stop ที่มาช้า resolve | UI **idle** ขณะ backend อัด `ORD-2` → สแกน `ORD-2` ได้ `start:ORD-2` → "already recording" | UI ยังเป็น recording `ORD-2` (`T10`) |
| P4 | stop ล้มเหลว (ยังอัดอยู่) โดยมี `ORD-2` ในคิว | อัด `ORD-1` + error แต่คิวถูกล้างโดยไม่แจ้ง | แจ้งว่า `ORD-2` ถูกทิ้ง |
| **P5** | auto-stop ระหว่าง `starting` | UI **recording** ขณะ backend ไม่ได้อัด | reconcile กับ backend (`T10`) |
| P7 | `ORD-1` ×3 ห่างกัน 0 ms | `start:ORD-1` ครั้งเดียว | ✅ ตรง |
| Kedmanee | `ฯฑฏขๅ/-` | `ORD-123` + เตือน | ✅ ตรง |
| Kedmanee | `ORD-123 ส่งด่วน` | `ORD3123 lj'fj;o` | ปฏิเสธ/เตือน ไม่แปลง (`T42`) |
| Kedmanee | `TH-ผผ12` | `TH3zz12` | ปฏิเสธ/เตือน (`T42`) |

---

*รายงานนี้จัดทำเพื่อการตรวจสอบและวางแผนเท่านั้น ไม่ได้แก้โค้ด*
- *ข้อที่ระบุว่า "ต้องทดสอบบน Windows" ยังไม่ได้ทดสอบบนเครื่อง กล้อง หรือเครื่องสแกนจริง*
- *ข้อที่เกี่ยวกับการตั้งค่า GitHub ตรวจด้วย `gh` แบบอ่านอย่างเดียว ณ วันที่รีวิว*
- *ไม่มีการส่งคำขอใด ๆ ไปยัง relay ที่ deploy อยู่*

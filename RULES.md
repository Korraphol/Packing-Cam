# กฎการทำงาน (RULES.md)

> อ่านไฟล์นี้ → [`AGENTS.md`](AGENTS.md) → [`TODO.md`](TODO.md) ก่อนเริ่มงานทุกครั้ง
> บันทึกงานลง [`WORKLOG.md`](WORKLOG.md) ก่อนปิดงาน

## กฎหลัก 3 ข้อ

### 1. อ่านกฎก่อนทำ
- อ่าน `RULES.md` → `AGENTS.md` → `TODO.md`
- ไม่เข้าใจข้อไหนให้ถาม อย่าเดา
- ห้ามแก้ไฟล์ของโปรเจกต์อื่นในเครื่อง

### 2. ต้องมี log ทุกครั้ง
- งานทุกชิ้นต้องมีบรรทัดใน `WORKLOG.md`
- รูปแบบ: `## [YYYY-MM-DD] ใคร | ทำอะไร — ผล`
- `WORKLOG.md` เป็น append-only (รายการใหม่สุดอยู่ล่างสุด ห้ามแทรกกลางหรือลบของเก่า)

### 3. ทดสอบจริงก่อนขึ้นระบบ
- รันชุดตรวจให้ผ่านจริงทั้งหมด:
  - `npm test` (รวม `scripts/check-notices.test.mjs`)
  - `npm run test:relay`
  - `npm run build`
  - `cargo test --manifest-path src-tauri/Cargo.toml --locked`
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` (และ `cargo xwin clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings` เมื่อพัฒนาบน macOS/Linux)
- test หรือ clippy ตก = ห้าม deploy
- ถ้ายังไม่มี test ให้เพิ่มหลักฐานผลรันจริงใน `WORKLOG.md`

## Definition of Done

- [ ] งานตรงกับ `TODO.md`
- [ ] test, build และ clippy (`-D warnings`) ผ่านจริง
- [ ] มี log ใน `WORKLOG.md`
- [ ] ไม่มี secret/token/ข้อมูลส่วนตัว hardcode
- [ ] อัปเดตสถานะใน `TODO.md`

## ข้อห้าม

- ⛔ ห้ามเดาโดเมน สแตก หรือฐานข้อมูล — P0 ต้องได้คำตอบจากเจ้าของโปรเจกต์ก่อน
- ⛔ หน้าเว็บห้ามเขียนไฟล์เอง — ต้องผ่าน API
- ⛔ ห้าม commit ภาพจริง/ข้อมูลลูกค้าเข้า repo
- ⛔ ห้ามใช้ `sudo` หรือขอรหัสผ่านในแชท
- ⛔ ห้ามใส่คำสั่งที่ยังไม่ทดสอบลงเอกสาร

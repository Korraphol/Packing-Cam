# Packing Cam (Desktop Edition)

โปรแกรมเดสก์ท็อปสำหรับสถานีแพ็กสินค้าบน **Windows 10 / Windows 11 (64-bit x86_64)** — เปิดกล้องเว็บแคม/USB, สแกนบาร์โค้ด/QR เพื่อเริ่ม–จบคลิปอัดวิดีโอ H.264 MP4 ลงเครื่อง และจัดเก็บ metadata ใน SQLite พร้อมตรวจย้อนหลังได้ทันที

**ฟีเจอร์หลัก:** Native Windows Media Foundation capture/encoding (ไม่ต้องลง Node.js หรือ FFmpeg เพิ่ม) · เลือกกล้อง ปรับความละเอียด 720p–4K และ FPS 15–60 · แท็บตั้งค่า (operator, station, ที่เก็บไฟล์วิดีโอ, ลิงก์เว็บงาน HTTPS) · เลือกโฟลเดอร์ติดตั้งและโฟลเดอร์เก็บวิดีโอได้ตอนติดตั้ง NSIS และเปลี่ยนภายหลังได้ · ระบบเช็กและอัปเดตเวอร์ชันอัตโนมัติ (Tauri Updater + Ed25519) และตัวถอนการติดตั้ง (Uninstall) ที่คงไฟล์วิดีโอ/SQLite ไว้เสมอ · ปักหมุดกันลบ + ลบอัตโนมัติหลัง 30 วัน · คำนวณ SHA-256 ทุกคลิป · เปิดหน้าต่างเว็บงานแยกแบบ unprivileged สำหรับระบบ EFLOW (`cloudapp.eflowsys.com`)

> สถานะ: **v1.0.6 Desktop-only** · ผ่านการปรับปรุงความปลอดภัยตาม [`docs/06-security-review.md`](docs/06-security-review.md)

## การติดตั้งใช้งาน (Windows 10/11 64-bit)

1. ดาวน์โหลดตัวติดตั้ง `.exe` (NSIS) หรือ `.msi` (WiX) จากหน้า **GitHub Releases**
2. หากองค์กรใช้ใบรับรองภายใน (`.cer`) ให้ติดตั้งก่อนตาม [`docs/05-self-signed-code-signing.md`](docs/05-self-signed-code-signing.md)
3. เปิด **Packing Cam** → ไปที่แท็บ **ตั้งค่า**:
   - เลือกกล้อง, ความละเอียด, FPS, ชื่อผู้บันทึก/สถานี
   - กำหนดหรือเปลี่ยนโฟลเดอร์เก็บไฟล์วิดีโอได้ตลอดเวลา (คลิปเก่ายังเล่นได้)
   - ใส่ URL เว็บงาน (`https://...`) หากใช้ **EFLOW (`cloudapp.eflowsys.com`)** กดปุ่ม **เปิดหน้าต่างเว็บงาน** เพื่อให้คุกกี้และเซสชันล็อกอินทำงานแบบ first-party

## คำสั่งสำหรับนักพัฒนา

| คำสั่ง | ทำอะไร |
|---|---|
| `npm install` | ติดตั้ง dependencies ฝั่ง React/Vite/Tauri CLI |
| `npm test` | รัน frontend unit tests (`src/lib/*.test.js`) |
| `npm run build` | build static UI ลง `dist/` |
| `cargo test --manifest-path src-tauri/Cargo.toml` | รัน Rust backend unit tests |
| `npx --no-install tauri build --target x86_64-pc-windows-msvc` | สร้างตัวติดตั้ง `.exe` / `.msi` บน Windows 64-bit |

หรือสั่ง build และออก Release อัตโนมัติบน GitHub Actions (`windows-latest`) ผ่าน [`.github/workflows/build-windows.yml`](.github/workflows/build-windows.yml)

## เอกสาร

- [Requirements](docs/01-requirements.md) · [Architecture](docs/02-architecture.md) · [Tauri Commands & Media Contract](docs/03-api.md)
- [แผนพอร์ต Windows 64-bit (Rust + Tauri v2)](docs/04-windows-rust-port-plan.md)
- [คู่มือ Self-Signed Code Signing ใช้ภายในองค์กร](docs/05-self-signed-code-signing.md)
- [คู่มือระบบอัปเดตอัตโนมัติและถอนการติดตั้ง](docs/09-auto-updater-and-uninstall.md)
- [Security & Code Review](docs/06-security-review.md)

## โครงสร้างโปรเจกต์

```text
Packing-Cam/
├─ RULES.md · AGENTS.md · TODO.md · WORKLOG.md · README.md
├─ package.json · vite.config.js · index.html
├─ docs/        ← requirements / architecture / commands / security review
├─ scripts/     ← PowerShell scripts (self-signed code signing)
├─ src/         ← React 19 UI (desktop-only)
└─ src-tauri/   ← Rust + Tauri v2 backend (MF recorder, SQLite, local media server, NSIS hooks)
```

## ลิขสิทธิ์และข้อตกลงการใช้งาน (License)

- ลิขสิทธิ์ © 2026 **Korraphol Dararattanasilp** — ซอฟต์แวร์นี้พัฒนาและบำรุงรักษาด้วยเวลา อุปกรณ์ และทรัพยากรส่วนตัวของผู้พัฒนาทั้งหมด
- เปิดให้ใช้งานฟรีเฉพาะการดำเนินงานภายในของบริษัท/องค์กรที่ผู้พัฒนาทำงานสังกัดอยู่ในขณะนั้นเท่านั้น
- สิทธิ์การใช้งานฟรีและการพัฒนา/ดูแลรักษาจะสิ้นสุดลงเมื่อผู้พัฒนาไม่ได้สังกัดองค์กรเดียวกันแล้ว โดยมีระยะเวลาผ่อนผัน **30 วัน** เพื่อสำรองข้อมูล เปลี่ยนระบบ หรือเจรจาขอรับสิทธิ์เชิงพาณิชย์เป็นลายลักษณ์อักษร (ไฟล์วิดีโอ MP4 และข้อมูลบันทึกทั้งหมดยังคงเป็นกรรมสิทธิ์ขององค์กร)
- อ่านข้อตกลงฉบับเต็มได้ที่ [`LICENSE`](LICENSE)

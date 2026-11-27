# Packing Cam

กล้องสำหรับสถานีแพ็กสินค้า — เปิดกล้องผ่านเบราว์เซอร์ สแกนบาร์โค้ด/QR เพื่อเริ่ม–จบคลิป และบันทึกวิดีโอลงเครื่อง

**ฟีเจอร์:** camera preview · เลือกกล้อง · ปรับความละเอียด 720p–4K · FPS 15–60 · แท็บตั้งค่า · สแกนบาร์โค้ด/QR เริ่ม–จบคลิป · อัดวิดีโอ · ค้นหาคลิปย้อนหลัง · preview/ดาวน์โหลด · retention 30 วัน · **เว็บงานในหน้าเดียว (iframe)** · **auto-fill + เต็มจอ** · **ลิงก์เว็บงานจำในเครื่อง** · **EFLOW proxy สำหรับ cloudapp.eflowsys.com** · **license activation**

> สถานะ: **v1 prototype** · P0 ครบ · ยังไม่มี auth (ใช้ในเครื่อง/วง LAN ที่ควบคุมได้)

## เริ่มใช้งาน

```sh
npm install
npm run dev
```

ต้องมี `ffmpeg` ใน `PATH` สำหรับแปลง WebM → MP4 (ติดตั้งด้วย `brew install ffmpeg` บน macOS)

เปิด http://localhost:5173
API ฟังเฉพาะ http://127.0.0.1:3001
EFLOW proxy ฟังเฉพาะ http://127.0.0.1:3002

## EFLOW (cloudapp.eflowsys.com)

ระบบ EFLOW ใช้ `ASP.NET_SessionId` แบบ `SameSite=Lax`
เมื่อฝังใน iframe จากคนละ site (เช่น `localhost` → `cloudapp.eflowsys.com`)
Chrome จะไม่ส่ง cookie ทำให้หน้า login สั่ง reload ซ้ำทุกประมาณ 3 วินาที

`server/eflow-proxy.js` เป็น reverse proxy เฉพาะโดเมนนี้:
- ให้ iframe โหลดจาก `http://localhost:3002` ซึ่งเป็น site เดียวกับแอป
- cookie จึงเป็น first-party และ session ทำงานได้
- rewrite URL/set-cookie ที่ชี้กลับโดเมนเดิม
- ไม่ได้ bypass authentication และไม่ proxy โดเมนอื่น

`npm run dev` เริ่ม proxy ให้อัตโนมัติ ถ้าแยกรันใช้ `npm run proxy`
ถ้าเปิดแอปจากเครื่องอื่นใน LAN ให้ตั้ง `EFLOW_PROXY_HOST=0.0.0.0` และเปิดพอร์ต 3002
**ห้าม expose proxy นี้ออกอินเทอร์เน็ต** เพราะเป็นช่องทางผ่านไปยังระบบงานโดยไม่มี auth ของ proxy เอง

## License

ซอฟต์แวร์นี้เป็น proprietary ของ **Korraphol Dararattanasilp** ตามไฟล์ `LICENSE`
หน้าเว็บแสดงเครดิตที่ footer และมีระบบ activation key ในแท็บ **ตั้งค่า → License**

ออก license key (ทำบนเครื่องเจ้าของเท่านั้น):

```sh
npm run license:issue -- --name "ชื่อผู้ถือ license" --days 365
```

- private key อยู่ที่ `~/.packing-cam-license-private.pem` (ไม่เข้า git)
- public key อยู่ที่ `server/license-public.pem`
- key ที่ออกแล้วนำไปวางในช่อง License แล้วกดเปิดใช้งาน
- ไฟล์ `license.json` เก็บสถานะบนเครื่องและไม่เข้า git
- ค่าเริ่มต้น `LICENSE_ENFORCE=false` (แสดงสถานะแต่ยังไม่บล็อก)
- ตั้ง `LICENSE_ENFORCE=true` ใน `.env` เพื่อบังคับใช้ก่อนบันทึกภาพ/วิดีโอ

## คำสั่ง

| คำสั่ง | ทำอะไร |
|---|---|
| `npm run dev` | รัน API + EFLOW proxy + Vite พร้อมกัน |
| `npm run server` | รันเฉพาะ API (โหลด `.env` อัตโนมัติถ้ามี และเสิร์ฟ `dist/` ในโหมด production) |
| `npm run proxy` | รันเฉพาะ EFLOW proxy (โหลด `.env` อัตโนมัติถ้ามี) |
| `npm test` | ทดสอบ API, License, EFLOW proxy และ URL helpers |
| `npm run build` | build production ลง `dist/` |

## เอกสาร

- [Requirements](docs/01-requirements.md) · [Architecture](docs/02-architecture.md) · [API Contract](docs/03-api.md)
- [แผนพอร์ต Windows 64-bit (Rust + Tauri v2)](docs/04-windows-rust-port-plan.md)

## Windows 64-bit Desktop (Rust + Tauri v2)

โค้ดฝั่งเดสก์ท็อป (`src-tauri/`) ใช้ **Rust + Tauri v2 + Windows Media Foundation (`IMFSinkWriter`)** สำหรับอัดวิดีโอ H.264 MP4 โดยตรงโดยไม่ต้องใช้ FFmpeg:
- Build บนเครื่อง Windows 10/11 64-bit (ต้องมี Rust `x86_64-pc-windows-msvc` และ Visual Studio C++ Build Tools):
  - ทดสอบ Rust unit tests: `cargo test --manifest-path src-tauri/Cargo.toml`
  - สร้างตัวติดตั้ง `.exe` (NSIS) และ `.msi` (WiX): `npx @tauri-apps/cli@2 build --target x86_64-pc-windows-msvc`
- หรือสั่ง build อัตโนมัติบน `windows-latest` ผ่าน GitHub Actions workflow: `.github/workflows/build-windows.yml`

## โครงสร้าง

```text
Packing-Cam/
├─ RULES.md · AGENTS.md · TODO.md · WORKLOG.md · README.md
├─ package.json · vite.config.js · index.html
├─ docs/       ← requirements / architecture / API
├─ src/        ← React UI + camera preview
├─ server/     ← API + tests
└─ captures/   ← ภาพที่บันทึก (ไม่ commit)
```

## หมายเหตุ

- ภาพถูกส่งเป็น data URL ไปที่ API แล้วเขียนลง `captures/`
- ชื่อไฟล์วิดีโอ: `<เลขออเดอร์>-<YYYYMMDD>-<HHMMSS>-<mmm>.mp4` เช่น `ORD-123-20261127-150000-123.mp4`
- ถ้าเบราว์เซอร์บันทึกเป็น WebM ระบบจะแปลงเป็น MP4 ด้วย `ffmpeg` ก่อนบันทึก
- ไม่มีฐานข้อมูลใน v1; ถ้าต้องเก็บ metadata ให้เพิ่ม decision ใน `TODO.md` ก่อน
- กล้องต้องใช้ `localhost` หรือ HTTPS

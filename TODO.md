# TODO — Packing Cam

## P0 — ตัดสินใจก่อนเขียนโดเมน

- [x] P0-1 ภาพต้องเก็บข้อมูลอะไร — **answered**: order code + เวลาเริ่ม/จบ + duration + ไฟล์วิดีโอ
- [x] P0-2 ต้องอ่านบาร์โค้ด/QR ไหม — **answered**: ใช่; ใช้เป็นตัว trigger เริ่ม/จบคลิป
- [x] P0-3 retention ของภาพ — **answered**: เก็บ 30 วัน (server cleanup ทุก 6 ชม.)
- [x] P0-4 ต้อง offline ไหม — **answered**: online only
- [x] P0-5 ประเภทกล้อง/อุปกรณ์ — **answered**: USB webcam + กล้องมือถือผ่านเบราว์เซอร์
- [x] P0-6 จำนวนสถานี/ผู้ใช้ — **answered**: 1 station, ผู้ใช้ 10–15 คน (มีช่อง operator, ยังไม่มี auth)

## P1 — Scaffold

- [x] สร้างโครง React + Vite + Node
- [x] หน้า camera preview
- [x] ปุ่มถ่ายภาพ + ส่ง API
- [x] API health + capture
- [x] test health/capture
- [x] docs/README/RULES/AGENTS/WORKLOG
- [x] เลือกกล้อง + ปุ่มลองใหม่
- [x] preview ภาพล่าสุด + ดาวน์โหลด PNG

## P2 — หลังปิด P0

- [x] barcode/QR scan trigger เริ่ม/จบคลิป
- [x] อัดวิดีโอด้วย MediaRecorder
- [x] บันทึกวิดีโอ + metadata ลง `videos/`
- [x] เล่น/ดาวน์โหลดคลิปย้อนหลัง
- [x] ค้นหาคลิปด้วยเลขออเดอร์
- [x] แสดงผู้บันทึก/สถานี
- [x] retention 30 วัน (cleanup ทุก 6 ชม.)
- [x] embedded work browser (iframe)
- [x] ปรับความละเอียดกล้อง 720p/1080p/1440p/4K
- [x] ปรับ FPS 15/24/30/60
- [x] ย้าย device/ความละเอียด/FPS/operator/station ไปแท็บ "ตั้งค่า"
- [x] เอา sticky ออกจาก camera card (ไม่เลื่อนตาม scroll)
- [x] EFLOW proxy แก้อาการ login กระพริบใน iframe
- [x] Footer credit + proprietary LICENSE
- [x] ถอดระบบ License activation ออกเพื่อใช้งานภายในองค์กร + เพิ่มสคริปต์/CI สำหรับ Self-Signed Code Signing (`scripts/windows-self-sign.ps1`, `docs/05-self-signed-code-signing.md`)
- [x] ย้ายลิงก์เว็บงานไปแท็บตั้งค่า + จำค่าใน localStorage
- [x] ย่อ header เว็บงานเป็นแถบเครื่องมือบาง + เพิ่มพื้นที่ iframe
- [x] auto-fill เต็มพื้นที่แนวตั้ง + ปุ่มเต็มจอ
- [x] ชื่อไฟล์วิดีโอ = เลขออเดอร์ + วันที่เวลา
- [x] บันทึกวิดีโอเป็น .mp4 (WebM → H.264 MP4 ด้วย ffmpeg)
- [x] แก้บั๊กรีวิว: Vite proxy `/videos`, โหลด `.env`, แก้ทิศทาง `Referer` ใน EFLOW proxy, Streaming + Range `206`, เสิร์ฟ `dist/`, จำค่าตั้งค่าใน `localStorage`, cooldown/เช็กโค้ดตอนสแกนจบคลิป, เช็ก license ก่อนอัด
- [x] แผนพอร์ตเป็นโปรแกรมติดตั้ง Windows 64-bit ด้วย Rust (Tauri v2) ใน `docs/04-windows-rust-port-plan.md`
- [x] วางโครง Rust + Tauri v2 (`src-tauri/`) แบบ B (Windows Media Foundation `IMFSinkWriter`, SQLite, local media server Range `206`, retention + pin/Explorer) + dual-mode frontend + GitHub Actions `.github/workflows/build-windows.yml`
- [x] ตรวจคอมไพล์และลิงก์ Windows 64-bit (`cargo xwin build --target x86_64-pc-windows-msvc`) + รัน Rust unit tests (`cargo test`) บน macOS ผ่านแล้ว
- [x] ตั้งค่าเวอร์ชัน v1.0.0 และ workflow ออก GitHub Release อัตโนมัติเมื่อ push tag `v*`
- [x] รองรับเลือกโฟลเดอร์ติดตั้ง + โฟลเดอร์เก็บวิดีโอในตัวติดตั้ง NSIS และปุ่มเลือก/เปลี่ยนโฟลเดอร์เก็บวิดีโอในแท็บตั้งค่า (โดยคลิปเก่ายังเล่นได้)
- [ ] ทดสอบติดตั้ง `.exe`/`.msi` และเปิดกล้อง USB จริงบน Windows 10/11 64-bit
- [ ] ย้าย EFLOW เป็น Tauri Native Multi-WebView (Phase 2) + Barcode fallback (`rxing`/USB Serial)
- [ ] auth/roles สำหรับ 10–15 users
- [ ] deployment plan / Code Signing

## หมายเหตุการทำงาน

- Antigravity prompt/instruction ใช้ภาษาอังกฤษได้; UI คงเป็นภาษาไทย
- ต้องอ่าน `RULES.md` → `AGENTS.md` → `TODO.md` ก่อนเริ่มทุกครั้ง
- ภาพจริง/ข้อมูลลูกค้าห้าม commit
- ดูบริบทเพิ่ม: `~/ObsidianVault/DataVault/Packing_Cam_Project.md`

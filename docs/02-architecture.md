# 02 — Architecture

## ภาพรวม

```text
Browser (React + Vite)
  │  BarcodeDetector / scanner input
  │  MediaRecorder → POST /api/videos (raw body)
  ▼
Node API (127.0.0.1:3001)
  │  writeFile
  ▼
videos/*.mp4 + *.json metadata
```

## Layout

- Desktop: เว็บงานเป็นคอลัมน์หลักขนาดใหญ่; กล้องเป็นคอลัมน์ข้าง 300px
- Mobile: เรียงเป็นคอลัมน์เดียว (เว็บงานก่อน, กล้องตาม)
- กล้องมี preview 4:3, ฟอร์มกระชับ, history scroll ภายใน

## เหตุผล

- แยก frontend/backend ชัดเจน
- API เป็นจุดเดียวที่เขียนไฟล์
- ไม่มี dependency ฐานข้อมูลใน v1
- เริ่มง่ายและต่อยอดได้

## License

- License key เซ็นด้วย Ed25519; private key อยู่บนเครื่องเจ้าของเท่านั้น
- Server ตรวจด้วย public key ที่ `server/license-public.pem`
- สถานะเก็บใน `license.json` (local, ไม่ commit)
- `LICENSE_ENFORCE=true` → บล็อก POST captures/videos ถ้า license ไม่ valid
- UI อยู่ในแท็บตั้งค่า → License; footer แสดงเครดิตเจ้าของ

## ข้อจำกัด

- ไม่มี auth
- ไม่มี queue/retry
- metadata อยู่ใน JSON sidecar ยังไม่เป็นฐานข้อมูล
- เก็บไฟล์ในเครื่องเท่านั้น
- วิดีโอ limit 200 MB
- การเล่นวิดีโอจาก server ยังไม่มี Range request

## ทางต่อยอด

- เพิ่ม SQLite/Postgres สำหรับ metadata
- เพิ่ม object storage
- เพิ่ม role/audit log
- ถ้าต้องการ browser จริงที่ฝังเว็บที่บล็อก iframe ได้ → ใช้ Electron/Tauri WebView

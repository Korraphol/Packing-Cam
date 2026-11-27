# AGENTS.md — บริบทโปรเจกต์

> อ่าน [`RULES.md`](RULES.md) ก่อน · งานค้างที่ [`TODO.md`](TODO.md) · log ที่ [`WORKLOG.md`](WORKLOG.md)

## โปรเจกต์คืออะไร

**Packing Cam** — เว็บแอปสำหรับสถานีแพ็กสินค้า เปิดกล้อง ถ่ายภาพ และเก็บภาพไว้ตรวจย้อนหลัง

- path: `~/my-project/Packing-Cam`
- เริ่ม: 2026-11-27
- ผู้ใช้: ทีมแพ็ก/คลังสินค้า (ยังไม่ยืนยันจำนวนคน)

## สแตก

- React 19 + Vite 7
- Node 24 (API ใช้ `node:http`)
- เก็บภาพเป็นไฟล์ใน `captures/`
- เก็บวิดีโอ + metadata ใน `videos/`
- v1 ยังไม่มีฐานข้อมูล

## Flow หลัก

1. สแกนบาร์โค้ด/QR ที่เป็นเลขออเดอร์
2. เริ่มอัดวิดีโอทันที
3. สแกนบาร์โค้ด/QR อีกครั้ง
4. ตัดจบคลิปและบันทึกไฟล์ + metadata
5. ดู/ดาวน์โหลดคลิปย้อนหลัง

## สถาปัตยกรรม

```text
เบราว์เซอร์ [React + Vite]
   ├── HTTP /api, /videos ──▶ API [server/server.js — Node] ──▶ captures/ & videos/*.mp4 + *.json
   └── iframe (EFLOW) ───────▶ Proxy [server/eflow-proxy.js] ─▶ cloudapp.eflowsys.com
```

- API และ proxy ฟังเฉพาะ `127.0.0.1` โดยค่าเริ่มต้น
- `server/server.js` เสิร์ฟ `dist/` ในโหมด production ได้ด้วย
- หน้าเว็บไม่เขียนไฟล์เอง
- ไม่มี auth ใน v1 (ใช้ในเครื่อง/วง LAN ที่ควบคุมได้)

## P0 ที่ยังต้องตอบ

1. ภาพหนึ่งภาพต้องเก็บข้อมูลอะไร — **answered:** order code จากบาร์โค้ด/QR + เวลาเริ่ม/จบ + duration + ไฟล์วิดีโอ
2. ต้องอ่านบาร์โค้ด/QR หรือไม่ — **answered:** ใช่; ใช้เป็น trigger เริ่ม/จบคลิป
3. เก็บภาพนานแค่ไหน และลบอัตโนมัติไหม — **answered:** 30 วัน; server cleanup ทุก 6 ชม.
4. ต้องทำงานแบบ offline หรือไม่ — **answered:** online only
5. ใช้กล้องมือถือ/เว็บแคม/กล้อง USB — **answered:** USB webcam + กล้องมือถือผ่านเบราว์เซอร์
6. ต้องมีหลายสถานี/หลายผู้ใช้หรือไม่ — **answered:** 1 station, 10–15 users; มี operator field แต่ยังไม่มี auth

## กติกาโดเมน

- ห้ามสร้าง schema ฐานข้อมูลก่อนปิด P0
- ห้ามเก็บภาพจริงหรือข้อมูลลูกค้าใน repo
- ถ้าจะเพิ่ม metadata ให้เพิ่ม API contract ใน `docs/03-api.md` ก่อน

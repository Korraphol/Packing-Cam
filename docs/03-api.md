# 03 — API Contract

Base: `http://127.0.0.1:3001`

## GET /api/health

Response 200:

```json
{ "data": { "status": "ok", "service": "packing-cam" } }
```

## GET /api/license

ตรวจสถานะ license ปัจจุบันจาก `license.json`

Response 200 (เปิดใช้งานแล้ว):

```json
{
  "data": {
    "product": "packing-cam",
    "enforced": false,
    "licensed": true,
    "valid": true,
    "licenseId": "uuid",
    "licensee": "Warehouse A",
    "issuedAt": "2026-11-27T00:00:00.000Z",
    "expiresAt": "2027-11-27T00:00:00.000Z",
    "daysLeft": 365,
    "activatedAt": "2026-11-27T01:00:00.000Z"
  }
}
```

Response 200 (ยังไม่เปิดใช้งานหรือไม่ถูกต้อง):

```json
{
  "data": {
    "product": "packing-cam",
    "enforced": true,
    "licensed": false,
    "valid": false,
    "reason": "NOT_ACTIVATED",
    "message": "ยังไม่ได้เปิดใช้งาน license"
  }
}
```

## POST /api/license

เปิดใช้งาน license key (Ed25519) และบันทึกลง `license.json`

Request:

```json
{ "key": "<base64url-payload>.<base64url-signature>" }
```

Response 201: คืนโครงสร้างเดียวกับ `GET /api/license`

Errors:
- `400 MISSING_LICENSE_KEY`
- `400 INVALID_KEY` / `INVALID_SIGNATURE` / `INVALID_PAYLOAD` / `WRONG_PRODUCT` / `EXPIRED`

## POST /api/captures

Request:

```json
{ "image": "data:image/png;base64,..." }
```

รองรับ `image/png`, `image/jpeg`, `image/webp`
ขนาดภาพสูงสุด 12 MB · request สูงสุด 15 MB

Response 201:

```json
{ "data": { "file": "captures/capture-20261127-021500-ab12cd.png", "bytes": 12345 } }
```

Errors:

- `400 INVALID_IMAGE`
- `400 INVALID_JSON`
- `402 LICENSE_REQUIRED` (เมื่อ `LICENSE_ENFORCE=true` และ license ไม่ valid)
- `413 IMAGE_TOO_LARGE`
- `413 BODY_TOO_LARGE`
- `500 INTERNAL_ERROR`

## POST /api/videos

เริ่ม/จบคลิปแล้วส่ง Blob เป็น raw body (stream ลงไฟล์ชั่วคราว ไม่ค้างใน RAM)

Query:
- `order` — เลขออเดอร์/บาร์โค้ด (required)
- `duration` — ระยะเวลา ms (optional)
- `operator` — ชื่อ/รหัสผู้บันทึก (optional, สูงสุด 80 ตัวอักษร)
- `station` — ชื่อสถานี (optional, สูงสุด 80 ตัวอักษร)
- `width`, `height` — ความละเอียดจริง (optional)
- `fps` — frame rate จริง (optional)

Headers:
- `Content-Type: video/webm` หรือ `video/mp4` (ระบบจะบันทึกเป็น `.mp4` เสมอ; WebM จะถูกแปลงด้วย ffmpeg)

Response 201:

```json
{
  "data": {
    "file": "videos/ORD-123-20261127-150000-123.mp4",
    "url": "/videos/ORD-123-20261127-150000-123.mp4",
    "order": "ORD-123",
    "operator": "Ann",
    "station": "PACK-01",
    "width": 1920,
    "height": 1080,
    "fps": 30,
    "bytes": 123456,
    "duration_ms": 15000
  }
}
```

Metadata sidecar (`videos/<name>.json`):

```json
{
  "order": "ORD-123",
  "operator": "Ann",
  "station": "PACK-01",
  "width": 1920,
  "height": 1080,
  "fps": 30,
  "duration_ms": 15000,
  "mime": "video/mp4",
  "source_mime": "video/webm",
  "bytes": 123456,
  "created_at": "2026-11-27T15:00:00.000Z",
  "file": "ORD-123-20261127-150000-123.mp4"
}
```

Errors:
- `400 MISSING_ORDER`
- `400 EMPTY_VIDEO`
- `402 LICENSE_REQUIRED` (เมื่อ `LICENSE_ENFORCE=true` และ license ไม่ valid)
- `413 BODY_TOO_LARGE` — เกิน 200 MB
- `415 UNSUPPORTED_MEDIA`
- `500 TRANSCODE_FAILED` — แปลง WebM เป็น MP4 ไม่สำเร็จ
- `500 INTERNAL_ERROR`

## GET /api/videos

Query:
- `order` — คำค้นเลขออเดอร์ (optional)
- `limit` — จำนวนสูงสุด 1–100 (default 50)

Response 200:

```json
{
  "data": {
    "items": [
      {
        "order": "ORD-123",
        "operator": "Ann",
        "station": "PACK-01",
        "width": 1920,
        "height": 1080,
        "fps": 30,
        "duration_ms": 15000,
        "bytes": 123456,
        "created_at": "2026-11-27T15:00:00.000Z",
        "file": "videos/ORD-123-...mp4",
        "url": "/videos/ORD-123-...mp4"
      }
    ],
    "retention_days": 30
  }
}
```

## GET /videos/\<file\> และ HEAD /videos/\<file\>

คืนไฟล์วิดีโอจาก `videos/` แบบ streaming — ใช้สำหรับ preview/download
รองรับ `Range: bytes=...` (ตอบ `206 Partial Content` หรือ `416 Range Not Satisfiable`) และ `HEAD`
ชื่อไฟล์ต้องตรง `[A-Za-z0-9._-]+.(webm|mp4)` เท่านั้น

## Static UI (Production)

เมื่อมีไฟล์ `dist/index.html` อยู่ `server/server.js` จะเสิร์ฟไฟล์ static จาก `dist/` สำหรับ `GET` path อื่น ๆ ที่ไม่ใช่ `/api/*` และ `/videos/*`

## หมายเหตุ

- ไม่มี authentication ใน v1
- API bind `127.0.0.1` เท่านั้น
- ภาพ/วิดีโอถูกเก็บใน `captures/` และ `videos/` ไม่ commit

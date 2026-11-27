# 03 — Tauri Commands & Local Media Contract

> โปรเจกต์เป็น Desktop-only (Rust + Tauri v2) ไม่มี Node HTTP API ภายนอกอีกต่อไป

## Tauri IPC Commands (Strict AppManifest Allowlist)

ทุกคำสั่งต้องประกาศใน `src-tauri/build.rs` และอนุญาตใน `src-tauri/capabilities/default.json` เฉพาะหน้าต่าง `main`

| Command | Arguments | Return | หมายเหตุ |
|---|---|---|---|
| `get_runtime_info` | — | `RuntimeInfo` | คืน `mode`, `previewUrl`, `videoDir`, `retentionDays`, `diskFreeBytes` |
| `list_cameras` | — | `CameraDevice[]` | รายการกล้องจาก Media Foundation |
| `start_camera` | `{ deviceId, width, height, fps }` | `ActualCameraFormat` | ตรวจ `width` (160–4096), `height` (120–2160), `fps` (1–120) |
| `stop_camera` | — | `()` | ปิดกล้อง (และปิดคลิปที่อัดอยู่ถ้ามี) |
| `start_recording` | `{ order, operator, station }` | `()` | `order` 1–64 ตัวอักษร ห้าม control chars |
| `stop_recording` | — | `VideoItemDto` | ปิดไฟล์, rename atomic, คำนวณ `sha256`, บันทึก SQLite |
| `list_videos` | `{ order?, limit? }` | `VideoListDto` | ค้นหารายการคลิป (จำกัดสูงสุด 200 รายการ) |
| `toggle_pin_video` | `{ id, pinned }` | `()` | ปักหมุดกันลบอัตโนมัติ |
| `open_video_in_explorer` | `{ file }` | `()` | `sanitize_rel_video_path` ก่อนเปิด `explorer /select,...` |
| `pick_video_dir` | — | `string \| null` | เปิด native folder dialog |
| `open_video_dir` | — | `()` | เปิดโฟลเดอร์เก็บวิดีโอปัจจุบันใน Explorer |
| `set_video_dir` | `{ path }` | `RuntimeInfo` | ตรวจผ่าน `validate_video_dir` + write probe ก่อนบันทึก |
| `open_work_window` | `{ url }` | `()` | เปิดหน้าต่าง `work-site` (unprivileged, `https://` only) |

## โครงสร้าง `VideoItemDto`

```json
{
  "id": 1,
  "order": "ORD-123",
  "operator": "Ann",
  "station": "PACK-01",
  "width": 1920,
  "height": 1080,
  "fps": 30,
  "duration_ms": 15000,
  "bytes": 1234567,
  "file": "videos/2026/11/27/ORD-123-20261127-150000-123-a1b2c3d4.mp4",
  "url": "http://127.0.0.1:<port>/media/<token>/videos/2026/11/27/ORD-123-20261127-150000-123-a1b2c3d4.mp4",
  "created_at": "2026-11-27T15:00:00+07:00",
  "pinned": false,
  "sha256": "e3b0c442..."
}
```

## Local Media Server (`axum`, `127.0.0.1:0`)

- `GET /media/:token/preview.mjpeg` — MJPEG live camera stream พร้อม `X-Content-Type-Options: nosniff`
- `GET` / `HEAD /media/:token/videos/*rel_path` — video playback พร้อม Range `206 Partial Content`, `sanitize_rel_video_path`, `X-Content-Type-Options: nosniff` (ไม่มี `Access-Control-Allow-Origin: *`)

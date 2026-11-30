# 03 — Tauri Commands & Local Media Contract

> โปรเจกต์เป็น Desktop-only (Rust + Tauri v2) ไม่มี Node HTTP API ภายนอกอีกต่อไป

## Tauri IPC Commands (Strict AppManifest Allowlist)

ทุกคำสั่งต้องประกาศใน `src-tauri/build.rs` และอนุญาตใน `src-tauri/capabilities/default.json` เฉพาะ child webview `"main"` (`"local": true`, `"webviews": ["main"]`) โดย child webview `"work-site"` ที่ฝังในหน้าต่างหลักจะไม่ได้รับ Tauri IPC capability ใด ๆ

ทุก command เป็น `async` (ไม่รันบน UI thread) และงานที่บล็อก — คุยกับ CameraEngine, คำนวณ SHA-256, เรียก Win32 Shell — รันใน `spawn_blocking`

| Command | Arguments | Return | หมายเหตุ |
|---|---|---|---|
| `get_runtime_info` | — | `RuntimeInfo` | คืน `mode`, `appVersion`, `uninstallMethod` (ตรวจครั้งเดียวตอนเปิดแอป), `previewUrl`, `videoDir`, `retentionDays`, `diskFreeBytes`, `workUrl`, `allowedWorkHosts`, `cameraSource`, `cctvUrl`, `maxRecordingMinutes`, `recoveredFiles` (จำนวนไฟล์ใน `recovered/`), `logDir` |
| `list_cameras` | — | `CameraDevice[]` | รายการกล้องจาก Media Foundation (รันบน dedicated MTA thread) |
| `start_camera` | `{ deviceId, width, height, fps, sourceType?, cctvUrl? }` | `ActualCameraFormat` (`width`, `height`, `fps`, `deviceLabel`, `deviceFallback`) | ปฏิเสธขณะกำลังอัด; รองรับทั้ง `usb` และ `cctv` (`rtsp://`, `rtsps://`, `http://`, `https://`), ตรวจ `width` (160–4096), `height` (120–2160), `fps` (1–120) |
| `stop_camera` | — | `()` | ปฏิเสธขณะกำลังอัด; ปิดกล้อง |
| `start_recording` | `{ order, operator, station }` | `()` | `order` 1–64 ตัวอักษร ห้าม control chars; เช็กพื้นที่ดิสก์ >= 500 MB; คลิปจะถูกจบอัตโนมัติเมื่อถึง `max_recording_minutes` หรือดิสก์เหลือ < 200 MB |
| `stop_recording` | — | `VideoItemDto` | Finalize, rename แบบ retry (ไม่ลบไฟล์ที่บันทึกแล้วเมื่อผิดพลาด), คำนวณ `sha256`, บันทึก SQLite แบบลงนาม (`record_mac`) + audit `record` |
| `list_videos` | `{ order?, limit?, offset? }` | `VideoListDto` | ค้นหารายการคลิป (escape LIKE wildcards + pagination offset, limit สูงสุด 200) |
| `toggle_pin_video` | `{ id, pinned }` | `()` | ปักหมุดกันลบอัตโนมัติ + audit `pin`/`unpin` |
| `open_video_in_explorer` | `{ file }` | `()` | DB lookup + `resolve_safe_video_path` + `SHOpenFolderAndSelectItems` บน Windows |
| `export_video_as` | `{ file }` | `string \| null` | DB lookup + `resolve_safe_video_path` + ปฏิเสธเมื่อลายเซ็น record เป็น `invalid` + ตรวจ SHA-256 + Save dialog + ปฏิเสธ destination symlink / ทับไฟล์ต้นฉบับ + atomic write & rename + audit `export` |
| `verify_video_integrity` | `{ file }` | `VerifyIntegrityDto` | DB lookup + `resolve_safe_video_path` + คำนวณและเทียบ SHA-256 (`{ valid, expected, actual, recordSignature }` โดย `recordSignature` = `valid` / `invalid` / `unsigned` / `unverifiable`) |
| `verify_audit_log` | — | `AuditStatus` | ตรวจ hash chain + MAC ของ `audit_log` ทั้งหมด (`{ entries, valid, firstInvalidId, unverifiableEntries }`) |
| `pick_video_dir` | — | `string \| null` | เปิด native folder dialog |
| `open_video_dir` | — | `()` | ตรวจ `validate_video_dir` + non-symlink ก่อนเปิดโฟลเดอร์ผ่าน `ShellExecuteW` |
| `set_video_dir` | `{ path }` | `RuntimeInfo` | ปฏิเสธขณะกำลังอัด; ตรวจ `validate_video_dir` + write probe + atomic save |
| `set_work_url` | `{ url }` | `RuntimeInfo` | ตรวจ `validate_work_url` (`https://` + `allowed_work_hosts`, ห้าม userinfo/IP/localhost) แล้วบันทึกใน `config.json` |
| `set_camera_source` | `{ sourceType, cctvUrl }` | `RuntimeInfo` | ปฏิเสธขณะกำลังอัด; สลับ `usb`/`cctv` และตรวจ `validate_cctv_url` แล้วบันทึกใน `config.json` |
| `sync_work_webview` | `{ url, x, y, width, height, visible, action? }` | `()` | สร้าง/ปรับตำแหน่ง/แสดง/ซ่อน child webview `work-site` ภายในหน้าต่างหลัก (unprivileged, allowlist-only, redirect ลิงก์ popup ภายใน `work-site` เอง, deny permissions) |
| `launch_uninstaller` | — | `string` | ปฏิเสธขณะกำลังอัด; เปิด `uninstall.exe` ผ่าน `ShellExecuteW` (รองรับ UAC), `msiexec /x {GUID}` (ตรวจ `Publisher`), หรือ `ms-settings:appsfeatures` |

## Tauri Events (Backend -> Frontend)

- `recording-close-blocked` — ส่งเมื่อผู้ใช้พยายามปิดหน้าต่างหลักขณะกำลังอัดคลิป
- `camera-disconnected` — ส่งเมื่อกล้อง USB หยุดส่งภาพ (`ReadSample` error/ENDOFSTREAM, ล้มเหลวต่อเนื่อง > 2 วินาที, หรือรูปแบบภาพเปลี่ยน) หรือสตรีม CCTV (`ffmpeg.exe`) ขาด พร้อมข้อความที่ผ่านการ redact credential แล้ว
- `recording-auto-stopped` — ส่งเมื่อ backend จบคลิปเอง payload `{ reason, video, error }` โดย `reason` = `max_duration` / `disk_low` / `camera_disconnected` และ `video` เป็น `VideoItemDto` เมื่อบันทึกสำเร็จ
- `recording-warning` — ส่งครั้งแรกที่ encoder ปฏิเสธเฟรม (`WriteSample` error) ระหว่างอัด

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
  "created_at": "2026-11-27T08:00:00+00:00",
  "ended_at": "2026-11-27T08:00:15+00:00",
  "pinned": false,
  "sha256": "e3b0c442..."
}
```

## Local Media Server (`axum`, `127.0.0.1:0`)

- ทุก endpoint ตรวจ `Host: 127.0.0.1:<port>` และ constant-time `token`
- `GET /media/:token/preview.mjpeg` — MJPEG live camera stream (จำกัดสูงสุด 4 concurrent clients, `X-Content-Type-Options: nosniff`)
- `GET` / `HEAD /media/:token/videos/*rel_path` — DB-backed video playback พร้อม `resolve_safe_video_path`, Range `206 Partial Content`, `X-Content-Type-Options: nosniff` (ไม่มี `Access-Control-Allow-Origin: *`)

หมายเหตุ `VideoItemDto`: `created_at` คือเวลาเริ่มคลิป (UTC) และ `ended_at` คือเวลาจบคลิป — แถวที่บันทึกก่อน schema v2 (v1.0.10 ลงไป) เก็บเวลาจบไว้ใน `created_at` และ `ended_at` เป็นค่าว่าง

## `config.json` ที่เกี่ยวข้องกับการบันทึก

- `maxRecordingMinutes` (ค่าเริ่มต้น `60`, สูงสุด `480`, `0` = ไม่จำกัด) — แก้ได้ใน `%APPDATA%\PackingCam\PackingCam\config\config.json` แล้วเปิดโปรแกรมใหม่

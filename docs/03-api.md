# 03 — Tauri Commands & Local Media Contract

> โปรเจกต์เป็น Desktop-only (Rust + Tauri v2) ไม่มี Node HTTP API ภายนอกอีกต่อไป

## Tauri IPC Commands (Strict AppManifest Allowlist)

ทุกคำสั่งต้องประกาศใน `src-tauri/build.rs` และอนุญาตใน `src-tauri/capabilities/default.json` เฉพาะ child webview `"main"` (`"local": true`, `"webviews": ["main"]`) โดย child webview `"work-site"` ที่ฝังในหน้าต่างหลักจะไม่ได้รับ Tauri IPC capability ใด ๆ

นอกจาก command ของแอป webview `"main"` ได้สิทธิ์ core เพิ่ม 1 รายการคือ `core:window:allow-set-theme` (เรียกผ่าน `getCurrentWindow().setTheme('light' | 'dark' | null)`) เพื่อให้ title bar ของ Windows เปลี่ยนตามธีมของโปรแกรม

ทุก command เป็น `async` (ไม่รันบน UI thread) และงานที่บล็อก — คุยกับ CameraEngine, คำนวณ SHA-256, เรียก Win32 Shell — รันใน `spawn_blocking`

| Command | Arguments | Return | หมายเหตุ |
|---|---|---|---|
| `get_runtime_info` | — | `RuntimeInfo` | คืน `mode`, `appVersion`, `uninstallMethod` (ตรวจครั้งเดียวตอนเปิดแอป), `previewUrl`, `videoDir`, `retentionDays`, `diskFreeBytes`, `diskTotalBytes`, `workUrl`, `workSites` (`WorkSite[]`), `restrictWorkHosts` (boolean, ค่าเริ่มต้น `false`), `allowedWorkHosts`, `cameraSource`, `cctvUrl`, `videoQuality` (`"compact"` \| `"balanced"` \| `"high"`), `cameraFocusMode` (`"auto"` \| `"manual"`), `cameraFocusValue` (`number \| null`), `maxRecordingMinutes`, `autoCleanupMinFreeGb`, `updateRepo`, `hasUpdateToken` (boolean เท่านั้น ไม่คืนค่า token), `issueRepo`, `hasIssueToken` (boolean), `issueRedact`, `issueEndpoint` (URL ของ Issue Relay ที่มีผลใช้งาน หรือ `""`), `issueEndpointSource` (`"config"` \| `"bundled"` \| `"env"` \| `"none"`), `hasIssueRelay` (boolean), `canSubmitDirectly` (`true` เมื่อมี `hasIssueToken` หรือ `hasIssueRelay`), `inAppUpdateEnabled` (`true` เฉพาะเมื่อฝัง `PACKING_CAM_UPDATE_PUBLIC_KEY` (Ed25519) และ/หรือ `PACKING_CAM_SIGNER_THUMBPRINT` (Authenticode) ที่ถูกต้องตอน build — รองรับกุญแจสำรอง `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY`), `updateRepoReadOnly` (`true` เสมอ — แก้ `updateRepo` ได้เฉพาะใน `config.json`), `configLoadDegraded` (`true` เมื่ออ่าน `config.json` ล้มเหลวชั่วคราวและบล็อกการเขียนทับ + บล็อก `start_recording`), `configLoadError` (`string \| null`), `recoveredFiles` (จำนวนไฟล์ใน `recovered/`), `logDir`, `activeRecording` (`{ order, startedAtMs, width, height, fps, deviceLabel } \| null` สำหรับ sync หลัง reload) |
| `list_cameras` | — | `CameraDevice[]` | รายการกล้องจาก Media Foundation (รันบน dedicated MTA thread) |
| `start_camera` | `{ deviceId, width, height, fps, sourceType?, cctvUrl? }` | `ActualCameraFormat` (`width`, `height`, `fps`, `deviceLabel`, `deviceFallback`, `formatFallback`, `cameraGen`, `focus: CameraFocusState`) | ปฏิเสธขณะกำลังอัด; รองรับทั้ง `usb` (เลือกจาก native mode + fallback) และ `cctv` (`rtsp://`, `rtsps://`, `http://`, `https://`), ตรวจ `width` (160–4096), `height` (120–2160), `fps` (1–120) |
| `stop_camera` | `{ expectedGen? }` | `()` | ปฏิเสธขณะกำลังอัด; ปิดกล้อง (ข้ามคำสั่งเก่าเมื่อ `expectedGen` ไม่ตรงกับ session ปัจจุบัน) |
| `start_recording` | `{ order, operator, station }` | `()` | `order` 1–64 ตัวอักษร ห้าม control chars; ปฏิเสธเมื่อ `configLoadDegraded = true`; เช็กพื้นที่ดิสก์ >= 500 MB; คลิปจะถูกจบอัตโนมัติเมื่อถึง `max_recording_minutes` หรือดิสก์เหลือ < 200 MB |
| `stop_recording` | — | `VideoItemDto` | Finalize, rename แบบ retry (ไม่ลบไฟล์ที่บันทึกแล้วเมื่อผิดพลาด), คำนวณ `sha256`, บันทึก SQLite แบบลงนาม (`record_mac` v2 ครอบ `id` และ `origin`) + audit `record` (มี timeout 60 วินาที และ final `try_recv()` หลัง timeout; หากบันทึกเสร็จช้ากว่า timeout จะส่ง event `recording-finalize-late`) |
| `list_videos` | `{ order?, dateFrom?, dateTo?, limit?, offset?, beforeCreatedAt?, beforeId? }` | `VideoListDto` (`{ items, retention_days, hasMore }`) | ค้นหารายการคลิปจาก `order_code`/`operator`/`station` + กรองวันที่ (`YYYY-MM-DD` หรือ RFC 3339) + cursor/offset pagination โดยตรวจการมีอยู่ของไฟล์บนดิสก์จริง (คืนแถวที่ไฟล์หายด้วย `missing: true` แทนการซ่อน, ไม่รวมแถว `deleting = 1`) และคืน `hasMore` ที่แม่นยำ |
| `list_video_dates` | — | `VideoCalendarDto` | สรุปจำนวนและขนาดคลิปแยกตามเดือน (`months`: `YYYY-MM`) และวันที่ (`days`: `YYYY-MM-DD`) เฉพาะไฟล์ที่มีอยู่จริงบนดิสก์ (และ `deleting = 0`) ด้วย `DirListingCache` + TTL cache 5 วินาที (invalidate อัตโนมัติเมื่อข้อมูลเปลี่ยน) สำหรับปฏิทินเลือกดูคลิปแบบกล้องวงจรปิด |
| `toggle_pin_video` | `{ id, pinned }` | `()` | ตรวจว่าไฟล์คลิปยังมีอยู่จริงบนดิสก์ก่อนปักหมุดกันลบอัตโนมัติ + audit `pin`/`unpin` (ตรวจทั้ง `video_id` และ `rel_path`; หากไฟล์หายไปจะส่ง event `videos-changed` และคืน error) |
| `open_video_in_explorer` | `{ file }` | `()` | DB lookup + `resolve_safe_video_path` (หากคลิปใน DB หายจากดิสก์จะส่ง event `videos-changed`) + `SHOpenFolderAndSelectItems` บน Windows |
| `export_video_as` | `{ file }` | `string \| null` | DB lookup + `resolve_safe_video_path` (หากคลิปใน DB หายจากดิสก์จะส่ง event `videos-changed`) + ปฏิเสธเมื่อลายเซ็น record เป็น `invalid` หรือ `sha256` ว่าง (อนุญาต `valid`, `unsigned`, และ `unverifiable` เมื่อตรวจ SHA-256 ผ่าน) + ตรวจ SHA-256 + Save dialog (ผูก parent window) + ปฏิเสธ destination symlink / ทับไฟล์ต้นฉบับ + atomic write & rename + audit `export` |
| `verify_video_integrity` | `{ file }` | `VerifyIntegrityDto` | DB lookup + `resolve_safe_video_path` (หากคลิปใน DB หายจากดิสก์จะส่ง event `videos-changed`) + คำนวณและเทียบ SHA-256 (`{ valid, expected, actual, recordSignature }` โดย `recordSignature` = `valid` / `invalid` / `unsigned` / `unverifiable`) |
| `verify_audit_log` | — | `AuditStatus` | ตรวจ hash chain + MAC + `audit_hwm` ของ `audit_log` และ cross-check กับตาราง `videos` (`{ entries, valid, firstInvalidId, unverifiableEntries, orphanedRecords }`) |
| `pick_video_dir` | — | `string \| null` | เปิด native folder dialog (ผูก parent window) |
| `open_video_dir` | — | `()` | ตรวจ `validate_video_dir` + non-symlink ก่อนเปิดโฟลเดอร์ผ่าน `ShellExecuteW` |
| `set_video_dir` | `{ path }` | `RuntimeInfo` | ปฏิเสธขณะกำลังอัด; ตรวจ `validate_video_dir` + write probe + atomic save แบบ transaction (แก้เฉพาะเมื่อบันทึก `config.json` สำเร็จ) |
| `set_work_url` | `{ url }` | `RuntimeInfo` | ตรวจ `validate_work_url` (`https://` สาธารณะ, ห้าม userinfo/IP/localhost/`.local`/hostname ไม่มี TLD; บังคับ `allowedWorkHosts` เมื่อ `restrictWorkHosts = true`) แล้วบันทึกใน `config.json` แบบ transaction |
| `set_work_site_settings` | `{ workUrl?, workSites?, restrictWorkHosts?, allowedWorkHosts? }` | `RuntimeInfo` | อัปเดตการตั้งค่าเว็บงานแบบ transaction (`workSites` สูงสุด 20 รายการ ตรวจด้วยกฎ `https://` พื้นฐานเพื่อให้บุ๊กมาร์กไม่หายเมื่อเปิดจำกัดโดเมนชั่วคราว, `allowedWorkHosts` สูงสุด 50 โดเมน ห้าม wildcard/IP/localhost/TLD สาธารณะ และต้องมีอย่างน้อย 1 โดเมนเมื่อ `restrictWorkHosts = true`); หลังบันทึกสำเร็จจะปิด child webview `work-site` ทันทีหากหน้าปัจจุบันผิดนโยบายที่เปิดใหม่ |
| `set_camera_source` | `{ sourceType, cctvUrl }` | `RuntimeInfo` | ปฏิเสธขณะกำลังอัด; สลับ `usb`/`cctv` และตรวจ `validate_cctv_url` แล้วบันทึกใน `config.json` แบบ transaction |
| `set_recording_policy` | `{ retentionDays, maxRecordingMinutes, autoCleanupMinFreeGb? }` | `RuntimeInfo` | ปฏิเสธขณะกำลังอัด; ตั้งค่าอายุเก็บคลิป (`0–3650` วัน), เวลาอัดสูงสุด (`0–480` นาที) และเกณฑ์ลบคลิปเก่าสุดเมื่อพื้นที่ว่างต่ำกว่า (`0–500` GB, `0` = ปิด) แล้วบันทึกใน `config.json` แบบ transaction |
| `set_video_quality` | `{ quality }` | `RuntimeInfo` | ปฏิเสธขณะกำลังอัด/finalize; ตั้งค่าระดับคุณภาพและเป้าหมาย bitrate ของ H.264 VBR (`"compact"` \| `"balanced"` \| `"high"`, ค่าเริ่มต้น `"balanced"`) แล้วบันทึกใน `config.json` แบบ transaction (มีผลตั้งแต่คลิปถัดไป) |
| `get_camera_focus` | — | `CameraFocusState` | อ่านสถานะโฟกัสปัจจุบันของกล้อง USB ผ่าน `IAMCameraControl` (คืน `supported: false`, `mode: "unsupported"` เมื่อไม่มีกล้อง USB หรือกล้องเป็น fixed-focus) |
| `set_camera_focus` | `{ mode, value? }` | `CameraFocusState` | ปฏิเสธขณะกำลังอัด/finalize; ตั้งโหมดโฟกัสกล้อง USB (`"auto"` \| `"manual"`, โดย `value` ถูก clamp ให้อยู่ในช่วง `min..=max` และปัดตาม `step`), สั่งกล้องผ่าน `IAMCameraControl` แล้วบันทึก `cameraFocusMode` / `cameraFocusValue` ใน `config.json` แบบ transaction |
| `sync_work_webview` | `{ url, x, y, width, height, visible, action? }` | `()` | สร้าง/ปรับตำแหน่ง/แสดง/ซ่อน child webview `work-site` ภายในหน้าต่างหลัก (serialized lock, unprivileged, อ่านนโยบาย `restrictWorkHosts`/`allowedWorkHosts` สดจาก `AppConfig` ในทุก `on_navigation` และ `on_new_window`, ปิด webview เดิมทันทีหาก `url` ไม่ผ่าน `validate_work_url`, redirect ลิงก์ popup ที่อนุญาตภายใน `work-site` เอง, deny permissions และบล็อก download) |
| `launch_uninstaller` | — | `string` | ปฏิเสธขณะกำลังอัด/อัปเดต; ตั้ง shutdown guard กันเริ่มอัดใหม่, เปิด `uninstall.exe` ผ่าน `ShellExecuteExW` (รองรับ UAC), `msiexec /x {GUID} /norestart` (ตรวจ `Publisher`), หรือ `ms-settings:appsfeatures` และจะปิดกล้อง/`work-site`/โปรแกรมหลังจากเปิดสำเร็จเท่านั้น (ยกเลิก UAC แล้วสถานีทำงานต่อได้ตามปกติ) |
| `check_for_update` | — | `UpdateCheckResult` | ตรวจเวอร์ชันล่าสุดจาก GitHub Releases (`updateRepo`, รองรับ Token สำหรับ Private Repo, จำกัดขนาดคำตอบ JSON และตัด URL ออกจาก error) โดยบังคับชนิดตัวติดตั้งตรงกับการติดตั้งปัจจุบัน (ไม่ fallback ข้าม NSIS↔MSI) คืน `currentVersion`, `latestVersion`, `updateAvailable`, `releaseUrl`, `releaseNotes`, `publishedAt`, `installerName`, `installerSize`, `installerKind`, `inAppUpdateEnabled`, `updateRepoReadOnly` |
| `set_update_settings` | `{ repo?, token?, clearToken? }` | `RuntimeInfo` | `updateRepo` เป็นแบบอ่านอย่างเดียวจากหน้าจอ (ปฏิเสธหากส่ง `repo` ที่ต่างจากค่าปัจจุบัน — ต้องแก้ใน `config.json` โดยตรง); รองรับบันทึกหรือล้าง GitHub Token เท่านั้น (เข้ารหัส DPAPI ลง `update-token.bin` หรืออ่านจาก `PACKING_CAM_UPDATE_TOKEN`; ไม่เก็บใน `config.json` และไม่คืนค่า token ให้ UI) |
| `install_update` | — | `string` | ปฏิเสธทันทีหากเวอร์ชันนี้ไม่ได้ผูก `PACKING_CAM_UPDATE_PUBLIC_KEY` หรือ `PACKING_CAM_SIGNER_THUMBPRINT` หรือกำลังอัดอยู่; ดาวน์โหลด `SHA256SUMS.txt` + `SHA256SUMS.txt.sig` (เมื่อผูก `PACKING_CAM_UPDATE_PUBLIC_KEY`, จำกัดขนาด) และตรวจลายเซ็น Ed25519 ก่อนดาวน์โหลดตัวติดตั้งชนิดเดียวกับที่ติดตั้งอยู่ (ใช้ `connect_timeout`/`read_timeout` แทน total timeout), เปิดล็อกไฟล์แบบ `FILE_SHARE_READ` เท่านั้นตลอดการตรวจ SHA-256 (และ Windows Authenticode ผ่าน `WinVerifyTrust` + ตรวจ leaf cert thumbprint แบบ constant-time เมื่อผูก `PACKING_CAM_SIGNER_THUMBPRINT` เสริม) ไปจนเปิดตัวติดตั้งสำเร็จ (`/P /UPDATE /R` สำหรับ NSIS หรือ `msiexec /i <path> /passive /norestart` สำหรับ MSI — ข้อความแจ้งให้เปิดโปรแกรมใหม่เองสำหรับ MSI), ตั้ง shutdown guard, บันทึก audit `app_update`, และปิดกล้อง/`work-site`/โปรแกรมหลังจากเปิดตัวติดตั้งสำเร็จเท่านั้น |
| `get_pending_incidents` | — | `Incident[]` | incident ที่ยังไม่ได้รายงาน (`{ id, kind, occurredAt, appVersion, sessionId, summary, details }`) — `kind` = `panic` / `unclean_exit` / `hang` / `ui_error` / `startup_failure` |
| `dismiss_incidents` | `{ ids }` | `()` | ลบ incident ที่ผู้ใช้กด "ไม่ต้องรายงาน" (ตรวจรูปแบบ id กัน path traversal) |
| `record_ui_error` | `{ message, stack?, source? }` | `Incident \| null` | บันทึก error ของหน้าจอลง log + incident (`null` เมื่อซ้ำหรือเกิน 10 ครั้งต่อรอบการทำงาน) |
| `ui_heartbeat` | `{ visible }` | `()` | heartbeat ทุก 5 วินาทีให้ hang watchdog (นับเฉพาะตอนหน้าจอมองเห็นได้) |
| `preview_issue_report` | `{ request }` | `ReportPreview` (`{ title, text, body, comments, reportId, repo, redact, hasToken, commentCount }`) | สร้าง `SharedReportPayload` ฉบับเต็มหลังปิดบังข้อมูลให้ผู้ใช้ตรวจก่อนส่ง |
| `submit_issue_report` | `{ request, mode?, reportId? }` | `SubmitResult` (`{ method, issueUrl, issueNumber, savedPath, warning, reportId }`) | `request` = `{ kind, title, description, includeLogs, incidentIds, context, activeOrder?, queuedOrder?, reportId? }`; `method` = `"api"` \| `"relay"` \| `"browser"`; บันทึกสำเนา `reports\report-*.md` เสมอ (ข้อความ/log เท่านั้น — ไม่มีรูปแนบ); ลำดับของ `mode = "auto"`: ส่งผ่าน GitHub API (`"api"`) เมื่อมี Token (DPAPI หรือ `PACKING_CAM_ISSUE_TOKEN`, retry ไม่ใส่ labels เฉพาะ 422/403 ที่เกี่ยวกับ label/permission, log ส่วนเกินส่งเป็น comment) → มิฉะนั้นส่งผ่าน Cloudflare Worker Issue Relay (`"relay"`) เมื่อมี `issueEndpoint` (ส่ง `reportId` สำหรับ idempotency) → มิฉะนั้นเปิดหน้า `issues/new` ที่กรอกข้อมูลไว้ + เปิด Explorer ที่ไฟล์รายงาน (`"browser"`); `mode = "api"` บังคับส่งตรง (Token หรือ Relay); `mode = "browser"` บังคับเปิดเบราว์เซอร์โดยไม่ติด cooldown; จำกัด cooldown 15 วินาทีเฉพาะหลังส่งผ่าน API/Relay สำเร็จเท่านั้น (ไม่บล็อกการลองใหม่หรือ fallback เมื่อผิดพลาด); ลบ incident ที่แนบเมื่อสำเร็จ |
| `set_issue_report_settings` | `{ repo?, token?, clearToken?, redact?, endpoint?, clearEndpoint? }` | `RuntimeInfo` | ตั้ง `issueRepo` (`owner/repo`), `issueEndpoint` (`https://` ที่ไม่ใช่ localhost/private IP หรือใช้ `clearEndpoint: true` เพื่อล้างค่ากำหนดเองกลับไปใช้ค่าที่ฝังในโปรแกรม), `issueRedact` (บันทึกใน `config.json` แบบ transaction ก่อนเขียน/ลบไฟล์ token) และบันทึก/ล้าง Token (DPAPI ใน `issue-token.bin`; ไม่คืนค่า token ให้ UI) |
| `open_issue_report_link` | `{ url }` | `()` | เปิดเบราว์เซอร์เฉพาะ `https://github.com/{issueRepo}/issues…` |
| `export_logs` | `{ description?, context? }` | `{ path, bytes, redacted } \| null` | เปิดหน้าต่าง Save (เริ่มที่ Desktop, ชื่อ `PackingCam-log-<ชื่อเครื่อง>-<เวลา>.txt`) ให้ผู้ใช้เลือกที่บันทึก แล้วเขียนไฟล์ UTF-8 (BOM) ที่มีข้อมูลเครื่อง/สถานะโปรแกรม/incident ที่ค้างอยู่ + log ทั้งหมด (`packing-cam.log` + `.log.1` สูงสุด ~12 MB) ปิดบังข้อมูลตาม `issueRedact`; ไม่ทับ symlink/โฟลเดอร์ เขียนผ่านไฟล์ชั่วคราวแล้ว rename; เปิด Explorer ที่ไฟล์; `null` เมื่อผู้ใช้กดยกเลิก; ไม่ลบ incident |

## Tauri Events (Backend -> Frontend)

- `recording-close-blocked` — ส่งเมื่อผู้ใช้พยายามปิดหน้าต่างหลักขณะกำลังอัดคลิปหรือรอ finalize/persist
- `camera-disconnected` — ส่งเมื่อกล้อง USB หยุดส่งภาพ (`ReadSample` error/ENDOFSTREAM, ล้มเหลวต่อเนื่อง > 2 วินาที, หรือรูปแบบภาพเปลี่ยน), สตรีม CCTV (`ffmpeg.exe`) ขาด, หรือ capture thread panic พร้อมข้อความที่ผ่านการ redact credential แล้ว
- `recording-stopped` — ส่งทันทีเมื่อ `auto_stop_recording` หยุดการบันทึกแล้ว payload `{ reason, order }` ก่อนเริ่มคิวคำนวณ SHA-256 และบันทึก DB
- `recording-auto-stopped` — ส่งเมื่อ backend จบคลิปเองและบันทึก DB เสร็จแล้ว payload `{ reason, video, error }` โดย `reason` = `max_duration` / `disk_low` / `camera_disconnected` / `format_changed` และ `video` เป็น `VideoItemDto` เมื่อบันทึกสำเร็จ
- `recording-finalize-late` — ส่งเมื่อ background completion worker บันทึกคลิปที่ `stop_recording` หมดเวลา (`reason = "stop_timeout"`) เสร็จแล้ว payload `AutoStoppedPayload` (`{ reason, video, error }`)
- `recording-warning` — ส่งครั้งแรกที่ encoder ปฏิเสธเฟรม (`WriteSample` error), reply ของ `start_recording` ส่งไม่ทัน, หรือฝัง overlay ไม่สำเร็จระหว่างอัด
- `videos-imported` — ส่งจำนวนคลิปที่นำเข้าจาก background legacy/reconcile import เพื่อให้ UI รีเฟรชประวัติคลิปอัตโนมัติ
- `videos-changed` — ส่ง payload `{ reason }` (`file_missing` หรือ `retention_cleanup`) เมื่อ backend พบว่าไฟล์ของคลิปในฐานข้อมูลถูกลบ/ย้ายหายไป (จาก local media server 404 แบบ throttle 500ms หรือคำสั่ง `toggle_pin_video` / `open_video_in_explorer` / `export_video_as` / `verify_video_integrity`) หรือเมื่อ retention ลบคลิปในพื้นหลัง เพื่อให้ UI รีเฟรชรายการคลิปและปฏิทินอัตโนมัติ (พร้อม invalidate `list_video_dates` cache)
- `app-incident` — payload `Incident` เมื่อ backend thread เกิด panic หรือหน้าต่าง/หน้าจอค้างแล้วกลับมาตอบสนอง (UI แสดง InfoBar + badge บนปุ่มรายงาน ไม่เด้ง modal ทับการสแกน)
- `update-progress` — ส่งความคืบหน้าการอัปเดต `{ stage, downloadedBytes, totalBytes, percent }` (`checking`, `checksum`, `downloading`, `verifying`, `installing`)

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
  "file": "videos/2026-11_November/2026-11-27/ORD-123-20261127-150000-123-a1b2c3d4.mp4",
  "url": "http://127.0.0.1:<port>/media/<token>/videos/2026-11_November/2026-11-27/ORD-123-20261127-150000-123-a1b2c3d4.mp4",
  "created_at": "2026-11-27T08:00:00+00:00",
  "ended_at": "2026-11-27T08:00:15+00:00",
  "pinned": false,
  "sha256": "e3b0c442...",
  "origin": "recorded",
  "missing": false
}
```

## โครงสร้าง `CameraFocusState`

```json
{
  "supported": true,
  "supportsAuto": true,
  "supportsManual": true,
  "mode": "auto",
  "value": 30,
  "min": 0,
  "max": 250,
  "step": 5,
  "defaultValue": 30
}
```

หมายเหตุ `CameraFocusState`: `mode` มีค่าเป็น `"auto"` \| `"manual"` \| `"unsupported"` (เมื่อไม่ได้เชื่อมต่อกล้อง USB หรือกล้องไม่รองรับ `IAMCameraControl` จะคืน `supported: false`, `supportsAuto: false`, `supportsManual: false`, `mode: "unsupported"`, `step: 1`)

## Local Media Server (`axum`, `127.0.0.1:0`)

- ทุก endpoint ตรวจ `Host: 127.0.0.1:<port>` และ constant-time `token`
- `GET /media/:token/preview.mjpeg` — MJPEG live camera stream (จำกัดสูงสุด 4 concurrent clients, `X-Content-Type-Options: nosniff`)
- `GET` / `HEAD /media/:token/videos/*rel_path` — DB-backed video playback พร้อม `resolve_safe_video_path`, Range `206 Partial Content` (clamp `end` ตาม RFC 9110), `X-Content-Type-Options: nosniff` (ไม่มี `Access-Control-Allow-Origin: *`)

หมายเหตุ `VideoItemDto`: `created_at` คือเวลาเริ่มคลิป (UTC) และ `ended_at` คือเวลาจบคลิป — แถวที่บันทึกก่อน schema v2 (v1.0.10 ลงไป) เก็บเวลาจบไว้ใน `created_at` และ `ended_at` เป็นค่าว่าง

## `config.json` ที่เกี่ยวข้องกับเว็บงาน (`work-site`)

- `workUrl` (ค่าเริ่มต้น `""`) — URL เว็บงานที่ใช้งานล่าสุด (`https://` สาธารณะเท่านั้น สูงสุด 2,048 ตัวอักษร)
- `workSites` (ค่าเริ่มต้น `[]`, สูงสุด `20` รายการ) — รายการเว็บงานที่บันทึกไว้ (`{ id, name, url }` โดย `name` ยาวสูงสุด 48 ตัวอักษร); หากโหลดไฟล์เก่าที่มีเฉพาะ `workUrl` และยังไม่มี `workSites` ระบบจะย้าย `workUrl` เป็นรายการแรก (`id: "site-1"`) ให้อัตโนมัติ
- `restrictWorkHosts` (ค่าเริ่มต้น `false`) — เมื่อ `false` เปิดเว็บ `https://` สาธารณะได้ทุกโดเมน (ยังบล็อก `http://`, userinfo, `localhost`, `.local`, hostname ไม่มี TLD และ IP เสมอ); เมื่อ `true` จำกัดเฉพาะโดเมนและซับโดเมนใน `allowedWorkHosts`
- `allowedWorkHosts` (ค่าเริ่มต้น `["cloudapp.eflowsys.com"]`, สูงสุด `50` รายการ) — รายการโดเมนที่อนุญาตเมื่อเปิด `restrictWorkHosts`

## `config.json` ที่เกี่ยวข้องกับการบันทึกและการบีบอัด/โฟกัสกล้อง

- `retentionDays` (ค่าเริ่มต้น `30`, สูงสุด `3650`, `0` = ไม่ลบอัตโนมัติ)
- `maxRecordingMinutes` (ค่าเริ่มต้น `60`, สูงสุด `480`, `0` = ไม่จำกัด)
- `autoCleanupMinFreeGb` (ค่าเริ่มต้น `0` = ปิด, สูงสุด `500` GB — ลบคลิปเก่าสุดที่ไม่ได้ปักหมุดเมื่อพื้นที่ว่างต่ำกว่าเกณฑ์)
- `videoQuality` (`"compact"` \| `"balanced"` \| `"high"`, ค่าเริ่มต้น `"balanced"`) — ระดับคุณภาพและ bitrate เป้าหมายสำหรับการเข้ารหัส H.264 VBR (ค่าที่ไม่ถูกต้องจะปรับกลับเป็น `"balanced"` ตอนโหลด); ปรับค่าได้ทันทีใน **ตั้งค่า → กล้อง** ผ่าน `set_video_quality`
- `cameraFocusMode` (`"auto"` \| `"manual"`, ค่าเริ่มต้น `"auto"`) — โหมดโฟกัสของกล้อง USB (ค่าที่ไม่ถูกต้องจะปรับกลับเป็น `"auto"` ตอนโหลด)
- `cameraFocusValue` (`number | null`, ค่าเริ่มต้น `null`) — ค่าโฟกัสที่จำไว้สำหรับโหมด `"manual"` (นำกลับมาตั้งให้กล้อง USB แบบ best-effort เมื่อเปิดหรือเชื่อมต่อกล้องใหม่); ปรับค่าได้ทันทีใน **ตั้งค่า → กล้อง** ผ่าน `set_camera_focus`
- ปรับค่า `retentionDays` / `maxRecordingMinutes` / `autoCleanupMinFreeGb` ได้ทันทีในหน้า **ตั้งค่า → นโยบายการบันทึก** ผ่าน `set_recording_policy` (หรือแก้ใน `%APPDATA%\PackingCam\PackingCam\config\config.json` แล้วเปิดโปรแกรมใหม่)

## `config.json` ที่เกี่ยวข้องกับการรายงานปัญหา

- `issueRepo` (ค่าเริ่มต้น `Korraphol/Packing-Cam`) — GitHub repository ที่รับรายงาน (ค่าที่ไม่ถูกต้องจะกลับเป็นค่าเริ่มต้นตอนโหลด)
- `issueEndpoint` (ค่าเริ่มต้น `""`) — URL ของ Issue Relay (`https://` เท่านั้น ห้าม userinfo, fragment, localhost หรือ private/link-local IP) สำหรับ override ค่าที่ฝังในโปรแกรม (`PACKING_CAM_ISSUE_ENDPOINT` ตอน build หรือตัวแปรสภาพแวดล้อม); เมื่อกำหนดค่าเอง โปรแกรมจะไม่ส่งหัวข้อ `X-Packing-Cam-Key` ไปยัง host ปลายทางเพื่อป้องกันการรั่วไหลของคีย์ (ดูวิธีติดตั้ง Relay ใน `docs/13-issue-relay-setup.md`)
- `issueRedact` (ค่าเริ่มต้น `true`) — ปิดบังเลขออเดอร์ (รวมส่วนชื่อไฟล์คลิป), ชื่อผู้บันทึก และชื่อผู้ใช้ Windows ใน log/คำอธิบาย/สถานะก่อนส่ง; รหัสผ่านใน URL, GitHub token และ media token ถูกปิดบังเสมอ
- Token (ไม่บังคับ เมื่อใช้ Issue Relay) อยู่ใน `%LOCALAPPDATA%\PackingCam\PackingCam\data\issue-token.bin` (DPAPI) หรืออ่านจาก `PACKING_CAM_ISSUE_TOKEN` ไม่เก็บใน `config.json` — ใช้ fine-grained token เฉพาะ repo ปลายทาง สิทธิ์ **Issues: Read and write** อย่างเดียว

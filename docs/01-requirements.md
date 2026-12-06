# 01 — Requirements

## เป้าหมาย

ให้สถานีแพ็กสามารถบันทึกวิดีโอขั้นตอนแพ็กสินค้าและเก็บไว้ตรวจย้อนหลังบนเครื่องสถานีได้อย่างรวดเร็ว ปลอดภัย และเชื่อถือได้

## ผู้ใช้

- ผู้แพ็กสินค้า (10–15 คน ใช้สถานีร่วมกันผ่าน operator/station field)
- หัวหน้างาน/ผู้ตรวจสอบ

## ขอบเขต Desktop Edition (Windows 10/11 64-bit)

- โปรแกรมติดตั้งเดสก์ท็อป (`.exe` NSIS / `.msi` WiX) ด้วย Rust + Tauri v2 + WebView2 + React 19
- เปิดกล้องเว็บแคม/USB ผ่าน Native Windows Media Foundation (`MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING` + เลือก native media type ของอุปกรณ์และตรวจค่าจริงจาก `GetNativeMediaType` + fallback) และกล้อง CCTV (`rtsp://`, `rtsps://`, `http://`, `https://`)
- สแกนบาร์โค้ด/QR ด้วยเครื่องสแกน USB หรือพิมพ์เลขออเดอร์เพื่อเริ่ม/จบคลิป พร้อมคิวสแกนระหว่างบันทึกไฟล์, กันสแกนซ้ำตลอดช่วง `stopping` และ 1.5 วินาทีใน `idle`, epoch guard ป้องกันสถานะทับกันหลัง `await`, ปฏิเสธข้อความผสมไทย-อังกฤษจาก Kedmanee, ปุ่มเชื่อมต่อกล้องใหม่/auto-reconnect (ไม่ชนกันระหว่างกำลัง reconnect) และกันการเปิดโปรแกรมซ้อน (single instance)
- อัดวิดีโอ H.264 MP4 ลงโฟลเดอร์ที่เลือกไว้ โดยจัดเก็บแยกตามเดือนและวันที่แบบกล้องวงจรปิด (`YYYY-MM_<MonthName>/YYYY-MM-DD/<order>-<stamp>-<millis>-<hex8>.mp4` เช่น `2026-12_December/2026-12-01/...mp4`) และยังอ่าน/นำเข้าคลิปเดิมแบบ `YYYY/MM/DD` ได้ตามปกติ
- ฝังข้อความลงในภาพทุกเฟรม (burn-in) ที่มุมซ้ายบน: `ORDER: <เลขออเดอร์>`, วันเวลาจริงของเฟรม `YYYY-MM-DD HH:MM:SS +07:00` (เดินตามคลิป) และ `STATION: …   OPERATOR: …` (ถ้ามี) — ข้อมูลยังติดอยู่ในคลิปแม้ไฟล์ถูกเปลี่ยนชื่อ ตัดต่อ หรืออัดใหม่ และแสดงในภาพพรีวิวระหว่างอัดด้วย
- บันทึก metadata ลง SQLite (schema v4, เวลาเริ่ม `created_at` + เวลาจบ `ended_at` + ที่มาของคลิป `origin`: `recorded`/`reconciled`/`legacy`) พร้อม SHA-256 digest, ลายเซ็น record (HMAC-SHA256 v2 ครอบ `id` และ `origin`), keyring กุญแจเดิมแบบไม่เขียนทับเมื่อ I/O ล้มเหลว, และ `audit_log` แบบ hash chain พร้อม signed high-water mark (`audit_hwm`); ปักหมุดกันลบได้; ค้นหาประวัติจากเลขออเดอร์/ผู้บันทึก/สถานี กรองช่วงวันที่ แสดงสถานะคลิปที่ไฟล์หาย (`missing`) แทนการซ่อน และเลือกดูจากปฏิทินเดือน/วันที่แบบกล้องวงจรปิด (`list_video_dates`)
- ลบคลิปเก่าที่ไม่ได้ปักหมุดอัตโนมัติหลัง `retentionDays` วัน (ค่าเริ่มต้น 30 วัน, ตั้งค่าได้ใน UI, ตรวจทุก 6 ชม.) โดยลบไฟล์ก่อนแล้วจึงลบข้อมูลใน DB; แสดงประมาณการชั่วโมงที่อัดได้และมีตัวเลือก opt-in ลบคลิปเก่าสุดเมื่อพื้นที่ว่างต่ำกว่าเกณฑ์; ไฟล์ที่บันทึกไม่สมบูรณ์ถูกย้ายไป `recovered/` พร้อม sidecar แทนการลบ และกวาด sidecar ค้าง
- จบคลิปอัตโนมัติเมื่อยาวเกิน `maxRecordingMinutes` (ค่าเริ่มต้น 60 นาที, ตั้งค่าได้ใน UI), พื้นที่ดิสก์เหลือ < 200 MB หรือกล้องหลุด พร้อมแจ้งสถานะทันที (`recording-stopped`) และคง close/shutdown guard จนงาน hash+DB (`PendingPersistTracker`) เสร็จสิ้น
- ตรวจหาและอัปเดตเวอร์ชันใหม่ได้จากภายในโปรแกรม (`check_for_update` / `install_update`) ผ่าน GitHub Releases (ช่อง `updateRepo` อ่านอย่างเดียวใน UI) โดยตรวจลายเซ็น **Ed25519** (`SHA256SUMS.txt.sig` ด้วยกุญแจหลัก `PACKING_CAM_UPDATE_PUBLIC_KEY` และกุญแจสำรอง `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY`) + ค่า **SHA-256** + optional **Authenticode** (`WinVerifyTrust` + `PACKING_CAM_SIGNER_THUMBPRINT`) ก่อนเปิดตัวติดตั้งอัตโนมัติ (fail-closed เมื่อไม่ได้ฝังกุญแจ, คงการตั้งค่า วิดีโอ และ SQLite ไว้ครบ)
- ส่งรายงานปัญหาเข้า GitHub Issues (ข้อความ/ข้อมูลเครื่อง/log เท่านั้น — ไม่มีระบบแนบรูป) พร้อมข้อความแจ้งเตือนว่าเป็นสาธารณะและต้องกดยินยอมก่อนส่ง ปิดบังเลขออเดอร์/ผู้บันทึก/สถานี/ชื่อเครื่อง/query credentials (`?pwd=`) และส่งออก log เป็นไฟล์ `.txt` ได้
- แสดงเว็บงาน (EFLOW `cloudapp.eflowsys.com` / WMS) ฝังในหน้าต่างหลักเป็น child webview `work-site` แบบ unprivileged, HTTPS-only ตาม allowlist

## ยังไม่รวม

- Web server / Node API / reverse proxy สำหรับใช้งานผ่านเบราว์เซอร์ภายนอก
- หลายสาขา / หลายองค์กร / cloud sync / auth

## คำถาม P0 (ปิดครบแล้ว)

1. วิดีโอต้องเก็บข้อมูลอะไรบ้าง
   - **answered:** order code + เวลาเริ่ม/จบ + duration + operator/station + ความละเอียด/fps + ขนาดไฟล์ + SHA-256 + path วิดีโอ
2. ต้องอ่านบาร์โค้ดอัตโนมัติไหม
   - **answered:** ใช่; ใช้เครื่องสแกนบาร์โค้ด USB / พิมพ์เลขออเดอร์เป็น trigger เริ่ม/จบคลิป
3. เก็บไฟล์นานแค่ไหน
   - **answered:** 30 วัน (ยกเว้นคลิปที่ปักหมุด); cleanup อัตโนมัติทุก 6 ชม.
4. ต้องทำงาน offline ไหม
   - **answered:** บันทึก/ค้นหา/ดูคลิปในเครื่องได้แม้อินเทอร์เน็ตหลุด; หน้าเว็บงานใช้ online ผ่าน HTTPS
5. ใช้กล้องประเภทไหน
   - **answered:** กล้องเว็บแคม/USB บน Windows 10/11 ผ่าน Windows Media Foundation
6. มีกี่สถานี/กี่ผู้ใช้
   - **answered:** 1 station, 10–15 users; มีช่อง operator/station (ยังไม่มี auth)

# 09 — คู่มือระบบอัปเดตอัตโนมัติ (Auto-Updater) และตัวถอนการติดตั้ง (Uninstall)

เอกสารนี้อธิบายการตั้งค่าและการทำงานของระบบเช็ก/อัปเดตเวอร์ชันอัตโนมัติผ่าน GitHub Releases (`tauri-plugin-updater` + Ed25519 signature) และระบบถอนการติดตั้ง 3 ส่วนบน Windows 10/11

---

## 1. การตั้งค่า Public/Private Key สำหรับ Auto-Updater (ทำครั้งเดียว)

เพื่อป้องกันไม่ให้แอปดาวน์โหลดและติดตั้งไฟล์ที่ถูกปลอมแปลง Tauri Updater บังคับตรวจลายเซ็น Ed25519 (minisign) ทุกครั้งก่อนติดตั้ง

### ขั้นตอนสร้างคู่กุญแจ

1. รันคำสั่งในโฟลเดอร์โปรเจกต์:
   ```bash
   npm run updater:keygen
   ```
   สคริปต์จะสร้างไฟล์กุญแจไว้นอก repo ที่ `~/.tauri/packing-cam-updater.key` (Private Key) และ `~/.tauri/packing-cam-updater.key.pub` (Public Key) พร้อมนำ Public Key ไปใส่ใน `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`) ให้อัตโนมัติ

2. ตั้งค่า GitHub Repository Secrets ที่ **Settings → Secrets and variables → Actions**:
   - `TAURI_SIGNING_PRIVATE_KEY` = เนื้อหาทั้งหมดในไฟล์ `~/.tauri/packing-cam-updater.key`
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` = รหัสผ่านของกุญแจ (ถ้าตั้งไว้ตอนสร้าง)

3. commit และ push `src-tauri/tauri.conf.json` (ห้าม commit ไฟล์ `.key` เด็ดขาด)

---

## 2. การทำงานใน GitHub Actions Release Workflow

เมื่อ push tag `v*` (เช่น `v1.0.6`):
1. job `sign-and-bundle` จะ build ตัวติดตั้ง `.exe` (NSIS) และ `.msi` (WiX) และเซ็น Authenticode ด้วย `signtool.exe` (ถ้าตั้งค่า PFX secret)
2. หลังจากเซ็น Authenticode แล้ว workflow จะใช้ `tauri signer sign` เซ็นไฟล์ `.exe` และ `.msi` เพื่อสร้าง `*.sig` (ทำหลัง `signtool` เพื่อไม่ให้ hash เปลี่ยน)
3. สร้างไฟล์ `latest.json` (UTF-8 without BOM) ที่มี key `windows-x86_64-nsis`, `windows-x86_64-msi`, และ `windows-x86_64` ชี้ไปยังไฟล์บน GitHub Releases
4. คำนวณ `SHA256SUMS.txt` ครอบคลุมไฟล์ release ทั้งหมด

---

## 3. การเช็กและอัปเดตเวอร์ชันในแอป

- หลังเปิดแอป 3 วินาที (เมื่อตั้งค่า `pubkey` แล้ว) แอปจะเช็กอัปเดตจาก `https://github.com/Korraphol/Packing-Cam/releases/latest/download/latest.json` แบบไม่รบกวนการทำงาน (หากเครื่อง offline จะข้ามเงียบ ๆ)
- ผู้ใช้สามารถกด **"ตรวจหาอัปเดต"** ในแท็บ **ตั้งค่า** → **อัปเดตเวอร์ชันและถอนการติดตั้ง** ได้ตลอดเวลา
- เมื่อพบเวอร์ชันใหม่ กด **"อัปเดตเป็น v..."** แอปจะ:
  1. ปฏิเสธหากกำลังอัดคลิปอยู่
  2. ดาวน์โหลดตัวติดตั้งพร้อมแสดงความคืบหน้า (`update-progress`)
  3. ตรวจลายเซ็น Ed25519
  4. ปิดกล้องและรันตัวติดตั้งแบบ `passive` แล้วรีสตาร์ตแอปอัตโนมัติ

---

## 4. ระบบถอนการติดตั้ง (Uninstall) 3 ส่วน

1. **ปุ่มในแท็บ ตั้งค่า**: กด **"ถอนการติดตั้ง"** → ยืนยัน 2 ขั้นตอน
   - หากติดตั้งแบบ **NSIS** จะเรียก `uninstall.exe` ข้างตัวโปรแกรม (ตรวจว่าเป็นไฟล์จริง ไม่ใช่ symlink)
   - หากติดตั้งแบบ **MSI** จะค้นหา ProductCode GUID จาก Windows Uninstall Registry (`HKCU`/`HKLM`) ด้วย Win32 API แล้วเรียก `msiexec.exe /x {GUID}`
   - หากไม่พบทั้งคู่ จะเปิดหน้า **Windows Apps & Features** (`ms-settings:appsfeatures`)
2. **Start Menu Shortcut**: ตัวติดตั้ง NSIS สร้างชอร์ตคัต `Uninstall Packing Cam` ใน Start Menu และลบออกให้อัตโนมัติเมื่อถอนการติดตั้ง
3. **ความปลอดภัยของข้อมูลหลักฐาน**:
   - ตอนถอนการติดตั้ง (โหมดปกติที่ไม่ใช่การอัปเดตเงียบ `IfSilent`) NSIS จะถามผู้ใช้ว่าต้องการลบไฟล์ตั้งค่า (`config.json`) และแคช WebView2 ด้วยหรือไม่ (ค่าเริ่มต้น **No**)
   - **ไฟล์วิดีโอ (`.mp4`)** และ **ฐานข้อมูล SQLite (`packing-cam.db`)** จะ **ไม่ถูกลบ** ไม่ว่ากรณีใด ๆ

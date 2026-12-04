# 05 — คู่มือ Self-Signed Code Signing (ใช้ภายในองค์กร)

> ใช้เมื่อติดตั้ง **Packing Cam** บนเครื่องแพ็กสินค้าภายในบริษัทเอง (ไม่ต้องซื้อ Certificate รายปี) และใช้ผูกใบรับรองผู้เผยแพร่เพื่อเปิดใช้งานตัวอัปเดตในโปรแกรมอย่างปลอดภัย

---

## ภาพรวม

1. สร้าง **Self-Signed Code Signing Certificate** (อายุเริ่มต้น 2 ปี) ได้ 3 ไฟล์:
   - `packing-cam-signing.pfx` (มี private key — **ห้าม commit ลง Git** และตั้งรหัสผ่านให้ปลอดภัย)
   - `packing-cam-signing.pfx.b64` (ข้อความ Base64 ของ `.pfx` สำหรับคัดลอกไปใส่ **GitHub Environment Secrets** — **ลบทิ้งทันทีหลังใส่เสร็จ**)
   - `packing-cam-signing.cer` (public certificate — นำไปติดตั้งบนเครื่องสถานีแพ็กครั้งเดียว และดึงค่า thumbprint ไปใส่ Repository Variable)
2. ตั้งค่า **GitHub Environment `windows-signing`** พร้อม **Environment Secrets** (ไม่ใช่ Repository Secrets!), **Required reviewers**, กฎ deployment เฉพาะ tag `v*` และตั้งค่า **Repository Variable `PACKING_CAM_SIGNER_THUMBPRINT`** เพื่อให้:
   - job `build-windows` ฝัง public thumbprint ไว้ตอนคอมไพล์ (โดยไม่เห็น PFX secrets) เพื่อเปิดใช้งานการตรวจ Authenticode ในตัวอัปเดตของแอป
   - job `sign-and-bundle` ตรวจว่าใบรับรองที่ import ตรงกับ `PACKING_CAM_SIGNER_THUMBPRINT` แล้วเซ็นทั้ง `packing-cam.exe`, FFmpeg runtime และตัวติดตั้ง `.exe`/`.msi` (โดยถอดกุญแจออกจาก `Cert:\CurrentUser\My` ทันทีระหว่างขั้นตอน `tauri bundle`)
3. ติดตั้ง `.cer` ลงเครื่องแพ็กสินค้าแต่ละเครื่องครั้งเดียว

---

## ขั้นตอนที่ 1: สร้าง Certificate (ทำครั้งเดียวบนเครื่อง Windows)

เปิด PowerShell ในโฟลเดอร์โปรเจกต์ แล้วรัน:

```powershell
.\scripts\windows-self-sign.ps1 -Action Generate
```

สคริปต์จะถามรหัสผ่านสำหรับไฟล์ `.pfx` แบบซ่อน (**อย่างน้อย 16 ตัวอักษร** — แนะนำให้สุ่มจาก password manager) เข้ารหัส `.pfx` แบบ AES-256 เมื่อ Windows รองรับ (Windows 10 1809+/Server 2019+) สร้างไฟล์ `packing-cam-signing.pfx`, `packing-cam-signing.pfx.b64` และ `packing-cam-signing.cer` จากนั้นจะลบ private key ออกจาก `Cert:\CurrentUser\My` ให้อัตโนมัติ

อ่านค่า **Thumbprint** (public) ของใบรับรองจากไฟล์ `.cer` เพื่อนำไปตั้งค่าในขั้นตอนที่ 2:

```powershell
$cer = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2('.\packing-cam-signing.cer')
"SHA-1  : $($cer.Thumbprint)"
$sha256 = [Security.Cryptography.SHA256]::Create()
"SHA-256: $(([BitConverter]::ToString($sha256.ComputeHash($cer.RawData)) -replace '-', ''))"
$sha256.Dispose()
```

*(ตัวอัปเดตและ CI รองรับทั้ง SHA-1 ความยาว 40 ตัวอักษร และ SHA-256 ความยาว 64 ตัวอักษร แนะนำใช้ SHA-256)*

---

## ขั้นตอนที่ 2: ตั้งค่า GitHub Environment Secrets และ Repository Variables

### 2.1 สร้างและป้องกัน Environment `windows-signing` (บังคับ)

เข้าไปที่ GitHub Repo **Settings → Environments → `windows-signing`** (สร้างใหม่ถ้ายังไม่มี):

1. เปิด **Required reviewers** และเพิ่มเจ้าของโปรเจกต์อย่างน้อย 1 คน (เพื่อยืนยันก่อน job `sign-and-bundle` ดึงกุญแจมาเซ็นโค้ดทุกครั้ง)
2. ใน **Deployment branches and tags** เลือก **Selected branches and tags** → กด **Add deployment branch or tag rule** → เลือก **Tag** และใส่รูปแบบ **`v*`** เท่านั้น (ห้ามอนุญาต branch ทั่วไป เพื่อป้องกันไม่ให้ PR หรือ `workflow_dispatch` บน branch ดึงกุญแจเซ็นโค้ดได้)
3. ในหัวข้อ **Environment secrets** ของ `windows-signing` (**ห้ามใส่เป็น Repository secrets!**) ให้เพิ่ม 2 ค่า:

| Environment Secret (`windows-signing`) | ค่าที่ใส่ |
|---|---|
| `WINDOWS_SIGN_PFX_BASE64` | เนื้อหาในไฟล์ `packing-cam-signing.pfx.b64` (**เมื่อใส่เสร็จให้ลบไฟล์ `.pfx.b64` ทิ้งทันที**) |
| `WINDOWS_SIGN_PFX_PASSWORD` | รหัสผ่านที่ตั้งไว้สำหรับไฟล์ `.pfx` |

> **ทำไมต้องเป็น Environment secrets ไม่ใช่ Repository secrets?**
> Repository secrets สามารถถูกอ่านได้จากทุก workflow และทุก branch ทำให้การกั้นด้วย Environment ไม่มีผลจริง การเก็บไว้ใน Environment `windows-signing` พร้อม Required reviewers + tag rule `v*` ทำให้มีเฉพาะ tag release ที่ได้รับอนุมัติเท่านั้นที่เข้าถึงกุญแจได้

### 2.2 ตั้งค่า Repository Variable `PACKING_CAM_SIGNER_THUMBPRINT` (เปิดใช้ตัวอัปเดตในโปรแกรม)

เข้าไปที่ GitHub Repo **Settings → Secrets and variables → Actions → Variables → New repository variable** แล้วเพิ่ม:

| Repository Variable | ค่าที่ใส่ | หน้าที่ |
|---|---|---|
| `PACKING_CAM_SIGNER_THUMBPRINT` | ค่า Thumbprint (SHA-256 64 ตัวอักษร หรือ SHA-1 40 ตัวอักษร) จากขั้นตอนที่ 1 (เป็นค่า public ไม่ใช่ความลับ) | ฝังในไบนารีตอน `build-windows` เพื่อให้ตัวอัปเดตตรวจ Authenticode + thumbprint ก่อนรันตัวติดตั้ง และให้ `sign-and-bundle` ตรวจยืนยันใบรับรองตรงกันก่อนเซ็น |
| `REQUIRE_SIGNED_RELEASE` *(ไม่บังคับ)* | `true` | บังคับให้ CI ล้มเหลวเสมอถ้าไม่มี PFX secrets (หมายเหตุ: เมื่อตั้ง `PACKING_CAM_SIGNER_THUMBPRINT` แล้ว CI จะบังคับต้องเซ็นและ thumbprint ต้องตรงกันโดยอัตโนมัติ) |

*(สถานะชั่วคราวก่อนตั้งใบรับรอง: หากยังไม่ตั้งทั้ง `PACKING_CAM_SIGNER_THUMBPRINT` และ `WINDOWS_SIGN_PFX_BASE64` workflow จะยัง build ตัวติดตั้งแบบ unsigned ลงใน **Draft Release** ให้ได้ แต่ **ปุ่มติดตั้งอัปเดตในโปรแกรมจะถูกปิดไว้โดยอัตโนมัติ** จนกว่าจะมีใบรับรองและ thumbprint ครบถ้วน)*

### 2.3 ลบ Secret เก่าของตัวอัปเดตเดิม (ถ้ามี)

เข้าไปตรวจที่ **Settings → Secrets and variables → Actions → Secrets** ทั้งระดับ Repository และ Environment:
- หากมี secret เก่าจากตัวอัปเดต Tauri รุ่นเดิม เช่น `TAURI_SIGNING_PRIVATE_KEY` หรือ `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` **ให้ลบทิ้งทั้งหมด** เพราะโปรเจกต์ไม่ได้ใช้งานแล้ว

### 2.4 สิ่งที่ CI ทำเมื่อ push tag `v*`

1. `build-windows` ตรวจว่าเลข tag `vX.Y.Z` ตรงกับ `package.json`, `src-tauri/Cargo.toml` และ `src-tauri/tauri.conf.json`, รัน test/lint/audit (`--locked` + `.cargo/audit.toml`), ดาวน์โหลดและตรวจ SHA-256 + `LICENSE.txt` ของ FFmpeg, และคอมไพล์ `packing-cam.exe` พร้อมฝัง `PACKING_CAM_SIGNER_THUMBPRINT` (ไม่มี PFX secrets ใน job นี้)
2. `sign-and-bundle` (รันใน Environment `windows-signing` หลังผู้ตรวจอนุมัติ):
   - import PFX ชั่วคราว → ตรวจ thumbprint ตรงกับ `PACKING_CAM_SIGNER_THUMBPRINT` → เซ็น `packing-cam.exe` และ `ffmpeg.exe` + `*.dll` ด้วย SHA-256 + Timestamp (`https://timestamp.digicert.com`) → **ลบใบรับรอง, private key และไฟล์ `.pfx` ทันทีใน `finally`**
   - รัน `tauri bundle --no-binary-patching` ใน step แยกที่ **ไม่มี secrets และไม่มีกุญแจใน cert store**
   - re-import PFX ชั่วคราว → เซ็นตัวติดตั้ง `.exe` (NSIS) และ `.msi` (WiX) → ลบกุญแจใน `finally` → สร้าง `SHA256SUMS.txt`
3. `smoke-test-windows` ตรวจ `SHA256SUMS.txt`, ทดสอบติดตั้ง `.exe` แบบ silent (`/S`) + เปิดแอปสั้น ๆ + ถอนการติดตั้ง และทดสอบติดตั้ง/ถอน `.msi` แบบ silent (`msiexec /qn /norestart`)
4. `release` สร้าง **Draft Release** บน GitHub (ไม่ publish ทันทีและไม่เขียนทับ release ที่ publish แล้ว) เพื่อให้เจ้าของทดสอบบนเครื่องสถานีจริงก่อนกด **Publish release** ด้วยมือ

---

## ขั้นตอนที่ 3: ติดตั้ง `.cer` บนเครื่องสถานีแพ็ก (ทำครั้งเดียวต่อเครื่อง)

คัดลอกเฉพาะไฟล์ `packing-cam-signing.cer` ไปที่เครื่องแพ็กสินค้า เปิด PowerShell แบบ **Run as Administrator** แล้วรัน:

```powershell
.\scripts\windows-self-sign.ps1 -Action Trust -CertPath .\packing-cam-signing.cer
```

สคริปต์จะนำเข้าใบรับรองไปยัง `Cert:\LocalMachine\Root` และ `Cert:\LocalMachine\TrustedPublisher` ทำให้ Windows และตัวอัปเดตในโปรแกรมเชื่อถือตัวติดตั้งและโปรแกรม Packing Cam ในเครื่องนั้นทันที

---

## ข้อควรระวังและแนวทางระยะยาว (จากรีวิวรอบ 5 และรอบ 7 — `docs/10-security-review.md`, `docs/12-full-review-and-improvement-plan.md`)

- ใบรับรอง self-signed ที่ติดตั้งลง `Trusted Root` + `Trusted Publishers` ทำให้ **ใครก็ตามที่ได้ไฟล์ `.pfx` และรหัสผ่านไป สามารถเซ็นโปรแกรมใด ๆ ให้ทุกสถานีเชื่อถือได้** — เก็บ `.pfx` แบบออฟไลน์ ลบ `.pfx`/`.pfx.b64` ออกจากเครื่องที่ใช้สร้างหลังใส่ Environment Secrets และหมุนใบรับรองทันทีเมื่อสงสัยว่ารั่ว (ถอด `.cer` เดิมออกจากทุกสถานีและอัปเดต `PACKING_CAM_SIGNER_THUMBPRINT`)
- ห้ามเก็บ `WINDOWS_SIGN_PFX_BASE64` / `WINDOWS_SIGN_PFX_PASSWORD` ไว้เป็น Repository Secrets และต้องเปิด **Required reviewers** + กฎ tag `v*` บน Environment `windows-signing` เสมอ
- ห้ามสอนผู้ใช้กด **Run anyway** กับไฟล์ที่ไม่มีลายเซ็นหรือ SHA-256 ไม่ตรงกับ `SHA256SUMS.txt`
- ระยะยาวแนะนำย้ายไปใช้บริการเซ็นโค้ดที่ key อยู่ใน HSM และ export ไม่ได้ (เช่น Azure Trusted Signing หรือใบรับรอง OV/EV บน HSM/token) ซึ่งยังช่วยให้ได้ SmartScreen reputation โดยไม่ต้องติดตั้ง `.cer` ลง Trusted Root

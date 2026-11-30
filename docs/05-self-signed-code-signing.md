# 05 — คู่มือ Self-Signed Code Signing (ใช้ภายในองค์กร)

> ใช้เมื่อติดตั้ง **Packing Cam** บนเครื่องแพ็กสินค้าภายในบริษัทเอง (ไม่ต้องซื้อ Certificate รายปี)

---

## ภาพรวม

1. สร้าง **Self-Signed Code Signing Certificate** (อายุเริ่มต้น 2 ปี) ได้ 3 ไฟล์:
   - `packing-cam-signing.pfx` (มี private key — **ห้าม commit ลง Git** และตั้งรหัสผ่านให้ปลอดภัย)
   - `packing-cam-signing.pfx.b64` (ข้อความ Base64 ของ `.pfx` สำหรับคัดลอกไปใส่ GitHub Secrets — **ลบทิ้งทันทีหลังใส่ใน Secrets เสร็จ**)
   - `packing-cam-signing.cer` (public certificate — นำไปติดตั้งบนเครื่องสถานีแพ็กครั้งเดียว)
2. ใส่เนื้อหาใน `.pfx.b64` และรหัสผ่านไว้ใน **GitHub Actions Secrets** เพื่อให้ทุก Release เซ็นทั้ง `packing-cam.exe` และตัวติดตั้ง `.exe`/`.msi` ให้อัตโนมัติ (CI ใช้ `Import-PfxCertificate` + `/sha1` โดยไม่ส่งรหัสผ่านทาง command line)
3. ติดตั้ง `.cer` ลงเครื่องแพ็กสินค้าแต่ละเครื่องครั้งเดียว

---

## ขั้นตอนที่ 1: สร้าง Certificate (ทำครั้งเดียวบนเครื่อง Windows)

เปิด PowerShell ในโฟลเดอร์โปรเจกต์ แล้วรัน:

```powershell
.\scripts\windows-self-sign.ps1 -Action Generate
```

สคริปต์จะถามรหัสผ่านสำหรับไฟล์ `.pfx` แบบซ่อน (**อย่างน้อย 16 ตัวอักษร** — แนะนำให้สุ่มจาก password manager) เข้ารหัส `.pfx` แบบ AES-256 เมื่อ Windows รองรับ (Windows 10 1809+/Server 2019+) สร้างไฟล์ `packing-cam-signing.pfx`, `packing-cam-signing.pfx.b64` และ `packing-cam-signing.cer` จากนั้นจะลบ private key ออกจาก `Cert:\CurrentUser\My` ให้อัตโนมัติ

---

## ขั้นตอนที่ 2: ตั้งค่า GitHub Secrets (เพื่อให้ CI เซ็นไฟล์อัตโนมัติ)

เข้าไปที่ GitHub Repo **Settings → Secrets and variables → Actions → New repository secret** แล้วเพิ่ม 2 ค่า:

| Secret Name | ค่าที่ใส่ |
|---|---|
| `WINDOWS_SIGN_PFX_BASE64` | เนื้อหาในไฟล์ `packing-cam-signing.pfx.b64` (เมื่อใส่เสร็จให้ลบไฟล์ `.pfx.b64` ทิ้ง) |
| `WINDOWS_SIGN_PFX_PASSWORD` | รหัสผ่านที่ตั้งไว้สำหรับไฟล์ `.pfx` |

เมื่อตั้งค่าแล้ว ทุกครั้งที่รัน workflow `Build Windows 64-bit Installer` (หรือ push tag `v*`) ตัวติดตั้ง `.exe` และ `.msi` จะถูกเซ็นด้วย SHA-256 + Timestamp (`https://timestamp.digicert.com`) ให้อัตโนมัติใน job `sign-and-bundle` แยกจาก job build พร้อมสร้าง `SHA256SUMS.txt`

*(ถ้ายังไม่ได้ใส่ Secrets ทั้งสองตัว workflow จะยัง build ไฟล์แบบ unsigned ให้ตามปกติ)*

---

## ขั้นตอนที่ 3: ติดตั้ง `.cer` บนเครื่องสถานีแพ็ก (ทำครั้งเดียวต่อเครื่อง)

คัดลอกเฉพาะไฟล์ `packing-cam-signing.cer` ไปที่เครื่องแพ็กสินค้า เปิด PowerShell แบบ **Run as Administrator** แล้วรัน:

```powershell
.\scripts\windows-self-sign.ps1 -Action Trust -CertPath .\packing-cam-signing.cer
```

สคริปต์จะนำเข้าใบรับรองไปยัง `Cert:\LocalMachine\Root` และ `Cert:\LocalMachine\TrustedPublisher` ทำให้ Windows เชื่อถือตัวติดตั้งและโปรแกรม Packing Cam ในเครื่องนั้นทันที

---

## ข้อควรระวังและแนวทางระยะยาว (จากรีวิวรอบ 5 — `docs/10-security-review.md`, G8)

- ใบรับรอง self-signed ที่ติดตั้งลง `Trusted Root` + `Trusted Publishers` ทำให้ **ใครก็ตามที่ได้ไฟล์ `.pfx` และรหัสผ่านไป สามารถเซ็นโปรแกรมใด ๆ ให้ทุกสถานีเชื่อถือได้** — เก็บ `.pfx` แบบออฟไลน์ ลบ `.pfx`/`.pfx.b64` ออกจากเครื่องที่ใช้สร้างหลังใส่ GitHub Secrets และหมุนใบรับรองทันทีเมื่อสงสัยว่ารั่ว (ถอด `.cer` เดิมออกจากทุกสถานี)
- ใน GitHub ให้ตั้ง Environment `windows-signing` ให้มี **Required reviewers** และจำกัด deployment เฉพาะ tag `v*` (ตรวจจาก repo ไม่ได้ ต้องตั้งใน Settings → Environments)
- ห้ามสอนผู้ใช้กด **Run anyway** กับไฟล์ที่ไม่มีลายเซ็นหรือ SHA-256 ไม่ตรงกับ `SHA256SUMS.txt`
- ระยะยาวแนะนำย้ายไปใช้บริการเซ็นโค้ดที่ key อยู่ใน HSM และ export ไม่ได้ (เช่น Azure Trusted Signing หรือใบรับรอง OV/EV บน HSM/token) ซึ่งยังช่วยให้ได้ SmartScreen reputation โดยไม่ต้องติดตั้ง `.cer` ลง Trusted Root


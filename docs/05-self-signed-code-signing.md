# 05 — คู่มือ Self-Signed Code Signing (ใช้ภายในองค์กร)

> ใช้เมื่อติดตั้ง **Packing Cam** บนเครื่องแพ็กสินค้าภายในบริษัทเอง (ไม่ต้องซื้อ Certificate รายปี)

---

## ภาพรวม

1. สร้าง **Self-Signed Code Signing Certificate** 1 ชุด ได้ 2 ไฟล์:
   - `packing-cam-signing.pfx` (มี private key — **ห้าม commit ลง Git** และตั้งรหัสผ่านให้ปลอดภัย)
   - `packing-cam-signing.cer` (public certificate — นำไปติดตั้งบนเครื่องสถานีแพ็กครั้งเดียว)
2. ใส่ `.pfx` (รูปแบบ Base64) และรหัสผ่านไว้ใน **GitHub Actions Secrets** เพื่อให้ทุก Release เซ็นทั้ง `packing-cam.exe` และตัวติดตั้ง `.exe`/`.msi` ให้อัตโนมัติ
3. ติดตั้ง `.cer` ลงเครื่องแพ็กสินค้าแต่ละเครื่องครั้งเดียว

---

## ขั้นตอนที่ 1: สร้าง Certificate (ทำครั้งเดียวบนเครื่อง Windows)

เปิด PowerShell ในโฟลเดอร์โปรเจกต์ แล้วรัน:

```powershell
.\scripts\windows-self-sign.ps1 -Action Generate
```

สคริปต์จะถามรหัสผ่านสำหรับไฟล์ `.pfx` จากนั้นจะสร้างไฟล์ `packing-cam-signing.pfx` และ `packing-cam-signing.cer` พร้อมพิมพ์ข้อความ Base64 ของ `.pfx` ออกมาบนหน้าจอ

---

## ขั้นตอนที่ 2: ตั้งค่า GitHub Secrets (เพื่อให้ CI เซ็นไฟล์อัตโนมัติ)

เข้าไปที่ GitHub Repo **Settings → Secrets and variables → Actions → New repository secret** แล้วเพิ่ม 2 ค่า:

| Secret Name | ค่าที่ใส่ |
|---|---|
| `WINDOWS_SIGN_PFX_BASE64` | ข้อความ Base64 ที่ได้จากขั้นตอนที่ 1 |
| `WINDOWS_SIGN_PFX_PASSWORD` | รหัสผ่านที่ตั้งไว้สำหรับไฟล์ `.pfx` |

เมื่อตั้งค่าแล้ว ทุกครั้งที่รัน workflow `Build Windows 64-bit Installer` (หรือ push tag `v*`) ตัวติดตั้ง `.exe` และ `.msi` จะถูกเซ็นด้วย SHA-256 + Timestamp (`http://timestamp.digicert.com`) ให้อัตโนมัติ

*(ถ้ายังไม่ได้ใส่ Secrets ทั้งสองตัว workflow จะยัง build ไฟล์แบบ unsigned ให้ตามปกติ)*

---

## ขั้นตอนที่ 3: ติดตั้ง `.cer` บนเครื่องสถานีแพ็ก (ทำครั้งเดียวต่อเครื่อง)

คัดลอกเฉพาะไฟล์ `packing-cam-signing.cer` ไปที่เครื่องแพ็กสินค้า เปิด PowerShell แบบ **Run as Administrator** แล้วรัน:

```powershell
.\scripts\windows-self-sign.ps1 -Action Trust -CertPath .\packing-cam-signing.cer
```

สคริปต์จะนำเข้าใบรับรองไปยัง `Cert:\LocalMachine\Root` และ `Cert:\LocalMachine\TrustedPublisher` ทำให้ Windows เชื่อถือตัวติดตั้งและโปรแกรม Packing Cam ในเครื่องนั้นทันที

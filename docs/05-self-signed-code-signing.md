# 05 — คู่มือ Release Signing และ Code Signing (ใช้ภายในองค์กร)

> ใช้เมื่อติดตั้ง **Packing Cam** บนเครื่องแพ็กสินค้าภายในบริษัทเอง (ไม่ต้องซื้อ Certificate รายปี) เพื่อผูกกุญแจหรือใบรับรองผู้เผยแพร่และเปิดใช้งานตัวอัปเดตในโปรแกรมอย่างปลอดภัย

---

## วิธีที่ 1 (แนะนำสำหรับใช้ภายในองค์กร): ลงนาม `SHA256SUMS.txt` ด้วย Ed25519 (ไม่ต้องติดตั้ง `.cer` บนเครื่องสถานี)

วิธีนี้ใช้คู่กุญแจ **Ed25519** ลงนามไฟล์ `SHA256SUMS.txt` เป็น `SHA256SUMS.txt.sig` ตอนออก release และฝัง public key (`PACKING_CAM_UPDATE_PUBLIC_KEY`) ไว้ในไบนารีตอนคอมไพล์ ทำให้ตัวอัปเดตในโปรแกรมตรวจลายเซ็นผู้เผยแพร่และค่า SHA-256 ได้ทันทีโดยไม่ต้องนำเข้า `.cer` ลงเครื่องสถานีแพ็ก

### ขั้นตอนที่ 1: สร้างคู่กุญแจ Ed25519 (ทำครั้งเดียว)

เปิดเทอร์มินัลในโฟลเดอร์โปรเจกต์ แล้วรัน:

```bash
node scripts/release-signing-key.mjs generate
```

คำสั่งนี้จะสร้างไฟล์ 2 ไฟล์ในโฟลเดอร์ปัจจุบัน:
- `packing-cam-update-signing.key` — **Private key (ความลับ ห้าม commit ลง Git)** สำหรับนำไปใส่ใน GitHub Environment Secret แล้ว **ลบทิ้งจากเครื่องทันทีหลังอัปโหลดเสร็จ** (หรือเก็บสำรองแบบออฟไลน์ในที่ปลอดภัย)
- `packing-cam-update-signing.pub` — **Public key (64-hex)** สำหรับนำไปใส่ใน GitHub Repository Variable (เป็นค่า public ไม่ใช่ความลับ)

หากต้องการตรวจสอบลายเซ็นของไฟล์ด้วยตนเอง สามารถใช้คำสั่งแบบระบุครบ `--file`, `--sig` และ `--version` (และ `--pub` หรือตัวแปรสภาพแวดล้อม `PACKING_CAM_UPDATE_PUBLIC_KEY`):

```bash
node scripts/release-signing-key.mjs verify \
  --file SHA256SUMS.txt \
  --sig SHA256SUMS.txt.sig \
  --version 1.0.21 \
  --pub <64-hex-public-key>
```

### ขั้นตอนที่ 2: สถานะการตั้งค่าบน Repo / CI vs สิ่งที่เจ้าของต้องตั้งใน GitHub Admin UI

> **แยกสถานะให้ชัดเจน (`T3`, `S61`, `S81`):**
> - **✅ เสร็จแล้วฝั่ง Repo / CI (`.github/workflows/build-windows.yml`, `scripts/release-signing-key.mjs`, `updater.rs`):** แยก job `build-windows` (ไม่มี signing secrets) ออกจาก `sign-and-bundle`, รองรับ `PACKING_CAM_UPDATE_PUBLIC_KEY` + กุญแจสำรอง `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY`, บังคับ `--locked` และ `.cargo/audit.toml`, `sign_release` ปฏิเสธการลงนามหาก `github.ref != refs/tags/v<package.json version>`, `tag build` (`refs/tags/v*`) จะ fail ทันทีหากไม่มี public key หรือไม่มี `.sig`/Authenticode, และ normalize thumbprint ที่มี `-`
> - **✅ ตั้งค่าใน GitHub Admin UI ของ `Korraphol/Packing-Cam` แล้ว (`S81`, 2026-12-06):**
>   1. Environment `windows-signing`: เปิด **Required reviewers** (`Korraphol`) และตั้ง **Deployment branches and tags** เฉพาะ **Tag `v*`** (คง `PACKING_CAM_UPDATE_SIGNING_KEY` ไว้ครบ)
>   2. **Repository Rulesets:** สร้าง tag ruleset `Protect release tags v*` (`refs/tags/v*` ห้ามแก้/ลบ/force-push) และ branch ruleset `Protect main branch` (`main` ห้ามลบ/force-push)
>   3. **Immutable releases:** เปิดใช้งานแล้ว (`enabled: true`)
>   4. **Repository Variables:** ตั้ง `PACKING_CAM_UPDATE_PUBLIC_KEY` และ `REQUIRE_SIGNED_RELEASE=true` แล้ว (ส่วน `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY` เป็นตัวเลือกเสริมหากสร้างกุญแจสำรองภายหลัง)
>   5. **ลบ Secret เดิมที่ไม่ได้ใช้แล้ว:** ลบ `TAURI_SIGNING_PRIVATE_KEY` และ `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` ออกจาก Repository Secrets เรียบร้อยแล้ว

เข้าไปที่ GitHub Repo **Settings → Environments → `windows-signing`** (สร้างใหม่ถ้ายังไม่มี):

1. เปิด **Required reviewers** และเพิ่มเจ้าของโปรเจกต์อย่างน้อย 1 คน (เพื่อยืนยันก่อน job `sign-and-bundle` ดึงกุญแจมาลงนามทุกครั้ง)
2. ใน **Deployment branches and tags** เลือก **Selected branches and tags** → กด **Add deployment branch or tag rule** → เลือก **Tag** และใส่รูปแบบ **`v*`** เท่านั้น (ห้ามอนุญาต branch ทั่วไป เพื่อป้องกันไม่ให้ PR หรือ `workflow_dispatch` บน branch ดึงกุญแจลงนามได้)
3. ในหัวข้อ **Environment secrets** ของ `windows-signing` (**ห้ามใส่เป็น Repository secrets!**) ให้เพิ่ม:

| Environment Secret (`windows-signing`) | ค่าที่ใส่ |
|---|---|
| `PACKING_CAM_UPDATE_SIGNING_KEY` | เนื้อหาจากไฟล์ `packing-cam-update-signing.key` (**เมื่อใส่เสร็จให้ลบไฟล์ `.key` ออกจากเครื่องทันที**) |

4. เข้าไปที่ **Settings → Secrets and variables → Actions → Variables → New repository variable** แล้วเพิ่ม:

| Repository Variable | ค่าที่ใส่ | หน้าที่ |
|---|---|---|
| `PACKING_CAM_UPDATE_PUBLIC_KEY` | ค่า 64-hex public key จากไฟล์ `packing-cam-update-signing.pub` | ฝังในไบนารีตอน `build-windows` เพื่อให้ตัวอัปเดตตรวจลายเซ็น `SHA256SUMS.txt.sig` ก่อนดาวน์โหลดและติดตั้ง |
| `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY` *(แนะนำ)* | ค่า 64-hex public key ของกุญแจสำรอง (เก็บ private key แบบ offline) | ฝังเป็นกุญแจสำรองในไบนารี (`updater.rs` ยอมรับลายเซ็นจากกุญแจใดก็ได้ในชุด primary + backup) ใช้หมุนกุญแจโดยไม่ตัดสถานีเก่า |
| `REQUIRE_SIGNED_RELEASE` *(แนะนำ)* | `true` | บังคับให้ tag release ล้มเหลวทันทีหากไม่มีกุญแจหรือขั้นตอนลงนามไม่ทำงาน |

> **ลบ Secret เก่าของตัวอัปเดตเดิม (ถ้ามี):** เข้าไปตรวจที่ **Settings → Secrets and variables → Actions → Secrets** ทั้งระดับ Repository และ Environment หากมี `TAURI_SIGNING_PRIVATE_KEY` หรือ `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` **ให้ลบทิ้งทั้งหมด** เพราะโปรเจกต์ไม่ได้ใช้งานแล้ว

### ขั้นตอนที่ 3: สิ่งที่ CI ทำเมื่อ push tag `v*`

1. `build-windows` ตรวจว่าเลข tag `vX.Y.Z` ตรงกับ `package.json`, `src-tauri/Cargo.toml` และ `src-tauri/tauri.conf.json`, รัน test/lint/audit (`--locked` + `.cargo/audit.toml`), ดาวน์โหลดและตรวจ SHA-256 + `LICENSE.txt` ของ FFmpeg, และคอมไพล์ `packing-cam.exe` พร้อมฝัง `PACKING_CAM_UPDATE_PUBLIC_KEY` + `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY` (ไม่มี signing secrets ใน job นี้)
2. `sign-and-bundle` (รันใน Environment `windows-signing` หลังผู้ตรวจอนุมัติ และตรวจ `github.ref == refs/tags/v<version>`) สร้าง bundle `.exe` (NSIS) และ `.msi` (WiX), สร้าง `SHA256SUMS.txt` และลงนามด้วย `PACKING_CAM_UPDATE_SIGNING_KEY` ได้เป็น `SHA256SUMS.txt.sig` (หากเป็น branch `workflow_dispatch` หรือ version ไม่ตรง จะไม่ลงนาม `.sig`/Authenticode)
3. `smoke-test-windows` ตรวจลายเซ็น `SHA256SUMS.txt.sig` ด้วย `node scripts/release-signing-key.mjs verify --file ... --sig ... --version ...`, ตรวจค่า `SHA256SUMS.txt`, ทดสอบติดตั้ง `.exe` แบบ silent (`/S`), เปิดแอปจริงและตรวจ log `"Packing Cam desktop backend ready"`, ทดสอบ silent upgrade (`/P /UPDATE /R`), ถอนการติดตั้ง และทดสอบติดตั้ง/เปิด/ถอน `.msi` แบบ silent (`msiexec /qn /norestart`)
4. `release` สร้าง **Draft Release** บน GitHub พร้อมแบนเนอร์ **Internal Organization Build** (ไม่ publish ทันทีและไม่เขียนทับ release ที่ publish แล้ว) เพื่อให้เจ้าของทดสอบบนเครื่องสถานีจริงก่อนกด **Publish release** ด้วยมือ

### ขั้นตอนที่ 4: การหมุน/กู้คืนกุญแจ Ed25519 ด้วยกุญแจสำรอง (`T19`)

- **การเตรียมล่วงหน้า:** สร้างคู่กุญแจสำรอง 1 ชุดด้วย `node scripts/release-signing-key.mjs generate --out-dir <offline-vault>`, เก็บ `.key` ไว้ในที่ปลอดภัยแบบ offline (ห้ามอัปโหลดขึ้น GitHub จนกว่าจะหมุนกุญแจ), และนำ `.pub` ใส่ไว้ใน Repository Variable `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY`
- **เมื่อต้องการหมุนกุญแจ (หรือกุญแจหลักเดิมหาย/สงสัยว่ารั่ว):**
  1. ออก release เปลี่ยนผ่าน (ถ้าไบนารีบนสถานียังไม่มี public key ใหม่): นำ public key ใหม่ใส่ใน `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY` (ยังเซ็นด้วยกุญแจหลักเดิมจนสถานีอัปเดตผ่านรุ่นเปลี่ยนผ่าน หรือใช้คู่กุญแจสำรองที่ฝังไว้แล้วตั้งแต่แรก)
  2. เมื่อสถานีอัปเดตมารุ่นที่ฝังกุญแจสำรองแล้ว ให้เปลี่ยน Environment Secret `PACKING_CAM_UPDATE_SIGNING_KEY` เป็น private key ของกุญแจใหม่, ย้าย public key ใหม่ขึ้น `PACKING_CAM_UPDATE_PUBLIC_KEY`, และสร้าง/ใส่กุญแจสำรองชุดถัดไปใน `PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY` (หรือคงกุญแจเดิมไว้ใน backup ชั่วคราวถ้ายังมีสถานีรุ่นเก่าค้างอยู่ — แต่ถ้ากุญแจเดิม **รั่ว** ให้ถอดออกจากทั้ง `PUBLIC_KEY` และ `BACKUP_PUBLIC_KEY` ทันที)
  3. ออก release ใหม่และตรวจสอบด้วย `node scripts/release-signing-key.mjs verify --file SHA256SUMS.txt --sig SHA256SUMS.txt.sig --version <semver>`

---

## แผนอัปเกรดสถานีเวอร์ชันเก่าด้วยมือ (`<= v1.0.15` — `S94` / `T50`)

- **สถานี `<= v1.0.14`:** ใช้ตัวอัปเดตแบบเดิมที่ตรวจแค่ `SHA256SUMS.txt` โดย **ไม่ตรวจลายเซ็น Ed25519** — จึงไม่ควรพึ่ง auto-update บนรุ่นนี้และควรอัปเกรดด้วยมือให้เร็วที่สุด
- **สถานี `v1.0.15`:** build ในรุ่นนี้ไม่ได้ฝัง `PACKING_CAM_UPDATE_PUBLIC_KEY` หรือ `PACKING_CAM_SIGNER_THUMBPRINT` ทำให้ตัวอัปเดตในแอป **ถูกปิดถาวร**
- **ขั้นตอนอัปเกรดด้วยมือต่อสถานี (คงการตั้งค่า, วิดีโอ และ SQLite เดิมไว้ครบ):**
  1. ดาวน์โหลดตัวติดตั้งล่าสุด (`.exe` NSIS หรือ `.msi` WiX ตามชนิดที่สถานีนั้นติดตั้งอยู่), `SHA256SUMS.txt` และ `SHA256SUMS.txt.sig` จาก GitHub Releases
  2. ตรวจลายเซ็นและแฮชบนเครื่องผู้ดูแลก่อนนำไปติดตั้ง:
     ```bash
     node scripts/release-signing-key.mjs verify --file SHA256SUMS.txt --sig SHA256SUMS.txt.sig --version <semver> --pub <64-hex-public-key>
     ```
     และใน PowerShell ตรวจแฮชของตัวติดตั้ง:
     ```powershell
     Get-FileHash .\Packing.Cam_<semver>_x64-setup.exe -Algorithm SHA256
     ```
     เทียบค่าที่ได้กับบรรทัดใน `SHA256SUMS.txt` ให้ตรงกันทุกตัวอักษร
  3. ปิดโปรแกรม Packing Cam บนสถานี (ตรวจว่าไม่ได้อัดคลิปค้างอยู่) แล้วรันตัวติดตั้งรุ่นใหม่ทับ (`Packing.Cam_<semver>_x64-setup.exe` หรือ `msiexec /i Packing.Cam_<semver>_x64_en-US.msi`)
  4. เปิดโปรแกรมตรวจในหน้า **ตั้งค่า → เกี่ยวกับ/อัปเดต** ว่าเลขเวอร์ชันอัปเดตแล้ว, ตัวอัปเดตในแอปเปิดใช้งานอยู่, และข้อมูลคลิปเดิมในหน้า **คลิป** ยังอยู่ครบ

*(สถานะชั่วคราวก่อนตั้งกุญแจ: หากยังไม่ตั้งทั้ง `PACKING_CAM_UPDATE_PUBLIC_KEY` (หรือ `PACKING_CAM_SIGNER_THUMBPRINT`) และ secret สำหรับลงนาม workflow จะยัง build ตัวติดตั้งลงใน **Draft Release** ให้ได้ แต่ **ปุ่มติดตั้งอัปเดตในโปรแกรมจะถูกปิดไว้โดยอัตโนมัติ** จนกว่าจะผูกกุญแจหรือใบรับรองผู้เผยแพร่)*

---

## วิธีที่ 2 (เสริม — ถ้าต้องการเซ็น `.exe`/`.msi` ลดแจ้งเตือน Windows SmartScreen): Self-Signed Authenticode (`.pfx`/`.cer`)

วิธีนี้ใช้เป็น **ชั้นเสริม** คู่กับวิธีที่ 1 ได้ หากต้องการให้ตัวโปรแกรม `packing-cam.exe`, FFmpeg runtime และตัวติดตั้ง `.exe`/`.msi` มีลายเซ็น Windows Authenticode ด้วย

### ภาพรวม

1. สร้าง **Self-Signed Code Signing Certificate** (อายุเริ่มต้น 2 ปี) ได้ 3 ไฟล์:
   - `packing-cam-signing.pfx` (มี private key — **ห้าม commit ลง Git** และตั้งรหัสผ่านให้ปลอดภัย)
   - `packing-cam-signing.pfx.b64` (ข้อความ Base64 ของ `.pfx` สำหรับคัดลอกไปใส่ **GitHub Environment Secrets** — **ลบทิ้งทันทีหลังใส่เสร็จ**)
   - `packing-cam-signing.cer` (public certificate — นำไปติดตั้งบนเครื่องสถานีแพ็กครั้งเดียว และดึงค่า thumbprint ไปใส่ Repository Variable)
2. ตั้งค่า **GitHub Environment `windows-signing`** พร้อม **Environment Secrets** (`WINDOWS_SIGN_PFX_BASE64`, `WINDOWS_SIGN_PFX_PASSWORD`), **Required reviewers**, กฎ deployment เฉพาะ tag `v*` และตั้งค่า **Repository Variable `PACKING_CAM_SIGNER_THUMBPRINT`** เพื่อให้:
   - job `build-windows` ฝัง public thumbprint ไว้ตอนคอมไพล์ (โดยไม่เห็น PFX secrets) เพื่อเปิดใช้งานการตรวจ Authenticode (`WinVerifyTrust` + ตรวจ leaf cert thumbprint แบบ constant-time) ในตัวอัปเดตของแอป
   - job `sign-and-bundle` ตรวจว่าใบรับรองที่ import ตรงกับ `PACKING_CAM_SIGNER_THUMBPRINT` แล้วเซ็นทั้ง `packing-cam.exe`, FFmpeg runtime และตัวติดตั้ง `.exe`/`.msi` (โดยถอดกุญแจออกจาก `Cert:\CurrentUser\My` ทันทีระหว่างขั้นตอน `tauri bundle --no-binary-patching` และลบกุญแจใน `finally`)
3. ติดตั้ง `.cer` ลงเครื่องแพ็กสินค้าแต่ละเครื่องครั้งเดียว

### ขั้นตอนที่ 1: สร้าง Certificate (ทำครั้งเดียวบนเครื่อง Windows)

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

### ขั้นตอนที่ 2: ตั้งค่า GitHub Environment Secrets และ Repository Variables

ใน **Environment secrets** ของ `windows-signing` (**ห้ามใส่เป็น Repository secrets!**) ให้เพิ่ม 2 ค่า:

| Environment Secret (`windows-signing`) | ค่าที่ใส่ |
|---|---|
| `WINDOWS_SIGN_PFX_BASE64` | เนื้อหาในไฟล์ `packing-cam-signing.pfx.b64` (**เมื่อใส่เสร็จให้ลบไฟล์ `.pfx.b64` ทิ้งทันที**) |
| `WINDOWS_SIGN_PFX_PASSWORD` | รหัสผ่านที่ตั้งไว้สำหรับไฟล์ `.pfx` |

> **ทำไมต้องเป็น Environment secrets ไม่ใช่ Repository secrets?**
> Repository secrets สามารถถูกอ่านได้จากทุก workflow และทุก branch ทำให้การกั้นด้วย Environment ไม่มีผลจริง การเก็บไว้ใน Environment `windows-signing` พร้อม Required reviewers + tag rule `v*` ทำให้มีเฉพาะ tag release ที่ได้รับอนุมัติเท่านั้นที่เข้าถึงกุญแจได้

และใน **Settings → Secrets and variables → Actions → Variables** ให้เพิ่ม:

| Repository Variable | ค่าที่ใส่ | หน้าที่ |
|---|---|---|
| `PACKING_CAM_SIGNER_THUMBPRINT` | ค่า Thumbprint (SHA-256 64 ตัวอักษร หรือ SHA-1 40 ตัวอักษร) จากขั้นตอนที่ 1 (เป็นค่า public ไม่ใช่ความลับ) | ฝังในไบนารีตอน `build-windows` เพื่อให้ตัวอัปเดตตรวจ Authenticode + thumbprint ก่อนรันตัวติดตั้ง และให้ `sign-and-bundle` ตรวจยืนยันใบรับรองตรงกันก่อนเซ็น |
| `REQUIRE_SIGNED_RELEASE` *(ไม่บังคับ)* | `true` | บังคับให้ CI ล้มเหลวเสมอถ้าไม่มี PFX secrets (หมายเหตุ: เมื่อตั้ง `PACKING_CAM_SIGNER_THUMBPRINT` แล้ว CI จะบังคับต้องเซ็นและ thumbprint ต้องตรงกันโดยอัตโนมัติ) |

### ขั้นตอนที่ 3: ติดตั้ง `.cer` บนเครื่องสถานีแพ็ก (ทำครั้งเดียวต่อเครื่อง)

คัดลอกเฉพาะไฟล์ `packing-cam-signing.cer` ไปที่เครื่องแพ็กสินค้า เปิด PowerShell แบบ **Run as Administrator** แล้วรัน:

```powershell
.\scripts\windows-self-sign.ps1 -Action Trust -CertPath .\packing-cam-signing.cer
```

สคริปต์จะนำเข้าใบรับรองไปยัง `Cert:\LocalMachine\Root` และ `Cert:\LocalMachine\TrustedPublisher` ทำให้ Windows และตัวอัปเดตในโปรแกรมเชื่อถือตัวติดตั้งและโปรแกรม Packing Cam ในเครื่องนั้นทันที

---

## ข้อควรระวังและแนวทางระยะยาว (จากรีวิวรอบ 5 และรอบ 7 — `docs/10-security-review.md`, `docs/12-full-review-and-improvement-plan.md`)

- ใบรับรอง self-signed ที่ติดตั้งลง `Trusted Root` + `Trusted Publishers` ทำให้ **ใครก็ตามที่ได้ไฟล์ `.pfx` และรหัสผ่านไป สามารถเซ็นโปรแกรมใด ๆ ให้ทุกสถานีเชื่อถือได้** — เก็บ `.pfx`/`.key` แบบออฟไลน์ ลบ `.pfx`/`.pfx.b64`/`.key` ออกจากเครื่องที่ใช้สร้างหลังใส่ Environment Secrets และหมุนกุญแจ/ใบรับรองทันทีเมื่อสงสัยว่ารั่ว (อัปเดต `PACKING_CAM_UPDATE_PUBLIC_KEY` หรือถอด `.cer` เดิมออกจากทุกสถานีและอัปเดต `PACKING_CAM_SIGNER_THUMBPRINT`)
- ห้ามเก็บ `PACKING_CAM_UPDATE_SIGNING_KEY`, `WINDOWS_SIGN_PFX_BASE64` หรือ `WINDOWS_SIGN_PFX_PASSWORD` ไว้เป็น Repository Secrets และต้องเปิด **Required reviewers** + กฎ tag `v*` บน Environment `windows-signing` เสมอ
- ห้ามสอนผู้ใช้กด **Run anyway** กับไฟล์ที่ไม่มีลายเซ็นหรือ SHA-256 ไม่ตรงกับ `SHA256SUMS.txt`
- ระยะยาวแนะนำย้ายไปใช้บริการเซ็นโค้ดที่ key อยู่ใน HSM และ export ไม่ได้ (เช่น Azure Trusted Signing หรือใบรับรอง OV/EV บน HSM/token) ซึ่งยังช่วยให้ได้ SmartScreen reputation โดยไม่ต้องติดตั้ง `.cer` ลง Trusted Root

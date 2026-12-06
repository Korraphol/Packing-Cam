# 13 — คู่มือติดตั้ง Issue Relay บน Cloudflare Workers (ส่งรายงานเข้า GitHub Issues อัตโนมัติ)

> คู่มือนี้ใช้สำหรับตั้งค่า **Cloudflare Worker Issue Relay** (ใช้ Cloudflare Workers Free Tier ได้ทันที) เพื่อให้โปรแกรม **Packing Cam** บนทุกเครื่องสถานีแพ็กสินค้าสามารถกดส่งรายงานปัญหาตรงเข้า GitHub Issues ได้ทันทีโดย **ไม่ต้องกรอก GitHub Token บนแต่ละเครื่องหรือแต่ละบัญชีผู้ใช้ Windows**

---

## ภาพรวมการทำงานและความปลอดภัย

```text
Packing Cam (Windows Station)
  │  POST https://<your-worker>.workers.dev/v1/report
  │  Header: X-Packing-Cam-Key (ถ้าเปิดใช้ INTAKE_KEY)
  │  Body: schemaVersion=1, kind, title, body, comments, labels, appVersion, reportId (ข้อความ/log เท่านั้น — ไม่มีรูปแนบ)
  ▼
Cloudflare Worker (`relay/cloudflare-worker`)
  ├─ ตรวจ X-Packing-Cam-Key แบบ constant-time (ถ้าตั้ง INTAKE_KEY)
  ├─ จำกัดอัตราการส่งต่อ IP / IPv6 /64 (RATE_LIMITER binding หรือ in-memory fallback) + เพดานรวมต่อวัน (`DAILY_REPORT_LIMIT`, ค่าเริ่มต้น 100/UTC day)
  ├─ กันส่งซ้ำด้วย `reportId` (idempotency LRU + optional `RELAY_STATE` KV คืน HTTP 200 `{ ok: true, ..., deduplicated: true }`)
  ├─ ตรวจขนาด body <= 256 KB, JSON Schema v1 และกรอง labels ตาม allowlist
  ├─ ทำให้ Markdown ปลอดภัย (`neutralizeMarkdown`: `@\u200B`, `#\u200B123`, defang URL `hxxp(s)://`) + แนบแบนเนอร์ผู้ส่งที่ไม่ได้ยืนยันตัวตน
  ├─ ล็อกปลายทาง repo บนฝั่งเซิร์ฟเวอร์ (`GITHUB_REPO`) และรับรองสิทธิ์ด้วย **GitHub App** (แนะนำ — โพสต์ในนาม bot) หรือ `GITHUB_TOKEN` (fallback)
  │  POST https://api.github.com/repos/Korraphol/Packing-Cam/issues (+ comments)
  ▼
GitHub Issues (`Korraphol/Packing-Cam`)
```

**ทำไมต้องใช้ Issue Relay แทนการฝังหรือแจก GitHub PAT ลงเครื่องสถานี:**
- **Zero-config บนทุกเครื่องแพ็ก:** ตั้งค่าครั้งเดียวตอนออก build แล้วทุกเครื่อง/ทุกบัญชีผู้ใช้ Windows ส่งรายงานตรงเข้า GitHub Issues ได้ทันที
- **ไม่กระจาย `GITHUB_TOKEN` ไปยังเครื่องสถานี:** Token เก็บเป็น Cloudflare Worker Secret ฝั่งเซิร์ฟเวอร์เท่านั้น ไม่เคยฝังลงไบนารีและไม่ถูกส่งคืนใน error response
- **รองรับ fallback เสมอ:** หากเครื่องสถานีไม่มีอินเทอร์เน็ตหรือ Relay ขัดข้อง ผู้ใช้ยังสามารถกดส่งผ่านเว็บเบราว์เซอร์แทนหรือส่งออกไฟล์ log (`.txt`) ได้ทันที

---

## สิ่งที่ต้องเตรียม

1. บัญชี **Cloudflare** (ใช้แผน **Workers Free Tier** ได้ — รองรับ 100,000 requests/วัน)
2. บัญชี **GitHub** ที่เป็นเจ้าของ repository ปลายทาง (`Korraphol/Packing-Cam`)
3. เครื่องพัฒนาที่ติดตั้ง **Node.js 20+** (โปรเจกต์ใช้ Node.js 24 ใน CI)

---

## ขั้นตอนที่ 1: เตรียม GitHub Repository และตัวตนสำหรับสร้าง Issue (GitHub App หรือ Fine-Grained Token)

1. ตรวจสอบว่า repository `Korraphol/Packing-Cam` เปิดใช้งาน Issues แล้ว:
   - ไปที่ **GitHub Repo → Settings → General → Features** → ติ๊กเปิด **Issues**
2. เลือกวิธีรับรองสิทธิ์ (Worker รองรับ 2 แบบ โดยจะเลือก **GitHub App** ก่อนอัตโนมัติเมื่อกำหนดค่าครบทั้ง 3 ตัว):
   - **วิธี A (แนะนำ): GitHub App** — โพสต์ Issue ในนามบอท (`app[bot]`) ไม่ใช้บัญชีส่วนตัวของเจ้าของ:
     1. สร้าง GitHub App (เช่น `packing-cam-issue-relay`) โดยให้สิทธิ์ Repository permissions → **Issues: Read and write** เท่านั้น และติดตั้งลงใน repo `Korraphol/Packing-Cam`
     2. จด **App ID** (`GITHUB_APP_ID`), **Installation ID** (`GITHUB_APP_INSTALLATION_ID` จาก URL หลังติดตั้ง) และดาวน์โหลด Private Key (แปลงเป็น PKCS#8 PEM สำหรับ `GITHUB_APP_PRIVATE_KEY` — Worker เซ็น RS256 JWT ด้วย Web Crypto และแลก installation access token พร้อม cache ให้อัตโนมัติ)
   - **วิธี B (Fallback): Fine-grained Personal Access Token** ที่ https://github.com/settings/personal-access-tokens/new
     - **Token name:** เช่น `packing-cam-issue-relay`
     - **Expiration:** เลือกอายุตามนโยบาย (เช่น 90 วัน หรือ 1 ปี และตั้งปฏิทินเตือนเพื่อหมุนเวียน token)
     - **Repository access:** เลือก **Only select repositories** → เลือกเฉพาะ **`Korraphol/Packing-Cam`**
     - **Permissions → Repository permissions:** **Issues: Read and write** (Metadata: Read-only ถูกเลือกให้อัตโนมัติ)
3. เก็บ credential ไว้ชั่วคราวสำหรับใส่เป็น Cloudflare Secret ในขั้นตอนถัดไป (ห้าม commit หรือจดลงในไฟล์ repo เด็ดขาด)

---

## ขั้นตอนที่ 2: Deploy Cloudflare Worker (`relay/cloudflare-worker`)

### 2.1 ตรวจไฟล์ตั้งค่า `relay/cloudflare-worker/wrangler.toml`

ตรวจสอบค่าใน `relay/cloudflare-worker/wrangler.toml`:

```toml
name = "packing-cam-issue-relay"
main = "src/index.js"
compatibility_date = "2026-01-01"

[vars]
GITHUB_REPO = "Korraphol/Packing-Cam"
RATE_LIMIT_MAX = "5"
RATE_LIMIT_WINDOW_SEC = "600"
RATE_LIMITER_WINDOW_SEC = "60"
DAILY_REPORT_LIMIT = "100"
```

- หากต้องการส่งรายงานไปที่ repository อื่น ให้แก้เฉพาะค่า `GITHUB_REPO = "owner/repo"` (ค่านี้ถูกล็อกฝั่ง Worker เพื่อไม่ให้ผู้ส่งเปลี่ยนปลายทางเองได้)
- `DAILY_REPORT_LIMIT` กำหนดเพดานรวมต่อวัน UTC ข้ามทุก IP (ค่าเริ่มต้น `100`) และ `RATE_LIMITER_WINDOW_SEC` กำหนดค่า `Retry-After` เมื่อใช้ native `RATE_LIMITER` binding
- Worker **ไม่มี** ระบบรับ/เก็บภาพแนบ (`ISSUE_ATTACHMENTS` ถูกถอดออกแล้ว) รับเฉพาะข้อความ/log ตาม schema v1
- ห้ามใส่ `GITHUB_APP_PRIVATE_KEY`, `GITHUB_TOKEN` หรือ `INTAKE_KEY` ลงใน `wrangler.toml`

### 2.2 รัน Unit Test ของ Worker ก่อน Deploy

จากโฟลเดอร์หลักของโปรเจกต์:

```bash
npm run test:relay
```

หรือจากภายในโฟลเดอร์ Worker:

```bash
cd relay/cloudflare-worker
npm test
```

ต้องเห็นผลลัพธ์ผ่านครบทุกเคส (`fail 0`)

### 2.3 ล็อกอิน Cloudflare, ใส่ Secrets และ Deploy

เปิดเทอร์มินัลในโฟลเดอร์ `relay/cloudflare-worker`:

```bash
cd relay/cloudflare-worker
npx wrangler login
```

ตั้งค่า Secret ของ GitHub Auth (**เลือกวิธี A หรือ B**):

- **วิธี A (แนะนำ — GitHub App):**
```bash
npx wrangler secret put GITHUB_APP_ID
npx wrangler secret put GITHUB_APP_INSTALLATION_ID
npx wrangler secret put GITHUB_APP_PRIVATE_KEY
```
- **วิธี B (Fallback — PAT):**
```bash
npx wrangler secret put GITHUB_TOKEN
```

*(ตัวเลือกเพิ่มเติมสำหรับความต่อเนื่องข้าม isolate)*: หากต้องการเก็บนับเพดานรายวัน (`DAILY_REPORT_LIMIT`) และ idempotency (`reportId`) แบบกระจายข้าม Cloudflare isolate สามารถสร้าง KV namespace `RELAY_STATE` และ uncomment บล็อก `[[kv_namespaces]]` (`binding = "RELAY_STATE"`) ใน `relay/cloudflare-worker/wrangler.toml` ได้ (Worker ไม่เก็บรูปภาพลง KV)

*(แนะนำ — ไม่บังคับ)* สร้างคีย์สุ่ม **`INTAKE_KEY`** เพื่อบังคับให้เฉพาะบิลด์ของ Packing Cam ที่ถือคีย์นี้เท่านั้นที่ส่งผ่าน Relay ได้:

```bash
node -e "import('node:crypto').then(c => console.log(c.randomBytes(32).toString('hex')))"
```

นำค่า 64 ตัวอักษรที่ได้มาตั้งเป็น Worker Secret:

```bash
npx wrangler secret put INTAKE_KEY
```

*(เก็บค่านี้ไว้ชั่วคราวเพื่อนำไปใส่ใน GitHub Repository Secret `PACKING_CAM_ISSUE_INTAKE_KEY` ในขั้นตอนที่ 3)*

จากนั้นสั่ง deploy Worker ขึ้น Cloudflare:

```bash
npx wrangler deploy
```

เมื่อ deploy สำเร็จ Wrangler จะแสดง URL ของ Worker เช่น:

```text
https://packing-cam-issue-relay.<your-subdomain>.workers.dev
```

Endpoint สำหรับส่งรายงานคือ:
- `https://packing-cam-issue-relay.<your-subdomain>.workers.dev/v1/report` *(แนะนำ)* หรือ `/`
- Endpoint สำหรับเช็กสถานะคือ `GET /health`

---

## ขั้นตอนที่ 3: ตั้งค่า GitHub Repository Variable และ Secret สำหรับ CI

เพื่อให้ GitHub Actions (`.github/workflows/build-windows.yml`) ฝัง URL ของ Relay และคีย์เข้าไปใน `packing-cam.exe` โดยอัตโนมัติทุกครั้งที่ build release:

1. เข้าไปที่ **GitHub Repo → Settings → Secrets and variables → Actions**
2. แท็บ **Variables → New repository variable**:

| Repository Variable | ค่าที่ใส่ | หน้าที่ |
|---|---|---|
| `PACKING_CAM_ISSUE_ENDPOINT` | `https://packing-cam-issue-relay.<your-subdomain>.workers.dev/v1/report` | URL ของ Issue Relay ที่ฝังเป็นค่าเริ่มต้นในไบนารี (ต้องขึ้นต้นด้วย `https://`) |

3. *(เฉพาะกรณีตั้ง `INTAKE_KEY` ในขั้นตอนที่ 2)* แท็บ **Secrets → New repository secret**:

| Repository Secret | ค่าที่ใส่ | หน้าที่ |
|---|---|---|
| `PACKING_CAM_ISSUE_INTAKE_KEY` | ค่าเดียวกับ `INTAKE_KEY` ใน Cloudflare Worker | ฝังในไบนารีเพื่อให้โปรแกรมแนบหัวข้อ `X-Packing-Cam-Key` อัตโนมัติเมื่อส่งไปยัง endpoint ที่ฝังมากับโปรแกรม |

> **หมายเหตุด้านความปลอดภัย:**
> - `PACKING_CAM_ISSUE_INTAKE_KEY` เป็นเพียงคีย์คัดกรองชั้นแรก (abuse deterrent) ไม่ใช่ความลับระดับเดียวกับ `GITHUB_TOKEN` ที่อยู่เฉพาะฝั่ง Cloudflare Worker
> - โปรแกรมจะส่ง `X-Packing-Cam-Key` **เฉพาะเมื่อปลายทางเป็น endpoint ที่ฝังตอน build หรือจาก environment เท่านั้น** หากผู้ดูแลระบบเปลี่ยน URL เป็น host อื่นในหน้าตั้งค่า (`config.json`) โปรแกรมจะไม่ส่งคีย์นี้ออกไปเพื่อป้องกันการรั่วไหล

4. เมื่อตั้งค่าครบแล้ว รัน workflow **Build Windows 64-bit Installer** (หรือ push tag `v*` ใหม่) เพื่อสร้างตัวติดตั้งที่มีค่า Relay ฝังไว้พร้อมใช้งาน

---

## ขั้นตอนที่ 4: ทดสอบการใช้งานจริง

### 4.1 ทดสอบ `/health`

แทนที่ `<your-subdomain>` ด้วย subdomain จริงของ Worker แล้วรัน:

```bash
curl -i https://packing-cam-issue-relay.<your-subdomain>.workers.dev/health
```

ผลลัพธ์ที่ถูกต้อง (`HTTP/2 200`):

```json
{"ok":true,"service":"packing-cam-issue-relay"}
```

*(endpoint นี้จะไม่เปิดเผยสถานะของ `GITHUB_TOKEN` หรือ `INTAKE_KEY`)*

### 4.2 ทดสอบส่งรายงานสร้าง GitHub Issue จริง

หากตั้ง `INTAKE_KEY` ไว้ ให้แทน `<YOUR_INTAKE_KEY>` ด้วยค่าจริง (หากไม่ได้ตั้ง `INTAKE_KEY` ให้ลบแถว `-H "X-Packing-Cam-Key: ..."` ออก):

```bash
curl -i -X POST \
  "https://packing-cam-issue-relay.<your-subdomain>.workers.dev/v1/report" \
  -H "Content-Type: application/json" \
  -H "X-Packing-Cam-Key: <YOUR_INTAKE_KEY>" \
  -d '{
    "schemaVersion": 1,
    "kind": "manual",
    "title": "[Test] ตรวจสอบการเชื่อมต่อ Packing-Cam Issue Relay",
    "body": "ทดสอบส่งรายงานผ่าน Cloudflare Worker Issue Relay (สามารถปิด Issue นี้ได้)",
    "comments": ["ทดสอบแนบข้อความ log ต่อท้าย (comment 1)"],
    "labels": ["bug", "packing-cam-report", "user-report"],
    "appVersion": "1.0.18",
    "reportId": "relay-smoke-test-001"
  }'
```

ผลลัพธ์ที่ถูกต้อง (`HTTP/2 201`):

```json
{"issueNumber":123,"issueUrl":"https://github.com/Korraphol/Packing-Cam/issues/123","warning":null}
```

ตรวจสอบที่ลิงก์ `issueUrl` บน GitHub ว่ามี Issue และคอมเมนต์ต่อท้ายถูกสร้างเรียบร้อย จากนั้นปิด (Close) Issue ทดสอบดังกล่าว

### 4.3 ทดสอบบนโปรแกรม Packing Cam (Windows)

1. ติดตั้งตัวติดตั้งที่ได้จาก CI หลังตั้งค่า `PACKING_CAM_ISSUE_ENDPOINT` แล้ว
2. เปิดโปรแกรม → แท็บ **ตั้งค่า → รายงานปัญหา**
   - ตรวจว่าป้ายสถานะแสดง **`พร้อมส่งตรงอัตโนมัติ`** (ไม่ต้องกรอก GitHub Token)
   - ในส่วนตั้งค่าผู้ดูแลระบบ จะเห็น URL ของ Issue Relay พร้อมแหล่งที่มา **`ค่าเริ่มต้นที่ฝังในโปรแกรม`**
3. กด **รายงานปัญหา** → กรอกหัวข้อ/รายละเอียดทดสอบ → กด **ส่งรายงาน** → โปรแกรมจะสร้าง Issue ตรงเข้า GitHub และแสดงหมายเลข Issue พร้อมลิงก์เปิดดูทันที

*(สำหรับการทดสอบบนเครื่องนักพัฒนาโดยยังไม่ build ใหม่ สามารถกำหนดตัวแปรสภาพแวดล้อม `PACKING_CAM_ISSUE_ENDPOINT` และ `PACKING_CAM_ISSUE_INTAKE_KEY` ก่อนรันแอปได้เช่นกัน)*

---

## การดูแลรักษาและการแก้ปัญหา

### Rate Limiting แบบกระจาย (Optional)

โดยค่าเริ่มต้น Worker ใช้ **in-memory sliding window** (`RATE_LIMIT_MAX = 5`, `RATE_LIMIT_WINDOW_SEC = 600` ต่อ IP) ซึ่งทำงานได้ทันทีบน Free Tier โดยไม่ต้องสร้าง resource เพิ่ม หากบัญชี Cloudflare ของคุณเปิดใช้งาน **Workers Rate Limiting Binding** สามารถ uncomment บล็อก `[[unsafe.bindings]]` ใน `relay/cloudflare-worker/wrangler.toml` แล้วรัน `npx wrangler deploy` ซ้ำ เพื่อให้จำกัดอัตราข้าม isolate ได้ทันที

### การหมุนเวียน (Rotate) Secret ของ GitHub

- **กรณีใช้ GitHub App:** สร้าง Private Key ใหม่ในหน้าตั้งค่า GitHub App แล้วรัน `npx wrangler secret put GITHUB_APP_PRIVATE_KEY` จากนั้นลบ key เก่าใน GitHub App
- **กรณีใช้ `GITHUB_TOKEN` (PAT):**
  1. สร้าง Fine-Grained PAT ใหม่บน GitHub (สิทธิ์ `Issues: Read and write` เฉพาะ repo `Korraphol/Packing-Cam`)
  2. รัน `npx wrangler secret put GITHUB_TOKEN` ใน `relay/cloudflare-worker/` (มีผลทันทีโดยไม่ต้องออก build แอปใหม่!)
  3. ยกเลิก (Revoke) Token เดิมบน GitHub

*(หมายเหตุ: Worker จะ retry สร้าง Issue โดยไม่ใส่ labels เฉพาะกรณีที่ GitHub ตอบ `422` หรือ `403` ที่เกี่ยวกับสิทธิ์/label validation เท่านั้น — จะไม่ retry เมื่อโดน rate-limit, abuse หรือ token หมดอายุ)*

### ตารางรหัสข้อผิดพลาดที่พบบ่อย

| HTTP Status | `code` | สาเหตุและวิธีแก้ไข |
|---|---|---|
| `401` | `unauthorized` | `X-Packing-Cam-Key` ไม่ตรงกับ `INTAKE_KEY` บน Worker — ตรวจว่า `PACKING_CAM_ISSUE_INTAKE_KEY` ใน GitHub Secrets ตรงกับ Worker Secret |
| `400` / `415` | `invalid_payload` | Content-Type ไม่ใช่ `application/json` หรือ payload ไม่ตรง schema v1 |
| `413` | `invalid_payload` | ขนาดคำขอเกิน 256 KB |
| `429` | `rate_limited` | ส่งรายงานถี่เกินเกณฑ์ต่อ IP — รอตามค่า `Retry-After` หรือใช้ปุ่มส่งผ่านเบราว์เซอร์แทน |
| `500` | `misconfigured` | ยังไม่ได้ตั้ง `GITHUB_TOKEN` ใน Cloudflare Worker Secret หรือค่า `GITHUB_REPO` ไม่ถูกต้อง |
| `502` | `upstream_error` | GitHub API ปฏิเสธคำขอ (เช่น Token หมดอายุ, ขาดสิทธิ์ `Issues: Read and write`, หรือ repo ปิดแท็บ Issues) — ตรวจ Token และสิทธิ์ในขั้นตอนที่ 1 |

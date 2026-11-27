# 06 — Security & Code Review (v1.0.2)

> วันที่รีวิว: 2026-11-27 · ผู้รีวิว: Antigravity (AI) · ขอบเขต: ทั้ง repo ที่ commit `f16ab4a`
> ประเภท: white-box review (อ่านโค้ด) + ทดสอบจริงบางข้อ (probe แบบ local, loopback เท่านั้น)
> **รีวิวอย่างเดียว ยังไม่ได้แก้โค้ด** — ทุกข้อด้านล่างเป็นข้อเสนอแนะ

---

## 1. สรุปผู้บริหาร

| ระดับ | จำนวน | ตัวอย่าง |
|---|---|---|
| 🔴 High | 3 | ลบไฟล์ใดก็ได้ผ่าน sidecar JSON (desktop), EFLOW proxy ลดความปลอดภัยของบัญชี EFLOW, API ล่มด้วย request เดียว |
| 🟠 Medium | 7 | DNS rebinding อ่านวิดีโอลูกค้า, CSRF เขียนไฟล์ลง `captures/`, ชื่อไฟล์ชนกันทำให้คลิปหาย, Tauri ยังไม่ได้ harden, ffmpeg รับไฟล์ที่ไม่น่าเชื่อถือ, CI/supply chain, การจัดการ cert |
| 🟡 Low | 6 | metadata ไม่จำกัดความยาว, ไม่มี security headers, อ่าน JSON ทุกไฟล์ทุก request ฯลฯ |
| ℹ️ Info / Privacy | 3 | PDPA, ไม่มี auth/audit, บั๊กฟังก์ชันที่เจอระหว่างรีวิว |

**ภาพรวม:** โค้ดเขียนระวังกว่าค่าเฉลี่ย — ป้องกัน path traversal, จำกัดขนาด body, ใช้ SQL แบบ parameterized, `spawn` ไม่ผ่าน shell, ฟังแค่ `127.0.0.1`, และ `npm audit` = 0 vulnerabilities
ความเสี่ยงหลักมาจาก **(1) สมมติฐานว่า "localhost ปลอดภัย"** ซึ่งไม่จริงเมื่อมี browser อยู่ในเครื่องเดียวกัน, **(2) EFLOW proxy** ที่ตั้งใจถอดกลไกความปลอดภัยออกเพื่อให้ iframe ทำงาน และ **(3) ข้อมูลจาก disk ที่ถูกเชื่อถือเกินไป** ในฝั่ง Rust

### สิ่งที่ควรทำก่อน (Top 5)

1. **H1** — sanitize `meta.file` ใน `import_legacy_sidecars` (ใช้ `sanitize_rel_video_path` ที่มีอยู่แล้ว) — แก้ประมาณ 3 บรรทัด
2. **H3** — ห่อ handler ของ `server.js` ด้วย try/catch + parse URL แบบไม่พึ่ง `Host` — แก้ประมาณ 5 บรรทัด
3. **M3** — ใส่ random suffix ในชื่อไฟล์วิดีโอ (Node) / ตรวจว่าไฟล์ซ้ำไหม (Rust)
4. **M1/M2** — ตรวจ `Host` + `Origin` ในทุก request ของ API และ proxy; ปิด `/api/captures` ที่ไม่ได้ใช้แล้ว
5. **H2** — ห้ามใช้ `EFLOW_PROXY_HOST=0.0.0.0` และเร่งย้าย EFLOW ไปเป็น Tauri Multi-WebView ตามแผน `docs/04`

---

## 2. ขอบเขตและวิธีการ

| ส่วน | ไฟล์ |
|---|---|
| Web API (Node) | `server/server.js` |
| EFLOW reverse proxy | `server/eflow-proxy.js` |
| Frontend | `src/App.jsx`, `src/components/*`, `src/lib/*` |
| Desktop (Rust/Tauri v2) | `src-tauri/src/*.rs`, `tauri.conf.json`, `capabilities/default.json`, `nsis/hooks.nsh` |
| Build / Release | `.github/workflows/build-windows.yml`, `scripts/windows-self-sign.ps1` |

**การทดสอบจริงที่ทำ** (สคริปต์ probe แบบ in-process บนพอร์ตสุ่มของ loopback, ไม่แตะข้อมูลจริง):

| # | ทดสอบ | ผล |
|---|---|---|
| T1 | ส่ง `Host: [` ไปที่ `server.js` (รันเป็น process จริง) | ❌ **process ตาย exit code 1** (`TypeError: Invalid URL`) |
| T2 | `POST /api/captures` ด้วย `Content-Type: text/plain` + `Origin: https://evil.example` | ❌ **201 Created** — เขียนไฟล์สำเร็จ |
| T3 | `GET /api/videos` ด้วย `Host: attacker.example:3001` | ❌ **200 OK** — ไม่ตรวจ Host (เปิดทาง DNS rebinding) |
| T4 | upload 4 คลิปพร้อมกัน order เดียวกัน | ❌ 2 คลิปได้ **ชื่อไฟล์เดียวกัน** (หนึ่งในนั้น `bytes: 0`) + อีกคลิปได้ 500 |
| T5 | order ยาว 8,000 ตัวอักษร + ส่ง bytes ที่ไม่ใช่ MP4 ด้วย `video/mp4` | ❌ 201 — เก็บ order ยาวเต็ม และเก็บไฟล์ขยะเป็น `.mp4` |
| T6 | `OPTIONS /api/videos` (preflight) | ✅ 404 — upload วิดีโอจากเว็บอื่นถูก browser block |
| T7 | `npm test` | ✅ 15/15 ผ่าน |
| T8 | `npm audit` | ✅ 0 vulnerabilities |

> [!NOTE]
> ยังไม่ได้รัน `cargo audit` / `cargo test` (เครื่องนี้ไม่ได้ build Windows target ในรอบนี้) และยังไม่ได้ทดสอบบน Windows จริง ข้อที่ระบุว่า "ต้องยืนยัน" คือวิเคราะห์จากโค้ดอย่างเดียว

---

## 3. ผลการตรวจพบ (Findings)

### 🔴 H1 — Desktop: ลบไฟล์ใดก็ได้ในเครื่องผ่าน sidecar JSON (Arbitrary File Deletion)

**ไฟล์:** [`src-tauri/src/db.rs` L279-L323](../src-tauri/src/db.rs) · [`src-tauri/src/retention.rs` L20-L36](../src-tauri/src/retention.rs) · [`src-tauri/src/lib.rs` L25](../src-tauri/src/lib.rs) · [`commands.rs` L316](../src-tauri/src/commands.rs)

`import_legacy_sidecars()` อ่านไฟล์ `*.json` ทุกไฟล์ในโฟลเดอร์วิดีโอแล้วนำ `meta.file` ไปเก็บเป็น `rel_path` **โดยไม่ sanitize** — เช็กแค่ว่า `videos_dir.join(meta.file).is_file()`
ใน Rust `Path::join()` กับ path แบบ absolute (`C:\...`) จะ **แทนที่** base ทั้งหมด และ `..` ก็ผ่านได้

จากนั้น retention task (tick แรกรัน **ทันทีตอนเปิดแอป**) จะ `fs::remove_file(base.join(rel))` สำหรับ record ที่ `created_at` เก่ากว่า 30 วัน และลบ `with_extension("json")` ของไฟล์นั้นด้วย

**PoC (แนวคิด):** วางไฟล์นี้ในโฟลเดอร์วิดีโอ แล้วเปิดแอป/กด "บันทึกโฟลเดอร์"
```json
{ "order": "x", "file": "C:\\Users\\packer\\Documents\\บัญชี.xlsx", "created_at": "2000-01-01T00:00:00Z" }
```
→ ไฟล์ `บัญชี.xlsx` (และ `บัญชี.json` ถ้ามี) ถูกลบโดยสิทธิ์ของผู้ใช้

**เงื่อนไข:** ผู้โจมตีต้องเขียนไฟล์ลงโฟลเดอร์วิดีโอได้ — เกิดได้จริงเมื่อโฟลเดอร์วิดีโออยู่บน NAS/แชร์ไดรฟ์, ผู้ใช้เลือกโฟลเดอร์กว้าง ๆ เช่น `Downloads`, หรือย้ายข้อมูลมาจากเวอร์ชันเว็บ (ซึ่ง API ไม่มี auth)

**ข้อเสนอแนะ:**
```rust
// db.rs — ใน import_legacy_sidecars ก่อน INSERT
let Some(clean) = crate::media_server::sanitize_rel_video_path(&meta.file) else { continue };
let rel = clean.to_string_lossy().replace('\\', "/");
if !videos_dir.join(&clean).is_file() { continue; }
// ใช้ `rel` แทน meta.file
```
และใน `retention.rs` ให้ sanitize `rel` ซ้ำอีกชั้น + ยืนยันว่า `full.canonicalize()` ยังอยู่ใต้ `base.canonicalize()` ก่อนลบ (defense in depth) และลบ sidecar เฉพาะเมื่อชื่อตรงกับไฟล์วิดีโอเท่านั้น

---

### 🔴 H2 — EFLOW proxy ลดระดับความปลอดภัยของบัญชี EFLOW

**ไฟล์:** [`server/eflow-proxy.js`](../server/eflow-proxy.js) · [`README.md` L35](../README.md)

proxy นี้ตั้งใจถอดกลไกความปลอดภัยหลายชั้นเพื่อให้ฝังใน iframe ได้:

| บรรทัด | สิ่งที่ทำ | ผลกระทบ |
|---|---|---|
| L21-L26 | ลบ `Secure` และ `Domain` ออกจาก `Set-Cookie` | session cookie ของ EFLOW วิ่งผ่าน HTTP ธรรมดา |
| L108-L111 | ลบ `Content-Security-Policy` และ `X-Frame-Options` | EFLOW เสียการป้องกัน XSS/clickjacking ที่ผู้ให้บริการตั้งไว้ |
| L62 | เขียนทับ `Origin` เป็น `https://cloudapp.eflowsys.com` **ทุก request** | CSRF check ฝั่ง EFLOW (ถ้ามีการเช็ก Origin) ใช้ไม่ได้ — request จากที่ไหนก็ดูเหมือนมาจาก EFLOW เอง |
| L60 | ส่งต่อ header **ทั้งหมด** รวมถึง `Cookie` | browser ส่ง cookie ของ *ทุกแอปที่อยู่บน `localhost` ทุกพอร์ต* (cookie ไม่แยกตามพอร์ต) → proxy ส่งต่อไปให้เซิร์ฟเวอร์ภายนอก |
| L17 + README L35 | แนะนำให้ตั้ง `EFLOW_PROXY_HOST=0.0.0.0` สำหรับใช้ใน LAN | **username/password และ session ของ EFLOW วิ่งเป็น plaintext ใน LAN** ใครดักฟัง Wi-Fi/สวิตช์เดียวกันก็เห็น |

นอกจากนี้ เนื่องจาก `localhost:5173`, `localhost:3001`, `localhost:3002` และ dev server อื่น ๆ ทุกตัวถือเป็น **same-site** กัน → cookie `SameSite=Lax` ของ EFLOW จะถูกส่งไปกับ request จากหน้า `localhost:*` ใดก็ได้ ถ้ามี dev server/เครื่องมืออื่นในเครื่องที่ถูกเจาะ (เช่น npm package ที่เป็นอันตราย) ก็สั่งงาน EFLOW ในนามผู้ใช้ได้ (CSRF แบบเขียนได้ อ่านไม่ได้)

**ข้อเสนอแนะ (เรียงตามความสำคัญ):**
1. **ห้ามรัน proxy บน `0.0.0.0`** — ลบคำแนะนำใน README L35 ออก ถ้าจำเป็นต้องใช้ LAN ให้ทำ HTTPS (reverse proxy + cert ภายใน) และคืน `Secure` ให้ cookie
2. ตรวจ `Origin`/`Referer` ขาเข้า: ยอมรับเฉพาะ origin ของ proxy เอง (หรือไม่มี Origin สำหรับ GET navigation) ก่อนจะ rewrite เป็น EFLOW origin
3. ส่งต่อ cookie เฉพาะชื่อที่ EFLOW ใช้ (allowlist เช่น `ASP.NET_SessionId`, `.ASPXAUTH` — ต้องตรวจชื่อจริง) และตัด header hop-by-hop / header ภายในอื่น ๆ
4. แทนที่จะลบ CSP ทั้งหมด ให้แก้เฉพาะ `frame-ancestors` ให้อนุญาต origin ของแอป
5. ระยะยาว: ทำ **Tauri Native Multi-WebView** ตาม `docs/04` §2.3 (TODO ค้างอยู่แล้ว) — ไม่ต้องมี proxy เลย และปลอดภัยที่สุด

---

### 🔴 H3 — API ล่มทั้ง process ด้วย request เดียว (DoS) — *ยืนยันแล้ว (T1)*

**ไฟล์:** [`server/server.js` L425-L426](../server/server.js)

```js
return createServer(async (req, res) => {
  const url = new URL(req.url ?? '/', `http://${req.headers.host ?? HOST}`)  // throws ถ้า Host ไม่ถูกต้อง
```
handler เป็น `async` แต่ไม่มี try/catch ครอบ → exception ใด ๆ กลายเป็น *unhandled rejection* → Node ≥15 **ปิด process ทันที** (ทดสอบแล้ว: exit code 1 จาก `Host: [`)
ระหว่างที่ API ล่ม การอัดคลิปที่กำลังจะบันทึก **จะหายทั้งคลิป** เพราะ blob อยู่ใน memory ของหน้าเว็บ

ปัญหาเดียวกันอยู่ใน proxy: [`eflow-proxy.js` L34](../server/eflow-proxy.js) `new URL(proxyOrigin)` ใน callback `'end'` → uncaught exception (วิเคราะห์จากโค้ด, ยังไม่ได้ทดสอบเพราะต้องมี upstream)

ผู้โจมตีต้องเป็น process ในเครื่อง (browser ส่ง Host ผิดรูปแบบไม่ได้) แต่ข้อนี้ก็เป็นปัญหา **ความเสถียร** ด้วย — bug ใด ๆ ในอนาคตใน handler ก็ทำให้ระบบล่มได้เหมือนกัน

**ข้อเสนอแนะ:**
```js
return createServer((req, res) => {
  handle(req, res).catch((err) => {
    console.error('[api]', err)
    if (!res.headersSent) sendError(res, 500, 'INTERNAL_ERROR', 'เกิดข้อผิดพลาดภายใน')
    else res.destroy()
  })
})
// และใน handle(): ไม่ต้องใช้ Host เลย
const url = new URL(req.url ?? '/', 'http://localhost')
```
proxy: ใช้ค่า origin คงที่จาก config (`http://127.0.0.1:3002`) แทนการสร้างจาก `Host` ที่ client ส่งมา และรันด้วย process manager ที่ restart อัตโนมัติ (pm2 / NSSM / systemd)

---

### 🟠 M1 — ไม่มี auth + ไม่ตรวจ `Host` → DNS rebinding อ่านวิดีโอลูกค้าได้ — *ยืนยันแล้ว (T3)*

**ไฟล์:** [`server/server.js` L434-L460](../server/server.js)

"ฟังแค่ `127.0.0.1`" ป้องกันเครื่องอื่นใน LAN ได้ แต่ **ไม่ได้ป้องกัน browser ในเครื่องเดียวกัน** เว็บอันตรายที่พนักงานเผลอเปิดสามารถใช้เทคนิค DNS rebinding (เช่น `evil.com` → resolve เป็น `127.0.0.1`) ทำให้ browser มองว่า `http://evil.com:3001` เป็น same-origin แล้วอ่าน `GET /api/videos` (เลขออเดอร์, ชื่อพนักงาน) และดาวน์โหลด `/videos/*.mp4` (เห็นป้ายชื่อ/ที่อยู่ลูกค้าในคลิป) ได้

**ข้อเสนอแนะ:** ตรวจ `Host` ให้อยู่ใน allowlist (`127.0.0.1:3001`, `localhost:3001`, และ host ของ Vite ถ้าผ่าน proxy) ไม่งั้นตอบ 421/403 — ทำที่บรรทัดแรกของ handler ร่วมกับ H3 และในระยะถัดไปเพิ่ม auth ตาม TODO "auth/roles"

---

### 🟠 M2 — CSRF: เว็บใดก็ได้เขียนไฟล์ลง `captures/` จนดิสก์เต็ม — *ยืนยันแล้ว (T2)*

**ไฟล์:** [`server/server.js` L51-L81, L462-L497](../server/server.js)

`readJson()` ไม่ตรวจ `Content-Type` → ฟอร์มหรือ `fetch(..., {mode:'no-cors', body: 'text/plain'})` จากเว็บอื่นเป็น "simple request" ที่ **ไม่ต้องผ่าน preflight** → เขียนไฟล์ได้ครั้งละ 12 MB ไม่จำกัดจำนวน
ยิ่งไปกว่านั้น:
- frontend ปัจจุบัน **ไม่ได้เรียก `/api/captures` แล้ว** (`saveCapture` ไม่ถูก import ใน `App.jsx`)
- `cleanupOldVideos()` ล้างเฉพาะ `videos/` — **`captures/` ไม่มี retention เลย**

ดิสก์เต็ม = การอัดคลิปถัดไปล้มเหลว (กระทบงานแพ็กโดยตรง)

**ข้อเสนอแนะ:** ลบ endpoint `/api/captures` ออก (หรือปิดด้วย flag) ถ้ายังต้องใช้: บังคับ `Content-Type: application/json`, ตรวจ `Origin`/`Sec-Fetch-Site` ให้เป็น same-origin, และเพิ่ม retention ให้ `captures/`
หลักทั่วไปสำหรับทุก `POST`: ปฏิเสธ request ที่มี `Origin` ไม่ตรง allowlist หรือ `Sec-Fetch-Site: cross-site`

---

### 🟠 M3 — ชื่อไฟล์วิดีโอชนกัน → คลิปหลักฐานหาย/เสีย — *ยืนยันแล้ว (T4)*

**ไฟล์:** [`server/server.js` L523-L548](../server/server.js) · [`src-tauri/src/config.rs` L116-L121](../src-tauri/src/config.rs)

ชื่อไฟล์ = `safeOrder(order) + timestamp ระดับมิลลิวินาที` ไม่มีส่วนสุ่ม เมื่อมี 2 request ในมิลลิวินาทีเดียวกัน (retry, ดับเบิลคลิก, order ที่ sanitize แล้วได้ค่าเดียวกัน เช่น `A/1` กับ `A 1`) ทั้งสองจะเขียน `*.tmp.mp4` ไฟล์เดียวกัน → ผลทดสอบ: ได้ไฟล์ซ้ำชื่อ, ไฟล์ขนาด 0 byte และ 500
คลิปแพ็กคือ "หลักฐาน" เวลามีข้อพิพาทกับลูกค้า — integrity สำคัญที่สุดของระบบนี้

**ข้อเสนอแนะ:** เติม `randomBytes(4).toString('hex')` ต่อท้าย base (แบบเดียวกับ captures) และเปิดไฟล์ด้วย flag `wx` (fail ถ้ามีอยู่แล้ว); ฝั่ง Rust ใช้ `OpenOptions::create_new(true)` หรือเติม suffix สุ่มเช่นกัน
เพิ่มเติม: เก็บ SHA-256 ของไฟล์ไว้ใน metadata เพื่อพิสูจน์ว่าคลิปไม่ถูกแก้ไขภายหลัง

---

### 🟠 M4 — Desktop (Tauri) ยังไม่ได้ harden — *ต้องยืนยันบน Windows*

**ไฟล์:** [`tauri.conf.json` L13-L16](../src-tauri/tauri.conf.json) · [`capabilities/default.json`](../src-tauri/capabilities/default.json) · [`BrowserPanel.jsx` L52-L56](../src/components/BrowserPanel.jsx) · [`build.rs`](../src-tauri/build.rs)

| ประเด็น | สถานะ |
|---|---|
| `"csp": null` | ไม่มี CSP เลย — ถ้ามี XSS ใด ๆ จะเรียก Tauri command ได้ทั้งหมด |
| `"withGlobalTauri": true` | expose `window.__TAURI__` ให้ทุก script ในหน้า |
| `<iframe src={frameUrl}>` ไม่มี `sandbox` | โหลด **URL อะไรก็ได้** ที่ผู้ใช้ใส่ในตั้งค่า เข้าไปในหน้าต่างหลักของแอปที่มีสิทธิ์เรียก native command |
| ไม่มี `on_navigation` guard | หน้าต่างหลักถูก navigate ไปเว็บอื่นได้ |
| `build.rs` ไม่ได้ประกาศ `AppManifest` | custom command ทั้ง 12 ตัวไม่อยู่ใต้ ACL ของ capability |
| `set_video_dir` รับ path อะไรก็ได้ ([commands.rs L296-L318](../src-tauri/src/commands.rs)) | รวมถึง UNC path `\\host\share` (ทำให้ Windows ส่ง NTLM hash ออกไป) และโฟลเดอร์ระบบ — และ **ต่อกับ H1 ได้** (ชี้ไปโฟลเดอร์ที่มี JSON อันตราย → ลบไฟล์) |

Tauri v2 ปกติจะไม่ให้ origin ภายนอก (remote) เรียก IPC ถ้าไม่ได้ประกาศ `remote.urls` ใน capability จึงยังไม่ถือว่าเป็นช่องโหว่ที่ใช้ได้ทันที แต่ทั้งหมดนี้เป็นชั้นป้องกันที่ขาดหายไป

**ข้อเสนอแนะ:**
```json
// tauri.conf.json
"withGlobalTauri": false,
"security": {
  "csp": "default-src 'self'; img-src 'self' http://127.0.0.1:* data:; media-src 'self' http://127.0.0.1:*; frame-src https://cloudapp.eflowsys.com; connect-src 'self' ipc: http://ipc.localhost"
}
```
- เปลี่ยน `src/lib/tauri.js` ไป import จาก `@tauri-apps/api/core` แทน global
- เพิ่ม `sandbox="allow-scripts allow-forms allow-same-origin allow-popups"` ให้ iframe (ห้ามใส่ `allow-top-navigation`) และจำกัด URL ที่ตั้งได้ให้อยู่ใน allowlist (เช่น EFLOW เท่านั้น)
- ประกาศ `tauri_build::Attributes::new().app_manifest(AppManifest::new().commands(&[...]))` แล้วระบุ permission ใน capability
- `set_video_dir`: ปฏิเสธ UNC/network path (หรือเตือนให้ยืนยัน), ปฏิเสธโฟลเดอร์ระบบ, ต้องเป็นโฟลเดอร์ว่างหรือโฟลเดอร์ที่มี marker file ของ Packing Cam
- เพิ่ม `.on_navigation(|url| url.host_str() == Some("tauri.localhost"))` บนหน้าต่างหลัก

---

### 🟠 M5 — ffmpeg ประมวลผลไฟล์จาก client โดยไม่จำกัด demuxer และจำนวนงาน

**ไฟล์:** [`server/server.js` L156-L199, L536-L548](../server/server.js)

- ffmpeg เดา format จาก **เนื้อหาไฟล์** ไม่ใช่นามสกุล → ไฟล์ที่ส่งมาเป็น `video/webm` จริง ๆ อาจเป็น playlist (HLS/concat) ได้ ซึ่งเป็นช่องโหว่คลาสที่รู้จักกันดีของ ffmpeg (SSRF / อ่านไฟล์ในเครื่องแล้ว encode ออกมาเป็นวิดีโอ)
- ไม่มีการจำกัดจำนวน transcode พร้อมกัน — แต่ละงานกิน CPU สูงสุด 10 นาที → ส่ง 20 งานพร้อมกันเครื่องก็ค้าง
- (ปัจจุบัน `POST /api/videos` ถูกป้องกันด้วย preflight จาก browser แต่ process ในเครื่องเรียกได้ตรง ๆ)

**ข้อเสนอแนะ:**
```js
['-y', '-protocol_whitelist', 'file', '-f', 'webm', '-i', inputPath, ...]
```
+ ใส่คิว/semaphore จำกัด 1–2 งานพร้อมกัน + ตรวจ magic bytes (`1A 45 DF A3` สำหรับ WebM, `ftyp` สำหรับ MP4) ก่อนรับไฟล์ (ข้อนี้แก้ T5 ด้วย) + อัปเดต ffmpeg ให้เป็นเวอร์ชันล่าสุดเสมอ

---

### 🟠 M6 — CI / Supply chain ของตัวติดตั้งที่ลงลายเซ็น

**ไฟล์:** [`.github/workflows/build-windows.yml`](../.github/workflows/build-windows.yml)

| บรรทัด | ปัญหา |
|---|---|
| L9-L10 | `permissions: contents: write` ระดับ workflow → ทุก step (รวม `npm ci` และ build script ของ dependency) ได้ token ที่เขียน repo/release ได้ |
| L18-L32 | actions ใช้ tag (`@v4`, `@stable`, `@v2`) ไม่ได้ pin ด้วย commit SHA |
| L57, L73, L80 | `npx --yes @tauri-apps/cli@2` — **ไม่ได้ lock เวอร์ชัน** และไม่อยู่ใน `package-lock.json` → ดาวน์โหลดเวอร์ชันล่าสุดตอน build *ในขณะที่ PFX + password อยู่ใน environment* |
| L77, L87 | `signtool /p $env:PFX_PASS` — password อยู่บน command line |
| — | ไม่มี `cargo audit` / `cargo deny` และไม่มี SBOM |

**ข้อเสนอแนะ:** ย้าย `@tauri-apps/cli` เข้า `devDependencies` (lock เวอร์ชัน) แล้วใช้ `npx tauri`; ตั้ง `permissions: contents: read` เป็น default และให้ `contents: write` เฉพาะ job/step release; pin actions ด้วย SHA; แยก job build กับ job sign (job sign ไม่รัน code จาก dependency); เพิ่ม `cargo audit` ใน CI; ใช้ GitHub Environment ที่ต้อง approve ก่อนเข้าถึง secret สำหรับ signing

---

### 🟠 M7 — การจัดการ Self-signed code-signing certificate

**ไฟล์:** [`scripts/windows-self-sign.ps1`](../scripts/windows-self-sign.ps1)

- L20, L31: รับ `-Password` เป็น argument แบบ plaintext → ไปอยู่ใน PowerShell history (`PSReadLine`) และ log
- L59: พิมพ์ PFX แบบ base64 ทั้งก้อนออกหน้าจอ → อาจติดอยู่ใน transcript / screen recording / scrollback
- L75: import ลง `LocalMachine\Root` ของทุกเครื่องแพ็ก → ถ้า PFX หลุด ใครก็เซ็นมัลแวร์ให้เครื่องในองค์กรเชื่อถือได้ทันที (EKU เป็น code signing อย่างเดียว จึงใช้ดักจับ TLS ไม่ได้ แต่รันโปรแกรมได้โดยไม่มีคำเตือน)
- อายุ 5 ปี และ private key ค้างอยู่ใน `Cert:\CurrentUser\My` ของเครื่องแอดมินหลัง export

**ข้อเสนอแนะ:** ใช้ `Read-Host -AsSecureString` อย่างเดียว (ตัด `-Password` ทิ้ง); เขียน base64 ลงไฟล์ชั่วคราวแล้วให้ใช้ `gh secret set ... < file` แล้วลบไฟล์ทิ้ง; ลบ cert ออกจาก `CurrentUser\My` หลัง export; ลดอายุเหลือ 1–2 ปี; เก็บ PFX ไว้ใน password manager/vault; ระยะยาวพิจารณา Azure Trusted Signing หรือ cert จาก CA ภายในองค์กร (AD CS) ที่ deploy ผ่าน GPO

---

### 🟡 Low

| # | เรื่อง | ไฟล์ | ข้อเสนอแนะ |
|---|---|---|---|
| L1 | `order` ไม่จำกัดความยาว (ทดสอบ 8,000 ตัวอักษรผ่าน), `width/height/fps` รับ `Infinity`/ติดลบ, Rust ไม่จำกัดความยาว `order` | `server.js` L502-L511, `commands.rs` L132 | จำกัด order ≤ 64–128 ตัวอักษร + allowlist ตัวอักษร (ตรงกับ format บาร์โค้ดจริง), clamp ตัวเลขให้อยู่ในช่วงที่สมเหตุสมผล |
| L2 | รับไฟล์ที่ไม่ใช่ MP4 ด้วย `Content-Type: video/mp4` แล้วเก็บเป็น `.mp4` โดยตรง (T5) | `server.js` L530-L534 | ตรวจ magic bytes / `ffprobe` ก่อน rename |
| L3 | ไม่มี security headers: `X-Content-Type-Options: nosniff`, CSP, `frame-ancestors`, `Referrer-Policy` บน static/API | `server.js` L42-L45, L410-L413 | เพิ่ม header ชุดมาตรฐานใน `sendJson`/`tryServeStatic` |
| L4 | `GET /api/videos` อ่านและ parse JSON **ทุกไฟล์** ทุกครั้ง (30 วัน × หลายร้อยคลิป/วัน = หลายหมื่นไฟล์) | `server.js` L299-L322 | cache index ใน memory + invalidate ตอนเขียน/ลบ (หรือใช้ SQLite แบบฝั่ง Rust) |
| L5 | `cleanup_orphan_temps` เดินทุกโฟลเดอร์ย่อยแบบ recursive ตาม symlink/junction ไม่จำกัดความลึก — ถ้าตั้งโฟลเดอร์วิดีโอเป็น `D:\` จะสแกนทั้งไดรฟ์และลบ `*.tmp.mp4` ของโปรแกรมอื่นด้วย | `retention.rs` L40-L71 | จำกัดเฉพาะโครงสร้าง `YYYY/MM/DD`, ใช้ `symlink_metadata` และไม่ตาม link |
| L6 | proxy: ส่ง `err.message` ของ upstream กลับไปหา client, ไม่มี timeout ต่อ upstream, ไม่จำกัดขนาด body ขาเข้า | `eflow-proxy.js` L76, L94, L163 | ตอบข้อความทั่วไป + log รายละเอียดฝั่ง server, ตั้ง `upstream.setTimeout()` |

---

### ℹ️ Info / Privacy / ข้อสังเกตอื่น

**I1 — PDPA / ข้อมูลส่วนบุคคล:** คลิปแพ็กมักเห็นชื่อ ที่อยู่ เบอร์โทรลูกค้าบนใบปะหน้า และเห็นหน้าพนักงาน → เป็นข้อมูลส่วนบุคคลตาม พ.ร.บ.คุ้มครองข้อมูลส่วนบุคคล
- ข้อมูลเก็บแบบไม่เข้ารหัส, ใครที่เข้าเครื่องได้ก็ดู/ดาวน์โหลด/ลบได้ทั้งหมด, ไม่มี access log
- **ข้อเสนอแนะ:** ระบุวัตถุประสงค์และระยะเวลาเก็บ (30 วัน — มีแล้ว ✅) ในนโยบายภายใน, เปิด BitLocker บนไดรฟ์ที่เก็บวิดีโอ, จำกัดสิทธิ์ NTFS ของโฟลเดอร์วิดีโอ, ติดป้ายแจ้งพนักงานว่ามีการบันทึกวิดีโอ

**I2 — ไม่มี auth/audit (ทราบอยู่แล้วใน TODO):** ช่อง `operator` เป็น free text → พิสูจน์ไม่ได้ว่าใครแพ็กจริง (repudiation) ข้อเสนอแนะขั้นต่ำ: ให้สแกนบัตรพนักงานก่อนเริ่มกะ และ log การดู/ดาวน์โหลด/ปักหมุดคลิป

**I3 — บั๊กฟังก์ชันที่เจอระหว่างรีวิว (ไม่ใช่ security แต่กระทบการใช้งาน):**
- **โหมด Desktop: EFLOW จะโหลดไม่ขึ้น** — `resolveFrameUrl()` ([`workUrl.js` L21-L31](../src/lib/workUrl.js)) แปลง URL ของ EFLOW เป็น `http://<window.location.hostname>:3002` ซึ่งใน Tauri คือ `http://tauri.localhost:3002` แต่ตัวติดตั้งไม่มี proxy รันอยู่ → ควรข้ามการ rewrite เมื่อ `isTauriRuntime()` (หรือทำ Multi-WebView)
- **คลิปยาวอาจหายทั้งคลิป (โหมดเว็บ):** วิดีโอทั้งคลิปอยู่ใน memory ของ browser จนกว่าจะสแกนจบ ถ้าแท็บ crash/ปิด/API ล่ม (H3) = หายหมด และถ้าเกิน 200 MB (`MAX_VIDEO`) จะถูกปฏิเสธทั้งคลิป → พิจารณา upload แบบ chunk ระหว่างอัด
- **`/api/captures` และ `saveCapture()`** เป็น dead code จากฟีเจอร์ถ่ายภาพเดิม — ลบออกเพื่อลด attack surface (ดู M2)

---

## 4. สิ่งที่ทำได้ดีแล้ว ✅

- ป้องกัน path traversal ถูกต้อง: `tryServeStatic` เช็ก `resolve()` + prefix, `sendVideo` ใช้ regex ชื่อไฟล์, Rust ใช้ `sanitize_rel_video_path` (ปฏิเสธ `..`, `\`, absolute, drive prefix) พร้อม unit test
- จำกัดขนาด body (JSON 15 MB, วิดีโอ 200 MB) แบบ streaming และลบไฟล์ชั่วคราวเมื่อ error
- `spawn(ffmpeg, [args])` ไม่ผ่าน shell → ไม่มี command injection
- SQL ทั้งหมดเป็น parameterized (`rusqlite::params!`) → ไม่มี SQL injection
- Media server ฝั่ง Rust ฟัง `127.0.0.1:<สุ่มพอร์ต>` + token UUIDv4 ใน path
- proxy ใช้ `rejectUnauthorized: true` และ hard-code ปลายทาง (ไม่ใช่ open proxy)
- `normalizeUrl` ปฏิเสธ `javascript:` / `data:` scheme; React escape ข้อความทั้งหมด ไม่มี `dangerouslySetInnerHTML`
- `.gitignore` ครอบ `*.pfx`, `*.cer`, `.env`, `captures/*`, `videos/*` — ไม่พบ secret หรือข้อมูลจริงใน repo
- `npm audit`: 0 vulnerabilities; มี test 15 ข้อผ่านหมด

---

## 5. แผนแก้ไขที่แนะนำ

| ลำดับ | งาน | Findings | ความพยายาม |
|---|---|---|---|
| **สัปดาห์นี้** | sanitize sidecar import + ตรวจ path ก่อนลบใน retention | H1 | S |
| | try/catch ครอบ handler + ไม่ใช้ `Host` ใน `new URL` (ทั้ง API และ proxy) | H3 | S |
| | random suffix ชื่อไฟล์ + `wx`/`create_new` | M3 | S |
| | allowlist `Host` + ตรวจ `Origin`/`Sec-Fetch-Site` สำหรับ POST; ลบ `/api/captures` | M1, M2 | S |
| | ลบคำแนะนำ `EFLOW_PROXY_HOST=0.0.0.0` ออกจาก README | H2 | XS |
| **ก่อน release ถัดไป** | CSP + ปิด `withGlobalTauri` + iframe sandbox + AppManifest + validate `set_video_dir` | M4 | M |
| | lock `@tauri-apps/cli`, ลด permission CI, pin actions, `cargo audit` | M6 | S |
| | ffmpeg `-f webm -protocol_whitelist file` + คิว + ตรวจ magic bytes | M5, L2 | S |
| | แก้ EFLOW ในโหมด Desktop | I3 | S–M |
| **ระยะกลาง** | Tauri Multi-WebView แทน proxy (เลิกใช้ proxy) | H2, M4 | L |
| | auth/roles + audit log + สแกนบัตรพนักงาน | I2 | L |
| | ปรับขั้นตอนจัดการ cert / ย้ายไป CA ภายใน | M7 | M |
| | BitLocker + NTFS ACL + นโยบาย PDPA | I1 | M (ops) |

**การทดสอบที่ควรเพิ่มใน `server/server.test.js`** (ให้ regression ไม่กลับมา):
1. `Host: [` → ได้ 4xx และ server ยังตอบ `/api/health` ได้
2. `Host: evil.example` → 403/421
3. `POST` ที่มี `Origin: https://evil.example` → 403
4. upload พร้อมกัน 10 คลิป order เดียวกัน → ได้ 10 ไฟล์ไม่ซ้ำ ขนาดถูกต้อง
5. Rust: sidecar ที่มี `file: "../x.mp4"` / `"C:\\x.mp4"` → ไม่ถูก import

---

*รายงานนี้ไม่ได้แก้ไขโค้ดใด ๆ — สคริปต์ probe ที่ใช้ทดสอบเก็บไว้นอก repo (ไม่ได้ commit)*

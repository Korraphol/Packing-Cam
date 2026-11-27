# 07 — Security Review Round 2 (v1.0.3)

> วันที่รีวิว: 2026-11-27 · ขอบเขต: repo `Packing-Cam` v1.0.3 (commit `d0f6db8`)
> วิธี: white-box อ่านโค้ด Rust/Tauri + frontend + CI และตรวจ dependency เท่าที่เครื่องนี้ทำได้
> **รีวิวอย่างเดียว ยังไม่ได้แก้โค้ด**

---

## 1. สรุปผู้บริหาร

รอบก่อน (`docs/06-security-review.md`) พบ High 3 / Medium 7 / Low 6 และได้แก้ไปแล้วหลายข้อ
รอบนี้ตรวจโค้ดปัจจุบันแล้ว **ไม่พบ Critical หรือ High ใหม่** แต่ยังมีประเด็นที่ควรแก้ก่อนปล่อยจริง:

| ระดับ | จำนวน | เรื่องหลัก |
|---|---:|---|
| 🔴 Critical / High | 0 | — |
| 🟠 Medium | 4 | main window รับ HTTPS ทุกโดเมน, signing secret อยู่ใน build job, path ของ media/Explorer ไม่ตรวจ symlink, work-site URL ไม่มี allowlist |
| 🟡 Low | 4 | SHA-256 ไม่ถูกตรวจตอนเล่น, temp cleanup ลบไฟล์แอปอื่นได้, `db_file` ไม่ถูก validate, ไม่มี auth/audit |
| ℹ️ Info | 3 | test coverage, cargo audit, Windows runtime |

**สรุปสั้น:** สถาปัตยกรรมปัจจุบันปลอดภัยกว่ารอบก่อนมาก — ตัด web server/proxy ออก, ใช้ Tauri IPC, CSP เข้ม, `withGlobalTauri=false`, iframe มี sandbox, มี AppManifest/capability และ path sanitization ใน import/retention
ความเสี่ยงที่เหลือเป็นเรื่อง **defense-in-depth, supply chain และการป้องกันข้อมูลบนเครื่อง** มากกว่าช่องโหว่ที่ยิงจากภายนอกได้ตรง ๆ

### Top 4 ที่ควรทำก่อน

1. **M1** — จำกัด main window navigation ให้เฉพาะ origin ของแอป (ไม่ใช่ `https:` ทุกโดเมน)
2. **M3** — แยก build กับ sign ใน CI; อย่าให้ build script ของ dependency เห็น PFX/password
3. **M4** — canonicalize + ตรวจ containment ของไฟล์ก่อนให้ media server อ่าน และก่อนเปิด Explorer
4. **M2** — จำกัด work-site URL/CSP เป็น allowlist ของโดเมนที่อนุญาต

---

## 2. ขอบเขตและข้อจำกัด

| ส่วน | ไฟล์ที่ตรวจ |
|---|---|
| Tauri shell / navigation | `src-tauri/src/lib.rs`, `src-tauri/src/commands.rs` |
| Recorder | `src-tauri/src/recorder.rs` |
| Media server | `src-tauri/src/media_server.rs` |
| DB / sidecar import | `src-tauri/src/db.rs` |
| Config / path validation | `src-tauri/src/config.rs` |
| Retention | `src-tauri/src/retention.rs` |
| Frontend | `src/App.jsx`, `src/components/*`, `src/lib/*` |
| Tauri config / ACL | `src-tauri/tauri.conf.json`, `src-tauri/build.rs`, `src-tauri/capabilities/default.json` |
| CI / signing | `.github/workflows/build-windows.yml`, `scripts/windows-self-sign.ps1` |

**ตรวจแล้ว:**

- `npm ci` — สำเร็จ
- `npm test` — **5 passed, 0 failed**
- `npm run build` — สำเร็จ
- `npm audit --audit-level=high` — **0 vulnerabilities**

**ยังไม่ได้ตรวจ / ต้องยืนยันเพิ่ม:**

- `cargo test` — เครื่องนี้ไม่มี `cargo` ใน PATH
- `cargo audit` / `cargo deny` — ยังไม่ได้ติดตั้ง
- ทดสอบบน Windows 10/11 จริง (กล้อง USB, MP4, WebView2, ตัวติดตั้ง)
- ทดสอบ signing workflow ด้วย PFX จริง

> หมายเหตุ: ก่อน `npm ci` การรัน `npm test` ล้มเพราะ `node_modules` ไม่มี `@tauri-apps/api` — เป็นปัญหา environment ไม่ใช่ code; หลัง `npm ci` ผ่าน 5/5

---

## 3. Findings

### 🟠 M1 — Main window ยอมรับ HTTPS ทุกโดเมน (navigation guard กว้างเกิน)

**ไฟล์:** `src-tauri/src/lib.rs` L15–35

```rust
if scheme == "tauri" || scheme == "https" {
    return true;
}
```

`is_allowed_main_navigation` อนุญาต `https://` ทุก host ไม่ใช่เฉพาะ origin ของแอป
ผลคือหน้าต่างหลัก (ซึ่งมี capability `default`) สามารถถูก navigate ไปเว็บภายนอกได้
ปัจจุบัน capability ไม่ได้ประกาศ `remote.urls` จึงไม่ควรให้ remote เรียก IPC ได้
แต่ยังเป็นความเสี่ยงด้าน **UI spoofing / phishing** และเป็น defense-in-depth ที่หายไป
ถ้าในอนาคตมีการเพิ่ม remote capability หรือมีช่อง XSS ในหน้า app ผลกระทบจะสูงขึ้นทันที

**ข้อเสนอแนะ:**

```rust
fn is_allowed_main_navigation(url: &tauri::Url) -> bool {
    // production: เฉพาะ app origin
    if url.scheme() == "http" && url.host_str() == Some("tauri.localhost") {
        return true;
    }
    // dev: เฉพาะ Vite
    if cfg!(debug_assertions)
        && url.scheme() == "http"
        && matches!(url.host_str(), Some("localhost") | Some("127.0.0.1"))
        && url.port() == Some(5173)
    {
        return true;
    }
    url.as_str() == "about:blank"
}
```

- งานเว็บภายนอกให้เปิดผ่าน `open_work_window` เท่านั้น
- เพิ่ม unit test ว่า `https://example.com` ถูกปฏิเสธใน main window

---

### 🟠 M2 — Work-site URL / iframe ไม่มี allowlist ของโดเมน

**ไฟล์:** `src-tauri/src/commands.rs` L338–358 · `src-tauri/tauri.conf.json` L15 · `src/components/BrowserPanel.jsx`

- `open_work_window` รับ `https://` ทุก host และ `on_navigation` อนุญาต `https` ทุกโดเมน
- CSP ใช้ `frame-src https:` ซึ่งอนุญาต iframe ทุก HTTPS
- `WorkSiteSettings` ยอมรับ URL HTTPS อะไรก็ได้ (ผู้ใช้พิมพ์เอง)
- iframe มี sandbox (`allow-forms allow-scripts allow-same-origin allow-popups`) และไม่มี `allow-top-navigation` จึงไม่สามารถแก้ DOM/parent ได้ และ work-site window ไม่มี capability
- แต่ผู้ใช้ที่ถูกหลอกให้วาง URL ปลอมจะเห็นเนื้อหาในกรอบที่ดูเหมือนแอปจริง (phishing) และหน้า remote อาจขอ permission ของ WebView ตามที่เบราว์เซอร์อนุญาต

**ข้อเสนอแนะ:**

- กำหนด allowlist โดเมนงาน เช่น `cloudapp.eflowsys.com` + โดเมน WMS ที่อนุมัติ
- ตรวจ host ใน `open_work_window`, `BrowserPanel` และ `CSP frame-src` ให้ตรงกัน
- ถ้าต้องรองรับหลายโดเมน ให้เก็บเป็น config ที่ผู้ดูแลแก้ ไม่ให้ผู้ใช้ทั่วไปเพิ่ม URL อิสระ
- แสดง hostname ให้ชัดใน UI และเตือนเมื่ออยู่นอก allowlist

---

### 🟠 M3 — Signing secrets ถูก expose ให้ build scripts ของ dependency ใน CI

**ไฟล์:** `.github/workflows/build-windows.yml` L51–107

step `Build Tauri Windows 64-bit installers` ตั้ง `PFX_BASE64` และ `PFX_PASS` เป็น environment
แล้วเรียก `npx --no-install tauri build` ใน step เดียวกัน
ระหว่างนั้น cargo/npm build script ของ dependency ทั้งหมดทำงานภายใต้ environment นี้
ถ้า dependency ตัวใดถูก compromise หรือ build script ถูกแก้ ดึง signing key/password ออกไปได้

จุดที่ดีแล้ว:

- ใช้ `npx --no-install tauri` (ไม่โหลด version ใหม่ตอน build)
- action ถูก pin ด้วย commit SHA
- workflow-level `permissions: contents: read`
- release job แยกและให้ `contents: write` เฉพาะ job นั้น
- ใช้ `Import-PfxCertificate` + `/sha1` ไม่ใส่ password บน command line

**ข้อเสนอแนะ:**

1. **Build job** (ไม่มีความลับ): build unsigned `.exe`/`.msi` แล้ว upload artifact
2. **Sign job** (มี secrets): download artifact แล้ว sign ด้วย `signtool` เท่านั้น
   ไม่รัน `npm ci` / cargo build / Tauri build ใน job นี้
3. ใช้ GitHub Environment ที่ต้อง approve ก่อนเข้าถึง signing secrets
4. เพิ่ม `cargo audit` (หรือ `cargo deny`) ใน CI
5. พิจารณา SBOM (`cargo cyclonedx` หรือ GitHub dependency submission)

---

### 🟠 M4 — Media server / Explorer ไม่ตรวจ symlink หรือ containment ซ้ำ

**ไฟล์:** `src-tauri/src/media_server.rs` L144–151 · `src-tauri/src/commands.rs` L244–250

ทั้งสองที่ทำ:

```rust
db.find_base_dir(&rel_str)
  .map(|base| PathBuf::from(base).join(&clean_rel))
  .filter(|p| p.is_file() / p.exists())
```

`sanitize_rel_video_path` ป้องกัน `..`, absolute path และนามสกุลที่ไม่ใช่ `.mp4/.webm` ได้ดี
แต่ **ไม่ได้ตรวจว่าไฟล์ที่เปิดเป็น symlink/junction** และไม่ได้ canonicalize ก่อน `File::open`
ถ้าโฟลเดอร์วิดีโออยู่บน NAS/share ที่ผู้ใช้อื่นเขียนได้ หรือมี junction ภายในโฟลเดอร์
ไฟล์ `.mp4` ที่เป็น symlink ไปนอกโฟลเดอร์อาจถูกอ่านผ่าน media server ได้ (ต้องมี token)
และ Explorer อาจถูกสั่งเปิด path นอกโฟลเดอร์

**ข้อเสนอแนะ:** ใช้ helper เดียวกันกับ retention:

```rust
let canon_base = fs::canonicalize(base)?;
let candidate = canon_base.join(&clean_rel);
let meta = fs::symlink_metadata(&candidate)?;
if meta.file_type().is_symlink() || !meta.is_file() { return Err(...); }
let canon_file = fs::canonicalize(&candidate)?;
if !canon_file.starts_with(&canon_base) { return Err(...); }
```

ทำทั้ง media server และ `open_video_in_explorer` และเพิ่ม test symlink/junction

---

### 🟡 L1 — SHA-256 ถูกเก็บแต่ไม่ถูกตรวจตอนเล่น/ดาวน์โหลด

**ไฟล์:** `src-tauri/src/recorder.rs` (compute), `src-tauri/src/media_server.rs` (serve)

ระบบคำนวณ SHA-256 และเก็บใน SQLite แล้ว ซึ่งดีมากสำหรับหลักฐาน
แต่ media server ไม่ได้ตรวจ hash ก่อนส่งไฟล์ และไม่มีป้ายว่าไฟล์ถูกแก้
ถ้าไฟล์หรือ DB ถูกแก้บนเครื่อง/NAS จะไม่ถูกตรวจจับ

**ข้อเสนอแนะ:** ตรวจ hash เมื่อเปิดคลิป/ดาวน์โหลด (หรืออย่างน้อยในหน้าตรวจสอบหลักฐาน)
และแสดงสถานะ `verified / mismatch`; พิจารณา sign metadata หรือเก็บ hash ในที่ที่แยกจากไฟล์

---

### 🟡 L2 — `cleanup_orphan_temps` ลบไฟล์ temp ของแอปอื่นได้

**ไฟล์:** `src-tauri/src/retention.rs` L61–103

ตัว cleanup เดินลึกไม่เกิน 3 ชั้นในโฟลเดอร์วิดีโอที่ผู้ใช้เลือก
แล้วลบไฟล์ที่ลงท้าย `.tmp.mp4` หรือ `.source.webm` ที่เก่ากว่า 1 ชั่วโมง
โดยไม่ตรวจว่าไฟล์นั้นสร้างโดย Packing Cam
ถ้าผู้ใช้เลือกโฟลเดอร์กว้าง (เช่น `Downloads` หรือ shared drive) อาจลบ temp ของโปรแกรมอื่น

**ข้อเสนอแนะ:** ใช้โฟลเดอร์ temp เฉพาะของแอป หรือตั้ง prefix/marker ที่ตรวจสอบได้
ก่อนลบ; อย่าไล่ลบทั้ง tree ของโฟลเดอร์ที่ผู้ใช้เลือก

---

### 🟡 L3 — `db_file` จาก config ไม่ถูก validate

**ไฟล์:** `src-tauri/src/config.rs` L25–36

`video_dir` ถูก validate แต่ `db_file` ถูกใช้ต่อทันทีถ้าไม่ว่าง
ผู้ใช้ที่แก้ `config.json` ได้สามารถชี้ `db_file` ไป path อื่น รวมถึง UNC/device path
ทำให้ SQLite พยายามเปิดไฟล์นอก app data (และบน Windows อาจเกิดการส่ง NTLM ไปยัง SMB)

**ข้อเสนอแนะ:** จำกัด `db_file` ให้อยู่ใต้ app data directory, reject UNC/device/`..`
และ canonicalize ก่อนเปิด; ถ้าต้องรองรับ portable mode ให้มี marker file ที่ควบคุมได้

---

### 🟡 L4 — ไม่มี auth/roles/audit (ทราบอยู่แล้ว)

**ไฟล์:** `src-tauri/src/commands.rs`, `src-tauri/src/db.rs`, TODO

- ผู้ใช้ Windows คนใดที่เข้าถึงโฟลเดอร์วิดีโอได้สามารถเปิด/คัดลอก/ปักหมุดคลิปได้
- `operator` เป็น free text → พิสูจน์ไม่ได้ว่าใครเป็นผู้แพ็ก
- ไม่มี audit log ว่าใครดู/ดาวน์โหลด/ปักหมุด
- คลิปมีข้อมูลลูกค้า/ใบปะหน้า → PDPA

**ข้อเสนอแนะ:** ใช้ Windows account + NTFS ACL เป็นชั้นแรก, เปิด BitLocker,
เพิ่ม audit log สำหรับ view/download/pin, และออกแบบ operator identity (บัตรพนักงาน/LDAP)
ก่อนขยายเป็นหลายสถานี

---

## 4. สิ่งที่ทำได้ดีแล้ว

- ตัด web server/proxy และ ffmpeg ออกจาก production → ลด attack surface ได้มาก
- `withGlobalTauri=false` + CSP เข้ม + `script-src 'self'`
- iframe มี sandbox และไม่ให้ `allow-top-navigation`
- หน้าต่างเว็บงานแยกและไม่มี capability ของ Tauri
- `AppManifest` + capability ระบุเฉพาะ main window
- path sanitization + canonical containment ใน `import_legacy_sidecars` และ retention
- ชื่อไฟล์มี random suffix + `create_new` + SHA-256
- SQL parameterized ทั้งหมด
- media server bind `127.0.0.1` แบบ random port + token + Range `206`
- CI pin actions, `contents: read` เป็นค่าเริ่มต้น, signing ใช้ certificate store แทน password บน command line
- `npm audit` = 0

---

## 5. ข้อเสนอแนะเรียงลำดับ

| ลำดับ | งาน | Finding | แรง |
|---|---|---|---|
| ก่อน release | จำกัด main navigation เป็น app origin | M1 | S |
| ก่อน release | แยก build/sign job และถอด secret ออกจาก build | M3 | S |
| ก่อน release | canonicalize + symlink check ใน media/Explorer | M4 | S |
| ก่อน release | allowlist โดเมน work-site + CSP `frame-src` | M2 | S |
| หลัง release | ตรวจ SHA ตอนเล่น/ดาวน์โหลด | L1 | M |
| หลัง release | temp cleanup เฉพาะไฟล์ของแอป | L2 | S |
| หลัง release | validate `db_file` | L3 | S |
| ระยะกลาง | auth/roles + audit log + PDPA | L4 | L |
| CI | `cargo audit`, Windows integration test, signing job แยก | M3 | M |

---

## 6. สรุป

รอบนี้ **ไม่พบช่องโหว่ระดับ High/Critical ที่ยิงจากภายนอกได้ตรง ๆ**
โค้ดหลังจากตัด web stack ออกมีความปลอดภัยขึ้นชัดเจน
แต่ก่อนปล่อยจริงควรปิด **M1–M4** เพราะเป็นเรื่องที่กระทบความน่าเชื่อถือของแอปและหลักฐานวิดีโอ
ส่วนที่ยังต้องยืนยันคือการ build/test บน Windows จริงและ `cargo audit`

*รายงานนี้ไม่มีการแก้โค้ด — เป็นเอกสารรีวิวและข้อเสนอแนะเท่านั้น*

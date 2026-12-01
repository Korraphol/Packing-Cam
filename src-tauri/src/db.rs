use crate::config::normalize_stored_base_dir;
use crate::integrity::{MacCheck, RecordSigner};
use crate::media_server::sanitize_rel_video_path;
use crate::recorder::compute_file_sha256;
use chrono::{
    DateTime, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone,
    Utc,
};
use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

const MAX_SIDECAR_BYTES: u64 = 64 * 1024;
const SCHEMA_VERSION: i64 = 2;
const MAX_AUDIT_DETAIL_CHARS: usize = 512;
const RECONCILE_MIN_AGE: Duration = Duration::from_secs(120);
const RECONCILE_MAX_DEPTH: usize = 3;
pub const RECOVERED_DIR_NAME: &str = "recovered";

const VIDEO_COLUMNS: &str = "id, order_code, operator, station, width, height, fps, duration_ms, bytes, rel_path, base_dir, created_at, pinned, sha256, ended_at, record_mac";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoRecord {
    pub id: i64,
    pub order: String,
    pub operator: String,
    pub station: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_ms: u64,
    pub bytes: u64,
    pub file: String,
    pub rel_path: String,
    pub base_dir: String,
    /// Start time of the clip (RFC 3339, UTC). Rows written before schema v2 hold the stop time.
    pub created_at: String,
    pub pinned: bool,
    pub sha256: String,
    /// Stop time of the clip (RFC 3339, UTC); empty for rows written before schema v2.
    pub ended_at: String,
    pub record_mac: String,
}

#[derive(Debug, Clone)]
pub struct NewVideo {
    pub order: String,
    pub operator: String,
    pub station: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_ms: u64,
    pub bytes: u64,
    pub rel_path: String,
    pub base_dir: String,
    pub created_at: String,
    pub ended_at: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordSignature {
    Valid,
    /// The row was changed outside the app after it was signed.
    Invalid,
    /// Written before record signing existed (schema < 2).
    Unsigned,
    /// Signed with an earlier key that was rotated (see `key_rotated` audit entries).
    Unverifiable,
}

impl RecordSignature {
    pub fn as_str(self) -> &'static str {
        match self {
            RecordSignature::Valid => "valid",
            RecordSignature::Invalid => "invalid",
            RecordSignature::Unsigned => "unsigned",
            RecordSignature::Unverifiable => "unverifiable",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditStatus {
    pub entries: u64,
    pub valid: bool,
    pub first_invalid_id: Option<i64>,
    /// Entries signed with a rotated key: their chain link is checked but not their MAC.
    pub unverifiable_entries: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoMonthSummary {
    pub month: String,
    pub count: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoDaySummary {
    pub date: String,
    pub month: String,
    pub count: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VideoCalendarDto {
    pub months: Vec<VideoMonthSummary>,
    pub days: Vec<VideoDaySummary>,
}

#[derive(Debug, Clone, Default)]
pub struct VideoQuery {
    pub search: String,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub limit: usize,
    pub offset: usize,
    pub before_created_at: Option<String>,
    pub before_id: Option<i64>,
}

fn parse_date_bound_utc(raw: &str, exclusive_end: bool) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        let target_date = if exclusive_end {
            date.succ_opt()?
        } else {
            date
        };
        let naive = target_date.and_hms_opt(0, 0, 0)?;
        let utc = Local
            .from_local_datetime(&naive)
            .earliest()?
            .with_timezone(&Utc);
        return Some(utc.to_rfc3339());
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(parsed.with_timezone(&Utc).to_rfc3339());
    }
    None
}

fn is_pinned_in_audit_tx(conn: &Connection, video_id: i64) -> Result<bool, String> {
    let latest: Option<String> = conn
        .query_row(
            "SELECT action FROM audit_log
             WHERE video_id = ?1 AND action IN ('pin', 'unpin')
             ORDER BY id DESC LIMIT 1",
            params![video_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(latest.as_deref() == Some("pin"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiredVideo {
    pub id: i64,
    pub base_dir: String,
    pub rel_path: String,
}

#[derive(Debug, Deserialize)]
struct LegacySidecar {
    order: String,
    #[serde(default)]
    operator: String,
    #[serde(default)]
    station: String,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    fps: u32,
    #[serde(default)]
    duration_ms: u64,
    #[serde(default)]
    bytes: u64,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    #[allow(dead_code)]
    sha256: String,
    file: String,
}

pub struct Database {
    conn: Mutex<Connection>,
    signer: RecordSigner,
}

fn escape_like_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn clean_text(raw: &str, max_chars: usize) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect()
}

fn normalize_sidecar_created_at(raw: &str, file_meta: &fs::Metadata) -> String {
    let now = Utc::now();
    if let Ok(parsed) = DateTime::parse_from_rfc3339(raw.trim()) {
        let utc = parsed.with_timezone(&Utc);
        if utc <= now + ChronoDuration::days(1) {
            return utc.to_rfc3339();
        }
    }
    if let Ok(modified) = file_meta.modified() {
        return DateTime::<Utc>::from(modified).to_rfc3339();
    }
    now.to_rfc3339()
}

/// Parses `<order>-<YYYYMMDD>-<HHMMSS>-<ms>-<hex8>` (see `config::build_video_rel_path`)
/// into the sanitized order code and the local start time converted to UTC.
pub fn parse_clip_file_stem(stem: &str) -> (String, Option<DateTime<Utc>>) {
    let fallback = || (clean_text(stem, 64), None);
    let parts: Vec<&str> = stem.rsplitn(5, '-').collect();
    if parts.len() != 5 {
        return fallback();
    }
    let (hex8, millis, hms, ymd, order) = (parts[0], parts[1], parts[2], parts[3], parts[4]);
    let all_digits = |s: &str, len: usize| s.len() == len && s.chars().all(|c| c.is_ascii_digit());
    if hex8.len() != 8
        || !hex8.chars().all(|c| c.is_ascii_hexdigit())
        || !all_digits(millis, 3)
        || !all_digits(hms, 6)
        || !all_digits(ymd, 8)
        || order.trim().is_empty()
    {
        return fallback();
    }
    let Ok(date) = NaiveDate::parse_from_str(ymd, "%Y%m%d") else {
        return fallback();
    };
    let Ok(time) = NaiveTime::parse_from_str(hms, "%H%M%S") else {
        return fallback();
    };
    let ms: i64 = millis.parse().unwrap_or(0);
    let naive = NaiveDateTime::new(date, time) + ChronoDuration::milliseconds(ms);
    let started = Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|dt| dt.with_timezone(&Utc));
    (clean_text(order, 64), started)
}

#[allow(clippy::too_many_arguments)]
fn record_message(
    rel_path: &str,
    sha256: &str,
    created_at: &str,
    ended_at: &str,
    order: &str,
    operator: &str,
    station: &str,
    width: u32,
    height: u32,
    fps: u32,
    duration_ms: u64,
    bytes: u64,
) -> String {
    format!(
        "pcam-record-v1\n{rel_path}\n{}\n{created_at}\n{ended_at}\n{order}\n{operator}\n{station}\n{width}x{height}@{fps}\n{duration_ms}\n{bytes}",
        sha256.trim().to_ascii_lowercase()
    )
}

fn new_video_message(v: &NewVideo) -> String {
    record_message(
        &v.rel_path,
        &v.sha256,
        &v.created_at,
        &v.ended_at,
        &v.order,
        &v.operator,
        &v.station,
        v.width,
        v.height,
        v.fps,
        v.duration_ms,
        v.bytes,
    )
}

fn video_record_message(r: &VideoRecord) -> String {
    record_message(
        &r.rel_path,
        &r.sha256,
        &r.created_at,
        &r.ended_at,
        &r.order,
        &r.operator,
        &r.station,
        r.width,
        r.height,
        r.fps,
        r.duration_ms,
        r.bytes,
    )
}

fn audit_message(
    prev_mac: &str,
    ts: &str,
    action: &str,
    video_id: &str,
    rel_path: &str,
    detail: &str,
) -> String {
    format!("pcam-audit-v1\n{prev_mac}\n{ts}\n{action}\n{video_id}\n{rel_path}\n{detail}")
}

fn map_video_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<VideoRecord> {
    let rel_path: String = row.get(9)?;
    Ok(VideoRecord {
        id: row.get(0)?,
        order: row.get(1)?,
        operator: row.get(2)?,
        station: row.get(3)?,
        width: row.get(4)?,
        height: row.get(5)?,
        fps: row.get(6)?,
        duration_ms: row.get::<_, i64>(7)?.max(0) as u64,
        bytes: row.get::<_, i64>(8)?.max(0) as u64,
        file: format!("videos/{rel_path}"),
        rel_path,
        base_dir: row.get(10)?,
        created_at: row.get(11)?,
        pinned: row.get::<_, i64>(12)? != 0,
        sha256: row.get(13)?,
        ended_at: row.get(14)?,
        record_mac: row.get(15)?,
    })
}

fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| e.to_string())?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(names)
}

fn ensure_column(conn: &Connection, table: &str, column: &str, decl: &str) -> Result<(), String> {
    if table_columns(conn, table)?.iter().any(|c| c == column) {
        return Ok(());
    }
    conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"), [])
        .map_err(|e| format!("อัปเกรดโครงสร้างฐานข้อมูลไม่สำเร็จ ({column}): {e}"))?;
    Ok(())
}

fn append_audit(
    conn: &Connection,
    signer: &RecordSigner,
    action: &str,
    video_id: Option<i64>,
    rel_path: &str,
    detail: &str,
) -> Result<(), String> {
    let prev_mac: String = conn
        .query_row(
            "SELECT entry_mac FROM audit_log ORDER BY id DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let ts = Utc::now().to_rfc3339();
    let clean_detail = clean_text(detail, MAX_AUDIT_DETAIL_CHARS);
    let clean_rel = clean_text(rel_path, 512);
    let video_id_str = video_id.map(|v| v.to_string()).unwrap_or_default();
    let mac = signer.sign(&audit_message(
        &prev_mac,
        &ts,
        action,
        &video_id_str,
        &clean_rel,
        &clean_detail,
    ));
    conn.execute(
        "INSERT INTO audit_log (ts, action, video_id, rel_path, detail, prev_mac, entry_mac)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![ts, action, video_id, clean_rel, clean_detail, prev_mac, mac],
    )
    .map_err(|e| format!("บันทึก audit log ไม่สำเร็จ: {e}"))?;
    Ok(())
}

fn collect_clip_files(base: &Path, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let is_recovered = depth == 0 && name.eq_ignore_ascii_case(RECOVERED_DIR_NAME);
            if depth < RECONCILE_MAX_DEPTH && !is_recovered {
                collect_clip_files(base, &path, depth + 1, out);
            }
            continue;
        }
        let is_mp4 = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("mp4"))
            .unwrap_or(false);
        // Both the 2-level CCTV layout (YYYY-MM_Month/YYYY-MM-DD/*.mp4) and legacy
        // 3-level layout (YYYY/MM/DD/*.mp4) are clips written by this app.
        if meta.is_file()
            && is_mp4
            && (2..=RECONCILE_MAX_DEPTH).contains(&depth)
            && path.starts_with(base)
        {
            out.push(path);
        }
    }
}

impl Database {
    pub fn open(db_path: &Path, signer: RecordSigner) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("สร้างโฟลเดอร์ฐานข้อมูลไม่สำเร็จ: {e}"))?;
        }
        let conn = Connection::open(db_path).map_err(|e| format!("เปิดฐานข้อมูลไม่สำเร็จ: {e}"))?;
        let db = Self {
            conn: Mutex::new(conn),
            signer,
        };
        db.init_schema()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let db = Self {
            conn: Mutex::new(conn),
            signer: RecordSigner::from_key([7u8; 32]),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS videos (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 order_code TEXT NOT NULL,
                 operator TEXT NOT NULL DEFAULT '',
                 station TEXT NOT NULL DEFAULT '',
                 width INTEGER NOT NULL DEFAULT 0,
                 height INTEGER NOT NULL DEFAULT 0,
                 fps INTEGER NOT NULL DEFAULT 0,
                 duration_ms INTEGER NOT NULL DEFAULT 0,
                 bytes INTEGER NOT NULL DEFAULT 0,
                 rel_path TEXT NOT NULL UNIQUE,
                 base_dir TEXT NOT NULL DEFAULT '',
                 created_at TEXT NOT NULL,
                 pinned INTEGER NOT NULL DEFAULT 0,
                 sha256 TEXT NOT NULL DEFAULT ''
             );",
        )
        .map_err(|e| format!("สร้างตารางฐานข้อมูลไม่สำเร็จ: {e}"))?;

        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|e| format!("อ่านเวอร์ชันฐานข้อมูลไม่สำเร็จ: {e}"))?;
        if version > SCHEMA_VERSION {
            return Err(format!(
                "ฐานข้อมูลถูกสร้างโดย Packing Cam เวอร์ชันใหม่กว่า (schema {version}) กรุณาอัปเดตโปรแกรม"
            ));
        }

        // v1: base_dir + sha256 (added by earlier releases with ad-hoc ALTERs)
        ensure_column(&conn, "videos", "base_dir", "TEXT NOT NULL DEFAULT ''")?;
        ensure_column(&conn, "videos", "sha256", "TEXT NOT NULL DEFAULT ''")?;
        // v2: explicit stop time, record signature, audit log
        ensure_column(&conn, "videos", "ended_at", "TEXT NOT NULL DEFAULT ''")?;
        ensure_column(&conn, "videos", "record_mac", "TEXT NOT NULL DEFAULT ''")?;
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_videos_order ON videos(order_code);
             CREATE INDEX IF NOT EXISTS idx_videos_created ON videos(created_at DESC);
             CREATE TABLE IF NOT EXISTS audit_log (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 ts TEXT NOT NULL,
                 action TEXT NOT NULL,
                 video_id INTEGER,
                 rel_path TEXT NOT NULL DEFAULT '',
                 detail TEXT NOT NULL DEFAULT '',
                 prev_mac TEXT NOT NULL DEFAULT '',
                 entry_mac TEXT NOT NULL
             );",
        )
        .map_err(|e| format!("สร้างตาราง audit log ไม่สำเร็จ: {e}"))?;

        if version < SCHEMA_VERSION {
            conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))
                .map_err(|e| format!("บันทึกเวอร์ชันฐานข้อมูลไม่สำเร็จ: {e}"))?;
        }
        Ok(())
    }

    /// Inserts (or, if the same `rel_path` was already reconciled, completes) a clip
    /// record, signs it, and appends a `record` audit entry in one transaction.
    pub fn insert_video(&self, video: &NewVideo) -> Result<VideoRecord, String> {
        let mut conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let mac = self.signer.sign(&new_video_message(video));
        tx.execute(
            "INSERT INTO videos (order_code, operator, station, width, height, fps, duration_ms, bytes, rel_path, base_dir, created_at, pinned, sha256, ended_at, record_mac)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, ?12, ?13, ?14)
             ON CONFLICT(rel_path) DO UPDATE SET
                 order_code = excluded.order_code,
                 operator = excluded.operator,
                 station = excluded.station,
                 width = excluded.width,
                 height = excluded.height,
                 fps = excluded.fps,
                 duration_ms = excluded.duration_ms,
                 bytes = excluded.bytes,
                 base_dir = excluded.base_dir,
                 created_at = excluded.created_at,
                 sha256 = excluded.sha256,
                 ended_at = excluded.ended_at,
                 record_mac = excluded.record_mac",
            params![
                video.order,
                video.operator,
                video.station,
                video.width,
                video.height,
                video.fps,
                video.duration_ms as i64,
                video.bytes as i64,
                video.rel_path,
                video.base_dir,
                video.created_at,
                video.sha256,
                video.ended_at,
                mac,
            ],
        )
        .map_err(|e| format!("บันทึก metadata วิดีโอไม่สำเร็จ: {e}"))?;

        let record = tx
            .query_row(
                &format!("SELECT {VIDEO_COLUMNS} FROM videos WHERE rel_path = ?1"),
                params![video.rel_path],
                map_video_row,
            )
            .map_err(|e| format!("อ่าน metadata วิดีโอที่บันทึกไม่สำเร็จ: {e}"))?;
        append_audit(
            &tx,
            &self.signer,
            "record",
            Some(record.id),
            &record.rel_path,
            &format!("order={} sha256={}", record.order, record.sha256),
        )?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(record)
    }

    /// Inserts a record only when `rel_path` is not tracked yet. Returns `true` when a
    /// row was added.
    fn insert_if_absent(&self, video: &NewVideo, action: &str, detail: &str) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let mac = self.signer.sign(&new_video_message(video));
        let changed = tx
            .execute(
                "INSERT OR IGNORE INTO videos (order_code, operator, station, width, height, fps, duration_ms, bytes, rel_path, base_dir, created_at, pinned, sha256, ended_at, record_mac)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, ?12, ?13, ?14)",
                params![
                    video.order,
                    video.operator,
                    video.station,
                    video.width,
                    video.height,
                    video.fps,
                    video.duration_ms as i64,
                    video.bytes as i64,
                    video.rel_path,
                    video.base_dir,
                    video.created_at,
                    video.sha256,
                    video.ended_at,
                    mac,
                ],
            )
            .map_err(|e| e.to_string())?;
        if changed > 0 {
            let id = tx.last_insert_rowid();
            append_audit(&tx, &self.signer, action, Some(id), &video.rel_path, detail)?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    pub fn has_rel_path(&self, rel_path: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        conn.query_row(
            "SELECT 1 FROM videos WHERE rel_path = ?1 LIMIT 1",
            params![rel_path],
            |_| Ok(()),
        )
        .optional()
        .map(|found| found.is_some())
        .map_err(|e| e.to_string())
    }

    pub fn list_videos(
        &self,
        query: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<VideoRecord>, String> {
        self.query_videos(&VideoQuery {
            search: query.to_string(),
            limit,
            offset,
            ..VideoQuery::default()
        })
    }

    pub fn query_videos(&self, q: &VideoQuery) -> Result<Vec<VideoRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let trimmed = q.search.trim().to_lowercase();
        let capped = q.limit.clamp(1, 200) as i64;
        let capped_offset = q.offset.min(100_000) as i64;

        let mut clauses: Vec<String> = Vec::new();
        let mut args: Vec<SqlValue> = Vec::new();

        if !trimmed.is_empty() {
            let like = format!("%{}%", escape_like_pattern(&trimmed));
            clauses.push(
                "(LOWER(order_code) LIKE ? ESCAPE '\\' OR LOWER(operator) LIKE ? ESCAPE '\\' OR LOWER(station) LIKE ? ESCAPE '\\')"
                    .to_string(),
            );
            args.push(SqlValue::Text(like.clone()));
            args.push(SqlValue::Text(like.clone()));
            args.push(SqlValue::Text(like));
        }
        if let Some(ref raw_from) = q.date_from {
            if let Some(utc_from) = parse_date_bound_utc(raw_from, false) {
                clauses.push("created_at >= ?".to_string());
                args.push(SqlValue::Text(utc_from));
            }
        }
        if let Some(ref raw_to) = q.date_to {
            if let Some(utc_to) = parse_date_bound_utc(raw_to, true) {
                clauses.push("created_at < ?".to_string());
                args.push(SqlValue::Text(utc_to));
            }
        }

        let use_cursor = q
            .before_created_at
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
            && q.before_id.is_some();

        if use_cursor {
            let ts = q.before_created_at.as_deref().unwrap().trim().to_string();
            let id = q.before_id.unwrap();
            clauses.push("(created_at < ? OR (created_at = ? AND id < ?))".to_string());
            args.push(SqlValue::Text(ts.clone()));
            args.push(SqlValue::Text(ts));
            args.push(SqlValue::Integer(id));
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };

        let sql = if use_cursor {
            args.push(SqlValue::Integer(capped));
            format!(
                "SELECT {VIDEO_COLUMNS} FROM videos {where_sql} ORDER BY created_at DESC, id DESC LIMIT ?"
            )
        } else {
            args.push(SqlValue::Integer(capped));
            args.push(SqlValue::Integer(capped_offset));
            format!(
                "SELECT {VIDEO_COLUMNS} FROM videos {where_sql} ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?"
            )
        };

        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params_from_iter(args), map_video_row)
            .map_err(|e| e.to_string())?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row.map_err(|e| e.to_string())?);
        }
        Ok(records)
    }

    pub fn video_calendar(&self) -> Result<VideoCalendarDto, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare("SELECT created_at, bytes FROM videos")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?.max(0) as u64))
            })
            .map_err(|e| e.to_string())?;

        let mut month_map: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        let mut day_map: BTreeMap<String, (u64, u64)> = BTreeMap::new();

        for row in rows {
            let (created_at, bytes) = row.map_err(|e| e.to_string())?;
            let Ok(dt) = DateTime::parse_from_rfc3339(created_at.trim()) else {
                continue;
            };
            let local = dt.with_timezone(&Local);
            let month_key = local.format("%Y-%m").to_string();
            let day_key = local.format("%Y-%m-%d").to_string();

            let m = month_map.entry(month_key).or_insert((0, 0));
            m.0 = m.0.saturating_add(1);
            m.1 = m.1.saturating_add(bytes);

            let d = day_map.entry(day_key).or_insert((0, 0));
            d.0 = d.0.saturating_add(1);
            d.1 = d.1.saturating_add(bytes);
        }

        let months = month_map
            .into_iter()
            .rev()
            .map(|(month, (count, bytes))| VideoMonthSummary {
                month,
                count,
                bytes,
            })
            .collect();
        let days = day_map
            .into_iter()
            .rev()
            .map(|(date, (count, bytes))| {
                let month = date.get(0..7).unwrap_or("").to_string();
                VideoDaySummary {
                    date,
                    month,
                    count,
                    bytes,
                }
            })
            .collect();

        Ok(VideoCalendarDto { months, days })
    }

    pub fn find_video_record(&self, rel_path: &str) -> Option<VideoRecord> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            &format!("SELECT {VIDEO_COLUMNS} FROM videos WHERE rel_path = ?1 LIMIT 1"),
            params![rel_path],
            map_video_row,
        )
        .ok()
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let rel_path: Option<String> = tx
            .query_row(
                "SELECT rel_path FROM videos WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(rel_path) = rel_path else {
            return Err("ไม่พบข้อมูลคลิปในฐานข้อมูล".to_string());
        };
        tx.execute(
            "UPDATE videos SET pinned = ?1 WHERE id = ?2",
            params![if pinned { 1 } else { 0 }, id],
        )
        .map_err(|e| format!("อัปเดตสถานะปักหมุดไม่สำเร็จ: {e}"))?;
        append_audit(
            &tx,
            &self.signer,
            if pinned { "pin" } else { "unpin" },
            Some(id),
            &rel_path,
            "",
        )?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    #[cfg(test)]
    pub fn force_unpin_for_test(&self, id: i64) {
        let conn = self.conn.lock().unwrap();
        conn.execute("UPDATE videos SET pinned = 0 WHERE id = ?1", params![id])
            .unwrap();
    }

    pub fn is_effectively_pinned_in_audit(&self, video_id: i64) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        is_pinned_in_audit_tx(&conn, video_id)
    }

    pub fn list_expired_unpinned(&self, cutoff_iso: &str) -> Result<Vec<ExpiredVideo>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, base_dir, rel_path FROM videos WHERE pinned = 0 AND created_at < ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![cutoff_iso], |row| {
                Ok(ExpiredVideo {
                    id: row.get(0)?,
                    base_dir: row.get(1)?,
                    rel_path: row.get(2)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn list_oldest_unpinned(&self, limit: usize) -> Result<Vec<ExpiredVideo>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let capped = limit.clamp(1, 200) as i64;
        let mut stmt = conn
            .prepare(
                "SELECT id, base_dir, rel_path FROM videos
                 WHERE pinned = 0
                 ORDER BY created_at ASC, id ASC
                 LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![capped], |row| {
                Ok(ExpiredVideo {
                    id: row.get(0)?,
                    base_dir: row.get(1)?,
                    rel_path: row.get(2)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn distinct_base_dirs(&self) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare("SELECT DISTINCT base_dir FROM videos WHERE base_dir != ''")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    /// Removes a clip row after its file is gone. Pinned rows (including those pinned in
    /// the audit log even if the row was altered outside the app) are never removed.
    pub fn delete_video_row(&self, id: i64, action: &str, detail: &str) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        if is_pinned_in_audit_tx(&tx, id)? {
            tracing::warn!("refusing to delete video id={id}: audit log marks it as pinned");
            return Ok(false);
        }
        let rel_path: Option<String> = tx
            .query_row(
                "SELECT rel_path FROM videos WHERE id = ?1 AND pinned = 0",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(rel_path) = rel_path else {
            return Ok(false);
        };
        tx.execute("DELETE FROM videos WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        append_audit(&tx, &self.signer, action, Some(id), &rel_path, detail)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(true)
    }

    /// Appends a free-form audit entry (for example an export).
    pub fn log_event(
        &self,
        action: &str,
        video_id: Option<i64>,
        rel_path: &str,
        detail: &str,
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        append_audit(&tx, &self.signer, action, video_id, rel_path, detail)?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn record_signature(&self, record: &VideoRecord) -> RecordSignature {
        if record.record_mac.trim().is_empty() {
            return RecordSignature::Unsigned;
        }
        match self
            .signer
            .check(&video_record_message(record), &record.record_mac)
        {
            MacCheck::Valid => RecordSignature::Valid,
            MacCheck::Invalid => RecordSignature::Invalid,
            MacCheck::OtherKey => RecordSignature::Unverifiable,
        }
    }

    /// Walks the audit log in order and checks both the hash chain and each entry's MAC.
    /// Truncating entries from the end cannot be detected locally.
    pub fn verify_audit_chain(&self) -> Result<AuditStatus, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, ts, action, video_id, rel_path, detail, prev_mac, entry_mac
                 FROM audit_log ORDER BY id ASC",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        let mut expected_prev = String::new();
        let mut entries = 0u64;
        let mut unverifiable_entries = 0u64;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            entries += 1;
            let id: i64 = row.get(0).map_err(|e| e.to_string())?;
            let ts: String = row.get(1).map_err(|e| e.to_string())?;
            let action: String = row.get(2).map_err(|e| e.to_string())?;
            let video_id: Option<i64> = row.get(3).map_err(|e| e.to_string())?;
            let rel_path: String = row.get(4).map_err(|e| e.to_string())?;
            let detail: String = row.get(5).map_err(|e| e.to_string())?;
            let prev_mac: String = row.get(6).map_err(|e| e.to_string())?;
            let entry_mac: String = row.get(7).map_err(|e| e.to_string())?;
            let msg = audit_message(
                &prev_mac,
                &ts,
                &action,
                &video_id.map(|v| v.to_string()).unwrap_or_default(),
                &rel_path,
                &detail,
            );
            let mac_check = self.signer.check(&msg, &entry_mac);
            if prev_mac != expected_prev || mac_check == MacCheck::Invalid {
                return Ok(AuditStatus {
                    entries,
                    valid: false,
                    first_invalid_id: Some(id),
                    unverifiable_entries,
                });
            }
            if mac_check == MacCheck::OtherKey {
                unverifiable_entries += 1;
            }
            expected_prev = entry_mac;
        }
        Ok(AuditStatus {
            entries,
            valid: true,
            first_invalid_id: None,
            unverifiable_entries,
        })
    }

    pub fn import_legacy_sidecars(&self, videos_dir: &Path) -> Result<usize, String> {
        let Ok(canon_base) = fs::canonicalize(videos_dir) else {
            return Ok(0);
        };
        let entries = match fs::read_dir(&canon_base) {
            Ok(entries) => entries,
            Err(_) => return Ok(0),
        };
        let base_dir_str = videos_dir.to_string_lossy().to_string();
        let mut imported = 0usize;
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(json_meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if json_meta.file_type().is_symlink()
                || !json_meta.is_file()
                || json_meta.len() > MAX_SIDECAR_BYTES
            {
                continue;
            }
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(meta) = serde_json::from_str::<LegacySidecar>(&raw) else {
                continue;
            };

            let rel_candidate = meta
                .file
                .strip_prefix("videos/")
                .or_else(|| meta.file.strip_prefix("videos\\"))
                .unwrap_or(&meta.file);
            let Some(clean_rel) = sanitize_rel_video_path(rel_candidate) else {
                continue;
            };
            let clean_rel_str = clean_rel.to_string_lossy().replace('\\', "/");
            // Skip already-imported clips before hashing so startup stays fast.
            if self.has_rel_path(&clean_rel_str)? {
                continue;
            }

            let target = canon_base.join(&clean_rel);
            let Ok(target_meta) = fs::symlink_metadata(&target) else {
                continue;
            };
            if target_meta.file_type().is_symlink() || !target_meta.is_file() {
                continue;
            }
            let Ok(canon_file) = fs::canonicalize(&target) else {
                continue;
            };
            if !canon_file.starts_with(&canon_base) {
                continue;
            }

            let order_clean = clean_text(&meta.order, 64);
            if order_clean.is_empty() {
                continue;
            }

            let Ok(computed_sha256) = compute_file_sha256(&canon_file) else {
                continue;
            };
            let normalized_created_at = normalize_sidecar_created_at(&meta.created_at, &target_meta);
            let actual_bytes = if meta.bytes > 0 {
                meta.bytes
            } else {
                target_meta.len()
            };

            let added = self.insert_if_absent(
                &NewVideo {
                    order: order_clean,
                    operator: clean_text(&meta.operator, 80),
                    station: clean_text(&meta.station, 80),
                    width: meta.width,
                    height: meta.height,
                    fps: meta.fps,
                    duration_ms: meta.duration_ms,
                    bytes: actual_bytes,
                    rel_path: clean_rel_str,
                    base_dir: base_dir_str.clone(),
                    created_at: normalized_created_at,
                    ended_at: String::new(),
                    sha256: computed_sha256,
                },
                "legacy_import",
                "นำเข้าจาก sidecar JSON รุ่นเก่า",
            )?;
            if added {
                imported += 1;
            }
        }
        Ok(imported)
    }

    /// Imports finished clips (`YYYY/MM/DD/*.mp4`) that exist on disk but have no row,
    /// e.g. when the app exited between writing the file and saving its metadata.
    pub fn reconcile_untracked_videos(&self, videos_dir: &Path) -> Result<usize, String> {
        let Ok(canon_base) = fs::canonicalize(videos_dir) else {
            return Ok(0);
        };
        let base_dir_str = videos_dir.to_string_lossy().to_string();
        let mut candidates = Vec::new();
        collect_clip_files(&canon_base, &canon_base, 0, &mut candidates);

        let now = SystemTime::now();
        let mut imported = 0usize;
        for path in candidates {
            let Ok(rel) = path.strip_prefix(&canon_base) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let Some(clean_rel) = sanitize_rel_video_path(&rel_str) else {
                continue;
            };
            let clean_rel_str = clean_rel.to_string_lossy().replace('\\', "/");
            if self.has_rel_path(&clean_rel_str)? {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let modified = meta.modified().ok();
            let too_fresh = modified
                .map(|m| {
                    now.duration_since(m)
                        .map(|age| age < RECONCILE_MIN_AGE)
                        .unwrap_or(true)
                })
                .unwrap_or(false);
            if too_fresh {
                continue;
            }
            let Ok(sha256) = compute_file_sha256(&path) else {
                continue;
            };
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("order");
            let (order, started) = parse_clip_file_stem(stem);
            let ended = modified.map(DateTime::<Utc>::from);
            let duration_ms = match (started, ended) {
                (Some(s), Some(e)) if e > s => (e - s).num_milliseconds().max(0) as u64,
                _ => 0,
            };
            let created_at = started
                .or(ended)
                .unwrap_or_else(Utc::now)
                .to_rfc3339();
            let added = self.insert_if_absent(
                &NewVideo {
                    order: if order.is_empty() { "order".to_string() } else { order },
                    operator: String::new(),
                    station: String::new(),
                    width: 0,
                    height: 0,
                    fps: 0,
                    duration_ms,
                    bytes: meta.len(),
                    rel_path: clean_rel_str,
                    base_dir: base_dir_str.clone(),
                    created_at,
                    ended_at: ended.map(|e| e.to_rfc3339()).unwrap_or_default(),
                    sha256,
                },
                "reconcile_import",
                "พบไฟล์คลิปที่ไม่มีในฐานข้อมูล (นำเข้าอัตโนมัติ)",
            )?;
            if added {
                imported += 1;
            }
        }
        Ok(imported)
    }
}

/// Returns the directory a stored record points at, accepting legacy rows that saved a
/// `\\?\C:\...` canonical path.
pub fn record_base_dir(record_base: &str, fallback: &Path) -> PathBuf {
    if record_base.trim().is_empty() {
        fallback.to_path_buf()
    } else {
        normalize_stored_base_dir(record_base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(order: &str, rel: &str, base: &str, created: &str, sha: &str) -> NewVideo {
        NewVideo {
            order: order.to_string(),
            operator: "Ann".to_string(),
            station: "PACK-01".to_string(),
            width: 1920,
            height: 1080,
            fps: 30,
            duration_ms: 5000,
            bytes: 1024,
            rel_path: rel.to_string(),
            base_dir: base.to_string(),
            created_at: created.to_string(),
            ended_at: created.to_string(),
            sha256: sha.to_string(),
        }
    }

    #[test]
    fn insert_list_pin_and_expire_videos() {
        let db = Database::open_in_memory().unwrap();
        let old = db
            .insert_video(&sample(
                "ORD-OLD",
                "2026/01/01/ORD-OLD.mp4",
                "D:\\VideosA",
                "2026-01-01T00:00:00Z",
                "abc123",
            ))
            .unwrap();
        let pinned = db
            .insert_video(&sample(
                "ORD_PIN",
                "2026/01/02/ORD-PIN.mp4",
                "E:\\VideosB",
                "2026-01-02T00:00:00Z",
                "def456",
            ))
            .unwrap();

        db.set_pinned(pinned.id, true).unwrap();
        assert_eq!(
            db.find_video_record("2026/01/02/ORD-PIN.mp4")
                .map(|r| (r.sha256, r.base_dir)),
            Some(("def456".to_string(), "E:\\VideosB".to_string()))
        );

        let search = db.list_videos("pin", 10, 0).unwrap();
        assert_eq!(search.len(), 1);
        assert!(search[0].pinned);

        let underscore = db.list_videos("_", 10, 0).unwrap();
        assert_eq!(underscore.len(), 1);
        assert_eq!(underscore[0].order, "ORD_PIN");

        let paged = db.list_videos("", 1, 1).unwrap();
        assert_eq!(paged.len(), 1);
        assert_eq!(paged[0].order, "ORD-OLD");

        let expired = db.list_expired_unpinned("2026-06-01T00:00:00Z").unwrap();
        assert_eq!(
            expired,
            vec![ExpiredVideo {
                id: old.id,
                base_dir: "D:\\VideosA".to_string(),
                rel_path: old.rel_path.clone(),
            }]
        );
        assert!(db.delete_video_row(old.id, "retention_delete", "").unwrap());
        assert!(!db.delete_video_row(pinned.id, "retention_delete", "").unwrap());

        let remaining = db.list_videos("", 10, 0).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].order, "ORD_PIN");

        let audit = db.verify_audit_chain().unwrap();
        // record, record, pin, retention_delete
        assert_eq!(audit.entries, 4);
        assert!(audit.valid);
    }

    #[test]
    fn record_signature_and_audit_chain_detect_tampering() {
        let db = Database::open_in_memory().unwrap();
        let rec = db
            .insert_video(&sample(
                "ORD-SIG",
                "2026/02/01/ORD-SIG.mp4",
                "D:\\Videos",
                "2026-02-01T00:00:00Z",
                "aa11",
            ))
            .unwrap();
        assert_eq!(db.record_signature(&rec), RecordSignature::Valid);

        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "UPDATE videos SET sha256 = 'bb22' WHERE id = ?1",
                params![rec.id],
            )
            .unwrap();
        }
        let tampered = db.find_video_record(&rec.rel_path).unwrap();
        assert_eq!(db.record_signature(&tampered), RecordSignature::Invalid);

        let mut legacy = tampered.clone();
        legacy.record_mac.clear();
        assert_eq!(db.record_signature(&legacy), RecordSignature::Unsigned);

        db.set_pinned(rec.id, true).unwrap();
        db.set_pinned(rec.id, false).unwrap();
        assert!(db.verify_audit_chain().unwrap().valid);
        {
            let conn = db.conn.lock().unwrap();
            conn.execute("DELETE FROM audit_log WHERE action = 'pin'", [])
                .unwrap();
        }
        let status = db.verify_audit_chain().unwrap();
        assert!(!status.valid);
        assert!(status.first_invalid_id.is_some());
    }

    #[test]
    fn parse_clip_file_stem_recovers_order_and_start_time() {
        let (order, started) = parse_clip_file_stem("ORD-123-20261127-150405-007-a1b2c3d4");
        assert_eq!(order, "ORD-123");
        let local = started.unwrap().with_timezone(&Local);
        assert_eq!(local.format("%Y%m%d-%H%M%S").to_string(), "20261127-150405");

        let (fallback, none) = parse_clip_file_stem("random-name");
        assert_eq!(fallback, "random-name");
        assert!(none.is_none());
    }

    #[test]
    fn reconcile_imports_untracked_clips_only_from_date_folders() {
        let root = std::env::temp_dir().join(format!("packing-cam-recon-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let day = root.join("2026").join("11").join("27");
        let cctv_day = root.join("2026-12_December").join("2026-12-01");
        fs::create_dir_all(&day).unwrap();
        fs::create_dir_all(&cctv_day).unwrap();
        fs::create_dir_all(root.join(RECOVERED_DIR_NAME)).unwrap();
        fs::write(day.join("ORD-9-20261127-150405-007-a1b2c3d4.mp4"), b"abc").unwrap();
        fs::write(
            cctv_day.join("ORD-10-20261201-130000-001-b2c3d4e5.mp4"),
            b"abc",
        )
        .unwrap();
        fs::write(day.join(".pcam-ORD-9.tmp.mp4"), b"tmp").unwrap();
        fs::write(root.join(RECOVERED_DIR_NAME).join("x.mp4"), b"x").unwrap();
        fs::write(root.join("top-level.mp4"), b"x").unwrap();

        let db = Database::open_in_memory().unwrap();
        // Fresh files are skipped to avoid racing a clip that is being finalized.
        assert_eq!(db.reconcile_untracked_videos(&root).unwrap(), 0);

        let old = SystemTime::now() - Duration::from_secs(3600);
        let clip = day.join("ORD-9-20261127-150405-007-a1b2c3d4.mp4");
        let clip2 = cctv_day.join("ORD-10-20261201-130000-001-b2c3d4e5.mp4");
        for path in [&clip, &clip2] {
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        assert_eq!(db.reconcile_untracked_videos(&root).unwrap(), 2);
        assert_eq!(db.reconcile_untracked_videos(&root).unwrap(), 0);

        let rows = db.list_videos("", 10, 0).unwrap();
        assert_eq!(rows.len(), 2);
        let rels: Vec<&str> = rows.iter().map(|r| r.rel_path.as_str()).collect();
        assert!(rels.contains(&"2026/11/27/ORD-9-20261127-150405-007-a1b2c3d4.mp4"));
        assert!(rels.contains(&"2026-12_December/2026-12-01/ORD-10-20261201-130000-001-b2c3d4e5.mp4"));
        assert_eq!(
            rows[0].sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(db.record_signature(&rows[0]), RecordSignature::Valid);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn video_calendar_aggregates_months_and_days_newest_first() {
        let db = Database::open_in_memory().unwrap();
        let d1 = Local
            .with_ymd_and_hms(2026, 11, 20, 10, 0, 0)
            .unwrap()
            .with_timezone(&Utc)
            .to_rfc3339();
        let d2 = Local
            .with_ymd_and_hms(2026, 12, 1, 9, 0, 0)
            .unwrap()
            .with_timezone(&Utc)
            .to_rfc3339();
        let d3 = Local
            .with_ymd_and_hms(2026, 12, 1, 14, 0, 0)
            .unwrap()
            .with_timezone(&Utc)
            .to_rfc3339();

        db.insert_video(&sample(
            "ORD-1",
            "2026-11_November/2026-11-20/1.mp4",
            "D:\\V",
            &d1,
            "a1",
        ))
        .unwrap();
        db.insert_video(&sample(
            "ORD-2",
            "2026-12_December/2026-12-01/2.mp4",
            "D:\\V",
            &d2,
            "a2",
        ))
        .unwrap();
        db.insert_video(&sample(
            "ORD-3",
            "2026-12_December/2026-12-01/3.mp4",
            "D:\\V",
            &d3,
            "a3",
        ))
        .unwrap();

        let cal = db.video_calendar().unwrap();
        assert_eq!(cal.months.len(), 2);
        assert_eq!(cal.months[0].month, "2026-12");
        assert_eq!(cal.months[0].count, 2);
        assert_eq!(cal.months[0].bytes, 2048);
        assert_eq!(cal.months[1].month, "2026-11");
        assert_eq!(cal.months[1].count, 1);

        assert_eq!(cal.days.len(), 2);
        assert_eq!(cal.days[0].date, "2026-12-01");
        assert_eq!(cal.days[0].month, "2026-12");
        assert_eq!(cal.days[0].count, 2);
        assert_eq!(cal.days[1].date, "2026-11-20");
    }

    #[test]
    fn import_legacy_sidecars_validates_timestamp_hash_size_and_traversal() {
        let root = std::env::temp_dir().join(format!("packing-cam-db-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let videos_dir = root.join("videos");
        let outside_dir = root.join("outside");
        fs::create_dir_all(&videos_dir).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();

        let secret_mp4 = outside_dir.join("secret.mp4");
        fs::write(&secret_mp4, b"secret").unwrap();

        let valid_mp4 = videos_dir.join("ok.mp4");
        fs::write(&valid_mp4, b"abc").unwrap();

        let oversized_mp4 = videos_dir.join("bigjson.mp4");
        fs::write(&oversized_mp4, b"abc").unwrap();

        fs::write(
            videos_dir.join("traversal.json"),
            r#"{"order":"EVIL","file":"../outside/secret.mp4","created_at":"2026-01-01T00:00:00Z"}"#,
        )
        .unwrap();
        fs::write(
            videos_dir.join("unc.json"),
            r#"{"order":"EVIL2","file":"\\\\server\\share\\x.mp4","created_at":"2026-01-01T00:00:00Z"}"#,
        )
        .unwrap();
        let big_pad = "x".repeat(70_000);
        fs::write(
            videos_dir.join("oversized.json"),
            format!(r#"{{"order":"BIG","operator":"{big_pad}","file":"bigjson.mp4"}}"#),
        )
        .unwrap();
        fs::write(
            videos_dir.join("valid.json"),
            r#"{"order":"ORD-OK","file":"ok.mp4","created_at":"not-a-date","sha256":"0000fake"}"#,
        )
        .unwrap();

        let db = Database::open_in_memory().unwrap();
        let count = db.import_legacy_sidecars(&videos_dir).unwrap();
        assert_eq!(count, 1);
        assert_eq!(db.import_legacy_sidecars(&videos_dir).unwrap(), 0);

        let rows = db.list_videos("", 10, 0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].order, "ORD-OK");
        assert_eq!(rows[0].rel_path, "ok.mp4");
        assert_eq!(rows[0].base_dir, videos_dir.to_string_lossy());
        assert_eq!(
            rows[0].sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(DateTime::parse_from_rfc3339(&rows[0].created_at).is_ok());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn schema_migration_adds_columns_to_v0_database() {
        let path = std::env::temp_dir().join(format!("packing-cam-mig-{}.db", std::process::id()));
        let _ = fs::remove_file(&path);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE videos (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     order_code TEXT NOT NULL,
                     operator TEXT NOT NULL DEFAULT '',
                     station TEXT NOT NULL DEFAULT '',
                     width INTEGER NOT NULL DEFAULT 0,
                     height INTEGER NOT NULL DEFAULT 0,
                     fps INTEGER NOT NULL DEFAULT 0,
                     duration_ms INTEGER NOT NULL DEFAULT 0,
                     bytes INTEGER NOT NULL DEFAULT 0,
                     rel_path TEXT NOT NULL UNIQUE,
                     created_at TEXT NOT NULL,
                     pinned INTEGER NOT NULL DEFAULT 0
                 );
                 INSERT INTO videos (order_code, rel_path, created_at) VALUES ('OLD', 'a.mp4', '2026-01-01T00:00:00Z');",
            )
            .unwrap();
        }
        let db = Database::open(&path, RecordSigner::from_key([1u8; 32])).unwrap();
        let rows = db.list_videos("", 10, 0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(db.record_signature(&rows[0]), RecordSignature::Unsigned);
        let version: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        drop(db);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_extension("db-wal"));
        let _ = fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn query_videos_supports_operator_station_dates_and_cursor_paging() {
        let db = Database::open_in_memory().unwrap();
        let mut first = sample(
            "ORD-1",
            "2026/01/01/1.mp4",
            "D:\\V",
            "2026-01-01T10:00:00Z",
            "a1",
        );
        first.operator = "Somchai".to_string();
        first.station = "PACK-09".to_string();
        let r1 = db.insert_video(&first).unwrap();

        let r2 = db
            .insert_video(&sample(
                "ORD-2",
                "2026/01/02/2.mp4",
                "D:\\V",
                "2026-01-02T10:00:00Z",
                "a2",
            ))
            .unwrap();
        let r3 = db
            .insert_video(&sample(
                "ORD-3",
                "2026/01/03/3.mp4",
                "D:\\V",
                "2026-01-03T10:00:00Z",
                "a3",
            ))
            .unwrap();

        let by_op = db
            .query_videos(&VideoQuery {
                search: "somchai".to_string(),
                limit: 10,
                ..VideoQuery::default()
            })
            .unwrap();
        assert_eq!(by_op.len(), 1);
        assert_eq!(by_op[0].id, r1.id);

        let by_station = db
            .query_videos(&VideoQuery {
                search: "pack-09".to_string(),
                limit: 10,
                ..VideoQuery::default()
            })
            .unwrap();
        assert_eq!(by_station.len(), 1);
        assert_eq!(by_station[0].id, r1.id);

        let page1 = db
            .query_videos(&VideoQuery {
                limit: 1,
                ..VideoQuery::default()
            })
            .unwrap();
        assert_eq!(page1.len(), 1);
        assert_eq!(page1[0].id, r3.id);

        // Insert a newer row mid-paging: cursor pagination must not repeat r3.
        let _r4 = db
            .insert_video(&sample(
                "ORD-4",
                "2026/01/04/4.mp4",
                "D:\\V",
                "2026-01-04T10:00:00Z",
                "a4",
            ))
            .unwrap();
        let page2 = db
            .query_videos(&VideoQuery {
                limit: 2,
                before_created_at: Some(page1[0].created_at.clone()),
                before_id: Some(page1[0].id),
                ..VideoQuery::default()
            })
            .unwrap();
        assert_eq!(page2.len(), 2);
        assert_eq!(page2[0].id, r2.id);
        assert_eq!(page2[1].id, r1.id);

        let dated = db
            .query_videos(&VideoQuery {
                date_from: Some("2026-01-02T00:00:00Z".to_string()),
                date_to: Some("2026-01-03T00:00:00Z".to_string()),
                limit: 10,
                ..VideoQuery::default()
            })
            .unwrap();
        assert_eq!(dated.len(), 1);
        assert_eq!(dated[0].id, r2.id);
    }

    #[test]
    fn delete_video_row_blocks_tampered_unpin_via_audit_log() {
        let db = Database::open_in_memory().unwrap();
        let rec = db
            .insert_video(&sample(
                "ORD-TAMPER",
                "2026/01/01/t.mp4",
                "D:\\V",
                "2026-01-01T00:00:00Z",
                "abc",
            ))
            .unwrap();
        db.set_pinned(rec.id, true).unwrap();
        // Simulate external SQLite tampering flipping pinned back to 0.
        db.conn
            .lock()
            .unwrap()
            .execute("UPDATE videos SET pinned = 0 WHERE id = ?1", params![rec.id])
            .unwrap();

        assert!(db.is_effectively_pinned_in_audit(rec.id).unwrap());
        assert!(!db
            .delete_video_row(rec.id, "retention_delete", "test")
            .unwrap());

        db.set_pinned(rec.id, false).unwrap();
        assert!(!db.is_effectively_pinned_in_audit(rec.id).unwrap());
        assert!(db
            .delete_video_row(rec.id, "retention_delete", "test")
            .unwrap());
        assert!(db.verify_audit_chain().unwrap().valid);
    }
}

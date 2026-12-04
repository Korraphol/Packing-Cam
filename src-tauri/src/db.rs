use crate::config::{normalize_stored_base_dir, VideoPathPresence, MONTH_NAMES};
use crate::integrity::{extract_key_id, MacCheck, RecordSigner};
use crate::media_server::sanitize_rel_video_path;
use crate::recorder::compute_file_sha256;
use chrono::{
    DateTime, Datelike, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, NaiveTime,
    TimeZone, Utc,
};
use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

const MAX_SIDECAR_BYTES: u64 = 64 * 1024;
const MAX_RECONCILE_SIDECAR_BYTES: u64 = 16 * 1024;
const SCHEMA_VERSION: i64 = 3;
const META_SIGNING_CUTOFF_ID: &str = "signing_cutoff_id";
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

struct AuditPinRow {
    id: i64,
    ts: String,
    action: String,
    video_id: Option<i64>,
    rel_path: String,
    detail: String,
    prev_mac: String,
    entry_mac: String,
}

fn is_pinned_in_audit_tx(
    conn: &Connection,
    signer: &RecordSigner,
    video_id: i64,
) -> Result<bool, String> {
    let latest: Option<AuditPinRow> = conn
        .query_row(
            "SELECT id, ts, action, video_id, rel_path, detail, prev_mac, entry_mac
             FROM audit_log
             WHERE video_id = ?1 AND action IN ('pin', 'unpin')
             ORDER BY id DESC LIMIT 1",
            params![video_id],
            |row| {
                Ok(AuditPinRow {
                    id: row.get(0)?,
                    ts: row.get(1)?,
                    action: row.get(2)?,
                    video_id: row.get(3)?,
                    rel_path: row.get(4)?,
                    detail: row.get(5)?,
                    prev_mac: row.get(6)?,
                    entry_mac: row.get(7)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;

    let Some(row) = latest else {
        return Ok(false);
    };

    let msg = audit_message(
        &row.prev_mac,
        &row.ts,
        &row.action,
        &row.video_id.map(|v| v.to_string()).unwrap_or_default(),
        &row.rel_path,
        &row.detail,
    );
    match signer.check(&msg, &row.entry_mac) {
        MacCheck::Valid => Ok(row.action == "pin"),
        MacCheck::Invalid | MacCheck::OtherKey => {
            tracing::warn!(
                "audit pin/unpin entry id={} for video_id={} has invalid or untrusted MAC; failing safe as pinned",
                row.id,
                video_id
            );
            Ok(true)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiredVideo {
    pub id: i64,
    pub base_dir: String,
    pub rel_path: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
struct ReconcileSidecar {
    order_code: String,
    #[serde(default)]
    operator: String,
    #[serde(default)]
    station: String,
    #[serde(default)]
    started_at: String,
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
    was_key_missing_on_existing_db: std::sync::atomic::AtomicBool,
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
/// strictly into the sanitized order code and the local start time converted to UTC.
/// Returns `None` if the filename stem does not match Packing Cam's generated format.
pub fn parse_clip_file_stem(stem: &str) -> Option<(String, DateTime<Utc>)> {
    let parts: Vec<&str> = stem.rsplitn(5, '-').collect();
    if parts.len() != 5 {
        return None;
    }
    let (hex8, millis, hms, ymd, order) = (parts[0], parts[1], parts[2], parts[3], parts[4]);
    let all_digits = |s: &str, len: usize| s.len() == len && s.chars().all(|c| c.is_ascii_digit());
    if hex8.len() != 8
        || !hex8.chars().all(|c| c.is_ascii_hexdigit())
        || !all_digits(millis, 3)
        || !all_digits(hms, 6)
        || !all_digits(ymd, 8)
    {
        return None;
    }
    let clean_order = clean_text(order, 64);
    if clean_order.is_empty() {
        return None;
    }
    let date = NaiveDate::parse_from_str(ymd, "%Y%m%d").ok()?;
    let time = NaiveTime::parse_from_str(hms, "%H%M%S").ok()?;
    let ms: i64 = millis.parse().ok()?;
    let naive = NaiveDateTime::new(date, time) + ChronoDuration::milliseconds(ms);
    let started = Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|| Utc.from_utc_datetime(&naive));
    Some((clean_order, started))
}

/// Validates that a clip's relative path matches one of Packing Cam's two strict directory
/// layouts:
/// - New layout (depth 2): `YYYY-MM_<EnglishMonthName>/YYYY-MM-DD/<file>.mp4`
/// - Legacy layout (depth 3): `YYYY/MM/DD/<file>.mp4`
pub fn is_valid_clip_rel_layout(rel: &Path) -> bool {
    let mut parts: Vec<&str> = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(os) => {
                let Some(s) = os.to_str() else {
                    return false;
                };
                parts.push(s);
            }
            _ => return false,
        }
    }

    let all_digits = |s: &str, len: usize| s.len() == len && s.chars().all(|c| c.is_ascii_digit());

    match parts.as_slice() {
        // New layout: YYYY-MM_<EnglishMonthName>/YYYY-MM-DD/<file>
        [month_dir, day_dir, _file] => {
            let Some((ym, month_name)) = month_dir.split_once('_') else {
                return false;
            };
            if ym.len() != 7 || ym.as_bytes()[4] != b'-' {
                return false;
            }
            let year_str = &ym[0..4];
            let month_str = &ym[5..7];
            if !all_digits(year_str, 4) || !all_digits(month_str, 2) {
                return false;
            }
            let Ok(year) = year_str.parse::<i32>() else {
                return false;
            };
            let Ok(month) = month_str.parse::<u32>() else {
                return false;
            };
            if !(1..=12).contains(&month) {
                return false;
            }
            if MONTH_NAMES[(month - 1) as usize] != month_name {
                return false;
            }

            if day_dir.len() != 10
                || day_dir.as_bytes()[4] != b'-'
                || day_dir.as_bytes()[7] != b'-'
            {
                return false;
            }
            let (dy_s, dm_s, dd_s) = (&day_dir[0..4], &day_dir[5..7], &day_dir[8..10]);
            if !all_digits(dy_s, 4) || !all_digits(dm_s, 2) || !all_digits(dd_s, 2) {
                return false;
            }
            let (Ok(dy), Ok(dm), Ok(dd)) = (
                dy_s.parse::<i32>(),
                dm_s.parse::<u32>(),
                dd_s.parse::<u32>(),
            ) else {
                return false;
            };
            if dy != year || dm != month {
                return false;
            }
            NaiveDate::from_ymd_opt(dy, dm, dd).is_some()
        }
        // Legacy layout: YYYY/MM/DD/<file>
        [year_dir, month_dir, day_dir, _file] => {
            if !all_digits(year_dir, 4) || !all_digits(month_dir, 2) || !all_digits(day_dir, 2) {
                return false;
            }
            let (Ok(y), Ok(m), Ok(d)) = (
                year_dir.parse::<i32>(),
                month_dir.parse::<u32>(),
                day_dir.parse::<u32>(),
            ) else {
                return false;
            };
            (1..=12).contains(&m) && (1..=31).contains(&d) && NaiveDate::from_ymd_opt(y, m, d).is_some()
        }
        _ => false,
    }
}

fn app_meta_message(key: &str, value: &str) -> String {
    format!("pcam-meta-v1\n{key}\n{value}")
}

fn key_rotated_detail_matches(detail: &str, old_key_id: &str, new_key_id: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    lower.contains(&format!("from={}", old_key_id.to_ascii_lowercase()))
        && lower.contains(&format!("to={}", new_key_id.to_ascii_lowercase()))
}

fn read_reconcile_sidecar(
    canon_base: &Path,
    mp4_path: &Path,
    stem: &str,
) -> Option<(PathBuf, ReconcileSidecar)> {
    let sidecar_path = mp4_path.with_file_name(format!("{stem}.pcam-meta.json"));
    let meta = match fs::symlink_metadata(&sidecar_path) {
        Ok(m) => m,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::warn!("reconcile sidecar stat failed for {:?}: {err}", sidecar_path);
            return None;
        }
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_RECONCILE_SIDECAR_BYTES {
        tracing::warn!(
            "reconcile ignoring invalid sidecar {:?} (symlink={}, file={}, len={})",
            sidecar_path,
            meta.file_type().is_symlink(),
            meta.is_file(),
            meta.len()
        );
        return None;
    }
    let Ok(canon_sidecar) = fs::canonicalize(&sidecar_path) else {
        return None;
    };
    if !canon_sidecar.starts_with(canon_base) {
        return None;
    }
    let raw = match fs::read_to_string(&canon_sidecar) {
        Ok(s) => s,
        Err(err) => {
            tracing::warn!("reconcile sidecar read failed for {:?}: {err}", sidecar_path);
            return None;
        }
    };
    let parsed = match serde_json::from_str::<ReconcileSidecar>(&raw) {
        Ok(sc) => sc,
        Err(err) => {
            tracing::warn!("reconcile sidecar JSON invalid for {:?}: {err}", sidecar_path);
            return None;
        }
    };
    if clean_text(&parsed.order_code, 64).is_empty() {
        tracing::warn!("reconcile sidecar {:?} has empty order_code", sidecar_path);
        return None;
    }
    Some((sidecar_path, parsed))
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
        if meta.is_file() && is_mp4 && path.starts_with(base) {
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
            was_key_missing_on_existing_db: std::sync::atomic::AtomicBool::new(false),
        };
        db.init_schema()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        Self::open_in_memory_with_signer(RecordSigner::from_key([7u8; 32]))
    }

    #[cfg(test)]
    pub fn open_in_memory_with_signer(signer: RecordSigner) -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let db = Self {
            conn: Mutex::new(conn),
            signer,
            was_key_missing_on_existing_db: std::sync::atomic::AtomicBool::new(false),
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
        // v3: deleting flag (R15 pin race protection) + signed app_meta (R5 signing cutoff)
        ensure_column(&conn, "videos", "deleting", "INTEGER NOT NULL DEFAULT 0")?;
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
             );
             CREATE INDEX IF NOT EXISTS idx_audit_video_id ON audit_log(video_id);
             CREATE TABLE IF NOT EXISTS app_meta (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL,
                 meta_mac TEXT NOT NULL
             );",
        )
        .map_err(|e| format!("สร้างตาราง audit log ไม่สำเร็จ: {e}"))?;

        // Reset any stale deleting=1 rows left behind by a prior unclean crash.
        let _ = conn.execute("UPDATE videos SET deleting = 0 WHERE deleting != 0", []);

        // Initialize signed signing_cutoff_id ONLY when migrating from schema < 3.
        // If schema is already >= 3 and the row was deleted externally, do NOT recompute
        // it (failing safe treats all unsigned rows as Invalid).
        if version < SCHEMA_VERSION {
            let existing_cutoff: Option<String> = conn
                .query_row(
                    "SELECT value FROM app_meta WHERE key = ?1",
                    params![META_SIGNING_CUTOFF_ID],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if existing_cutoff.is_none() {
                let cutoff: i64 = if version < 2 {
                    conn.query_row(
                        "SELECT COALESCE(MAX(id), 0) FROM videos WHERE record_mac = ''",
                        [],
                        |row| row.get(0),
                    )
                    .map_err(|e| e.to_string())?
                } else {
                    conn.query_row(
                        "SELECT COALESCE(MAX(id), 0) FROM videos
                         WHERE record_mac = ''
                           AND id < COALESCE((SELECT MIN(id) FROM videos WHERE record_mac != ''), 9223372036854775807)",
                        [],
                        |row| row.get(0),
                    )
                    .map_err(|e| e.to_string())?
                };
                let cutoff_str = cutoff.to_string();
                let mac = self
                    .signer
                    .sign(&app_meta_message(META_SIGNING_CUTOFF_ID, &cutoff_str));
                conn.execute(
                    "INSERT INTO app_meta (key, value, meta_mac) VALUES (?1, ?2, ?3)",
                    params![META_SIGNING_CUTOFF_ID, cutoff_str, mac],
                )
                .map_err(|e| format!("บันทึก signing cutoff ไม่สำเร็จ: {e}"))?;
            }
            conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))
                .map_err(|e| format!("บันทึกเวอร์ชันฐานข้อมูลไม่สำเร็จ: {e}"))?;
        }

        // R16: detect when record-key.bin was missing on an existing DB (e.g. deleted key file)
        // when no keyring existed to trigger load_or_rotate's rotation reason.
        if self.signer.was_missing_key_file() && self.signer.key_rotated_from().is_none() {
            let last_audit_mac: Option<String> = conn
                .query_row(
                    "SELECT entry_mac FROM audit_log ORDER BY id DESC LIMIT 1",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            let has_signed_videos: bool = conn
                .query_row(
                    "SELECT 1 FROM videos WHERE record_mac != '' LIMIT 1",
                    [],
                    |_| Ok(true),
                )
                .optional()
                .map_err(|e| e.to_string())?
                .unwrap_or(false);
            if last_audit_mac.is_some() || has_signed_videos {
                self.was_key_missing_on_existing_db
                    .store(true, std::sync::atomic::Ordering::Release);
                let active_id = self.signer.key_id();
                let prev_id = last_audit_mac
                    .as_deref()
                    .and_then(extract_key_id)
                    .filter(|id| id != &active_id);
                let detail = match prev_id {
                    Some(old) => {
                        format!("from={old} to={active_id} reason=key_file_missing_on_existing_db")
                    }
                    None => format!("to={active_id} reason=key_file_missing_on_existing_db"),
                };
                tracing::warn!(
                    "record-key.bin was missing on an existing database; recording key_rotated ({detail})"
                );
                append_audit(&conn, &self.signer, "key_rotated", None, "", &detail)?;
            }
        }
        Ok(())
    }

    /// True if `record-key.bin` was missing when opening an already-populated database.
    pub fn was_key_missing_on_existing_db(&self) -> bool {
        self.was_key_missing_on_existing_db
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// Returns the active key ID of this database's signer.
    pub fn active_key_id(&self) -> String {
        self.signer.key_id()
    }

    /// Returns the verified signing cutoff ID if `app_meta.signing_cutoff_id` is present
    /// and its HMAC is valid under the active key or keyring; `None` if missing or tampered.
    pub fn signing_cutoff_id(&self) -> Option<i64> {
        let conn = self.conn.lock().ok()?;
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT value, meta_mac FROM app_meta WHERE key = ?1",
                params![META_SIGNING_CUTOFF_ID],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()?;
        let (value, meta_mac) = row?;
        if self
            .signer
            .check(&app_meta_message(META_SIGNING_CUTOFF_ID, &value), &meta_mac)
            != MacCheck::Valid
        {
            return None;
        }
        value.trim().parse::<i64>().ok().filter(|&v| v >= 0)
    }

    /// Appends a structured, signed `key_rotated` audit entry referencing old/new key IDs.
    pub fn log_key_rotation(
        &self,
        from_key_id: Option<&str>,
        reason: &str,
    ) -> Result<(), String> {
        let new_id = self.signer.key_id();
        let detail = match from_key_id {
            Some(old) => format!("from={old} to={new_id} reason={reason}"),
            None => format!("to={new_id} reason={reason}"),
        };
        self.log_event("key_rotated", None, "", &detail)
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

    fn build_video_filter_sql(
        q: &VideoQuery,
        cursor: Option<(&str, Option<i64>)>,
    ) -> (String, Vec<SqlValue>) {
        let trimmed = q.search.trim().to_lowercase();
        let mut clauses: Vec<String> = vec!["deleting = 0".to_string()];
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
        match cursor {
            Some((ts, Some(id))) => {
                clauses.push("(created_at < ? OR (created_at = ? AND id < ?))".to_string());
                args.push(SqlValue::Text(ts.to_string()));
                args.push(SqlValue::Text(ts.to_string()));
                args.push(SqlValue::Integer(id));
            }
            Some((ts, None)) => {
                let normalized = DateTime::parse_from_rfc3339(ts)
                    .map(|dt| dt.with_timezone(&Utc).to_rfc3339())
                    .unwrap_or_else(|_| ts.to_string());
                clauses.push("created_at < ?".to_string());
                args.push(SqlValue::Text(normalized));
            }
            None => {}
        }

        (format!("WHERE {}", clauses.join(" AND ")), args)
    }

    fn query_videos_batch(
        &self,
        q: &VideoQuery,
        cursor: Option<(&str, Option<i64>)>,
        batch_limit: usize,
    ) -> Result<Vec<VideoRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let (where_sql, mut args) = Self::build_video_filter_sql(q, cursor);
        args.push(SqlValue::Integer(batch_limit.clamp(1, 200) as i64));
        let sql = format!(
            "SELECT {VIDEO_COLUMNS} FROM videos {where_sql} ORDER BY created_at DESC, id DESC LIMIT ?"
        );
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

    pub fn query_videos(&self, q: &VideoQuery) -> Result<Vec<VideoRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let capped = q.limit.clamp(1, 200) as i64;
        let capped_offset = q.offset.min(100_000) as i64;

        let cursor = q
            .before_created_at
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|ts| (ts, q.before_id));

        let (where_sql, mut args) = Self::build_video_filter_sql(q, cursor);

        let sql = if cursor.is_some() {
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

    /// Queries videos matching `q` whose files actually exist on disk, excluding rows with
    /// `deleting != 0` or missing/moved/unsafe files.
    ///
    /// Fetches SQLite in cursor-advancing batches and releases the DB mutex before checking
    /// the filesystem so live recordings are never blocked by disk stat latency. Returns
    /// `(items, has_more)` using a `limit + 1` probe over existing files.
    pub fn query_existing_videos(
        &self,
        q: &VideoQuery,
        fallback_video_dir: &Path,
    ) -> Result<(Vec<VideoRecord>, bool), String> {
        let target_limit = q.limit.clamp(1, 200);
        let input_cursor = q
            .before_created_at
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|ts| (ts.to_string(), q.before_id));

        let mut skip_remaining = if input_cursor.is_some() {
            0
        } else {
            q.offset.min(100_000)
        };
        let mut cursor = input_cursor;
        let mut checker = VideoPathPresence::new();
        let mut collected: Vec<VideoRecord> = Vec::with_capacity(target_limit);
        let mut has_more = false;

        loop {
            let need = (target_limit - collected.len())
                .saturating_add(1)
                .saturating_add(skip_remaining);
            let batch_size = need.clamp(50, 200);
            let batch = self.query_videos_batch(
                q,
                cursor.as_ref().map(|(ts, id)| (ts.as_str(), *id)),
                batch_size,
            )?;
            let batch_len = batch.len();
            if batch_len == 0 {
                break;
            }

            for rec in batch {
                cursor = Some((rec.created_at.clone(), Some(rec.id)));
                if checker.exists_for_record(&rec.base_dir, &rec.rel_path, fallback_video_dir) {
                    if skip_remaining > 0 {
                        skip_remaining -= 1;
                    } else if collected.len() < target_limit {
                        collected.push(rec);
                    } else {
                        has_more = true;
                        break;
                    }
                }
            }

            if has_more || batch_len < batch_size {
                break;
            }
        }

        Ok((collected, has_more))
    }

    fn build_calendar_from_rows(rows: impl IntoIterator<Item = (String, u64)>) -> VideoCalendarDto {
        let mut month_map: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        let mut day_map: BTreeMap<String, (u64, u64)> = BTreeMap::new();

        for (created_at, bytes) in rows {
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

        VideoCalendarDto { months, days }
    }

    pub fn video_calendar(&self) -> Result<VideoCalendarDto, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare("SELECT created_at, bytes FROM videos WHERE deleting = 0")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?.max(0) as u64))
            })
            .map_err(|e| e.to_string())?;
        let collected: Vec<(String, u64)> = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(stmt);
        drop(conn);
        Ok(Self::build_calendar_from_rows(collected))
    }

    /// Aggregates month/day counts and byte totals only for clips that currently exist on
    /// disk (and have `deleting = 0`). Releases the DB lock before performing filesystem stats.
    pub fn video_calendar_on_disk(
        &self,
        fallback_video_dir: &Path,
    ) -> Result<VideoCalendarDto, String> {
        let rows: Vec<(String, u64, String, String)> = {
            let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
            let mut stmt = conn
                .prepare("SELECT created_at, bytes, base_dir, rel_path FROM videos WHERE deleting = 0")
                .map_err(|e| e.to_string())?;
            let mapped = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?.max(0) as u64,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            mapped
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };

        let mut checker = VideoPathPresence::new();
        let existing = rows.into_iter().filter_map(|(created_at, bytes, base_dir, rel_path)| {
            if checker.exists_for_record(&base_dir, &rel_path, fallback_video_dir) {
                Some((created_at, bytes))
            } else {
                None
            }
        });
        Ok(Self::build_calendar_from_rows(existing))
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

    pub fn find_video_record_by_id(&self, id: i64) -> Option<VideoRecord> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            &format!("SELECT {VIDEO_COLUMNS} FROM videos WHERE id = ?1 LIMIT 1"),
            params![id],
            map_video_row,
        )
        .ok()
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let row: Option<(String, i64)> = tx
            .query_row(
                "SELECT rel_path, deleting FROM videos WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((rel_path, deleting)) = row else {
            return Err("ไม่พบข้อมูลคลิปในฐานข้อมูล".to_string());
        };
        if deleting != 0 {
            return Err(
                "ไม่สามารถเปลี่ยนสถานะปักหมุดได้ เนื่องจากคลิปนี้กำลังถูกลบตามนโยบายเก็บรักษา"
                    .to_string(),
            );
        }
        tx.execute(
            "UPDATE videos SET pinned = ?1 WHERE id = ?2 AND deleting = 0",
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

    #[cfg(test)]
    pub fn insert_forged_audit_unpin_for_test(&self, video_id: i64, rel_path: &str) {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO audit_log (ts, action, video_id, rel_path, detail, prev_mac, entry_mac)
             VALUES (?1, 'unpin', ?2, ?3, '', '', 'deadbeef:0000000000000000000000000000000000000000000000000000000000000000')",
            params![Utc::now().to_rfc3339(), video_id, rel_path],
        )
        .unwrap();
    }

    pub fn is_effectively_pinned_in_audit(&self, video_id: i64) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        is_pinned_in_audit_tx(&conn, &self.signer, video_id)
    }

    pub fn list_expired_unpinned(&self, cutoff_iso: &str) -> Result<Vec<ExpiredVideo>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, base_dir, rel_path, created_at FROM videos
                 WHERE pinned = 0 AND deleting = 0 AND created_at < ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![cutoff_iso], |row| {
                Ok(ExpiredVideo {
                    id: row.get(0)?,
                    base_dir: row.get(1)?,
                    rel_path: row.get(2)?,
                    created_at: row.get(3)?,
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
                "SELECT id, base_dir, rel_path, created_at FROM videos
                 WHERE pinned = 0 AND deleting = 0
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
                    created_at: row.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    /// Cursor-paginated oldest unpinned, non-deleting clips at or before `cutoff_iso`.
    pub fn list_oldest_unpinned_before(
        &self,
        cutoff_iso: &str,
        after_created_at: Option<&str>,
        after_id: i64,
        limit: usize,
    ) -> Result<Vec<ExpiredVideo>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let capped = limit.clamp(1, 200) as i64;
        let mut stmt = if let Some(after_ts) = after_created_at {
            let mut s = conn
                .prepare(
                    "SELECT id, base_dir, rel_path, created_at FROM videos
                     WHERE pinned = 0 AND deleting = 0 AND created_at <= ?1
                       AND (created_at > ?2 OR (created_at = ?2 AND id > ?3))
                     ORDER BY created_at ASC, id ASC
                     LIMIT ?4",
                )
                .map_err(|e| e.to_string())?;
            let rows = s
                .query_map(params![cutoff_iso, after_ts, after_id, capped], |row| {
                    Ok(ExpiredVideo {
                        id: row.get(0)?,
                        base_dir: row.get(1)?,
                        rel_path: row.get(2)?,
                        created_at: row.get(3)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            return rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string());
        } else {
            conn.prepare(
                "SELECT id, base_dir, rel_path, created_at FROM videos
                 WHERE pinned = 0 AND deleting = 0 AND created_at <= ?1
                 ORDER BY created_at ASC, id ASC
                 LIMIT ?2",
            )
            .map_err(|e| e.to_string())?
        };
        let rows = stmt
            .query_map(params![cutoff_iso, capped], |row| {
                Ok(ExpiredVideo {
                    id: row.get(0)?,
                    base_dir: row.get(1)?,
                    rel_path: row.get(2)?,
                    created_at: row.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    /// Marks a row `deleting = 1` inside an `Immediate` transaction after confirming
    /// `pinned = 0` AND verifying the MAC of the latest pin/unpin audit entry.
    /// Returns `true` if the row is reserved for deletion; `false` if pinned, already
    /// deleting, missing, or if its audit pin entry has an invalid MAC.
    pub fn begin_delete_video(&self, id: i64) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        if is_pinned_in_audit_tx(&tx, &self.signer, id)? {
            tracing::warn!(
                "refusing to begin deletion for video id={id}: audit log marks it as pinned or untrusted"
            );
            return Ok(false);
        }
        let changed = tx
            .execute(
                "UPDATE videos SET deleting = 1 WHERE id = ?1 AND pinned = 0 AND deleting = 0",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    /// Resets `deleting = 0` when file deletion fails so the row is not left stuck.
    pub fn abort_delete_video(&self, id: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        conn.execute("UPDATE videos SET deleting = 0 WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Completes a two-phase deletion started by [`begin_delete_video`](Self::begin_delete_video).
    pub fn finish_delete_video_row(
        &self,
        id: i64,
        action: &str,
        detail: &str,
    ) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        if is_pinned_in_audit_tx(&tx, &self.signer, id)? {
            let _ = tx.execute("UPDATE videos SET deleting = 0 WHERE id = ?1", params![id]);
            tx.commit().map_err(|e| e.to_string())?;
            tracing::warn!(
                "refusing to finish deletion for video id={id}: audit log marks it as pinned or untrusted"
            );
            return Ok(false);
        }
        let rel_path: Option<String> = tx
            .query_row(
                "SELECT rel_path FROM videos WHERE id = ?1 AND pinned = 0 AND deleting = 1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(rel_path) = rel_path else {
            return Ok(false);
        };
        tx.execute(
            "DELETE FROM videos WHERE id = ?1 AND pinned = 0 AND deleting = 1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        append_audit(&tx, &self.signer, action, Some(id), &rel_path, detail)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(true)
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

    /// Order codes (newest first, at most `max_orders`) and operator names that a problem
    /// report must mask before it leaves the station.
    pub fn redaction_values(
        &self,
        max_orders: usize,
        max_operators: usize,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let collect = |sql: &str, limit: usize| -> Result<Vec<String>, String> {
            let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![limit as i64], |row| row.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
        };
        let orders = collect(
            "SELECT order_code FROM videos WHERE order_code != '' \
             GROUP BY order_code ORDER BY MAX(id) DESC LIMIT ?1",
            max_orders,
        )?;
        let operators = collect(
            "SELECT DISTINCT operator FROM videos WHERE operator != '' LIMIT ?1",
            max_operators,
        )?;
        Ok((orders, operators))
    }

    /// Removes a clip row after its file is gone. Pinned rows (including those pinned in
    /// the audit log or with tampered audit pin entries) are never removed.
    pub fn delete_video_row(&self, id: i64, action: &str, detail: &str) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        if is_pinned_in_audit_tx(&tx, &self.signer, id)? {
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
            return match self.signing_cutoff_id() {
                Some(cutoff) if record.id <= cutoff => RecordSignature::Unsigned,
                _ => RecordSignature::Invalid,
            };
        }
        match self
            .signer
            .check(&video_record_message(record), &record.record_mac)
        {
            MacCheck::Valid => RecordSignature::Valid,
            MacCheck::Invalid | MacCheck::OtherKey => RecordSignature::Invalid,
        }
    }

    /// Walks the audit log in order and verifies:
    /// 1. Hash chain linkage (`prev_mac == previous entry_mac`).
    /// 2. Cryptographic MAC of every entry against the active key or trusted keyring
    ///    (unknown `key_id` is invalid).
    /// 3. Key ID transitions occur ONLY at validly-signed `key_rotated` entries referencing
    ///    both `from=<old_id>` and `to=<new_id>`, with no rollback to retired keys.
    /// 4. The final audit entry (when non-empty) is signed with the current active key.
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
        let mut current_chain_key_id: Option<String> = None;
        let mut retired_key_ids: HashSet<String> = HashSet::new();
        let mut last_id: Option<i64> = None;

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
            let Some(entry_key_id) = extract_key_id(&entry_mac) else {
                return Ok(AuditStatus {
                    entries,
                    valid: false,
                    first_invalid_id: Some(id),
                    unverifiable_entries: 0,
                });
            };
            if prev_mac != expected_prev || mac_check != MacCheck::Valid {
                return Ok(AuditStatus {
                    entries,
                    valid: false,
                    first_invalid_id: Some(id),
                    unverifiable_entries: 0,
                });
            }

            match &current_chain_key_id {
                None => {
                    current_chain_key_id = Some(entry_key_id);
                }
                Some(prev_kid) if prev_kid == &entry_key_id => {}
                Some(prev_kid) => {
                    if action != "key_rotated"
                        || retired_key_ids.contains(&entry_key_id)
                        || !key_rotated_detail_matches(&detail, prev_kid, &entry_key_id)
                    {
                        return Ok(AuditStatus {
                            entries,
                            valid: false,
                            first_invalid_id: Some(id),
                            unverifiable_entries: 0,
                        });
                    }
                    retired_key_ids.insert(prev_kid.clone());
                    current_chain_key_id = Some(entry_key_id);
                }
            }

            expected_prev = entry_mac;
            last_id = Some(id);
        }

        if entries > 0 && current_chain_key_id.as_deref() != Some(self.signer.key_id().as_str()) {
            return Ok(AuditStatus {
                entries,
                valid: false,
                first_invalid_id: last_id,
                unverifiable_entries: 0,
            });
        }

        Ok(AuditStatus {
            entries,
            valid: true,
            first_invalid_id: None,
            unverifiable_entries: 0,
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

    /// Imports finished Packing Cam clips that exist on disk but have no DB row,
    /// e.g. when the app exited between writing the file and saving its metadata.
    /// Strictly requires both a valid Packing Cam date-folder layout AND a valid
    /// generated filename stem (with timestamp + hex8 suffix); non-matching `.mp4`
    /// files are skipped and logged.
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
                tracing::warn!("reconcile skipping unsafe path: {rel_str}");
                continue;
            };
            if !is_valid_clip_rel_layout(&clean_rel) {
                tracing::info!("reconcile skipping non-packing-cam folder layout: {rel_str}");
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                tracing::warn!("reconcile skipping clip with non-UTF8 filename: {rel_str}");
                continue;
            };
            let Some((stem_order, stem_started)) = parse_clip_file_stem(stem) else {
                tracing::warn!("reconcile skipping non-packing-cam filename: {rel_str}");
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

            let sidecar = read_reconcile_sidecar(&canon_base, &path, stem);
            let mut order = stem_order;
            let mut operator = String::new();
            let mut station = String::new();
            let mut started = stem_started;
            let mut sidecar_to_delete: Option<PathBuf> = None;

            if let Some((sidecar_path, sc)) = sidecar {
                order = clean_text(&sc.order_code, 64);
                operator = clean_text(&sc.operator, 80);
                station = clean_text(&sc.station, 80);
                if !sc.started_at.trim().is_empty() {
                    if let Ok(parsed) = DateTime::parse_from_rfc3339(sc.started_at.trim()) {
                        let utc = parsed.with_timezone(&Utc);
                        if utc.year() >= 2000 && utc <= Utc::now() + ChronoDuration::days(1) {
                            started = utc;
                        }
                    }
                }
                sidecar_to_delete = Some(sidecar_path);
            }

            let ended = modified.map(DateTime::<Utc>::from);
            let duration_ms = match ended {
                Some(e) if e > started => (e - started).num_milliseconds().max(0) as u64,
                _ => 0,
            };
            let created_at = started.to_rfc3339();
            let added = self.insert_if_absent(
                &NewVideo {
                    order: if order.is_empty() {
                        "order".to_string()
                    } else {
                        order
                    },
                    operator,
                    station,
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
                if let Some(sc_path) = sidecar_to_delete {
                    if let Err(err) = fs::remove_file(&sc_path) {
                        tracing::warn!(
                            "reconcile failed to remove sidecar {:?} after insert: {err}",
                            sc_path
                        );
                    }
                }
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
                created_at: "2026-01-01T00:00:00Z".to_string(),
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

        let mut stripped = tampered.clone();
        stripped.record_mac.clear();
        // R5: row created after signing cutoff (cutoff = 0) with empty MAC MUST be Invalid, not Unsigned!
        assert_eq!(db.record_signature(&stripped), RecordSignature::Invalid);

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
        let (order, started) = parse_clip_file_stem("ORD-123-20261127-150405-007-a1b2c3d4").unwrap();
        assert_eq!(order, "ORD-123");
        let local = started.with_timezone(&Local);
        assert_eq!(local.format("%Y%m%d-%H%M%S").to_string(), "20261127-150405");

        assert!(parse_clip_file_stem("random-name").is_none());
        assert!(parse_clip_file_stem("trip").is_none());
        assert!(parse_clip_file_stem("ORD-123-20261127-150405-007-nothexzz").is_none());
        assert!(parse_clip_file_stem("ORD-123-20261127-150405-007").is_none());
        assert!(parse_clip_file_stem("-20261127-150405-007-a1b2c3d4").is_none());
    }

    #[test]
    fn reconcile_imports_untracked_clips_only_from_date_folders() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-recon-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let day = root.join("2026").join("11").join("27");
        let cctv_day = root.join("2026-12_December").join("2026-12-01");
        let family_dir = root.join("Family").join("2019");
        let bad_month_dir = root.join("2026-12_January").join("2026-12-01");
        let bad_date_dir = root.join("2026").join("13").join("40");
        fs::create_dir_all(&day).unwrap();
        fs::create_dir_all(&cctv_day).unwrap();
        fs::create_dir_all(&family_dir).unwrap();
        fs::create_dir_all(&bad_month_dir).unwrap();
        fs::create_dir_all(&bad_date_dir).unwrap();
        fs::create_dir_all(root.join(RECOVERED_DIR_NAME)).unwrap();

        let clip = day.join("ORD-9-20261127-150405-007-a1b2c3d4.mp4");
        let clip2 = cctv_day.join("ORD-10-20261201-130000-001-b2c3d4e5.mp4");
        let non_matching_in_valid_dir = cctv_day.join("random-export.mp4");
        let family_trip = family_dir.join("trip.mp4");
        let root_export = root.join("export.mp4");
        let bad_month_clip = bad_month_dir.join("ORD-11-20261201-130000-001-c3d4e5f6.mp4");
        let bad_date_clip = bad_date_dir.join("ORD-12-20261201-130000-001-d4e5f6a7.mp4");

        fs::write(&clip, b"abc").unwrap();
        fs::write(&clip2, b"abc").unwrap();
        fs::write(&non_matching_in_valid_dir, b"abc").unwrap();
        fs::write(&family_trip, b"abc").unwrap();
        fs::write(&root_export, b"abc").unwrap();
        fs::write(&bad_month_clip, b"abc").unwrap();
        fs::write(&bad_date_clip, b"abc").unwrap();
        fs::write(day.join(".pcam-ORD-9.tmp.mp4"), b"tmp").unwrap();
        fs::write(root.join(RECOVERED_DIR_NAME).join("x.mp4"), b"x").unwrap();

        let db = Database::open_in_memory().unwrap();
        // Fresh files are skipped to avoid racing a clip that is being finalized.
        assert_eq!(db.reconcile_untracked_videos(&root).unwrap(), 0);

        let old = SystemTime::now() - Duration::from_secs(3600);
        for path in [
            &clip,
            &clip2,
            &non_matching_in_valid_dir,
            &family_trip,
            &root_export,
            &bad_month_clip,
            &bad_date_clip,
        ] {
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
    fn reconcile_restores_full_metadata_from_pcam_sidecar_and_deletes_sidecar() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-recon-sc-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let day = root.join("2026-12_December").join("2026-12-04");
        fs::create_dir_all(&day).unwrap();

        let stem = "order-20261204-093000-123-a1b2c3d4";
        let clip = day.join(format!("{stem}.mp4"));
        let sidecar = day.join(format!("{stem}.pcam-meta.json"));
        fs::write(&clip, b"video-bytes").unwrap();
        fs::write(
            &sidecar,
            r#"{"order_code":"SO#12/7-ออเดอร์ไทย","operator":"สมชาย ใจดี","station":"PACK-02","started_at":"2026-12-04T02:30:00Z"}"#,
        )
        .unwrap();

        let old = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(&clip)
            .unwrap()
            .set_modified(old)
            .unwrap();

        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.reconcile_untracked_videos(&root).unwrap(), 1);
        assert!(!sidecar.exists(), "sidecar must be deleted after successful reconcile");

        let rows = db.list_videos("", 10, 0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].order, "SO#12/7-ออเดอร์ไทย");
        assert_eq!(rows[0].operator, "สมชาย ใจดี");
        assert_eq!(rows[0].station, "PACK-02");
        assert_eq!(rows[0].created_at, "2026-12-04T02:30:00+00:00");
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

    #[test]
    fn r5_signing_cutoff_forged_key_id_and_keyring_rotation_verification() {
        let path = std::env::temp_dir().join(format!(
            "packing-cam-r5-{}-{}.db",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_file(&path);
        // Simulate pre-signing v0 DB with 1 legacy row (id=1).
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
                 INSERT INTO videos (order_code, rel_path, created_at) VALUES ('LEGACY', '2025/01/01/old.mp4', '2025-01-01T00:00:00Z');",
            )
            .unwrap();
        }

        let key1 = [11u8; 32];
        let key2 = [22u8; 32];
        let signer1 = RecordSigner::from_key(key1);
        let db1 = Database::open(&path, signer1.clone()).unwrap();
        assert_eq!(db1.signing_cutoff_id(), Some(1));

        // Legacy row (id=1 <= cutoff 1) with empty MAC is Unsigned.
        let legacy_rec = db1.find_video_record("2025/01/01/old.mp4").unwrap();
        assert_eq!(db1.record_signature(&legacy_rec), RecordSignature::Unsigned);

        // New row (id=2 > cutoff 1) is Valid.
        let rec2 = db1
            .insert_video(&sample(
                "ORD-2",
                "2026/02/01/new.mp4",
                "D:\\V",
                "2026-02-01T00:00:00Z",
                "sha2",
            ))
            .unwrap();
        assert_eq!(rec2.id, 2);
        assert_eq!(db1.record_signature(&rec2), RecordSignature::Valid);

        // Clearing record_mac on row after cutoff MUST be Invalid (NOT Unsigned!).
        let mut cleared = rec2.clone();
        cleared.record_mac.clear();
        assert_eq!(db1.record_signature(&cleared), RecordSignature::Invalid);

        // Forged unknown key_id MUST be Invalid (NOT Unverifiable!).
        let mut forged = rec2.clone();
        forged.record_mac = format!("deadbeef:{}", "a".repeat(64));
        assert_eq!(db1.record_signature(&forged), RecordSignature::Invalid);

        // Tampering with app_meta.signing_cutoff_id invalidates Unsigned allowance!
        {
            let conn = db1.conn.lock().unwrap();
            conn.execute(
                "UPDATE app_meta SET value = '999' WHERE key = 'signing_cutoff_id'",
                [],
            )
            .unwrap();
        }
        assert_eq!(db1.signing_cutoff_id(), None);
        assert_eq!(db1.record_signature(&cleared), RecordSignature::Invalid);
        assert_eq!(db1.record_signature(&legacy_rec), RecordSignature::Invalid);

        // Restore valid signing_cutoff_id for rotation test.
        {
            let conn = db1.conn.lock().unwrap();
            conn.execute(
                "UPDATE app_meta SET value = '1' WHERE key = 'signing_cutoff_id'",
                [],
            )
            .unwrap();
        }
        assert_eq!(db1.signing_cutoff_id(), Some(1));
        drop(db1);

        // Rotate to key2 while keeping key1 in keyring!
        let signer2 = signer1.rotate_with_key(key2);
        let db2 = Database::open(&path, signer2.clone()).unwrap();

        // Before logging key_rotated, last audit entry is still signed by key1 != active key2 => invalid!
        let before_rot = db2.verify_audit_chain().unwrap();
        assert!(!before_rot.valid);

        // Record signed key_rotated entry referencing old -> new key_id.
        db2.log_key_rotation(Some(&signer1.key_id()), "test rotation")
            .unwrap();
        let rec3 = db2
            .insert_video(&sample(
                "ORD-3",
                "2026/02/02/after-rot.mp4",
                "D:\\V",
                "2026-02-02T00:00:00Z",
                "sha3",
            ))
            .unwrap();

        // Both pre-rotation (key1) and post-rotation (key2) records verify as Valid via keyring!
        assert_eq!(db2.record_signature(&rec2), RecordSignature::Valid);
        assert_eq!(db2.record_signature(&rec3), RecordSignature::Valid);
        assert!(db2.verify_audit_chain().unwrap().valid);

        // Re-opening WITHOUT key1 in keyring (forged/unknown prior key) MUST fail verification!
        drop(db2);
        let db2_no_ring = Database::open(&path, RecordSigner::from_key(key2)).unwrap();
        assert_eq!(db2_no_ring.record_signature(&rec2), RecordSignature::Invalid);
        assert!(!db2_no_ring.verify_audit_chain().unwrap().valid);

        drop(db2_no_ring);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_extension("db-wal"));
        let _ = fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn r5_audit_chain_rejects_unannounced_key_switch_and_forged_key_id() {
        let key1 = [1u8; 32];
        let key2 = [2u8; 32];
        let signer1 = RecordSigner::from_key(key1);
        let signer2 = signer1.rotate_with_key(key2);

        let db = Database::open_in_memory_with_signer(signer2.clone()).unwrap();
        // Manually insert entry #1 signed by key1, then entry #2 signed by key2 WITHOUT key_rotated!
        {
            let conn = db.conn.lock().unwrap();
            append_audit(&conn, &signer1, "record", Some(1), "a.mp4", "order=1").unwrap();
            append_audit(&conn, &signer2, "record", Some(2), "b.mp4", "order=2").unwrap();
        }
        let status = db.verify_audit_chain().unwrap();
        assert!(!status.valid);
        assert_eq!(status.first_invalid_id, Some(2));

        // Forged unknown key_id entry in audit chain is also invalid.
        let db_forged = Database::open_in_memory().unwrap();
        db_forged
            .insert_video(&sample(
                "ORD-1",
                "2026/01/01/1.mp4",
                "D:\\V",
                "2026-01-01T00:00:00Z",
                "aa",
            ))
            .unwrap();
        {
            let conn = db_forged.conn.lock().unwrap();
            let last_mac: String = conn
                .query_row(
                    "SELECT entry_mac FROM audit_log ORDER BY id DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            conn.execute(
                "INSERT INTO audit_log (ts, action, video_id, rel_path, detail, prev_mac, entry_mac)
                 VALUES (?1, 'export', 1, '2026/01/01/1.mp4', '', ?2, ?3)",
                params![
                    Utc::now().to_rfc3339(),
                    last_mac,
                    format!("cafebabe:{}", "f".repeat(64))
                ],
            )
            .unwrap();
        }
        assert!(!db_forged.verify_audit_chain().unwrap().valid);
    }

    #[test]
    fn r15_deleting_state_blocks_pin_race_and_forged_unpin_fails_safe() {
        let db = Database::open_in_memory().unwrap();
        let rec = db
            .insert_video(&sample(
                "ORD-RACE",
                "2026/01/01/race.mp4",
                "D:\\V",
                "2026-01-01T00:00:00Z",
                "abc",
            ))
            .unwrap();

        // Reserve row for deletion (deleting = 1).
        assert!(db.begin_delete_video(rec.id).unwrap());
        // Second concurrent reservation must fail.
        assert!(!db.begin_delete_video(rec.id).unwrap());
        // Pinning while deleting = 1 MUST be rejected!
        assert!(db.set_pinned(rec.id, true).is_err());

        // Aborting deletion restores deleting = 0 so pinning works again.
        db.abort_delete_video(rec.id).unwrap();
        db.set_pinned(rec.id, true).unwrap();
        assert!(!db.begin_delete_video(rec.id).unwrap());

        // Now simulate attacker flipping pinned=0 AND inserting a forged unpin audit row!
        db.force_unpin_for_test(rec.id);
        db.insert_forged_audit_unpin_for_test(rec.id, &rec.rel_path);

        // Must FAIL SAFE: forged unpin audit entry has invalid MAC -> treated as pinned!
        assert!(db.is_effectively_pinned_in_audit(rec.id).unwrap());
        assert!(!db.begin_delete_video(rec.id).unwrap());
        assert!(!db
            .delete_video_row(rec.id, "retention_delete", "test")
            .unwrap());
    }

    #[test]
    fn query_existing_videos_filters_deleted_moved_pinned_deleting_and_preserves_metadata_on_restore()
    {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-disk-q-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let videos_dir = root.join("videos");
        let day = videos_dir.join("2026-12_December").join("2026-12-04");
        let elsewhere = root.join("elsewhere");
        fs::create_dir_all(&day).unwrap();
        fs::create_dir_all(&elsewhere).unwrap();

        let db = Database::open_in_memory().unwrap();
        let base_str = videos_dir.to_string_lossy().to_string();

        let rel1 = "2026-12_December/2026-12-04/ORD-1.mp4";
        let rel2 = "2026-12_December/2026-12-04/ORD-2.mp4";
        let rel3 = "2026-12_December/2026-12-04/ORD-3.mp4";
        let rel4 = "2026-12_December/2026-12-04/ORD-4.mp4";
        for rel in [rel1, rel2, rel3, rel4] {
            fs::write(videos_dir.join(rel), b"clip").unwrap();
        }

        let r1 = db
            .insert_video(&sample("ORD-1", rel1, &base_str, "2026-12-04T01:00:00Z", "h1"))
            .unwrap();
        let r2 = db
            .insert_video(&sample("ORD-2", rel2, &base_str, "2026-12-04T02:00:00Z", "h2"))
            .unwrap();
        let _r3 = db
            .insert_video(&sample("ORD-3", rel3, &base_str, "2026-12-04T03:00:00Z", "h3"))
            .unwrap();
        // Empty base_dir should fall back to fallback_video_dir.
        let r4 = db
            .insert_video(&sample("ORD-4", rel4, "", "2026-12-04T04:00:00Z", "h4"))
            .unwrap();

        // Pin r2, then move its file away externally.
        db.set_pinned(r2.id, true).unwrap();
        fs::rename(videos_dir.join(rel2), elsewhere.join("ORD-2.mp4")).unwrap();

        // Delete r3 externally.
        fs::remove_file(videos_dir.join(rel3)).unwrap();

        // Mark r1 as deleting=1 (mid-retention).
        assert!(db.begin_delete_video(r1.id).unwrap());

        let (visible, has_more) = db
            .query_existing_videos(
                &VideoQuery {
                    limit: 10,
                    ..VideoQuery::default()
                },
                &videos_dir,
            )
            .unwrap();
        assert!(!has_more);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, r4.id);

        // Abort deleting=1 on r1 -> r1 reappears.
        db.abort_delete_video(r1.id).unwrap();
        // Move pinned r2 back -> reappears with original pin, operator, station & valid signature!
        fs::rename(elsewhere.join("ORD-2.mp4"), videos_dir.join(rel2)).unwrap();

        let (after_restore, has_more_2) = db
            .query_existing_videos(
                &VideoQuery {
                    limit: 10,
                    ..VideoQuery::default()
                },
                &videos_dir,
            )
            .unwrap();
        assert!(!has_more_2);
        let ids: Vec<i64> = after_restore.iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![r4.id, r2.id, r1.id]);
        let restored_r2 = after_restore.iter().find(|r| r.id == r2.id).unwrap();
        assert!(restored_r2.pinned);
        assert_eq!(restored_r2.operator, "Ann");
        assert_eq!(restored_r2.station, "PACK-01");
        assert_eq!(db.record_signature(restored_r2), RecordSignature::Valid);
        assert!(db.verify_audit_chain().unwrap().valid);

        // Temporarily unavailable base_dir hides rows without deleting them from SQLite.
        let moved_base = root.join("videos-unplugged");
        fs::rename(&videos_dir, &moved_base).unwrap();
        let (unplugged, _) = db
            .query_existing_videos(
                &VideoQuery {
                    limit: 10,
                    ..VideoQuery::default()
                },
                &videos_dir,
            )
            .unwrap();
        assert!(unplugged.is_empty());
        assert!(db.find_video_record_by_id(r2.id).unwrap().pinned);

        // Reconnect drive -> clips return immediately.
        fs::rename(&moved_base, &videos_dir).unwrap();
        let (reconnected, _) = db
            .query_existing_videos(
                &VideoQuery {
                    limit: 10,
                    ..VideoQuery::default()
                },
                &videos_dir,
            )
            .unwrap();
        assert_eq!(reconnected.len(), 3);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn query_existing_videos_pagination_cursor_offset_search_dates_and_has_more() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-disk-page-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let videos_dir = root.join("videos");
        let day = videos_dir.join("2026-12_December").join("2026-12-04");
        fs::create_dir_all(&day).unwrap();

        let db = Database::open_in_memory().unwrap();
        let base_str = videos_dir.to_string_lossy().to_string();

        // Insert 10 clips (1..=10 oldest -> newest); only odd ones exist on disk (5 total: 9, 7, 5, 3, 1).
        for i in 1..=10u32 {
            let rel = format!("2026-12_December/2026-12-04/ORD-{i:02}.mp4");
            if i % 2 == 1 {
                fs::write(videos_dir.join(&rel), b"ok").unwrap();
            }
            let ts = format!("2026-12-04T{:02}:00:00Z", i);
            db.insert_video(&sample(
                &format!("ORD-{i:02}"),
                &rel,
                &base_str,
                &ts,
                &format!("h{i}"),
            ))
            .unwrap();
        }

        // Cursor pagination with page size 2: [9, 7] (has_more=true), [5, 3] (has_more=true), [1] (has_more=false).
        let (p1, hm1) = db
            .query_existing_videos(
                &VideoQuery {
                    limit: 2,
                    ..VideoQuery::default()
                },
                &videos_dir,
            )
            .unwrap();
        assert_eq!(
            p1.iter().map(|r| r.order.as_str()).collect::<Vec<_>>(),
            vec!["ORD-09", "ORD-07"]
        );
        assert!(hm1);

        let (p2, hm2) = db
            .query_existing_videos(
                &VideoQuery {
                    limit: 2,
                    before_created_at: Some(p1[1].created_at.clone()),
                    before_id: Some(p1[1].id),
                    ..VideoQuery::default()
                },
                &videos_dir,
            )
            .unwrap();
        assert_eq!(
            p2.iter().map(|r| r.order.as_str()).collect::<Vec<_>>(),
            vec!["ORD-05", "ORD-03"]
        );
        assert!(hm2);

        let (p3, hm3) = db
            .query_existing_videos(
                &VideoQuery {
                    limit: 2,
                    before_created_at: Some(p2[1].created_at.clone()),
                    before_id: Some(p2[1].id),
                    ..VideoQuery::default()
                },
                &videos_dir,
            )
            .unwrap();
        assert_eq!(
            p3.iter().map(|r| r.order.as_str()).collect::<Vec<_>>(),
            vec!["ORD-01"]
        );
        assert!(!hm3);

        // Exact page boundary: limit=5 with 5 existing items must report has_more=false!
        let (exact, exact_more) = db
            .query_existing_videos(
                &VideoQuery {
                    limit: 5,
                    ..VideoQuery::default()
                },
                &videos_dir,
            )
            .unwrap();
        assert_eq!(exact.len(), 5);
        assert!(!exact_more);

        // Offset pagination skips existing clips (offset=2 -> [5, 3], has_more=true).
        let (off_page, off_more) = db
            .query_existing_videos(
                &VideoQuery {
                    limit: 2,
                    offset: 2,
                    ..VideoQuery::default()
                },
                &videos_dir,
            )
            .unwrap();
        assert_eq!(
            off_page.iter().map(|r| r.order.as_str()).collect::<Vec<_>>(),
            vec!["ORD-05", "ORD-03"]
        );
        assert!(off_more);

        // Combined search + date filter over existing files.
        let (filtered, f_more) = db
            .query_existing_videos(
                &VideoQuery {
                    search: "ORD-0".to_string(),
                    date_from: Some("2026-12-04T04:00:00Z".to_string()),
                    date_to: Some("2026-12-04T08:00:00Z".to_string()),
                    limit: 10,
                    ..VideoQuery::default()
                },
                &videos_dir,
            )
            .unwrap();
        assert_eq!(
            filtered.iter().map(|r| r.order.as_str()).collect::<Vec<_>>(),
            vec!["ORD-07", "ORD-05"]
        );
        assert!(!f_more);

        // Timestamp-only before_created_at (before_id = None, ISO Z format from JS probe).
        let (ts_probe, ts_more) = db
            .query_existing_videos(
                &VideoQuery {
                    before_created_at: Some("2026-12-04T05:00:01.000Z".to_string()),
                    before_id: None,
                    limit: 2,
                    ..VideoQuery::default()
                },
                &videos_dir,
            )
            .unwrap();
        assert_eq!(
            ts_probe.iter().map(|r| r.order.as_str()).collect::<Vec<_>>(),
            vec!["ORD-05", "ORD-03"]
        );
        assert!(ts_more);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn video_calendar_on_disk_excludes_missing_and_updates_when_deleted_or_restored() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-disk-cal-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let videos_dir = root.join("videos");
        let nov_day = videos_dir.join("2026-11_November").join("2026-11-20");
        let dec_day = videos_dir.join("2026-12_December").join("2026-12-01");
        fs::create_dir_all(&nov_day).unwrap();
        fs::create_dir_all(&dec_day).unwrap();

        let db = Database::open_in_memory().unwrap();
        let base_str = videos_dir.to_string_lossy().to_string();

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

        let rel1 = "2026-11_November/2026-11-20/1.mp4";
        let rel2 = "2026-12_December/2026-12-01/2.mp4";
        let rel3 = "2026-12_December/2026-12-01/3.mp4";
        fs::write(videos_dir.join(rel1), b"a").unwrap();
        fs::write(videos_dir.join(rel2), b"b").unwrap();
        fs::write(videos_dir.join(rel3), b"c").unwrap();

        db.insert_video(&sample("ORD-1", rel1, &base_str, &d1, "a1"))
            .unwrap();
        db.insert_video(&sample("ORD-2", rel2, &base_str, &d2, "a2"))
            .unwrap();
        db.insert_video(&sample("ORD-3", rel3, &base_str, &d3, "a3"))
            .unwrap();

        let cal_full = db.video_calendar_on_disk(&videos_dir).unwrap();
        assert_eq!(cal_full.months.len(), 2);
        assert_eq!(cal_full.months[0].count, 2);
        assert_eq!(cal_full.months[0].bytes, 2048);

        // Delete the only November clip + one December clip.
        fs::remove_file(videos_dir.join(rel1)).unwrap();
        fs::remove_file(videos_dir.join(rel2)).unwrap();

        let cal_after = db.video_calendar_on_disk(&videos_dir).unwrap();
        assert_eq!(cal_after.months.len(), 1);
        assert_eq!(cal_after.months[0].month, "2026-12");
        assert_eq!(cal_after.months[0].count, 1);
        assert_eq!(cal_after.months[0].bytes, 1024);
        assert_eq!(cal_after.days.len(), 1);
        assert_eq!(cal_after.days[0].date, "2026-12-01");
        assert_eq!(cal_after.days[0].count, 1);

        // Restore November clip -> November returns in calendar.
        fs::write(videos_dir.join(rel1), b"a").unwrap();
        let cal_restored = db.video_calendar_on_disk(&videos_dir).unwrap();
        assert_eq!(cal_restored.months.len(), 2);
        assert_eq!(cal_restored.days.len(), 2);

        let _ = fs::remove_dir_all(&root);
    }
}

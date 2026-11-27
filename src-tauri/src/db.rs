use crate::media_server::sanitize_rel_video_path;
use crate::recorder::compute_file_sha256;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

const MAX_SIDECAR_BYTES: u64 = 64 * 1024;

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
    pub created_at: String,
    pub pinned: bool,
    pub sha256: String,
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
    pub sha256: String,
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
    })
}

impl Database {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("สร้างโฟลเดอร์ฐานข้อมูลไม่สำเร็จ: {e}"))?;
        }
        let conn = Connection::open(db_path).map_err(|e| format!("เปิดฐานข้อมูลไม่สำเร็จ: {e}"))?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let db = Self {
            conn: Mutex::new(conn),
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
             );
             CREATE INDEX IF NOT EXISTS idx_videos_order ON videos(order_code);
             CREATE INDEX IF NOT EXISTS idx_videos_created ON videos(created_at DESC);",
        )
        .map_err(|e| format!("สร้างตารางฐานข้อมูลไม่สำเร็จ: {e}"))?;

        let _ = conn.execute(
            "ALTER TABLE videos ADD COLUMN base_dir TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE videos ADD COLUMN sha256 TEXT NOT NULL DEFAULT ''",
            [],
        );
        Ok(())
    }

    pub fn insert_video(&self, video: &NewVideo) -> Result<VideoRecord, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO videos (order_code, operator, station, width, height, fps, duration_ms, bytes, rel_path, base_dir, created_at, pinned, sha256)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, ?12)",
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
            ],
        )
        .map_err(|e| format!("บันทึก metadata วิดีโอไม่สำเร็จ: {e}"))?;

        let id = conn.last_insert_rowid();
        Ok(VideoRecord {
            id,
            order: video.order.clone(),
            operator: video.operator.clone(),
            station: video.station.clone(),
            width: video.width,
            height: video.height,
            fps: video.fps,
            duration_ms: video.duration_ms,
            bytes: video.bytes,
            file: format!("videos/{}", video.rel_path),
            rel_path: video.rel_path.clone(),
            base_dir: video.base_dir.clone(),
            created_at: video.created_at.clone(),
            pinned: false,
            sha256: video.sha256.clone(),
        })
    }

    pub fn list_videos(
        &self,
        query: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<VideoRecord>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let trimmed = query.trim().to_lowercase();
        let capped = limit.clamp(1, 200) as i64;
        let capped_offset = offset.min(100_000) as i64;

        let mut records = Vec::new();
        if trimmed.is_empty() {
            let mut stmt = conn
                .prepare(
                    "SELECT id, order_code, operator, station, width, height, fps, duration_ms, bytes, rel_path, base_dir, created_at, pinned, sha256
                     FROM videos
                     ORDER BY created_at DESC
                     LIMIT ?1 OFFSET ?2",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![capped, capped_offset], map_video_row)
                .map_err(|e| e.to_string())?;
            for row in rows {
                records.push(row.map_err(|e| e.to_string())?);
            }
        } else {
            let like = format!("%{}%", escape_like_pattern(&trimmed));
            let mut stmt = conn
                .prepare(
                    "SELECT id, order_code, operator, station, width, height, fps, duration_ms, bytes, rel_path, base_dir, created_at, pinned, sha256
                     FROM videos
                     WHERE LOWER(order_code) LIKE ?1 ESCAPE '\\'
                     ORDER BY created_at DESC
                     LIMIT ?2 OFFSET ?3",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![like, capped, capped_offset], map_video_row)
                .map_err(|e| e.to_string())?;
            for row in rows {
                records.push(row.map_err(|e| e.to_string())?);
            }
        }
        Ok(records)
    }

    pub fn find_video_record(&self, rel_path: &str) -> Option<VideoRecord> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            "SELECT id, order_code, operator, station, width, height, fps, duration_ms, bytes, rel_path, base_dir, created_at, pinned, sha256
             FROM videos WHERE rel_path = ?1 LIMIT 1",
            params![rel_path],
            map_video_row,
        )
        .ok()
    }

    pub fn find_base_dir(&self, rel_path: &str) -> Option<String> {
        let conn = self.conn.lock().ok()?;
        let base_dir: String = conn
            .query_row(
                "SELECT base_dir FROM videos WHERE rel_path = ?1 LIMIT 1",
                params![rel_path],
                |row| row.get(0),
            )
            .ok()?;
        if base_dir.trim().is_empty() {
            None
        } else {
            Some(base_dir)
        }
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        conn.execute(
            "UPDATE videos SET pinned = ?1 WHERE id = ?2",
            params![if pinned { 1 } else { 0 }, id],
        )
        .map_err(|e| format!("อัปเดตสถานะปักหมุดไม่สำเร็จ: {e}"))?;
        Ok(())
    }

    pub fn delete_expired_unpinned(&self, cutoff_iso: &str) -> Result<Vec<(String, String)>, String> {
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, base_dir, rel_path FROM videos WHERE pinned = 0 AND created_at < ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![cutoff_iso], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;

        let mut expired = Vec::new();
        for row in rows {
            expired.push(row.map_err(|e| e.to_string())?);
        }
        drop(stmt);

        let mut removed_paths = Vec::with_capacity(expired.len());
        for (id, base_dir, rel_path) in expired {
            conn.execute("DELETE FROM videos WHERE id = ?1", params![id])
                .map_err(|e| e.to_string())?;
            removed_paths.push((base_dir, rel_path));
        }
        Ok(removed_paths)
    }

    pub fn import_legacy_sidecars(&self, videos_dir: &Path) -> Result<usize, String> {
        let Ok(canon_base) = fs::canonicalize(videos_dir) else {
            return Ok(0);
        };
        let entries = match fs::read_dir(&canon_base) {
            Ok(entries) => entries,
            Err(_) => return Ok(0),
        };
        let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
        let base_dir_str = canon_base.to_string_lossy().to_string();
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

            let order_clean: String = meta
                .order
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(64)
                .collect();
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

            let clean_rel_str = clean_rel.to_string_lossy().replace('\\', "/");
            let changed = conn
                .execute(
                    "INSERT OR IGNORE INTO videos (order_code, operator, station, width, height, fps, duration_ms, bytes, rel_path, base_dir, created_at, pinned, sha256)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, ?12)",
                    params![
                        order_clean,
                        meta.operator.trim().chars().take(80).collect::<String>(),
                        meta.station.trim().chars().take(80).collect::<String>(),
                        meta.width,
                        meta.height,
                        meta.fps,
                        meta.duration_ms as i64,
                        actual_bytes as i64,
                        clean_rel_str,
                        base_dir_str,
                        normalized_created_at,
                        computed_sha256,
                    ],
                )
                .unwrap_or(0);
            imported += changed;
        }
        Ok(imported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_list_pin_and_expire_videos() {
        let db = Database::open_in_memory().unwrap();
        let old = db
            .insert_video(&NewVideo {
                order: "ORD-OLD".to_string(),
                operator: "Ann".to_string(),
                station: "PACK-01".to_string(),
                width: 1920,
                height: 1080,
                fps: 30,
                duration_ms: 5000,
                bytes: 1024,
                rel_path: "2026/01/01/ORD-OLD.mp4".to_string(),
                base_dir: "D:\\VideosA".to_string(),
                created_at: "2026-01-01T00:00:00Z".to_string(),
                sha256: "abc123".to_string(),
            })
            .unwrap();

        let pinned = db
            .insert_video(&NewVideo {
                order: "ORD_PIN".to_string(),
                operator: "Bob".to_string(),
                station: "PACK-01".to_string(),
                width: 1920,
                height: 1080,
                fps: 30,
                duration_ms: 8000,
                bytes: 2048,
                rel_path: "2026/01/02/ORD-PIN.mp4".to_string(),
                base_dir: "E:\\VideosB".to_string(),
                created_at: "2026-01-02T00:00:00Z".to_string(),
                sha256: "def456".to_string(),
            })
            .unwrap();

        db.set_pinned(pinned.id, true).unwrap();
        assert_eq!(
            db.find_base_dir("2026/01/02/ORD-PIN.mp4").as_deref(),
            Some("E:\\VideosB")
        );
        assert_eq!(
            db.find_video_record("2026/01/02/ORD-PIN.mp4")
                .map(|r| r.sha256)
                .as_deref(),
            Some("def456")
        );

        let search = db.list_videos("pin", 10, 0).unwrap();
        assert_eq!(search.len(), 1);
        assert!(search[0].pinned);
        assert_eq!(search[0].base_dir, "E:\\VideosB");
        assert_eq!(search[0].sha256, "def456");

        let underscore = db.list_videos("_", 10, 0).unwrap();
        assert_eq!(underscore.len(), 1);
        assert_eq!(underscore[0].order, "ORD_PIN");

        let paged = db.list_videos("", 1, 1).unwrap();
        assert_eq!(paged.len(), 1);
        assert_eq!(paged[0].order, "ORD-OLD");

        let removed = db.delete_expired_unpinned("2026-06-01T00:00:00Z").unwrap();
        assert_eq!(removed, vec![("D:\\VideosA".to_string(), old.rel_path)]);

        let remaining = db.list_videos("", 10, 0).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].order, "ORD_PIN");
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

        let rows = db.list_videos("", 10, 0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].order, "ORD-OK");
        assert_eq!(rows[0].rel_path, "ok.mp4");
        assert_eq!(
            rows[0].sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(DateTime::parse_from_rfc3339(&rows[0].created_at).is_ok());

        let _ = fs::remove_dir_all(&root);
    }
}

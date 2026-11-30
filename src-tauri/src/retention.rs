use crate::config::{rename_with_retry, validate_video_dir, MAX_RETENTION_DAYS};
use crate::db::{record_base_dir, Database, RECOVERED_DIR_NAME};
use crate::media_server::sanitize_rel_video_path;
use chrono::{Duration as ChronoDuration, Utc};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

const ORPHAN_TEMP_MAX_AGE: Duration = Duration::from_secs(60 * 60);
const MAX_TEMP_WALK_DEPTH: usize = 3;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CleanupReport {
    /// Expired clips whose file was deleted.
    pub removed: usize,
    /// Expired clips kept for the next run because the file could not be deleted.
    pub deferred: usize,
    /// Abandoned `.pcam-*.tmp.mp4` files moved into `recovered/`.
    pub recovered: usize,
    /// Files in `recovered/` deleted after the retention period.
    pub recovered_expired: usize,
}

enum FileRemoval {
    Removed,
    Missing,
    Failed,
    Unsafe,
}

/// Returns `<dir>/<stem>.mp4`, or `<dir>/<stem>-N.mp4` if that name is taken.
pub fn unique_recovered_path(dir: &Path, stem: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.mp4"));
    if fs::symlink_metadata(&first).is_err() {
        return first;
    }
    for n in 1..10_000u32 {
        let candidate = dir.join(format!("{stem}-{n}.mp4"));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    dir.join(format!("{stem}-{}.mp4", uuid::Uuid::new_v4().simple()))
}

pub fn count_recovered_files(video_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(video_dir.join(RECOVERED_DIR_NAME)) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            fs::symlink_metadata(e.path())
                .map(|m| m.is_file())
                .unwrap_or(false)
        })
        .count()
}

pub fn cleanup_expired_videos(
    db: &Database,
    video_dir: &Path,
    retention_days: u32,
) -> Result<CleanupReport, String> {
    let mut report = CleanupReport {
        recovered: recover_orphan_temps(video_dir),
        ..CleanupReport::default()
    };
    if retention_days == 0 {
        return Ok(report);
    }

    let capped_days = retention_days.min(MAX_RETENTION_DAYS);
    let cutoff_dt = Utc::now()
        .checked_sub_signed(ChronoDuration::days(i64::from(capped_days)))
        .ok_or_else(|| "คำนวณวันหมดอายุไม่สำเร็จ".to_string())?;
    let cutoff = cutoff_dt.to_rfc3339();

    // Delete the file first and the row only afterwards, so a locked file or an
    // unplugged drive keeps its row and is retried on the next run.
    for expired in db.list_expired_unpinned(&cutoff)? {
        let base = record_base_dir(&expired.base_dir, video_dir);
        match remove_video_file(&base, &expired.rel_path) {
            FileRemoval::Removed => {
                db.delete_video_row(expired.id, "retention_delete", "ลบไฟล์ตามระยะเก็บรักษา")?;
                report.removed += 1;
            }
            FileRemoval::Missing => {
                db.delete_video_row(
                    expired.id,
                    "retention_delete",
                    "ไม่พบไฟล์บนดิสก์ ลบเฉพาะข้อมูลในฐานข้อมูล",
                )?;
            }
            FileRemoval::Unsafe => {
                db.delete_video_row(
                    expired.id,
                    "retention_delete",
                    "เส้นทางไฟล์ไม่ปลอดภัย ลบเฉพาะข้อมูลในฐานข้อมูลโดยไม่แตะไฟล์",
                )?;
            }
            FileRemoval::Failed => {
                report.deferred += 1;
            }
        }
    }

    report.recovered_expired = cleanup_expired_recovered(video_dir, cutoff_dt.into());
    Ok(report)
}

fn remove_video_file(base: &Path, rel: &str) -> FileRemoval {
    let Some(clean_rel) = sanitize_rel_video_path(rel) else {
        return FileRemoval::Unsafe;
    };
    if validate_video_dir(base).is_err() {
        return FileRemoval::Unsafe;
    }
    // Base folder missing (e.g. external drive unplugged): retry later.
    let Ok(canon_base) = fs::canonicalize(base) else {
        return FileRemoval::Failed;
    };
    let full = canon_base.join(&clean_rel);
    match fs::symlink_metadata(&full) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            remove_sidecar(&canon_base, &full);
            return FileRemoval::Missing;
        }
        Err(_) => return FileRemoval::Failed,
        Ok(_) => {}
    }
    if !is_contained_regular_file(&canon_base, &full) {
        return FileRemoval::Unsafe;
    }
    if fs::remove_file(&full).is_err() {
        return FileRemoval::Failed;
    }
    remove_sidecar(&canon_base, &full);
    FileRemoval::Removed
}

fn remove_sidecar(canon_base: &Path, clip: &Path) {
    let sidecar = clip.with_extension("json");
    if is_contained_regular_file(canon_base, &sidecar) {
        let _ = fs::remove_file(sidecar);
    }
}

fn is_contained_regular_file(canon_base: &Path, path: &Path) -> bool {
    let Ok(sym_meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if sym_meta.file_type().is_symlink() || !sym_meta.is_file() {
        return false;
    }
    let Ok(canon_file) = fs::canonicalize(path) else {
        return false;
    };
    canon_file.starts_with(canon_base)
}

fn is_orphan_temp_name(name: &str) -> bool {
    name.starts_with(".pcam-") && name.ends_with(".tmp.mp4")
}

/// Moves `.pcam-*.tmp.mp4` files untouched for over an hour (left by a crash, power
/// loss, or a failed rename) into `<video_dir>/recovered/` instead of deleting them.
/// A temp file that is still being written is locked by the encoder and cannot be moved.
fn recover_orphan_temps(video_dir: &Path) -> usize {
    let mut found = Vec::new();
    collect_orphan_temps(video_dir, 0, &mut found);
    if found.is_empty() {
        return 0;
    }
    let target_dir = video_dir.join(RECOVERED_DIR_NAME);
    if fs::create_dir_all(&target_dir).is_err() {
        return 0;
    }
    let mut moved = 0usize;
    for path in found {
        let stem = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(|n| {
                n.trim_start_matches(".pcam-")
                    .trim_end_matches(".tmp.mp4")
                    .to_string()
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "clip".to_string());
        let target = unique_recovered_path(&target_dir, &format!("{stem}.partial"));
        if rename_with_retry(&path, &target).is_ok() {
            tracing::warn!("moved abandoned recording {:?} to {:?}", path, target);
            moved += 1;
        }
    }
    moved
}

fn collect_orphan_temps(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let is_recovered = path
                .file_name()
                .and_then(|s| s.to_str())
                .map(|n| n.eq_ignore_ascii_case(RECOVERED_DIR_NAME))
                .unwrap_or(false);
            if depth < MAX_TEMP_WALK_DEPTH && !is_recovered {
                collect_orphan_temps(&path, depth + 1, out);
            }
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !is_orphan_temp_name(name) {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if let Ok(age) = now.duration_since(modified) {
            if age > ORPHAN_TEMP_MAX_AGE {
                out.push(path);
            }
        }
    }
}

/// Applies the normal retention period to files in `recovered/` (by modification time).
fn cleanup_expired_recovered(video_dir: &Path, cutoff: SystemTime) -> usize {
    let dir = video_dir.join(RECOVERED_DIR_NAME);
    let Ok(entries) = fs::read_dir(&dir) else {
        return 0;
    };
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let is_mp4 = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("mp4"))
            .unwrap_or(false);
        let expired = meta.modified().map(|m| m < cutoff).unwrap_or(false);
        if is_mp4 && expired && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn spawn_retention_task(
    db: Arc<Database>,
    video_dir: Arc<RwLock<PathBuf>>,
    retention_days: u32,
) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(6 * 60 * 60));
        loop {
            interval.tick().await;
            let current_dir = match video_dir.read() {
                Ok(guard) => guard.clone(),
                Err(_) => {
                    tracing::error!("retention skipped: video_dir lock poisoned");
                    continue;
                }
            };
            let task_db = db.clone();
            let result = tokio::task::spawn_blocking(move || {
                cleanup_expired_videos(&task_db, &current_dir, retention_days)
            })
            .await;
            match result {
                Ok(Ok(report)) if report != CleanupReport::default() => {
                    tracing::info!("retention cleanup: {report:?}")
                }
                Ok(Ok(_)) => {}
                Ok(Err(err)) => tracing::warn!("retention cleanup error: {err}"),
                Err(err) => tracing::warn!("retention task failed: {err}"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::NewVideo;

    fn new_video(rel: &str, base: &Path, created: &str) -> NewVideo {
        NewVideo {
            order: "ORD".to_string(),
            operator: String::new(),
            station: String::new(),
            width: 1280,
            height: 720,
            fps: 30,
            duration_ms: 1000,
            bytes: 4,
            rel_path: rel.to_string(),
            base_dir: base.to_string_lossy().to_string(),
            created_at: created.to_string(),
            ended_at: created.to_string(),
            sha256: String::new(),
        }
    }

    #[test]
    fn cleanup_expired_videos_refuses_traversal_outside_base_dir() {
        let root = std::env::temp_dir().join(format!("packing-cam-ret-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let videos_dir = root.join("videos");
        let outside_dir = root.join("outside");
        fs::create_dir_all(&videos_dir).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();

        let outside_file = outside_dir.join("keep.mp4");
        fs::write(&outside_file, b"keep").unwrap();

        let db = Database::open_in_memory().unwrap();
        db.insert_video(&new_video(
            "../outside/keep.mp4",
            &videos_dir,
            "2020-01-01T00:00:00Z",
        ))
        .unwrap();

        let report = cleanup_expired_videos(&db, &videos_dir, 30).unwrap();
        assert_eq!(report.removed, 0);
        assert!(outside_file.exists());
        assert!(db.list_videos("", 10, 0).unwrap().is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_deletes_file_before_row_and_keeps_row_when_base_is_missing() {
        let root = std::env::temp_dir().join(format!("packing-cam-ret2-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let videos_dir = root.join("videos");
        let day = videos_dir.join("2020").join("01").join("01");
        fs::create_dir_all(&day).unwrap();
        fs::write(day.join("old.mp4"), b"old").unwrap();

        let db = Database::open_in_memory().unwrap();
        db.insert_video(&new_video("2020/01/01/old.mp4", &videos_dir, "2020-01-01T00:00:00Z"))
            .unwrap();
        // Lives on a drive that is not connected right now.
        let missing_base = root.join("unplugged-drive");
        db.insert_video(&new_video(
            "2020/01/01/away.mp4",
            &missing_base,
            "2020-01-01T00:00:00Z",
        ))
        .unwrap();

        let report = cleanup_expired_videos(&db, &videos_dir, 30).unwrap();
        assert_eq!(report.removed, 1);
        assert_eq!(report.deferred, 1);
        assert!(!day.join("old.mp4").exists());
        let rows = db.list_videos("", 10, 0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].rel_path, "2020/01/01/away.mp4");
        assert!(db.verify_audit_chain().unwrap().valid);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_expired_videos_handles_extreme_retention_days_without_panic() {
        let db = Database::open_in_memory().unwrap();
        let res = cleanup_expired_videos(&db, Path::new("/tmp/nonexistent-pcam-ret"), u32::MAX);
        assert!(res.is_ok());
    }

    #[test]
    fn orphan_temps_are_moved_to_recovered_not_deleted() {
        let root = std::env::temp_dir().join(format!("packing-cam-tmp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let day = root.join("2026").join("11").join("27");
        fs::create_dir_all(&day).unwrap();

        let foreign_tmp = day.join("other-app.tmp.mp4");
        let fresh_tmp = day.join(".pcam-ORD-2.tmp.mp4");
        let old_tmp = day.join(".pcam-ORD-1.tmp.mp4");
        fs::write(&foreign_tmp, b"x").unwrap();
        fs::write(&fresh_tmp, b"x").unwrap();
        fs::write(&old_tmp, b"partial").unwrap();
        fs::File::options()
            .write(true)
            .open(&old_tmp)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(2 * 60 * 60))
            .unwrap();

        assert_eq!(recover_orphan_temps(&root), 1);
        assert!(foreign_tmp.exists());
        assert!(fresh_tmp.exists());
        assert!(!old_tmp.exists());
        let recovered = root.join(RECOVERED_DIR_NAME).join("ORD-1.partial.mp4");
        assert_eq!(fs::read(&recovered).unwrap(), b"partial");
        assert_eq!(count_recovered_files(&root), 1);

        // Name collisions get a numeric suffix instead of overwriting.
        assert_eq!(
            unique_recovered_path(&root.join(RECOVERED_DIR_NAME), "ORD-1.partial"),
            root.join(RECOVERED_DIR_NAME).join("ORD-1.partial-1.mp4")
        );

        let _ = fs::remove_dir_all(&root);
    }
}

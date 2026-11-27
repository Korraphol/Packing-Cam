use crate::db::Database;
use chrono::{Duration as ChronoDuration, Utc};
use std::fs;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

const ORPHAN_TEMP_MAX_AGE: Duration = Duration::from_secs(60 * 60);

pub fn cleanup_expired_videos(
    db: &Database,
    video_dir: &Path,
    retention_days: u32,
) -> Result<usize, String> {
    let mut removed = cleanup_orphan_temps(video_dir);
    if retention_days == 0 {
        return Ok(removed);
    }

    let cutoff = (Utc::now() - ChronoDuration::days(i64::from(retention_days))).to_rfc3339();
    let expired_paths = db.delete_expired_unpinned(&cutoff)?;
    for (base_dir, rel) in expired_paths {
        let base = if base_dir.trim().is_empty() {
            video_dir
        } else {
            Path::new(&base_dir)
        };
        let full = base.join(&rel);
        if full.is_file() && fs::remove_file(&full).is_ok() {
            removed += 1;
        }
        let sidecar = full.with_extension("json");
        if sidecar.is_file() {
            let _ = fs::remove_file(sidecar);
        }
    }
    Ok(removed)
}

fn cleanup_orphan_temps(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0usize;
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            removed += cleanup_orphan_temps(&path);
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !(name.ends_with(".tmp.mp4") || name.ends_with(".source.webm")) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if let Ok(age) = now.duration_since(modified) {
            if age > ORPHAN_TEMP_MAX_AGE && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

pub fn spawn_retention_task(
    db: Arc<Database>,
    video_dir: Arc<RwLock<std::path::PathBuf>>,
    retention_days: u32,
) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(6 * 60 * 60));
        loop {
            interval.tick().await;
            let current_dir = video_dir
                .read()
                .map(|g| g.clone())
                .unwrap_or_else(|_| std::path::PathBuf::from("."));
            match cleanup_expired_videos(&db, &current_dir, retention_days) {
                Ok(n) if n > 0 => tracing::info!("retention cleanup removed {n} file(s)"),
                Ok(_) => {}
                Err(err) => tracing::warn!("retention cleanup error: {err}"),
            }
        }
    });
}

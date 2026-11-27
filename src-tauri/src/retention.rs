use crate::db::Database;
use crate::media_server::sanitize_rel_video_path;
use chrono::{Duration as ChronoDuration, Utc};
use std::fs;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

const ORPHAN_TEMP_MAX_AGE: Duration = Duration::from_secs(60 * 60);
const MAX_TEMP_WALK_DEPTH: usize = 3;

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
        let Some(clean_rel) = sanitize_rel_video_path(&rel) else {
            continue;
        };
        let base = if base_dir.trim().is_empty() {
            video_dir
        } else {
            Path::new(&base_dir)
        };
        let Ok(canon_base) = fs::canonicalize(base) else {
            continue;
        };
        let full = canon_base.join(&clean_rel);
        if is_contained_regular_file(&canon_base, &full) && fs::remove_file(&full).is_ok() {
            removed += 1;
        }
        let sidecar = full.with_extension("json");
        if is_contained_regular_file(&canon_base, &sidecar) {
            let _ = fs::remove_file(sidecar);
        }
    }
    Ok(removed)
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

fn cleanup_orphan_temps(dir: &Path) -> usize {
    cleanup_orphan_temps_depth(dir, 0)
}

fn cleanup_orphan_temps_depth(dir: &Path, depth: usize) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0usize;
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
            if depth < MAX_TEMP_WALK_DEPTH {
                removed += cleanup_orphan_temps_depth(&path, depth + 1);
            }
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !(name.ends_with(".tmp.mp4") || name.ends_with(".source.webm")) {
            continue;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::NewVideo;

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
        db.insert_video(&NewVideo {
            order: "ORD-EVIL".to_string(),
            operator: "".to_string(),
            station: "".to_string(),
            width: 1280,
            height: 720,
            fps: 30,
            duration_ms: 1000,
            bytes: 4,
            rel_path: "../outside/keep.mp4".to_string(),
            base_dir: videos_dir.to_string_lossy().to_string(),
            created_at: "2020-01-01T00:00:00Z".to_string(),
            sha256: String::new(),
        })
        .unwrap();

        let removed = cleanup_expired_videos(&db, &videos_dir, 30).unwrap();
        assert_eq!(removed, 0);
        assert!(outside_file.exists());

        let _ = fs::remove_dir_all(&root);
    }
}

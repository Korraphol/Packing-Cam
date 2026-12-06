use crate::commands::VideosChangedNotifier;
use crate::config::{
    disk_free_bytes, is_same_volume, rename_with_retry, validate_video_dir, AppConfig,
    MAX_RETENTION_DAYS,
};
use crate::db::{record_base_dir, Database, RECOVERED_DIR_NAME};
use crate::media_server::sanitize_rel_video_path;
use crate::recorder::{move_sidecar_file, remove_recording_sidecar, SIDECAR_SUFFIX};
use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveDate, Utc};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

const ORPHAN_TEMP_MAX_AGE: Duration = Duration::from_secs(60 * 60);
const MAX_TEMP_WALK_DEPTH: usize = 3;
/// Minimum clip age before low-disk cleanup may delete an unpinned clip (Owner Decision D5).
pub const LOW_DISK_MIN_AGE_DAYS: i64 = 3;
/// Hard per-run cap on clips deleted by low-disk cleanup to prevent runaway wipes.
pub const MAX_LOW_DISK_DELETIONS_PER_RUN: usize = 50;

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
    /// Orphan `.pcam-meta.json` sidecars and `.pcam-meta-*.tmp` files removed.
    pub orphan_sidecars_removed: usize,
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
            let path = e.path();
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if is_sidecar_name(name) || is_orphan_meta_temp_name(name) {
                return false;
            }
            fs::symlink_metadata(&path)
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
    let mut candidate_dirs: Vec<PathBuf> = vec![video_dir.to_path_buf()];
    let mut seen: HashSet<PathBuf> = HashSet::new();
    seen.insert(video_dir.to_path_buf());
    if let Ok(extra_dirs) = db.distinct_base_dirs() {
        for raw in extra_dirs {
            let dir = record_base_dir(&raw, video_dir);
            if seen.insert(dir.clone()) {
                candidate_dirs.push(dir);
            }
        }
    }
    let mut recovered = 0usize;
    for dir in &candidate_dirs {
        if dir.exists() {
            recovered += recover_orphan_temps(dir);
        }
    }

    let mut report = CleanupReport {
        recovered,
        ..CleanupReport::default()
    };
    if retention_days == 0 {
        for dir in &candidate_dirs {
            if dir.exists() {
                report.orphan_sidecars_removed += cleanup_orphan_sidecars(dir, None);
            }
        }
        return Ok(report);
    }

    let capped_days = retention_days.min(MAX_RETENTION_DAYS);
    let cutoff_dt = Utc::now()
        .checked_sub_signed(ChronoDuration::days(i64::from(capped_days)))
        .ok_or_else(|| "คำนวณวันหมดอายุไม่สำเร็จ".to_string())?;
    let cutoff = cutoff_dt.to_rfc3339();

    // Mark deleting=1 in an Immediate transaction (verifying pinned=0 and audit MAC)
    // BEFORE removing the file on disk so set_pinned cannot race with file deletion.
    // If file deletion fails, reset deleting=0 so the row is not left stuck.
    for expired in db.list_expired_unpinned(&cutoff)? {
        if !db.begin_delete_video(expired.id)? {
            tracing::warn!(
                "skipping expired video id={}: pinned, untrusted audit pin entry, or already deleting",
                expired.id
            );
            continue;
        }
        let base = record_base_dir(&expired.base_dir, video_dir);
        match remove_video_file(&base, &expired.rel_path) {
            FileRemoval::Removed => {
                if db.finish_delete_video_row(
                    expired.id,
                    "retention_delete",
                    "ลบไฟล์ตามระยะเก็บรักษา",
                )? {
                    report.removed += 1;
                } else {
                    tracing::warn!(
                        "finish_delete_video_row returned false after deleting file for video id={}",
                        expired.id
                    );
                }
            }
            FileRemoval::Missing => {
                if !db.finish_delete_video_row(
                    expired.id,
                    "retention_delete",
                    "ไม่พบไฟล์บนดิสก์ ลบเฉพาะข้อมูลในฐานข้อมูล",
                )? {
                    tracing::warn!(
                        "finish_delete_video_row returned false for missing video id={}",
                        expired.id
                    );
                }
            }
            FileRemoval::Unsafe => {
                if !db.finish_delete_video_row(
                    expired.id,
                    "retention_delete",
                    "เส้นทางไฟล์ไม่ปลอดภัย ลบเฉพาะข้อมูลในฐานข้อมูลโดยไม่แตะไฟล์",
                )? {
                    tracing::warn!(
                        "finish_delete_video_row returned false for unsafe video id={}",
                        expired.id
                    );
                }
            }
            FileRemoval::Failed => {
                if let Err(err) = db.abort_delete_video(expired.id) {
                    tracing::warn!(
                        "failed to clear deleting flag for deferred video id={}: {err}",
                        expired.id
                    );
                }
                report.deferred += 1;
            }
        }
    }

    let cutoff_sys: SystemTime = cutoff_dt.into();
    for dir in &candidate_dirs {
        if dir.exists() {
            report.orphan_sidecars_removed += cleanup_orphan_sidecars(dir, Some(cutoff_sys));
        }
    }
    let (recovered_expired, recovered_sidecars) = cleanup_expired_recovered(video_dir, cutoff_sys);
    report.recovered_expired = recovered_expired;
    report.orphan_sidecars_removed += recovered_sidecars;
    Ok(report)
}

fn is_eligible_for_low_disk_deletion(
    created_at: &str,
    now_utc: DateTime<Utc>,
    today_local: NaiveDate,
) -> bool {
    let Ok(parsed) = DateTime::parse_from_rfc3339(created_at.trim()) else {
        return false;
    };
    let created_utc = parsed.with_timezone(&Utc);
    let age = now_utc.signed_duration_since(created_utc);
    if age < ChronoDuration::days(LOW_DISK_MIN_AGE_DAYS) {
        return false;
    }
    let created_local_date = created_utc.with_timezone(&Local).date_naive();
    created_local_date != today_local
}

/// Opt-in cleanup when free disk space drops below `min_free_gb` (0 = disabled).
/// Enforces four safeguards:
/// 1. Only deletes clips located on the same drive/volume as `video_dir`.
/// 2. Only deletes unpinned clips at least 3 days old AND never from today's local date.
/// 3. Caps deletions per run at [`MAX_LOW_DISK_DELETIONS_PER_RUN`].
/// 4. Stops immediately if free space does not increase after deleting a clip.
pub fn cleanup_for_low_disk(
    db: &Database,
    video_dir: &Path,
    min_free_gb: u32,
) -> Result<usize, String> {
    let now = Utc::now();
    let today_local = Local::now().date_naive();
    cleanup_for_low_disk_with(
        db,
        video_dir,
        min_free_gb,
        now,
        today_local,
        MAX_LOW_DISK_DELETIONS_PER_RUN,
        disk_free_bytes,
        is_same_volume,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn cleanup_for_low_disk_with<FDisk, FVol>(
    db: &Database,
    video_dir: &Path,
    min_free_gb: u32,
    now: DateTime<Utc>,
    today_local: NaiveDate,
    max_deletions: usize,
    mut disk_free_fn: FDisk,
    mut same_volume_fn: FVol,
) -> Result<usize, String>
where
    FDisk: FnMut(&Path) -> Option<u64>,
    FVol: FnMut(&Path, &Path) -> bool,
{
    if min_free_gb == 0 || max_deletions == 0 {
        return Ok(0);
    }
    let threshold = u64::from(min_free_gb)
        .saturating_mul(1024)
        .saturating_mul(1024)
        .saturating_mul(1024);

    let Some(mut current_free) = disk_free_fn(video_dir) else {
        return Ok(0);
    };
    if current_free >= threshold {
        return Ok(0);
    }

    // Generous SQL upper bound (accounts for any RFC3339 timezone offset up to ±14h);
    // exact age >= 3 days and local-date != today are enforced in Rust below.
    let sql_cutoff = (now - ChronoDuration::days(LOW_DISK_MIN_AGE_DAYS - 1)).to_rfc3339();
    let mut removed = 0usize;
    let mut cursor_created_at: Option<String> = None;
    let mut cursor_id: i64 = 0;

    while removed < max_deletions && current_free < threshold {
        let batch = db.list_oldest_unpinned_before(
            &sql_cutoff,
            cursor_created_at.as_deref(),
            cursor_id,
            20,
        )?;
        if batch.is_empty() {
            break;
        }

        for item in batch {
            cursor_created_at = Some(item.created_at.clone());
            cursor_id = item.id;

            if removed >= max_deletions || current_free >= threshold {
                break;
            }
            if !is_eligible_for_low_disk_deletion(&item.created_at, now, today_local) {
                continue;
            }
            let base = record_base_dir(&item.base_dir, video_dir);
            if !same_volume_fn(&base, video_dir) {
                continue;
            }
            if !db.begin_delete_video(item.id)? {
                tracing::warn!(
                    "low-disk cleanup skipping video id={}: pinned, untrusted audit pin entry, or already deleting",
                    item.id
                );
                continue;
            }

            let free_before = disk_free_fn(video_dir);
            match remove_video_file(&base, &item.rel_path) {
                FileRemoval::Removed => {
                    if db.finish_delete_video_row(
                        item.id,
                        "disk_pressure_delete",
                        "ลบคลิปเก่าสุดอัตโนมัติเนื่องจากพื้นที่ดิสก์ต่ำกว่าเกณฑ์",
                    )? {
                        removed += 1;
                        let free_after = disk_free_fn(video_dir);
                        match (free_before, free_after) {
                            (Some(before), Some(after)) => {
                                current_free = after;
                                if after >= threshold {
                                    return Ok(removed);
                                }
                                if after <= before {
                                    tracing::warn!(
                                        "low-disk cleanup stopping immediately: free space did not increase after deleting video id={} (before={}, after={})",
                                        item.id,
                                        before,
                                        after
                                    );
                                    return Ok(removed);
                                }
                            }
                            _ => {
                                tracing::warn!(
                                    "low-disk cleanup stopping immediately: could not measure free space after deleting video id={}",
                                    item.id
                                );
                                return Ok(removed);
                            }
                        }
                    } else {
                        tracing::warn!(
                            "low-disk cleanup: finish_delete_video_row returned false for video id={}",
                            item.id
                        );
                    }
                }
                FileRemoval::Missing | FileRemoval::Unsafe => {
                    if !db.finish_delete_video_row(
                        item.id,
                        "disk_pressure_delete",
                        "ลบข้อมูลคลิปที่ไม่มีไฟล์/เส้นทางไม่ปลอดภัยเนื่องจากพื้นที่ดิสก์ต่ำ",
                    )? {
                        tracing::warn!(
                            "low-disk cleanup: finish_delete_video_row returned false for missing/unsafe video id={}",
                            item.id
                        );
                    }
                }
                FileRemoval::Failed => {
                    if let Err(err) = db.abort_delete_video(item.id) {
                        tracing::warn!(
                            "low-disk cleanup failed to clear deleting flag for video id={}: {err}",
                            item.id
                        );
                    }
                }
            }
        }
    }

    Ok(removed)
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
    prune_empty_date_dirs(&canon_base, &full);
    FileRemoval::Removed
}

/// Removes empty `DD`, `MM`, `YYYY` parent folders left behind after a clip is deleted.
fn prune_empty_date_dirs(canon_base: &Path, removed_file: &Path) {
    let mut cursor = removed_file.parent();
    for _ in 0..3 {
        let Some(dir) = cursor else { break };
        if dir == canon_base || !dir.starts_with(canon_base) {
            break;
        }
        if dir
            .file_name()
            .and_then(|s| s.to_str())
            .map(|n| n.eq_ignore_ascii_case(RECOVERED_DIR_NAME))
            .unwrap_or(false)
        {
            break;
        }
        if fs::remove_dir(dir).is_err() {
            break;
        }
        cursor = dir.parent();
    }
}

fn remove_sidecar(canon_base: &Path, clip: &Path) {
    let sidecar = clip.with_extension("json");
    if is_contained_regular_file(canon_base, &sidecar) {
        let _ = fs::remove_file(sidecar);
    }
    if let Some(stem) = clip.file_stem().and_then(|s| s.to_str()) {
        let pcam_sidecar = clip.with_file_name(format!("{stem}.pcam-meta.json"));
        if is_contained_regular_file(canon_base, &pcam_sidecar) {
            let _ = fs::remove_file(pcam_sidecar);
        }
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

fn is_sidecar_name(name: &str) -> bool {
    name.ends_with(SIDECAR_SUFFIX) && name.len() > SIDECAR_SUFFIX.len()
}

fn is_orphan_meta_temp_name(name: &str) -> bool {
    name.starts_with(".pcam-meta-") && name.ends_with(".tmp")
}

/// Moves `.pcam-*.tmp.mp4` files untouched for over an hour (left by a crash, power
/// loss, or a failed rename) into `<video_dir>/recovered/` instead of deleting them.
/// Also moves any matching `<stem>.pcam-meta.json` sidecar alongside it (T31).
/// A temp file that is still being written is locked by the encoder and cannot be moved.
fn recover_orphan_temps(video_dir: &Path) -> usize {
    let Ok(canon_base) = fs::canonicalize(video_dir) else {
        return 0;
    };
    let mut found = Vec::new();
    collect_orphan_temps(&canon_base, 0, &mut found);
    if found.is_empty() {
        return 0;
    }
    let target_dir = canon_base.join(RECOVERED_DIR_NAME);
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
        let src_sidecar = path.with_file_name(format!("{stem}{SIDECAR_SUFFIX}"));
        let target = unique_recovered_path(&target_dir, &format!("{stem}.partial"));
        if rename_with_retry(&path, &target).is_ok() {
            if is_contained_regular_file(&canon_base, &src_sidecar) {
                move_sidecar_file(&src_sidecar, &target);
            }
            prune_empty_date_dirs(&canon_base, &path);
            tracing::warn!("moved abandoned recording {:?} to {:?}", path, target);
            moved += 1;
        }
    }
    moved
}

/// Removes orphan `.pcam-meta.json` sidecars (no matching `.mp4` or older than retention)
/// and stale `.pcam-meta-*.tmp` files, then prunes any emptied date folders (T31).
fn cleanup_orphan_sidecars(video_dir: &Path, retention_cutoff: Option<SystemTime>) -> usize {
    let Ok(canon_base) = fs::canonicalize(video_dir) else {
        return 0;
    };
    let mut candidates = Vec::new();
    collect_orphan_sidecars(&canon_base, 0, retention_cutoff, &mut candidates);
    let mut removed = 0usize;
    for path in candidates {
        if is_contained_regular_file(&canon_base, &path) && fs::remove_file(&path).is_ok() {
            prune_empty_date_dirs(&canon_base, &path);
            removed += 1;
        }
    }
    removed
}

fn collect_orphan_sidecars(
    dir: &Path,
    depth: usize,
    retention_cutoff: Option<SystemTime>,
    out: &mut Vec<PathBuf>,
) {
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
                collect_orphan_sidecars(&path, depth + 1, retention_cutoff, out);
            }
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let age_over_grace = now
            .duration_since(modified)
            .map(|age| age > ORPHAN_TEMP_MAX_AGE)
            .unwrap_or(false);
        let expired = retention_cutoff.is_some_and(|cutoff| modified < cutoff);

        if is_orphan_meta_temp_name(name) {
            if age_over_grace || expired {
                out.push(path);
            }
            continue;
        }
        if let Some(stem) = name.strip_suffix(SIDECAR_SUFFIX) {
            if stem.is_empty() {
                continue;
            }
            if expired {
                out.push(path);
                continue;
            }
            if age_over_grace {
                let matching_mp4 = path.with_file_name(format!("{stem}.mp4"));
                let matching_tmp = path.with_file_name(format!(".pcam-{stem}.tmp.mp4"));
                if fs::symlink_metadata(&matching_mp4).is_err()
                    && fs::symlink_metadata(&matching_tmp).is_err()
                {
                    out.push(path);
                }
            }
        }
    }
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

/// Applies the normal retention period to files in `recovered/` (by modification time),
/// and cleans up sidecars / `.pcam-meta-*.tmp` files in `recovered/` (T31).
fn cleanup_expired_recovered(video_dir: &Path, cutoff: SystemTime) -> (usize, usize) {
    let dir = video_dir.join(RECOVERED_DIR_NAME);
    let Ok(entries) = fs::read_dir(&dir) else {
        return (0, 0);
    };
    let now = SystemTime::now();
    let mut removed_mp4 = 0usize;
    let mut removed_sidecars = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let is_mp4 = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("mp4"))
            .unwrap_or(false);
        let expired = meta.modified().map(|m| m < cutoff).unwrap_or(false);
        if is_mp4 && expired && fs::remove_file(&path).is_ok() {
            remove_recording_sidecar(&path);
            removed_mp4 += 1;
            continue;
        }
        let age_over_grace = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .map(|age| age > ORPHAN_TEMP_MAX_AGE)
            .unwrap_or(false);
        if is_orphan_meta_temp_name(name) && (expired || age_over_grace) {
            if fs::remove_file(&path).is_ok() {
                removed_sidecars += 1;
            }
            continue;
        }
        if let Some(stem) = name.strip_suffix(SIDECAR_SUFFIX) {
            if !stem.is_empty() {
                let matching_mp4 = path.with_file_name(format!("{stem}.mp4"));
                let no_mp4 = fs::symlink_metadata(&matching_mp4).is_err();
                if (expired || (no_mp4 && age_over_grace)) && fs::remove_file(&path).is_ok() {
                    removed_sidecars += 1;
                }
            }
        }
    }
    (removed_mp4, removed_sidecars)
}

pub fn spawn_retention_task(
    db: Arc<Database>,
    config: Arc<Mutex<AppConfig>>,
    videos_changed: Arc<VideosChangedNotifier>,
) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(6 * 60 * 60));
        loop {
            interval.tick().await;
            let (current_dir, retention_days, min_free_gb) = match config.lock() {
                Ok(guard) => (
                    guard.video_dir.clone(),
                    guard.retention_days,
                    guard.auto_cleanup_min_free_gb,
                ),
                Err(_) => {
                    tracing::error!("retention skipped: config lock poisoned");
                    continue;
                }
            };
            let task_db = db.clone();
            let result = tokio::task::spawn_blocking(move || {
                let report = cleanup_expired_videos(&task_db, &current_dir, retention_days)?;
                let disk_removed = cleanup_for_low_disk(&task_db, &current_dir, min_free_gb)?;
                Ok::<_, String>((report, disk_removed))
            })
            .await;
            match result {
                Ok(Ok((report, disk_removed)))
                    if report != CleanupReport::default() || disk_removed > 0 =>
                {
                    tracing::info!(
                        "retention cleanup: {report:?}, low_disk_removed={disk_removed}"
                    );
                    if report.removed > 0 || disk_removed > 0 {
                        videos_changed.notify("retention_cleanup");
                    }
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

    #[test]
    fn cleanup_prunes_empty_date_dirs_and_respects_audit_pin_and_recovers_old_base() {
        let root = std::env::temp_dir().join(format!("packing-cam-ret3-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let videos_a = root.join("videosA");
        let videos_b = root.join("videosB");
        let day_a = videos_a.join("2020").join("01").join("01");
        let day_b = videos_b.join("2020").join("02").join("02");
        fs::create_dir_all(&day_a).unwrap();
        fs::create_dir_all(&day_b).unwrap();

        let expired_mp4 = day_a.join("expired.mp4");
        let tampered_pin_mp4 = day_a.join("tampered-pin.mp4");
        let old_tmp_in_b = day_b.join(".pcam-OLD-B.tmp.mp4");
        fs::write(&expired_mp4, b"old").unwrap();
        fs::write(&tampered_pin_mp4, b"pinned").unwrap();
        fs::write(&old_tmp_in_b, b"partial-b").unwrap();
        fs::File::options()
            .write(true)
            .open(&old_tmp_in_b)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(2 * 60 * 60))
            .unwrap();

        let db = Database::open_in_memory().unwrap();
        db.insert_video(&new_video(
            "2020/01/01/expired.mp4",
            &videos_a,
            "2020-01-01T00:00:00Z",
        ))
        .unwrap();
        let pinned = db
            .insert_video(&new_video(
                "2020/01/01/tampered-pin.mp4",
                &videos_a,
                "2020-01-01T00:00:00Z",
            ))
            .unwrap();
        db.set_pinned(pinned.id, true).unwrap();
        // Flip pinned=0 via direct SQLite update (e.g. tampering) -> audit log still blocks delete.
        db.force_unpin_for_test(pinned.id);
        db.insert_video(&new_video(
            "2020/02/02/keep-b.mp4",
            &videos_b,
            "2026-11-30T00:00:00Z",
        ))
        .unwrap();
        fs::write(day_b.join("keep-b.mp4"), b"keep").unwrap();

        // Test pruning on a single-clip folder (both legacy 3-level and CCTV 2-level).
        let prune_dir = root.join("prune");
        let prune_day = prune_dir.join("2020").join("03").join("04");
        fs::create_dir_all(&prune_day).unwrap();
        fs::write(prune_day.join("only.mp4"), b"x").unwrap();
        assert!(matches!(
            remove_video_file(&prune_dir, "2020/03/04/only.mp4"),
            FileRemoval::Removed
        ));
        assert!(!prune_dir.join("2020").exists());
        assert!(prune_dir.exists());

        let cctv_day = prune_dir.join("2026-12_December").join("2026-12-01");
        fs::create_dir_all(&cctv_day).unwrap();
        fs::write(cctv_day.join("only.mp4"), b"x").unwrap();
        assert!(matches!(
            remove_video_file(&prune_dir, "2026-12_December/2026-12-01/only.mp4"),
            FileRemoval::Removed
        ));
        assert!(!prune_dir.join("2026-12_December").exists());
        assert!(prune_dir.exists());

        // Now run cleanup with videos_a as primary; videos_b orphan temp should also recover.
        let report = cleanup_expired_videos(&db, &videos_a, 30).unwrap();
        assert_eq!(report.removed, 1);
        assert_eq!(report.recovered, 1);
        assert!(!expired_mp4.exists());
        assert!(tampered_pin_mp4.exists());
        assert!(!old_tmp_in_b.exists());
        assert!(videos_b
            .join(RECOVERED_DIR_NAME)
            .join("OLD-B.partial.mp4")
            .exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn deferred_file_failure_clears_deleting_flag_so_pin_still_works() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-ret-abort-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let videos_dir = root.join("videos");
        fs::create_dir_all(&videos_dir).unwrap();
        let missing_base = root.join("unplugged-drive");

        let db = Database::open_in_memory().unwrap();
        let rec = db
            .insert_video(&new_video(
                "2020/01/01/away.mp4",
                &missing_base,
                "2020-01-01T00:00:00Z",
            ))
            .unwrap();

        let report = cleanup_expired_videos(&db, &videos_dir, 30).unwrap();
        assert_eq!(report.deferred, 1);
        assert_eq!(report.removed, 0);
        // Because abort_delete_video reset deleting=0, pinning must succeed now!
        db.set_pinned(rec.id, true).unwrap();

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_expired_refuses_forged_unpin_audit_row() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-ret-forge-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let videos_dir = root.join("videos");
        let day = videos_dir.join("2020").join("01").join("01");
        fs::create_dir_all(&day).unwrap();
        let mp4 = day.join("keep.mp4");
        fs::write(&mp4, b"evidence").unwrap();

        let db = Database::open_in_memory().unwrap();
        let rec = db
            .insert_video(&new_video(
                "2020/01/01/keep.mp4",
                &videos_dir,
                "2020-01-01T00:00:00Z",
            ))
            .unwrap();
        db.set_pinned(rec.id, true).unwrap();
        db.force_unpin_for_test(rec.id);
        db.insert_forged_audit_unpin_for_test(rec.id, &rec.rel_path);

        let report = cleanup_expired_videos(&db, &videos_dir, 30).unwrap();
        assert_eq!(report.removed, 0);
        assert!(mp4.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn low_disk_cleanup_enforces_same_volume_and_min_3_days_and_never_today() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-lowdisk-1-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let drive_d = root.join("drive_d");
        let drive_e = root.join("drive_e");
        let day_d = drive_d.join("2026-12_December").join("2026-12-01");
        let day_e = drive_e.join("2026-11_November").join("2026-11-20");
        fs::create_dir_all(&day_d).unwrap();
        fs::create_dir_all(&day_e).unwrap();

        let now = DateTime::parse_from_rfc3339("2026-12-04T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let today_local = now.with_timezone(&Local).date_naive();

        let db = Database::open_in_memory().unwrap();

        // 25 very old clips on Drive E (different volume) -> MUST ALL BE SKIPPED,
        // and cursor pagination must move past them to reach Drive D clips!
        for i in 0..25 {
            let rel = format!("2026-11_November/2026-11-20/other-{i:02}.mp4");
            fs::write(drive_e.join(&rel), b"other-drive").unwrap();
            db.insert_video(&new_video(&rel, &drive_e, "2026-11-20T00:00:00Z"))
                .unwrap();
        }

        // Eligible on Drive D: exactly 3 days old (2026-12-01T12:00:00Z).
        let eligible_rel = "2026-12_December/2026-12-01/eligible-3d.mp4";
        fs::write(drive_d.join(eligible_rel), b"old-enough").unwrap();
        db.insert_video(&new_video(eligible_rel, &drive_d, "2026-12-01T12:00:00Z"))
            .unwrap();

        // Too recent on Drive D: 2 days 23 hours old -> MUST NOT be deleted.
        let too_new_rel = "2026-12_December/2026-12-01/recent-2d23h.mp4";
        fs::write(drive_d.join(too_new_rel), b"too-new").unwrap();
        db.insert_video(&new_video(too_new_rel, &drive_d, "2026-12-01T13:00:00Z"))
            .unwrap();

        // Today's clip on Drive D -> MUST NOT be deleted.
        let today_rel = "2026-12_December/2026-12-01/today.mp4";
        fs::write(drive_d.join(today_rel), b"today").unwrap();
        db.insert_video(&new_video(today_rel, &drive_d, "2026-12-04T08:00:00Z"))
            .unwrap();

        let free_bytes = std::cell::Cell::new(10 * 1024 * 1024 * 1024u64); // 10 GB
        let removed = cleanup_for_low_disk_with(
            &db,
            &drive_d,
            50, // threshold 50 GB
            now,
            today_local,
            MAX_LOW_DISK_DELETIONS_PER_RUN,
            |_| {
                let current = free_bytes.get();
                // Simulate freeing 1 GB whenever a file is actually gone.
                let expected = if drive_d.join(eligible_rel).exists() {
                    current
                } else {
                    11 * 1024 * 1024 * 1024u64
                };
                free_bytes.set(expected);
                Some(expected)
            },
            |base, target| base == target,
        )
        .unwrap();

        assert_eq!(removed, 1);
        assert!(!drive_d.join(eligible_rel).exists());
        assert!(drive_d.join(too_new_rel).exists());
        assert!(drive_d.join(today_rel).exists());
        // All 25 clips on Drive E are untouched!
        for i in 0..25 {
            let rel = format!("2026-11_November/2026-11-20/other-{i:02}.mp4");
            assert!(drive_e.join(rel).exists());
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn low_disk_cleanup_enforces_per_run_cap() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-lowdisk-cap-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let drive_d = root.join("drive_d");
        let day = drive_d.join("2026-11_November").join("2026-11-01");
        fs::create_dir_all(&day).unwrap();

        let now = DateTime::parse_from_rfc3339("2026-12-04T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let today_local = now.with_timezone(&Local).date_naive();

        let db = Database::open_in_memory().unwrap();
        for i in 0..55 {
            let rel = format!("2026-11_November/2026-11-01/clip-{i:03}.mp4");
            fs::write(drive_d.join(&rel), b"data").unwrap();
            db.insert_video(&new_video(&rel, &drive_d, "2026-11-01T00:00:00Z"))
                .unwrap();
        }

        // Simulate free space increasing by 100 MB per deleted file (still below 50 GB).
        let removed = cleanup_for_low_disk_with(
            &db,
            &drive_d,
            50,
            now,
            today_local,
            MAX_LOW_DISK_DELETIONS_PER_RUN,
            |_| {
                let remaining = fs::read_dir(&day).map(|d| d.count()).unwrap_or(0) as u64;
                let deleted = 55u64.saturating_sub(remaining);
                Some(1024 * 1024 * 1024 + deleted * 100 * 1024 * 1024)
            },
            |_, _| true,
        )
        .unwrap();

        assert_eq!(removed, MAX_LOW_DISK_DELETIONS_PER_RUN);
        assert_eq!(db.list_videos("", 100, 0).unwrap().len(), 5);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn low_disk_cleanup_stops_immediately_when_free_space_does_not_increase() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-lowdisk-stuck-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let drive_d = root.join("drive_d");
        let day = drive_d.join("2026-11_November").join("2026-11-01");
        fs::create_dir_all(&day).unwrap();

        let now = DateTime::parse_from_rfc3339("2026-12-04T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let today_local = now.with_timezone(&Local).date_naive();

        let db = Database::open_in_memory().unwrap();
        for i in 0..5 {
            let rel = format!("2026-11_November/2026-11-01/clip-{i}.mp4");
            fs::write(drive_d.join(&rel), b"data").unwrap();
            db.insert_video(&new_video(&rel, &drive_d, "2026-11-01T00:00:00Z"))
                .unwrap();
        }

        // Free space stays stuck at 5 GB even after deleting the first clip -> MUST stop after 1!
        let removed = cleanup_for_low_disk_with(
            &db,
            &drive_d,
            50,
            now,
            today_local,
            MAX_LOW_DISK_DELETIONS_PER_RUN,
            |_| Some(5 * 1024 * 1024 * 1024),
            |_, _| true,
        )
        .unwrap();

        assert_eq!(removed, 1);
        assert_eq!(db.list_videos("", 10, 0).unwrap().len(), 4);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn orphan_temp_moves_matching_sidecar_to_recovered_and_does_not_double_count() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-tmp-sidecar-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let day = root.join("2026").join("11").join("27");
        fs::create_dir_all(&day).unwrap();

        let stem = "2026-11-27_10-00-00_ORD-1_abcd1234";
        let old_tmp = day.join(format!(".pcam-{stem}.tmp.mp4"));
        let sidecar = day.join(format!("{stem}.pcam-meta.json"));
        fs::write(&old_tmp, b"partial-mp4").unwrap();
        fs::write(&sidecar, br#"{"order_code":"ORD#1","operator":"op","station":"st","started_at":"2026-11-27T03:00:00Z"}"#).unwrap();
        fs::File::options()
            .write(true)
            .open(&old_tmp)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(2 * 60 * 60))
            .unwrap();

        assert_eq!(recover_orphan_temps(&root), 1);
        assert!(!old_tmp.exists());
        assert!(!sidecar.exists());
        assert!(
            !root.join("2026").exists(),
            "empty date folders should be pruned after moving orphan temp + sidecar"
        );

        let recovered_mp4 = root.join(RECOVERED_DIR_NAME).join(format!("{stem}.partial.mp4"));
        let recovered_sidecar = root
            .join(RECOVERED_DIR_NAME)
            .join(format!("{stem}.partial.pcam-meta.json"));
        assert!(recovered_mp4.is_file());
        assert!(recovered_sidecar.is_file());
        assert_eq!(count_recovered_files(&root), 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_removes_orphan_and_expired_sidecars_and_meta_temps_and_prunes_dirs() {
        let root = std::env::temp_dir().join(format!(
            "packing-cam-ret-sidecar-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&root);
        let videos_dir = root.join("videos");
        let empty_day = videos_dir.join("2026-12_December").join("2026-12-01");
        let active_day = videos_dir.join("2026-12_December").join("2026-12-05");
        let recovered_dir = videos_dir.join(RECOVERED_DIR_NAME);
        fs::create_dir_all(&empty_day).unwrap();
        fs::create_dir_all(&active_day).unwrap();
        fs::create_dir_all(&recovered_dir).unwrap();

        let two_hours_ago = SystemTime::now() - Duration::from_secs(2 * 60 * 60);
        let forty_days_ago = SystemTime::now() - Duration::from_secs(40 * 24 * 60 * 60);

        // 1. Orphan sidecar (no .mp4, no .tmp.mp4, older than 1h) + stale .pcam-meta-*.tmp in empty_day.
        let orphan_sidecar = empty_day.join("orphan.pcam-meta.json");
        let stale_meta_tmp = empty_day.join(".pcam-meta-1234abcd.tmp");
        fs::write(&orphan_sidecar, b"{}").unwrap();
        fs::write(&stale_meta_tmp, b"{}").unwrap();
        fs::File::options()
            .write(true)
            .open(&orphan_sidecar)
            .unwrap()
            .set_modified(two_hours_ago)
            .unwrap();
        fs::File::options()
            .write(true)
            .open(&stale_meta_tmp)
            .unwrap()
            .set_modified(two_hours_ago)
            .unwrap();

        // 2. Live sidecar whose recording .tmp.mp4 is currently active (fresh) -> MUST BE KEPT.
        let live_tmp = active_day.join(".pcam-live.tmp.mp4");
        let live_sidecar = active_day.join("live.pcam-meta.json");
        fs::write(&live_tmp, b"recording").unwrap();
        fs::write(&live_sidecar, b"{}").unwrap();

        // 3. Fresh sidecar with matching keep.mp4 -> MUST BE KEPT.
        let keep_mp4 = active_day.join("keep.mp4");
        let keep_sidecar = active_day.join("keep.pcam-meta.json");
        fs::write(&keep_mp4, b"mp4").unwrap();
        fs::write(&keep_sidecar, b"{}").unwrap();

        // 4. Expired sidecar (older than retention) -> MUST BE REMOVED so PII doesn't outlive retention.
        let expired_sidecar = active_day.join("very-old.pcam-meta.json");
        fs::write(&expired_sidecar, b"{}").unwrap();
        fs::File::options()
            .write(true)
            .open(&expired_sidecar)
            .unwrap()
            .set_modified(forty_days_ago)
            .unwrap();

        // 5. Expired clip + sidecar in recovered/ + orphan sidecar in recovered/.
        let rec_old_mp4 = recovered_dir.join("old.incomplete.mp4");
        let rec_old_sidecar = recovered_dir.join("old.incomplete.pcam-meta.json");
        let rec_orphan_sidecar = recovered_dir.join("gone.incomplete.pcam-meta.json");
        fs::write(&rec_old_mp4, b"old-partial").unwrap();
        fs::write(&rec_old_sidecar, b"{}").unwrap();
        fs::write(&rec_orphan_sidecar, b"{}").unwrap();
        fs::File::options()
            .write(true)
            .open(&rec_old_mp4)
            .unwrap()
            .set_modified(forty_days_ago)
            .unwrap();
        fs::File::options()
            .write(true)
            .open(&rec_orphan_sidecar)
            .unwrap()
            .set_modified(two_hours_ago)
            .unwrap();

        let db = Database::open_in_memory().unwrap();
        let report = cleanup_expired_videos(&db, &videos_dir, 30).unwrap();

        assert!(!orphan_sidecar.exists());
        assert!(!stale_meta_tmp.exists());
        assert!(
            !empty_day.exists(),
            "empty date folder should be deleted after orphan sidecar cleanup"
        );
        assert!(live_tmp.exists());
        assert!(live_sidecar.exists());
        assert!(keep_mp4.exists());
        assert!(keep_sidecar.exists());
        assert!(!expired_sidecar.exists());
        assert!(!rec_old_mp4.exists());
        assert!(!rec_old_sidecar.exists());
        assert!(!rec_orphan_sidecar.exists());
        assert_eq!(report.recovered_expired, 1);
        assert_eq!(report.orphan_sidecars_removed, 4);

        let _ = fs::remove_dir_all(&root);
    }
}

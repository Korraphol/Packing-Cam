use super::{clip_chars, now_rfc3339, session_id, strip_controls, write_file_atomically};
use crate::config::{incidents_dir, session_marker_path};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use tauri::Emitter;

pub const EVENT_APP_INCIDENT: &str = "app-incident";

pub const KIND_MANUAL: &str = "manual";
pub const KIND_PANIC: &str = "panic";
pub const KIND_UNCLEAN_EXIT: &str = "unclean_exit";
pub const KIND_HANG: &str = "hang";
pub const KIND_UI_ERROR: &str = "ui_error";
pub const KIND_STARTUP_FAILURE: &str = "startup_failure";

pub const ALLOWED_KINDS: [&str; 6] = [
    KIND_MANUAL,
    KIND_PANIC,
    KIND_STARTUP_FAILURE,
    KIND_HANG,
    KIND_UNCLEAN_EXIT,
    KIND_UI_ERROR,
];

pub(crate) const MAX_PENDING_INCIDENTS: usize = 20;
const MAX_INCIDENT_FILE_BYTES: u64 = 64 * 1024;
const MAX_SUMMARY_CHARS: usize = 300;
const MAX_DETAILS_CHARS: usize = 12_000;
const MAX_UI_ERRORS_PER_SESSION: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Incident {
    pub id: String,
    pub kind: String,
    pub occurred_at: String,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub session_id: String,
    pub summary: String,
    #[serde(default)]
    pub details: String,
    #[serde(default)]
    pub recovered: bool,
}

impl Incident {
    /// Returns true only when this incident is a hang that already recovered before exit.
    pub fn is_recovered_hang(&self) -> bool {
        self.kind == KIND_HANG
            && (self.recovered || self.details.contains("กลับมาตอบสนองแล้ว"))
    }
}

pub fn is_valid_incident_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub(crate) fn write_incident_in(dir: &Path, incident: &Incident) -> Result<(), String> {
    if !is_valid_incident_id(&incident.id) {
        return Err("incident id ไม่ถูกต้อง".to_string());
    }
    let bytes = serde_json::to_vec_pretty(incident).map_err(|e| e.to_string())?;
    write_file_atomically(dir, &format!("{}.json", incident.id), &bytes).map(|_| ())
}

pub fn record_incident_in(
    dir: &Path,
    kind: &str,
    summary: &str,
    details: &str,
) -> Result<Incident, String> {
    let kind = if ALLOWED_KINDS.contains(&kind) {
        kind
    } else {
        KIND_MANUAL
    };
    let suffix = &uuid::Uuid::new_v4().simple().to_string()[..8];
    let incident = Incident {
        id: format!(
            "{}-{}-{suffix}",
            Local::now().format("%Y%m%d-%H%M%S"),
            kind.replace('_', "-")
        ),
        kind: kind.to_string(),
        occurred_at: now_rfc3339(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        session_id: session_id().to_string(),
        summary: clip_chars(&strip_controls(summary, false), MAX_SUMMARY_CHARS),
        details: clip_chars(&strip_controls(details, true), MAX_DETAILS_CHARS),
        recovered: false,
    };
    write_incident_in(dir, &incident)?;
    prune_incidents_in(dir, MAX_PENDING_INCIDENTS);
    Ok(incident)
}

/// Records an incident in the app's `incidents/` folder; failures are only logged because
/// this runs from panic hooks and shutdown paths.
pub fn record_incident(kind: &str, summary: &str, details: &str) -> Option<Incident> {
    match record_incident_in(&incidents_dir(), kind, summary, details) {
        Ok(incident) => Some(incident),
        Err(err) => {
            tracing::warn!("failed to record {kind} incident: {err}");
            None
        }
    }
}

pub fn list_incidents_in(dir: &Path) -> Vec<Incident> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_INCIDENT_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        match serde_json::from_slice::<Incident>(&bytes) {
            Ok(incident) if incident.id == stem && is_valid_incident_id(&incident.id) => {
                out.push(incident)
            }
            _ => tracing::warn!("ignoring unreadable incident file {path:?}"),
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

pub fn remove_incidents_in(dir: &Path, ids: &[String]) {
    for id in ids.iter().filter(|id| is_valid_incident_id(id)) {
        let path = dir.join(format!("{id}.json"));
        if fs::symlink_metadata(&path)
            .map(|m| m.is_file())
            .unwrap_or(false)
        {
            let _ = fs::remove_file(&path);
        }
    }
}

fn prune_incidents_in(dir: &Path, keep: usize) {
    let incidents = list_incidents_in(dir);
    if incidents.len() > keep {
        let stale: Vec<String> = incidents[..incidents.len() - keep]
            .iter()
            .map(|i| i.id.clone())
            .collect();
        remove_incidents_in(dir, &stale);
    }
}

// ---------------------------------------------------------------------------------------
// Session marker (detects an unclean previous exit)
// ---------------------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionMarker {
    session_id: String,
    pid: u32,
    started_at: String,
    app_version: String,
}

/// Records an `unclean_exit` incident when the previous run left its marker behind (and
/// had not already recorded why it died), then writes the marker of this run.
///
/// A recovered hang incident from the previous session NEVER masks an unclean exit.
pub fn begin_session_at(marker_path: &Path, incidents: &Path) -> Option<Incident> {
    let _ = super::clock_base();
    let mut recorded = None;
    if fs::symlink_metadata(marker_path)
        .map(|m| m.is_file())
        .unwrap_or(false)
    {
        let previous = fs::read(marker_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<SessionMarker>(&b).ok());
        let (prev_session, started_at, version) = match &previous {
            Some(m) => (
                m.session_id.clone(),
                m.started_at.clone(),
                m.app_version.clone(),
            ),
            None => (String::new(), "ไม่ทราบเวลา".to_string(), String::new()),
        };
        let already_explained = !prev_session.is_empty()
            && list_incidents_in(incidents).iter().any(|i| {
                i.session_id == prev_session
                    && match i.kind.as_str() {
                        KIND_PANIC | KIND_STARTUP_FAILURE => true,
                        KIND_HANG => !i.is_recovered_hang(),
                        _ => false,
                    }
            });
        if !already_explained {
            let version_text = if version.is_empty() {
                String::new()
            } else {
                format!(" · v{version}")
            };
            recorded = record_incident_in(
                incidents,
                KIND_UNCLEAN_EXIT,
                &format!(
                    "โปรแกรมปิดตัวโดยไม่ได้ตั้งใจในการใช้งานครั้งก่อน (เปิดเมื่อ {started_at}{version_text})"
                ),
                "ไม่พบการปิดโปรแกรมตามปกติของรอบการทำงานก่อนหน้า — อาจเกิดจากโปรแกรมแครช \
                 ถูกปิดจาก Task Manager ไฟดับ หรือเครื่องรีสตาร์ทกะทันหัน (ดู log ช่วงท้ายของรอบก่อนหน้าประกอบ)",
            )
            .map_err(|err| tracing::warn!("failed to record unclean-exit incident: {err}"))
            .ok();
        }
    }
    let marker = SessionMarker {
        session_id: session_id().to_string(),
        pid: std::process::id(),
        started_at: now_rfc3339(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    };
    if let (Some(parent), Ok(bytes)) = (marker_path.parent(), serde_json::to_vec(&marker)) {
        let name = marker_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("session.json");
        if let Err(err) = write_file_atomically(parent, name, &bytes) {
            tracing::warn!("failed to write session marker: {err}");
        }
    }
    recorded
}

pub fn end_session_at(marker_path: &Path) {
    if fs::symlink_metadata(marker_path)
        .map(|m| m.is_file())
        .unwrap_or(false)
    {
        let _ = fs::remove_file(marker_path);
    }
}

pub fn begin_session() {
    if let Some(incident) = begin_session_at(&session_marker_path(), &incidents_dir()) {
        tracing::warn!("previous session ended uncleanly ({})", incident.id);
    }
}

/// Clean exit (window closed, update/uninstall hand-off, Windows sign-out / shutdown).
pub fn end_session() {
    end_session_at(&session_marker_path());
}

// ---------------------------------------------------------------------------------------
// Live notifications (panic, hang, UI error)
// ---------------------------------------------------------------------------------------

static APP_HANDLE: OnceLock<tauri::AppHandle> = OnceLock::new();

pub fn attach_app_handle(handle: tauri::AppHandle) {
    let _ = APP_HANDLE.set(handle);
}

pub(crate) fn notify_ui(incident: Incident) {
    if let Some(app) = APP_HANDLE.get() {
        let app = app.clone();
        // Emit from a fresh thread: the caller may be a panicking thread that holds a lock
        // the event system needs.
        let _ = std::thread::Builder::new()
            .name("incident-notify".into())
            .spawn(move || {
                let _ = app.emit(EVENT_APP_INCIDENT, incident);
            });
    }
}

/// Called from the panic hook: persists the panic (with a backtrace) before the thread
/// unwinds or the process aborts, and offers a report if the UI is still alive.
pub fn record_panic(location: &str, message: &str) {
    let thread = std::thread::current()
        .name()
        .unwrap_or("unnamed")
        .to_string();
    let backtrace = std::backtrace::Backtrace::force_capture().to_string();
    let details = format!(
        "thread: {thread}\nlocation: {location}\nmessage: {message}\n\nbacktrace:\n{}",
        clip_chars(&backtrace, 8_000)
    );
    if let Some(incident) = record_incident(
        KIND_PANIC,
        &format!("โปรแกรมเกิดข้อผิดพลาดร้ายแรง (panic) ใน thread {thread}: {message}"),
        &details,
    ) {
        notify_ui(incident);
    }
}

fn ui_error_seen() -> &'static Mutex<HashSet<String>> {
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SEEN.get_or_init(|| Mutex::new(HashSet::new()))
}

/// De-duplicates frontend errors per run (the same render error tends to repeat).
pub(crate) fn should_record_ui_error(message: &str) -> bool {
    let Ok(mut seen) = ui_error_seen().lock() else {
        return false;
    };
    if seen.len() >= MAX_UI_ERRORS_PER_SESSION {
        return false;
    }
    seen.insert(clip_chars(message, 200))
}

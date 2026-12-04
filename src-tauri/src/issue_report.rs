//! Problem reports ("รายงานปัญหา") sent to GitHub Issues.
//!
//! * **Incidents** — a Rust panic, an unclean previous exit, a hung window, a frontend error
//!   or a failed start — are written to `incidents/*.json` the moment they happen, so they
//!   survive the process dying. The UI offers to report them immediately (event
//!   `app-incident`) or on the next start (`get_pending_incidents`).
//! * A **report** bundles the user's description, machine / OS details, app state and the
//!   tail of `packing-cam.log`. Order codes, operator names and the Windows user name are
//!   masked first (`issueRedact`, on by default because the default repository is public);
//!   credentials and tokens are always masked.
//! * Reports are submitted directly either with a GitHub token stored in Settings (DPAPI,
//!   `issue-token.bin` or `PACKING_CAM_ISSUE_TOKEN` env fallback, never returned to the UI)
//!   or through the configured Cloudflare Worker Issue Relay (`issueEndpoint` /
//!   `PACKING_CAM_ISSUE_ENDPOINT`). Without either — or when the user chooses browser
//!   fallback — the report is saved under `reports/` and the GitHub "new issue" page opens
//!   pre-filled so the user can attach the file.
//! * **Export** (`export_logs`) writes the same machine / app summary plus the *full* log to
//!   a `.txt` file wherever the user chooses, to send by hand (LINE, e-mail, USB stick).

use crate::commands::{
    build_runtime_info, run_blocking, update_config_transactionally, AppState, RuntimeInfo,
};
use crate::config::{
    disk_free_bytes, disk_total_bytes, incidents_dir, issue_token_path, logs_dir,
    redact_url_credentials, rename_with_retry, reports_dir, safe_order, session_marker_path,
    validate_github_repo, validate_issue_endpoint, validate_issue_endpoint_inner, AppConfig,
};
use crate::logging::LOG_FILE_NAME;
use crate::retention::count_recovered_files;
use crate::updater::{
    clean_token_str, clear_update_token_at, load_update_token_at, save_update_token_at,
};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, State};

pub const EVENT_APP_INCIDENT: &str = "app-incident";

pub const KIND_MANUAL: &str = "manual";
pub const KIND_PANIC: &str = "panic";
pub const KIND_UNCLEAN_EXIT: &str = "unclean_exit";
pub const KIND_HANG: &str = "hang";
pub const KIND_UI_ERROR: &str = "ui_error";
pub const KIND_STARTUP_FAILURE: &str = "startup_failure";
const KNOWN_KINDS: [&str; 6] = [
    KIND_MANUAL,
    KIND_PANIC,
    KIND_UNCLEAN_EXIT,
    KIND_HANG,
    KIND_UI_ERROR,
    KIND_STARTUP_FAILURE,
];

const MAX_PENDING_INCIDENTS: usize = 20;
const MAX_INCIDENT_FILE_BYTES: u64 = 64 * 1024;
const MAX_SUMMARY_CHARS: usize = 300;
const MAX_DETAILS_CHARS: usize = 12_000;
const MAX_UI_ERRORS_PER_SESSION: usize = 10;
const MAX_SAVED_REPORTS: usize = 30;

const MAX_TITLE_CHARS: usize = 120;
const MAX_DESCRIPTION_CHARS: usize = 5_000;
const MAX_CONTEXT_ENTRIES: usize = 30;
const MAX_CONTEXT_VALUE_CHARS: usize = 300;
/// GitHub rejects issue / comment bodies over 65,536 characters; keep a safety margin.
const GITHUB_BODY_BUDGET: usize = 60_000;
const MAX_GITHUB_BODY_CHARS: usize = 64_000;
const MAX_INCIDENTS_IN_BODY: usize = 5;
const MAX_INCIDENT_DETAILS_IN_BODY: usize = 4_000;
const LOG_TAIL_BYTES: u64 = 170 * 1024;
/// The current log plus its rotated backup (5 MB each) fit in a manual export.
const EXPORT_LOG_BYTES: u64 = 12 * 1024 * 1024;
const MAX_LOG_COMMENTS: usize = 2;
const MAX_RELAY_COMMENTS: usize = 3;
const MAX_RELAY_PAYLOAD_BYTES: usize = 256 * 1024;
const MAX_HTTP_RESPONSE_BYTES: usize = 512 * 1024;
/// Encoded length cap for the pre-filled `issues/new?...` URL (kept under ~2 KB for Windows `ShellExecuteW`).
const MAX_PREFILL_URL_LEN: usize = 1_900;
const MIN_SUBMIT_INTERVAL: Duration = Duration::from_secs(15);

const MAIN_HANG_THRESHOLD_MS: u64 = 20_000;
const UI_HANG_THRESHOLD_MS: u64 = 30_000;
const HANG_RECOVERED_BELOW_MS: u64 = 6_000;
const WATCHDOG_INTERVAL: Duration = Duration::from_secs(2);
/// A watchdog tick that took this long means the PC slept (or the process was frozen by
/// the OS), which must not be reported as a hang.
const WATCHDOG_SUSPEND_GAP_MS: u64 = 12_000;

// ---------------------------------------------------------------------------------------
// Session / clock
// ---------------------------------------------------------------------------------------

fn clock_base() -> Instant {
    static BASE: OnceLock<Instant> = OnceLock::new();
    *BASE.get_or_init(Instant::now)
}

fn now_ms() -> u64 {
    clock_base().elapsed().as_millis() as u64
}

/// Random id of this process run; incidents carry it so the next start can tell whether
/// a crash of the previous run was already recorded.
pub fn session_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| uuid::Uuid::new_v4().simple().to_string()[..12].to_string())
}

fn now_rfc3339() -> String {
    Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

fn clip_chars(raw: &str, max: usize) -> String {
    if raw.chars().count() <= max {
        return raw.to_string();
    }
    let mut out: String = raw.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn strip_controls(raw: &str, keep_newlines: bool) -> String {
    raw.chars()
        .filter(|&c| !c.is_control() || (keep_newlines && (c == '\n' || c == '\t')))
        .collect()
}

// ---------------------------------------------------------------------------------------
// Incidents
// ---------------------------------------------------------------------------------------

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
}

pub fn is_valid_incident_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn write_file_atomically(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("สร้างโฟลเดอร์ {dir:?} ไม่สำเร็จ: {e}"))?;
    let target = dir.join(file_name);
    if let Ok(meta) = fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() || meta.is_dir() {
            return Err("ปลายทางเป็น symlink หรือโฟลเดอร์ จึงไม่เขียนทับ".to_string());
        }
    }
    let tmp = dir.join(format!(".pcam-{}.tmp", uuid::Uuid::new_v4().simple()));
    let res = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        rename_with_retry(&tmp, &target)
    })();
    if let Err(err) = res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("บันทึกไฟล์ไม่สำเร็จ: {err}"));
    }
    Ok(target)
}

fn write_incident_in(dir: &Path, incident: &Incident) -> Result<(), String> {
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
    let kind = if KNOWN_KINDS.contains(&kind) { kind } else { KIND_MANUAL };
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
        if fs::symlink_metadata(&path).map(|m| m.is_file()).unwrap_or(false) {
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
pub fn begin_session_at(marker_path: &Path, incidents: &Path) -> Option<Incident> {
    let _ = clock_base();
    let mut recorded = None;
    if fs::symlink_metadata(marker_path).map(|m| m.is_file()).unwrap_or(false) {
        let previous = fs::read(marker_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<SessionMarker>(&b).ok());
        let (prev_session, started_at, version) = match &previous {
            Some(m) => (m.session_id.clone(), m.started_at.clone(), m.app_version.clone()),
            None => (String::new(), "ไม่ทราบเวลา".to_string(), String::new()),
        };
        let already_explained = !prev_session.is_empty()
            && list_incidents_in(incidents).iter().any(|i| {
                i.session_id == prev_session
                    && matches!(i.kind.as_str(), KIND_PANIC | KIND_HANG | KIND_STARTUP_FAILURE)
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
    if fs::symlink_metadata(marker_path).map(|m| m.is_file()).unwrap_or(false) {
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

fn notify_ui(incident: Incident) {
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
fn should_record_ui_error(message: &str) -> bool {
    let Ok(mut seen) = ui_error_seen().lock() else {
        return false;
    };
    if seen.len() >= MAX_UI_ERRORS_PER_SESSION {
        return false;
    }
    seen.insert(clip_chars(message, 200))
}

// ---------------------------------------------------------------------------------------
// Hang watchdog
// ---------------------------------------------------------------------------------------

static MAIN_PONG_MS: AtomicU64 = AtomicU64::new(0);
static UI_BEAT_MS: AtomicU64 = AtomicU64::new(0);
static UI_SEEN: AtomicBool = AtomicBool::new(false);
static UI_VISIBLE: AtomicBool = AtomicBool::new(false);

pub fn ui_heartbeat_at(now: u64, visible: bool) {
    UI_BEAT_MS.store(now, Ordering::Release);
    UI_VISIBLE.store(visible, Ordering::Release);
    UI_SEEN.store(true, Ordering::Release);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HangTarget {
    /// The native event loop (window messages, Tauri commands bound to the main thread).
    MainThread,
    /// The WebView's JavaScript (React UI): heartbeats stopped while the page was visible.
    Ui,
}

impl HangTarget {
    fn describe(self) -> &'static str {
        match self {
            HangTarget::MainThread => "หน้าต่างโปรแกรม (main thread / event loop)",
            HangTarget::Ui => "หน้าจอโปรแกรม (WebView / JavaScript)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HangEvent {
    Started { target: HangTarget, lag_ms: u64 },
    Recovered { target: HangTarget, longest_lag_ms: u64 },
}

#[derive(Debug, Default)]
pub struct HangTracker {
    active: Option<(HangTarget, u64)>,
}

impl HangTracker {
    /// `ui_lag_ms` is `None` while the page is hidden / minimized (timers are throttled)
    /// or before its first heartbeat.
    pub fn observe(&mut self, main_lag_ms: u64, ui_lag_ms: Option<u64>) -> Option<HangEvent> {
        match self.active {
            None => {
                let target = if main_lag_ms >= MAIN_HANG_THRESHOLD_MS {
                    HangTarget::MainThread
                } else if ui_lag_ms.is_some_and(|lag| lag >= UI_HANG_THRESHOLD_MS) {
                    HangTarget::Ui
                } else {
                    return None;
                };
                let lag_ms = match target {
                    HangTarget::MainThread => main_lag_ms,
                    HangTarget::Ui => ui_lag_ms.unwrap_or(0),
                };
                self.active = Some((target, lag_ms));
                Some(HangEvent::Started { target, lag_ms })
            }
            Some((target, longest)) => {
                let current = match target {
                    HangTarget::MainThread => Some(main_lag_ms),
                    HangTarget::Ui => ui_lag_ms,
                };
                match current {
                    Some(lag) if lag >= HANG_RECOVERED_BELOW_MS => {
                        self.active = Some((target, longest.max(lag)));
                        None
                    }
                    // Fresh heartbeat (or the page went hidden, which needs a responsive page).
                    _ => {
                        self.active = None;
                        Some(HangEvent::Recovered {
                            target,
                            longest_lag_ms: longest,
                        })
                    }
                }
            }
        }
    }

    pub fn reset(&mut self) {
        self.active = None;
    }
}

/// Polls the native event loop and the UI heartbeat every 2 s. A hang is written to disk
/// as soon as it is detected (so it is reported on the next start if the user has to kill
/// the app) and offered for reporting once the window responds again.
pub fn spawn_hang_watchdog(app: tauri::AppHandle) {
    let start = now_ms();
    MAIN_PONG_MS.store(start, Ordering::Release);
    let spawn_res = std::thread::Builder::new()
        .name("hang-watchdog".into())
        .spawn(move || {
            let mut tracker = HangTracker::default();
            let mut pending: Option<Incident> = None;
            let mut last_tick = now_ms();
            loop {
                std::thread::sleep(WATCHDOG_INTERVAL);
                let now = now_ms();
                if now.saturating_sub(last_tick) >= WATCHDOG_SUSPEND_GAP_MS {
                    // PC resumed from sleep: every timer is stale, start over.
                    MAIN_PONG_MS.store(now, Ordering::Release);
                    if UI_SEEN.load(Ordering::Acquire) {
                        UI_BEAT_MS.store(now, Ordering::Release);
                    }
                    tracker.reset();
                    last_tick = now;
                    continue;
                }
                last_tick = now;

                let _ = app.run_on_main_thread(|| MAIN_PONG_MS.store(now_ms(), Ordering::Release));
                let main_lag = now.saturating_sub(MAIN_PONG_MS.load(Ordering::Acquire));
                let ui_lag = (UI_SEEN.load(Ordering::Acquire) && UI_VISIBLE.load(Ordering::Acquire))
                    .then(|| now.saturating_sub(UI_BEAT_MS.load(Ordering::Acquire)));

                match tracker.observe(main_lag, ui_lag) {
                    Some(HangEvent::Started { target, lag_ms }) => {
                        tracing::warn!("{target:?} unresponsive for {lag_ms} ms");
                        pending = record_incident(
                            KIND_HANG,
                            &format!(
                                "{} ไม่ตอบสนอง (ค้าง) นานกว่า {} วินาที",
                                target.describe(),
                                lag_ms / 1000
                            ),
                            &format!(
                                "target: {target:?}\nfirst detected lag: {lag_ms} ms\nstatus: ยังค้างอยู่ตอนบันทึก (หากรายงานนี้ถูกเปิดในการใช้งานครั้งถัดไป แปลว่าโปรแกรมถูกปิดระหว่างค้าง)"
                            ),
                        );
                    }
                    Some(HangEvent::Recovered {
                        target,
                        longest_lag_ms,
                    }) => {
                        tracing::warn!("{target:?} responsive again after ~{longest_lag_ms} ms");
                        if let Some(mut incident) = pending.take() {
                            incident.summary = format!(
                                "{} ค้างประมาณ {} วินาที แล้วกลับมาทำงานต่อ",
                                target.describe(),
                                longest_lag_ms.div_ceil(1000)
                            );
                            incident.details = format!(
                                "target: {target:?}\nlongest lag: {longest_lag_ms} ms\nstatus: กลับมาตอบสนองแล้ว"
                            );
                            let _ = write_incident_in(&incidents_dir(), &incident);
                            notify_ui(incident);
                        }
                    }
                    None => {}
                }
            }
        });
    if let Err(err) = spawn_res {
        tracing::warn!("failed to start hang watchdog: {err}");
    }
}

// ---------------------------------------------------------------------------------------
// System information
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub computer_name: String,
    pub manufacturer: String,
    pub model: String,
    pub cpu: String,
    pub cpu_threads: usize,
    pub ram_total_bytes: Option<u64>,
    pub ram_available_bytes: Option<u64>,
    pub os_name: String,
    pub os_display_version: String,
    pub os_build: String,
    pub arch: String,
    pub webview_version: String,
    pub utc_offset: String,
}

/// Windows 11 still reports `ProductName = "Windows 10 ..."`; the build number tells.
pub fn normalize_windows_product_name(product: &str, build: &str) -> String {
    let build_no: u32 = build
        .split('.')
        .next()
        .and_then(|b| b.trim().parse().ok())
        .unwrap_or(0);
    if build_no >= 22_000 && product.contains("Windows 10") {
        product.replacen("Windows 10", "Windows 11", 1)
    } else {
        product.to_string()
    }
}

#[cfg(target_os = "windows")]
mod win_sys {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn reg_string(subkey: &str, value: &str) -> Option<String> {
        let subkey_w = wide(subkey);
        let value_w = wide(value);
        let mut size: u32 = 0;
        let err = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(subkey_w.as_ptr()),
                PCWSTR(value_w.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&mut size),
            )
        };
        if err != ERROR_SUCCESS || size == 0 || size > 16 * 1024 {
            return None;
        }
        let mut buf: Vec<u16> = vec![0; (size as usize).div_ceil(2)];
        let mut actual = (buf.len() * 2) as u32;
        let err = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(subkey_w.as_ptr()),
                PCWSTR(value_w.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut c_void),
                Some(&mut actual),
            )
        };
        if err != ERROR_SUCCESS {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let text = String::from_utf16_lossy(&buf[..len]).trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    pub fn reg_dword(subkey: &str, value: &str) -> Option<u32> {
        let subkey_w = wide(subkey);
        let value_w = wide(value);
        let mut data: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let err = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(subkey_w.as_ptr()),
                PCWSTR(value_w.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut data as *mut u32 as *mut c_void),
                Some(&mut size),
            )
        };
        (err == ERROR_SUCCESS).then_some(data)
    }

    pub fn memory() -> (Option<u64>, Option<u64>) {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        match unsafe { GlobalMemoryStatusEx(&mut status) } {
            Ok(()) => (Some(status.ullTotalPhys), Some(status.ullAvailPhys)),
            Err(_) => (None, None),
        }
    }
}

pub fn collect_system_info() -> SystemInfo {
    let mut info = SystemInfo {
        cpu_threads: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(0),
        arch: std::env::consts::ARCH.to_string(),
        webview_version: tauri::webview_version().unwrap_or_default(),
        utc_offset: Local::now().format("UTC%:z").to_string(),
        ..Default::default()
    };

    #[cfg(target_os = "windows")]
    {
        const NT: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
        const BIOS: &str = "HARDWARE\\DESCRIPTION\\System\\BIOS";
        const CPU: &str = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0";
        info.computer_name = std::env::var("COMPUTERNAME").unwrap_or_default();
        info.manufacturer = win_sys::reg_string(BIOS, "SystemManufacturer").unwrap_or_default();
        info.model = win_sys::reg_string(BIOS, "SystemProductName")
            .or_else(|| win_sys::reg_string(BIOS, "BaseBoardProduct"))
            .unwrap_or_default();
        info.cpu = win_sys::reg_string(CPU, "ProcessorNameString").unwrap_or_default();
        let build = win_sys::reg_string(NT, "CurrentBuildNumber")
            .or_else(|| win_sys::reg_string(NT, "CurrentBuild"))
            .unwrap_or_default();
        info.os_build = match win_sys::reg_dword(NT, "UBR") {
            Some(ubr) if !build.is_empty() => format!("{build}.{ubr}"),
            _ => build.clone(),
        };
        let product =
            win_sys::reg_string(NT, "ProductName").unwrap_or_else(|| "Windows".to_string());
        info.os_name = normalize_windows_product_name(&product, &build);
        info.os_display_version = win_sys::reg_string(NT, "DisplayVersion")
            .or_else(|| win_sys::reg_string(NT, "ReleaseId"))
            .unwrap_or_default();
        let (total, avail) = win_sys::memory();
        info.ram_total_bytes = total;
        info.ram_available_bytes = avail;
    }

    #[cfg(not(target_os = "windows"))]
    {
        info.computer_name = std::env::var("HOSTNAME").unwrap_or_default();
        info.os_name = std::env::consts::OS.to_string();
    }

    info
}

// ---------------------------------------------------------------------------------------
// Logs
// ---------------------------------------------------------------------------------------

fn read_file_tail(path: &Path, max_bytes: u64) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(max_bytes);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::with_capacity((len - start) as usize);
    file.take(max_bytes).read_to_end(&mut buf).ok()?;
    if start > 0 {
        // Drop the partial first line (and any split UTF-8 sequence with it).
        if let Some(nl) = buf.iter().position(|&b| b == b'\n') {
            buf.drain(..=nl);
        }
    }
    Some(buf)
}

/// The newest `max_bytes` of `packing-cam.log`, continuing into the rotated
/// `packing-cam.log.1` when the current file is shorter.
pub fn read_log_tail(log_dir: &Path, max_bytes: u64) -> String {
    let current = read_file_tail(&log_dir.join(LOG_FILE_NAME), max_bytes).unwrap_or_default();
    let mut combined = Vec::new();
    let remaining = max_bytes.saturating_sub(current.len() as u64);
    if remaining > 1024 {
        if let Some(older) =
            read_file_tail(&log_dir.join(format!("{LOG_FILE_NAME}.1")), remaining)
        {
            combined.extend_from_slice(&older);
            if !combined.ends_with(b"\n") && !combined.is_empty() {
                combined.push(b'\n');
            }
        }
    }
    combined.extend_from_slice(&current);
    String::from_utf8_lossy(&combined).into_owned()
}

// ---------------------------------------------------------------------------------------
// Redaction
// ---------------------------------------------------------------------------------------

fn is_token_separator(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '"' | '\''
                | '`'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '<'
                | '>'
                | ','
                | ';'
                | '='
                | '|'
                | '/'
                | '\\'
                | ':'
                | '*'
                | '?'
                | '!'
                | '&'
                | '#'
                | '@'
                | '+'
        )
}

const GITHUB_TOKEN_PREFIXES: [&str; 6] = ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];

fn looks_like_github_token(token: &str) -> bool {
    GITHUB_TOKEN_PREFIXES
        .iter()
        .any(|p| token.len() > p.len() + 8 && token.starts_with(p))
}

/// `/media/<per-session token>/` → `/media/[token]/` (the local media server secret).
fn redact_media_tokens(text: &str) -> String {
    const NEEDLE: &str = "/media/";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find(NEEDLE) {
        let after = pos + NEEDLE.len();
        out.push_str(&rest[..after]);
        let tail = &rest[after..];
        let seg_len = tail
            .find(|c: char| c == '/' || is_token_separator(c))
            .unwrap_or(tail.len());
        if seg_len >= 16 {
            out.push_str("[token]");
        } else {
            out.push_str(&tail[..seg_len]);
        }
        rest = &tail[seg_len..];
    }
    out.push_str(rest);
    out
}

/// `C:\Users\somchai\...` / `/Users/somchai/...` → `...\Users\<user>\...`.
fn redact_user_profile_paths(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find("users") {
        let pos = search_from + rel;
        let end = pos + "users".len();
        search_from = end;
        let before_ok = pos > 0 && matches!(lower.as_bytes()[pos - 1], b'\\' | b'/');
        let sep = lower.as_bytes().get(end).copied();
        if !before_ok || !matches!(sep, Some(b'\\') | Some(b'/')) {
            continue;
        }
        let name_start = end + 1;
        let name_len = text[name_start..]
            .find(|c: char| {
                matches!(c, '\\' | '/' | '"' | '\'') || c.is_whitespace() || c.is_control()
            })
            .unwrap_or(text.len() - name_start);
        if name_len == 0 {
            continue;
        }
        out.push_str(&text[cursor..name_start]);
        out.push_str("<user>");
        cursor = name_start + name_len;
        search_from = cursor;
    }
    out.push_str(&text[cursor..]);
    out
}

/// Length of the `-YYYYMMDD-HHMMSS-mmm-xxxxxxxx` suffix the app appends to clip names
/// (see `build_video_rel_path`) when it starts at `bytes[i]`.
fn clip_suffix_len(bytes: &[u8], i: usize) -> Option<usize> {
    const SHAPE: &[u8] = b"-dddddddd-dddddd-ddd-hhhhhhhh";
    if bytes.len() < i + SHAPE.len() {
        return None;
    }
    for (k, &kind) in SHAPE.iter().enumerate() {
        let b = bytes[i + k];
        let ok = match kind {
            b'd' => b.is_ascii_digit(),
            b'h' => b.is_ascii_hexdigit(),
            other => b == other,
        };
        if !ok {
            return None;
        }
    }
    Some(SHAPE.len())
}

pub struct Redactor {
    enabled: bool,
    exact: HashMap<String, String>,
    phrases: Vec<(String, String)>,
    by_safe_order: HashMap<String, String>,
    next_order: usize,
}

impl Redactor {
    /// Only credentials / tokens are masked (private repository).
    pub fn secrets_only() -> Self {
        Self {
            enabled: false,
            exact: HashMap::new(),
            phrases: Vec::new(),
            by_safe_order: HashMap::new(),
            next_order: 1,
        }
    }

    pub fn new(orders: &[String], operators: &[String], user_names: &[String]) -> Self {
        let mut r = Self::secrets_only();
        r.enabled = true;
        for order in orders {
            let order = order.trim();
            if order.chars().count() < 4 {
                continue;
            }
            let safe = safe_order(order);
            let placeholder = match r.exact.get(order).or_else(|| r.by_safe_order.get(&safe)) {
                Some(existing) => existing.clone(),
                None => {
                    let p = format!("[ORDER-{}]", r.next_order);
                    r.next_order += 1;
                    p
                }
            };
            r.add_value(order, &placeholder);
            if safe.len() >= 4 {
                r.add_value(&safe, &placeholder);
                r.by_safe_order.entry(safe).or_insert(placeholder);
            }
        }
        let mut next_operator = 1;
        for name in operators {
            let name = name.trim();
            if name.chars().count() < 2 || r.exact.contains_key(name) {
                continue;
            }
            let placeholder = format!("[OPERATOR-{next_operator}]");
            next_operator += 1;
            r.add_value(name, &placeholder);
        }
        for user in user_names {
            let user = user.trim();
            if user.chars().count() >= 2 && !r.exact.contains_key(user) {
                r.add_value(user, "<user>");
            }
        }
        // Longest first so "สมชาย ใจดี" wins over a shorter overlapping value.
        r.phrases.sort_by_key(|p| std::cmp::Reverse(p.0.len()));
        r
    }

    fn add_value(&mut self, value: &str, placeholder: &str) {
        if value.chars().any(is_token_separator) {
            if self.phrases.len() < 2_000 {
                self.phrases
                    .push((value.to_string(), placeholder.to_string()));
            }
        } else {
            self.exact
                .entry(value.to_string())
                .or_insert_with(|| placeholder.to_string());
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn redact(&mut self, text: &str) -> String {
        let mut s = redact_url_credentials(text);
        s = redact_media_tokens(&s);
        if self.enabled {
            s = self.redact_clip_names(&s);
            s = redact_user_profile_paths(&s);
            for (value, placeholder) in &self.phrases {
                if s.contains(value.as_str()) {
                    s = s.replace(value.as_str(), placeholder);
                }
            }
        }
        self.redact_tokens(&s)
    }

    fn redact_clip_names(&mut self, text: &str) -> String {
        let bytes = text.as_bytes();
        let mut out = String::with_capacity(text.len());
        let mut cursor = 0;
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'-' {
                if let Some(len) = clip_suffix_len(bytes, i) {
                    let mut start = i;
                    while start > cursor
                        && (bytes[start - 1].is_ascii_alphanumeric()
                            || matches!(bytes[start - 1], b'.' | b'_' | b'-'))
                    {
                        start -= 1;
                    }
                    if start < i {
                        let order_part = &text[start..i];
                        let placeholder = match self.by_safe_order.get(order_part) {
                            Some(p) => p.clone(),
                            None => {
                                let p = format!("[ORDER-{}]", self.next_order);
                                self.next_order += 1;
                                self.by_safe_order
                                    .insert(order_part.to_string(), p.clone());
                                p
                            }
                        };
                        out.push_str(&text[cursor..start]);
                        out.push_str(&placeholder);
                        out.push_str(&text[i..i + len]);
                        cursor = i + len;
                    }
                    i += len;
                    continue;
                }
            }
            i += 1;
        }
        out.push_str(&text[cursor..]);
        out
    }

    fn redact_token(&self, token: &str, out: &mut String) {
        if token.is_empty() {
            return;
        }
        if looks_like_github_token(token) {
            out.push_str("[REDACTED-TOKEN]");
            return;
        }
        if self.enabled {
            if let Some(p) = self.exact.get(token) {
                out.push_str(p);
                return;
            }
            let trimmed = token.trim_end_matches('.');
            if trimmed.len() != token.len() {
                if let Some(p) = self.exact.get(trimmed) {
                    out.push_str(p);
                    out.push_str(&token[trimmed.len()..]);
                    return;
                }
            }
        }
        out.push_str(token);
    }

    fn redact_tokens(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut token_start = 0;
        for (idx, c) in text.char_indices() {
            if is_token_separator(c) {
                self.redact_token(&text[token_start..idx], &mut out);
                out.push(c);
                token_start = idx + c.len_utf8();
            }
        }
        self.redact_token(&text[token_start..], &mut out);
        out
    }
}

// ---------------------------------------------------------------------------------------
// Report building
// ---------------------------------------------------------------------------------------

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRequest {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub include_logs: bool,
    #[serde(default)]
    pub incident_ids: Vec<String>,
    /// UI state at the time of the report (camera state, selected resolution, ...).
    #[serde(default)]
    pub context: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default)]
pub struct AppSnapshot {
    pub version: String,
    pub install_kind: String,
    pub camera_source: String,
    pub cctv_configured: bool,
    pub video_dir: String,
    pub disk_free_bytes: Option<u64>,
    pub disk_total_bytes: Option<u64>,
    pub retention_days: u32,
    pub max_recording_minutes: u32,
    pub recording_active: bool,
    pub config_degraded: bool,
    pub recovered_files: usize,
    pub uptime_secs: u64,
}

#[derive(Debug, Clone)]
pub struct ReportDraft {
    pub title: String,
    pub body: String,
    /// Older log text that did not fit in the body, posted as follow-up comments.
    pub log_comments: Vec<String>,
    /// The body without the log section (for the pre-filled browser page / exports).
    pub summary_body: String,
    pub labels: Vec<String>,
    pub kind: String,
}

impl ReportDraft {
    pub fn full_markdown(&self) -> String {
        let mut out = format!("# {}\n\n{}", self.title, self.body);
        for comment in &self.log_comments {
            out.push_str("\n\n---\n\n");
            out.push_str(comment);
        }
        out.push('\n');
        out
    }
}

pub fn normalize_kind(kind: &str) -> &'static str {
    KNOWN_KINDS
        .iter()
        .copied()
        .find(|k| *k == kind.trim())
        .unwrap_or(KIND_MANUAL)
}

fn kind_title_prefix(kind: &str) -> &'static str {
    match kind {
        KIND_PANIC => "[แครช]",
        KIND_UNCLEAN_EXIT => "[ปิดตัวเอง]",
        KIND_HANG => "[ค้าง]",
        KIND_UI_ERROR => "[หน้าจอผิดพลาด]",
        KIND_STARTUP_FAILURE => "[เปิดไม่ขึ้น]",
        _ => "[รายงานปัญหา]",
    }
}

fn kind_label_th(kind: &str) -> &'static str {
    match kind {
        KIND_PANIC => "โปรแกรมเกิดข้อผิดพลาดร้ายแรง (panic)",
        KIND_UNCLEAN_EXIT => "โปรแกรมปิดตัวเองโดยไม่ได้ตั้งใจ",
        KIND_HANG => "โปรแกรมค้าง / ไม่ตอบสนอง",
        KIND_UI_ERROR => "หน้าจอโปรแกรมเกิดข้อผิดพลาด",
        KIND_STARTUP_FAILURE => "เปิดโปรแกรมไม่สำเร็จ",
        _ => "ผู้ใช้รายงานด้วยตนเอง",
    }
}

fn kind_default_title(kind: &str) -> &'static str {
    match kind {
        KIND_PANIC => "โปรแกรมเกิดข้อผิดพลาดร้ายแรง",
        KIND_UNCLEAN_EXIT => "โปรแกรมปิดตัวเองโดยไม่ได้ตั้งใจ",
        KIND_HANG => "โปรแกรมค้าง ไม่ตอบสนอง",
        KIND_UI_ERROR => "หน้าจอโปรแกรมเกิดข้อผิดพลาด",
        KIND_STARTUP_FAILURE => "เปิดโปรแกรมไม่สำเร็จ",
        _ => "พบปัญหาการใช้งาน",
    }
}

fn kind_labels(kind: &str) -> Vec<String> {
    let extra = match kind {
        KIND_PANIC | KIND_UNCLEAN_EXIT | KIND_STARTUP_FAILURE => "crash",
        KIND_HANG => "hang",
        KIND_UI_ERROR => "ui-error",
        _ => "user-report",
    };
    vec![
        "bug".to_string(),
        "packing-cam-report".to_string(),
        extra.to_string(),
    ]
}

/// Keeps user text from pinging GitHub users (`@name`) or breaking out of a code fence.
fn neutralize_markdown(text: &str) -> String {
    text.replace('@', "@\u{200B}").replace("```", "ˋˋˋ")
}

fn table_cell(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
        .collect();
    let cell = neutralize_markdown(flat.trim()).replace('|', "\\|");
    if cell.is_empty() {
        "—".to_string()
    } else {
        cell
    }
}

fn code_block(text: &str) -> String {
    format!("```text\n{}\n```", text.replace("```", "ˋˋˋ").trim_end())
}

fn format_gb(bytes: Option<u64>) -> String {
    bytes
        .map(|b| format!("{:.1} GB", b as f64 / 1_073_741_824.0))
        .unwrap_or_else(|| "ไม่ทราบ".to_string())
}

fn sanitize_context(context: &BTreeMap<String, String>) -> Vec<(String, String)> {
    context
        .iter()
        .filter(|(k, _)| {
            !k.is_empty()
                && k.len() <= 40
                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .take(MAX_CONTEXT_ENTRIES)
        .map(|(k, v)| {
            (
                k.clone(),
                clip_chars(&strip_controls(v, false), MAX_CONTEXT_VALUE_CHARS),
            )
        })
        .collect()
}

/// Splits `text` into the newest part that fits `first_budget` characters and older
/// chunks of at most `chunk_budget` characters (newest first), cutting on line breaks.
/// Text that fits nowhere is reported as `dropped` (count of characters).
pub fn split_log_tail(
    text: &str,
    first_budget: usize,
    chunk_budget: usize,
    max_chunks: usize,
) -> (String, Vec<String>, usize) {
    let lines: Vec<&str> = text.lines().collect();
    let mut end = lines.len();
    let take = |budget: usize, end: &mut usize| -> String {
        let mut start = *end;
        let mut used = 0usize;
        while start > 0 {
            let len = lines[start - 1].chars().count() + 1;
            if used + len > budget {
                break;
            }
            used += len;
            start -= 1;
        }
        if start == *end && *end > 0 && budget > 0 {
            // A single line longer than the budget: keep its tail.
            let line = lines[*end - 1];
            let n = line.chars().count();
            let tail: String = line
                .chars()
                .skip(n.saturating_sub(budget.saturating_sub(1)))
                .collect();
            *end -= 1;
            return tail;
        }
        let part = lines[start..*end].join("\n");
        *end = start;
        part
    };
    let first = take(first_budget, &mut end);
    let mut chunks = Vec::new();
    while end > 0 && chunks.len() < max_chunks {
        chunks.push(take(chunk_budget, &mut end));
    }
    let dropped: usize = lines[..end].iter().map(|l| l.chars().count() + 1).sum();
    (first, chunks, dropped)
}

pub fn build_report(
    req: &ReportRequest,
    sys: &SystemInfo,
    app: &AppSnapshot,
    incidents: &[Incident],
    log_text: &str,
    redactor: &mut Redactor,
) -> ReportDraft {
    let kind = normalize_kind(&req.kind);

    let raw_title = strip_controls(req.title.trim(), false);
    let title_text = if raw_title.is_empty() {
        kind_default_title(kind).to_string()
    } else {
        raw_title
    };
    let title = clip_chars(
        &format!(
            "{} {} · v{}",
            kind_title_prefix(kind),
            redactor.redact(&clip_chars(&title_text, MAX_TITLE_CHARS)),
            app.version
        ),
        200,
    );

    let mut summary = String::new();
    summary.push_str("### รายละเอียดจากผู้ใช้\n\n");
    let description = strip_controls(req.description.trim(), true);
    if description.is_empty() {
        summary.push_str("_ผู้ใช้ไม่ได้ระบุรายละเอียด_\n");
    } else {
        summary.push_str(&neutralize_markdown(
            &redactor.redact(&clip_chars(&description, MAX_DESCRIPTION_CHARS)),
        ));
        summary.push('\n');
    }

    summary.push_str(&format!(
        "\n### เหตุการณ์\n\n- ประเภท: **{}** (`{kind}`)\n",
        kind_label_th(kind)
    ));
    summary.push_str(&format!("- เวลาที่รายงาน: {}\n", now_rfc3339()));
    for incident in incidents.iter().take(MAX_INCIDENTS_IN_BODY) {
        summary.push_str(&format!(
            "- {} · `{}` · v{} — {}\n",
            table_cell(&incident.occurred_at),
            incident.kind,
            table_cell(&incident.app_version),
            table_cell(&redactor.redact(&incident.summary)),
        ));
    }
    if incidents.len() > MAX_INCIDENTS_IN_BODY {
        summary.push_str(&format!(
            "- …และอีก {} เหตุการณ์\n",
            incidents.len() - MAX_INCIDENTS_IN_BODY
        ));
    }
    for incident in incidents.iter().take(MAX_INCIDENTS_IN_BODY) {
        if incident.details.trim().is_empty() {
            continue;
        }
        summary.push_str(&format!(
            "\n<details><summary>รายละเอียด {}</summary>\n\n{}\n\n</details>\n",
            table_cell(&incident.id),
            code_block(&redactor.redact(&clip_chars(
                &incident.details,
                MAX_INCIDENT_DETAILS_IN_BODY
            )))
        ));
    }

    let ram = match (sys.ram_total_bytes, sys.ram_available_bytes) {
        (Some(_), Some(_)) => format!(
            "{} (ว่าง {})",
            format_gb(sys.ram_total_bytes),
            format_gb(sys.ram_available_bytes)
        ),
        _ => format_gb(sys.ram_total_bytes),
    };
    let build_text = if sys.os_build.is_empty() {
        String::new()
    } else {
        format!("(build {})", sys.os_build)
    };
    let os = [
        sys.os_name.as_str(),
        sys.os_display_version.as_str(),
        build_text.as_str(),
        sys.arch.as_str(),
    ]
    .iter()
    .filter(|s| !s.is_empty())
    .copied()
    .collect::<Vec<_>>()
    .join(" ");
    let machine = [sys.manufacturer.as_str(), sys.model.as_str()]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" / ");
    summary.push_str("\n### เครื่องที่ใช้งาน\n\n| รายการ | ค่า |\n|---|---|\n");
    for (label, value) in [
        ("ชื่อเครื่อง", sys.computer_name.clone()),
        ("ยี่ห้อ / รุ่น", machine),
        ("CPU", format!("{} ({} threads)", sys.cpu, sys.cpu_threads)),
        ("RAM", ram),
        ("ระบบปฏิบัติการ", os),
        ("WebView2", sys.webview_version.clone()),
        ("เขตเวลา", sys.utc_offset.clone()),
    ] {
        summary.push_str(&format!("| {label} | {} |\n", table_cell(&value)));
    }

    summary.push_str("\n### สถานะโปรแกรม\n\n| รายการ | ค่า |\n|---|---|\n");
    let uptime = format!("{} นาที", app.uptime_secs / 60);
    let disk = format!(
        "ว่าง {} จาก {}",
        format_gb(app.disk_free_bytes),
        format_gb(app.disk_total_bytes)
    );
    let mut rows: Vec<(String, String)> = vec![
        ("เวอร์ชัน".into(), app.version.clone()),
        ("ชนิดการติดตั้ง".into(), app.install_kind.clone()),
        ("เปิดใช้งานมาแล้ว".into(), uptime),
        (
            "แหล่งกล้อง".into(),
            format!(
                "{}{}",
                app.camera_source,
                if app.cctv_configured {
                    " (ตั้งค่า URL CCTV แล้ว)"
                } else {
                    ""
                }
            ),
        ),
        (
            "กำลังอัดคลิป".into(),
            if app.recording_active { "ใช่" } else { "ไม่" }.into(),
        ),
        ("โฟลเดอร์วิดีโอ".into(), redactor.redact(&app.video_dir)),
        ("พื้นที่ดิสก์".into(), disk),
        (
            "เก็บคลิป / อัดสูงสุด".into(),
            format!(
                "{} วัน / {} นาที",
                app.retention_days, app.max_recording_minutes
            ),
        ),
        (
            "config.json โหมดป้องกัน".into(),
            if app.config_degraded { "ใช่" } else { "ไม่" }.into(),
        ),
        (
            "ไฟล์กู้คืน (recovered)".into(),
            app.recovered_files.to_string(),
        ),
    ];
    for (k, v) in sanitize_context(&req.context) {
        rows.push((format!("ui.{k}"), redactor.redact(&v)));
    }
    for (label, value) in rows {
        summary.push_str(&format!(
            "| {} | {} |\n",
            table_cell(&label),
            table_cell(&value)
        ));
    }

    let footer = format!(
        "\n---\n_ส่งจากโปรแกรม Packing Cam · ปิดบังข้อมูลส่วนตัว (เลขออเดอร์/ผู้บันทึก/ชื่อผู้ใช้ Windows): {}_\n",
        if redactor.is_enabled() { "เปิด" } else { "ปิด" }
    );

    let mut body = summary.clone();
    let mut log_comments = Vec::new();
    if req.include_logs {
        let log = redactor.redact(log_text).replace("```", "ˋˋˋ");
        let overhead = body.chars().count() + footer.chars().count() + 400;
        let first_budget = GITHUB_BODY_BUDGET.saturating_sub(overhead);
        let (tail, older, dropped) =
            split_log_tail(&log, first_budget, GITHUB_BODY_BUDGET - 400, MAX_LOG_COMMENTS);
        if first_budget > 0 {
            body.push_str(&format!(
                "\n### Log การทำงาน (ส่วนท้ายล่าสุด)\n\n<details><summary>{LOG_FILE_NAME} — {} บรรทัดล่าสุด</summary>\n\n{}\n\n</details>\n",
                tail.lines().count(),
                code_block(if tail.is_empty() { "(ไม่มี log)" } else { &tail })
            ));
        } else if !older.is_empty() {
            body.push_str("\n_แนบ log การทำงานไว้ในความเห็นถัดไปเนื่องจากเนื้อหารายงานหลักยาวมาก_\n");
        }
        let total = older.len();
        for (idx, chunk) in older.into_iter().enumerate() {
            log_comments.push(format!(
                "### Log การทำงาน (ส่วนก่อนหน้า {}/{total})\n\n<details><summary>{} บรรทัด</summary>\n\n{}\n\n</details>",
                idx + 1,
                chunk.lines().count(),
                code_block(&chunk)
            ));
        }
        if dropped > 0 {
            body.push_str(&format!(
                "\n_ตัด log ส่วนที่เก่ากว่านี้ออก {dropped} ตัวอักษร_\n"
            ));
        }
    } else {
        body.push_str("\n_ผู้ใช้เลือกไม่แนบ log_\n");
    }
    body.push_str(&footer);
    if body.chars().count() > MAX_GITHUB_BODY_CHARS {
        body = clip_chars(&body, MAX_GITHUB_BODY_CHARS);
    }

    let mut summary_body = summary;
    summary_body.push_str(&footer);

    ReportDraft {
        title,
        body,
        log_comments,
        summary_body,
        labels: kind_labels(kind),
        kind: kind.to_string(),
    }
}

// ---------------------------------------------------------------------------------------
// Manual export (user picks where to save, then sends the file themselves)
// ---------------------------------------------------------------------------------------

/// `PackingCam-log-<computer>-<YYYYMMDD-HHMMSS>.txt` with a filename-safe computer name.
pub fn export_file_name(computer_name: &str, now: DateTime<Local>) -> String {
    let mut machine: String = computer_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    machine = machine.trim_matches('-').to_string();
    if machine.is_empty() {
        machine = "PC".to_string();
    }
    format!(
        "PackingCam-log-{machine}-{}.txt",
        now.format("%Y%m%d-%H%M%S")
    )
}

/// Plain-text bundle for a manual hand-off: the same machine / app summary as a GitHub
/// report (pending incidents included) followed by the *whole* log, masked the same way.
pub fn build_log_export(
    sys: &SystemInfo,
    app: &AppSnapshot,
    incidents: &[Incident],
    log_text: &str,
    description: &str,
    context: BTreeMap<String, String>,
    redactor: &mut Redactor,
) -> String {
    let req = ReportRequest {
        kind: KIND_MANUAL.to_string(),
        title: "ไฟล์ log สำหรับส่งเอง".to_string(),
        description: description.to_string(),
        include_logs: false,
        incident_ids: Vec::new(),
        context,
    };
    let draft = build_report(&req, sys, app, incidents, "", redactor);
    let log = redactor.redact(log_text);
    // A BOM keeps Thai text readable in older Notepad / Office on Windows.
    format!(
        "\u{FEFF}# {}\n\n{}\n## Log การทำงานฉบับเต็ม ({LOG_FILE_NAME} + {LOG_FILE_NAME}.1)\n\n{}\n",
        draft.title,
        draft.summary_body,
        if log.trim().is_empty() {
            "(ไม่มี log)"
        } else {
            log.trim_end()
        }
    )
}

fn validate_export_target(path: &Path) -> Result<(PathBuf, String), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| "ตำแหน่งบันทึกไฟล์ไม่ถูกต้อง".to_string())?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| "ชื่อไฟล์ไม่ถูกต้อง".to_string())?;
    let parent_meta = fs::metadata(parent).map_err(|e| format!("ไม่พบโฟลเดอร์ปลายทาง: {e}"))?;
    if !parent_meta.is_dir() {
        return Err("ปลายทางไม่ใช่โฟลเดอร์".to_string());
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() || meta.is_dir() {
            return Err("ไม่สามารถบันทึกทับ symlink หรือโฟลเดอร์ได้".to_string());
        }
    }
    Ok((parent.to_path_buf(), name.to_string()))
}

pub fn write_log_export(path: &Path, text: &str) -> Result<PathBuf, String> {
    let (parent, name) = validate_export_target(path)?;
    write_file_atomically(&parent, &name, text.as_bytes())
}

fn open_external(url_or_path: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        crate::commands::win_shell_open(url_or_path)
            .map_err(|_| "เปิดเว็บเบราว์เซอร์ไม่สำเร็จ".to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = url_or_path;
        Err("การเปิดเว็บเบราว์เซอร์รองรับบน Windows เท่านั้น".to_string())
    }
}

fn reveal_in_explorer(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        crate::commands::win_open_folder_and_select(path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------
// Saving / browser fallback
// ---------------------------------------------------------------------------------------

pub fn save_report_in(dir: &Path, draft: &ReportDraft) -> Result<PathBuf, String> {
    let name = format!(
        "report-{}-{}.md",
        Local::now().format("%Y%m%d-%H%M%S"),
        &uuid::Uuid::new_v4().simple().to_string()[..6]
    );
    let path = write_file_atomically(dir, &name, draft.full_markdown().as_bytes())?;
    if let Ok(entries) = fs::read_dir(dir) {
        let mut reports: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("report-") && n.ends_with(".md"))
            })
            .collect();
        reports.sort();
        if reports.len() > MAX_SAVED_REPORTS {
            for old in &reports[..reports.len() - MAX_SAVED_REPORTS] {
                if fs::symlink_metadata(old)
                    .map(|m| m.is_file())
                    .unwrap_or(false)
                {
                    let _ = fs::remove_file(old);
                }
            }
        }
    }
    Ok(path)
}

/// `https://github.com/<repo>/issues/new?title=…&body=…`, shortening the body until the
/// encoded URL fits GitHub's limit.
pub fn prefilled_issue_url(
    repo: &str,
    title: &str,
    body: &str,
    labels: &[String],
) -> Result<String, String> {
    let repo = validate_github_repo(repo)?;
    let base = format!("https://github.com/{repo}/issues/new");
    let labels_joined = labels.join(",");
    let mut keep = body.chars().count();
    loop {
        let mut text: String = body.chars().take(keep).collect();
        if keep < body.chars().count() {
            text.push_str("\n\n…(ตัดข้อความเพราะยาวเกิน — ดูไฟล์รายงานฉบับเต็มที่แนบ)");
        }
        let url = url::Url::parse_with_params(
            &base,
            &[
                ("title", title),
                ("body", text.as_str()),
                ("labels", labels_joined.as_str()),
            ],
        )
        .map_err(|e| e.to_string())?;
        let s = url.to_string();
        if s.len() <= MAX_PREFILL_URL_LEN || keep == 0 {
            return Ok(s);
        }
        keep = keep * 3 / 4;
        if keep < 200 {
            keep = 0;
        }
    }
}

/// Only `https://github.com/<issue_repo>/issues…` may be opened from the UI.
pub fn validate_issue_link(url: &str, repo: &str) -> Result<String, String> {
    let repo = validate_github_repo(repo)?;
    let parsed = url::Url::parse(url.trim()).map_err(|_| "ลิงก์ไม่ถูกต้อง".to_string())?;
    let prefix = format!("/{}/issues", repo.to_ascii_lowercase());
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("github.com")
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || !parsed.path().to_ascii_lowercase().starts_with(&prefix)
    {
        return Err("เปิดได้เฉพาะลิงก์ GitHub Issues ของ repo ที่ตั้งค่าไว้".to_string());
    }
    Ok(parsed.to_string())
}

// ---------------------------------------------------------------------------------------
// GitHub API & Cloudflare Worker Issue Relay
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedIssueEndpoint {
    pub url: String,
    /// `"config"` | `"bundled"` | `"env"` | `"none"`
    pub source: &'static str,
    /// Optional `X-Packing-Cam-Key` header — ONLY populated for `"bundled"` or `"env"`,
    /// never leaked to a custom `"config"` host.
    pub intake_key: Option<String>,
}

fn clean_intake_key(raw: &str) -> Option<String> {
    clean_token_str(raw).ok().flatten()
}

pub(crate) fn resolve_issue_endpoint_with(
    config_endpoint: &str,
    bundled_endpoint: Option<&str>,
    env_endpoint: Option<&str>,
    bundled_key: Option<&str>,
    env_key: Option<&str>,
    allow_test_loopback: bool,
) -> ResolvedIssueEndpoint {
    let trimmed_cfg = config_endpoint.trim();
    if !trimmed_cfg.is_empty() {
        if let Ok(url) = validate_issue_endpoint_inner(trimmed_cfg, allow_test_loopback) {
            return ResolvedIssueEndpoint {
                url,
                source: "config",
                intake_key: None,
            };
        }
    }
    if let Some(raw) = bundled_endpoint.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(url) = validate_issue_endpoint_inner(raw, allow_test_loopback) {
            let intake_key = bundled_key
                .and_then(clean_intake_key)
                .or_else(|| env_key.and_then(clean_intake_key));
            return ResolvedIssueEndpoint {
                url,
                source: "bundled",
                intake_key,
            };
        }
    }
    if let Some(raw) = env_endpoint.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(url) = validate_issue_endpoint_inner(raw, allow_test_loopback) {
            let intake_key = env_key
                .and_then(clean_intake_key)
                .or_else(|| bundled_key.and_then(clean_intake_key));
            return ResolvedIssueEndpoint {
                url,
                source: "env",
                intake_key,
            };
        }
    }
    ResolvedIssueEndpoint {
        url: String::new(),
        source: "none",
        intake_key: None,
    }
}

pub fn resolve_issue_endpoint(config_endpoint: &str) -> ResolvedIssueEndpoint {
    let env_endpoint = std::env::var("PACKING_CAM_ISSUE_ENDPOINT").ok();
    let env_key = std::env::var("PACKING_CAM_ISSUE_INTAKE_KEY").ok();
    resolve_issue_endpoint_with(
        config_endpoint,
        option_env!("PACKING_CAM_ISSUE_ENDPOINT"),
        env_endpoint.as_deref(),
        option_env!("PACKING_CAM_ISSUE_INTAKE_KEY"),
        env_key.as_deref(),
        false,
    )
}

pub fn load_issue_token() -> Option<String> {
    if let Some(stored) = load_update_token_at(&issue_token_path()) {
        return Some(stored);
    }
    std::env::var("PACKING_CAM_ISSUE_TOKEN")
        .ok()
        .and_then(|v| clean_token_str(&v).ok().flatten())
}

pub fn has_issue_token() -> bool {
    load_issue_token().is_some()
}

pub fn describe_github_status(status: u16, repo: &str) -> String {
    match status {
        401 => "GitHub Token ไม่ถูกต้องหรือหมดอายุ — กรุณาให้ผู้ดูแลตั้ง Token ใหม่ในหน้าตั้งค่า".to_string(),
        403 => format!("Token ไม่มีสิทธิ์สร้าง Issue ใน {repo} (ต้องเป็น fine-grained token สิทธิ์ Issues: Read and write) หรือถูกจำกัดอัตราการส่ง"),
        404 => format!("ไม่พบ repository {repo} หรือ Token ไม่มีสิทธิ์เข้าถึง"),
        410 => format!("repository {repo} ปิดระบบ Issues ไว้"),
        422 => "GitHub ปฏิเสธข้อมูลรายงาน (422)".to_string(),
        s if s >= 500 => format!("เซิร์ฟเวอร์ GitHub ขัดข้อง ({s}) — กรุณาลองใหม่ภายหลัง"),
        s => format!("ส่งรายงานไม่สำเร็จ (HTTP {s})"),
    }
}

pub fn describe_relay_status(
    status: u16,
    code: Option<&str>,
    error_msg: Option<&str>,
) -> String {
    let base = match (status, code) {
        (401, _) | (_, Some("unauthorized")) => {
            "ตัวกลางส่งรายงานปฏิเสธคำขอ (401 — รหัสยืนยันไม่ถูกต้อง)".to_string()
        }
        (413, _) => "ข้อมูลรายงานมีขนาดใหญ่เกินกำหนดของตัวกลางส่งรายงาน (413)".to_string(),
        (429, _) | (_, Some("rate_limited")) => {
            "ส่งรายงานถี่เกินกำหนด (429) — กรุณารอสักครู่แล้วลองใหม่".to_string()
        }
        (500, Some("misconfigured")) => {
            "ตัวกลางส่งรายงานยังไม่ได้ตั้งค่า GitHub Token ฝั่งเซิร์ฟเวอร์".to_string()
        }
        (502..=504, _) => {
            format!("ตัวกลางส่งรายงานเชื่อมต่อ GitHub ไม่สำเร็จ (HTTP {status}) — กรุณาลองใหม่ภายหลัง")
        }
        (s, _) if s >= 500 => {
            format!("เซิร์ฟเวอร์ตัวกลางส่งรายงานขัดข้อง (HTTP {s}) — กรุณาลองใหม่ภายหลัง")
        }
        (s, _) => format!("ส่งรายงานผ่านตัวกลางไม่สำเร็จ (HTTP {s})"),
    };
    let clean_err = error_msg
        .map(|m| clip_chars(&strip_controls(m.trim(), false), 200))
        .filter(|m| !m.is_empty());
    match clean_err {
        Some(detail) => format!("{base} — {detail}"),
        None => base,
    }
}

fn is_allowed_github_api_redirect(raw: &str, allow_test_http: bool) -> bool {
    let Ok(url) = url::Url::parse(raw.trim()) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let host = url
        .host_str()
        .map(|h| h.trim_end_matches('.').to_ascii_lowercase());
    if cfg!(test)
        && allow_test_http
        && host.as_deref() == Some("127.0.0.1")
        && matches!(url.scheme(), "http" | "https")
    {
        return true;
    }
    url.scheme() == "https" && url.port().is_none() && host.as_deref() == Some("api.github.com")
}

fn github_redirect_policy(allow_test_http: bool) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 3 {
            attempt.error("มีการ redirect มากเกินไป")
        } else if is_allowed_github_api_redirect(attempt.url().as_str(), allow_test_http) {
            attempt.follow()
        } else {
            attempt.error("ไม่อนุญาตให้ redirect ไปยังโดเมนภายนอก")
        }
    })
}

fn github_client_inner(allow_test_http: bool) -> Result<reqwest::Client, String> {
    let test_http = cfg!(test) && allow_test_http;
    reqwest::Client::builder()
        .https_only(!test_http)
        .user_agent(format!("Packing-Cam/{}", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(60))
        .redirect(github_redirect_policy(test_http))
        .build()
        .map_err(|e| format!("สร้างตัวเชื่อมต่อเครือข่ายไม่สำเร็จ: {}", e.without_url()))
}

fn relay_client_inner(allow_test_http: bool) -> Result<reqwest::Client, String> {
    let test_http = cfg!(test) && allow_test_http;
    reqwest::Client::builder()
        .https_only(!test_http)
        .user_agent(format!("Packing-Cam/{}", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("สร้างตัวเชื่อมต่อเครือข่ายไม่สำเร็จ: {}", e.without_url()))
}

async fn read_http_json_capped(
    mut resp: reqwest::Response,
    service: &str,
) -> Result<(u16, Result<serde_json::Value, String>), String> {
    let status = resp.status().as_u16();
    if let Some(len) = resp.content_length() {
        if len > MAX_HTTP_RESPONSE_BYTES as u64 {
            return Err(format!("คำตอบจาก {service} มีขนาดใหญ่เกินกำหนด"));
        }
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("อ่านคำตอบจาก {service} ไม่สำเร็จ: {}", e.without_url()))?
    {
        if buf.len().saturating_add(chunk.len()) > MAX_HTTP_RESPONSE_BYTES {
            return Err(format!("คำตอบจาก {service} มีขนาดใหญ่เกินกำหนด"));
        }
        buf.extend_from_slice(&chunk);
    }
    let parsed = serde_json::from_slice(&buf)
        .map_err(|e| format!("คำตอบจาก {service} ไม่ใช่ JSON ที่ถูกต้อง: {e}"));
    Ok((status, parsed))
}

async fn github_post(
    client: &reqwest::Client,
    url: &str,
    token: &str,
    payload: &serde_json::Value,
) -> Result<(u16, Result<serde_json::Value, String>), String> {
    let resp = client
        .post(url)
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("เชื่อมต่อ GitHub ไม่สำเร็จ: {}", e.without_url()))?;
    read_http_json_capped(resp, "GitHub").await
}

pub fn format_github_error_detail(json: &serde_json::Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(msg) = json
        .get("message")
        .and_then(|m| m.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(strip_controls(msg, false));
    }
    if let Some(errors) = json.get("errors").and_then(|e| e.as_array()) {
        let mut items: Vec<String> = Vec::new();
        for err in errors.iter().take(5) {
            if let Some(s) = err.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                items.push(strip_controls(s, false));
                continue;
            }
            let field = err.get("field").and_then(|v| v.as_str()).unwrap_or("").trim();
            let code = err.get("code").and_then(|v| v.as_str()).unwrap_or("").trim();
            let msg = err.get("message").and_then(|v| v.as_str()).unwrap_or("").trim();
            let piece = match (field, msg, code) {
                (f, m, _) if !f.is_empty() && !m.is_empty() => format!("{f}: {m}"),
                (f, "", c) if !f.is_empty() && !c.is_empty() => format!("{f} ({c})"),
                ("", m, _) if !m.is_empty() => m.to_string(),
                ("", "", c) if !c.is_empty() => c.to_string(),
                _ => String::new(),
            };
            if !piece.is_empty() {
                items.push(strip_controls(&piece, false));
            }
        }
        if !items.is_empty() {
            parts.push(items.join("; "));
        }
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" — {}", clip_chars(&parts.join(": "), 300))
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmittedIssue {
    pub number: u64,
    pub url: String,
    pub comments_failed: usize,
}

async fn create_github_issue_at(
    api_base: &str,
    repo: &str,
    token: &str,
    draft: &ReportDraft,
    allow_test_http: bool,
) -> Result<SubmittedIssue, String> {
    let repo = validate_github_repo(repo)?;
    let client = github_client_inner(allow_test_http)?;
    let base = api_base.trim_end_matches('/');
    let api = format!("{base}/repos/{repo}/issues");
    let mut payload = serde_json::json!({
        "title": draft.title,
        "body": draft.body,
        "labels": draft.labels,
    });
    let (mut status, mut json_res) = github_post(&client, &api, token, &payload).await?;
    if matches!(status, 422 | 403) {
        // Retry once without labels in case the token cannot create or apply labels.
        if let Some(obj) = payload.as_object_mut() {
            obj.remove("labels");
        }
        (status, json_res) = github_post(&client, &api, token, &payload).await?;
    }
    if status != 201 {
        let detail = json_res
            .as_ref()
            .map(format_github_error_detail)
            .unwrap_or_default();
        return Err(format!("{}{detail}", describe_github_status(status, &repo)));
    }
    let json = json_res
        .map_err(|_| "ได้รับคำตอบไม่สมบูรณ์จาก GitHub (ไม่สามารถอ่านข้อมูล Issue ได้)".to_string())?;
    let number = json
        .get("number")
        .and_then(|n| n.as_u64())
        .filter(|&n| n > 0)
        .ok_or_else(|| "ได้รับคำตอบไม่สมบูรณ์จาก GitHub (ไม่พบหมายเลข Issue)".to_string())?;
    let url = json
        .get("html_url")
        .and_then(|u| u.as_str())
        .and_then(|u| validate_issue_link(u, &repo).ok())
        .unwrap_or_else(|| format!("https://github.com/{repo}/issues/{number}"));

    let mut comments_failed = 0;
    let comments_api = format!("{base}/repos/{repo}/issues/{number}/comments");
    for comment in &draft.log_comments {
        match github_post(
            &client,
            &comments_api,
            token,
            &serde_json::json!({ "body": comment }),
        )
        .await
        {
            Ok((201, Ok(_))) => {}
            Ok((s, _)) => {
                comments_failed += 1;
                tracing::warn!("posting log comment to issue #{number} failed: HTTP {s}");
            }
            Err(err) => {
                comments_failed += 1;
                tracing::warn!("posting log comment to issue #{number} failed: {err}");
            }
        }
    }
    Ok(SubmittedIssue {
        number,
        url,
        comments_failed,
    })
}

async fn create_github_issue(
    repo: &str,
    token: &str,
    draft: &ReportDraft,
) -> Result<SubmittedIssue, String> {
    create_github_issue_at("https://api.github.com", repo, token, draft, false).await
}

pub fn validate_relay_issue_url(url: &str) -> Result<String, String> {
    let parsed = url::Url::parse(url.trim()).map_err(|_| "ลิงก์ Issue จากตัวกลางไม่ถูกต้อง".to_string())?;
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("github.com")
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("ลิงก์ Issue จากตัวกลางต้องอยู่บน https://github.com/ เท่านั้น".to_string());
    }
    let segs: Vec<&str> = parsed.path().split('/').filter(|s| !s.is_empty()).collect();
    if segs.len() < 4 || segs[2] != "issues" || !segs[3].chars().all(|c| c.is_ascii_digit()) {
        return Err("รูปแบบลิงก์ Issue จากตัวกลางไม่ถูกต้อง".to_string());
    }
    Ok(parsed.to_string())
}

pub fn build_relay_payload(
    draft: &ReportDraft,
    app_version: &str,
    report_id: &str,
) -> Result<(Vec<u8>, usize), String> {
    let mut body = clip_chars(&draft.body, MAX_GITHUB_BODY_CHARS);
    let mut comments: Vec<String> = draft
        .log_comments
        .iter()
        .filter(|c| !c.trim().is_empty())
        .take(MAX_RELAY_COMMENTS)
        .map(|c| clip_chars(c, MAX_GITHUB_BODY_CHARS))
        .collect();
    let mut dropped_comments = draft.log_comments.len().saturating_sub(comments.len());
    let title = clip_chars(&draft.title, 200);
    let clean_report_id = clip_chars(report_id, 80);

    let serialize = |b: &str, c: &[String]| -> Result<Vec<u8>, String> {
        serde_json::to_vec(&serde_json::json!({
            "schemaVersion": 1,
            "kind": draft.kind,
            "title": title,
            "body": b,
            "comments": c,
            "labels": draft.labels,
            "appVersion": app_version,
            "reportId": clean_report_id,
        }))
        .map_err(|e| format!("สร้างข้อมูลสำหรับตัวกลางไม่สำเร็จ: {e}"))
    };

    let mut bytes = serialize(&body, &comments)?;
    while bytes.len() > MAX_RELAY_PAYLOAD_BYTES && !comments.is_empty() {
        comments.pop();
        dropped_comments += 1;
        bytes = serialize(&body, &comments)?;
    }
    while bytes.len() > MAX_RELAY_PAYLOAD_BYTES {
        let cur = body.chars().count();
        if cur <= 500 {
            return Err("ข้อมูลรายงานมีขนาดใหญ่เกินกำหนดของตัวกลางส่งรายงาน".to_string());
        }
        body = clip_chars(&body, cur * 3 / 4);
        bytes = serialize(&body, &comments)?;
    }
    Ok((bytes, dropped_comments))
}

#[derive(Debug, Clone)]
pub struct RelaySubmittedIssue {
    pub number: u64,
    pub url: String,
    pub warning: Option<String>,
}

async fn create_relay_issue_inner(
    endpoint: &ResolvedIssueEndpoint,
    draft: &ReportDraft,
    app_version: &str,
    report_id: &str,
    allow_test_http: bool,
) -> Result<RelaySubmittedIssue, String> {
    let validated_url = validate_issue_endpoint_inner(&endpoint.url, allow_test_http)?;
    let (body_bytes, dropped_comments) = build_relay_payload(draft, app_version, report_id)?;
    let client = relay_client_inner(allow_test_http)?;

    let mut req = client
        .post(validated_url.as_str())
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(body_bytes);
    if endpoint.source != "config" {
        if let Some(key) = &endpoint.intake_key {
            req = req.header("X-Packing-Cam-Key", key.as_str());
        }
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("เชื่อมต่อตัวกลางส่งรายงานไม่สำเร็จ: {}", e.without_url()))?;
    let (status, json_res) = read_http_json_capped(resp, "ตัวกลางส่งรายงาน").await?;

    if !matches!(status, 200 | 201) {
        let (code, err_msg) = match &json_res {
            Ok(v) => (
                v.get("code").and_then(|c| c.as_str()),
                v.get("error")
                    .or_else(|| v.get("message"))
                    .and_then(|m| m.as_str()),
            ),
            Err(_) => (None, None),
        };
        return Err(describe_relay_status(status, code, err_msg));
    }

    let json = json_res.map_err(|_| {
        "ได้รับคำตอบไม่สมบูรณ์จากตัวกลางส่งรายงาน (ไม่สามารถอ่านข้อมูล Issue ได้)".to_string()
    })?;
    let number = json
        .get("issueNumber")
        .and_then(|n| n.as_u64())
        .filter(|&n| n > 0)
        .ok_or_else(|| {
            "ได้รับคำตอบไม่สมบูรณ์จากตัวกลางส่งรายงาน (ไม่พบหมายเลข Issue)".to_string()
        })?;
    let url = json
        .get("issueUrl")
        .and_then(|u| u.as_str())
        .ok_or_else(|| {
            "ได้รับคำตอบไม่สมบูรณ์จากตัวกลางส่งรายงาน (ไม่พบลิงก์ Issue)".to_string()
        })
        .and_then(validate_relay_issue_url)?;

    let mut warnings: Vec<String> = Vec::new();
    if let Some(w) = json
        .get("warning")
        .and_then(|v| v.as_str())
        .map(|s| clip_chars(&strip_controls(s.trim(), false), 300))
        .filter(|s| !s.is_empty())
    {
        warnings.push(w);
    }
    if dropped_comments > 0 {
        warnings.push(format!(
            "ตัด log ส่วนเพิ่มเติมออก {dropped_comments} ส่วนเพื่อให้ขนาดอยู่ในขีดจำกัด (ไฟล์ฉบับเต็มอยู่ในเครื่อง)"
        ));
    }

    Ok(RelaySubmittedIssue {
        number,
        url,
        warning: (!warnings.is_empty()).then(|| warnings.join(" · ")),
    })
}

async fn create_relay_issue(
    endpoint: &ResolvedIssueEndpoint,
    draft: &ReportDraft,
    app_version: &str,
    report_id: &str,
) -> Result<RelaySubmittedIssue, String> {
    create_relay_issue_inner(endpoint, draft, app_version, report_id, false).await
}

// ---------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------

struct Collected {
    draft: ReportDraft,
    repo: String,
    redact: bool,
    incident_ids: Vec<String>,
}

fn build_redactor(
    db: &crate::db::Database,
    cfg: &AppConfig,
    current_operator: Option<&String>,
) -> Redactor {
    if !cfg.issue_redact {
        return Redactor::secrets_only();
    }
    let (orders, mut operators) = db.redaction_values(20_000, 2_000).unwrap_or_else(|err| {
        tracing::warn!("loading redaction values failed: {err}");
        (Vec::new(), Vec::new())
    });
    if let Some(current) = current_operator {
        operators.push(current.clone());
    }
    let users: Vec<String> = ["USERNAME", "USER"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .collect();
    Redactor::new(&orders, &operators, &users)
}

fn collect_report(
    db: &crate::db::Database,
    cfg: &AppConfig,
    snapshot: AppSnapshot,
    req: &ReportRequest,
) -> Collected {
    let wanted: HashSet<&str> = req.incident_ids.iter().map(String::as_str).collect();
    let incidents: Vec<Incident> = list_incidents_in(&incidents_dir())
        .into_iter()
        .filter(|i| wanted.contains(i.id.as_str()))
        .collect();
    let mut redactor = build_redactor(db, cfg, req.context.get("operator"));
    let sys = collect_system_info();
    let log = if req.include_logs {
        read_log_tail(&logs_dir(), LOG_TAIL_BYTES)
    } else {
        String::new()
    };
    let draft = build_report(req, &sys, &snapshot, &incidents, &log, &mut redactor);
    Collected {
        draft,
        repo: cfg.issue_repo.clone(),
        redact: cfg.issue_redact,
        incident_ids: incidents.into_iter().map(|i| i.id).collect(),
    }
}

fn app_snapshot(state: &AppState, cfg: &AppConfig) -> AppSnapshot {
    AppSnapshot {
        version: env!("CARGO_PKG_VERSION").to_string(),
        install_kind: state.uninstall_method.to_string(),
        camera_source: cfg.camera_source.clone(),
        cctv_configured: !cfg.cctv_url.trim().is_empty(),
        video_dir: cfg.video_dir.to_string_lossy().to_string(),
        disk_free_bytes: disk_free_bytes(&cfg.video_dir),
        disk_total_bytes: disk_total_bytes(&cfg.video_dir),
        retention_days: cfg.retention_days,
        max_recording_minutes: cfg.max_recording_minutes,
        recording_active: state.engine.is_recording_or_finalizing(),
        config_degraded: cfg.load_degraded,
        recovered_files: count_recovered_files(&cfg.video_dir),
        uptime_secs: clock_base().elapsed().as_secs(),
    }
}

fn config_snapshot(state: &AppState) -> Result<AppConfig, String> {
    state
        .config
        .lock()
        .map(|g| g.clone())
        .map_err(|_| "config lock poisoned".to_string())
}

#[tauri::command]
pub async fn get_pending_incidents() -> Result<Vec<Incident>, String> {
    run_blocking(|| Ok(list_incidents_in(&incidents_dir()))).await
}

#[tauri::command]
pub async fn dismiss_incidents(ids: Vec<String>) -> Result<(), String> {
    run_blocking(move || {
        remove_incidents_in(&incidents_dir(), &ids);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn record_ui_error(
    message: String,
    stack: Option<String>,
    source: Option<String>,
) -> Result<Option<Incident>, String> {
    let message = clip_chars(&strip_controls(message.trim(), false), 500);
    if message.is_empty() || !should_record_ui_error(&message) {
        return Ok(None);
    }
    let source = clip_chars(
        &strip_controls(source.as_deref().unwrap_or("window"), false),
        40,
    );
    let stack = clip_chars(stack.as_deref().unwrap_or(""), 6_000);
    tracing::error!("UI error ({source}): {message}");
    run_blocking(move || {
        Ok(record_incident(
            KIND_UI_ERROR,
            &format!("หน้าจอโปรแกรมเกิดข้อผิดพลาด: {message}"),
            &format!("source: {source}\nmessage: {message}\n\nstack:\n{stack}"),
        ))
    })
    .await
}

#[tauri::command]
pub async fn ui_heartbeat(visible: bool) -> Result<(), String> {
    ui_heartbeat_at(now_ms(), visible);
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportPreview {
    pub title: String,
    pub text: String,
    pub repo: String,
    pub redact: bool,
    pub has_token: bool,
    pub comment_count: usize,
}

#[tauri::command]
pub async fn preview_issue_report(
    state: State<'_, AppState>,
    request: ReportRequest,
) -> Result<ReportPreview, String> {
    let cfg = config_snapshot(&state)?;
    let snapshot = app_snapshot(&state, &cfg);
    let db = state.db.clone();
    run_blocking(move || {
        let collected = collect_report(&db, &cfg, snapshot, &request);
        Ok(ReportPreview {
            title: collected.draft.title.clone(),
            text: collected.draft.full_markdown(),
            repo: collected.repo,
            redact: collected.redact,
            has_token: has_issue_token(),
            comment_count: collected.draft.log_comments.len(),
        })
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitResult {
    /// `api` (GitHub REST API), `relay` (Cloudflare Worker relay), or `browser` (saved locally + pre-filled GitHub page opened).
    pub method: &'static str,
    pub issue_url: Option<String>,
    pub issue_number: Option<u64>,
    pub saved_path: Option<String>,
    pub warning: Option<String>,
}

fn last_submit() -> &'static Mutex<Option<Instant>> {
    static LAST: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    LAST.get_or_init(|| Mutex::new(None))
}

static SUBMIT_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

struct SubmitInFlightGuard;

impl SubmitInFlightGuard {
    fn try_acquire() -> Result<Self, String> {
        if SUBMIT_IN_FLIGHT
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("กำลังส่งรายงานอยู่แล้ว กรุณารอสักครู่".to_string());
        }
        Ok(Self)
    }
}

impl Drop for SubmitInFlightGuard {
    fn drop(&mut self) {
        SUBMIT_IN_FLIGHT.store(false, Ordering::Release);
    }
}

fn check_submit_cooldown(last: &Mutex<Option<Instant>>, now: Instant) -> Result<(), String> {
    let guard = last.lock().map_err(|_| "lock poisoned".to_string())?;
    if let Some(prev) = *guard {
        let since = now.saturating_duration_since(prev);
        if since < MIN_SUBMIT_INTERVAL {
            return Err(format!(
                "เพิ่งส่งรายงานไป กรุณารออีก {} วินาที",
                (MIN_SUBMIT_INTERVAL - since).as_secs().max(1)
            ));
        }
    }
    Ok(())
}

fn record_submit_success(last: &Mutex<Option<Instant>>, now: Instant) {
    if let Ok(mut guard) = last.lock() {
        *guard = Some(now);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubmitRoute {
    Api,
    Relay,
    Browser,
}

fn select_submit_route(
    mode: Option<&str>,
    has_token: bool,
    has_relay: bool,
) -> Result<SubmitRoute, String> {
    match mode.map(str::trim).unwrap_or("auto") {
        "browser" => Ok(SubmitRoute::Browser),
        "api" => {
            if has_token {
                Ok(SubmitRoute::Api)
            } else if has_relay {
                Ok(SubmitRoute::Relay)
            } else {
                Err("ยังไม่ได้ตั้งค่า GitHub Token หรือตัวกลางส่งรายงาน (Issue Relay) — ไม่สามารถส่งรายงานตรงได้".to_string())
            }
        }
        _ => {
            if has_token {
                Ok(SubmitRoute::Api)
            } else if has_relay {
                Ok(SubmitRoute::Relay)
            } else {
                Ok(SubmitRoute::Browser)
            }
        }
    }
}

/// `mode`: `auto` (PAT -> Relay -> browser), `api` (PAT -> Relay -> error), or `browser` (never blocked by submit cooldown).
#[tauri::command]
pub async fn submit_issue_report(
    state: State<'_, AppState>,
    request: ReportRequest,
    mode: Option<String>,
) -> Result<SubmitResult, String> {
    let cfg = config_snapshot(&state)?;
    let snapshot = app_snapshot(&state, &cfg);
    let db = state.db.clone();
    let mode_norm = mode.as_deref().map(str::trim).unwrap_or("auto").to_string();
    let force_browser = mode_norm == "browser";

    let (collected, token, relay, saved) = run_blocking(move || {
        let collected = collect_report(&db, &cfg, snapshot, &request);
        let token = if force_browser {
            None
        } else {
            load_issue_token()
        };
        let relay = if force_browser || token.is_some() {
            ResolvedIssueEndpoint {
                url: String::new(),
                source: "none",
                intake_key: None,
            }
        } else {
            resolve_issue_endpoint(&cfg.issue_endpoint)
        };
        let saved = save_report_in(&reports_dir(), &collected.draft);
        Ok((collected, token, relay, saved))
    })
    .await?;

    let saved_path = saved
        .as_ref()
        .ok()
        .map(|p| p.to_string_lossy().to_string());
    if let Err(err) = &saved {
        tracing::warn!("saving local report copy failed: {err}");
    }

    let route = select_submit_route(
        Some(mode_norm.as_str()),
        token.is_some(),
        !relay.url.is_empty(),
    )?;

    if matches!(route, SubmitRoute::Api | SubmitRoute::Relay) {
        // Cooldown is checked ONLY for direct API/relay submits and stamped ONLY on success,
        // so an API/relay error never blocks retries or immediate `mode: "browser"` fallback.
        check_submit_cooldown(last_submit(), Instant::now())?;
        let _in_flight = SubmitInFlightGuard::try_acquire()?;

        match route {
            SubmitRoute::Api => {
                let tok = token.expect("token verified by select_submit_route");
                let issue = create_github_issue(&collected.repo, &tok, &collected.draft).await?;
                record_submit_success(last_submit(), Instant::now());
                tracing::info!("problem report submitted via GitHub API as issue #{}", issue.number);
                let ids = collected.incident_ids.clone();
                let _ = run_blocking(move || {
                    remove_incidents_in(&incidents_dir(), &ids);
                    Ok(())
                })
                .await;
                return Ok(SubmitResult {
                    method: "api",
                    issue_url: Some(issue.url),
                    issue_number: Some(issue.number),
                    saved_path,
                    warning: (issue.comments_failed > 0).then(|| {
                        format!(
                            "ส่ง log ส่วนเพิ่มเติมไม่สำเร็จ {} ส่วน (ไฟล์ฉบับเต็มอยู่ในเครื่อง)",
                            issue.comments_failed
                        )
                    }),
                });
            }
            SubmitRoute::Relay => {
                let report_id = saved
                    .as_ref()
                    .ok()
                    .and_then(|p| p.file_stem())
                    .and_then(|s| s.to_str())
                    .map(String::from)
                    .unwrap_or_else(|| format!("report-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]));
                let issue = create_relay_issue(
                    &relay,
                    &collected.draft,
                    env!("CARGO_PKG_VERSION"),
                    &report_id,
                )
                .await?;
                record_submit_success(last_submit(), Instant::now());
                tracing::info!("problem report submitted via relay as issue #{}", issue.number);
                let ids = collected.incident_ids.clone();
                let _ = run_blocking(move || {
                    remove_incidents_in(&incidents_dir(), &ids);
                    Ok(())
                })
                .await;
                return Ok(SubmitResult {
                    method: "relay",
                    issue_url: Some(issue.url),
                    issue_number: Some(issue.number),
                    saved_path,
                    warning: issue.warning,
                });
            }
            SubmitRoute::Browser => unreachable!(),
        }
    }

    // Browser fallback: the user signs in to GitHub and attaches the saved file.
    let Some(path) = saved_path.clone() else {
        return Err(saved
            .err()
            .unwrap_or_else(|| "บันทึกไฟล์รายงานไม่สำเร็จ".to_string()));
    };
    let mut note_redactor = if collected.redact {
        Redactor::new(&[], &[], &[])
    } else {
        Redactor::secrets_only()
    };
    let body = format!(
        "{}\n\n> 📎 ไฟล์รายงานฉบับเต็ม (รวม log) อยู่ที่ `{}` — กรุณาลากไฟล์นี้มาแนบในช่องนี้ก่อนกด Submit",
        collected.draft.summary_body,
        note_redactor.redact(&path)
    );
    let url = prefilled_issue_url(
        &collected.repo,
        &collected.draft.title,
        &body,
        &collected.draft.labels,
    )?;
    let open_path = PathBuf::from(&path);
    let ids = collected.incident_ids.clone();
    let warning = run_blocking(move || {
        let mut problems = Vec::new();
        if let Err(err) = open_external(&url) {
            problems.push(err);
        }
        if let Err(err) = reveal_in_explorer(&open_path) {
            problems.push(err);
        }
        remove_incidents_in(&incidents_dir(), &ids);
        Ok((!problems.is_empty()).then(|| problems.join(" · ")))
    })
    .await?;
    Ok(SubmitResult {
        method: "browser",
        issue_url: None,
        issue_number: None,
        saved_path: Some(path),
        warning,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportLogsResult {
    pub path: String,
    pub bytes: u64,
    pub redacted: bool,
}

/// Saves machine info + pending incidents + the full log as a `.txt` file where the user
/// chooses (Save dialog), then shows it in Explorer. `Ok(None)` when the user cancels.
#[tauri::command]
pub async fn export_logs(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    description: Option<String>,
    context: Option<BTreeMap<String, String>>,
) -> Result<Option<ExportLogsResult>, String> {
    let cfg = config_snapshot(&state)?;
    let snapshot = app_snapshot(&state, &cfg);
    let db = state.db.clone();
    let parent_win = app.get_window("main");
    let default_name = export_file_name(
        &std::env::var("COMPUTERNAME").unwrap_or_default(),
        Local::now(),
    );

    let picked = tokio::task::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new()
            .set_title("บันทึก log สำหรับส่งเอง")
            .set_file_name(&default_name)
            .add_filter("ไฟล์ข้อความ", &["txt"]);
        if let Some(desktop) = directories::UserDirs::new()
            .and_then(|u| u.desktop_dir().map(Path::to_path_buf))
            .filter(|d| d.is_dir())
        {
            dialog = dialog.set_directory(desktop);
        }
        if let Some(ref win) = parent_win {
            dialog = dialog.set_parent(win);
        }
        dialog.save_file()
    })
    .await
    .map_err(|e| format!("เปิดหน้าต่างบันทึกไฟล์ไม่สำเร็จ: {e}"))?;
    let Some(dest) = picked else {
        return Ok(None);
    };

    let redacted = cfg.issue_redact;
    run_blocking(move || {
        let context = context.unwrap_or_default();
        let mut redactor = build_redactor(&db, &cfg, context.get("operator"));
        let text = build_log_export(
            &collect_system_info(),
            &snapshot,
            &list_incidents_in(&incidents_dir()),
            &read_log_tail(&logs_dir(), EXPORT_LOG_BYTES),
            description.as_deref().unwrap_or(""),
            context,
            &mut redactor,
        );
        let written = write_log_export(&dest, &text)?;
        tracing::info!("log export saved ({} bytes)", text.len());
        if let Err(err) = reveal_in_explorer(&written) {
            tracing::warn!("revealing exported log failed: {err}");
        }
        Ok(Some(ExportLogsResult {
            path: written.to_string_lossy().to_string(),
            bytes: text.len() as u64,
            redacted,
        }))
    })
    .await
}

#[derive(Debug, Clone)]
enum TokenChange {
    Unchanged,
    Clear,
    Save(String),
}

struct ValidatedIssueSettings {
    new_repo: Option<String>,
    new_endpoint: Option<String>,
    redact: Option<bool>,
    token_change: TokenChange,
}

fn validate_issue_report_settings_input(
    repo: Option<String>,
    token: Option<String>,
    clear_token: Option<bool>,
    redact: Option<bool>,
    endpoint: Option<String>,
    clear_endpoint: Option<bool>,
) -> Result<ValidatedIssueSettings, String> {
    let new_repo = match repo.as_deref().map(str::trim) {
        Some(r) if !r.is_empty() => Some(validate_github_repo(r)?),
        _ => None,
    };
    let new_endpoint = if clear_endpoint == Some(true) {
        Some(String::new())
    } else {
        match endpoint.as_deref().map(str::trim) {
            Some(ep) if !ep.is_empty() => Some(validate_issue_endpoint(ep)?),
            _ => None,
        }
    };
    let token_change = if clear_token == Some(true) {
        TokenChange::Clear
    } else if let Some(raw) = token {
        match clean_token_str(&raw)? {
            Some(clean) => TokenChange::Save(clean),
            None => TokenChange::Unchanged,
        }
    } else {
        TokenChange::Unchanged
    };
    Ok(ValidatedIssueSettings {
        new_repo,
        new_endpoint,
        redact,
        token_change,
    })
}

fn apply_issue_report_settings_with<S>(
    config_arc: &Mutex<AppConfig>,
    token_path: &Path,
    validated: ValidatedIssueSettings,
    save_fn: S,
) -> Result<AppConfig, String>
where
    S: FnOnce(&AppConfig) -> Result<(), String>,
{
    // Persist AppConfig FIRST so a failed config save (e.g. load_degraded) never leaves
    // issue-token.bin partially written/deleted.
    let snapshot = if validated.new_repo.is_some()
        || validated.new_endpoint.is_some()
        || validated.redact.is_some()
    {
        update_config_transactionally(
            config_arc,
            |cfg| {
                if let Some(r) = &validated.new_repo {
                    cfg.issue_repo = r.clone();
                }
                if let Some(ep) = &validated.new_endpoint {
                    cfg.issue_endpoint = ep.clone();
                }
                if let Some(v) = validated.redact {
                    cfg.issue_redact = v;
                }
                Ok(())
            },
            save_fn,
        )?
    } else {
        config_arc
            .lock()
            .map(|g| g.clone())
            .map_err(|_| "config lock poisoned".to_string())?
    };

    match validated.token_change {
        TokenChange::Clear => clear_update_token_at(token_path)?,
        TokenChange::Save(raw) => save_update_token_at(token_path, &raw)?,
        TokenChange::Unchanged => {}
    }

    Ok(snapshot)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn set_issue_report_settings(
    state: State<'_, AppState>,
    repo: Option<String>,
    token: Option<String>,
    clear_token: Option<bool>,
    redact: Option<bool>,
    endpoint: Option<String>,
    clear_endpoint: Option<bool>,
) -> Result<RuntimeInfo, String> {
    let validated = validate_issue_report_settings_input(
        repo,
        token,
        clear_token,
        redact,
        endpoint,
        clear_endpoint,
    )?;
    let config_arc = state.config.clone();
    let uninstall_method = state.uninstall_method;
    let media_base_url = state.media_base_url.clone();
    let media_token = state.media_token.clone();
    let active_recording = state.engine.active_recording();
    run_blocking(move || {
        let snapshot = apply_issue_report_settings_with(
            &config_arc,
            &issue_token_path(),
            validated,
            AppConfig::save,
        )?;
        Ok(build_runtime_info(
            snapshot,
            uninstall_method,
            &media_base_url,
            &media_token,
            active_recording,
        ))
    })
    .await
}

#[tauri::command]
pub async fn open_issue_report_link(
    state: State<'_, AppState>,
    url: String,
) -> Result<(), String> {
    let repo = config_snapshot(&state)?.issue_repo;
    let safe = validate_issue_link(&url, &repo)?;
    run_blocking(move || open_external(&safe)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pcam-issue-{name}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn incidents_roundtrip_prune_and_reject_bad_ids() {
        let dir = temp_dir("incidents");
        let a = record_incident_in(&dir, KIND_PANIC, "boom\u{7}", "line1\nline2").unwrap();
        assert_eq!(a.kind, KIND_PANIC);
        assert_eq!(a.summary, "boom");
        assert!(a.details.contains('\n'));
        let unknown = record_incident_in(&dir, "../evil", "x", "").unwrap();
        assert_eq!(unknown.kind, KIND_MANUAL);
        assert_eq!(list_incidents_in(&dir).len(), 2);

        remove_incidents_in(&dir, &["../../etc/passwd".to_string(), a.id.clone()]);
        let left = list_incidents_in(&dir);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, unknown.id);

        for _ in 0..(MAX_PENDING_INCIDENTS + 5) {
            record_incident_in(&dir, KIND_HANG, "h", "").unwrap();
        }
        assert_eq!(list_incidents_in(&dir).len(), MAX_PENDING_INCIDENTS);

        fs::write(dir.join("not-json.json"), b"{oops").unwrap();
        assert_eq!(list_incidents_in(&dir).len(), MAX_PENDING_INCIDENTS);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_marker_detects_unclean_exit_once() {
        let dir = temp_dir("session");
        let marker = dir.join("session.json");
        let incidents = dir.join("incidents");

        assert!(begin_session_at(&marker, &incidents).is_none(), "first run is clean");
        assert!(marker.exists());
        // The process "dies": marker stays → next start records an unclean exit.
        let unclean = begin_session_at(&marker, &incidents).expect("unclean exit");
        assert_eq!(unclean.kind, KIND_UNCLEAN_EXIT);

        end_session_at(&marker);
        assert!(!marker.exists());
        assert!(begin_session_at(&marker, &incidents).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_marker_skips_unclean_exit_already_explained_by_panic() {
        let dir = temp_dir("session-panic");
        let marker = dir.join("session.json");
        let incidents = dir.join("incidents");
        begin_session_at(&marker, &incidents);
        // A panic of this (same) session is on disk.
        record_incident_in(&incidents, KIND_PANIC, "boom", "").unwrap();
        assert!(begin_session_at(&marker, &incidents).is_none());
        assert_eq!(list_incidents_in(&incidents).len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hang_tracker_reports_start_and_recovery() {
        let mut t = HangTracker::default();
        assert_eq!(t.observe(2_000, Some(5_000)), None);
        assert_eq!(
            t.observe(21_000, Some(1_000)),
            Some(HangEvent::Started {
                target: HangTarget::MainThread,
                lag_ms: 21_000
            })
        );
        assert_eq!(t.observe(40_000, None), None, "still hung");
        assert_eq!(
            t.observe(1_000, None),
            Some(HangEvent::Recovered {
                target: HangTarget::MainThread,
                longest_lag_ms: 40_000
            })
        );

        // UI heartbeats only count while visible; hidden page = recovered.
        assert_eq!(t.observe(1_000, None), None);
        assert_eq!(
            t.observe(1_000, Some(31_000)),
            Some(HangEvent::Started {
                target: HangTarget::Ui,
                lag_ms: 31_000
            })
        );
        assert_eq!(
            t.observe(1_000, None),
            Some(HangEvent::Recovered {
                target: HangTarget::Ui,
                longest_lag_ms: 31_000
            })
        );
    }

    #[test]
    fn windows_11_product_name_is_corrected() {
        assert_eq!(
            normalize_windows_product_name("Windows 10 Pro", "22631"),
            "Windows 11 Pro"
        );
        assert_eq!(
            normalize_windows_product_name("Windows 10 Pro", "19045"),
            "Windows 10 Pro"
        );
        assert_eq!(
            normalize_windows_product_name("Windows 10 Home", ""),
            "Windows 10 Home"
        );
    }

    #[test]
    fn redactor_masks_orders_operators_users_and_secrets() {
        let orders = vec![
            "ORD-12345".to_string(),
            "SO/2026 77".to_string(),
            "12".to_string(),
        ];
        let operators = vec!["Ann".to_string(), "สมชาย ใจดี".to_string()];
        let users = vec!["packer".to_string()];
        let mut r = Redactor::new(&orders, &operators, &users);
        let log = "start order=ORD-12345 operator=\"Ann\" by สมชาย ใจดี\n\
                   saved 2026-12/2026-12-04/ORD-12345-20261204-101500-123-a1b2c3d4.mp4\n\
                   other 2026-12/2026-12-04/SECRET-9-20261204-101500-123-deadbeef.mp4\n\
                   order SO/2026 77 done. ORD-12345.\n\
                   path C:\\Users\\packer\\AppData\\Local\\PackingCam\\logs\n\
                   cctv rtsp://admin:hunter2@10.0.0.5/stream token ghp_abcdefghijklmnopqrstuvwxyz\n\
                   http://127.0.0.1:5000/media/0123456789abcdef0123/preview.mjpeg\n\
                   order 12 and Annie stay";
        let out = r.redact(log);
        assert!(!out.contains("ORD-12345"), "{out}");
        assert!(!out.contains("SECRET-9"), "{out}");
        assert!(!out.contains("Ann\""), "{out}");
        assert!(!out.contains("สมชาย"), "{out}");
        assert!(!out.contains("SO/2026 77"), "{out}");
        assert!(!out.contains("packer"), "{out}");
        assert!(!out.contains("hunter2"), "{out}");
        assert!(!out.contains("ghp_abc"), "{out}");
        assert!(!out.contains("0123456789abcdef0123"), "{out}");
        assert!(
            out.contains("[ORDER-1]-20261204-101500-123-a1b2c3d4.mp4"),
            "{out}"
        );
        assert!(out.contains("[ORDER-1]."), "trailing dot kept: {out}");
        assert!(out.contains("[OPERATOR-1]"), "{out}");
        assert!(out.contains("C:\\Users\\<user>\\AppData"), "{out}");
        // Short / partial values are left alone.
        assert!(out.contains("order 12 and Annie stay"), "{out}");
    }

    #[test]
    fn secrets_only_redactor_keeps_business_data() {
        let mut r = Redactor::secrets_only();
        let out = r.redact("ORD-1 C:\\Users\\packer rtsp://u:p@cam/x github_pat_0123456789abcdef");
        assert!(out.contains("ORD-1"));
        assert!(out.contains("packer"));
        assert!(!out.contains("u:p@"));
        assert!(out.contains("[REDACTED-TOKEN]"));
    }

    #[test]
    fn split_log_tail_keeps_newest_lines_in_body() {
        let log: String = (0..100).map(|i| format!("line-{i:03}\n")).collect();
        // 9 characters per line: a budget of 89 holds 9 lines.
        let (first, chunks, dropped) = split_log_tail(&log, 89, 89, 2);
        assert!(
            first.starts_with("line-091") && first.ends_with("line-099"),
            "{first}"
        );
        assert_eq!(chunks.len(), 2);
        assert!(chunks[0].starts_with("line-082") && chunks[0].ends_with("line-090"));
        assert!(chunks[1].ends_with("line-081"));
        assert_eq!(dropped, 73 * 9);
        let (all, none, dropped) = split_log_tail(&log, 10_000, 10_000, 2);
        assert!(all.starts_with("line-000"));
        assert!(none.is_empty());
        assert_eq!(dropped, 0);
        let (long, _, _) = split_log_tail(&"x".repeat(500), 100, 100, 0);
        assert!(long.chars().count() < 100);
    }

    fn sample_sys() -> SystemInfo {
        SystemInfo {
            computer_name: "PACK-PC-01".into(),
            manufacturer: "Dell Inc.".into(),
            model: "OptiPlex 7090".into(),
            cpu: "Intel(R) Core(TM) i5".into(),
            cpu_threads: 8,
            ram_total_bytes: Some(16 * 1_073_741_824),
            ram_available_bytes: Some(8 * 1_073_741_824),
            os_name: "Windows 11 Pro".into(),
            os_display_version: "23H2".into(),
            os_build: "22631.4602".into(),
            arch: "x86_64".into(),
            webview_version: "131.0".into(),
            utc_offset: "UTC+07:00".into(),
        }
    }

    #[test]
    fn report_contains_machine_os_and_stays_under_github_limits() {
        let incident = Incident {
            id: "20261204-101500-hang-abcd1234".into(),
            kind: KIND_HANG.into(),
            occurred_at: "2026-12-04T10:15:00+07:00".into(),
            app_version: "1.0.17".into(),
            session_id: "s".into(),
            summary: "ค้าง 25 วินาที".into(),
            details: "target: Ui\n```fence```".into(),
        };
        let req = ReportRequest {
            kind: KIND_HANG.into(),
            title: "ค้างตอนสแกน ORD-12345 @someone".into(),
            description: "สแกน ORD-12345 แล้วจอค้าง | ping @octocat".into(),
            include_logs: true,
            incident_ids: vec![incident.id.clone()],
            context: BTreeMap::from([
                ("cameraState".to_string(), "ready|ok".to_string()),
                ("bad key!".to_string(), "x".to_string()),
            ]),
        };
        let app = AppSnapshot {
            version: "1.0.17".into(),
            install_kind: "nsis".into(),
            ..Default::default()
        };
        let log: String = (0..20_000)
            .map(|i| format!("2026-12-04 INFO line {i} ORD-12345\n"))
            .collect();
        let mut r = Redactor::new(&["ORD-12345".to_string()], &[], &[]);
        let draft = build_report(&req, &sample_sys(), &app, &[incident], &log, &mut r);

        assert!(draft.title.starts_with("[ค้าง] "), "{}", draft.title);
        assert!(draft.title.contains("v1.0.17"));
        assert!(!draft.title.contains("ORD-12345"));
        for text in std::iter::once(&draft.body).chain(draft.log_comments.iter()) {
            assert!(
                text.chars().count() < 65_536,
                "too long: {}",
                text.chars().count()
            );
            assert!(!text.contains("ORD-12345"));
        }
        assert!(draft.body.contains("PACK-PC-01"));
        assert!(draft.body.contains("Dell Inc. / OptiPlex 7090"));
        assert!(draft
            .body
            .contains("Windows 11 Pro 23H2 (build 22631.4602) x86_64"));
        assert!(draft.body.contains("16.0 GB (ว่าง 8.0 GB)"));
        assert!(draft.body.contains("ui.cameraState"));
        assert!(!draft.body.contains("bad key"));
        assert!(!draft.body.contains("@octocat"), "mentions neutralized");
        assert!(draft.body.contains("\\|"), "table pipes escaped");
        assert!(!draft.body.contains("```fence"), "fences neutralized");
        assert!(draft.body.contains("line 19999"), "newest log line in body");
        assert_eq!(draft.log_comments.len(), MAX_LOG_COMMENTS);
        assert!(!draft.summary_body.contains("line 19999"));
        assert!(draft.labels.contains(&"hang".to_string()));
        assert!(draft.full_markdown().starts_with("# [ค้าง]"));
    }

    #[test]
    fn report_without_logs_and_default_title() {
        let req = ReportRequest {
            include_logs: false,
            ..Default::default()
        };
        let app = AppSnapshot {
            version: "1.0.17".into(),
            ..Default::default()
        };
        let mut r = Redactor::secrets_only();
        let draft = build_report(&req, &sample_sys(), &app, &[], "secret log", &mut r);
        assert!(draft.title.starts_with("[รายงานปัญหา] พบปัญหาการใช้งาน"));
        assert!(!draft.body.contains("secret log"));
        assert!(draft.log_comments.is_empty());
        assert_eq!(draft.kind, KIND_MANUAL);
    }

    #[test]
    fn prefilled_url_fits_and_links_are_restricted_to_repo() {
        let body = "ก".repeat(20_000);
        let url =
            prefilled_issue_url("Korraphol/Packing-Cam", "t", &body, &["bug".into()]).unwrap();
        assert!(url.len() <= MAX_PREFILL_URL_LEN, "{}", url.len());
        assert!(url.starts_with("https://github.com/Korraphol/Packing-Cam/issues/new?"));
        assert!(prefilled_issue_url("evil.com/x/y", "t", "b", &[]).is_err());

        assert!(validate_issue_link(
            "https://github.com/Korraphol/Packing-Cam/issues/12",
            "Korraphol/Packing-Cam"
        )
        .is_ok());
        for bad in [
            "https://github.com/Other/Repo/issues/1",
            "http://github.com/Korraphol/Packing-Cam/issues/1",
            "https://github.com.evil.com/Korraphol/Packing-Cam/issues/1",
            "https://user@github.com/Korraphol/Packing-Cam/issues/1",
            "https://github.com/Korraphol/Packing-Cam/settings",
            "file:///C:/Windows/system32/calc.exe",
        ] {
            assert!(
                validate_issue_link(bad, "Korraphol/Packing-Cam").is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn github_status_messages_are_actionable() {
        assert!(describe_github_status(401, "a/b").contains("Token"));
        assert!(describe_github_status(403, "a/b").contains("Issues"));
        assert!(describe_github_status(404, "a/b").contains("a/b"));
        assert!(describe_github_status(503, "a/b").contains("503"));
    }

    #[test]
    fn log_tail_reads_rotated_file_and_drops_partial_line() {
        let dir = temp_dir("logs");
        fs::write(dir.join(format!("{LOG_FILE_NAME}.1")), "old-1\nold-2\n").unwrap();
        fs::write(dir.join(LOG_FILE_NAME), "new-1\nnew-2\n").unwrap();
        let all = read_log_tail(&dir, 1_000_000);
        assert_eq!(all, "old-1\nold-2\nnew-1\nnew-2\n");
        let tail = read_log_tail(&dir, 8);
        assert_eq!(tail, "new-2\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_reports_are_capped() {
        let dir = temp_dir("reports");
        let draft = build_report(
            &ReportRequest::default(),
            &sample_sys(),
            &AppSnapshot::default(),
            &[],
            "",
            &mut Redactor::secrets_only(),
        );
        for _ in 0..(MAX_SAVED_REPORTS + 3) {
            save_report_in(&dir, &draft).unwrap();
        }
        let count = fs::read_dir(&dir).unwrap().count();
        assert_eq!(count, MAX_SAVED_REPORTS);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_file_name_is_filename_safe() {
        let at = Local.with_ymd_and_hms(2026, 12, 4, 9, 5, 7).unwrap();
        assert_eq!(
            export_file_name("PACK-PC-01", at),
            "PackingCam-log-PACK-PC-01-20261204-090507.txt"
        );
        assert_eq!(
            export_file_name("เครื่อง แพ็ก/1", at),
            "PackingCam-log-1-20261204-090507.txt"
        );
        assert_eq!(
            export_file_name("", at),
            "PackingCam-log-PC-20261204-090507.txt"
        );
    }

    #[test]
    fn log_export_contains_full_log_machine_info_and_is_masked() {
        let log: String = (0..50_000)
            .map(|i| format!("2026-12-04 INFO line {i} order=ORD-12345\n"))
            .collect();
        let incident = Incident {
            id: "20261204-101500-panic-abcd1234".into(),
            kind: KIND_PANIC.into(),
            occurred_at: "2026-12-04T10:15:00+07:00".into(),
            app_version: "1.0.17".into(),
            session_id: "s".into(),
            summary: "boom".into(),
            details: String::new(),
        };
        let mut r = Redactor::new(&["ORD-12345".to_string()], &[], &[]);
        let text = build_log_export(
            &sample_sys(),
            &AppSnapshot {
                version: "1.0.17".into(),
                ..Default::default()
            },
            &[incident],
            &log,
            "ส่งให้ทีม IT",
            BTreeMap::new(),
            &mut r,
        );
        assert!(text.starts_with('\u{FEFF}'));
        assert!(text.contains("PACK-PC-01"));
        assert!(text.contains("Windows 11 Pro 23H2"));
        assert!(text.contains("ส่งให้ทีม IT"));
        assert!(text.contains("boom"), "pending incidents listed");
        assert!(text.contains("line 0 "), "whole log, not just the tail");
        assert!(text.contains("line 49999 "));
        assert!(!text.contains("ORD-12345"));
        assert!(!text.contains("ผู้ใช้เลือกไม่แนบ log"));
    }

    #[test]
    fn write_log_export_saves_and_refuses_bad_targets() {
        let dir = temp_dir("export");
        let dest = dir.join("out.txt");
        let written = write_log_export(&dest, "hello").unwrap();
        assert_eq!(fs::read_to_string(&written).unwrap(), "hello");
        // Overwriting a file the user picked in the Save dialog is allowed.
        write_log_export(&dest, "again").unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "again");
        assert!(write_log_export(&dir, "x").is_err(), "a folder is not a file");
        assert!(write_log_export(&dir.join("missing/out.txt"), "x").is_err());
        let leftovers = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftovers, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    fn sample_draft(with_comments: bool) -> ReportDraft {
        ReportDraft {
            title: "[ค้าง] ตัวอย่างปัญหา · v1.0.18".to_string(),
            body: "รายละเอียดตัวอย่าง".to_string(),
            log_comments: if with_comments {
                vec!["log part 1".to_string(), "log part 2".to_string()]
            } else {
                Vec::new()
            },
            summary_body: "สรุป".to_string(),
            labels: vec![
                "bug".to_string(),
                "packing-cam-report".to_string(),
                "hang".to_string(),
            ],
            kind: KIND_HANG.to_string(),
        }
    }

    async fn spawn_mock_http(router: axum::Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        format!("http://{addr}")
    }

    #[test]
    fn resolve_issue_endpoint_precedence_and_intake_key_isolation() {
        let bundled = resolve_issue_endpoint_with(
            "",
            Some("https://bundled.example.workers.dev/v1/report"),
            Some("https://env.example.workers.dev/v1/report"),
            Some("bundled-secret"),
            Some("env-secret"),
            false,
        );
        assert_eq!(bundled.source, "bundled");
        assert_eq!(bundled.url, "https://bundled.example.workers.dev/v1/report");
        assert_eq!(bundled.intake_key.as_deref(), Some("bundled-secret"));

        // Custom config overrides bundled/env and MUST NEVER receive the bundled/env intake key.
        let custom = resolve_issue_endpoint_with(
            "https://custom.example.com/report",
            Some("https://bundled.example.workers.dev/v1/report"),
            Some("https://env.example.workers.dev/v1/report"),
            Some("bundled-secret"),
            Some("env-secret"),
            false,
        );
        assert_eq!(custom.source, "config");
        assert_eq!(custom.url, "https://custom.example.com/report");
        assert!(custom.intake_key.is_none());

        // Env fallback when bundled is absent.
        let from_env = resolve_issue_endpoint_with(
            "",
            None,
            Some("https://env.example.workers.dev/v1/report"),
            None,
            Some("env-secret"),
            false,
        );
        assert_eq!(from_env.source, "env");
        assert_eq!(from_env.intake_key.as_deref(), Some("env-secret"));

        // Invalid custom config falls back safely.
        let none = resolve_issue_endpoint_with(
            "http://127.0.0.1:8787/report",
            None,
            None,
            None,
            None,
            false,
        );
        assert_eq!(none.source, "none");
        assert!(none.url.is_empty());
    }

    #[test]
    fn select_submit_route_and_cooldown_behavior() {
        assert_eq!(select_submit_route(Some("browser"), true, true).unwrap(), SubmitRoute::Browser);
        assert_eq!(select_submit_route(Some("auto"), true, true).unwrap(), SubmitRoute::Api);
        assert_eq!(select_submit_route(Some("auto"), false, true).unwrap(), SubmitRoute::Relay);
        assert_eq!(select_submit_route(Some("auto"), false, false).unwrap(), SubmitRoute::Browser);
        assert_eq!(select_submit_route(Some("api"), false, true).unwrap(), SubmitRoute::Relay);
        assert!(select_submit_route(Some("api"), false, false).is_err());

        // Cooldown is only enforced after record_submit_success, never before.
        let last = Mutex::new(None);
        let t0 = Instant::now();
        assert!(check_submit_cooldown(&last, t0).is_ok());
        // Failed attempt does not call record_submit_success -> immediate retry allowed.
        assert!(check_submit_cooldown(&last, t0 + Duration::from_secs(1)).is_ok());
        // After success -> blocked for MIN_SUBMIT_INTERVAL.
        record_submit_success(&last, t0);
        assert!(check_submit_cooldown(&last, t0 + Duration::from_secs(5)).is_err());
        assert!(check_submit_cooldown(&last, t0 + MIN_SUBMIT_INTERVAL).is_ok());
    }

    #[test]
    fn body_budget_never_exceeds_github_limit_even_with_huge_summary() {
        let big_incidents: Vec<Incident> = (0..5)
            .map(|i| Incident {
                id: format!("20261205-00000{i}-panic-abcdef0{i}"),
                kind: KIND_PANIC.into(),
                occurred_at: "2026-12-05T00:00:00+07:00".into(),
                app_version: "1.0.18".into(),
                session_id: "sess".into(),
                summary: "พัง".repeat(150),
                details: "x".repeat(4_000),
            })
            .collect();
        let mut ctx = BTreeMap::new();
        for i in 0..30 {
            ctx.insert(format!("key_{i}"), "v".repeat(300));
        }
        let req = ReportRequest {
            kind: KIND_PANIC.into(),
            title: "big".into(),
            description: "@user ".repeat(1_000),
            include_logs: true,
            incident_ids: big_incidents.iter().map(|i| i.id.clone()).collect(),
            context: ctx,
        };
        let log: String = (0..5_000)
            .map(|i| format!("2026-12-05 INFO line {i} something\n"))
            .collect();
        let mut r = Redactor::secrets_only();
        let draft = build_report(
            &req,
            &sample_sys(),
            &AppSnapshot {
                version: "1.0.18".into(),
                ..Default::default()
            },
            &big_incidents,
            &log,
            &mut r,
        );
        assert!(
            draft.body.chars().count() <= MAX_GITHUB_BODY_CHARS,
            "body too large: {}",
            draft.body.chars().count()
        );
    }

    #[test]
    fn transactional_settings_does_not_write_token_when_config_save_fails() {
        let dir = temp_dir("settings-tx");
        let cfg = AppConfig::load_from_paths(&dir.join("cfg"), &dir.join("data"));
        let config_arc = Mutex::new(cfg);
        let token_path = dir.join("issue-token.bin");

        let validated = validate_issue_report_settings_input(
            Some("Korraphol/Packing-Cam".into()),
            Some("github_pat_test_secret_1234567890".into()),
            None,
            Some(false),
            Some("https://relay.example.workers.dev/v1/report".into()),
            None,
        )
        .unwrap();

        let err = apply_issue_report_settings_with(&config_arc, &token_path, validated, |_| {
            Err("config degraded".to_string())
        })
        .unwrap_err();
        assert_eq!(err, "config degraded");
        assert!(
            !token_path.exists(),
            "token file must NOT be created when AppConfig::save fails"
        );
        assert!(config_arc.lock().unwrap().issue_endpoint.is_empty());

        // Succeeds cleanly once save_fn succeeds.
        let validated_ok = validate_issue_report_settings_input(
            Some("Korraphol/Packing-Cam".into()),
            Some("github_pat_test_secret_1234567890".into()),
            None,
            Some(false),
            Some("https://relay.example.workers.dev/v1/report".into()),
            None,
        )
        .unwrap();
        let updated = apply_issue_report_settings_with(&config_arc, &token_path, validated_ok, |_| Ok(()))
            .unwrap();
        assert_eq!(updated.issue_endpoint, "https://relay.example.workers.dev/v1/report");
        assert!(!updated.issue_redact);
        assert!(token_path.exists());
        assert_eq!(
            load_update_token_at(&token_path).as_deref(),
            Some("github_pat_test_secret_1234567890")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn relay_posts_payload_comments_and_intake_key_only_for_bundled_or_env() {
        use axum::http::{HeaderMap, StatusCode};
        use axum::routing::post;
        use axum::Json;
        use std::sync::Arc;

        type CapturedRelayEntry = (Option<String>, serde_json::Value);
        let captured: Arc<Mutex<Vec<CapturedRelayEntry>>> =
            Arc::new(Mutex::new(Vec::new()));
        let cap_clone = captured.clone();

        let app = axum::Router::new().route(
            "/v1/report",
            post(move |headers: HeaderMap, Json(body): Json<serde_json::Value>| {
                let cap = cap_clone.clone();
                async move {
                    let key = headers
                        .get("x-packing-cam-key")
                        .and_then(|v| v.to_str().ok())
                        .map(String::from);
                    cap.lock().unwrap().push((key, body));
                    (
                        StatusCode::CREATED,
                        Json(serde_json::json!({
                            "issueNumber": 42,
                            "issueUrl": "https://github.com/Korraphol/Packing-Cam/issues/42",
                            "warning": null
                        })),
                    )
                }
            }),
        );
        let base = spawn_mock_http(app).await;
        let draft = sample_draft(true);

        // Bundled endpoint receives X-Packing-Cam-Key
        let bundled = ResolvedIssueEndpoint {
            url: format!("{base}/v1/report"),
            source: "bundled",
            intake_key: Some("secret-intake-key".to_string()),
        };
        let res = create_relay_issue_inner(&bundled, &draft, "1.0.18", "report-1", true)
            .await
            .unwrap();
        assert_eq!(res.number, 42);
        assert_eq!(res.url, "https://github.com/Korraphol/Packing-Cam/issues/42");
        assert!(res.warning.is_none());

        // Custom config endpoint MUST NOT receive X-Packing-Cam-Key even if intake_key is set
        let custom = ResolvedIssueEndpoint {
            url: format!("{base}/v1/report"),
            source: "config",
            intake_key: Some("must-not-leak".to_string()),
        };
        create_relay_issue_inner(&custom, &draft, "1.0.18", "report-2", true)
            .await
            .unwrap();

        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0].0.as_deref(), Some("secret-intake-key"));
        assert_eq!(reqs[0].1["schemaVersion"], 1);
        assert_eq!(reqs[0].1["comments"].as_array().unwrap().len(), 2);
        assert_eq!(reqs[0].1["appVersion"], "1.0.18");
        assert_eq!(reqs[0].1["reportId"], "report-1");
        assert!(reqs[1].0.is_none(), "custom config endpoint must not get X-Packing-Cam-Key");
    }

    #[tokio::test]
    async fn relay_429_and_502_return_thai_errors_and_invalid_issue_number_is_rejected() {
        use axum::http::StatusCode;
        use axum::routing::post;
        use axum::Json;

        let app = axum::Router::new()
            .route(
                "/rate-limited",
                post(|| async {
                    (
                        StatusCode::TOO_MANY_REQUESTS,
                        Json(serde_json::json!({
                            "error": "Too many reports",
                            "code": "rate_limited"
                        })),
                    )
                }),
            )
            .route(
                "/bad-gateway",
                post(|| async {
                    (
                        StatusCode::BAD_GATEWAY,
                        Json(serde_json::json!({
                            "error": "GitHub upstream error",
                            "code": "upstream_error"
                        })),
                    )
                }),
            )
            .route(
                "/zero-issue",
                post(|| async {
                    (
                        StatusCode::CREATED,
                        Json(serde_json::json!({
                            "issueNumber": 0,
                            "issueUrl": "https://github.com/Korraphol/Packing-Cam/issues/0"
                        })),
                    )
                }),
            )
            .route(
                "/bad-url",
                post(|| async {
                    (
                        StatusCode::CREATED,
                        Json(serde_json::json!({
                            "issueNumber": 7,
                            "issueUrl": "https://evil.example/Korraphol/Packing-Cam/issues/7"
                        })),
                    )
                }),
            );

        let base = spawn_mock_http(app).await;
        let draft = sample_draft(false);

        let cooldown = Mutex::new(None);
        let err_429 = create_relay_issue_inner(
            &ResolvedIssueEndpoint {
                url: format!("{base}/rate-limited"),
                source: "env",
                intake_key: None,
            },
            &draft,
            "1.0.18",
            "r-429",
            true,
        )
        .await
        .unwrap_err();
        assert!(err_429.contains("429") && err_429.contains("Too many reports"), "{err_429}");
        // Failed submit does NOT stamp cooldown -> immediate retry or browser fallback stays unblocked.
        assert!(check_submit_cooldown(&cooldown, Instant::now()).is_ok());

        let err_502 = create_relay_issue_inner(
            &ResolvedIssueEndpoint {
                url: format!("{base}/bad-gateway"),
                source: "env",
                intake_key: None,
            },
            &draft,
            "1.0.18",
            "r-502",
            true,
        )
        .await
        .unwrap_err();
        assert!(err_502.contains("502") && err_502.contains("GitHub upstream error"), "{err_502}");

        assert!(create_relay_issue_inner(
            &ResolvedIssueEndpoint {
                url: format!("{base}/zero-issue"),
                source: "env",
                intake_key: None,
            },
            &draft,
            "1.0.18",
            "r-0",
            true,
        )
        .await
        .is_err());

        assert!(create_relay_issue_inner(
            &ResolvedIssueEndpoint {
                url: format!("{base}/bad-url"),
                source: "env",
                intake_key: None,
            },
            &draft,
            "1.0.18",
            "r-bad",
            true,
        )
        .await
        .is_err());
    }

    #[tokio::test]
    async fn github_api_retries_without_labels_surfaces_errors_array_and_rejects_zero_number() {
        use axum::http::StatusCode;
        use axum::routing::post;
        use axum::Json;
        use std::sync::atomic::AtomicUsize;
        use std::sync::Arc;

        // 1) 422 on first request with labels -> retries without labels -> succeeds (201) + posts comments.
        let calls = Arc::new(AtomicUsize::new(0));
        let comments_seen = Arc::new(AtomicUsize::new(0));
        let c1 = calls.clone();
        let cm1 = comments_seen.clone();
        let app_retry = axum::Router::new()
            .route(
                "/repos/Korraphol/Packing-Cam/issues",
                post(move |Json(body): Json<serde_json::Value>| {
                    let c = c1.clone();
                    async move {
                        let n = c.fetch_add(1, Ordering::SeqCst);
                        if n == 0 {
                            assert!(body.get("labels").is_some());
                            (
                                StatusCode::UNPROCESSABLE_ENTITY,
                                Json(serde_json::json!({
                                    "message": "Validation Failed",
                                    "errors": [{"field": "labels", "code": "invalid"}]
                                })),
                            )
                        } else {
                            assert!(body.get("labels").is_none());
                            (
                                StatusCode::CREATED,
                                Json(serde_json::json!({
                                    "number": 99,
                                    "html_url": "https://github.com/Korraphol/Packing-Cam/issues/99"
                                })),
                            )
                        }
                    }
                }),
            )
            .route(
                "/repos/Korraphol/Packing-Cam/issues/99/comments",
                post(move || {
                    let cm = cm1.clone();
                    async move {
                        cm.fetch_add(1, Ordering::SeqCst);
                        (StatusCode::CREATED, Json(serde_json::json!({ "id": 1 })))
                    }
                }),
            );
        let base_retry = spawn_mock_http(app_retry).await;
        let issue = create_github_issue_at(
            &base_retry,
            "Korraphol/Packing-Cam",
            "ghp_testtoken1234567890",
            &sample_draft(true),
            true,
        )
        .await
        .unwrap();
        assert_eq!(issue.number, 99);
        assert_eq!(issue.comments_failed, 0);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(comments_seen.load(Ordering::SeqCst), 2);

        // 2) Persistent 422 includes `errors[]` detail in returned error message.
        let app_422 = axum::Router::new().route(
            "/repos/Korraphol/Packing-Cam/issues",
            post(|| async {
                (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(serde_json::json!({
                        "message": "Validation Failed",
                        "errors": [{"field": "body", "code": "custom", "message": "is too long"}]
                    })),
                )
            }),
        );
        let base_422 = spawn_mock_http(app_422).await;
        let err_422 = create_github_issue_at(
            &base_422,
            "Korraphol/Packing-Cam",
            "ghp_testtoken1234567890",
            &sample_draft(false),
            true,
        )
        .await
        .unwrap_err();
        assert!(err_422.contains("Validation Failed"), "{err_422}");
        assert!(err_422.contains("body: is too long"), "{err_422}");

        // 3) 201 with number == 0 is rejected instead of returning issue #0.
        let app_zero = axum::Router::new().route(
            "/repos/Korraphol/Packing-Cam/issues",
            post(|| async {
                (
                    StatusCode::CREATED,
                    Json(serde_json::json!({ "number": 0 })),
                )
            }),
        );
        let base_zero = spawn_mock_http(app_zero).await;
        assert!(create_github_issue_at(
            &base_zero,
            "Korraphol/Packing-Cam",
            "ghp_testtoken1234567890",
            &sample_draft(false),
            true,
        )
        .await
        .is_err());
    }
}

//! Problem reports ("รายงานปัญหา") sent to GitHub Issues.
//!
//! * **Incidents** — a Rust panic, an unclean previous exit, a hung window, a frontend error
//!   or a failed start — are written to `incidents/*.json` the moment they happen, so they
//!   survive the process dying. The UI offers to report them immediately (event
//!   `app-incident`) or on the next start (`get_pending_incidents`).
//! * A **report** bundles the user's description, machine / OS details, app state and the
//!   tail of `packing-cam.log`. Order codes, operator names, station, hostname, non-profile
//!   video directories, and the Windows user name are masked first (`issueRedact`, on by
//!   default because the default repository is public); credentials and tokens are always masked.
//! * Reports are submitted directly either with a GitHub token stored in Settings (DPAPI,
//!   `issue-token.bin` or `PACKING_CAM_ISSUE_TOKEN` env fallback, never returned to the UI)
//!   or through the configured Cloudflare Worker Issue Relay (`issueEndpoint` /
//!   `PACKING_CAM_ISSUE_ENDPOINT`). Without either — or when the user chooses browser
//!   fallback — the report is saved under `reports/` and the GitHub "new issue" page opens
//!   pre-filled so the user can attach the file.
//! * **Export** (`export_logs`) writes the same machine / app summary plus the *full* log to
//!   a `.txt` file wherever the user chooses, to send by hand (LINE, e-mail, USB stick).

pub mod incidents;
pub mod redact;
pub mod report;
pub mod submit;
pub mod watchdog;

pub use incidents::{
    attach_app_handle, begin_session, begin_session_at, end_session, end_session_at,
    is_valid_incident_id, list_incidents_in, record_incident, record_incident_in, record_panic,
    remove_incidents_in, Incident, ALLOWED_KINDS, EVENT_APP_INCIDENT, KIND_HANG, KIND_MANUAL,
    KIND_PANIC, KIND_STARTUP_FAILURE, KIND_UI_ERROR, KIND_UNCLEAN_EXIT,
};
pub use redact::{redact_url_query_credentials, Redactor};
pub use report::{
    build_log_export, build_prefill_issue_url, build_report, build_shared_report_payload,
    collect_system_info, export_file_name, normalize_kind, normalize_windows_product_name,
    prefilled_issue_url, read_log_tail, sanitize_labels, split_log_tail, validate_issue_link,
    write_log_export, AppSnapshot, ReportDraft, ReportPreview, ReportRequest, SharedReportPayload,
    SystemInfo, ALLOWED_LABELS, MAX_BODY_CHARS, MAX_COMMENTS, MAX_COMMENT_CHARS,
    MAX_REPORT_ID_CHARS, MAX_TITLE_CHARS,
};
pub use submit::{
    build_relay_payload, describe_github_status, describe_relay_status,
    format_github_error_detail, has_issue_token, load_issue_token, resolve_issue_endpoint,
    save_report_in, validate_relay_issue_url, RelaySubmittedIssue, ResolvedIssueEndpoint,
    SubmitResult, SubmittedIssue,
};
pub use watchdog::{
    is_watchdog_paused, pause_watchdog_for_shutdown, spawn_hang_watchdog, ui_heartbeat_at,
    HangEvent, HangTarget, HangTracker,
};

use crate::commands::{build_runtime_info, run_blocking, AppState, RuntimeInfo};
use crate::config::{
    disk_free_bytes, disk_total_bytes, incidents_dir, issue_token_path, logs_dir,
    rename_with_retry, reports_dir, AppConfig,
};
use crate::retention::count_recovered_files;
use chrono::Local;
use incidents::should_record_ui_error;
use report::{EXPORT_LOG_BYTES, LOG_TAIL_BYTES};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;
use submit::{
    apply_issue_report_settings_with, check_submit_cooldown, create_github_issue,
    create_relay_issue, last_submit, open_external, record_submit_success, reveal_in_explorer,
    save_report_markdown_in, select_submit_route, validate_issue_report_settings_input,
    SubmitInFlightGuard, SubmitRoute,
};
use tauri::{Manager, State};

// ---------------------------------------------------------------------------------------
// Shared utilities
// ---------------------------------------------------------------------------------------

pub(crate) fn clock_base() -> Instant {
    static BASE: OnceLock<Instant> = OnceLock::new();
    *BASE.get_or_init(Instant::now)
}

pub(crate) fn now_ms() -> u64 {
    clock_base().elapsed().as_millis() as u64
}

/// Random id of this process run; incidents carry it so the next start can tell whether
/// a crash of the previous run was already recorded.
pub fn session_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| uuid::Uuid::new_v4().simple().to_string()[..12].to_string())
}

pub(crate) fn now_rfc3339() -> String {
    Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

pub(crate) fn clip_chars(raw: &str, max: usize) -> String {
    if raw.chars().count() <= max {
        return raw.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out: String = raw.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub(crate) fn strip_controls(raw: &str, keep_newlines: bool) -> String {
    raw.chars()
        .filter(|&c| !c.is_control() || (keep_newlines && (c == '\n' || c == '\t')))
        .collect()
}

pub(crate) fn write_file_atomically(
    dir: &Path,
    file_name: &str,
    bytes: &[u8],
) -> Result<PathBuf, String> {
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

// ---------------------------------------------------------------------------------------
// Report collection & shared payload orchestration
// ---------------------------------------------------------------------------------------

pub(crate) struct Collected {
    pub payload: SharedReportPayload,
    pub repo: String,
    pub redact: bool,
    pub incident_ids: Vec<String>,
    pub computer_name: String,
    pub user_names: Vec<String>,
}

fn collect_env_users() -> Vec<String> {
    ["USERNAME", "USER"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .collect()
}

fn collect_env_hostnames(sys_computer_name: &str) -> Vec<String> {
    let mut hosts: Vec<String> = ["COMPUTERNAME", "HOSTNAME"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .collect();
    if !sys_computer_name.trim().is_empty() {
        hosts.push(sys_computer_name.to_string());
    }
    hosts
}

pub(crate) fn build_redactor_for_request(
    db: &crate::db::Database,
    cfg: &AppConfig,
    sys_computer_name: &str,
    req_active_order: Option<&str>,
    req_queued_order: Option<&str>,
    context: &BTreeMap<String, String>,
) -> Redactor {
    if !cfg.issue_redact {
        return Redactor::secrets_only();
    }
    let (orders, mut operators) = db.redaction_values(20_000, 2_000).unwrap_or_else(|err| {
        tracing::warn!("loading redaction values failed: {err}");
        (Vec::new(), Vec::new())
    });
    if let Some(current) = context.get("operator") {
        operators.push(current.clone());
    }
    let users = collect_env_users();
    let hosts = collect_env_hostnames(sys_computer_name);
    let mut stations = Vec::new();
    if let Some(st) = context.get("station") {
        stations.push(st.clone());
    }
    let video_dirs = vec![cfg.video_dir.to_string_lossy().to_string()];

    let mut redactor =
        Redactor::new_with_env(&orders, &operators, &users, &hosts, &stations, &video_dirs);

    for explicit in [
        req_active_order,
        req_queued_order,
        context.get("activeOrder").map(String::as_str),
        context.get("active_order").map(String::as_str),
        context.get("queuedOrder").map(String::as_str),
        context.get("queued_order").map(String::as_str),
    ]
    .into_iter()
    .flatten()
    {
        redactor.add_explicit_order(explicit);
    }

    redactor
}

pub(crate) struct ReportInputs<'a> {
    pub sys: &'a SystemInfo,
    pub snapshot: &'a AppSnapshot,
    pub incidents: &'a [Incident],
    pub log_text: &'a str,
}

pub(crate) fn prepare_report_payload_with(
    db: &crate::db::Database,
    cfg: &AppConfig,
    inputs: ReportInputs<'_>,
    req: &ReportRequest,
    report_id_override: Option<&str>,
) -> Result<Collected, String> {
    let mut redactor = build_redactor_for_request(
        db,
        cfg,
        &inputs.sys.computer_name,
        req.active_order.as_deref(),
        req.queued_order.as_deref(),
        &req.context,
    );
    let draft = build_report(
        req,
        inputs.sys,
        inputs.snapshot,
        inputs.incidents,
        inputs.log_text,
        &mut redactor,
    );
    let effective_report_id = report_id_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| req.report_id.as_deref().map(str::trim).filter(|s| !s.is_empty()));
    let payload = build_shared_report_payload(&draft, &inputs.snapshot.version, effective_report_id)?;
    Ok(Collected {
        payload,
        repo: cfg.issue_repo.clone(),
        redact: cfg.issue_redact,
        incident_ids: inputs.incidents.iter().map(|i| i.id.clone()).collect(),
        computer_name: inputs.sys.computer_name.clone(),
        user_names: collect_env_users(),
    })
}

fn collect_report(
    db: &crate::db::Database,
    cfg: &AppConfig,
    snapshot: &AppSnapshot,
    req: &ReportRequest,
    report_id_override: Option<&str>,
) -> Result<Collected, String> {
    let wanted: HashSet<&str> = req.incident_ids.iter().map(String::as_str).collect();
    let incidents: Vec<Incident> = list_incidents_in(&incidents_dir())
        .into_iter()
        .filter(|i| wanted.contains(i.id.as_str()))
        .collect();
    let sys = collect_system_info();
    let log = if req.include_logs {
        read_log_tail(&logs_dir(), LOG_TAIL_BYTES)
    } else {
        String::new()
    };
    prepare_report_payload_with(
        db,
        cfg,
        ReportInputs {
            sys: &sys,
            snapshot,
            incidents: &incidents,
            log_text: &log,
        },
        req,
        report_id_override,
    )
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

// ---------------------------------------------------------------------------------------
// Tauri Commands (preserve all 9 existing names and backward-compatible signatures)
// ---------------------------------------------------------------------------------------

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

#[tauri::command]
pub async fn preview_issue_report(
    state: State<'_, AppState>,
    request: ReportRequest,
) -> Result<ReportPreview, String> {
    let cfg = config_snapshot(&state)?;
    let snapshot = app_snapshot(&state, &cfg);
    let db = state.db.clone();
    run_blocking(move || {
        let collected = collect_report(&db, &cfg, &snapshot, &request, None)?;
        let payload = collected.payload;
        let text = payload.full_markdown();
        Ok(ReportPreview {
            title: payload.title,
            text,
            body: payload.body,
            comment_count: payload.comments.len(),
            comments: payload.comments,
            report_id: payload.report_id,
            repo: collected.repo,
            redact: collected.redact,
            has_token: has_issue_token(),
        })
    })
    .await
}

/// `mode`: `auto` (PAT -> Relay -> browser), `api` (PAT -> Relay -> error), or `browser` (never blocked by submit cooldown).
#[tauri::command]
pub async fn submit_issue_report(
    state: State<'_, AppState>,
    request: ReportRequest,
    mode: Option<String>,
    report_id: Option<String>,
) -> Result<SubmitResult, String> {
    let cfg = config_snapshot(&state)?;
    let snapshot = app_snapshot(&state, &cfg);
    let db = state.db.clone();
    let mode_norm = mode.as_deref().map(str::trim).unwrap_or("auto").to_string();
    let force_browser = mode_norm == "browser";

    let (collected, token, relay, saved) = run_blocking(move || {
        let collected = collect_report(&db, &cfg, &snapshot, &request, report_id.as_deref())?;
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
        let saved = save_report_markdown_in(&reports_dir(), &collected.payload.full_markdown());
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
                let issue =
                    create_github_issue(&collected.repo, &tok, &collected.payload).await?;
                record_submit_success(last_submit(), Instant::now());
                tracing::info!(
                    "problem report submitted via GitHub API as issue #{}",
                    issue.number
                );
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
                    report_id: collected.payload.report_id,
                });
            }
            SubmitRoute::Relay => {
                let issue = create_relay_issue(&relay, &collected.payload).await?;
                record_submit_success(last_submit(), Instant::now());
                tracing::info!(
                    "problem report submitted via relay as issue #{}",
                    issue.number
                );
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
                    report_id: collected.payload.report_id,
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
        Redactor::new_with_env(
            &[],
            &[],
            &collected.user_names,
            std::slice::from_ref(&collected.computer_name),
            &[],
            &[],
        )
    } else {
        Redactor::secrets_only()
    };
    let body = format!(
        "{}\n\n> 📎 ไฟล์รายงานฉบับเต็ม (รวม log) อยู่ที่ `{}` — กรุณาลากไฟล์นี้มาแนบในช่องนี้ก่อนกด Submit",
        collected.payload.summary_body,
        note_redactor.redact(&path)
    );
    let url = build_prefill_issue_url(
        &collected.repo,
        &collected.payload.title,
        &body,
        &collected.payload.labels,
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
        report_id: collected.payload.report_id,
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
        let sys = collect_system_info();
        let mut redactor =
            build_redactor_for_request(&db, &cfg, &sys.computer_name, None, None, &context);
        let text = build_log_export(
            &sys,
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

// ---------------------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::incidents::MAX_PENDING_INCIDENTS;
    use super::report::MAX_PREFILL_URL_LEN;
    use super::submit::{
        create_github_issue_at, create_relay_issue_from_payload_inner, create_relay_issue_inner,
        resolve_issue_endpoint_with, MIN_SUBMIT_INTERVAL,
    };
    use super::watchdog::{is_suspend_jump, WatchdogCoordinator, WatchdogStepOutcome};
    use super::*;
    use crate::updater::load_update_token_at;
    use chrono::TimeZone;
    use std::sync::atomic::Ordering;
    use std::sync::Mutex;
    use std::time::Duration;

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
        assert!(!a.recovered);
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

        assert!(
            begin_session_at(&marker, &incidents).is_none(),
            "first run is clean"
        );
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
    fn recovered_hang_never_masks_unclean_exit_while_unrecovered_hang_does() {
        let dir = temp_dir("session-hang");
        let marker = dir.join("session.json");
        let incidents = dir.join("incidents");

        // Case 1: hang started AND recovered in the same session, then app died later -> MUST record unclean_exit!
        begin_session_at(&marker, &incidents);
        let mut hang = record_incident_in(&incidents, KIND_HANG, "ค้าง 25 วินาที", "status: ยังค้างอยู่")
            .unwrap();
        hang.recovered = true;
        hang.details = "target: Ui\nlongest lag: 25000 ms\nstatus: กลับมาตอบสนองแล้ว".to_string();
        incidents::write_incident_in(&incidents, &hang).unwrap();

        let unclean = begin_session_at(&marker, &incidents)
            .expect("recovered hang must NOT mask real unclean exit");
        assert_eq!(unclean.kind, KIND_UNCLEAN_EXIT);
        assert_eq!(list_incidents_in(&incidents).len(), 2);

        // Case 2: legacy recovered hang (recovered=false in JSON, but Thai recovery status in details) also does NOT mask!
        end_session_at(&marker);
        let _ = fs::remove_dir_all(&incidents);
        begin_session_at(&marker, &incidents);
        record_incident_in(
            &incidents,
            KIND_HANG,
            "ค้างแล้วหาย",
            "target: MainThread\nstatus: กลับมาตอบสนองแล้ว",
        )
        .unwrap();
        let unclean2 = begin_session_at(&marker, &incidents)
            .expect("legacy recovered hang must NOT mask unclean exit");
        assert_eq!(unclean2.kind, KIND_UNCLEAN_EXIT);

        // Case 3: unrecovered hang (user had to kill frozen app) -> DOES explain unclean exit.
        end_session_at(&marker);
        let _ = fs::remove_dir_all(&incidents);
        begin_session_at(&marker, &incidents);
        record_incident_in(
            &incidents,
            KIND_HANG,
            "ค้างนาน",
            "target: MainThread\nstatus: ยังค้างอยู่ตอนบันทึก",
        )
        .unwrap();
        assert!(
            begin_session_at(&marker, &incidents).is_none(),
            "unrecovered hang explains why previous session died"
        );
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
    fn watchdog_detects_sleep_resume_clears_pending_and_respects_shutdown_pause() {
        let dir = temp_dir("watchdog-sleep");
        let mut coord = WatchdogCoordinator::new(1_000, 1_700_000_000_000);

        // Normal 2s ticks until main thread hangs (>= 20s).
        let mut started = None;
        for step_mono in (3_000..=25_000).step_by(2_000) {
            let step_wall = 1_700_000_000_000 + (step_mono - 1_000);
            let out = coord.step(step_mono, step_wall, 1_000, None, false, &dir);
            if let WatchdogStepOutcome::HangStarted(inc) = out {
                started = Some(inc);
                break;
            }
        }
        let inc = started.expect("expected HangStarted after 20s of 2s ticks");
        assert!(coord.has_pending());
        assert_eq!(list_incidents_in(&dir).len(), 1);
        assert!(!inc.recovered);

        // OS goes to S3 sleep: monotonic clock barely moved (+2s), wall-clock jumped +60s!
        assert!(is_suspend_jump(
            21_000,
            23_000,
            1_700_000_020_000,
            1_700_000_080_000
        ));
        let suspended = coord.step(23_000, 1_700_000_080_000, 1_000, None, false, &dir);
        assert_eq!(
            suspended,
            WatchdogStepOutcome::Suspended {
                cleared_pending_id: Some(inc.id.clone()),
            }
        );
        assert!(
            !coord.has_pending(),
            "pre-sleep pending hang must NOT stay stuck in pending"
        );
        assert!(
            list_incidents_in(&dir).is_empty(),
            "stale pre-sleep hang file removed on sleep/resume"
        );

        // Shutdown pause prevents any hang detection while RunEvent::Exit waits for finalization.
        let paused = coord.step(60_000, 1_700_000_117_000, 23_000, None, true, &dir);
        assert_eq!(paused, WatchdogStepOutcome::Paused);
        assert!(list_incidents_in(&dir).is_empty());

        // Public pause flag works.
        pause_watchdog_for_shutdown();
        assert!(is_watchdog_paused());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn watchdog_marks_recovered_hang_incident_as_recovered() {
        let dir = temp_dir("watchdog-recover");
        let mut coord = WatchdogCoordinator::new(1_000, 1_700_000_000_000);
        let mut started = false;
        for step_mono in (3_000..=25_000).step_by(2_000) {
            let step_wall = 1_700_000_000_000 + (step_mono - 1_000);
            if let WatchdogStepOutcome::HangStarted(_) =
                coord.step(step_mono, step_wall, 1_000, None, false, &dir)
            {
                started = true;
                break;
            }
        }
        assert!(started, "expected HangStarted");
        let WatchdogStepOutcome::HangRecovered(rec) =
            coord.step(23_000, 1_700_000_022_000, 22_500, None, false, &dir)
        else {
            panic!("expected HangRecovered");
        };
        assert!(rec.recovered);
        assert!(rec.is_recovered_hang());
        let on_disk = list_incidents_in(&dir);
        assert_eq!(on_disk.len(), 1);
        assert!(on_disk[0].recovered);
        let _ = fs::remove_dir_all(&dir);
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
    fn redactor_masks_non_db_order_patterns_case_insensitively_and_url_query_secrets() {
        let mut r = Redactor::new(
            &["ORD-12345".to_string(), "SO/2026 77".to_string()],
            &["Somchai".to_string(), "Ann".to_string()],
            &[],
        );
        r.add_explicit_order("ACTIVE-77");
        r.add_explicit_order("QUEUE-88");

        let sample = "case: ord-12345 so/2026 77 SOMCHAI ann\n\
                      unrecorded: SPXTH0123456789 TH-2401123456 PO_987654 EMS123456789TH\n\
                      ui: active ACTIVE-77 queued QUEUE-88\n\
                      query: https://cam.local/video.cgi?user=admin&pwd=MySecret99&token=tok_abc&api_key=k123&signature=sig9#live\n\
                      pathquery: /stream?password=pw1&pass=p2&passwd=p3&access_token=at4&key=k5&apikey=ak6&auth=au7&secret=s8&sig=sg9&fps=30\n\
                      safe: Win11 x86_64 2026-12-04 1920x1080 0x80070005 line-099 abcd1234 v1.0.20";
        let out = r.redact(sample);

        // Case-insensitive DB matches
        assert!(!out.to_lowercase().contains("ord-12345"), "{out}");
        assert!(!out.to_lowercase().contains("so/2026 77"), "{out}");
        assert!(!out.to_lowercase().contains("somchai"), "{out}");
        assert!(!out.contains("ann\n"), "{out}");
        assert!(out.contains("[OPERATOR-1]"), "{out}");
        assert!(out.contains("[OPERATOR-2]"), "{out}");

        // Non-DB order patterns and explicit UI orders
        for leaked in [
            "SPXTH0123456789",
            "TH-2401123456",
            "PO_987654",
            "EMS123456789TH",
            "ACTIVE-77",
            "QUEUE-88",
        ] {
            assert!(!out.contains(leaked), "leaked {leaked} in:\n{out}");
        }

        // URL query credentials redacted, non-secret query params kept
        for secret in [
            "MySecret99",
            "tok_abc",
            "k123",
            "sig9",
            "pw1",
            "p2",
            "p3",
            "at4",
            "k5",
            "ak6",
            "au7",
            "s8",
            "sg9",
        ] {
            assert!(!out.contains(secret), "leaked query secret {secret} in:\n{out}");
        }
        assert!(out.contains("user=admin"), "{out}");
        assert!(out.contains("pwd=[REDACTED]"), "{out}");
        assert!(out.contains("fps=30"), "{out}");

        // Technical identifiers untouched
        assert!(out.contains("Win11 x86_64 2026-12-04 1920x1080 0x80070005 line-099 abcd1234 v1.0.20"), "{out}");
    }

    #[test]
    fn redactor_masks_hostname_station_and_non_profile_video_dir() {
        let mut r = Redactor::new_with_env(
            &[],
            &[],
            &["somchai".to_string()],
            &["PACK-PC-01".to_string()],
            &["Station-BKK-3".to_string()],
            &[
                r"D:\ShopName\Clips".to_string(),
                r"C:\Users\somchai\Videos\PackingCam".to_string(),
            ],
        );
        let text = "host=pack-pc-01 station=STATION-BKK-3\n\
                    dir=d:\\shopname\\clips\\2026-12\\ORD-9999-20261204-101500-123-a1b2c3d4.mp4\n\
                    slash=D:/ShopName/Clips/2026-12/log.txt\n\
                    profile=C:\\Users\\somchai\\Videos\\PackingCam\\ok.mp4";
        let out = r.redact(text);

        assert!(!out.to_lowercase().contains("pack-pc-01"), "{out}");
        assert!(!out.to_lowercase().contains("station-bkk-3"), "{out}");
        assert!(!out.to_lowercase().contains("shopname"), "{out}");
        assert!(!out.to_lowercase().contains("somchai"), "{out}");
        assert!(out.contains("host=[HOSTNAME]"), "{out}");
        assert!(out.contains("station=[STATION]"), "{out}");
        assert!(
            out.contains("[VIDEO_DIR]\\2026-12\\[ORDER-1]-20261204-101500-123-a1b2c3d4.mp4"),
            "{out}"
        );
        assert!(out.contains("[VIDEO_DIR]/2026-12/log.txt"), "{out}");
        assert!(
            out.contains("C:\\Users\\<user>\\Videos\\PackingCam\\ok.mp4"),
            "{out}"
        );
    }

    #[test]
    fn secrets_only_redactor_keeps_business_data_but_masks_query_credentials() {
        let mut r = Redactor::secrets_only().with_context_values(
            &["PACK-PC-01".to_string()],
            &["Station-1".to_string()],
            &[r"D:\ShopName\Clips".to_string()],
        );
        let out = r.redact(
            "ORD-1 PACK-PC-01 Station-1 D:\\ShopName\\Clips C:\\Users\\packer \
             rtsp://u:p@cam/video.cgi?pwd=secret&token=abc github_pat_0123456789abcdef",
        );
        assert!(out.contains("ORD-1"));
        assert!(out.contains("PACK-PC-01"));
        assert!(out.contains("Station-1"));
        assert!(out.contains("ShopName"));
        assert!(out.contains("packer"));
        assert!(!out.contains("u:p@"));
        assert!(!out.contains("pwd=secret"));
        assert!(!out.contains("token=abc"));
        assert!(out.contains("pwd=[REDACTED]"));
        assert!(out.contains("token=[REDACTED]"));
        assert!(out.contains("[REDACTED-TOKEN]"));
    }

    #[test]
    fn split_log_tail_keeps_newest_lines_in_body() {
        let log: String = (0..100).map(|i| format!("line-{i:03}\n")).collect();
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
            recovered: false,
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
            ..Default::default()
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
        assert_eq!(draft.log_comments.len(), report::MAX_LOG_COMMENTS);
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
    fn prefilled_url_fits_and_handles_200_char_thai_title_and_zero_body() {
        let body = "ก".repeat(20_000);
        let url =
            build_prefill_issue_url("Korraphol/Packing-Cam", "t", &body, &["bug".into()]).unwrap();
        assert!(url.len() <= MAX_PREFILL_URL_LEN, "{}", url.len());
        assert!(url.starts_with("https://github.com/Korraphol/Packing-Cam/issues/new?"));
        assert!(build_prefill_issue_url("evil.com/x/y", "t", "b", &[]).is_err());

        // 200-char Thai title + long body: fits <= 1900 by omitting body cleanly.
        let long_thai_title = "ก".repeat(200);
        let long_url = build_prefill_issue_url(
            "Korraphol/Packing-Cam",
            &long_thai_title,
            &body,
            &["bug".into(), "packing-cam-report".into(), "hang".into()],
        )
        .unwrap();
        assert!(
            long_url.len() <= MAX_PREFILL_URL_LEN,
            "200-char Thai title URL exceeded 1900: {}",
            long_url.len()
        );
        let parsed = url::Url::parse(&long_url).expect("valid percent-encoded UTF-8 URL");
        let query_keys: Vec<_> = parsed.query_pairs().map(|(k, _)| k.into_owned()).collect();
        assert!(
            !query_keys.contains(&"body".to_string()),
            "body must be omitted when keep==0: {long_url}"
        );

        // Even longer 250-char Thai title: title itself exceeds 1900 when percent-encoded,
        // so title must be truncated safely on char boundaries with '…' and body omitted.
        let huge_thai_title = "ก".repeat(250);
        let huge_url = build_prefill_issue_url(
            "Korraphol/Packing-Cam",
            &huge_thai_title,
            &body,
            &["bug".into(), "packing-cam-report".into(), "hang".into()],
        )
        .unwrap();
        assert!(
            huge_url.len() <= MAX_PREFILL_URL_LEN,
            "250-char Thai title URL exceeded 1900: {}",
            huge_url.len()
        );
        let parsed_huge = url::Url::parse(&huge_url).expect("valid percent-encoded UTF-8 URL");
        let decoded_title = parsed_huge
            .query_pairs()
            .find(|(k, _)| k == "title")
            .map(|(_, v)| v.into_owned())
            .unwrap();
        assert!(decoded_title.ends_with('…'));
        assert!(decoded_title.chars().count() < 250);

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
    fn shared_payload_guarantees_preview_and_submit_parity_and_idempotency() {
        let dir = temp_dir("shared-parity");
        let db = crate::db::Database::open_in_memory().unwrap();
        let mut cfg = AppConfig::load_from_paths(&dir.join("cfg"), &dir.join("data"));
        cfg.issue_redact = true;
        cfg.video_dir = PathBuf::from(r"D:\ShopName\Videos");

        let sys = sample_sys();
        let app = AppSnapshot {
            version: "1.0.20".into(),
            video_dir: r"D:\ShopName\Videos".into(),
            ..Default::default()
        };
        let req = ReportRequest {
            kind: KIND_HANG.into(),
            title: "ค้าง".into(),
            description: "สแกน ORD-99999 แล้วค้าง ที่ D:\\ShopName\\Videos".into(),
            include_logs: true,
            incident_ids: Vec::new(),
            context: BTreeMap::from([
                ("station".into(), "ST-01".into()),
                ("lastNotice".into(), "พักออเดอร์ QUEUE-5555".into()),
                (
                    "lastError".into(),
                    "http://10.0.0.2/cam?pwd=secretpw".into(),
                ),
            ]),
            active_order: Some("ACT-4444".into()),
            queued_order: Some("QUEUE-5555".into()),
            report_id: None,
        };

        // Preview step generates a reportId; submit reuses that exact reportId.
        let preview = prepare_report_payload_with(
            &db,
            &cfg,
            ReportInputs {
                sys: &sys,
                snapshot: &app,
                incidents: &[],
                log_text: "2026-12-05 INFO PACK-PC-01 ST-01 ACT-4444",
            },
            &req,
            None,
        )
        .unwrap();
        assert!(!preview.payload.report_id.is_empty());
        assert!(preview.payload.report_id.len() <= MAX_REPORT_ID_CHARS);
        assert!(!preview.payload.body.contains("ORD-99999"));
        assert!(!preview.payload.body.contains("ACT-4444"));
        assert!(!preview.payload.body.contains("QUEUE-5555"));
        assert!(!preview.payload.body.contains("secretpw"));
        assert!(!preview.payload.body.contains("PACK-PC-01"));
        assert!(!preview.payload.body.contains("ST-01"));
        assert!(!preview.payload.body.contains("ShopName"));

        let mut retry_req = req.clone();
        retry_req.report_id = Some(preview.payload.report_id.clone());
        let submit = prepare_report_payload_with(
            &db,
            &cfg,
            ReportInputs {
                sys: &sys,
                snapshot: &app,
                incidents: &[],
                log_text: "2026-12-05 INFO PACK-PC-01 ST-01 ACT-4444",
            },
            &retry_req,
            Some(&preview.payload.report_id),
        )
        .unwrap();

        assert_eq!(preview.payload.report_id, submit.payload.report_id);
        assert_eq!(preview.payload.title, submit.payload.title);
        assert_eq!(preview.payload.body, submit.payload.body);
        assert_eq!(preview.payload.comments, submit.payload.comments);
        assert_eq!(preview.payload.labels, submit.payload.labels);
        assert_eq!(
            preview.payload.full_markdown(),
            submit.payload.full_markdown()
        );
        assert_eq!(MAX_TITLE_CHARS, 200);
        assert_eq!(MAX_BODY_CHARS, 64_000);
        assert_eq!(MAX_COMMENTS, 3);
        assert_eq!(MAX_COMMENT_CHARS, 64_000);
        assert_eq!(MAX_REPORT_ID_CHARS, 80);
        assert!(ALLOWED_KINDS.contains(&KIND_HANG));
        assert!(ALLOWED_LABELS.contains(&"packing-cam-report"));

        let _ = fs::remove_dir_all(&dir);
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
        fs::write(
            dir.join(format!("{}.1", crate::logging::LOG_FILE_NAME)),
            "old-1\nold-2\n",
        )
        .unwrap();
        fs::write(dir.join(crate::logging::LOG_FILE_NAME), "new-1\nnew-2\n").unwrap();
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
        for _ in 0..33 {
            save_report_in(&dir, &draft).unwrap();
        }
        let count = fs::read_dir(&dir).unwrap().count();
        assert_eq!(count, 30);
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
            recovered: false,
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
        assert!(
            write_log_export(&dir, "x").is_err(),
            "a folder is not a file"
        );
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
        assert_eq!(
            select_submit_route(Some("browser"), true, true).unwrap(),
            SubmitRoute::Browser
        );
        assert_eq!(
            select_submit_route(Some("auto"), true, true).unwrap(),
            SubmitRoute::Api
        );
        assert_eq!(
            select_submit_route(Some("auto"), false, true).unwrap(),
            SubmitRoute::Relay
        );
        assert_eq!(
            select_submit_route(Some("auto"), false, false).unwrap(),
            SubmitRoute::Browser
        );
        assert_eq!(
            select_submit_route(Some("api"), false, true).unwrap(),
            SubmitRoute::Relay
        );
        assert!(select_submit_route(Some("api"), false, false).is_err());

        // Cooldown is only enforced after record_submit_success, never before.
        let last = Mutex::new(None);
        let t0 = Instant::now();
        assert!(check_submit_cooldown(&last, t0).is_ok());
        assert!(check_submit_cooldown(&last, t0 + Duration::from_secs(1)).is_ok());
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
                recovered: false,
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
            ..Default::default()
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
            draft.body.chars().count() <= MAX_BODY_CHARS,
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

        let validated_ok = validate_issue_report_settings_input(
            Some("Korraphol/Packing-Cam".into()),
            Some("github_pat_test_secret_1234567890".into()),
            None,
            Some(false),
            Some("https://relay.example.workers.dev/v1/report".into()),
            None,
        )
        .unwrap();
        let updated =
            apply_issue_report_settings_with(&config_arc, &token_path, validated_ok, |_| Ok(()))
                .unwrap();
        assert_eq!(
            updated.issue_endpoint,
            "https://relay.example.workers.dev/v1/report"
        );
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
        let captured: Arc<Mutex<Vec<CapturedRelayEntry>>> = Arc::new(Mutex::new(Vec::new()));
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

        let bundled = ResolvedIssueEndpoint {
            url: format!("{base}/v1/report"),
            source: "bundled",
            intake_key: Some("secret-intake-key".to_string()),
        };
        let res = create_relay_issue_inner(&bundled, &draft, "1.0.18", "report-1", true)
            .await
            .unwrap();
        assert_eq!(res.number, 42);
        assert_eq!(
            res.url,
            "https://github.com/Korraphol/Packing-Cam/issues/42"
        );
        assert!(res.warning.is_none());

        // Retry with same SharedReportPayload reuses exact same reportId for relay idempotency.
        let shared_payload =
            build_shared_report_payload(&draft, "1.0.18", Some("report-retry-42")).unwrap();
        create_relay_issue_from_payload_inner(&bundled, &shared_payload, true)
            .await
            .unwrap();

        let custom = ResolvedIssueEndpoint {
            url: format!("{base}/v1/report"),
            source: "config",
            intake_key: Some("must-not-leak".to_string()),
        };
        create_relay_issue_inner(&custom, &draft, "1.0.18", "report-2", true)
            .await
            .unwrap();

        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 3);
        assert_eq!(reqs[0].0.as_deref(), Some("secret-intake-key"));
        assert_eq!(reqs[0].1["schemaVersion"], 1);
        assert_eq!(reqs[0].1["comments"].as_array().unwrap().len(), 2);
        assert_eq!(reqs[0].1["appVersion"], "1.0.18");
        assert_eq!(reqs[0].1["reportId"], "report-1");
        assert_eq!(reqs[1].1["reportId"], "report-retry-42");
        assert_eq!(reqs[1].1["title"], shared_payload.title);
        assert_eq!(reqs[1].1["body"], shared_payload.body);
        assert!(
            reqs[2].0.is_none(),
            "custom config endpoint must not get X-Packing-Cam-Key"
        );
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
        assert!(
            err_429.contains("429") && err_429.contains("Too many reports"),
            "{err_429}"
        );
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
        assert!(
            err_502.contains("502") && err_502.contains("GitHub upstream error"),
            "{err_502}"
        );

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

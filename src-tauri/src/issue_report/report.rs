use super::incidents::{
    Incident, ALLOWED_KINDS, KIND_HANG, KIND_MANUAL, KIND_PANIC, KIND_STARTUP_FAILURE,
    KIND_UI_ERROR, KIND_UNCLEAN_EXIT,
};
use super::redact::Redactor;
use super::{clip_chars, now_rfc3339, strip_controls, write_file_atomically};
use crate::config::validate_github_repo;
use crate::logging::LOG_FILE_NAME;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Relay / GitHub shared payload contract constants (kept in sync with `relay/cloudflare-worker`).
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_BODY_CHARS: usize = 64_000;
pub const MAX_COMMENTS: usize = 3;
pub const MAX_COMMENT_CHARS: usize = 64_000;
pub const MAX_REPORT_ID_CHARS: usize = 80;
pub const ALLOWED_LABELS: [&str; 10] = [
    "bug",
    "crash",
    "packing-cam-report",
    "manual",
    "panic",
    "startup-failure",
    "hang",
    "unclean-exit",
    "ui-error",
    "user-report",
];

const MAX_USER_TITLE_CHARS: usize = 120;
const MAX_DESCRIPTION_CHARS: usize = 5_000;
const MAX_CONTEXT_ENTRIES: usize = 30;
const MAX_CONTEXT_VALUE_CHARS: usize = 300;
/// GitHub rejects issue / comment bodies over 65,536 characters; keep a safety margin.
const GITHUB_BODY_BUDGET: usize = 60_000;
const MAX_INCIDENTS_IN_BODY: usize = 5;
const MAX_INCIDENT_DETAILS_IN_BODY: usize = 4_000;
pub(crate) const LOG_TAIL_BYTES: u64 = 170 * 1024;
/// The current log plus its rotated backup (5 MB each) fit in a manual export.
pub(crate) const EXPORT_LOG_BYTES: u64 = 12 * 1024 * 1024;
pub(crate) const MAX_LOG_COMMENTS: usize = 2;
pub(crate) const MAX_RELAY_PAYLOAD_BYTES: usize = 256 * 1024;
/// Encoded length cap for the pre-filled `issues/new?...` URL (kept under ~2 KB for Windows `ShellExecuteW`).
pub(crate) const MAX_PREFILL_URL_LEN: usize = 1_900;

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
        info.computer_name = std::env::var("HOSTNAME")
            .or_else(|_| std::env::var("COMPUTERNAME"))
            .unwrap_or_default();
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
// Report building & shared payload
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
    #[serde(default)]
    pub active_order: Option<String>,
    #[serde(default)]
    pub queued_order: Option<String>,
    #[serde(default)]
    pub report_id: Option<String>,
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
        format_full_markdown(&self.title, &self.body, &self.log_comments)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportPreview {
    pub title: String,
    pub text: String,
    pub body: String,
    pub comments: Vec<String>,
    pub report_id: String,
    pub repo: String,
    pub redact: bool,
    pub has_token: bool,
    pub comment_count: usize,
}

/// Exact payload shared between `preview_issue_report`, `submit_issue_report` (API/Relay/Browser),
/// and the saved local report file.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SharedReportPayload {
    pub schema_version: u8,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub comments: Vec<String>,
    pub labels: Vec<String>,
    pub app_version: String,
    pub report_id: String,
    #[serde(skip)]
    pub summary_body: String,
    #[serde(skip)]
    pub dropped_comments: usize,
}

impl SharedReportPayload {
    pub fn full_markdown(&self) -> String {
        format_full_markdown(&self.title, &self.body, &self.comments)
    }
}

fn format_full_markdown(title: &str, body: &str, comments: &[String]) -> String {
    let mut out = format!("# {title}\n\n{body}");
    for comment in comments {
        out.push_str("\n\n---\n\n");
        out.push_str(comment);
    }
    out.push('\n');
    out
}

pub fn normalize_kind(kind: &str) -> &'static str {
    ALLOWED_KINDS
        .iter()
        .copied()
        .find(|k| *k == kind.trim())
        .unwrap_or(KIND_MANUAL)
}

pub fn sanitize_labels(raw: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in raw {
        let normalized = item.trim().to_ascii_lowercase();
        if ALLOWED_LABELS.contains(&normalized.as_str()) && !out.contains(&normalized) {
            out.push(normalized);
        }
    }
    if !out.iter().any(|l| l == "packing-cam-report") {
        out.push("packing-cam-report".to_string());
    }
    out
}

pub fn generate_report_id() -> String {
    format!(
        "report-{}-{}",
        Local::now().format("%Y%m%d-%H%M%S"),
        &uuid::Uuid::new_v4().simple().to_string()[..12]
    )
}

pub fn normalize_report_id(raw: Option<&str>) -> String {
    if let Some(candidate) = raw {
        let cleaned = strip_controls(candidate.trim(), false);
        if !cleaned.is_empty() {
            return clip_chars(&cleaned, MAX_REPORT_ID_CHARS);
        }
    }
    generate_report_id()
}

pub fn build_shared_report_payload(
    draft: &ReportDraft,
    app_version: &str,
    report_id: Option<&str>,
) -> Result<SharedReportPayload, String> {
    let kind = normalize_kind(&draft.kind).to_string();
    let title = clip_chars(&draft.title, MAX_TITLE_CHARS);
    let mut body = clip_chars(&draft.body, MAX_BODY_CHARS);
    let mut comments: Vec<String> = draft
        .log_comments
        .iter()
        .filter(|c| !c.trim().is_empty())
        .take(MAX_COMMENTS)
        .map(|c| clip_chars(c, MAX_COMMENT_CHARS))
        .collect();
    let mut dropped_comments = draft.log_comments.len().saturating_sub(comments.len());
    let labels = sanitize_labels(&draft.labels);
    let clean_report_id = normalize_report_id(report_id);

    let serialize = |b: &str, c: &[String]| -> Result<Vec<u8>, String> {
        serde_json::to_vec(&serde_json::json!({
            "schemaVersion": 1u8,
            "kind": &kind,
            "title": &title,
            "body": b,
            "comments": c,
            "labels": &labels,
            "appVersion": app_version,
            "reportId": &clean_report_id,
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

    Ok(SharedReportPayload {
        schema_version: 1,
        kind,
        title,
        body,
        comments,
        labels,
        app_version: app_version.to_string(),
        report_id: clean_report_id,
        summary_body: draft.summary_body.clone(),
        dropped_comments,
    })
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
        .map(|c| {
            if c == '\n' || c == '\r' || c == '\t' {
                ' '
            } else {
                c
            }
        })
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
            redactor.redact(&clip_chars(&title_text, MAX_USER_TITLE_CHARS)),
            app.version
        ),
        MAX_TITLE_CHARS,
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
        ("ชื่อเครื่อง", redactor.redact(&sys.computer_name)),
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
        let (tail, older, dropped) = split_log_tail(
            &log,
            first_budget,
            GITHUB_BODY_BUDGET - 400,
            MAX_LOG_COMMENTS,
        );
        if first_budget > 0 {
            body.push_str(&format!(
                "\n### Log การทำงาน (ส่วนท้ายล่าสุด)\n\n<details><summary>{LOG_FILE_NAME} — {} บรรทัดล่าสุด</summary>\n\n{}\n\n</details>\n",
                tail.lines().count(),
                code_block(if tail.is_empty() { "(ไม่มี log)" } else { &tail })
            ));
        } else if !older.is_empty() {
            body.push_str(
                "\n_แนบ log การทำงานไว้ในความเห็นถัดไปเนื่องจากเนื้อหารายงานหลักยาวมาก_\n",
            );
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
    if body.chars().count() > MAX_BODY_CHARS {
        body = clip_chars(&body, MAX_BODY_CHARS);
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
// Manual export & pre-filled browser URL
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
        active_order: None,
        queued_order: None,
        report_id: None,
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

fn encode_prefill_url(
    base: &str,
    title: &str,
    body: Option<&str>,
    labels_joined: Option<&str>,
) -> Result<String, String> {
    let mut params: Vec<(&str, &str)> = vec![("title", title)];
    if let Some(b) = body {
        params.push(("body", b));
    }
    if let Some(l) = labels_joined {
        if !l.is_empty() {
            params.push(("labels", l));
        }
    }
    url::Url::parse_with_params(base, &params)
        .map(|u| u.to_string())
        .map_err(|e| e.to_string())
}

/// `https://github.com/<repo>/issues/new?title=…&body=…`, safely truncating title on
/// char boundaries and shortening or omitting `body` so the percent-encoded URL always
/// fits strictly within `MAX_PREFILL_URL_LEN` (1,900 bytes/chars).
pub fn build_prefill_issue_url(
    repo: &str,
    title: &str,
    body: &str,
    labels: &[String],
) -> Result<String, String> {
    const TRUNCATION_NOTE: &str = "\n\n…(ตัดข้อความเพราะยาวเกิน — ดูไฟล์รายงานฉบับเต็มที่แนบ)";

    let repo = validate_github_repo(repo)?;
    let base = format!("https://github.com/{repo}/issues/new");
    let labels_joined = labels.join(",");
    let labels_opt = (!labels_joined.is_empty()).then_some(labels_joined.as_str());

    // 1) Fit title (+ labels) without body first.
    let mut fitted_title = title.to_string();
    let mut use_labels = labels_opt;
    if encode_prefill_url(&base, &fitted_title, None, use_labels)?.len() > MAX_PREFILL_URL_LEN {
        let title_chars = title.chars().count();
        let mut lo = 0usize;
        let mut hi = title_chars;
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let candidate = clip_chars(title, mid);
            if encode_prefill_url(&base, &candidate, None, use_labels)?.len() <= MAX_PREFILL_URL_LEN
            {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        fitted_title = clip_chars(title, lo);
        if encode_prefill_url(&base, &fitted_title, None, use_labels)?.len() > MAX_PREFILL_URL_LEN
        {
            use_labels = None;
            fitted_title = String::new();
        }
    }

    let body_chars = body.chars().count();
    if body_chars == 0 {
        return encode_prefill_url(&base, &fitted_title, None, use_labels);
    }

    // 2) Try full body.
    let full = encode_prefill_url(&base, &fitted_title, Some(body), use_labels)?;
    if full.len() <= MAX_PREFILL_URL_LEN {
        return Ok(full);
    }

    // 3) Try truncated body + note; if even 1 char + note exceeds cap, omit `body` cleanly.
    let make_body = |keep: usize| -> String {
        let mut text: String = body.chars().take(keep).collect();
        text.push_str(TRUNCATION_NOTE);
        text
    };
    if encode_prefill_url(&base, &fitted_title, Some(&make_body(1)), use_labels)?.len()
        > MAX_PREFILL_URL_LEN
    {
        return encode_prefill_url(&base, &fitted_title, None, use_labels);
    }

    let mut lo = 1usize;
    let mut hi = body_chars - 1;
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate = make_body(mid);
        if encode_prefill_url(&base, &fitted_title, Some(&candidate), use_labels)?.len()
            <= MAX_PREFILL_URL_LEN
        {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    encode_prefill_url(&base, &fitted_title, Some(&make_body(lo)), use_labels)
}

/// Backward-compatible alias for `build_prefill_issue_url`.
pub fn prefilled_issue_url(
    repo: &str,
    title: &str,
    body: &str,
    labels: &[String],
) -> Result<String, String> {
    build_prefill_issue_url(repo, title, body, labels)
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

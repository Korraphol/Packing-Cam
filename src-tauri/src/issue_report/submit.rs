use super::report::{
    build_shared_report_payload, validate_issue_link, ReportDraft, SharedReportPayload,
};
use super::{clip_chars, strip_controls, write_file_atomically};
use crate::commands::update_config_transactionally;
use crate::config::{
    issue_token_path, validate_github_repo, validate_issue_endpoint, validate_issue_endpoint_inner,
    AppConfig,
};
use crate::updater::{
    clean_token_str, clear_update_token_at, load_update_token_at, save_update_token_at,
};
use chrono::Local;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_SAVED_REPORTS: usize = 30;
const MAX_HTTP_RESPONSE_BYTES: usize = 512 * 1024;
pub(crate) const MIN_SUBMIT_INTERVAL: Duration = Duration::from_secs(15);

pub(crate) fn open_external(url_or_path: &str) -> Result<(), String> {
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

pub(crate) fn reveal_in_explorer(path: &Path) -> Result<(), String> {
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

pub fn save_report_markdown_in(dir: &Path, markdown: &str) -> Result<PathBuf, String> {
    let name = format!(
        "report-{}-{}.md",
        Local::now().format("%Y%m%d-%H%M%S"),
        &uuid::Uuid::new_v4().simple().to_string()[..6]
    );
    let path = write_file_atomically(dir, &name, markdown.as_bytes())?;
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

pub fn save_report_in(dir: &Path, draft: &ReportDraft) -> Result<PathBuf, String> {
    save_report_markdown_in(dir, &draft.full_markdown())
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
            let msg = err
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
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

pub(crate) async fn create_github_issue_from_payload_at(
    api_base: &str,
    repo: &str,
    token: &str,
    payload_data: &SharedReportPayload,
    allow_test_http: bool,
) -> Result<SubmittedIssue, String> {
    let repo = validate_github_repo(repo)?;
    let client = github_client_inner(allow_test_http)?;
    let base = api_base.trim_end_matches('/');
    let api = format!("{base}/repos/{repo}/issues");
    let mut payload = serde_json::json!({
        "title": payload_data.title,
        "body": payload_data.body,
        "labels": payload_data.labels,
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
    let json = json_res.map_err(|_| {
        "ได้รับคำตอบไม่สมบูรณ์จาก GitHub (ไม่สามารถอ่านข้อมูล Issue ได้)".to_string()
    })?;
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
    for comment in &payload_data.comments {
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

#[cfg(test)]
pub(crate) async fn create_github_issue_at(
    api_base: &str,
    repo: &str,
    token: &str,
    draft: &ReportDraft,
    allow_test_http: bool,
) -> Result<SubmittedIssue, String> {
    let payload = build_shared_report_payload(draft, env!("CARGO_PKG_VERSION"), None)?;
    create_github_issue_from_payload_at(api_base, repo, token, &payload, allow_test_http).await
}

pub(crate) async fn create_github_issue(
    repo: &str,
    token: &str,
    payload: &SharedReportPayload,
) -> Result<SubmittedIssue, String> {
    create_github_issue_from_payload_at("https://api.github.com", repo, token, payload, false)
        .await
}

pub fn validate_relay_issue_url(url: &str) -> Result<String, String> {
    let parsed = url::Url::parse(url.trim())
        .map_err(|_| "ลิงก์ Issue จากตัวกลางไม่ถูกต้อง".to_string())?;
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

pub fn serialize_shared_payload(payload: &SharedReportPayload) -> Result<Vec<u8>, String> {
    serde_json::to_vec(payload).map_err(|e| format!("สร้างข้อมูลสำหรับตัวกลางไม่สำเร็จ: {e}"))
}

pub fn build_relay_payload(
    draft: &ReportDraft,
    app_version: &str,
    report_id: &str,
) -> Result<(Vec<u8>, usize), String> {
    let shared = build_shared_report_payload(draft, app_version, Some(report_id))?;
    let bytes = serialize_shared_payload(&shared)?;
    Ok((bytes, shared.dropped_comments))
}

#[derive(Debug, Clone)]
pub struct RelaySubmittedIssue {
    pub number: u64,
    pub url: String,
    pub warning: Option<String>,
}

pub(crate) async fn create_relay_issue_from_payload_inner(
    endpoint: &ResolvedIssueEndpoint,
    payload: &SharedReportPayload,
    allow_test_http: bool,
) -> Result<RelaySubmittedIssue, String> {
    let validated_url = validate_issue_endpoint_inner(&endpoint.url, allow_test_http)?;
    let body_bytes = serialize_shared_payload(payload)?;
    let dropped_comments = payload.dropped_comments;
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

#[cfg(test)]
pub(crate) async fn create_relay_issue_inner(
    endpoint: &ResolvedIssueEndpoint,
    draft: &ReportDraft,
    app_version: &str,
    report_id: &str,
    allow_test_http: bool,
) -> Result<RelaySubmittedIssue, String> {
    let payload = build_shared_report_payload(draft, app_version, Some(report_id))?;
    create_relay_issue_from_payload_inner(endpoint, &payload, allow_test_http).await
}

pub(crate) async fn create_relay_issue(
    endpoint: &ResolvedIssueEndpoint,
    payload: &SharedReportPayload,
) -> Result<RelaySubmittedIssue, String> {
    create_relay_issue_from_payload_inner(endpoint, payload, false).await
}

// ---------------------------------------------------------------------------------------
// Submission guards & settings helpers
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitResult {
    /// `api` (GitHub REST API), `relay` (Cloudflare Worker relay), or `browser` (saved locally + pre-filled GitHub page opened).
    pub method: &'static str,
    pub issue_url: Option<String>,
    pub issue_number: Option<u64>,
    pub saved_path: Option<String>,
    pub warning: Option<String>,
    pub report_id: String,
}

pub(crate) fn last_submit() -> &'static Mutex<Option<Instant>> {
    static LAST: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    LAST.get_or_init(|| Mutex::new(None))
}

static SUBMIT_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

pub(crate) struct SubmitInFlightGuard;

impl SubmitInFlightGuard {
    pub fn try_acquire() -> Result<Self, String> {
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

pub(crate) fn check_submit_cooldown(
    last: &Mutex<Option<Instant>>,
    now: Instant,
) -> Result<(), String> {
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

pub(crate) fn record_submit_success(last: &Mutex<Option<Instant>>, now: Instant) {
    if let Ok(mut guard) = last.lock() {
        *guard = Some(now);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SubmitRoute {
    Api,
    Relay,
    Browser,
}

pub(crate) fn select_submit_route(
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

#[derive(Debug, Clone)]
enum TokenChange {
    Unchanged,
    Clear,
    Save(String),
}

pub(crate) struct ValidatedIssueSettings {
    new_repo: Option<String>,
    new_endpoint: Option<String>,
    redact: Option<bool>,
    token_change: TokenChange,
}

pub(crate) fn validate_issue_report_settings_input(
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

pub(crate) fn apply_issue_report_settings_with<S>(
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

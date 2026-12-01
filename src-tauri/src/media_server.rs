use crate::config::resolve_safe_video_path;
use crate::db::{record_base_dir, Database};
use axum::{
    body::Body,
    extract::{Path as AxumPath, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use futures_util::stream;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::{watch, Semaphore};
use tokio_util::io::ReaderStream;

const MAX_MJPEG_STREAMS: usize = 4;

#[derive(Clone)]
struct MediaState {
    token: String,
    expected_host: String,
    video_dir: Arc<RwLock<PathBuf>>,
    db: Arc<Database>,
    preview_rx: watch::Receiver<Vec<u8>>,
    mjpeg_slots: Arc<Semaphore>,
}

pub struct MediaServerHandle {
    pub base_url: String,
    pub token: String,
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn validate_host_header(headers: &HeaderMap, expected_host: &str) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    host.trim().eq_ignore_ascii_case(expected_host)
}

pub async fn start_media_server(
    video_dir: Arc<RwLock<PathBuf>>,
    db: Arc<Database>,
    preview_rx: watch::Receiver<Vec<u8>>,
) -> Result<MediaServerHandle, String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("เปิด local media server ไม่สำเร็จ: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();

    let token = uuid::Uuid::new_v4().to_string();
    let state = MediaState {
        token: token.clone(),
        expected_host: format!("127.0.0.1:{port}"),
        video_dir,
        db,
        preview_rx,
        mjpeg_slots: Arc::new(Semaphore::new(MAX_MJPEG_STREAMS)),
    };

    let app = Router::new()
        .route("/media/:token/preview.mjpeg", get(mjpeg_handler))
        .route(
            "/media/:token/videos/*rel_path",
            get(video_handler).head(video_handler),
        )
        .with_state(state);

    tokio::spawn(async move {
        if let Err(err) = axum::serve(listener, app).await {
            tracing::error!("media server error: {err}");
        }
    });

    Ok(MediaServerHandle {
        base_url: format!("http://127.0.0.1:{port}"),
        token,
    })
}

async fn mjpeg_handler(
    State(state): State<MediaState>,
    AxumPath(token): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    if !validate_host_header(&headers, &state.expected_host) || !constant_time_eq(&token, &state.token)
    {
        return StatusCode::FORBIDDEN.into_response();
    }

    let Ok(permit) = state.mjpeg_slots.clone().try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };

    let rx = state.preview_rx.clone();
    let stream = stream::unfold((rx, true, permit), |(mut rx, mut first, permit)| async move {
        loop {
            if first {
                first = false;
                let current = rx.borrow().clone();
                if !current.is_empty() {
                    return Some((
                        Ok::<_, std::io::Error>(frame_packet(&current)),
                        (rx, false, permit),
                    ));
                }
            }
            if rx.changed().await.is_err() {
                return None;
            }
            let frame = rx.borrow().clone();
            if frame.is_empty() {
                continue;
            }
            return Some((
                Ok::<_, std::io::Error>(frame_packet(&frame)),
                (rx, false, permit),
            ));
        }
    });

    Response::builder()
        .status(StatusCode::OK)
        .header(
            header::CONTENT_TYPE,
            "multipart/x-mixed-replace; boundary=frame",
        )
        .header(header::CACHE_CONTROL, "no-cache, no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn frame_packet(jpeg: &[u8]) -> Vec<u8> {
    let head = format!(
        "--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
        jpeg.len()
    );
    let mut packet = head.into_bytes();
    packet.extend_from_slice(jpeg);
    packet.extend_from_slice(b"\r\n");
    packet
}

async fn video_handler(
    State(state): State<MediaState>,
    AxumPath((token, rel_path)): AxumPath<(String, String)>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    if !validate_host_header(&headers, &state.expected_host) || !constant_time_eq(&token, &state.token)
    {
        return StatusCode::FORBIDDEN.into_response();
    }

    let Some(clean_rel) = sanitize_rel_video_path(&rel_path) else {
        return StatusCode::BAD_REQUEST.into_response();
    };

    let current_dir = match state.video_dir.read() {
        Ok(g) => g.clone(),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let rel_str = clean_rel.to_string_lossy().replace('\\', "/");
    let db = state.db.clone();
    let clean_rel_for_lookup = clean_rel.clone();

    let resolved = tokio::task::spawn_blocking(move || -> Option<(std::fs::File, u64)> {
        let rec = db.find_video_record(&rel_str)?;
        let base_dir = record_base_dir(&rec.base_dir, &current_dir);
        let safe_path = resolve_safe_video_path(&base_dir, &clean_rel_for_lookup).ok()?;
        let file = std::fs::File::open(&safe_path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        Some((file, meta.len()))
    })
    .await;

    let (std_file, size) = match resolved {
        Ok(Some(pair)) => pair,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let mut file = File::from_std(std_file);

    let content_type = if clean_rel.extension().and_then(|s| s.to_str()) == Some("webm") {
        "video/webm"
    } else {
        "video/mp4"
    };

    if method == Method::HEAD {
        return build_video_headers(StatusCode::OK, content_type, size, None)
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    if let Some(range_val) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if size == 0 {
            return range_not_satisfiable(0);
        }
        let Some((start, end)) = parse_range(range_val, size) else {
            return range_not_satisfiable(size);
        };
        let length = end - start + 1;
        if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        let stream = ReaderStream::new(file.take(length));
        return build_video_headers(
            StatusCode::PARTIAL_CONTENT,
            content_type,
            length,
            Some((start, end, size)),
        )
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    let stream = ReaderStream::new(file);
    build_video_headers(StatusCode::OK, content_type, size, None)
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn build_video_headers(
    status: StatusCode,
    content_type: &str,
    content_length: u64,
    content_range: Option<(u64, u64, u64)>,
) -> axum::http::response::Builder {
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, content_length.to_string())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    if let Some((start, end, total)) = content_range {
        if let Ok(hv) = HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")) {
            builder = builder.header(header::CONTENT_RANGE, hv);
        }
    }
    builder
}

fn range_not_satisfiable(size: u64) -> Response {
    Response::builder()
        .status(StatusCode::RANGE_NOT_SATISFIABLE)
        .header(header::CONTENT_RANGE, format!("bytes */{size}"))
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response())
}

pub fn sanitize_rel_video_path(raw: &str) -> Option<PathBuf> {
    if raw.contains('\\') || raw.starts_with('/') {
        return None;
    }
    let rel = Path::new(raw);
    let mut out = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => out.push(part),
            _ => return None,
        }
    }
    let ext = out.extension().and_then(|s| s.to_str())?.to_ascii_lowercase();
    if ext != "mp4" && ext != "webm" {
        return None;
    }
    Some(out)
}

pub fn parse_range(range_header: &str, size: u64) -> Option<(u64, u64)> {
    if size == 0 {
        return None;
    }
    let trimmed = range_header.trim();
    let spec = trimmed.strip_prefix("bytes=")?;
    let (raw_start, raw_end) = spec.split_once('-')?;
    if raw_start.is_empty() && raw_end.is_empty() {
        return None;
    }
    if raw_start.is_empty() {
        let suffix: u64 = raw_end.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = size.saturating_sub(suffix);
        return Some((start, size - 1));
    }
    let start: u64 = raw_start.parse().ok()?;
    if start >= size {
        return None;
    }
    let end: u64 = if raw_end.is_empty() {
        size - 1
    } else {
        raw_end.parse::<u64>().ok()?.min(size - 1)
    };
    if start > end {
        return None;
    }
    Some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_rel_video_path_rejects_traversal() {
        assert!(sanitize_rel_video_path("../secret.mp4").is_none());
        assert!(sanitize_rel_video_path("2026/11/27/a.txt").is_none());
        assert!(sanitize_rel_video_path("2026\\11\\a.mp4").is_none());
        assert_eq!(
            sanitize_rel_video_path("2026/11/27/ORD-1.mp4"),
            Some(PathBuf::from("2026/11/27/ORD-1.mp4"))
        );
    }

    #[test]
    fn parse_range_handles_standard_and_suffix_ranges() {
        assert_eq!(parse_range("bytes=0-3", 16), Some((0, 3)));
        assert_eq!(parse_range("bytes=10-", 16), Some((10, 15)));
        assert_eq!(parse_range("bytes=-4", 16), Some((12, 15)));
        assert_eq!(parse_range("bytes=0-999", 16), Some((0, 15)));
        assert_eq!(parse_range("bytes=16-20", 16), None);
        assert_eq!(parse_range("bytes=0-0", 0), None);
        assert_eq!(parse_range("bytes=99-", 16), None);
        assert_eq!(parse_range("bytes=5-2", 16), None);
    }

    #[test]
    fn constant_time_eq_and_host_validation_work() {
        assert!(constant_time_eq("abc-123", "abc-123"));
        assert!(!constant_time_eq("abc-123", "abc-124"));
        assert!(!constant_time_eq("abc", "abcd"));

        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:54321"));
        assert!(validate_host_header(&headers, "127.0.0.1:54321"));
        assert!(!validate_host_header(&headers, "127.0.0.1:9999"));
        headers.insert(header::HOST, HeaderValue::from_static("evil.example"));
        assert!(!validate_host_header(&headers, "127.0.0.1:54321"));
    }
}

use crate::commands::VideosChangedNotifier;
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
const MEDIA_MISSING_NOTIFY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Clone)]
struct MediaState {
    token: String,
    expected_host: String,
    video_dir: Arc<RwLock<PathBuf>>,
    db: Arc<Database>,
    preview_rx: watch::Receiver<Vec<u8>>,
    mjpeg_slots: Arc<Semaphore>,
    videos_changed: Arc<VideosChangedNotifier>,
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
    videos_changed: Arc<VideosChangedNotifier>,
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
        videos_changed,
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
    let db = state.db.clone();
    let clean_rel_for_lookup = clean_rel.clone();
    let videos_changed = state.videos_changed.clone();

    let resolved = tokio::task::spawn_blocking(move || {
        open_db_video_for_stream(&db, &current_dir, &clean_rel_for_lookup, &videos_changed)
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

fn open_db_video_for_stream(
    db: &Database,
    current_dir: &Path,
    clean_rel: &Path,
    videos_changed: &VideosChangedNotifier,
) -> Option<(std::fs::File, u64)> {
    let rel_str = clean_rel.to_string_lossy().replace('\\', "/");
    let rec = db.find_video_record(&rel_str)?;
    let base_dir = record_base_dir(&rec.base_dir, current_dir);
    let Ok(safe_path) = resolve_safe_video_path(&base_dir, clean_rel) else {
        videos_changed.notify_throttled("file_missing", MEDIA_MISSING_NOTIFY_INTERVAL);
        return None;
    };
    let file = match std::fs::File::open(&safe_path) {
        Ok(f) => f,
        Err(err) => {
            if err.kind() == std::io::ErrorKind::NotFound {
                videos_changed.notify_throttled("file_missing", MEDIA_MISSING_NOTIFY_INTERVAL);
            }
            return None;
        }
    };
    let meta = file.metadata().ok()?;
    if !meta.is_file() {
        videos_changed.notify_throttled("file_missing", MEDIA_MISSING_NOTIFY_INTERVAL);
        return None;
    }
    Some((file, meta.len()))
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

    #[test]
    fn open_db_video_for_stream_notifies_only_when_tracked_file_is_missing() {
        use crate::db::NewVideo;

        let root = std::env::temp_dir().join(format!(
            "packing-cam-media-miss-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let day = root.join("2026-12_December").join("2026-12-04");
        std::fs::create_dir_all(&day).unwrap();
        let rel = "2026-12_December/2026-12-04/ORD-1.mp4";
        let clip = root.join(rel);
        std::fs::write(&clip, b"video-data").unwrap();

        let db = Database::open_in_memory().unwrap();
        db.insert_video(&NewVideo {
            order: "ORD-1".to_string(),
            operator: String::new(),
            station: String::new(),
            width: 1280,
            height: 720,
            fps: 30,
            duration_ms: 1000,
            bytes: 10,
            rel_path: rel.to_string(),
            base_dir: root.to_string_lossy().to_string(),
            created_at: "2026-12-04T01:00:00Z".to_string(),
            ended_at: "2026-12-04T01:00:01Z".to_string(),
            sha256: "abc".to_string(),
        })
        .unwrap();

        let notifier = VideosChangedNotifier::new();

        // Untracked path returns None without notifying.
        assert!(open_db_video_for_stream(
            &db,
            &root,
            Path::new("2026-12_December/2026-12-04/unknown.mp4"),
            &notifier,
        )
        .is_none());
        assert_eq!(notifier.test_emitted_count(), 0);

        // Existing tracked file opens cleanly without notifying.
        let opened = open_db_video_for_stream(&db, &root, Path::new(rel), &notifier);
        assert!(opened.is_some());
        assert_eq!(opened.unwrap().1, 10);
        assert_eq!(notifier.test_emitted_count(), 0);

        // Delete tracked file -> returns None and triggers throttled videos-changed notification.
        std::fs::remove_file(&clip).unwrap();
        assert!(open_db_video_for_stream(&db, &root, Path::new(rel), &notifier).is_none());
        assert!(open_db_video_for_stream(&db, &root, Path::new(rel), &notifier).is_none());
        assert_eq!(notifier.test_emitted_count(), 1);

        let _ = std::fs::remove_dir_all(&root);
    }
}

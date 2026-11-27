use crate::db::Database;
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
use tokio::sync::watch;
use tokio_util::io::ReaderStream;

#[derive(Clone)]
struct MediaState {
    token: String,
    video_dir: Arc<RwLock<PathBuf>>,
    db: Arc<Database>,
    preview_rx: watch::Receiver<Vec<u8>>,
}

pub struct MediaServerHandle {
    pub base_url: String,
    pub token: String,
}

pub async fn start_media_server(
    video_dir: Arc<RwLock<PathBuf>>,
    db: Arc<Database>,
    preview_rx: watch::Receiver<Vec<u8>>,
) -> Result<MediaServerHandle, String> {
    let token = uuid::Uuid::new_v4().to_string();
    let state = MediaState {
        token: token.clone(),
        video_dir,
        db,
        preview_rx,
    };

    let app = Router::new()
        .route("/media/:token/preview.mjpeg", get(mjpeg_handler))
        .route(
            "/media/:token/videos/*rel_path",
            get(video_handler).head(video_handler),
        )
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("เปิด local media server ไม่สำเร็จ: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();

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
) -> Response {
    if token != state.token {
        return StatusCode::FORBIDDEN.into_response();
    }

    let rx = state.preview_rx.clone();
    let stream = stream::unfold((rx, true), |(mut rx, mut first)| async move {
        loop {
            if first {
                first = false;
                let current = rx.borrow().clone();
                if !current.is_empty() {
                    return Some((Ok::<_, std::io::Error>(frame_packet(&current)), (rx, false)));
                }
            }
            if rx.changed().await.is_err() {
                return None;
            }
            let frame = rx.borrow().clone();
            if frame.is_empty() {
                continue;
            }
            return Some((Ok::<_, std::io::Error>(frame_packet(&frame)), (rx, false)));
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
    if token != state.token {
        return StatusCode::FORBIDDEN.into_response();
    }

    let Some(clean_rel) = sanitize_rel_video_path(&rel_path) else {
        return StatusCode::BAD_REQUEST.into_response();
    };

    let current_dir = state
        .video_dir
        .read()
        .map(|g| g.clone())
        .unwrap_or_else(|_| PathBuf::from("."));
    let rel_str = clean_rel.to_string_lossy().replace('\\', "/");
    let full_path = state
        .db
        .find_base_dir(&rel_str)
        .map(|base| PathBuf::from(base).join(&clean_rel))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| current_dir.join(&clean_rel));

    let mut file = match File::open(&full_path).await {
        Ok(f) => f,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let size = match file.metadata().await {
        Ok(m) if m.is_file() => m.len(),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };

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
    let end: u64 = if raw_end.is_empty() {
        size - 1
    } else {
        raw_end.parse().ok()?
    };
    if start > end || end >= size {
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
        assert_eq!(parse_range("bytes=99-", 16), None);
        assert_eq!(parse_range("bytes=5-2", 16), None);
    }
}

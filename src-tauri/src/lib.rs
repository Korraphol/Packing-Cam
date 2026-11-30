pub mod commands;
pub mod config;
pub mod db;
pub mod integrity;
pub mod logging;
pub mod media_server;
pub mod overlay;
pub mod recorder;
pub mod retention;
pub mod uninstall;

use commands::AppState;
use config::{logs_dir, record_key_path, AppConfig};
use db::Database;
use integrity::RecordSigner;
use recorder::CameraEngine;
use std::fs;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tauri::{
    webview::{NewWindowResponse, PermissionResponse},
    Emitter, Manager, WindowEvent,
};

/// How long app exit waits for an in-progress clip to be finalized and hashed.
const EXIT_FINALIZE_TIMEOUT: Duration = Duration::from_secs(30);

/// Shows a native error box (the release build has no console) and exits.
fn fatal_startup_error(message: &str) -> ! {
    tracing::error!("startup failed: {message}");
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Packing Cam")
        .set_description(format!(
            "เปิดโปรแกรม Packing Cam ไม่สำเร็จ\n\n{message}\n\nรายละเอียดเพิ่มเติมอยู่ในไฟล์ log ที่ {}",
            logs_dir().display()
        ))
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
    std::process::exit(1);
}

fn is_allowed_main_navigation(url: &tauri::Url) -> bool {
    let scheme = url.scheme();
    if scheme == "tauri" {
        return true;
    }
    if scheme == "about" {
        return url.as_str() == "about:blank";
    }
    let host = url.host_str().map(|h| h.to_ascii_lowercase());
    if matches!(scheme, "http" | "https") && host.as_deref() == Some("tauri.localhost") {
        return true;
    }
    if cfg!(debug_assertions)
        && scheme == "http"
        && matches!(host.as_deref(), Some("localhost") | Some("127.0.0.1"))
        && url.port() == Some(5173)
    {
        return true;
    }
    false
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logging::init(&logs_dir());
    tracing::info!("Packing Cam v{} starting", env!("CARGO_PKG_VERSION"));

    let cfg = AppConfig::load();
    if let Err(err) = fs::create_dir_all(&cfg.video_dir) {
        tracing::warn!("failed to create video_dir {:?}: {err}", cfg.video_dir);
    }

    let (signer, rotated_reason) = RecordSigner::load_or_rotate(&record_key_path())
        .unwrap_or_else(|err| fatal_startup_error(&format!("กุญแจลงนามคลิป: {err}")));
    let db = Arc::new(
        Database::open(&cfg.db_file, signer)
            .unwrap_or_else(|err| fatal_startup_error(&format!("ฐานข้อมูล SQLite: {err}"))),
    );
    if let Some(reason) = rotated_reason {
        tracing::warn!("record signing key rotated: {reason}");
        let _ = db.log_event("key_rotated", None, "", &reason);
    }
    // Hashing legacy/untracked clips can take a while; never block the window on it.
    commands::spawn_background_import(db.clone(), cfg.video_dir.clone());

    let video_dir = Arc::new(RwLock::new(cfg.video_dir.clone()));
    let engine = Arc::new(CameraEngine::new());
    let preview_rx = engine.preview_receiver();

    let media_result = tauri::async_runtime::block_on(async {
        let handle =
            media_server::start_media_server(video_dir.clone(), db.clone(), preview_rx).await?;
        retention::spawn_retention_task(db.clone(), video_dir.clone(), cfg.retention_days);
        Ok::<_, String>(handle)
    });
    let media_handle = media_result
        .unwrap_or_else(|err| fatal_startup_error(&format!("local media server: {err}")));

    tracing::info!(
        "Packing Cam desktop backend ready (media={}, retention={}d, max_clip={}min)",
        media_handle.base_url,
        cfg.retention_days,
        cfg.max_recording_minutes
    );

    let state = AppState {
        config: Mutex::new(cfg),
        video_dir,
        db,
        engine,
        media_base_url: media_handle.base_url,
        media_token: media_handle.token,
        last_work_webview_url: Mutex::new(String::new()),
        uninstall_method: uninstall::uninstall_method_name(),
    };

    tauri::Builder::default()
        .manage(state)
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let app_state = window.state::<AppState>();
                    if app_state.engine.is_recording() {
                        api.prevent_close();
                        let _ = window.emit("recording-close-blocked", ());
                    }
                }
            }
        })
        .setup(|app| {
            app.state::<AppState>()
                .engine
                .attach_app_handle(app.handle().clone());

            let main_url = if cfg!(debug_assertions) {
                tauri::WebviewUrl::External(
                    "http://localhost:5173"
                        .parse()
                        .expect("valid dev url"),
                )
            } else {
                tauri::WebviewUrl::App("index.html".into())
            };

            let window = tauri::window::WindowBuilder::new(app, "main")
                .title("Packing Cam")
                .inner_size(1360.0, 860.0)
                .min_inner_size(960.0, 640.0)
                .resizable(true)
                .build()?;

            window.add_child(
                tauri::webview::WebviewBuilder::new("main", main_url)
                    .auto_resize()
                    .on_navigation(is_allowed_main_navigation)
                    .on_new_window(|_url, _features| NewWindowResponse::Deny)
                    .on_permission_request(|_webview, _kind| PermissionResponse::Deny)
                    .on_download(|_webview, _event| false),
                tauri::LogicalPosition::new(0.0, 0.0),
                tauri::LogicalSize::new(1360.0, 860.0),
            )?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_runtime_info,
            commands::list_cameras,
            commands::start_camera,
            commands::stop_camera,
            commands::start_recording,
            commands::stop_recording,
            commands::list_videos,
            commands::toggle_pin_video,
            commands::open_video_in_explorer,
            commands::export_video_as,
            commands::verify_video_integrity,
            commands::verify_audit_log,
            commands::pick_video_dir,
            commands::open_video_dir,
            commands::set_video_dir,
            commands::set_work_url,
            commands::set_camera_source,
            commands::sync_work_webview,
            commands::launch_uninstaller,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                // Finalize a clip that is still recording (e.g. Windows sign-out or
                // shutdown) so the evidence file stays playable and is recorded in SQLite.
                let state = app_handle.state::<AppState>();
                match state.engine.shutdown_and_wait(EXIT_FINALIZE_TIMEOUT) {
                    Some(Ok(completed)) => {
                        if let Err(err) = commands::persist_completed(&state, completed) {
                            tracing::warn!("saving clip on exit failed: {err}");
                        }
                    }
                    Some(Err(err)) => tracing::warn!("finalizing clip on exit failed: {err}"),
                    None => {}
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::is_allowed_main_navigation;

    #[test]
    fn navigation_guard_allows_only_app_origins_and_blocks_external_sites() {
        assert!(is_allowed_main_navigation(
            &"http://tauri.localhost/index.html".parse().unwrap()
        ));
        assert!(is_allowed_main_navigation(
            &"https://tauri.localhost/index.html".parse().unwrap()
        ));
        assert!(is_allowed_main_navigation(
            &"tauri://localhost/index.html".parse().unwrap()
        ));
        assert!(is_allowed_main_navigation(
            &"about:blank".parse().unwrap()
        ));
        assert!(!is_allowed_main_navigation(
            &"https://cloudapp.eflowsys.com/app".parse().unwrap()
        ));
        assert!(!is_allowed_main_navigation(
            &"http://evil.example/phish".parse().unwrap()
        ));
        assert!(!is_allowed_main_navigation(
            &"file:///C:/Windows/win.ini".parse().unwrap()
        ));
        assert!(!is_allowed_main_navigation(
            &"javascript:alert(1)".parse().unwrap()
        ));
    }
}

pub mod commands;
pub mod config;
pub mod db;
pub mod media_server;
pub mod recorder;
pub mod retention;
pub mod uninstall;

use commands::AppState;
use config::AppConfig;
use db::Database;
use recorder::CameraEngine;
use std::fs;
use std::sync::{Arc, Mutex, RwLock};
use tauri::{
    webview::{NewWindowResponse, PermissionResponse},
    Emitter, Manager, WindowEvent,
};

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
    let _ = tracing_subscriber::fmt::try_init();

    let cfg = AppConfig::load();
    if let Err(err) = fs::create_dir_all(&cfg.video_dir) {
        tracing::warn!("failed to create video_dir {:?}: {err}", cfg.video_dir);
    }

    let db = Arc::new(Database::open(&cfg.db_file).expect("failed to initialize SQLite database"));
    let _ = db.import_legacy_sidecars(&cfg.video_dir);

    let video_dir = Arc::new(RwLock::new(cfg.video_dir.clone()));
    let engine = CameraEngine::new();
    let preview_rx = engine.preview_receiver();

    let (media_handle, retention_days) = tauri::async_runtime::block_on(async {
        let handle = media_server::start_media_server(video_dir.clone(), db.clone(), preview_rx)
            .await
            .expect("failed to start local media server");
        retention::spawn_retention_task(db.clone(), video_dir.clone(), cfg.retention_days);
        (handle, cfg.retention_days)
    });

    tracing::info!(
        "Packing Cam desktop backend ready (media={}, retention={}d)",
        media_handle.base_url,
        retention_days
    );

    let state = AppState {
        config: Mutex::new(cfg),
        video_dir,
        db,
        engine,
        media_base_url: media_handle.base_url,
        media_token: media_handle.token,
        last_work_webview_url: Mutex::new(String::new()),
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
                    .on_permission_request(|_webview, _kind| PermissionResponse::Deny),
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
                app_handle.state::<AppState>().engine.shutdown();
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

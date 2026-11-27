pub mod commands;
pub mod config;
pub mod db;
pub mod license;
pub mod media_server;
pub mod recorder;
pub mod retention;

use commands::AppState;
use config::AppConfig;
use db::Database;
use recorder::CameraEngine;
use std::fs;
use std::sync::{Arc, Mutex, RwLock};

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

    let (media_handle, retention_retention_days) = tauri::async_runtime::block_on(async {
        let handle = media_server::start_media_server(video_dir.clone(), preview_rx)
            .await
            .expect("failed to start local media server");
        retention::spawn_retention_task(db.clone(), video_dir.clone(), cfg.retention_days);
        (handle, cfg.retention_days)
    });

    tracing::info!(
        "Packing Cam desktop backend ready (media={}, retention={}d)",
        media_handle.base_url,
        retention_retention_days
    );

    let state = AppState {
        config: Mutex::new(cfg),
        video_dir,
        db,
        engine,
        media_base_url: media_handle.base_url,
        media_token: media_handle.token,
    };

    tauri::Builder::default()
        .manage(state)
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
            commands::get_license,
            commands::activate_license,
            commands::set_video_dir,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

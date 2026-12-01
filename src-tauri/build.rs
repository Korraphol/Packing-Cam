fn main() {
    let attributes = tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_runtime_info",
            "list_cameras",
            "start_camera",
            "stop_camera",
            "start_recording",
            "stop_recording",
            "list_videos",
            "list_video_dates",
            "toggle_pin_video",
            "open_video_in_explorer",
            "export_video_as",
            "verify_video_integrity",
            "verify_audit_log",
            "pick_video_dir",
            "open_video_dir",
            "set_video_dir",
            "set_work_url",
            "set_camera_source",
            "set_recording_policy",
            "sync_work_webview",
            "launch_uninstaller",
            "check_for_update",
            "set_update_settings",
            "install_update",
        ]),
    );

    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}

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
            "toggle_pin_video",
            "open_video_in_explorer",
            "export_video_as",
            "verify_video_integrity",
            "pick_video_dir",
            "open_video_dir",
            "set_video_dir",
            "set_work_url",
            "open_work_window",
            "check_for_update",
            "install_update",
            "launch_uninstaller",
        ]),
    );

    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}

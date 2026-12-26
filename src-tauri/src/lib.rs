pub mod commands;
pub mod config;
pub mod db;
pub mod integrity;
pub mod issue_report;
pub mod logging;
pub mod media_server;
pub mod overlay;
pub mod recorder;
pub mod retention;
pub mod uninstall;
pub mod updater;

use commands::AppState;
use config::{logs_dir, record_key_path, AppConfig};
use db::Database;
use integrity::RecordSigner;
use recorder::CameraEngine;
use std::fs;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tauri::{
    webview::{NewWindowResponse, PermissionResponse},
    Emitter, Manager, WindowEvent,
};

/// How long app exit waits for an in-progress clip to be finalized.
const EXIT_FINALIZE_TIMEOUT: Duration = Duration::from_secs(30);

#[cfg(target_os = "windows")]
mod win_shutdown_subclass {
    use crate::recorder::CameraEngine;
    use std::ffi::c_void;
    use std::sync::Arc;
    use std::time::Duration;
    use windows::core::w;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Shutdown::ShutdownBlockReasonCreate;
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        WM_ENDSESSION, WM_NCDESTROY, WM_QUERYENDSESSION,
    };

    const SHUTDOWN_SUBCLASS_ID: usize = 0x5043_414D; // "PCAM"
    const ENDSESSION_FINALIZE_TIMEOUT: Duration = Duration::from_secs(5);

    unsafe extern "system" fn shutdown_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uid_subclass: usize,
        dw_ref_data: usize,
    ) -> LRESULT {
        match msg {
            WM_QUERYENDSESSION if dw_ref_data != 0 => {
                // Borrow without taking ownership; ownership is reclaimed on WM_NCDESTROY.
                let engine = &*(dw_ref_data as *const CameraEngine);
                if engine.is_recording_or_finalizing() {
                    let _ = ShutdownBlockReasonCreate(
                        hwnd,
                        w!("กำลังบันทึกวิดีโอการแพ็กสินค้า — กรุณาหยุดคลิปก่อนปิดเครื่อง"),
                    );
                    tracing::warn!(
                        "blocking Windows WM_QUERYENDSESSION while recording/finalizing is active"
                    );
                    return LRESULT(0);
                }
            }
            WM_ENDSESSION if wparam.0 != 0 && dw_ref_data != 0 => {
                // User chose "Shut down anyway" or OS forced session end: flush Finalize + rename
                // immediately (before hashing) so the MP4 and sidecar survive process termination.
                let engine = &*(dw_ref_data as *const CameraEngine);
                engine.set_shutting_down(true);
                if engine.is_recording_or_finalizing() {
                    tracing::warn!(
                        "WM_ENDSESSION received while recording/finalizing; finalizing clip immediately"
                    );
                    let _ = engine.shutdown_finalize_only(ENDSESSION_FINALIZE_TIMEOUT);
                }
                // Windows is ending the session on purpose: not an unexpected exit.
                crate::issue_report::end_session();
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(shutdown_subclass_proc), uid_subclass);
                if dw_ref_data != 0 {
                    drop(Arc::from_raw(dw_ref_data as *const CameraEngine));
                }
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    /// Installs a Win32 window subclass on the main window so `WM_QUERYENDSESSION` returns
    /// `FALSE` while a clip is actively recording or finalizing (R13).
    pub fn install(hwnd_raw: isize, engine: Arc<CameraEngine>) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut c_void);
        let raw_engine = Arc::into_raw(engine) as usize;
        let ok = unsafe {
            SetWindowSubclass(
                hwnd,
                Some(shutdown_subclass_proc),
                SHUTDOWN_SUBCLASS_ID,
                raw_engine,
            )
            .as_bool()
        };
        if !ok {
            tracing::warn!("SetWindowSubclass for WM_QUERYENDSESSION failed");
            unsafe {
                drop(Arc::from_raw(raw_engine as *const CameraEngine));
            }
        }
    }
}

struct SingleInstanceGuard {
    #[cfg(target_os = "windows")]
    handle: isize,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        if self.handle != 0 {
            use std::ffi::c_void;
            use windows::Win32::Foundation::{CloseHandle, HANDLE};
            unsafe {
                let _ = CloseHandle(HANDLE(self.handle as *mut c_void));
            }
        }
    }
}

fn acquire_single_instance() -> SingleInstanceGuard {
    #[cfg(target_os = "windows")]
    {
        use windows::core::w;
        use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows::Win32::System::Threading::CreateMutexW;
        use windows::Win32::UI::WindowsAndMessaging::{
            FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
        };

        unsafe {
            match CreateMutexW(None, false, w!("Local\\PackingCam_SingleInstance_v1")) {
                Ok(handle) => {
                    if GetLastError() == ERROR_ALREADY_EXISTS {
                        if let Ok(hwnd) = FindWindowW(None, w!("Packing Cam")) {
                            if !hwnd.is_invalid() {
                                let _ = ShowWindow(hwnd, SW_RESTORE);
                                let _ = SetForegroundWindow(hwnd);
                            }
                        }
                        let _ = windows::Win32::Foundation::CloseHandle(handle);
                        std::process::exit(0);
                    }
                    return SingleInstanceGuard {
                        handle: handle.0 as isize,
                    };
                }
                Err(err) => {
                    tracing::warn!("single-instance mutex failed: {err}");
                }
            }
        }
    }
    SingleInstanceGuard {
        #[cfg(target_os = "windows")]
        handle: 0,
    }
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "panic".to_string()
        };
        tracing::error!("panic at {location}: {msg}");
        issue_report::record_panic(&location, &msg);
        default_hook(info);
    }));
}

/// Shows a native error box (the release build has no console) and exits.
fn fatal_startup_error(message: &str) -> ! {
    tracing::error!("startup failed: {message}");
    issue_report::record_incident(
        issue_report::KIND_STARTUP_FAILURE,
        &format!("เปิดโปรแกรมไม่สำเร็จ: {message}"),
        message,
    );
    issue_report::end_session();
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

/// Preferred and minimum inner size (logical px) of the main window.
const MAIN_WINDOW_SIZE: (f64, f64) = (1360.0, 860.0);
const MAIN_WINDOW_MIN_SIZE: (f64, f64) = (960.0, 640.0);
/// Room left for the native title bar and borders around the inner size.
const WINDOW_CHROME: (f64, f64) = (16.0, 40.0);

/// Fits the main window's initial and minimum inner size into a monitor work area
/// (logical px), so the window never opens taller/wider than the screen on small or
/// high-DPI displays (e.g. 1366×768, or 1920×1080 at 150% → 1280×~690 usable).
fn main_window_sizes(work_width: f64, work_height: f64) -> ((f64, f64), (f64, f64)) {
    let usable = |work: f64, chrome: f64, preferred: f64| {
        if work.is_finite() && work > chrome {
            (work - chrome).min(preferred)
        } else {
            preferred
        }
    };
    let width = usable(work_width, WINDOW_CHROME.0, MAIN_WINDOW_SIZE.0);
    let height = usable(work_height, WINDOW_CHROME.1, MAIN_WINDOW_SIZE.1);
    (
        (width, height),
        (MAIN_WINDOW_MIN_SIZE.0.min(width), MAIN_WINDOW_MIN_SIZE.1.min(height)),
    )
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
    install_panic_hook();
    let _single_instance = acquire_single_instance();
    issue_report::begin_session();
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
        if let Err(err) = db.log_event("key_rotated", None, "", &reason) {
            fatal_startup_error(&format!(
                "บันทึก audit log การเปลี่ยนกุญแจลงนามคลิปไม่สำเร็จ: {err}"
            ));
        }
    }
    if let Err(err) = db.ensure_current_key_registered() {
        fatal_startup_error(&format!(
            "ลงทะเบียนกุญแจลงนามคลิปในฐานข้อมูลไม่สำเร็จ: {err}"
        ));
    }

    let video_dir_init = cfg.video_dir.clone();
    let video_dir = Arc::new(RwLock::new(cfg.video_dir.clone()));
    let retention_days_init = cfg.retention_days;
    let max_clip_init = cfg.max_recording_minutes;
    let config = Arc::new(Mutex::new(cfg));
    let engine = Arc::new(CameraEngine::new());
    let preview_rx = engine.preview_receiver();
    let videos_changed = Arc::new(commands::VideosChangedNotifier::new());
    videos_changed.attach_db(&db);

    let media_result = tauri::async_runtime::block_on(async {
        let handle = media_server::start_media_server(
            video_dir.clone(),
            db.clone(),
            preview_rx,
            videos_changed.clone(),
        )
        .await?;
        retention::spawn_retention_task(db.clone(), config.clone(), videos_changed.clone());
        Ok::<_, String>(handle)
    });
    let media_handle = media_result
        .unwrap_or_else(|err| fatal_startup_error(&format!("local media server: {err}")));

    tracing::info!(
        "Packing Cam desktop backend ready (media={}, retention={}d, max_clip={}min)",
        media_handle.base_url,
        retention_days_init,
        max_clip_init
    );

    let state = AppState {
        config,
        video_dir,
        db: db.clone(),
        engine,
        media_base_url: media_handle.base_url,
        media_token: media_handle.token,
        last_work_webview_url: Mutex::new(String::new()),
        work_webview_lock: tokio::sync::Mutex::new(()),
        uninstall_method: uninstall::uninstall_method_name(),
        update_in_progress: Arc::new(AtomicBool::new(false)),
        videos_changed,
    };

    tauri::Builder::default()
        .manage(state)
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let app_state = window.state::<AppState>();
                    if app_state.engine.is_recording_or_finalizing() {
                        api.prevent_close();
                        let _ = window.emit("recording-close-blocked", ());
                    }
                }
            }
        })
        .setup(move |app| {
            let app_state = app.state::<AppState>();
            app_state.engine.attach_app_handle(app.handle().clone());
            issue_report::attach_app_handle(app.handle().clone());
            issue_report::spawn_hang_watchdog(app.handle().clone());
            app_state
                .videos_changed
                .attach_app_handle(app.handle().clone());

            // Hashing legacy/untracked clips can take a while; never block the window on it.
            commands::spawn_background_import(
                db.clone(),
                video_dir_init.clone(),
                Some(app.handle().clone()),
            );

            let main_url = if cfg!(debug_assertions) {
                tauri::WebviewUrl::External(
                    "http://localhost:5173"
                        .parse()
                        .expect("valid dev url"),
                )
            } else {
                tauri::WebviewUrl::App("index.html".into())
            };

            let ((width, height), (min_width, min_height)) = app
                .primary_monitor()
                .ok()
                .flatten()
                .map(|monitor| {
                    let work = monitor
                        .work_area()
                        .size
                        .to_logical::<f64>(monitor.scale_factor());
                    main_window_sizes(work.width, work.height)
                })
                .unwrap_or((MAIN_WINDOW_SIZE, MAIN_WINDOW_MIN_SIZE));

            let window = tauri::window::WindowBuilder::new(app, "main")
                .title("Packing Cam")
                .inner_size(width, height)
                .min_inner_size(min_width, min_height)
                .center()
                .resizable(true)
                .build()?;

            #[cfg(target_os = "windows")]
            if let Ok(hwnd) = window.hwnd() {
                let engine = Arc::clone(&app.state::<AppState>().engine);
                engine.attach_main_hwnd(hwnd.0 as isize);
                win_shutdown_subclass::install(hwnd.0 as isize, engine);
            }

            // `auto_resize` keeps the webview at the same *ratio* of the window it had when
            // created. Use the window's real inner size (Windows may have clamped the requested
            // size to the screen) so the ratio is exactly 1 — a hard-coded 1360×860 here made
            // the webview taller than the window and cut off the status bar at the bottom.
            let initial_webview_size = window.inner_size()?;
            window.add_child(
                tauri::webview::WebviewBuilder::new("main", main_url)
                    .auto_resize()
                    .on_navigation(is_allowed_main_navigation)
                    .on_new_window(|_url, _features| NewWindowResponse::Deny)
                    .on_permission_request(|_webview, _kind| PermissionResponse::Deny)
                    .on_download(|_webview, _event| false),
                tauri::LogicalPosition::new(0.0, 0.0),
                initial_webview_size,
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
            commands::list_video_dates,
            commands::toggle_pin_video,
            commands::open_video_in_explorer,
            commands::export_video_as,
            commands::verify_video_integrity,
            commands::verify_audit_log,
            commands::pick_video_dir,
            commands::open_video_dir,
            commands::set_video_dir,
            commands::set_work_url,
            commands::set_work_site_settings,
            commands::set_camera_source,
            commands::set_recording_policy,
            commands::set_video_quality,
            commands::get_camera_focus,
            commands::set_camera_focus,
            commands::sync_work_webview,
            commands::launch_uninstaller,
            commands::check_for_update,
            commands::set_update_settings,
            commands::install_update,
            issue_report::get_pending_incidents,
            issue_report::dismiss_incidents,
            issue_report::record_ui_error,
            issue_report::ui_heartbeat,
            issue_report::preview_issue_report,
            issue_report::submit_issue_report,
            issue_report::set_issue_report_settings,
            issue_report::open_issue_report_link,
            issue_report::export_logs,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                // Pause the hang watchdog first so long exit finalization is not recorded as a hang.
                issue_report::pause_watchdog_for_shutdown();
                // Finalize a clip that is still recording (e.g. Windows sign-out or
                // shutdown) so the evidence file stays playable and is recorded in SQLite.
                let state = app_handle.state::<AppState>();
                state.set_shutting_down(true);
                match state.engine.shutdown_and_wait(EXIT_FINALIZE_TIMEOUT) {
                    Some(Ok(completed)) => {
                        if let Err(err) = commands::persist_completed(&state, completed) {
                            tracing::warn!("saving clip on exit failed: {err}");
                        }
                    }
                    Some(Err(err)) => tracing::warn!("finalizing clip on exit failed: {err}"),
                    None => {}
                }
                if !state.engine.wait_for_pending_persists(EXIT_FINALIZE_TIMEOUT) {
                    tracing::warn!("timed out waiting for background clip persistence on exit");
                }
                issue_report::end_session();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{is_allowed_main_navigation, main_window_sizes};

    #[test]
    fn main_window_keeps_preferred_size_on_large_screens() {
        assert_eq!(
            main_window_sizes(1920.0, 1040.0),
            ((1360.0, 860.0), (960.0, 640.0))
        );
    }

    #[test]
    fn main_window_fits_small_or_high_dpi_work_areas() {
        // 1920×1080 at 150% with a 48px taskbar → 1280×688 logical work area.
        assert_eq!(
            main_window_sizes(1280.0, 688.0),
            ((1264.0, 648.0), (960.0, 640.0))
        );
        // 1366×768 at 125% → ~1093×576: even the minimum must shrink to stay on screen.
        assert_eq!(
            main_window_sizes(1093.0, 576.0),
            ((1077.0, 536.0), (960.0, 536.0))
        );
    }

    #[test]
    fn main_window_falls_back_to_defaults_for_bogus_work_areas() {
        assert_eq!(
            main_window_sizes(0.0, f64::NAN),
            ((1360.0, 860.0), (960.0, 640.0))
        );
    }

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

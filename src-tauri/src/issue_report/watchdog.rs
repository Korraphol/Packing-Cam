use super::incidents::{
    notify_ui, record_incident_in, remove_incidents_in, write_incident_in, Incident, KIND_HANG,
};
use super::now_ms;
use crate::config::incidents_dir;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAIN_HANG_THRESHOLD_MS: u64 = 20_000;
const UI_HANG_THRESHOLD_MS: u64 = 30_000;
const HANG_RECOVERED_BELOW_MS: u64 = 6_000;
const WATCHDOG_INTERVAL: Duration = Duration::from_secs(2);
/// A watchdog tick where monotonic or wall-clock time jumped by at least this much means
/// the PC slept (or the process was frozen by the OS), which must not be reported as a hang.
pub(crate) const WATCHDOG_SUSPEND_GAP_MS: u64 = 12_000;

static MAIN_PONG_MS: AtomicU64 = AtomicU64::new(0);
static UI_BEAT_MS: AtomicU64 = AtomicU64::new(0);
static UI_SEEN: AtomicBool = AtomicBool::new(false);
static UI_VISIBLE: AtomicBool = AtomicBool::new(false);
static WATCHDOG_PAUSED: AtomicBool = AtomicBool::new(false);

pub fn ui_heartbeat_at(now: u64, visible: bool) {
    UI_BEAT_MS.store(now, Ordering::Release);
    UI_VISIBLE.store(visible, Ordering::Release);
    UI_SEEN.store(true, Ordering::Release);
}

/// Pauses the hang watchdog before shutdown finalization so waiting up to 30 s for
/// an active recording to finish is never misreported as a hang.
pub fn pause_watchdog_for_shutdown() {
    WATCHDOG_PAUSED.store(true, Ordering::Release);
}

pub fn is_watchdog_paused() -> bool {
    WATCHDOG_PAUSED.load(Ordering::Acquire)
}

fn wall_clock_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HangTarget {
    /// The native event loop (window messages, Tauri commands bound to the main thread).
    MainThread,
    /// The WebView's JavaScript (React UI): heartbeats stopped while the page was visible.
    Ui,
}

impl HangTarget {
    fn describe(self) -> &'static str {
        match self {
            HangTarget::MainThread => "หน้าต่างโปรแกรม (main thread / event loop)",
            HangTarget::Ui => "หน้าจอโปรแกรม (WebView / JavaScript)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HangEvent {
    Started { target: HangTarget, lag_ms: u64 },
    Recovered { target: HangTarget, longest_lag_ms: u64 },
}

#[derive(Debug, Default)]
pub struct HangTracker {
    active: Option<(HangTarget, u64)>,
}

impl HangTracker {
    /// `ui_lag_ms` is `None` while the page is hidden / minimized (timers are throttled)
    /// or before its first heartbeat.
    pub fn observe(&mut self, main_lag_ms: u64, ui_lag_ms: Option<u64>) -> Option<HangEvent> {
        match self.active {
            None => {
                let target = if main_lag_ms >= MAIN_HANG_THRESHOLD_MS {
                    HangTarget::MainThread
                } else if ui_lag_ms.is_some_and(|lag| lag >= UI_HANG_THRESHOLD_MS) {
                    HangTarget::Ui
                } else {
                    return None;
                };
                let lag_ms = match target {
                    HangTarget::MainThread => main_lag_ms,
                    HangTarget::Ui => ui_lag_ms.unwrap_or(0),
                };
                self.active = Some((target, lag_ms));
                Some(HangEvent::Started { target, lag_ms })
            }
            Some((target, longest)) => {
                let current = match target {
                    HangTarget::MainThread => Some(main_lag_ms),
                    HangTarget::Ui => ui_lag_ms,
                };
                match current {
                    Some(lag) if lag >= HANG_RECOVERED_BELOW_MS => {
                        self.active = Some((target, longest.max(lag)));
                        None
                    }
                    // Fresh heartbeat (or the page went hidden, which needs a responsive page).
                    _ => {
                        self.active = None;
                        Some(HangEvent::Recovered {
                            target,
                            longest_lag_ms: longest,
                        })
                    }
                }
            }
        }
    }

    pub fn reset(&mut self) {
        self.active = None;
    }
}

/// Detects OS sleep/resume jumps using both monotonic elapsed time and wall-clock jump.
pub(crate) fn is_suspend_jump(
    prev_mono_ms: u64,
    cur_mono_ms: u64,
    prev_wall_ms: u64,
    cur_wall_ms: u64,
) -> bool {
    let mono_delta = cur_mono_ms.saturating_sub(prev_mono_ms);
    let wall_delta = cur_wall_ms.saturating_sub(prev_wall_ms);
    let clock_skew = wall_delta.abs_diff(mono_delta);
    mono_delta >= WATCHDOG_SUSPEND_GAP_MS
        || wall_delta >= WATCHDOG_SUSPEND_GAP_MS
        || clock_skew >= WATCHDOG_SUSPEND_GAP_MS
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum WatchdogStepOutcome {
    Paused,
    Suspended { cleared_pending_id: Option<String> },
    Steady,
    HangStarted(Incident),
    HangRecovered(Incident),
}

/// Stateful coordinator for hang detection across ticks, sleep/resume, and shutdown.
#[derive(Debug)]
pub(crate) struct WatchdogCoordinator {
    tracker: HangTracker,
    pending: Option<Incident>,
    last_mono_ms: u64,
    last_wall_ms: u64,
}

impl WatchdogCoordinator {
    pub fn new(start_mono_ms: u64, start_wall_ms: u64) -> Self {
        Self {
            tracker: HangTracker::default(),
            pending: None,
            last_mono_ms: start_mono_ms,
            last_wall_ms: start_wall_ms,
        }
    }

    #[cfg(test)]
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn step(
        &mut self,
        cur_mono_ms: u64,
        cur_wall_ms: u64,
        main_pong_ms: u64,
        ui_beat_ms: Option<u64>,
        paused: bool,
        incidents_path: &Path,
    ) -> WatchdogStepOutcome {
        if paused {
            return WatchdogStepOutcome::Paused;
        }
        if is_suspend_jump(self.last_mono_ms, cur_mono_ms, self.last_wall_ms, cur_wall_ms) {
            self.tracker.reset();
            let cleared_pending_id = self.pending.take().map(|inc| {
                remove_incidents_in(incidents_path, std::slice::from_ref(&inc.id));
                inc.id
            });
            self.last_mono_ms = cur_mono_ms;
            self.last_wall_ms = cur_wall_ms;
            return WatchdogStepOutcome::Suspended { cleared_pending_id };
        }
        self.last_mono_ms = cur_mono_ms;
        self.last_wall_ms = cur_wall_ms;

        let main_lag = cur_mono_ms.saturating_sub(main_pong_ms);
        let ui_lag = ui_beat_ms.map(|beat| cur_mono_ms.saturating_sub(beat));

        match self.tracker.observe(main_lag, ui_lag) {
            Some(HangEvent::Started { target, lag_ms }) => {
                tracing::warn!("{target:?} unresponsive for {lag_ms} ms");
                let recorded = record_incident_in(
                    incidents_path,
                    KIND_HANG,
                    &format!(
                        "{} ไม่ตอบสนอง (ค้าง) นานกว่า {} วินาที",
                        target.describe(),
                        lag_ms / 1000
                    ),
                    &format!(
                        "target: {target:?}\nfirst detected lag: {lag_ms} ms\nstatus: ยังค้างอยู่ตอนบันทึก (หากรายงานนี้ถูกเปิดในการใช้งานครั้งถัดไป แปลว่าโปรแกรมถูกปิดระหว่างค้าง)"
                    ),
                )
                .map_err(|err| tracing::warn!("failed to record hang incident: {err}"))
                .ok();
                if let Some(inc) = recorded {
                    self.pending = Some(inc.clone());
                    WatchdogStepOutcome::HangStarted(inc)
                } else {
                    WatchdogStepOutcome::Steady
                }
            }
            Some(HangEvent::Recovered {
                target,
                longest_lag_ms,
            }) => {
                tracing::warn!("{target:?} responsive again after ~{longest_lag_ms} ms");
                if let Some(mut incident) = self.pending.take() {
                    incident.recovered = true;
                    incident.summary = format!(
                        "{} ค้างประมาณ {} วินาที แล้วกลับมาทำงานต่อ",
                        target.describe(),
                        longest_lag_ms.div_ceil(1000)
                    );
                    incident.details = format!(
                        "target: {target:?}\nlongest lag: {longest_lag_ms} ms\nstatus: กลับมาตอบสนองแล้ว"
                    );
                    let _ = write_incident_in(incidents_path, &incident);
                    WatchdogStepOutcome::HangRecovered(incident)
                } else {
                    WatchdogStepOutcome::Steady
                }
            }
            None => WatchdogStepOutcome::Steady,
        }
    }
}

/// Polls the native event loop and the UI heartbeat every 2 s. A hang is written to disk
/// as soon as it is detected (so it is reported on the next start if the user has to kill
/// the app) and offered for reporting once the window responds again.
pub fn spawn_hang_watchdog(app: tauri::AppHandle) {
    let start_mono = now_ms();
    let start_wall = wall_clock_ms();
    MAIN_PONG_MS.store(start_mono, Ordering::Release);
    let spawn_res = std::thread::Builder::new()
        .name("hang-watchdog".into())
        .spawn(move || {
            let mut coord = WatchdogCoordinator::new(start_mono, start_wall);
            loop {
                std::thread::sleep(WATCHDOG_INTERVAL);
                if is_watchdog_paused() {
                    break;
                }
                let now = now_ms();
                let wall = wall_clock_ms();
                let ui_beat = (UI_SEEN.load(Ordering::Acquire)
                    && UI_VISIBLE.load(Ordering::Acquire))
                .then(|| UI_BEAT_MS.load(Ordering::Acquire));

                match coord.step(
                    now,
                    wall,
                    MAIN_PONG_MS.load(Ordering::Acquire),
                    ui_beat,
                    false,
                    &incidents_dir(),
                ) {
                    WatchdogStepOutcome::Paused => break,
                    WatchdogStepOutcome::Suspended { .. } => {
                        MAIN_PONG_MS.store(now, Ordering::Release);
                        if UI_SEEN.load(Ordering::Acquire) {
                            UI_BEAT_MS.store(now, Ordering::Release);
                        }
                        continue;
                    }
                    WatchdogStepOutcome::HangRecovered(incident) => {
                        notify_ui(incident);
                    }
                    WatchdogStepOutcome::HangStarted(_) | WatchdogStepOutcome::Steady => {}
                }

                let _ = app.run_on_main_thread(|| MAIN_PONG_MS.store(now_ms(), Ordering::Release));
            }
        });
    if let Err(err) = spawn_res {
        tracing::warn!("failed to start hang watchdog: {err}");
    }
}

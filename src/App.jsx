import { listen } from '@tauri-apps/api/event'
import { useEffect, useRef, useState } from 'react'
import BrowserPanel from './components/BrowserPanel.jsx'
import CapturePanel from './components/CapturePanel.jsx'
import HistoryView from './components/HistoryView.jsx'
import Icon from './components/Icon.jsx'
import InfoBar from './components/InfoBar.jsx'
import LicenseModal from './components/LicenseModal.jsx'
import NavRail from './components/NavRail.jsx'
import ReportIssueDialog from './components/ReportIssueDialog.jsx'
import SettingsView from './components/SettingsView.jsx'
import StatusBar from './components/StatusBar.jsx'
import { useTheme } from './hooks/useTheme.js'
import {
  checkForUpdate,
  getCameraFocus,
  getPendingIncidents,
  getRuntimeInfo,
  installUpdate,
  listNativeCameras,
  listVideoDates,
  listVideos,
  setWorkSiteSettings as persistWorkSiteSettings,
  setWorkUrl as persistWorkUrl,
  startNativeCamera,
  startNativeRecording,
  stopNativeCamera,
  stopNativeRecording,
  recordUiError,
  sendUiHeartbeat,
  togglePinVideo,
} from './lib/api.js'
import { formatElapsed, formatFreeSpace, formatVideoFormat } from './lib/format.js'
import {
  HISTORY_MAX_LIMIT,
  buildClipPresenceQuery,
  computeHasMore,
  computeRefreshLimit,
  formatClipMissingNotice,
  isClipMissingFromProbe,
  reconcileLastVideo,
  reconcileSelectedVideo,
  shouldAutoRefresh,
} from './lib/historySync.js'
import {
  HEARTBEAT_INTERVAL_MS,
  buildReportContext,
  describeReportKind,
  isIgnorableUiError,
  mergeIncidents,
  normalizeUiError,
  primaryIncidentKind,
  removeIncidents,
  unsnoozedIncidents,
} from './lib/issueReport.js'
import { normalizeScannedCode } from './lib/kedmanee.js'
import { describeAutoStopReason, formatMaxRecording } from './lib/recordingStatus.js'
import {
  createScanController,
  getCameraStatusText,
  getScanBannerState,
} from './lib/scanMachine.js'
import { isTauriRuntime } from './lib/tauri.js'
import { toggledThemePreference } from './lib/theme.js'
import {
  IN_APP_UPDATE_DISABLED_NOTICE,
  normalizeUpdateCapabilities,
} from './lib/updateStatus.js'
import { EFLOW_HOST, clearWorkUrl, loadWorkUrl } from './lib/workUrl.js'

const SETTINGS_STORAGE_KEY = 'packing-cam.settings'
const HISTORY_PAGE_SIZE = 30
const RECENT_LIMIT = 8
const LOW_DISK_WARNING_BYTES = 2 * 1024 * 1024 * 1024
const VIEW_SHORTCUTS = { 1: 'station', 2: 'history', 3: 'settings' }

const RESOLUTIONS = [
  { id: '720p', label: '720p', width: 1280, height: 720 },
  { id: '1080p', label: '1080p', width: 1920, height: 1080 },
  { id: '1440p', label: '1440p', width: 2560, height: 1440 },
  { id: '4k', label: '4K', width: 3840, height: 2160 },
]

const FPS_OPTIONS = [15, 20, 24, 30, 60]

function loadSettings() {
  const defaults = {
    deviceId: '',
    operator: '',
    station: 'PACK-01',
    resolutionId: '1080p',
    fps: 30,
  }
  try {
    const raw = localStorage.getItem(SETTINGS_STORAGE_KEY)
    if (!raw) return defaults
    const parsed = JSON.parse(raw)
    if (!parsed || typeof parsed !== 'object') return defaults
    const resolutionId = RESOLUTIONS.some((item) => item.id === parsed.resolutionId)
      ? parsed.resolutionId
      : defaults.resolutionId
    const fpsNum = Number(parsed.fps)
    const fps = FPS_OPTIONS.includes(fpsNum) ? fpsNum : defaults.fps
    return {
      deviceId: typeof parsed.deviceId === 'string' ? parsed.deviceId : defaults.deviceId,
      operator: typeof parsed.operator === 'string' ? parsed.operator : defaults.operator,
      station: typeof parsed.station === 'string' ? parsed.station : defaults.station,
      resolutionId,
      fps,
    }
  } catch {
    return defaults
  }
}

function saveSettings(settings) {
  try {
    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(settings))
  } catch {
    // localStorage may be unavailable; ignore.
  }
}

function isTextEntryElement(el) {
  if (!el || el === document.body) return false
  if (el.isContentEditable) return true
  const tag = el.tagName
  if (tag === 'TEXTAREA' || tag === 'SELECT') return true
  if (tag !== 'INPUT') return false
  const type = (el.getAttribute('type') || 'text').toLowerCase()
  return !['button', 'submit', 'reset', 'checkbox', 'radio', 'range', 'color', 'file'].includes(type)
}

export default function App() {
  const theme = useTheme()
  const [initialSettings] = useState(() => loadSettings())
  const [view, setView] = useState('station')
  const [settingsFocus, setSettingsFocus] = useState('')
  const [runtimeInfo, setRuntimeInfo] = useState(null)
  const [runtimeLoaded, setRuntimeLoaded] = useState(false)
  const [runtimeLoadError, setRuntimeLoadError] = useState('')
  const [cameraSource, setCameraSourceState] = useState('usb')
  const [cctvUrl, setCctvUrl] = useState('')
  const [licenseOpen, setLicenseOpen] = useState(false)
  const [reportDialog, setReportDialog] = useState({ open: false, kind: 'manual', incidents: [], auto: false })
  const [pendingIncidents, setPendingIncidents] = useState([])
  const [snoozedIncidentIds, setSnoozedIncidentIds] = useState(() => new Set())
  const [incidentBannerDismissed, setIncidentBannerDismissed] = useState(false)
  const [elapsed, setElapsed] = useState(0)
  const [devices, setDevices] = useState([])
  const [deviceId, setDeviceId] = useState(initialSettings.deviceId)
  const [restartToken, setRestartToken] = useState(0)
  const [cameraDisconnected, setCameraDisconnected] = useState(false)
  const [reconnecting, setReconnecting] = useState(false)
  const [manualCode, setManualCode] = useState('')
  const [operator, setOperator] = useState(initialSettings.operator)
  const [station, setStation] = useState(initialSettings.station)
  const [resolutionId, setResolutionId] = useState(initialSettings.resolutionId)
  const [fps, setFps] = useState(initialSettings.fps)
  const [workUrl, setWorkUrl] = useState('')
  const [actualVideo, setActualVideo] = useState(null)
  const [cameraFocus, setCameraFocus] = useState(null)
  const [search, setSearch] = useState('')
  const [dateFrom, setDateFrom] = useState('')
  const [dateTo, setDateTo] = useState('')
  const [history, setHistory] = useState([])
  const [historyHasMore, setHistoryHasMore] = useState(false)
  const [historyLoading, setHistoryLoading] = useState(false)
  const [historyError, setHistoryError] = useState('')
  const [historyNotice, setHistoryNotice] = useState('')
  const [recent, setRecent] = useState([])
  const [videoCalendar, setVideoCalendar] = useState({ months: [], days: [] })
  const [selectedVideo, setSelectedVideo] = useState(null)
  const [updateInfo, setUpdateInfo] = useState(null)
  const [updateChecking, setUpdateChecking] = useState(false)
  const [updating, setUpdating] = useState(false)
  const [updateProgress, setUpdateProgress] = useState(null)
  const [updateMessage, setUpdateMessage] = useState(null)
  const [updateCheckedManually, setUpdateCheckedManually] = useState(false)

  const operatorRef = useRef(operator)
  const stationRef = useRef(station)
  const searchRef = useRef(search)
  const dateFromRef = useRef(dateFrom)
  const dateToRef = useRef(dateTo)
  const viewRef = useRef(view)
  const modalOpenRef = useRef(licenseOpen)
  const reportContextRef = useRef(() => ({}))
  const historyRef = useRef(history)
  const recentRef = useRef(recent)
  const selectedVideoRef = useRef(selectedVideo)
  const historyRequestSeqRef = useRef(0)
  const recentRequestSeqRef = useRef(0)
  const calendarRequestSeqRef = useRef(0)
  const lastAutoRefreshAtRef = useRef(0)
  const refreshInFlightCountRef = useRef(0)
  const pendingRefreshRef = useRef(false)
  const externalOpenedRef = useRef(false)
  const lastAppliedFilterKeyRef = useRef('||')
  const hasMountedViewRef = useRef(false)
  const refreshAllListsRef = useRef(null)
  const refreshRecentRef = useRef(null)
  const refreshRuntimeInfoRef = useRef(null)
  const scanInputRef = useRef(null)
  const cameraQueueRef = useRef(Promise.resolve())
  const reconnectAttemptsRef = useRef(0)
  const reconnectingRef = useRef(false)
  const cameraAttemptSeqRef = useRef(0)
  const runtimeLoadedRef = useRef(false)
  const runtimeRetryTimerRef = useRef(null)
  const runtimeRetryAttemptRef = useRef(0)
  const loadedCountRef = useRef(0)

  const controllerRef = useRef(null)
  const [scanState, setScanState] = useState(() => ({
    phase: 'idle',
    activeOrder: '',
    startedAt: 0,
    queuedOrder: '',
    ready: false,
    error: '',
    notice: '',
    lastVideo: null,
  }))

  if (!controllerRef.current) {
    controllerRef.current = createScanController({
      startRecording: (order) =>
        startNativeRecording({
          order,
          operator: operatorRef.current,
          station: stationRef.current,
        }),
      stopRecording: () => stopNativeRecording(),
      getRuntimeInfo: () => getRuntimeInfo(),
      onStateChange: (next) => setScanState(next),
      onClipSaved: async () => {
        await Promise.all([
          refreshAllListsRef.current?.({ silent: true, preserveCount: true }),
          refreshRuntimeInfoRef.current?.(),
        ])
      },
    })
  }
  const controller = controllerRef.current

  const ready = scanState.ready
  const recording = scanState.phase === 'recording'
  const starting = scanState.phase === 'starting'
  const saving = scanState.phase === 'stopping'
  const busyRecording = recording || starting || saving
  const activeOrder = scanState.activeOrder
  const error = scanState.error
  const scanNotice = scanState.notice
  const lastVideo = scanState.lastVideo

  const setReady = (next) => controller.setReady(next)
  const setError = (msg) => controller.setError(msg)
  const setScanNotice = (msg) => controller.setNotice(msg)

  useEffect(() => {
    saveSettings({ deviceId, operator, station, resolutionId, fps })
    operatorRef.current = operator
    stationRef.current = station
  }, [deviceId, operator, station, resolutionId, fps])

  useEffect(() => {
    searchRef.current = search
    dateFromRef.current = dateFrom
    dateToRef.current = dateTo
  }, [search, dateFrom, dateTo])

  useEffect(() => {
    viewRef.current = view
    modalOpenRef.current = licenseOpen || reportDialog.open
  }, [view, licenseOpen, reportDialog.open])

  // ---- Problem reports: pending incidents, UI errors and the hang-watchdog heartbeat ----
  useEffect(() => {
    if (!isTauriRuntime()) return undefined
    let cancelled = false
    getPendingIncidents()
      .then((items) => {
        if (!cancelled && Array.isArray(items) && items.length) {
          setPendingIncidents((prev) => mergeIncidents(prev, items))
          setIncidentBannerDismissed(false)
        }
      })
      .catch(() => {})

    const reportUiError = (input, source) => {
      const { message, stack } = normalizeUiError(input)
      if (isIgnorableUiError(message)) return
      recordUiError(message, stack, source)
        .then((incident) => {
          if (incident) {
            setPendingIncidents((prev) => mergeIncidents(prev, [incident]))
            setIncidentBannerDismissed(false)
          }
        })
        .catch(() => {})
    }
    const handleError = (event) => reportUiError(event, 'window.onerror')
    const handleRejection = (event) => reportUiError(event, 'unhandledrejection')
    window.addEventListener('error', handleError)
    window.addEventListener('unhandledrejection', handleRejection)

    const beat = () => {
      sendUiHeartbeat(document.visibilityState === 'visible').catch(() => {})
    }
    beat()
    const timer = setInterval(beat, HEARTBEAT_INTERVAL_MS)
    document.addEventListener('visibilitychange', beat)

    return () => {
      cancelled = true
      window.removeEventListener('error', handleError)
      window.removeEventListener('unhandledrejection', handleRejection)
      clearInterval(timer)
      document.removeEventListener('visibilitychange', beat)
    }
  }, [])

  // T9: NEVER auto-open ReportIssueDialog modal while on station tab or scanning;
  // incidents remain in state and are surfaced via non-intrusive InfoBar + NavRail badge.
  const waitingIncidents = unsnoozedIncidents(pendingIncidents, snoozedIncidentIds)

  function openManualReport(incidentsToShow = null) {
    setLicenseOpen(false)
    const list = Array.isArray(incidentsToShow)
      ? incidentsToShow
      : waitingIncidents.length > 0
        ? waitingIncidents
        : pendingIncidents
    setReportDialog({
      open: true,
      kind: list.length > 0 ? primaryIncidentKind(list) : 'manual',
      incidents: list,
      auto: false,
    })
  }

  function closeReportDialog(outcome) {
    const ids = reportDialog.incidents.map((item) => item.id)
    if (outcome === 'later') {
      setSnoozedIncidentIds((prev) => new Set([...prev, ...ids]))
    } else if (ids.length) {
      setPendingIncidents((prev) => removeIncidents(prev, ids))
    }
    setReportDialog({ open: false, kind: 'manual', incidents: [], auto: false })
    focusScanInput()
  }

  function focusScanInput() {
    // Barcode scanners type into whatever has focus; keep the scan field focused.
    requestAnimationFrame(() => {
      if (viewRef.current === 'station' && !modalOpenRef.current) {
        scanInputRef.current?.focus()
      }
    })
  }

  function navigate(nextView, focusSection = '') {
    setSettingsFocus(nextView === 'settings' ? focusSection : '')
    setView(nextView)
  }

  useEffect(() => {
    if (view === 'station') focusScanInput()
    if (!hasMountedViewRef.current) {
      hasMountedViewRef.current = true
      return
    }
    if (view === 'history') {
      externalOpenedRef.current = false
      void refreshAllListsRef.current?.({ silent: true, preserveCount: true })
    } else if (view === 'station') {
      externalOpenedRef.current = false
      void refreshRecentRef.current?.()
    }
  }, [view])

  useEffect(() => {
    function handleWindowResume() {
      if (document.visibilityState === 'hidden') return
      const force = externalOpenedRef.current
      if (
        !shouldAutoRefresh({
          now: Date.now(),
          lastRefreshAt: lastAutoRefreshAtRef.current,
          inFlight: refreshInFlightCountRef.current > 0,
          view: viewRef.current,
          force,
        })
      ) {
        return
      }
      externalOpenedRef.current = false
      void refreshAllListsRef.current?.({ silent: true, preserveCount: true })
    }

    window.addEventListener('focus', handleWindowResume)
    document.addEventListener('visibilitychange', handleWindowResume)
    return () => {
      window.removeEventListener('focus', handleWindowResume)
      document.removeEventListener('visibilitychange', handleWindowResume)
    }
  }, [])

  async function refreshRuntimeInfo({ retryOnStartupFailure = false } = {}) {
    const requestEpoch = controller.getSyncEpoch()
    try {
      const info = await getRuntimeInfo()
      if (runtimeRetryTimerRef.current) {
        clearTimeout(runtimeRetryTimerRef.current)
        runtimeRetryTimerRef.current = null
      }
      runtimeRetryAttemptRef.current = 0
      setRuntimeLoadError('')
      setRuntimeInfo(info)
      setCameraSourceState(info.cameraSource === 'cctv' ? 'cctv' : 'usb')
      setCctvUrl(info.cctvUrl || '')
      controller.syncActiveRecording(info.activeRecording ?? null, requestEpoch)
      if (info.activeRecording) {
        setActualVideo((prev) =>
          prev ?? {
            width: info.activeRecording.width,
            height: info.activeRecording.height,
            frameRate: info.activeRecording.fps,
            label: info.activeRecording.deviceLabel || '',
          },
        )
      }
      if (info.workUrl) {
        setWorkUrl(info.workUrl)
        clearWorkUrl()
      } else {
        const legacyLocal = loadWorkUrl()
        if (legacyLocal) {
          try {
            const migrated = await persistWorkUrl(legacyLocal)
            setRuntimeInfo(migrated)
            setWorkUrl(migrated.workUrl || '')
          } catch {
            // Invalid or non-allowlisted legacy URL; keep cleared.
            setWorkUrl('')
          } finally {
            clearWorkUrl()
          }
        } else {
          setWorkUrl('')
        }
      }
      runtimeLoadedRef.current = true
      setRuntimeLoaded(true)
    } catch (err) {
      // T43: Never fall back to USB camera if startup get_runtime_info failed; retry with backoff.
      if (!runtimeLoadedRef.current) {
        setRuntimeLoadError(err?.message || String(err || 'ไม่สามารถโหลดข้อมูลระบบได้'))
        if (retryOnStartupFailure && !runtimeRetryTimerRef.current) {
          const attempt = runtimeRetryAttemptRef.current
          runtimeRetryAttemptRef.current = attempt + 1
          const delayMs = Math.min(15_000, 1000 * 2 ** Math.min(attempt, 4))
          runtimeRetryTimerRef.current = setTimeout(() => {
            runtimeRetryTimerRef.current = null
            void refreshRuntimeInfoRef.current?.({ retryOnStartupFailure: true })
          }, delayMs)
        }
      }
    }
  }

  useEffect(() => {
    void refreshRuntimeInfo({ retryOnStartupFailure: true })
    return () => {
      if (runtimeRetryTimerRef.current) {
        clearTimeout(runtimeRetryTimerRef.current)
        runtimeRetryTimerRef.current = null
      }
    }
  }, [])

  useEffect(() => {
    const handleBeforeUnload = (event) => {
      if (controller.getState().phase !== 'idle') {
        event.preventDefault()
        event.returnValue = ''
      }
    }

    const handleKeyDown = (event) => {
      const key = event.key
      const mod = event.ctrlKey || event.metaKey

      if (
        !import.meta.env.DEV &&
        (key === 'F5' || (mod && (key === 'r' || key === 'R')))
      ) {
        event.preventDefault()
        return
      }

      if (mod && !event.altKey && !event.shiftKey && VIEW_SHORTCUTS[key]) {
        event.preventDefault()
        if (!modalOpenRef.current) navigate(VIEW_SHORTCUTS[key])
        return
      }

      // A scan that arrives while focus is on a button (e.g. right after clicking
      // "จบคลิป") would otherwise be lost: send printable keys to the scan field.
      if (
        viewRef.current === 'station' &&
        !modalOpenRef.current &&
        !mod &&
        !event.altKey &&
        key.length === 1 &&
        !isTextEntryElement(document.activeElement)
      ) {
        scanInputRef.current?.focus()
      }
    }

    const handleContextMenu = (event) => {
      if (!isTextEntryElement(event.target) && !event.target?.closest?.('.selectable')) {
        event.preventDefault()
      }
    }

    window.addEventListener('beforeunload', handleBeforeUnload)
    window.addEventListener('keydown', handleKeyDown)
    if (!import.meta.env.DEV) {
      window.addEventListener('contextmenu', handleContextMenu)
    }
    return () => {
      window.removeEventListener('beforeunload', handleBeforeUnload)
      window.removeEventListener('keydown', handleKeyDown)
      window.removeEventListener('contextmenu', handleContextMenu)
    }
  }, [controller])

  useEffect(() => {
    if (!isTauriRuntime()) return undefined
    const unlisteners = []
    let cancelled = false

    function subscribe(eventName, handler) {
      listen(eventName, handler)
        .then((fn) => {
          if (cancelled) {
            fn()
          } else {
            unlisteners.push(fn)
          }
        })
        .catch(() => {})
    }

    subscribe('recording-close-blocked', () => {
      setError('กรุณาจบคลิปที่กำลังอัดอยู่ก่อนปิดโปรแกรม เพื่อป้องกันไฟล์เสียหาย')
      setLicenseOpen(false)
      setReportDialog((prev) => (prev.open ? { ...prev, open: false } : prev))
      navigate('station')
    })

    subscribe('camera-disconnected', (event) => {
      setReady(false)
      setCameraDisconnected(true)
      setCameraFocus(null)
      setError(
        typeof event.payload === 'string' && event.payload
          ? event.payload
          : 'สัญญาณกล้องขาดการเชื่อมต่อ กรุณาตรวจสอบกล้องแล้วกด เชื่อมต่อกล้องใหม่',
      )
    })

    // T14: Immediate notification that capture stopped before slow hash+DB persist finishes.
    subscribe('recording-stopped', (event) => {
      const payload = event.payload && typeof event.payload === 'object' ? event.payload : {}
      const reasonText = payload.reason ? describeAutoStopReason(payload.reason) : ''
      controller.handleRecordingStoppedEarly({
        reasonText,
        order: payload.order ?? '',
      })
    })

    // The backend stopped the clip by itself (time limit, low disk, camera lost).
    subscribe('recording-auto-stopped', (event) => {
      const payload = event.payload && typeof event.payload === 'object' ? event.payload : {}
      const reasonText = describeAutoStopReason(payload.reason)
      controller.handleAutoStopped({
        reasonText,
        video: payload.video ?? null,
        error: payload.error ?? '',
        order: payload.order ?? '',
      })
      navigate('station')
      void refreshAllListsRef.current?.({ silent: true, preserveCount: true })
      void refreshRuntimeInfoRef.current?.()
    })

    // T33: Timed-out stop_recording finished saving in background without disturbing active clip.
    subscribe('recording-finalize-late', (event) => {
      const payload = event.payload && typeof event.payload === 'object' ? event.payload : {}
      const reasonText = payload.reason ? describeAutoStopReason(payload.reason) : ''
      controller.handleLateFinalize({
        reasonText,
        video: payload.video ?? null,
        error: payload.error ?? '',
      })
      void refreshAllListsRef.current?.({ silent: true, preserveCount: true })
      void refreshRuntimeInfoRef.current?.()
    })

    subscribe('recording-warning', (event) => {
      if (typeof event.payload === 'string' && event.payload) {
        setError(event.payload)
      }
    })

    subscribe('videos-imported', () => {
      void refreshAllListsRef.current?.({ silent: true, preserveCount: true })
      void refreshRuntimeInfoRef.current?.()
    })

    subscribe('videos-changed', () => {
      void refreshAllListsRef.current?.({ silent: true, preserveCount: true })
      void refreshRuntimeInfoRef.current?.()
    })

    subscribe('update-progress', (event) => {
      if (event.payload && typeof event.payload === 'object') {
        setUpdateProgress(event.payload)
      }
    })

    // A panic in a backend thread, or a hang that just recovered: offer a report.
    subscribe('app-incident', (event) => {
      if (event.payload && typeof event.payload === 'object') {
        setPendingIncidents((prev) => mergeIncidents(prev, [event.payload]))
        setIncidentBannerDismissed(false)
      }
    })

    return () => {
      cancelled = true
      unlisteners.forEach((fn) => fn())
    }
  }, [])

  useEffect(() => {
    if (!runtimeLoaded) return undefined
    if (controller.getState().phase === 'recording') {
      // Reloaded while backend is still recording: keep active camera & recording intact.
      return undefined
    }
    let cancelled = false
    const attemptId = ++cameraAttemptSeqRef.current
    reconnectingRef.current = true
    setReconnecting(true)

    const task = cameraQueueRef.current
      .then(async () => {
        if (cancelled || controller.getState().phase === 'recording') return
        let startedGen = null
        setReady(false)
        setError('')

        try {
          const preset = RESOLUTIONS.find((item) => item.id === resolutionId) ?? RESOLUTIONS[1]

          if (cameraSource === 'cctv') {
            if (!cctvUrl) {
              setError('ยังไม่ได้ตั้งค่า URL ของกล้อง CCTV — ไปที่ ตั้งค่า → กล้อง แล้วกด บันทึกและเชื่อมต่อ')
              return
            }
            const actual = await startNativeCamera({
              deviceId: '',
              width: preset.width,
              height: preset.height,
              fps,
              sourceType: 'cctv',
              cctvUrl,
            })
            startedGen = actual.cameraGen ?? null
            if (cancelled) {
              void stopNativeCamera(startedGen).catch(() => {})
              return
            }
            setActualVideo({
              width: actual.width,
              height: actual.height,
              frameRate: actual.fps,
            })
            setCameraFocus(actual.focus ?? null)
            setCameraDisconnected(false)
            reconnectAttemptsRef.current = 0
            setReady(true)
            return
          }

          const list = await listNativeCameras()
          if (cancelled) return
          setDevices(list.map((d) => ({ deviceId: d.id, label: d.label })))

          const actual = await startNativeCamera({
            deviceId,
            width: preset.width,
            height: preset.height,
            fps,
            sourceType: 'usb',
            cctvUrl: '',
          })
          startedGen = actual.cameraGen ?? null
          if (cancelled) {
            void stopNativeCamera(startedGen).catch(() => {})
            return
          }
          setActualVideo({
            width: actual.width,
            height: actual.height,
            frameRate: actual.fps,
            label: actual.deviceLabel || '',
          })
          setCameraFocus(actual.focus ?? null)
          if (actual.deviceFallback) {
            setScanNotice(
              `ไม่พบกล้องที่เลือกไว้ จึงใช้ "${actual.deviceLabel || 'กล้องตัวแรก'}" แทน — กรุณาตรวจสอบมุมกล้องหรือเลือกกล้องใหม่ใน ตั้งค่า → กล้อง`,
            )
          } else if (actual.formatFallback) {
            setScanNotice(
              `กล้องไม่รองรับความละเอียด/FPS ที่เลือก จึงปรับเป็น ${actual.width}×${actual.height} ${Math.round(actual.fps)} fps อัตโนมัติ`,
            )
          }
          setCameraDisconnected(false)
          reconnectAttemptsRef.current = 0
          setReady(true)
        } catch (err) {
          if (!cancelled) {
            setCameraFocus(null)
            setError(`เปิดกล้องไม่ได้: ${err.message}`)
          }
        }
      })
      .finally(() => {
        if (attemptId === cameraAttemptSeqRef.current) {
          reconnectingRef.current = false
          setReconnecting(false)
        }
      })

    cameraQueueRef.current = task.catch(() => {})
    return () => {
      cancelled = true
      if (controller.getState().phase === 'idle') {
        cameraQueueRef.current = cameraQueueRef.current
          .then(() => stopNativeCamera(null).catch(() => {}))
          .catch(() => {})
      }
    }
  }, [runtimeLoaded, cameraSource, cctvUrl, deviceId, restartToken, resolutionId, fps])

  useEffect(() => {
    if (view !== 'settings' || !runtimeLoaded || cameraSource !== 'usb' || !ready) return undefined
    let cancelled = false
    getCameraFocus()
      .then((focus) => {
        if (!cancelled) setCameraFocus(focus ?? null)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [view, runtimeLoaded, cameraSource, ready])

  // T28 (S91): Never schedule a reconnect timer while an attempt is still in flight;
  // schedule the next retry only after the current attempt finishes and fails.
  useEffect(() => {
    if (!cameraDisconnected || busyRecording || ready || reconnecting || reconnectingRef.current) {
      return undefined
    }
    if (reconnectAttemptsRef.current >= 6) return undefined
    const timer = setTimeout(() => {
      if (reconnectingRef.current) return
      reconnectAttemptsRef.current += 1
      setRestartToken((v) => v + 1)
    }, 5000)
    return () => clearTimeout(timer)
  }, [cameraDisconnected, busyRecording, ready, reconnecting, restartToken])

  useEffect(() => {
    if (!recording) {
      if (scanState.phase === 'idle') {
        setElapsed(0)
      }
      return undefined
    }

    setElapsed(Date.now() - scanState.startedAt)
    const timer = setInterval(() => {
      setElapsed(Date.now() - scanState.startedAt)
    }, 500)

    return () => clearInterval(timer)
  }, [recording, scanState.phase, scanState.startedAt])

  function selectVideo(video) {
    selectedVideoRef.current = video
    setSelectedVideo(video)
    if (video) setHistoryNotice('')
  }

  function applySelectedReconciliation(
    historyRes,
    recentRes = null,
    { forceMissingFile = '', missingVideo = null } = {},
  ) {
    if (!historyRes) return
    const prevSelected = selectedVideoRef.current
    const reconciled = reconcileSelectedVideo(prevSelected, historyRes.items, {
      hasMore: historyRes.hasMore,
      filtersActive: historyRes.filtersActive,
      prevItems: historyRes.prevItems,
      recent: recentRes ? recentRes.items : null,
      prevRecent: recentRes ? recentRes.prevRecent : [],
      recentLimit: RECENT_LIMIT,
      forceMissingFile,
    })
    if (reconciled.selected !== prevSelected) {
      selectedVideoRef.current = reconciled.selected
      setSelectedVideo(reconciled.selected)
    }
    if (reconciled.removed) {
      setHistoryNotice(formatClipMissingNotice(missingVideo ?? prevSelected))
    }
  }

  async function refreshHistory(
    query = '',
    from = '',
    to = '',
    cursor = null,
    append = false,
    {
      silent = false,
      limit = null,
      forceMissingFile = '',
      reconcileSelection = true,
    } = {},
  ) {
    const seq = ++historyRequestSeqRef.current
    const requestedLimit = append
      ? HISTORY_PAGE_SIZE
      : (limit ?? HISTORY_PAGE_SIZE)
    if (!silent) {
      setHistoryLoading(true)
      setHistoryError('')
    }
    try {
      const data = await listVideos({
        order: query,
        dateFrom: from || null,
        dateTo: to || null,
        limit: requestedLimit,
        offset: 0,
        beforeCreatedAt: append && cursor ? cursor.created_at : null,
        beforeId: append && cursor ? cursor.id : null,
      })
      if (seq !== historyRequestSeqRef.current) return null
      const items = data.items ?? []
      const hasMore = computeHasMore(data, requestedLimit)
      const filterKey = `${query}|${from}|${to}`
      const sameFilter = !append && lastAppliedFilterKeyRef.current === filterKey
      const prevItems = sameFilter ? historyRef.current : []
      lastAppliedFilterKeyRef.current = filterKey

      const nextHistory = append
        ? (() => {
            const seen = new Set(historyRef.current.map((item) => item.file))
            return [...historyRef.current, ...items.filter((item) => !seen.has(item.file))]
          })()
        : items

      historyRef.current = nextHistory
      loadedCountRef.current = nextHistory.length
      setHistory(nextHistory)
      setHistoryHasMore(hasMore)
      setHistoryError('')

      const result = {
        items: nextHistory,
        hasMore,
        prevItems,
        filtersActive: Boolean(query || from || to),
      }
      if (!append && reconcileSelection) {
        applySelectedReconciliation(result, null, { forceMissingFile })
      }
      return result
    } catch (err) {
      if (seq === historyRequestSeqRef.current && !silent) {
        setHistoryError(err.message)
      }
      return null
    } finally {
      if (seq === historyRequestSeqRef.current && !silent) {
        setHistoryLoading(false)
      }
    }
  }

  async function refreshRecent({ forceMissingFile = '' } = {}) {
    const seq = ++recentRequestSeqRef.current
    const prevRecent = recentRef.current
    try {
      const data = await listVideos({ order: '', limit: RECENT_LIMIT, offset: 0 })
      if (seq !== recentRequestSeqRef.current) return null
      const items = data.items ?? []
      recentRef.current = items
      setRecent(items)

      const currentLast = controller.getState().lastVideo
      if (currentLast) {
        const nextLast = reconcileLastVideo(currentLast, items, {
          recentLimit: RECENT_LIMIT,
          forceMissingFile,
        })
        if (nextLast !== currentLast) {
          controller.setLastVideo(nextLast)
        }
      }
      return { items, prevRecent }
    } catch {
      // The history view reports list errors; the recent list just keeps its last state.
      return null
    }
  }

  async function refreshCalendar() {
    const seq = ++calendarRequestSeqRef.current
    try {
      const cal = await listVideoDates()
      if (seq !== calendarRequestSeqRef.current) return
      setVideoCalendar({
        months: Array.isArray(cal?.months) ? cal.months : [],
        days: Array.isArray(cal?.days) ? cal.days : [],
      })
    } catch {
      // Non-fatal; calendar stays with its last known summary.
    }
  }

  async function refreshAllLists({
    silent = false,
    preserveCount = false,
    forceMissingFile = '',
    missingVideo = null,
  } = {}) {
    if (silent && refreshInFlightCountRef.current > 0) {
      pendingRefreshRef.current = true
      return
    }
    refreshInFlightCountRef.current += 1
    lastAutoRefreshAtRef.current = Date.now()
    const limit = preserveCount
      ? computeRefreshLimit(
          loadedCountRef.current,
          HISTORY_PAGE_SIZE,
          Math.max(HISTORY_MAX_LIMIT, loadedCountRef.current),
        )
      : HISTORY_PAGE_SIZE
    try {
      const [historyRes, recentRes] = await Promise.all([
        refreshHistory(searchRef.current, dateFromRef.current, dateToRef.current, null, false, {
          silent,
          limit,
          reconcileSelection: false,
        }),
        refreshRecent({ forceMissingFile }),
        refreshCalendar(),
      ])
      applySelectedReconciliation(historyRes, recentRes, { forceMissingFile, missingVideo })
    } finally {
      refreshInFlightCountRef.current = Math.max(0, refreshInFlightCountRef.current - 1)
      if (refreshInFlightCountRef.current === 0 && pendingRefreshRef.current) {
        pendingRefreshRef.current = false
        void refreshAllListsRef.current?.({ silent: true, preserveCount: true })
      }
    }
  }

  async function applyFilterRefresh(nextSearch, nextFrom, nextTo) {
    searchRef.current = nextSearch
    dateFromRef.current = nextFrom
    dateToRef.current = nextTo
    setHistoryNotice('')
    const [historyRes, recentRes] = await Promise.all([
      refreshHistory(nextSearch, nextFrom, nextTo, null, false, {
        reconcileSelection: false,
      }),
      refreshRecent(),
      refreshCalendar(),
    ])
    applySelectedReconciliation(historyRes, recentRes)
  }

  refreshAllListsRef.current = refreshAllLists
  refreshRecentRef.current = refreshRecent
  refreshRuntimeInfoRef.current = refreshRuntimeInfo

  useEffect(() => {
    void refreshAllLists()
  }, [])

  function handleOpenedExternal() {
    externalOpenedRef.current = true
  }

  function handleClipMissing(video) {
    if (!video?.file) return
    if (selectedVideoRef.current?.file === video.file) {
      selectedVideoRef.current = null
      setSelectedVideo(null)
    }
    const last = controller.getState().lastVideo
    if (last && last.file === video.file) {
      controller.setLastVideo(null)
    }
    setHistoryNotice(formatClipMissingNotice(video))
    void refreshAllLists({
      silent: true,
      preserveCount: true,
      forceMissingFile: video.file,
      missingVideo: video,
    })
  }

  async function handlePlaybackError(video) {
    if (!video?.file) return 'present'
    try {
      const probe = buildClipPresenceQuery(video)
      const data = await listVideos(probe)
      if (isClipMissingFromProbe(video, data, probe.limit)) {
        handleClipMissing(video)
        return 'missing'
      }
      return 'present'
    } catch {
      return 'present'
    }
  }

  async function handleTogglePin(video) {
    const nextPinned = !video.pinned
    await togglePinVideo(video.id, nextPinned)
    const patch = (item) => (item.id === video.id ? { ...item, pinned: nextPinned } : item)
    setHistory((prev) => {
      const next = prev.map(patch)
      historyRef.current = next
      return next
    })
    setRecent((prev) => {
      const next = prev.map(patch)
      recentRef.current = next
      return next
    })
    setSelectedVideo((prev) => {
      const next = prev && prev.id === video.id ? { ...prev, pinned: nextPinned } : prev
      selectedVideoRef.current = next
      return next
    })
    const last = controller.getState().lastVideo
    if (last && last.id === video.id) controller.setLastVideo({ ...last, pinned: nextPinned })
  }

  function openVideo(video) {
    selectVideo(video)
    navigate('history')
  }

  async function handleSaveWorkUrl(value) {
    const next = await persistWorkUrl(value)
    setRuntimeInfo(next)
    const saved = next.workUrl || ''
    setWorkUrl(saved)
    clearWorkUrl()
    return saved
  }

  async function handleSaveWorkSiteSettings(payload) {
    const next = await persistWorkSiteSettings(payload)
    setRuntimeInfo(next)
    const saved = next.workUrl || ''
    setWorkUrl(saved)
    clearWorkUrl()
    return next
  }

  function stopRecording() {
    void controller.stopRecordingNow().finally(() => focusScanInput())
  }

  function cancelQueuedOrder() {
    controller.cancelQueuedOrder()
    focusScanInput()
  }

  async function handleCheckForUpdate({ silent = false } = {}) {
    if (!silent) {
      setUpdateChecking(true)
      setUpdateMessage(null)
      setUpdateCheckedManually(true)
    }
    try {
      const info = await checkForUpdate()
      setUpdateInfo(info)
    } catch (err) {
      if (!silent) {
        setUpdateMessage({ tone: 'error', text: err.message })
      }
    } finally {
      if (!silent) {
        setUpdateChecking(false)
      }
    }
  }

  async function handleInstallUpdate() {
    const { inAppUpdateEnabled } = normalizeUpdateCapabilities(updateInfo, runtimeInfo)
    if (!inAppUpdateEnabled) {
      setUpdateMessage({ tone: 'warning', text: IN_APP_UPDATE_DISABLED_NOTICE })
      return
    }
    setUpdating(true)
    setUpdateMessage(null)
    setUpdateProgress({ stage: 'checking', downloadedBytes: 0, totalBytes: null, percent: null })
    try {
      const msg = await installUpdate()
      setUpdateMessage({
        tone: 'success',
        text: msg || 'กำลังเปิดตัวติดตั้งอัปเดตและรีสตาร์ทโปรแกรม...',
      })
    } catch (err) {
      setUpdateMessage({ tone: 'error', text: err.message })
      setUpdating(false)
      setUpdateProgress(null)
    }
  }

  useEffect(() => {
    if (!isTauriRuntime()) return undefined
    const timer = setTimeout(() => {
      void handleCheckForUpdate({ silent: true })
    }, 3000)
    return () => clearTimeout(timer)
  }, [])

  function submitScan({ capsLockOn = false } = {}) {
    const raw = manualCode.trim()
    setManualCode('')
    if (raw) {
      const normalized = normalizeScannedCode(raw, { capsLockOn })
      if (normalized.rejected) {
        setScanNotice(normalized.warning)
      } else if (normalized.code) {
        void controller.submitScan(normalized.code, { notice: normalized.warning })
      } else if (normalized.warning) {
        setScanNotice(normalized.warning)
      }
    }
    focusScanInput()
  }

  const elapsedText = formatElapsed(elapsed)
  const banner = getScanBannerState({
    phase: scanState.phase,
    activeOrder,
    queuedOrder: scanState.queuedOrder,
  })

  const cameraState = recording
    ? 'recording'
    : starting || saving
      ? 'busy'
      : ready
        ? 'ready'
        : error
          ? 'error'
          : 'waiting'
  let statusText = getCameraStatusText({ ready, phase: scanState.phase, activeOrder })
  if (cameraState === 'error') statusText = 'กล้องไม่พร้อม'
  if (recording) statusText = `${statusText} · ${elapsedText}`

  const workSites = Array.isArray(runtimeInfo?.workSites) ? runtimeInfo.workSites : []
  const restrictWorkHosts = Boolean(runtimeInfo?.restrictWorkHosts)
  const allowedWorkHosts = Array.isArray(runtimeInfo?.allowedWorkHosts)
    ? runtimeInfo.allowedWorkHosts
    : [EFLOW_HOST]

  const isLowDisk =
    typeof runtimeInfo?.diskFreeBytes === 'number' &&
    runtimeInfo.diskFreeBytes < LOW_DISK_WARNING_BYTES

  const previewProps = {
    previewUrl: runtimeInfo?.previewUrl || '',
    ready,
    error,
    // Reconnecting a CCTV source without a saved URL would only fail again.
    onReconnect: !busyRecording && !(cameraSource === 'cctv' && !cctvUrl)
      ? () => {
          reconnectAttemptsRef.current = 0
          setRestartToken((v) => v + 1)
        }
      : null,
    reconnecting,
    formatLabel: formatVideoFormat(actualVideo),
  }

  const cameraSettings = {
    cameraSource,
    cctvUrl,
    devices,
    deviceId,
    onDeviceChange: setDeviceId,
    resolutionId,
    onResolutionChange: setResolutionId,
    fps,
    onFpsChange: setFps,
    resolutions: RESOLUTIONS,
    fpsOptions: FPS_OPTIONS,
    actualVideo,
    cameraFocus,
    onCameraFocusChange: (nextFocus) => {
      setCameraFocus(nextFocus ?? null)
      setRuntimeInfo((prev) =>
        prev && nextFocus && nextFocus.supported
          ? {
              ...prev,
              cameraFocusMode: nextFocus.mode === 'manual' ? 'manual' : 'auto',
              cameraFocusValue:
                typeof nextFocus.value === 'number' ? nextFocus.value : prev.cameraFocusValue,
            }
          : prev,
      )
    },
    onRestartCamera: () => {
      reconnectAttemptsRef.current = 0
      setRestartToken((value) => value + 1)
    },
    onSourceApplied: ({ source, url, restart = false }) => {
      setCameraSourceState(source)
      if (source === 'cctv') setCctvUrl(url ?? '')
      if (restart) setRestartToken((value) => value + 1)
    },
  }

  reportContextRef.current = () => {
    const device = devices.find((item) => item.deviceId === deviceId)
    return buildReportContext({
      view,
      phase: scanState.phase,
      cameraState,
      cameraStatus: statusText,
      cameraSource,
      cameraDevice: cameraSource === 'usb' ? device?.label || deviceId : '',
      camerasFound: cameraSource === 'usb' ? devices.length : '',
      requested: `${resolutionId} @ ${fps} fps`,
      actualVideo: formatVideoFormat(actualVideo),
      cameraDisconnected,
      station,
      operator,
      activeOrder,
      queuedOrder: scanState.queuedOrder,
      lastError: error,
      lastNotice: scanNotice,
      updateAvailable: updateInfo?.updateAvailable ? updateInfo.latestVersion : '',
      userAgent: typeof navigator !== 'undefined' ? navigator.userAgent : '',
      screen:
        typeof window !== 'undefined'
          ? `${window.innerWidth}x${window.innerHeight} @${window.devicePixelRatio || 1}x`
          : '',
    })
  }

  const incidentBannerVisible = waitingIncidents.length > 0 && !incidentBannerDismissed
  const showGlobalBars = Boolean(
    (view !== 'station' && (busyRecording || error)) ||
      runtimeInfo?.configLoadDegraded ||
      (!runtimeLoaded && runtimeLoadError) ||
      incidentBannerVisible,
  )

  return (
    <div className="app-shell">
      <NavRail
        view={view}
        onNavigate={(next) => navigate(next)}
        recording={busyRecording}
        reportBadgeCount={waitingIncidents.length}
        resolvedTheme={theme.resolved}
        onToggleTheme={() => theme.setPreference(toggledThemePreference(theme.resolved))}
        onOpenReport={() => openManualReport()}
      />

      <main className="app-content">
        {showGlobalBars && (
          <div className="global-bars">
            {view !== 'station' && busyRecording && (
              <div className={`recording-bar${saving || starting ? ' is-busy' : ''}`} role="status">
                <span className="rec-dot" aria-hidden="true" />
                <span className="recording-bar-text">
                  {saving
                    ? `กำลังบันทึกไฟล์ ${activeOrder}...`
                    : starting
                      ? `กำลังเริ่มบันทึก ${activeOrder}...`
                      : `กำลังบันทึก ${activeOrder}`}
                </span>
                {recording && <span className="recording-bar-timer">{elapsedText}</span>}
                <div className="toolbar-group">
                  <button type="button" className="btn btn-sm" onClick={() => navigate('station')}>
                    <Icon name="camera" size={14} />
                    ไปหน้าสถานี
                  </button>
                  {recording && (
                    <button type="button" className="btn btn-danger btn-sm" onClick={stopRecording}>
                      <Icon name="stop" size={12} />
                      จบคลิป
                    </button>
                  )}
                </div>
              </div>
            )}
            {view !== 'station' && error && (
              <InfoBar tone="error" onDismiss={() => setError('')}>
                {error}
              </InfoBar>
            )}
            {!runtimeLoaded && runtimeLoadError && (
              <InfoBar
                tone="warning"
                title="กำลังโหลดการตั้งค่าระบบ..."
                action={
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => {
                      if (runtimeRetryTimerRef.current) {
                        clearTimeout(runtimeRetryTimerRef.current)
                        runtimeRetryTimerRef.current = null
                      }
                      void refreshRuntimeInfo({ retryOnStartupFailure: true })
                    }}
                  >
                    ลองใหม่ทันที
                  </button>
                }
              >
                {`ไม่สามารถโหลดข้อมูลระบบเริ่มต้น (${runtimeLoadError}) — กำลังลองใหม่และยังไม่เปิดกล้องเพื่อป้องกันเลือกกล้องผิด`}
              </InfoBar>
            )}
            {runtimeInfo?.configLoadDegraded && (
              <InfoBar
                tone="warning"
                title="อ่านไฟล์ config.json ไม่สำเร็จ — อยู่ในโหมดป้องกันการเขียนทับ"
                action={
                  view !== 'settings' ? (
                    <button type="button" className="btn btn-sm" onClick={() => navigate('settings')}>
                      ไปหน้าตั้งค่า
                    </button>
                  ) : null
                }
              >
                {runtimeInfo.configLoadError ||
                  'โปรแกรมใช้ค่าเริ่มต้นชั่วคราวและระงับการบันทึกคลิปเพื่อป้องกันข้อมูลผิดพลาด กรุณาตรวจสอบไฟล์ config.json แล้วเปิดโปรแกรมใหม่'}
              </InfoBar>
            )}
            {incidentBannerVisible && (
              <InfoBar
                tone={describeReportKind(primaryIncidentKind(waitingIncidents)).tone}
                title={`ตรวจพบเหตุการณ์ผิดปกติ (${waitingIncidents.length} รายการ)`}
                onDismiss={() => setIncidentBannerDismissed(true)}
                action={
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => openManualReport(waitingIncidents)}
                  >
                    <Icon name="bug" size={14} />
                    ตรวจสอบ / รายงาน
                  </button>
                }
              >
                {waitingIncidents[0]?.summary || 'มีบันทึกข้อผิดพลาดรอการรายงาน — กดปุ่มเพื่อดูรายละเอียดและส่งรายงาน'}
              </InfoBar>
            )}
          </div>
        )}

        <div className="view station-view" hidden={view !== 'station'}>
          <BrowserPanel
            url={workUrl}
            workSites={workSites}
            restrictHosts={restrictWorkHosts}
            allowedHosts={allowedWorkHosts}
            hidden={licenseOpen || reportDialog.open || view !== 'station'}
            onSelectSite={handleSaveWorkUrl}
            onOpenSettings={() => navigate('settings', 'worksite')}
          />
          <CapturePanel
            preview={{
              ...previewProps,
              previewUrl: view === 'station' ? previewProps.previewUrl : '',
            }}
            phase={scanState.phase}
            ready={ready}
            queuedOrder={scanState.queuedOrder}
            banner={banner}
            elapsedText={elapsedText}
            maxRecordingText={formatMaxRecording(runtimeInfo?.maxRecordingMinutes)}
            scanValue={manualCode}
            onScanChange={setManualCode}
            onScanSubmit={submitScan}
            scanInputRef={scanInputRef}
            onStop={stopRecording}
            onCancelQueued={cancelQueuedOrder}
            notice={scanNotice}
            onDismissNotice={() => {
              setScanNotice('')
              focusScanInput()
            }}
            error={error}
            onDismissError={() => {
              setError('')
              focusScanInput()
            }}
            lowDiskText={
              isLowDisk
                ? `พื้นที่ดิสก์เหลือน้อย (${formatFreeSpace(runtimeInfo.diskFreeBytes)}) — กรุณาเคลียร์พื้นที่ก่อนอัดคลิปเพิ่ม`
                : ''
            }
            operator={operator}
            station={station}
            onEditOperator={() => navigate('settings', 'operator')}
            recent={recent}
            lastVideoFile={lastVideo?.file || ''}
            onOpenVideo={openVideo}
            onShowAll={() => navigate('history')}
          />
        </div>

        {view === 'history' && (
          <div className="view">
            <HistoryView
              history={history}
              hasMore={historyHasMore}
              loading={historyLoading}
              error={historyError}
              notice={historyNotice}
              onDismissNotice={() => setHistoryNotice('')}
              search={search}
              onSearchChange={setSearch}
              dateFrom={dateFrom}
              onDateFromChange={setDateFrom}
              dateTo={dateTo}
              onDateToChange={setDateTo}
              onSelectDateRange={(from, to) => {
                setDateFrom(from)
                setDateTo(to)
                void applyFilterRefresh(search, from, to)
              }}
              videoCalendar={videoCalendar}
              onSearch={() => void applyFilterRefresh(search, dateFrom, dateTo)}
              onReset={() => {
                setSearch('')
                setDateFrom('')
                setDateTo('')
                void applyFilterRefresh('', '', '')
              }}
              onRefresh={() => {
                setHistoryNotice('')
                void refreshAllLists({ silent: false, preserveCount: true })
              }}
              onLoadMore={() =>
                void refreshHistory(search, dateFrom, dateTo, history[history.length - 1] ?? null, true)
              }
              selected={selectedVideo}
              onSelect={selectVideo}
              onTogglePin={handleTogglePin}
              onClipMissing={handleClipMissing}
              onPlaybackError={handlePlaybackError}
              onOpenedExternal={handleOpenedExternal}
              retentionDays={runtimeInfo?.retentionDays}
            />
          </div>
        )}

        {view === 'settings' && (
          <div className="view">
            <SettingsView
              focusSection={settingsFocus}
              themePreference={theme.preference}
              onThemeChange={theme.setPreference}
              operator={operator}
              onOperatorChange={setOperator}
              station={station}
              onStationChange={setStation}
              recording={recording}
              saving={saving}
              busyRecording={busyRecording}
              camera={cameraSettings}
              preview={previewProps}
              runtimeInfo={runtimeInfo}
              onRuntimeInfo={setRuntimeInfo}
              workUrl={workUrl}
              workSites={workSites}
              restrictWorkHosts={restrictWorkHosts}
              allowedWorkHosts={allowedWorkHosts}
              onSaveWorkSiteSettings={handleSaveWorkSiteSettings}
              onSelectWorkUrl={handleSaveWorkUrl}
              onVideoDirChanged={() => refreshAllLists({ silent: false, preserveCount: false })}
              onOpenedExternal={handleOpenedExternal}
              onOpenLicense={() => setLicenseOpen(true)}
              onOpenReport={() => openManualReport()}
              updateInfo={updateInfo}
              updateChecking={updateChecking}
              updating={updating}
              updateProgress={updateProgress}
              updateMessage={updateMessage}
              updateCheckedManually={updateCheckedManually}
              onCheckForUpdate={() => void handleCheckForUpdate({ silent: false })}
              onInstallUpdate={() => void handleInstallUpdate()}
            />
          </div>
        )}
      </main>

      <StatusBar
        cameraState={cameraState}
        statusText={statusText}
        cameraSource={cameraSource}
        actualVideo={ready ? actualVideo : null}
        station={station}
        operator={operator}
        diskFreeBytes={runtimeInfo?.diskFreeBytes}
        resolutionId={resolutionId}
        fps={fps}
        videoQuality={runtimeInfo?.videoQuality || 'balanced'}
        lowDisk={isLowDisk}
        appVersion={runtimeInfo?.appVersion || ''}
        updateInfo={updateInfo}
        onOpenUpdates={() => navigate('settings', 'about')}
        onOpenLicense={() => setLicenseOpen(true)}
      />

      <LicenseModal open={licenseOpen} onClose={() => setLicenseOpen(false)} />
      <ReportIssueDialog
        open={reportDialog.open}
        kind={reportDialog.kind}
        incidents={reportDialog.incidents}
        auto={reportDialog.auto}
        hasToken={Boolean(runtimeInfo?.hasIssueToken)}
        hasRelay={Boolean(runtimeInfo?.hasIssueRelay)}
        canSubmitDirectly={
          typeof runtimeInfo?.canSubmitDirectly === 'boolean'
            ? runtimeInfo.canSubmitDirectly
            : Boolean(runtimeInfo?.hasIssueToken || runtimeInfo?.hasIssueRelay)
        }
        issueEndpoint={runtimeInfo?.issueEndpoint || ''}
        repo={runtimeInfo?.issueRepo || ''}
        redact={runtimeInfo?.issueRedact !== false}
        activeOrder={activeOrder}
        queuedOrder={scanState.queuedOrder}
        getContext={() => reportContextRef.current()}
        onClose={closeReportDialog}
      />
    </div>
  )
}

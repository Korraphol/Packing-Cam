import { listen } from '@tauri-apps/api/event'
import { useEffect, useRef, useState } from 'react'
import AppMaintenanceSettings from './components/AppMaintenanceSettings.jsx'
import BrowserPanel from './components/BrowserPanel.jsx'
import CameraPreview from './components/CameraPreview.jsx'
import LicenseModal from './components/LicenseModal.jsx'
import WorkSiteSettings from './components/WorkSiteSettings.jsx'
import {
  exportVideoAs,
  getRuntimeInfo,
  launchUninstaller,
  listNativeCameras,
  listVideos,
  openNativeVideoDir,
  openVideoInExplorer,
  pickNativeVideoDir,
  setCameraSource as persistCameraSource,
  setVideoDir,
  setWorkUrl as persistWorkUrl,
  startNativeCamera,
  startNativeRecording,
  stopNativeCamera,
  stopNativeRecording,
  togglePinVideo,
  verifyVideoIntegrity,
} from './lib/api.js'
import { validateCctvUrl } from './lib/cctvUrl.js'
import { isTauriRuntime } from './lib/tauri.js'
import { EFLOW_HOST, clearWorkUrl, loadWorkUrl } from './lib/workUrl.js'

const SETTINGS_STORAGE_KEY = 'packing-cam.settings'
const HISTORY_PAGE_SIZE = 30
const LOW_DISK_WARNING_BYTES = 2 * 1024 * 1024 * 1024

const RESOLUTIONS = [
  { id: '720p', label: '720p', width: 1280, height: 720 },
  { id: '1080p', label: '1080p', width: 1920, height: 1080 },
  { id: '1440p', label: '1440p', width: 2560, height: 1440 },
  { id: '4k', label: '4K', width: 3840, height: 2160 },
]

const FPS_OPTIONS = [15, 24, 30, 60]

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

function formatElapsed(ms) {
  const total = Math.max(0, Math.floor(ms / 1000))
  const minutes = String(Math.floor(total / 60)).padStart(2, '0')
  const seconds = String(total % 60).padStart(2, '0')
  return `${minutes}:${seconds}`
}

function formatDate(value) {
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return '-'
  return date.toLocaleString('th-TH', { dateStyle: 'short', timeStyle: 'short' })
}

function formatFreeSpace(bytes) {
  if (typeof bytes !== 'number' || !Number.isFinite(bytes)) return ''
  const gb = bytes / (1024 * 1024 * 1024)
  return `${gb.toFixed(1)} GB`
}

export default function App() {
  const recordingRef = useRef(false)
  const activeOrderRef = useRef('')
  const startedAtRef = useRef(0)
  const processingRef = useRef(false)
  const handleScanRef = useRef(null)

  const [runtimeInfo, setRuntimeInfo] = useState(null)
  const [runtimeLoaded, setRuntimeLoaded] = useState(false)
  const [cameraSource, setCameraSourceState] = useState('usb')
  const [cctvUrl, setCctvUrl] = useState('')
  const [cctvUrlInput, setCctvUrlInput] = useState('')
  const [cctvUsernameInput, setCctvUsernameInput] = useState('')
  const [cctvPasswordInput, setCctvPasswordInput] = useState('')
  const [cctvHasPassword, setCctvHasPassword] = useState(false)
  const [cameraSourceMessage, setCameraSourceMessage] = useState('')
  const [cameraSourceError, setCameraSourceError] = useState(false)
  const [videoDirInput, setVideoDirInput] = useState('')
  const [videoDirMessage, setVideoDirMessage] = useState('')
  const [videoDirError, setVideoDirError] = useState(false)
  const [licenseOpen, setLicenseOpen] = useState(false)
  const [initialSettings] = useState(() => loadSettings())
  const [ready, setReady] = useState(false)
  const [error, setError] = useState('')
  const [scanNotice, setScanNotice] = useState('')
  const [recording, setRecording] = useState(false)
  const [saving, setSaving] = useState(false)
  const [activeOrder, setActiveOrder] = useState('')
  const [elapsed, setElapsed] = useState(0)
  const [lastVideo, setLastVideo] = useState(null)
  const [verifyResult, setVerifyResult] = useState(null)
  const [verifying, setVerifying] = useState(false)
  const [exportMessage, setExportMessage] = useState('')
  const [devices, setDevices] = useState([])
  const [deviceId, setDeviceId] = useState(initialSettings.deviceId)
  const [restartToken, setRestartToken] = useState(0)
  const [manualCode, setManualCode] = useState('')
  const [operator, setOperator] = useState(initialSettings.operator)
  const [station, setStation] = useState(initialSettings.station)
  const [resolutionId, setResolutionId] = useState(initialSettings.resolutionId)
  const [fps, setFps] = useState(initialSettings.fps)
  const [activeTab, setActiveTab] = useState('capture')
  const [workUrl, setWorkUrl] = useState('')
  const [actualVideo, setActualVideo] = useState(null)
  const [search, setSearch] = useState('')
  const [history, setHistory] = useState([])
  const [historyHasMore, setHistoryHasMore] = useState(false)
  const [historyLoading, setHistoryLoading] = useState(false)
  const [historyError, setHistoryError] = useState('')

  useEffect(() => {
    saveSettings({ deviceId, operator, station, resolutionId, fps })
  }, [deviceId, operator, station, resolutionId, fps])

  async function refreshRuntimeInfo() {
    try {
      const info = await getRuntimeInfo()
      setRuntimeInfo(info)
      setVideoDirInput(info.videoDir || '')
      setCameraSourceState(info.cameraSource === 'cctv' ? 'cctv' : 'usb')
      setCctvUrl(info.cctvUrl || '')
      setCctvUrlInput(info.cctvUrl || '')
      setCctvUsernameInput(info.cctvUsername || '')
      setCctvHasPassword(Boolean(info.cctvHasPassword))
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
    } catch {
      // Runtime info will be retried when needed.
    } finally {
      setRuntimeLoaded(true)
    }
  }

  useEffect(() => {
    void refreshRuntimeInfo()
  }, [])

  useEffect(() => {
    if (!isTauriRuntime()) return undefined
    let unlistenClose = null
    let unlistenDisconnect = null
    let cancelled = false

    listen('recording-close-blocked', () => {
      setError('กรุณาจบคลิปที่กำลังอัดอยู่ก่อนปิดโปรแกรม เพื่อป้องกันไฟล์เสียหาย')
      setActiveTab('capture')
    })
      .then((fn) => {
        if (cancelled) {
          fn()
        } else {
          unlistenClose = fn
        }
      })
      .catch(() => {})

    listen('camera-disconnected', (event) => {
      setReady(false)
      setError(
        typeof event.payload === 'string' && event.payload
          ? event.payload
          : 'สัญญาณกล้อง CCTV ขาดการเชื่อมต่อ กรุณากดเชื่อมต่อใหม่',
      )
    })
      .then((fn) => {
        if (cancelled) {
          fn()
        } else {
          unlistenDisconnect = fn
        }
      })
      .catch(() => {})

    return () => {
      cancelled = true
      if (unlistenClose) unlistenClose()
      if (unlistenDisconnect) unlistenDisconnect()
    }
  }, [])

  useEffect(() => {
    if (!runtimeLoaded) return undefined
    let cancelled = false

    async function start() {
      setReady(false)
      setError('')

      try {
        const preset = RESOLUTIONS.find((item) => item.id === resolutionId) ?? RESOLUTIONS[1]

        if (cameraSource === 'cctv') {
          if (!cctvUrl) {
            setError('กรุณาใส่ URL ของกล้อง CCTV ในแท็บ ตั้งค่า แล้วกดบันทึกและเชื่อมต่อ')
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
          if (cancelled) {
            void stopNativeCamera().catch(() => {})
            return
          }
          setActualVideo({
            width: actual.width,
            height: actual.height,
            frameRate: actual.fps,
          })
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
        if (cancelled) {
          void stopNativeCamera().catch(() => {})
          return
        }
        setActualVideo({
          width: actual.width,
          height: actual.height,
          frameRate: actual.fps,
        })
        setReady(true)
      } catch (err) {
        if (!cancelled) {
          setError(`เปิดกล้องไม่ได้: ${err.message}`)
        }
      }
    }

    start()
    return () => {
      cancelled = true
      void stopNativeCamera().catch(() => {})
    }
  }, [runtimeLoaded, cameraSource, cctvUrl, deviceId, restartToken, resolutionId, fps])

  useEffect(() => {
    if (!recording) {
      setElapsed(0)
      return
    }

    const timer = setInterval(() => {
      setElapsed(Date.now() - startedAtRef.current)
    }, 500)

    return () => clearInterval(timer)
  }, [recording])

  async function refreshHistory(query = '', offset = 0, append = false) {
    setHistoryLoading(true)
    setHistoryError('')
    try {
      const data = await listVideos(query, HISTORY_PAGE_SIZE, offset)
      const items = data.items ?? []
      setHistory((prev) => (append ? [...prev, ...items] : items))
      setHistoryHasMore(items.length === HISTORY_PAGE_SIZE)
    } catch (err) {
      setHistoryError(err.message)
    } finally {
      setHistoryLoading(false)
    }
  }

  useEffect(() => {
    void refreshHistory('', 0, false)
  }, [])

  function selectVideo(video) {
    setLastVideo(video)
    setVerifyResult(null)
    setExportMessage('')
  }

  async function handleScan(rawValue) {
    const code = String(rawValue ?? '').trim()
    if (!code || processingRef.current) return

    if (recordingRef.current) {
      setScanNotice('')
      processingRef.current = true
      setSaving(true)

      try {
        const data = await stopNativeRecording()
        selectVideo(data)
        await refreshHistory(search, 0, false)
        await refreshRuntimeInfo()
      } catch (err) {
        setError(err.message)
      } finally {
        recordingRef.current = false
        setRecording(false)
        setSaving(false)
        setActiveOrder('')
        activeOrderRef.current = ''
        processingRef.current = false
      }
      return
    }

    if (!ready) {
      setError('กล้องยังไม่พร้อม — รอสักครู่แล้วลองใหม่')
      return
    }

    try {
      await startNativeRecording({
        order: code,
        operator,
        station,
      })
      activeOrderRef.current = code
      startedAtRef.current = Date.now()
      recordingRef.current = true
      setActiveOrder(code)
      setRecording(true)
      setSaving(false)
      setScanNotice('')
      setError('')
    } catch (err) {
      activeOrderRef.current = ''
      recordingRef.current = false
      setError(`เริ่มบันทึกไม่สำเร็จ: ${err.message}`)
    }
  }

  handleScanRef.current = handleScan

  const statusText = !ready
    ? 'กำลังรอกล้อง'
    : recording
      ? `กำลังบันทึก ${activeOrder}`
      : saving
        ? 'กำลังบันทึกไฟล์...'
        : 'กล้องพร้อม'

  const allowedWorkHosts = runtimeInfo?.allowedWorkHosts?.length
    ? runtimeInfo.allowedWorkHosts
    : [EFLOW_HOST]

  const isLowDisk =
    typeof runtimeInfo?.diskFreeBytes === 'number' &&
    runtimeInfo.diskFreeBytes < LOW_DISK_WARNING_BYTES

  async function handleSaveWorkUrl(value) {
    const next = await persistWorkUrl(value)
    setRuntimeInfo(next)
    const saved = next.workUrl || ''
    setWorkUrl(saved)
    clearWorkUrl()
    return saved
  }

  return (
    <main className="app">
      <header className="header">
        <div>
          <p className="eyebrow">PACKING STATION · DESKTOP</p>
          <h1>Packing Cam</h1>
          <p className="muted">สแกนบาร์โค้ด/QR เพื่อเริ่มและจบคลิปแพ็ก</p>
        </div>
      </header>

      <section className="layout">
        <div className="main-column">
          <BrowserPanel url={workUrl} allowedHosts={allowedWorkHosts} />
        </div>

        <div className="side-column">
          <div className="card camera-card">
            <div className="tabbar">
              <button
                type="button"
                className={activeTab === 'capture' ? 'tab active' : 'tab'}
                onClick={() => setActiveTab('capture')}
              >
                กล้อง
              </button>
              <button
                type="button"
                className={activeTab === 'settings' ? 'tab active' : 'tab'}
                onClick={() => setActiveTab('settings')}
              >
                ตั้งค่า
              </button>
            </div>

            <div className="camera-status-row">
              <span className="camera-status-label">สถานะกล้อง</span>
              <span className={`status ${ready ? 'status-ok' : ''}`}>{statusText}</span>
            </div>

            {isLowDisk && (
              <p className="disk-warning">
                พื้นที่ดิสก์คงเหลือต่ำ ({formatFreeSpace(runtimeInfo.diskFreeBytes)}) —
                กรุณาเคลียร์พื้นที่ก่อนอัดคลิปเพิ่ม
              </p>
            )}

            <CameraPreview previewUrl={runtimeInfo?.previewUrl || ''} ready={ready} error={error} />

            {activeTab === 'settings' && (
              <div className="settings-pane">
                {recording && (
                  <div className="settings-recording-banner">
                    <span>
                      กำลังบันทึก {activeOrder} ({formatElapsed(elapsed)})
                    </span>
                    <button
                      type="button"
                      className="danger small"
                      disabled={saving}
                      onClick={() => handleScanRef.current?.(activeOrder)}
                    >
                      จบคลิป
                    </button>
                  </div>
                )}

                <WorkSiteSettings
                  url={workUrl}
                  allowedHosts={allowedWorkHosts}
                  onSave={handleSaveWorkUrl}
                />

                <section className="camera-source-settings">
                  <div className="work-site-head">
                    <h3>แหล่งสัญญาณกล้อง</h3>
                    <span className="work-site-saved">
                      {cameraSource === 'cctv' ? 'CCTV URL' : 'USB / เว็บแคม'}
                    </span>
                  </div>
                  <div className="camera-source-toggle">
                    <button
                      type="button"
                      className={cameraSource === 'usb' ? 'tab active' : 'tab'}
                      disabled={recording || saving}
                      onClick={async () => {
                        setCameraSourceMessage('')
                        setCameraSourceError(false)
                        try {
                          const next = await persistCameraSource('usb', cctvUrlInput, {
                            cctvUsername: cctvUsernameInput,
                          })
                          setRuntimeInfo(next)
                          setCameraSourceState('usb')
                          setCctvHasPassword(Boolean(next.cctvHasPassword))
                          setCameraSourceMessage('เปลี่ยนเป็นกล้อง USB / เว็บแคมแล้ว')
                        } catch (err) {
                          setCameraSourceError(true)
                          setCameraSourceMessage(err.message)
                        }
                      }}
                    >
                      กล้อง USB / เว็บแคม
                    </button>
                    <button
                      type="button"
                      className={cameraSource === 'cctv' ? 'tab active' : 'tab'}
                      disabled={recording || saving}
                      onClick={async () => {
                        setCameraSourceMessage('')
                        setCameraSourceError(false)
                        const normalized = validateCctvUrl(cctvUrlInput)
                        if (!normalized) {
                          setCameraSourceState('cctv')
                          setCctvUrl('')
                          return
                        }
                        try {
                          const next = await persistCameraSource('cctv', normalized, {
                            cctvUsername: cctvUsernameInput,
                            cctvPassword: cctvPasswordInput,
                          })
                          setRuntimeInfo(next)
                          setCameraSourceState('cctv')
                          setCctvUrl(next.cctvUrl || normalized)
                          setCctvUrlInput(next.cctvUrl || normalized)
                          setCctvUsernameInput(next.cctvUsername || '')
                          setCctvHasPassword(Boolean(next.cctvHasPassword))
                          setCctvPasswordInput('')
                          setCameraSourceMessage('บันทึกและเชื่อมต่อกล้อง CCTV แล้ว')
                        } catch (err) {
                          setCameraSourceError(true)
                          setCameraSourceMessage(err.message)
                        }
                      }}
                    >
                      กล้อง CCTV (URL)
                    </button>
                  </div>

                  {cameraSource === 'cctv' && (
                    <form
                      className="work-site-form"
                      onSubmit={async (event) => {
                        event.preventDefault()
                        setCameraSourceMessage('')
                        setCameraSourceError(false)
                        const normalized = validateCctvUrl(cctvUrlInput)
                        if (!normalized) {
                          setCameraSourceError(true)
                          setCameraSourceMessage(
                            'URL ไม่ถูกต้อง (รองรับ rtsp://, rtsps://, http://, https:// และห้ามใช้ localhost)',
                          )
                          return
                        }
                        try {
                          const next = await persistCameraSource('cctv', normalized, {
                            cctvUsername: cctvUsernameInput,
                            cctvPassword: cctvPasswordInput,
                          })
                          setRuntimeInfo(next)
                          setCameraSourceState('cctv')
                          setCctvUrl(next.cctvUrl || normalized)
                          setCctvUrlInput(next.cctvUrl || normalized)
                          setCctvUsernameInput(next.cctvUsername || '')
                          setCctvHasPassword(Boolean(next.cctvHasPassword))
                          setCctvPasswordInput('')
                          setRestartToken((v) => v + 1)
                          setCameraSourceMessage('บันทึกและเชื่อมต่อกล้อง CCTV แล้ว')
                        } catch (err) {
                          setCameraSourceError(true)
                          setCameraSourceMessage(err.message)
                        }
                      }}
                    >
                      <label>
                        URL กล้อง CCTV (RTSP / HTTP ไม่ต้องใส่รหัสผ่าน)
                        <input
                          value={cctvUrlInput}
                          disabled={recording || saving}
                          onChange={(event) => {
                            setCctvUrlInput(event.target.value)
                            setCameraSourceMessage('')
                            setCameraSourceError(false)
                          }}
                          placeholder="rtsp://192.168.1.100:554/stream1"
                          autoComplete="off"
                          spellCheck="false"
                        />
                      </label>
                      <div className="meta-fields">
                        <label>
                          ชื่อผู้ใช้กล้อง (Username)
                          <input
                            value={cctvUsernameInput}
                            disabled={recording || saving}
                            onChange={(event) => {
                              setCctvUsernameInput(event.target.value)
                              setCameraSourceMessage('')
                              setCameraSourceError(false)
                            }}
                            placeholder="admin"
                            autoComplete="off"
                            spellCheck="false"
                          />
                        </label>
                        <label>
                          รหัสผ่านกล้อง (Password)
                          <input
                            type="password"
                            value={cctvPasswordInput}
                            disabled={recording || saving}
                            onChange={(event) => {
                              setCctvPasswordInput(event.target.value)
                              setCameraSourceMessage('')
                              setCameraSourceError(false)
                            }}
                            placeholder={
                              cctvHasPassword ? 'บันทึกไว้แล้ว (เว้นว่างเพื่อใช้รหัสเดิม)' : 'รหัสผ่านกล้อง'
                            }
                            autoComplete="new-password"
                            spellCheck="false"
                          />
                        </label>
                      </div>
                      <div className="work-site-actions">
                        <button
                          className="primary small"
                          type="submit"
                          disabled={recording || saving || !cctvUrlInput.trim()}
                        >
                          บันทึกและเชื่อมต่อ
                        </button>
                        <button
                          className="secondary small"
                          type="button"
                          disabled={recording || saving || !cctvUrl}
                          onClick={() => setRestartToken((value) => value + 1)}
                        >
                          เชื่อมต่อใหม่
                        </button>
                        {cctvHasPassword && (
                          <button
                            className="secondary small"
                            type="button"
                            disabled={recording || saving}
                            onClick={async () => {
                              setCameraSourceMessage('')
                              setCameraSourceError(false)
                              try {
                                const next = await persistCameraSource(
                                  cameraSource,
                                  cctvUrlInput,
                                  {
                                    cctvUsername: cctvUsernameInput,
                                    clearCctvPassword: true,
                                  },
                                )
                                setRuntimeInfo(next)
                                setCctvHasPassword(Boolean(next.cctvHasPassword))
                                setCctvPasswordInput('')
                                setCameraSourceMessage('ลบรหัสผ่านกล้อง CCTV ที่บันทึกไว้แล้ว')
                              } catch (err) {
                                setCameraSourceError(true)
                                setCameraSourceMessage(err.message)
                              }
                            }}
                          >
                            ล้างรหัสผ่าน
                          </button>
                        )}
                      </div>
                    </form>
                  )}

                  {cameraSourceMessage && (
                    <p className={cameraSourceError ? 'result result-error' : 'work-site-ok'}>
                      {cameraSourceMessage}
                    </p>
                  )}
                </section>

                {cameraSource === 'usb' && (
                  <div className="camera-toolbar">
                    <label>
                      กล้อง
                      <select
                        value={deviceId}
                        disabled={recording || saving}
                        onChange={(event) => setDeviceId(event.target.value)}
                      >
                        <option value="">อัตโนมัติ</option>
                        {devices.map((device, index) => (
                          <option key={device.deviceId || index} value={device.deviceId}>
                            {device.label || `กล้อง ${index + 1}`}
                          </option>
                        ))}
                      </select>
                    </label>
                    <button
                      className="secondary small"
                      disabled={recording || saving}
                      onClick={() => setRestartToken((value) => value + 1)}
                    >
                      ลองใหม่
                    </button>
                  </div>
                )}

                <div className="capture-settings">
                  <label>
                    ความละเอียด
                    <select
                      value={resolutionId}
                      disabled={recording || saving}
                      onChange={(event) => setResolutionId(event.target.value)}
                    >
                      {RESOLUTIONS.map((item) => (
                        <option key={item.id} value={item.id}>
                          {item.label} ({item.width}×{item.height})
                        </option>
                      ))}
                    </select>
                  </label>
                  <label>
                    FPS
                    <select
                      value={fps}
                      disabled={recording || saving}
                      onChange={(event) => setFps(Number(event.target.value))}
                    >
                      {FPS_OPTIONS.map((value) => (
                        <option key={value} value={value}>
                          {value} fps
                        </option>
                      ))}
                    </select>
                  </label>
                  <span className="actual-video">
                    {actualVideo
                      ? `${actualVideo.width}×${actualVideo.height} · ${Math.round(actualVideo.frameRate)} fps`
                      : 'ยังไม่ทราบค่าจริง'}
                  </span>
                </div>

                <div className="meta-fields">
                  <label>
                    ผู้บันทึก
                    <input
                      value={operator}
                      disabled={recording || saving}
                      onChange={(event) => setOperator(event.target.value)}
                      placeholder="ชื่อ/รหัสพนักงาน"
                    />
                  </label>
                  <label>
                    สถานี
                    <input
                      value={station}
                      disabled={recording || saving}
                      onChange={(event) => setStation(event.target.value)}
                      placeholder="PACK-01"
                    />
                  </label>
                </div>

                <section className="storage-settings">
                  <div className="work-site-head">
                    <h3>ที่เก็บไฟล์วิดีโอ</h3>
                    {typeof runtimeInfo?.diskFreeBytes === 'number' && (
                      <span className="work-site-saved">
                        ว่าง {formatFreeSpace(runtimeInfo.diskFreeBytes)}
                      </span>
                    )}
                  </div>
                  <form
                    className="work-site-form"
                    onSubmit={async (event) => {
                      event.preventDefault()
                      setVideoDirMessage('')
                      setVideoDirError(false)
                      try {
                        const next = await setVideoDir(videoDirInput)
                        setRuntimeInfo(next)
                        setVideoDirInput(next.videoDir || '')
                        setVideoDirMessage('บันทึกโฟลเดอร์เก็บวิดีโอแล้ว')
                        await refreshHistory(search, 0, false)
                      } catch (err) {
                        setVideoDirError(true)
                        setVideoDirMessage(err.message)
                      }
                    }}
                  >
                    <label>
                      โฟลเดอร์ปลายทาง
                      <input
                        value={videoDirInput}
                        disabled={recording || saving}
                        onChange={(event) => {
                          setVideoDirInput(event.target.value)
                          setVideoDirMessage('')
                          setVideoDirError(false)
                        }}
                        placeholder="D:\PackingCam\videos"
                      />
                    </label>
                    <div className="work-site-actions">
                      <button
                        className="secondary small"
                        type="button"
                        disabled={recording || saving}
                        onClick={async () => {
                          setVideoDirMessage('')
                          setVideoDirError(false)
                          try {
                            const picked = await pickNativeVideoDir()
                            if (!picked) return
                            setVideoDirInput(picked)
                            const next = await setVideoDir(picked)
                            setRuntimeInfo(next)
                            setVideoDirInput(next.videoDir || '')
                            setVideoDirMessage('เปลี่ยนโฟลเดอร์เก็บวิดีโอแล้ว')
                            await refreshHistory(search, 0, false)
                          } catch (err) {
                            setVideoDirError(true)
                            setVideoDirMessage(err.message)
                          }
                        }}
                      >
                        เลือกโฟลเดอร์...
                      </button>
                      <button
                        className="primary small"
                        type="submit"
                        disabled={recording || saving || !videoDirInput.trim()}
                      >
                        บันทึกโฟลเดอร์
                      </button>
                      <button
                        className="secondary small"
                        type="button"
                        onClick={() => {
                          void openNativeVideoDir().catch((err) => {
                            setVideoDirError(true)
                            setVideoDirMessage(err.message)
                          })
                        }}
                      >
                        เปิดโฟลเดอร์
                      </button>
                    </div>
                  </form>
                  {videoDirMessage && (
                    <p className={videoDirError ? 'result result-error' : 'work-site-ok'}>
                      {videoDirMessage}
                    </p>
                  )}
                </section>

                <AppMaintenanceSettings
                  appVersion={runtimeInfo?.appVersion || ''}
                  uninstallMethod={runtimeInfo?.uninstallMethod || 'unsupported'}
                  recording={recording}
                  saving={saving}
                  onLaunchUninstall={launchUninstaller}
                />
              </div>
            )}

            {activeTab === 'capture' && (
              <>
                <div className={`scan-state ${recording ? 'scan-recording' : ''}`}>
                  <p className="scan-label">
                    {recording ? 'กำลังบันทึก' : saving ? 'กำลังบันทึกไฟล์' : 'พร้อมสแกน'}
                  </p>
                  <p className="scan-order">
                    {recording ? activeOrder : saving ? 'รอสักครู่...' : 'สแกนบาร์โค้ด/QR เพื่อเริ่ม'}
                  </p>
                  <p className="scan-hint">
                    {recording
                      ? `${formatElapsed(elapsed)} · สแกนอีกครั้งเพื่อจบคลิป`
                      : 'ยิงด้วยเครื่องสแกนบาร์โค้ด USB หรือพิมพ์เลขออเดอร์'}
                  </p>
                </div>

                <form
                  className="scan-form"
                  onSubmit={(event) => {
                    event.preventDefault()
                    const code = manualCode.trim()
                    setManualCode('')
                    if (code) handleScanRef.current?.(code)
                  }}
                >
                  <input
                    value={manualCode}
                    onChange={(event) => setManualCode(event.target.value)}
                    placeholder="ยิงบาร์โค้ด/QR หรือพิมพ์เลขออเดอร์"
                    autoFocus
                  />
                  <button className="secondary" type="submit" disabled={saving || !ready}>
                    สแกน
                  </button>
                  {recording && (
                    <button
                      className="danger"
                      type="button"
                      disabled={saving}
                      onClick={() => handleScanRef.current?.(activeOrder)}
                    >
                      จบคลิป
                    </button>
                  )}
                </form>

                {scanNotice && <p className="scan-notice">{scanNotice}</p>}

                {lastVideo && (
                  <div className="video-preview">
                    <video key={lastVideo.url} src={lastVideo.url} controls playsInline />
                    <div className="video-meta">
                      <p>
                        คลิปล่าสุด · <strong>{lastVideo.order}</strong>
                      </p>
                      <p>
                        {formatElapsed(lastVideo.duration_ms)} ·{' '}
                        {(lastVideo.bytes / 1024 / 1024).toFixed(1)} MB
                      </p>
                      {(lastVideo.operator || lastVideo.station) && (
                        <p>
                          {lastVideo.operator || '-'} · {lastVideo.station || '-'}
                        </p>
                      )}
                      {lastVideo.sha256 && (
                        <p className="sha-line" title={`SHA-256: ${lastVideo.sha256}`}>
                          SHA-256: <code>{lastVideo.sha256.slice(0, 16)}…</code>
                        </p>
                      )}
                      {verifyResult && (
                        <p className={verifyResult.valid ? 'sha-status-ok' : 'sha-status-bad'}>
                          {verifyResult.valid
                            ? '✓ ไฟล์สมบูรณ์ (SHA-256 ตรงกับที่บันทึก)'
                            : '✕ คำเตือน: ไฟล์ถูกแก้ไขหรือไม่ตรงกับ SHA-256 เดิม'}
                        </p>
                      )}
                      {exportMessage && <p className="work-site-ok">{exportMessage}</p>}
                      <div className="video-actions">
                        {lastVideo.file && (
                          <button
                            type="button"
                            className="secondary small"
                            onClick={async () => {
                              setExportMessage('')
                              setError('')
                              try {
                                const savedPath = await exportVideoAs(lastVideo.file)
                                if (savedPath) {
                                  setExportMessage(`ส่งออกคลิปไปที่ ${savedPath} แล้ว`)
                                }
                              } catch (err) {
                                setError(err.message)
                              }
                            }}
                          >
                            ส่งออกคลิปเป็น...
                          </button>
                        )}
                        {lastVideo.file && (
                          <button
                            type="button"
                            className="secondary small"
                            disabled={verifying}
                            onClick={async () => {
                              setVerifying(true)
                              setError('')
                              try {
                                const res = await verifyVideoIntegrity(lastVideo.file)
                                setVerifyResult(res)
                              } catch (err) {
                                setError(err.message)
                              } finally {
                                setVerifying(false)
                              }
                            }}
                          >
                            {verifying ? 'กำลังตรวจ...' : 'ตรวจ SHA-256'}
                          </button>
                        )}
                        {typeof lastVideo.id === 'number' && (
                          <button
                            type="button"
                            className="secondary small"
                            onClick={async () => {
                              try {
                                const nextPinned = !lastVideo.pinned
                                await togglePinVideo(lastVideo.id, nextPinned)
                                setLastVideo({ ...lastVideo, pinned: nextPinned })
                                await refreshHistory(search, 0, false)
                              } catch (err) {
                                setError(err.message)
                              }
                            }}
                          >
                            {lastVideo.pinned ? 'เลิกปักหมุด' : 'ปักหมุดกันลบ'}
                          </button>
                        )}
                        {lastVideo.file && (
                          <button
                            type="button"
                            className="secondary small"
                            onClick={() => {
                              void openVideoInExplorer(lastVideo.file).catch((err) =>
                                setError(err.message),
                              )
                            }}
                          >
                            เปิดใน Explorer
                          </button>
                        )}
                      </div>
                    </div>
                  </div>
                )}

                <section className="history">
                  <div className="history-head">
                    <h2>คลิปย้อนหลัง</h2>
                    <form
                      className="history-search"
                      onSubmit={(event) => {
                        event.preventDefault()
                        void refreshHistory(search, 0, false)
                      }}
                    >
                      <input
                        value={search}
                        onChange={(event) => setSearch(event.target.value)}
                        placeholder="ค้นหาเลขออเดอร์"
                      />
                      <button className="secondary small" type="submit" disabled={historyLoading}>
                        ค้นหา
                      </button>
                    </form>
                  </div>

                  {historyError && <p className="result result-error">{historyError}</p>}
                  {historyLoading && !history.length ? (
                    <p className="muted small-note">กำลังโหลด...</p>
                  ) : (
                    <>
                      <ul className="history-list">
                        {history.map((item) => (
                          <li key={item.file}>
                            <button
                              type="button"
                              className={
                                lastVideo?.file === item.file ? 'history-item active' : 'history-item'
                              }
                              onClick={() => selectVideo(item)}
                            >
                              <span className="history-order">
                                {item.order}
                                {item.pinned && <span className="pin-badge">ปักหมุด</span>}
                              </span>
                              <span className="history-meta">
                                {formatDate(item.created_at)} · {formatElapsed(item.duration_ms)}
                                {item.operator ? ` · ${item.operator}` : ''}
                              </span>
                            </button>
                          </li>
                        ))}
                        {!history.length && <li className="muted small-note">ยังไม่มีคลิป</li>}
                      </ul>
                      {historyHasMore && (
                        <div className="history-more">
                          <button
                            type="button"
                            className="secondary small"
                            disabled={historyLoading}
                            onClick={() => void refreshHistory(search, history.length, true)}
                          >
                            {historyLoading ? 'กำลังโหลด...' : 'โหลดเพิ่มเติม'}
                          </button>
                        </div>
                      )}
                    </>
                  )}
                </section>
              </>
            )}

            {error && <p className="result result-error">{error}</p>}
          </div>

          <aside className="card notes">
            <h2>Flow การทำงาน</h2>
            <ul>
              <li>ยิงบาร์โค้ด/QR ครั้งที่ 1 → เริ่มอัด MP4 (H.264) ทันที</li>
              <li>ยิงซ้ำหรือกดจบคลิป → เขียนไฟล์แบบ atomic + คำนวณ SHA-256</li>
              <li>บันทึก metadata ใน SQLite และเก็บคลิปตามโฟลเดอร์ที่ตั้งไว้</li>
              <li>ลบคลิปอัตโนมัติหลัง 30 วัน (ยกเว้นคลิปที่ปักหมุด)</li>
            </ul>
            <h2>หมายเหตุ</h2>
            <ul>
              <li>รองรับเครื่องสแกนบาร์โค้ด USB และกล้องเว็บแคม/USB บน Windows 10/11</li>
              <li>เปลี่ยนโฟลเดอร์เก็บไฟล์วิดีโอได้ในแท็บ ตั้งค่า</li>
              <li>เว็บงานเปิดผ่านหน้าต่างแยกแบบ HTTPS-only ตาม allowlist</li>
            </ul>
          </aside>
        </div>
      </section>

      <footer className="app-footer">
        <span>© 2026 Korraphol Dararattanasilp</span>
        <div className="footer-actions">
          <span>
            {runtimeInfo?.appVersion ? `Packing Cam v${runtimeInfo.appVersion}` : 'Packing Cam'} · Desktop Edition · All rights reserved
          </span>
          <button
            type="button"
            className="footer-license-btn"
            onClick={() => setLicenseOpen(true)}
          >
            ข้อตกลงการใช้งาน (License)
          </button>
        </div>
      </footer>

      <LicenseModal open={licenseOpen} onClose={() => setLicenseOpen(false)} />
    </main>
  )
}

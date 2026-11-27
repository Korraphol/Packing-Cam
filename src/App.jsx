import { useEffect, useRef, useState } from 'react'
import BrowserPanel from './components/BrowserPanel.jsx'
import CameraPreview from './components/CameraPreview.jsx'
import LicenseModal from './components/LicenseModal.jsx'
import WorkSiteSettings from './components/WorkSiteSettings.jsx'
import {
  getRuntimeInfo,
  listNativeCameras,
  listVideos,
  openNativeVideoDir,
  openVideoInExplorer,
  pickNativeVideoDir,
  setVideoDir,
  startNativeCamera,
  startNativeRecording,
  stopNativeCamera,
  stopNativeRecording,
  togglePinVideo,
} from './lib/api.js'
import { loadWorkUrl, normalizeUrl, saveWorkUrl } from './lib/workUrl.js'

const SETTINGS_STORAGE_KEY = 'packing-cam.settings'
const CAMERA_STOP_COOLDOWN_MS = 2500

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
  const [videoDirInput, setVideoDirInput] = useState('')
  const [videoDirMessage, setVideoDirMessage] = useState('')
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
  const [devices, setDevices] = useState([])
  const [deviceId, setDeviceId] = useState(initialSettings.deviceId)
  const [restartToken, setRestartToken] = useState(0)
  const [manualCode, setManualCode] = useState('')
  const [operator, setOperator] = useState(initialSettings.operator)
  const [station, setStation] = useState(initialSettings.station)
  const [resolutionId, setResolutionId] = useState(initialSettings.resolutionId)
  const [fps, setFps] = useState(initialSettings.fps)
  const [activeTab, setActiveTab] = useState('capture')
  const [workUrl, setWorkUrl] = useState(() => loadWorkUrl())
  const [actualVideo, setActualVideo] = useState(null)
  const [search, setSearch] = useState('')
  const [history, setHistory] = useState([])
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
    } catch {
      // Runtime info will be retried when needed.
    }
  }

  useEffect(() => {
    void refreshRuntimeInfo()
  }, [])

  useEffect(() => {
    let cancelled = false

    async function start() {
      setReady(false)
      setError('')

      try {
        const preset = RESOLUTIONS.find((item) => item.id === resolutionId) ?? RESOLUTIONS[1]
        const list = await listNativeCameras()
        if (cancelled) return
        setDevices(list.map((d) => ({ deviceId: d.id, label: d.label })))

        const actual = await startNativeCamera({
          deviceId,
          width: preset.width,
          height: preset.height,
          fps,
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
  }, [deviceId, restartToken, resolutionId, fps])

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

  async function refreshHistory(query = '') {
    setHistoryLoading(true)
    setHistoryError('')
    try {
      const data = await listVideos(query, 30)
      setHistory(data.items ?? [])
    } catch (err) {
      setHistoryError(err.message)
    } finally {
      setHistoryLoading(false)
    }
  }

  useEffect(() => {
    void refreshHistory('')
  }, [])

  async function handleScan(rawValue, { source = 'manual' } = {}) {
    const code = String(rawValue ?? '').trim()
    if (!code || processingRef.current) return

    if (recordingRef.current) {
      if (source === 'camera') {
        if (Date.now() - startedAtRef.current < CAMERA_STOP_COOLDOWN_MS) {
          return
        }
        if (code !== activeOrderRef.current) {
          setScanNotice(
            `พบโค้ด ${code} (กำลังอัด ${activeOrderRef.current} — สแกนรหัสเดิมเพื่อจบคลิป)`,
          )
          return
        }
      }

      setScanNotice('')
      processingRef.current = true
      setSaving(true)

      try {
        const data = await stopNativeRecording()
        setLastVideo(data)
        await refreshHistory(search)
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

  function handleWorkUrl(value) {
    const next = normalizeUrl(value)
    setWorkUrl(next)
    saveWorkUrl(next)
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
          <BrowserPanel url={workUrl} />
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
                      onClick={() => handleScanRef.current?.(activeOrder, { source: 'manual' })}
                    >
                      จบคลิป
                    </button>
                  </div>
                )}

                <WorkSiteSettings url={workUrl} onSave={handleWorkUrl} />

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
                      try {
                        const next = await setVideoDir(videoDirInput)
                        setRuntimeInfo(next)
                        setVideoDirInput(next.videoDir || '')
                        setVideoDirMessage('บันทึกโฟลเดอร์เก็บวิดีโอแล้ว')
                        await refreshHistory(search)
                      } catch (err) {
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
                          try {
                            const picked = await pickNativeVideoDir()
                            if (!picked) return
                            setVideoDirInput(picked)
                            const next = await setVideoDir(picked)
                            setRuntimeInfo(next)
                            setVideoDirInput(next.videoDir || '')
                            setVideoDirMessage('เปลี่ยนโฟลเดอร์เก็บวิดีโอแล้ว')
                            await refreshHistory(search)
                          } catch (err) {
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
                          void openNativeVideoDir().catch((err) => setVideoDirMessage(err.message))
                        }}
                      >
                        เปิดโฟลเดอร์
                      </button>
                    </div>
                  </form>
                  {videoDirMessage && <p className="work-site-ok">{videoDirMessage}</p>}
                </section>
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
                    if (code) handleScanRef.current?.(code, { source: 'manual' })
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
                      onClick={() => handleScanRef.current?.(activeOrder, { source: 'manual' })}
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
                      <div className="video-actions">
                        <a href={lastVideo.url} download>
                          บันทึกคลิปเป็น...
                        </a>
                        {typeof lastVideo.id === 'number' && (
                          <button
                            type="button"
                            className="secondary small"
                            onClick={async () => {
                              try {
                                const nextPinned = !lastVideo.pinned
                                await togglePinVideo(lastVideo.id, nextPinned)
                                setLastVideo({ ...lastVideo, pinned: nextPinned })
                                await refreshHistory(search)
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
                        void refreshHistory(search)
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
                  {historyLoading ? (
                    <p className="muted small-note">กำลังโหลด...</p>
                  ) : (
                    <ul className="history-list">
                      {history.map((item) => (
                        <li key={item.file}>
                          <button
                            type="button"
                            className={
                              lastVideo?.file === item.file ? 'history-item active' : 'history-item'
                            }
                            onClick={() => setLastVideo(item)}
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
              <li>เว็บงานเปิดผ่าน HTTPS และใช้ปุ่ม “เปิดหน้าต่างเว็บงาน” สำหรับ EFLOW</li>
            </ul>
          </aside>
        </div>
      </section>

      <footer className="app-footer">
        <span>© 2026 Korraphol Dararattanasilp</span>
        <div className="footer-actions">
          <span>Packing Cam v1.0.4 · Desktop Edition · All rights reserved</span>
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

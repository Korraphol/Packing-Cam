import { useEffect, useRef, useState } from 'react'
import {
  launchUninstaller,
  openNativeVideoDir,
  pickNativeVideoDir,
  setCameraFocus,
  setCameraSource as persistCameraSource,
  setRecordingPolicy,
  setVideoDir,
  setVideoQuality,
} from '../lib/api.js'
import { validateCctvUrl } from '../lib/cctvUrl.js'
import { formatFreeSpace, formatVideoFormat } from '../lib/format.js'
import {
  VIDEO_QUALITY_OPTIONS,
  evaluateAutoCleanupThreshold,
  formatEstimatedBitrate,
  formatRemainingHours,
} from '../lib/recordingStatus.js'
import AppMaintenanceSettings from './AppMaintenanceSettings.jsx'
import CameraPreview from './CameraPreview.jsx'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'
import IssueReportSettings from './IssueReportSettings.jsx'
import { FormMessage, Segmented, SettingRow, SettingsGroup } from './SettingsLayout.jsx'
import WorkSiteSettings from './WorkSiteSettings.jsx'

const SECTIONS = [
  { id: 'appearance', label: 'ลักษณะที่ปรากฏ', icon: 'contrast' },
  { id: 'operator', label: 'ผู้บันทึกและสถานี', icon: 'user' },
  { id: 'camera', label: 'กล้อง', icon: 'camera' },
  { id: 'worksite', label: 'เว็บงาน', icon: 'globe' },
  { id: 'storage', label: 'ที่เก็บไฟล์วิดีโอ', icon: 'drive' },
  { id: 'policy', label: 'นโยบายการบันทึก', icon: 'clock' },
  { id: 'integrity', label: 'ความถูกต้องของข้อมูล', icon: 'shield' },
  { id: 'about', label: 'เกี่ยวกับโปรแกรม', icon: 'info' },
  { id: 'report', label: 'รายงานปัญหา', icon: 'bug' },
]

const THEME_OPTIONS = [
  { value: 'system', label: 'ตามระบบ', icon: 'monitor' },
  { value: 'light', label: 'สว่าง', icon: 'sun' },
  { value: 'dark', label: 'มืด', icon: 'moon' },
]

const SOURCE_OPTIONS = [
  { value: 'usb', label: 'USB / เว็บแคม' },
  { value: 'cctv', label: 'CCTV (URL)' },
]

const FOCUS_MODE_OPTIONS = [
  { value: 'auto', label: 'อัตโนมัติ (Auto)' },
  { value: 'manual', label: 'กำหนดเอง (Manual)' },
]

function FocusPreviewBox({ previewUrl, ready }) {
  const imgRef = useRef(null)

  useEffect(() => {
    const img = imgRef.current
    return () => {
      if (img && !img.isConnected) img.removeAttribute('src')
    }
  }, [])

  if (!previewUrl || !ready) return null
  return (
    <div className="camera-focus-preview">
      <img
        ref={imgRef}
        src={previewUrl}
        alt="ภาพตัวอย่างสำหรับปรับโฟกัส"
        className="camera-focus-preview-img"
        draggable="false"
      />
    </div>
  )
}

function policyDraftFrom(info) {
  return {
    retentionDays: String(info?.retentionDays ?? 30),
    maxMinutes: String(info?.maxRecordingMinutes ?? 60),
    autoCleanupGb: String(info?.autoCleanupMinFreeGb ?? 0),
  }
}

function CameraSettings({ camera, preview, lockCamera, runtimeInfo, onRuntimeInfo }) {
  const {
    cameraSource,
    cctvUrl,
    devices,
    deviceId,
    onDeviceChange,
    resolutionId,
    onResolutionChange,
    fps,
    onFpsChange,
    resolutions,
    fpsOptions,
    actualVideo,
    cameraFocus,
    onCameraFocusChange,
    onRestartCamera,
    onSourceApplied,
  } = camera
  const [cctvInput, setCctvInput] = useState(cctvUrl || '')
  const cctvDirty = useRef(false)
  const [message, setMessage] = useState(null)
  const [busy, setBusy] = useState(false)
  const [qualityBusy, setQualityBusy] = useState(false)
  const [focusBusy, setFocusBusy] = useState(false)

  const videoQuality = runtimeInfo?.videoQuality || 'balanced'
  const selectedQualityOption =
    VIDEO_QUALITY_OPTIONS.find((item) => item.value === videoQuality) ?? VIDEO_QUALITY_OPTIONS[1]

  const focusSupported = Boolean(cameraFocus?.supported)
  const focusMode = cameraFocus?.mode === 'manual' ? 'manual' : 'auto'
  const focusMin = typeof cameraFocus?.min === 'number' ? cameraFocus.min : 0
  const focusMax = typeof cameraFocus?.max === 'number' ? cameraFocus.max : 250
  const focusStep = typeof cameraFocus?.step === 'number' && cameraFocus.step > 0 ? cameraFocus.step : 1
  const focusDefault =
    typeof cameraFocus?.defaultValue === 'number' ? cameraFocus.defaultValue : focusMin
  const [focusSliderValue, setFocusSliderValue] = useState(() =>
    typeof cameraFocus?.value === 'number' ? cameraFocus.value : focusDefault,
  )

  const focusTimerRef = useRef(null)
  const focusPendingValueRef = useRef(null)
  const focusInFlightRef = useRef(false)
  const focusLastSentAtRef = useRef(0)
  const focusLastSentValRef = useRef(null)
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
      if (focusTimerRef.current) {
        clearTimeout(focusTimerRef.current)
        focusTimerRef.current = null
      }
    }
  }, [])

  useEffect(() => {
    if (focusPendingValueRef.current !== null || focusInFlightRef.current) return
    const nextVal = typeof cameraFocus?.value === 'number' ? cameraFocus.value : focusDefault
    setFocusSliderValue(nextVal)
  }, [cameraFocus?.value, cameraFocus?.mode, focusDefault])

  useEffect(() => {
    if (!cctvDirty.current) setCctvInput(cctvUrl || '')
  }, [cctvUrl])

  async function handleQualityChange(nextQuality) {
    setMessage(null)
    setQualityBusy(true)
    try {
      const next = await setVideoQuality(nextQuality)
      onRuntimeInfo(next)
    } catch (err) {
      setMessage({ tone: 'error', text: err.message })
    } finally {
      setQualityBusy(false)
    }
  }

  function scheduleFocusFlush(delayMs) {
    if (focusTimerRef.current) clearTimeout(focusTimerRef.current)
    focusTimerRef.current = setTimeout(() => {
      focusTimerRef.current = null
      void flushFocusValue()
    }, delayMs)
  }

  async function flushFocusValue() {
    if (focusTimerRef.current) {
      clearTimeout(focusTimerRef.current)
      focusTimerRef.current = null
    }
    if (focusInFlightRef.current) return
    const target = focusPendingValueRef.current
    if (target === null || target === focusLastSentValRef.current) {
      focusPendingValueRef.current = null
      return
    }
    focusPendingValueRef.current = null
    focusInFlightRef.current = true
    focusLastSentAtRef.current = Date.now()
    focusLastSentValRef.current = target
    try {
      const next = await setCameraFocus({ mode: 'manual', value: target })
      if (!mountedRef.current) return
      onCameraFocusChange?.(next)
      if (focusPendingValueRef.current === null && typeof next?.value === 'number') {
        setFocusSliderValue(next.value)
      }
    } catch (err) {
      if (mountedRef.current) {
        setMessage({ tone: 'error', text: err.message })
      }
    } finally {
      focusInFlightRef.current = false
      if (
        mountedRef.current &&
        focusPendingValueRef.current !== null &&
        focusPendingValueRef.current !== focusLastSentValRef.current
      ) {
        scheduleFocusFlush(0)
      }
    }
  }

  function handleFocusSliderChange(rawValue) {
    const val = Number(rawValue)
    if (!Number.isFinite(val)) return
    setFocusSliderValue(val)
    setMessage(null)
    focusPendingValueRef.current = val
    if (focusInFlightRef.current) return
    const elapsed = Date.now() - focusLastSentAtRef.current
    const wait = Math.max(0, 120 - elapsed)
    scheduleFocusFlush(wait)
  }

  async function handleFocusModeChange(nextMode) {
    if (focusTimerRef.current) {
      clearTimeout(focusTimerRef.current)
      focusTimerRef.current = null
    }
    focusPendingValueRef.current = null
    focusLastSentValRef.current = null
    if (nextMode === 'manual' && cameraFocus?.supportsManual === false) return
    if (nextMode === 'auto' && cameraFocus?.supportsAuto === false) return
    setMessage(null)
    setFocusBusy(true)
    try {
      const payload =
        nextMode === 'manual'
          ? {
              mode: 'manual',
              value: typeof focusSliderValue === 'number' ? focusSliderValue : focusDefault,
            }
          : { mode: 'auto', value: null }
      const next = await setCameraFocus(payload)
      onCameraFocusChange?.(next)
      if (typeof next?.value === 'number') {
        setFocusSliderValue(next.value)
      }
    } catch (err) {
      setMessage({ tone: 'error', text: err.message })
    } finally {
      setFocusBusy(false)
    }
  }

  async function handleFocusReset() {
    if (focusTimerRef.current) {
      clearTimeout(focusTimerRef.current)
      focusTimerRef.current = null
    }
    focusPendingValueRef.current = null
    focusLastSentValRef.current = null
    setFocusSliderValue(focusDefault)
    setMessage(null)
    setFocusBusy(true)
    try {
      const next = await setCameraFocus({ mode: 'manual', value: focusDefault })
      onCameraFocusChange?.(next)
      if (typeof next?.value === 'number') {
        setFocusSliderValue(next.value)
      }
    } catch (err) {
      setMessage({ tone: 'error', text: err.message })
    } finally {
      setFocusBusy(false)
    }
  }

  async function switchSource(nextSource) {
    setMessage(null)
    if (nextSource === 'usb') {
      setBusy(true)
      try {
        // Keep the last *saved* CCTV URL: a half-typed/invalid URL in the field must not
        // block switching back to the USB camera (the backend validates any non-empty URL).
        const next = await persistCameraSource('usb', runtimeInfo?.cctvUrl || '')
        onRuntimeInfo(next)
        onSourceApplied({ source: 'usb' })
        setMessage({ tone: 'success', text: 'เปลี่ยนเป็นกล้อง USB / เว็บแคมแล้ว' })
      } catch (err) {
        setMessage({ tone: 'error', text: err.message })
      } finally {
        setBusy(false)
      }
      return
    }

    const normalized = validateCctvUrl(cctvInput)
    if (!normalized) {
      // No usable URL yet: show the CCTV form; the camera stays off until a URL is saved.
      onSourceApplied({ source: 'cctv', url: '' })
      return
    }
    await saveCctv(normalized)
  }

  async function saveCctv(normalized) {
    setBusy(true)
    setMessage(null)
    try {
      const next = await persistCameraSource('cctv', normalized)
      onRuntimeInfo(next)
      cctvDirty.current = false
      setCctvInput(next.cctvUrl || normalized)
      onSourceApplied({ source: 'cctv', url: next.cctvUrl || normalized, restart: true })
      setMessage({ tone: 'success', text: 'บันทึกและเชื่อมต่อกล้อง CCTV แล้ว' })
    } catch (err) {
      setMessage({ tone: 'error', text: err.message })
    } finally {
      setBusy(false)
    }
  }

  return (
    <SettingsGroup
      id="camera"
      icon="camera"
      title="กล้อง"
      description={lockCamera ? 'ล็อกการตั้งค่ากล้องไว้ระหว่างบันทึกคลิป' : ''}
    >
      <div className="camera-settings-preview">
        <CameraPreview {...preview} formatLabel={formatVideoFormat(actualVideo)} />
      </div>

      <SettingRow title="แหล่งสัญญาณ" description="กล้อง USB ที่ต่อกับเครื่อง หรือกล้อง CCTV ผ่าน RTSP/HTTP">
        <Segmented
          label="แหล่งสัญญาณกล้อง"
          value={cameraSource}
          options={SOURCE_OPTIONS}
          disabled={lockCamera || busy}
          onChange={(value) => void switchSource(value)}
        />
      </SettingRow>

      {cameraSource === 'usb' ? (
        <SettingRow title="กล้อง" htmlFor="camera-device-select">
          <div className="inline-form">
            <select
              id="camera-device-select"
              className="input select"
              value={deviceId}
              disabled={lockCamera}
              onChange={(event) => onDeviceChange(event.target.value)}
            >
              <option value="">อัตโนมัติ (กล้องตัวแรก)</option>
              {devices.map((device, index) => (
                <option key={device.deviceId || index} value={device.deviceId}>
                  {device.label || `กล้อง ${index + 1}`}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="btn btn-icon"
              title="ค้นหากล้องและเชื่อมต่อใหม่"
              aria-label="ค้นหากล้องและเชื่อมต่อใหม่"
              disabled={lockCamera}
              onClick={onRestartCamera}
            >
              <Icon name="refresh" size={15} />
            </button>
          </div>
        </SettingRow>
      ) : (
        <SettingRow
          title="URL กล้อง CCTV"
          description="รองรับ rtsp://, rtsps://, http://, https:// (ห้ามใช้ localhost)"
          htmlFor="cctv-url-input"
          stacked
        >
          <form
            className="inline-form"
            onSubmit={(event) => {
              event.preventDefault()
              const normalized = validateCctvUrl(cctvInput)
              if (!normalized) {
                setMessage({
                  tone: 'error',
                  text: 'URL ไม่ถูกต้อง (รองรับ rtsp://, rtsps://, http://, https:// และห้ามใช้ localhost)',
                })
                return
              }
              void saveCctv(normalized)
            }}
          >
            <input
              id="cctv-url-input"
              className="input input-grow mono"
              value={cctvInput}
              disabled={lockCamera || busy}
              onChange={(event) => {
                cctvDirty.current = true
                setCctvInput(event.target.value)
                setMessage(null)
              }}
              placeholder="rtsp://192.168.1.100:554/stream1"
              autoComplete="off"
              spellCheck="false"
            />
            <button
              className="btn btn-accent"
              type="submit"
              disabled={lockCamera || busy || !cctvInput.trim()}
            >
              บันทึกและเชื่อมต่อ
            </button>
            <button
              className="btn"
              type="button"
              disabled={lockCamera || !cctvUrl}
              onClick={onRestartCamera}
            >
              เชื่อมต่อใหม่
            </button>
          </form>
        </SettingRow>
      )}

      <SettingRow title="ความละเอียด" htmlFor="camera-resolution-select">
        <select
          id="camera-resolution-select"
          className="input select"
          value={resolutionId}
          disabled={lockCamera}
          onChange={(event) => onResolutionChange(event.target.value)}
        >
          {resolutions.map((item) => (
            <option key={item.id} value={item.id}>
              {item.label} ({item.width}×{item.height})
            </option>
          ))}
        </select>
      </SettingRow>

      <SettingRow title="อัตราเฟรม" htmlFor="camera-fps-select">
        <select
          id="camera-fps-select"
          className="input select"
          value={fps}
          disabled={lockCamera}
          onChange={(event) => onFpsChange(Number(event.target.value))}
        >
          {fpsOptions.map((value) => (
            <option key={value} value={value}>
              {value} fps
            </option>
          ))}
        </select>
      </SettingRow>

      <SettingRow
        title="คุณภาพและขนาดวิดีโอ"
        description={
          <>
            <span>{selectedQualityOption.description}</span>
            <span className="camera-quality-estimate">
              ประมาณ {formatEstimatedBitrate(resolutionId, fps, videoQuality)} · แนะนำ 1080p @ 15–20 fps
            </span>
          </>
        }
        htmlFor="camera-quality-select"
      >
        <select
          id="camera-quality-select"
          className="input select"
          value={videoQuality}
          disabled={lockCamera || qualityBusy}
          onChange={(event) => void handleQualityChange(event.target.value)}
        >
          {VIDEO_QUALITY_OPTIONS.map((item) => (
            <option key={item.value} value={item.value}>
              {item.label}
            </option>
          ))}
        </select>
      </SettingRow>

      {cameraSource === 'usb' && (
        <>
          <SettingRow
            title="โหมดโฟกัสกล้อง"
            description="ปรับโฟกัสอัตโนมัติหรือล็อกระยะโฟกัสด้วยตนเองสำหรับกล้อง USB"
          >
            {!preview.ready ? (
              <span className="setting-value">ยังไม่ได้เชื่อมต่อกล้อง USB</span>
            ) : !focusSupported ? (
              <span className="setting-value">
                กล้องรุ่นนี้เป็นโฟกัสคงที่ (Fixed-focus) หรือไม่รองรับการปรับโฟกัส
              </span>
            ) : (
              <Segmented
                label="โหมดโฟกัสกล้อง"
                value={focusMode}
                options={FOCUS_MODE_OPTIONS.filter(
                  (opt) =>
                    (opt.value === 'auto' && cameraFocus?.supportsAuto !== false) ||
                    (opt.value === 'manual' && cameraFocus?.supportsManual !== false),
                )}
                disabled={lockCamera || focusBusy}
                onChange={(value) => void handleFocusModeChange(value)}
              />
            )}
          </SettingRow>

          {preview.ready && focusSupported && focusMode === 'manual' && (
            <div className="camera-focus-manual">
              <div className="camera-focus-manual-controls">
                <label className="camera-focus-slider-label" htmlFor="camera-focus-slider">
                  ระยะโฟกัส
                </label>
                <input
                  id="camera-focus-slider"
                  className="camera-focus-slider"
                  type="range"
                  min={focusMin}
                  max={focusMax}
                  step={focusStep}
                  value={focusSliderValue}
                  disabled={lockCamera || focusBusy || cameraFocus?.supportsManual === false}
                  onChange={(event) => handleFocusSliderChange(event.target.value)}
                />
                <span className="tag mono camera-focus-value">{focusSliderValue}</span>
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={lockCamera || focusBusy || typeof cameraFocus?.defaultValue !== 'number'}
                  onClick={() => void handleFocusReset()}
                >
                  ค่าเริ่มต้น
                </button>
              </div>
              <FocusPreviewBox previewUrl={preview.previewUrl} ready={preview.ready} />
            </div>
          )}
        </>
      )}

      <SettingRow title="ค่าที่กล้องใช้จริง" description="กล้องบางรุ่นปรับความละเอียด/FPS ให้อัตโนมัติ">
        <span className="setting-value">
          {actualVideo
            ? [actualVideo.label, formatVideoFormat(actualVideo)].filter(Boolean).join(' · ')
            : 'ยังไม่ทราบ'}
        </span>
      </SettingRow>

      {message && (
        <div className="setting-row-messages">
          <FormMessage message={message} />
        </div>
      )}
    </SettingsGroup>
  )
}

function StorageSettings({
  runtimeInfo,
  onRuntimeInfo,
  locked,
  resolutionId,
  fps = 30,
  videoQuality = 'balanced',
  onVideoDirChanged,
  onOpenedExternal = null,
}) {
  const [videoDirInput, setVideoDirInput] = useState(runtimeInfo?.videoDir || '')
  const dirty = useRef(false)
  const [message, setMessage] = useState(null)

  useEffect(() => {
    if (!dirty.current) setVideoDirInput(runtimeInfo?.videoDir || '')
  }, [runtimeInfo?.videoDir])

  async function applyDir(path, successText) {
    setMessage(null)
    try {
      const next = await setVideoDir(path)
      onRuntimeInfo(next)
      dirty.current = false
      setVideoDirInput(next.videoDir || '')
      setMessage({ tone: 'success', text: successText })
      await onVideoDirChanged()
    } catch (err) {
      setMessage({ tone: 'error', text: err.message })
    }
  }

  const free = runtimeInfo?.diskFreeBytes
  const remaining =
    typeof free === 'number' ? formatRemainingHours(free, resolutionId, fps, videoQuality) : ''

  return (
    <SettingsGroup
      id="storage"
      icon="drive"
      title="ที่เก็บไฟล์วิดีโอ"
      aside={
        typeof free === 'number' ? (
          <span className="tag">
            ว่าง {formatFreeSpace(free)}
            {remaining ? ` · ${remaining}` : ''}
          </span>
        ) : null
      }
    >
      <SettingRow
        title="โฟลเดอร์ปลายทาง"
        description="คลิปจะถูกจัดเก็บเป็นโฟลเดอร์ ปี/เดือน/วัน ภายใต้โฟลเดอร์นี้"
        htmlFor="video-dir-input"
        stacked
      >
        <form
          className="inline-form"
          onSubmit={(event) => {
            event.preventDefault()
            void applyDir(videoDirInput, 'บันทึกโฟลเดอร์เก็บวิดีโอแล้ว')
          }}
        >
          <input
            id="video-dir-input"
            className="input input-grow mono"
            value={videoDirInput}
            disabled={locked}
            onChange={(event) => {
              dirty.current = true
              setVideoDirInput(event.target.value)
              setMessage(null)
            }}
            placeholder="D:\PackingCam\videos"
            spellCheck="false"
          />
          <button
            className="btn"
            type="button"
            disabled={locked}
            onClick={async () => {
              setMessage(null)
              try {
                const picked = await pickNativeVideoDir()
                if (!picked) return
                setVideoDirInput(picked)
                await applyDir(picked, 'เปลี่ยนโฟลเดอร์เก็บวิดีโอแล้ว')
              } catch (err) {
                setMessage({ tone: 'error', text: err.message })
              }
            }}
          >
            เลือกโฟลเดอร์...
          </button>
          <button
            className="btn btn-accent"
            type="submit"
            disabled={locked || !videoDirInput.trim()}
          >
            บันทึก
          </button>
        </form>
        <FormMessage message={message} />
      </SettingRow>
      <SettingRow title="เปิดโฟลเดอร์ใน Explorer">
        <button
          className="btn"
          type="button"
          onClick={() => {
            void openNativeVideoDir()
              .then(() => onOpenedExternal?.())
              .catch((err) => setMessage({ tone: 'error', text: err.message }))
          }}
        >
          <Icon name="folder" size={15} />
          เปิดโฟลเดอร์
        </button>
      </SettingRow>
    </SettingsGroup>
  )
}

function PolicySettings({ runtimeInfo, onRuntimeInfo, locked }) {
  const [draft, setDraft] = useState(() => policyDraftFrom(runtimeInfo))
  const dirty = useRef(false)
  const [message, setMessage] = useState(null)

  useEffect(() => {
    if (!dirty.current) setDraft(policyDraftFrom(runtimeInfo))
  }, [runtimeInfo?.retentionDays, runtimeInfo?.maxRecordingMinutes, runtimeInfo?.autoCleanupMinFreeGb])

  function update(field, value) {
    dirty.current = true
    setDraft((prev) => ({ ...prev, [field]: value }))
    setMessage(null)
  }

  async function submit(event) {
    event.preventDefault()
    setMessage(null)
    const days = Number(draft.retentionDays)
    const mins = Number(draft.maxMinutes)
    const minFreeGb = Number(draft.autoCleanupGb)
    if (draft.retentionDays === '' || !Number.isInteger(days) || days < 0 || days > 3650) {
      setMessage({ tone: 'error', text: 'ระยะเวลาเก็บคลิปต้องเป็นจำนวนเต็ม 0–3650 วัน' })
      return
    }
    if (draft.maxMinutes === '' || !Number.isInteger(mins) || mins < 0 || mins > 480) {
      setMessage({ tone: 'error', text: 'ความยาวคลิปสูงสุดต้องเป็นจำนวนเต็ม 0–480 นาที' })
      return
    }
    if (draft.autoCleanupGb === '' || !Number.isInteger(minFreeGb) || minFreeGb < 0 || minFreeGb > 500) {
      setMessage({ tone: 'error', text: 'เกณฑ์ลบอัตโนมัติต้องเป็นจำนวนเต็ม 0–500 GB' })
      return
    }
    try {
      const next = await setRecordingPolicy(days, mins, minFreeGb)
      dirty.current = false
      onRuntimeInfo(next)
      setDraft(policyDraftFrom(next))
      setMessage({ tone: 'success', text: 'บันทึกนโยบายการบันทึกแล้ว' })
    } catch (err) {
      setMessage({ tone: 'error', text: err.message })
    }
  }

  const autoCleanupWarning = evaluateAutoCleanupThreshold(draft.autoCleanupGb, {
    diskFreeBytes: runtimeInfo?.diskFreeBytes,
    diskTotalBytes: runtimeInfo?.diskTotalBytes,
  })

  return (
    <SettingsGroup id="policy" icon="clock" title="นโยบายการบันทึก">
      <form onSubmit={submit}>
        <SettingRow
          title="เก็บคลิปไว้"
          description="ลบคลิปเก่าอัตโนมัติหลังจำนวนวันนี้ (ยกเว้นคลิปที่ปักหมุด) · 0 = ไม่ลบ"
          htmlFor="policy-retention"
        >
          <div className="number-field">
            <input
              id="policy-retention"
              className="input"
              type="number"
              min="0"
              max="3650"
              value={draft.retentionDays}
              disabled={locked}
              onChange={(event) => update('retentionDays', event.target.value)}
            />
            <span>วัน</span>
          </div>
        </SettingRow>
        <SettingRow
          title="ความยาวคลิปสูงสุด"
          description="ระบบจบคลิปให้อัตโนมัติเมื่อถึงเวลานี้ · 0 = ไม่จำกัด"
          htmlFor="policy-max-minutes"
        >
          <div className="number-field">
            <input
              id="policy-max-minutes"
              className="input"
              type="number"
              min="0"
              max="480"
              value={draft.maxMinutes}
              disabled={locked}
              onChange={(event) => update('maxMinutes', event.target.value)}
            />
            <span>นาที</span>
          </div>
        </SettingRow>
        <SettingRow
          title="ลบคลิปเก่าสุดเมื่อพื้นที่เหลือน้อย"
          description="ลบคลิปเก่าสุดในไดรฟ์เดียวกันที่ไม่ได้ปักหมุดและมีอายุตั้งแต่ 3 วันขึ้นไป (ไม่ลบคลิปวันนี้) เมื่อพื้นที่ว่างต่ำกว่าเกณฑ์ · 0 = ปิด"
          htmlFor="policy-auto-cleanup"
        >
          <div className="number-field">
            <input
              id="policy-auto-cleanup"
              className="input"
              type="number"
              min="0"
              max="500"
              value={draft.autoCleanupGb}
              disabled={locked}
              onChange={(event) => update('autoCleanupGb', event.target.value)}
            />
            <span>GB</span>
          </div>
        </SettingRow>
        {autoCleanupWarning && (
          <div className="setting-row-messages">
            <InfoBar tone="warning">{autoCleanupWarning.text}</InfoBar>
          </div>
        )}
        <div className="setting-row setting-row-actions">
          <FormMessage message={message} />
          <button className="btn btn-accent" type="submit" disabled={locked}>
            บันทึกนโยบาย
          </button>
        </div>
      </form>
    </SettingsGroup>
  )
}

export default function SettingsView({
  focusSection = '',
  themePreference,
  onThemeChange,
  operator,
  onOperatorChange,
  station,
  onStationChange,
  recording,
  saving,
  busyRecording,
  camera,
  preview,
  runtimeInfo,
  onRuntimeInfo,
  workUrl,
  workSites = [],
  restrictWorkHosts = false,
  allowedWorkHosts = [],
  onSaveWorkSiteSettings,
  onSelectWorkUrl,
  onVideoDirChanged,
  onOpenedExternal = null,
  onOpenLicense,
  onOpenReport,
  updateInfo = null,
  updateChecking = false,
  updating = false,
  updateProgress = null,
  updateMessage = null,
  updateCheckedManually = false,
  onCheckForUpdate,
  onInstallUpdate,
}) {
  const scrollRef = useRef(null)
  // Section picked in the side nav: keep it highlighted while the click-scroll runs (the
  // last sections can't reach the top), until the user scrolls by hand.
  const pickedSectionRef = useRef('')
  const [activeSection, setActiveSection] = useState(focusSection || SECTIONS[0].id)
  const lockCamera = recording || saving

  function scrollToSection(id, smooth = true) {
    const root = scrollRef.current
    const el = root?.querySelector(`[data-section="${id}"]`)
    if (!root || !el) return
    pickedSectionRef.current = id
    root.scrollTo({ top: el.offsetTop - 16, behavior: smooth ? 'smooth' : 'auto' })
    setActiveSection(id)
  }

  function releasePickedSection() {
    pickedSectionRef.current = ''
  }

  useEffect(() => {
    if (focusSection) scrollToSection(focusSection, false)
  }, [focusSection])

  function handleScroll() {
    const root = scrollRef.current
    if (!root) return
    if (pickedSectionRef.current) {
      setActiveSection(pickedSectionRef.current)
      return
    }
    const sections = Array.from(root.querySelectorAll('[data-section]'))
    if (root.scrollTop + root.clientHeight >= root.scrollHeight - 4) {
      setActiveSection(sections[sections.length - 1]?.dataset.section ?? SECTIONS[0].id)
      return
    }
    let current = sections[0]?.dataset.section ?? SECTIONS[0].id
    for (const section of sections) {
      if (section.offsetTop - root.scrollTop <= 48) current = section.dataset.section
    }
    setActiveSection(current)
  }

  return (
    <div className="settings-view">
      <nav className="settings-nav" aria-label="หมวดการตั้งค่า">
        <h1 className="view-title">ตั้งค่า</h1>
        {SECTIONS.map((section) => (
          <button
            key={section.id}
            type="button"
            className={`settings-nav-item${activeSection === section.id ? ' is-active' : ''}`}
            onClick={() => scrollToSection(section.id)}
          >
            <Icon name={section.icon} size={16} />
            <span className="truncate">{section.label}</span>
          </button>
        ))}
      </nav>

      <div
        className="settings-scroll"
        ref={scrollRef}
        onScroll={handleScroll}
        onWheel={releasePickedSection}
        onPointerDown={releasePickedSection}
        onKeyDown={releasePickedSection}
      >
        <div className="settings-content">
          {runtimeInfo?.configLoadDegraded && (
            <InfoBar tone="warning" title="อ่านไฟล์ config.json ไม่สำเร็จ — อยู่ในโหมดป้องกันการเขียนทับ">
              {runtimeInfo.configLoadError ||
                'โปรแกรมใช้ค่าเริ่มต้นชั่วคราวและบล็อกการบันทึกทับ config.json เพื่อไม่ให้การตั้งค่าเดิมสูญหาย กรุณาปิดโปรแกรม ตรวจสอบไฟล์ config.json หรือสิทธิ์เข้าถึง แล้วเปิดใหม่'}
            </InfoBar>
          )}
          <SettingsGroup id="appearance" icon="contrast" title="ลักษณะที่ปรากฏ">
            <SettingRow title="ธีมของโปรแกรม" description="ตามระบบจะเปลี่ยนตามโหมดสีของ Windows อัตโนมัติ">
              <Segmented
                label="ธีมของโปรแกรม"
                value={themePreference}
                options={THEME_OPTIONS}
                onChange={onThemeChange}
              />
            </SettingRow>
          </SettingsGroup>

          <SettingsGroup
            id="operator"
            icon="user"
            title="ผู้บันทึกและสถานี"
            description="ฝังลงในภาพทุกเฟรมและบันทึกใน metadata ของคลิป"
          >
            <SettingRow title="ผู้บันทึก" description="ชื่อหรือรหัสพนักงานที่แพ็กสินค้า" htmlFor="operator-input">
              <input
                id="operator-input"
                className="input"
                value={operator}
                disabled={busyRecording}
                maxLength={64}
                onChange={(event) => onOperatorChange(event.target.value)}
                placeholder="ชื่อ/รหัสพนักงาน"
                autoComplete="off"
              />
            </SettingRow>
            <SettingRow title="สถานี" description="รหัสโต๊ะแพ็ก" htmlFor="station-input">
              <input
                id="station-input"
                className="input"
                value={station}
                disabled={busyRecording}
                maxLength={64}
                onChange={(event) => onStationChange(event.target.value)}
                placeholder="PACK-01"
                autoComplete="off"
              />
            </SettingRow>
          </SettingsGroup>

          <CameraSettings
            camera={camera}
            preview={preview}
            lockCamera={lockCamera}
            runtimeInfo={runtimeInfo}
            onRuntimeInfo={onRuntimeInfo}
          />

          <SettingsGroup
            id="worksite"
            icon="globe"
            title="เว็บงาน"
            description="บันทึกหลายเว็บงานเพื่อสลับใช้คู่กับกล้อง และจัดการนโยบายโดเมนที่อนุญาต"
          >
            <WorkSiteSettings
              url={workUrl}
              workSites={workSites}
              restrictHosts={restrictWorkHosts}
              allowedHosts={allowedWorkHosts}
              onSaveSettings={onSaveWorkSiteSettings}
              onSelectUrl={onSelectWorkUrl}
            />
          </SettingsGroup>

          <StorageSettings
            runtimeInfo={runtimeInfo}
            onRuntimeInfo={onRuntimeInfo}
            locked={busyRecording}
            resolutionId={camera.resolutionId}
            fps={camera.fps}
            videoQuality={runtimeInfo?.videoQuality || 'balanced'}
            onVideoDirChanged={onVideoDirChanged}
            onOpenedExternal={onOpenedExternal}
          />

          <PolicySettings
            runtimeInfo={runtimeInfo}
            onRuntimeInfo={onRuntimeInfo}
            locked={busyRecording}
          />

          <AppMaintenanceSettings
            appVersion={runtimeInfo?.appVersion || ''}
            uninstallMethod={runtimeInfo?.uninstallMethod || 'unsupported'}
            recording={recording}
            saving={saving}
            onLaunchUninstall={launchUninstaller}
            recoveredFiles={runtimeInfo?.recoveredFiles ?? 0}
            videoDir={runtimeInfo?.videoDir || ''}
            logDir={runtimeInfo?.logDir || ''}
            onOpenLicense={onOpenLicense}
            updateInfo={updateInfo}
            updateChecking={updateChecking}
            updating={updating}
            updateProgress={updateProgress}
            updateMessage={updateMessage}
            updateCheckedManually={updateCheckedManually}
            updateRepo={runtimeInfo?.updateRepo || ''}
            hasUpdateToken={Boolean(runtimeInfo?.hasUpdateToken)}
            inAppUpdateEnabled={runtimeInfo?.inAppUpdateEnabled}
            updateRepoReadOnly={runtimeInfo?.updateRepoReadOnly}
            onRuntimeInfo={onRuntimeInfo}
            onCheckForUpdate={onCheckForUpdate}
            onInstallUpdate={onInstallUpdate}
          />

          <IssueReportSettings
            runtimeInfo={runtimeInfo}
            onRuntimeInfo={onRuntimeInfo}
            onOpenReport={onOpenReport}
          />
        </div>
      </div>
    </div>
  )
}

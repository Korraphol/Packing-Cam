import { useEffect, useRef, useState } from 'react'
import Icon from './Icon.jsx'

const RETRY_DELAY_MS = 2000

function PreviewImage({ src, onError }) {
  const imgRef = useRef(null)

  useEffect(() => {
    const img = imgRef.current
    // Detaching an <img> does not always abort a multipart MJPEG response; drop the
    // src explicitly so the media server's limited preview slots are freed on unmount.
    // Only when really detached: StrictMode re-runs effects on the same live element.
    return () => {
      if (img && !img.isConnected) img.removeAttribute('src')
    }
  }, [])

  return (
    <img
      ref={imgRef}
      src={src}
      alt="ภาพจากกล้องแพ็กสินค้า"
      className="camera-video"
      draggable="false"
      onError={onError}
    />
  )
}

export default function CameraPreview({
  previewUrl = '',
  ready,
  error,
  onReconnect = null,
  reconnecting = false,
  recording = false,
  saving = false,
  elapsedText = '',
  formatLabel = '',
}) {
  const [attempt, setAttempt] = useState(0)
  const [streamFailed, setStreamFailed] = useState(false)
  const showStream = Boolean(previewUrl && ready)

  useEffect(() => {
    setStreamFailed(false)
  }, [previewUrl, ready])

  // A refused/dropped preview stream (e.g. all preview slots busy) is retried with a new
  // request instead of leaving a broken image on screen.
  useEffect(() => {
    if (!streamFailed || !showStream) return undefined
    const timer = setTimeout(() => {
      setStreamFailed(false)
      setAttempt((value) => value + 1)
    }, RETRY_DELAY_MS)
    return () => clearTimeout(timer)
  }, [streamFailed, showStream])

  const src = attempt ? `${previewUrl}?retry=${attempt}` : previewUrl

  return (
    <div className={`camera-frame${recording ? ' is-recording' : ''}`}>
      {showStream && !streamFailed ? (
        <PreviewImage key={src} src={src} onError={() => setStreamFailed(true)} />
      ) : (
        <div className="camera-video camera-placeholder" aria-hidden="true">
          <Icon name="camera" size={36} strokeWidth={1.25} />
        </div>
      )}

      {(recording || saving) && (
        <div className={`camera-badge camera-badge-rec${saving ? ' is-saving' : ''}`}>
          <span className="rec-dot" aria-hidden="true" />
          {saving ? 'กำลังบันทึกไฟล์' : `REC ${elapsedText}`}
        </div>
      )}
      {ready && formatLabel && <div className="camera-badge camera-badge-format">{formatLabel}</div>}

      {!ready && !error && (
        <div className="camera-overlay">
          <span className="spinner" aria-hidden="true" />
          <span>กำลังเปิดกล้อง...</span>
        </div>
      )}
      {ready && streamFailed && (
        <div className="camera-overlay">
          <span className="spinner" aria-hidden="true" />
          <span>กำลังเชื่อมต่อภาพตัวอย่างใหม่...</span>
        </div>
      )}
      {!ready && error && (
        <div className="camera-overlay camera-overlay-error">
          <Icon name="warning" size={22} />
          <span className="camera-overlay-text">{error}</span>
          {onReconnect && (
            <button
              type="button"
              className="btn btn-sm"
              disabled={reconnecting}
              onClick={onReconnect}
            >
              <Icon name="refresh" size={14} />
              {reconnecting ? 'กำลังเชื่อมต่อ...' : 'เชื่อมต่อกล้องใหม่'}
            </button>
          )}
        </div>
      )}
    </div>
  )
}

import { useRef, useState } from 'react'
import { exportVideoAs, openVideoInExplorer, verifyVideoIntegrity } from '../lib/api.js'
import {
  formatBytes,
  formatDateTime,
  formatElapsed,
  formatVideoFormat,
} from '../lib/format.js'
import { isMissingClipError } from '../lib/historySync.js'
import { describeRecordSignature } from '../lib/recordingStatus.js'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'

// Player + properties + actions for one clip. The parent keys it by `video.file`, so
// verification results and messages never leak from one clip to another.
export default function VideoDetail({
  video,
  onTogglePin,
  onClipMissing = null,
  onPlaybackError = null,
  onOpenedExternal = null,
}) {
  const [verifyResult, setVerifyResult] = useState(null)
  const [verifying, setVerifying] = useState(false)
  const [pinBusy, setPinBusy] = useState(false)
  const [message, setMessage] = useState(null)
  const [playbackError, setPlaybackError] = useState('')
  const [videoReloadKey, setVideoReloadKey] = useState(0)
  const playbackCheckPendingRef = useRef(false)

  const signature = verifyResult?.recordSignature
    ? describeRecordSignature(verifyResult.recordSignature)
    : null

  function handleActionError(err) {
    if (isMissingClipError(err) && onClipMissing) {
      onClipMissing(video)
      return
    }
    setMessage({ tone: 'error', text: err.message })
  }

  async function handleVideoError() {
    if (playbackCheckPendingRef.current) return
    playbackCheckPendingRef.current = true
    try {
      const status = onPlaybackError ? await onPlaybackError(video) : 'present'
      if (status !== 'missing') {
        setPlaybackError(
          'ไม่สามารถเล่นไฟล์วิดีโอนี้ได้ กรุณาลองโหลดใหม่หรือตรวจสอบไฟล์ด้วยปุ่ม ตรวจ SHA-256',
        )
      }
    } catch {
      setPlaybackError(
        'ไม่สามารถเล่นไฟล์วิดีโอนี้ได้ กรุณาลองโหลดใหม่หรือตรวจสอบไฟล์ด้วยปุ่ม ตรวจ SHA-256',
      )
    } finally {
      playbackCheckPendingRef.current = false
    }
  }

  async function handleExport() {
    setMessage(null)
    try {
      const savedPath = await exportVideoAs(video.file)
      if (savedPath) {
        setMessage({ tone: 'success', text: `ส่งออกคลิปไปที่ ${savedPath} แล้ว` })
      }
    } catch (err) {
      handleActionError(err)
    }
  }

  async function handleVerify() {
    setVerifying(true)
    setMessage(null)
    try {
      setVerifyResult(await verifyVideoIntegrity(video.file))
    } catch (err) {
      setVerifyResult(null)
      handleActionError(err)
    } finally {
      setVerifying(false)
    }
  }

  async function handlePin() {
    setPinBusy(true)
    setMessage(null)
    try {
      await onTogglePin(video)
    } catch (err) {
      handleActionError(err)
    } finally {
      setPinBusy(false)
    }
  }

  function handleExplorer() {
    setMessage(null)
    void openVideoInExplorer(video.file)
      .then(() => onOpenedExternal?.())
      .catch((err) => handleActionError(err))
  }

  const properties = [
    ['เริ่มบันทึก', formatDateTime(video.created_at)],
    ['จบบันทึก', video.ended_at ? formatDateTime(video.ended_at) : '-'],
    ['ความยาว', formatElapsed(video.duration_ms)],
    ['ขนาดไฟล์', formatBytes(video.bytes)],
    ['รูปแบบวิดีโอ', formatVideoFormat(video) || '-'],
    ['ผู้บันทึก', video.operator || '-'],
    ['สถานี', video.station || '-'],
  ]

  return (
    <div className="video-detail">
      <div className="video-stage">
        {video.url ? (
          <video
            key={`${video.url}#${videoReloadKey}`}
            src={video.url}
            controls
            playsInline
            preload="metadata"
            onLoadedMetadata={() => setPlaybackError('')}
            onError={() => void handleVideoError()}
          />
        ) : (
          <div className="video-stage-empty">
            <Icon name="play" size={28} />
            <span>ไม่สามารถโหลดไฟล์วิดีโอนี้</span>
          </div>
        )}
      </div>

      <div className="video-detail-head">
        <div className="video-detail-title">
          <h2 className="selectable">{video.order}</h2>
          {video.pinned && (
            <span className="tag tag-accent">
              <Icon name="pin" size={12} />
              ปักหมุด
            </span>
          )}
        </div>
        <p className="text-secondary">{formatDateTime(video.created_at)}</p>
      </div>

      {video.file && (
        <div className="command-bar">
          <button type="button" className="btn btn-sm" onClick={() => void handleExport()}>
            <Icon name="save" size={15} />
            ส่งออก...
          </button>
          <button
            type="button"
            className="btn btn-sm"
            disabled={verifying}
            onClick={() => void handleVerify()}
          >
            <Icon name="shield" size={15} />
            {verifying ? 'กำลังตรวจ...' : 'ตรวจ SHA-256'}
          </button>
          {typeof video.id === 'number' && (
            <button
              type="button"
              className={`btn btn-sm${video.pinned ? ' is-checked' : ''}`}
              aria-pressed={Boolean(video.pinned)}
              disabled={pinBusy}
              onClick={() => void handlePin()}
            >
              <Icon name="pin" size={15} />
              {video.pinned ? 'เลิกปักหมุด' : 'ปักหมุดกันลบ'}
            </button>
          )}
          <button type="button" className="btn btn-sm" onClick={handleExplorer}>
            <Icon name="folder" size={15} />
            เปิดใน Explorer
          </button>
        </div>
      )}

      <div className="stack-sm">
        {playbackError && (
          <InfoBar
            tone="warning"
            onDismiss={() => setPlaybackError('')}
            action={
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => {
                  setPlaybackError('')
                  setVideoReloadKey((k) => k + 1)
                }}
              >
                ลองใหม่
              </button>
            }
          >
            {playbackError}
          </InfoBar>
        )}
        {verifyResult && (
          <InfoBar tone={verifyResult.valid ? 'success' : 'error'}>
            {verifyResult.valid
              ? 'ไฟล์สมบูรณ์ — SHA-256 ตรงกับที่บันทึกไว้'
              : 'คำเตือน: ไฟล์ถูกแก้ไขหรือไม่ตรงกับ SHA-256 เดิม'}
          </InfoBar>
        )}
        {signature && (
          <InfoBar tone={signature.tone}>{signature.text}</InfoBar>
        )}
        {message && (
          <InfoBar tone={message.tone} onDismiss={() => setMessage(null)}>
            {message.text}
          </InfoBar>
        )}
      </div>

      <dl className="property-list">
        {properties.map(([label, value]) => (
          <div className="property-row" key={label}>
            <dt>{label}</dt>
            <dd className="selectable">{value}</dd>
          </div>
        ))}
        {video.file && (
          <div className="property-row">
            <dt>ไฟล์</dt>
            <dd className="selectable mono">{video.file}</dd>
          </div>
        )}
        {video.sha256 && (
          <div className="property-row">
            <dt>SHA-256</dt>
            <dd className="selectable mono hash">{video.sha256}</dd>
          </div>
        )}
      </dl>
    </div>
  )
}

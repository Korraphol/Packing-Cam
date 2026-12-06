import { useRef, useState } from 'react'
import { exportVideoAs, openVideoInExplorer, verifyVideoIntegrity } from '../lib/api.js'
import {
  formatBytes,
  formatDateTime,
  formatElapsed,
  formatVideoFormat,
} from '../lib/format.js'
import { isMissingClipError } from '../lib/historySync.js'
import { describeRecordSignature, describeVideoOrigin } from '../lib/recordingStatus.js'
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
  const originBadge = describeVideoOrigin(video.origin)
  const exportBlocked = Boolean(
    video.missing || signature?.blocksExport || (verifyResult && !verifyResult.valid),
  )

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
    ...(originBadge ? [['ที่มา', originBadge.label]] : []),
  ]

  return (
    <div className="video-detail">
      <div className="video-stage">
        {video.url && !video.missing ? (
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
            <Icon name={video.missing ? 'warning' : 'play'} size={28} />
            <span>{video.missing ? 'ไม่พบไฟล์วิดีโอในดิสก์' : 'ไม่สามารถโหลดไฟล์วิดีโอนี้'}</span>
          </div>
        )}
      </div>

      <div className="video-detail-head">
        <div className="video-detail-title">
          <h2 className="selectable">{video.order}</h2>
          {video.missing && <span className="tag tag-warning">ไม่พบไฟล์ในดิสก์</span>}
          {originBadge && (
            <span
              className={`tag${originBadge.tone === 'info' ? ' tag-info' : ''}`}
              title={originBadge.title}
            >
              {originBadge.label}
            </span>
          )}
          {signature && (
            <span
              className={`tag${
                signature.tone === 'error'
                  ? ' tag-danger'
                  : signature.tone === 'warning'
                    ? ' tag-warning'
                    : signature.tone === 'success'
                      ? ' tag-success'
                      : ' tag-info'
              }`}
            >
              {signature.badgeLabel}
            </span>
          )}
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
          <button
            type="button"
            className="btn btn-sm"
            disabled={exportBlocked}
            title={
              signature?.blocksExport
                ? 'ไม่อนุญาตให้ส่งออกเนื่องจากลายเซ็นข้อมูลไม่ถูกต้อง'
                : video.missing
                  ? 'ไม่พบไฟล์ต้นฉบับในดิสก์'
                  : undefined
            }
            onClick={() => void handleExport()}
          >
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
        {video.missing && (
          <InfoBar tone="warning" title="ไม่พบไฟล์ในดิสก์">
            ไม่พบไฟล์วิดีโอนี้ในโฟลเดอร์เก็บวิดีโอ (อาจถูกลบ ย้ายออก หรือไดรฟ์ไม่ได้เชื่อมต่อ)
          </InfoBar>
        )}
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
          <InfoBar tone={signature.tone} title={signature.badgeLabel}>
            {signature.text}
          </InfoBar>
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

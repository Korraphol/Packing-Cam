import { useState } from 'react'
import { formatClipTime, formatElapsed } from '../lib/format.js'
import CameraPreview from './CameraPreview.jsx'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'

function scanCardState({ phase, ready }) {
  if (phase === 'recording') return 'recording'
  if (phase === 'starting' || phase === 'stopping') return 'busy'
  return ready ? 'ready' : 'waiting'
}

export default function CapturePanel({
  preview,
  phase,
  ready,
  queuedOrder = '',
  banner,
  elapsedText,
  maxRecordingText,
  scanValue,
  onScanChange,
  onScanSubmit,
  scanInputRef,
  onStop,
  onCancelQueued = null,
  notice,
  onDismissNotice,
  error,
  onDismissError,
  lowDiskText,
  operator,
  station,
  onEditOperator,
  recent,
  lastVideoFile,
  onOpenVideo,
  onShowAll,
}) {
  const [capsLockActive, setCapsLockActive] = useState(false)
  const recording = phase === 'recording'
  const saving = phase === 'stopping'
  const state = scanCardState({ phase, ready })

  let label = banner.label
  let order = banner.order
  let hint = banner.hint
  if (state === 'waiting') {
    label = 'รอกล้อง'
    order = 'กล้องยังไม่พร้อม'
    hint = 'เมื่อกล้องพร้อมแล้ว ยิงบาร์โค้ด/QR เพื่อเริ่มบันทึก'
  }
  if (recording) {
    hint = ['สแกนอีกครั้งเพื่อจบคลิป', maxRecordingText].filter(Boolean).join(' · ')
  }

  function updateCapsLockState(event) {
    if (typeof event.getModifierState === 'function') {
      setCapsLockActive(Boolean(event.getModifierState('CapsLock')))
    }
  }

  return (
    <aside className="capture-pane" aria-label="กล้องและการสแกน">
      <header className="pane-header">
        <h2 className="pane-title">กล้อง</h2>
        <button
          type="button"
          className="btn btn-subtle btn-sm operator-chip"
          title="เปลี่ยนผู้บันทึก/สถานีในหน้าตั้งค่า"
          onClick={onEditOperator}
        >
          <Icon name="user" size={14} />
          <span className="truncate">
            {operator || 'ไม่ระบุผู้บันทึก'} · {station || '-'}
          </span>
        </button>
      </header>

      <div className="capture-scroll">
        <CameraPreview {...preview} recording={recording} saving={saving} elapsedText={elapsedText} />

        <div className={`scan-card is-${state}`} aria-live="polite">
          <div className="scan-card-top">
            <span className="scan-label">
              <span className="scan-dot" aria-hidden="true" />
              {label}
            </span>
            {recording && <span className="scan-timer">{elapsedText}</span>}
          </div>
          <p className={`scan-order${recording || phase !== 'idle' ? ' is-code' : ''}`}>{order}</p>
          {hint && <p className="scan-hint">{hint}</p>}
          {(recording || saving) && (
            <button
              className="btn btn-danger btn-lg scan-stop"
              type="button"
              disabled={saving}
              onClick={onStop}
            >
              {saving ? <span className="spinner spinner-sm" aria-hidden="true" /> : <Icon name="stop" size={14} />}
              {saving ? 'กำลังบันทึกไฟล์...' : 'จบคลิป'}
            </button>
          )}
          {queuedOrder && onCancelQueued && (
            <button
              className="btn btn-sm scan-cancel-queue"
              type="button"
              onClick={onCancelQueued}
            >
              <Icon name="close" size={14} />
              ยกเลิกออเดอร์ที่รอ
            </button>
          )}
        </div>

        <form
          className="scan-form"
          onSubmit={(event) => {
            event.preventDefault()
            onScanSubmit({ capsLockOn: capsLockActive })
          }}
        >
          <label className="scan-input">
            <Icon name="barcode" size={18} />
            <input
              ref={scanInputRef}
              value={scanValue}
              onChange={(event) => onScanChange(event.target.value)}
              onKeyDown={updateCapsLockState}
              onKeyUp={updateCapsLockState}
              placeholder="ยิงบาร์โค้ด/QR หรือพิมพ์เลขออเดอร์"
              aria-label="เลขออเดอร์"
              autoComplete="off"
              spellCheck="false"
              autoFocus
            />
          </label>
          <button className="btn btn-accent btn-lg" type="submit">
            สแกน
          </button>
        </form>

        {(lowDiskText || capsLockActive || notice || (error && ready)) && (
          <div className="stack-sm">
            {lowDiskText && <InfoBar tone="warning">{lowDiskText}</InfoBar>}
            {capsLockActive && (
              <InfoBar tone="warning">
                เปิด Caps Lock อยู่ — อาจทำให้ตัวพิมพ์ใหญ่/เล็กของรหัสที่สแกนคลาดเคลื่อน
              </InfoBar>
            )}
            {notice && (
              <InfoBar tone="warning" onDismiss={onDismissNotice}>
                {notice}
              </InfoBar>
            )}
            {error && ready && (
              <InfoBar tone="error" onDismiss={onDismissError}>
                {error}
              </InfoBar>
            )}
          </div>
        )}

        <section className="recent-section">
          <header className="section-header">
            <h3>คลิปล่าสุด</h3>
            <button type="button" className="btn btn-subtle btn-sm" onClick={onShowAll}>
              ดูทั้งหมด
              <Icon name="chevronRight" size={14} />
            </button>
          </header>
          {recent.length ? (
            <ul className="recent-list">
              {recent.map((item) => (
                <li key={item.file}>
                  <button
                    type="button"
                    className="recent-item"
                    title="เปิดดูคลิปนี้"
                    onClick={() => onOpenVideo(item)}
                  >
                    <span className="recent-main">
                      <span className="recent-order truncate">{item.order}</span>
                      {item.file === lastVideoFile && <span className="tag tag-success">ใหม่</span>}
                      {item.pinned && (
                        <span className="pin-mark" title="ปักหมุดกันลบ">
                          <Icon name="pin" size={12} />
                        </span>
                      )}
                    </span>
                    <span className="recent-meta">
                      {formatClipTime(item.created_at)} · {formatElapsed(item.duration_ms)}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <p className="text-secondary recent-empty">ยังไม่มีคลิป</p>
          )}
        </section>
      </div>
    </aside>
  )
}

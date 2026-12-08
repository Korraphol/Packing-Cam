import { formatFreeSpace, formatVideoFormat } from '../lib/format.js'
import { formatRemainingHours } from '../lib/recordingStatus.js'

export default function StatusBar({
  cameraState,
  statusText,
  cameraSource,
  actualVideo,
  station,
  operator,
  diskFreeBytes,
  resolutionId,
  fps = 30,
  videoQuality = 'balanced',
  lowDisk = false,
  appVersion = '',
  updateInfo = null,
  onOpenUpdates = null,
  onOpenLicense,
}) {
  const format = formatVideoFormat(actualVideo)
  const remaining =
    typeof diskFreeBytes === 'number'
      ? formatRemainingHours(diskFreeBytes, resolutionId, fps, videoQuality)
      : ''

  return (
    <footer className="status-bar">
      <div className="status-group status-group-main">
        <div className={`status-item status-camera is-${cameraState}`} title="สถานะกล้อง">
          <span className="status-dot" aria-hidden="true" />
          <span className="status-text status-item-text">{statusText}</span>
        </div>
        <div className="status-item status-muted">
          <span className="status-item-text">
            {cameraSource === 'cctv' ? 'CCTV' : 'USB'}
            {format ? ` · ${format}` : ''}
          </span>
        </div>
        <div className="status-item" title="สถานี · ผู้บันทึก">
          <span className="status-item-text">
            {station || 'ไม่ระบุสถานี'} ·{' '}
            {operator ? operator : <span className="text-warning">ยังไม่ระบุผู้บันทึก</span>}
          </span>
        </div>
      </div>

      <div className="status-group status-group-meta">
        {typeof diskFreeBytes === 'number' && (
          <div
            className={`status-item${lowDisk ? ' text-warning' : ' status-muted'}`}
            title="พื้นที่ว่างในโฟลเดอร์เก็บวิดีโอ"
          >
            <span className="status-item-text">
              ดิสก์ว่าง {formatFreeSpace(diskFreeBytes)}
              {remaining ? ` (${remaining})` : ''}
            </span>
          </div>
        )}
        <div className="status-item status-muted status-fixed">
          <span className="status-item-text">{appVersion ? `v${appVersion}` : 'Packing Cam'}</span>
        </div>
        {updateInfo?.updateAvailable && onOpenUpdates && (
          <button
            type="button"
            className="status-update-pill"
            onClick={onOpenUpdates}
            title="มีเวอร์ชันใหม่พร้อมติดตั้ง — คลิกเพื่ออัปเดต"
          >
            มีอัปเดต v{updateInfo.latestVersion}
          </button>
        )}
        <div className="status-item status-muted status-credit">
          <span className="status-item-text">
            © 2026 Korraphol Dararattanasilp · All rights reserved
          </span>
        </div>
        <button type="button" className="status-link" onClick={onOpenLicense}>
          License
        </button>
      </div>
    </footer>
  )
}

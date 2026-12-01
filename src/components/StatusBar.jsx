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
  lowDisk = false,
  appVersion = '',
  updateInfo = null,
  onOpenUpdates = null,
  onOpenLicense,
}) {
  const format = formatVideoFormat(actualVideo)
  const remaining =
    typeof diskFreeBytes === 'number' ? formatRemainingHours(diskFreeBytes, resolutionId) : ''

  return (
    <footer className="status-bar">
      <div className={`status-item status-camera is-${cameraState}`} title="สถานะกล้อง">
        <span className="status-dot" aria-hidden="true" />
        <span className="status-text">{statusText}</span>
      </div>
      <div className="status-item status-muted">
        {cameraSource === 'cctv' ? 'CCTV' : 'USB'}
        {format ? ` · ${format}` : ''}
      </div>
      <div className="status-item" title="สถานี · ผู้บันทึก">
        {station || 'ไม่ระบุสถานี'} ·{' '}
        {operator ? operator : <span className="text-warning">ยังไม่ระบุผู้บันทึก</span>}
      </div>

      <div className="status-spacer" />

      {typeof diskFreeBytes === 'number' && (
        <div
          className={`status-item${lowDisk ? ' text-warning' : ' status-muted'}`}
          title="พื้นที่ว่างในโฟลเดอร์เก็บวิดีโอ"
        >
          ดิสก์ว่าง {formatFreeSpace(diskFreeBytes)}
          {remaining ? ` (${remaining})` : ''}
        </div>
      )}
      <div className="status-item status-muted">
        {appVersion ? `v${appVersion}` : 'Packing Cam'}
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
        © 2026 Korraphol Dararattanasilp · All rights reserved
      </div>
      <button type="button" className="status-link" onClick={onOpenLicense}>
        License
      </button>
    </footer>
  )
}

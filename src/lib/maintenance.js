export function formatBytes(bytes) {
  if (typeof bytes !== 'number' || !Number.isFinite(bytes) || bytes < 0) {
    return '0 B'
  }
  if (bytes < 1024) return `${Math.round(bytes)} B`
  const kb = bytes / 1024
  if (kb < 1024) return `${kb.toFixed(1)} KB`
  const mb = kb / 1024
  if (mb < 1024) return `${mb.toFixed(1)} MB`
  const gb = mb / 1024
  return `${gb.toFixed(2)} GB`
}

export function formatUpdateProgress(progress) {
  if (!progress || typeof progress !== 'object') return ''
  switch (progress.stage) {
    case 'downloading': {
      const dl = formatBytes(progress.downloaded)
      if (typeof progress.total === 'number' && progress.total > 0) {
        const total = formatBytes(progress.total)
        const pct = typeof progress.percent === 'number' ? `${progress.percent}%` : ''
        return `กำลังดาวน์โหลดอัปเดต ${dl} / ${total}${pct ? ` (${pct})` : ''}`
      }
      return `กำลังดาวน์โหลดอัปเดต ${dl}...`
    }
    case 'installing':
      return 'กำลังติดตั้งอัปเดต...'
    case 'restarting':
      return 'กำลังรีสตาร์ตโปรแกรม...'
    case 'error':
      return 'การอัปเดตถูกยกเลิกหรือเกิดข้อผิดพลาด'
    default:
      return ''
  }
}

export function describeUninstallMethod(method) {
  switch (method) {
    case 'nsis':
      return 'ตัวถอนการติดตั้ง NSIS (uninstall.exe)'
    case 'msi':
      return 'Windows Installer (MSI)'
    case 'windows-settings':
      return 'Windows Apps & Features'
    default:
      return 'รองรับเฉพาะบน Windows 10/11'
  }
}

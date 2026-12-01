import { formatBytes } from './format.js'

export function describeUpdateProgress(progress) {
  if (!progress || typeof progress !== 'object') {
    return { text: 'กำลังเตรียมอัปเดต...', percent: null }
  }
  const { stage, downloadedBytes = 0, totalBytes = null, percent = null } = progress

  switch (stage) {
    case 'checking':
      return { text: 'กำลังตรวจสอบเวอร์ชันล่าสุด...', percent: null }
    case 'checksum':
      return { text: 'กำลังตรวจสอบค่า SHA256SUMS.txt...', percent: null }
    case 'downloading': {
      const pctText = typeof percent === 'number' ? ` ${percent}%` : ''
      const sizeText =
        typeof totalBytes === 'number' && totalBytes > 0
          ? ` (${formatBytes(downloadedBytes)} / ${formatBytes(totalBytes)})`
          : downloadedBytes > 0
            ? ` (${formatBytes(downloadedBytes)})`
            : ''
      return {
        text: `กำลังดาวน์โหลดตัวติดตั้ง...${pctText}${sizeText}`,
        percent: typeof percent === 'number' ? percent : null,
      }
    }
    case 'verifying':
      return { text: 'กำลังตรวจสอบความถูกต้องของไฟล์ (SHA-256)...', percent: 100 }
    case 'installing':
      return { text: 'กำลังเปิดตัวติดตั้งและปิดโปรแกรม...', percent: 100 }
    default:
      return { text: 'กำลังอัปเดต...', percent: typeof percent === 'number' ? percent : null }
  }
}

export function summarizeReleaseNotes(notes, maxLines = 4) {
  if (typeof notes !== 'string') return ''
  const lines = notes
    .split(/\r?\n/)
    .map((line) => line.replace(/^#{1,6}\s*/, '').replace(/^[-*]\s+/, '• ').trim())
    .filter(Boolean)
  if (!lines.length) return ''
  const clipped = lines.slice(0, maxLines)
  if (lines.length > maxLines) {
    clipped.push('…')
  }
  return clipped.join('\n')
}

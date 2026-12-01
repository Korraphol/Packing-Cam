const GB = 1024 * 1024 * 1024
const MB = 1024 * 1024

export function formatElapsed(ms) {
  const total = Math.max(0, Math.floor((Number(ms) || 0) / 1000))
  const hours = Math.floor(total / 3600)
  const minutes = Math.floor((total % 3600) / 60)
  const seconds = String(total % 60).padStart(2, '0')
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, '0')}:${seconds}`
  }
  return `${String(minutes).padStart(2, '0')}:${seconds}`
}

function toDate(value) {
  if (value === null || value === undefined || value === '') return null
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? null : date
}

export function formatDateTime(value) {
  const date = toDate(value)
  if (!date) return '-'
  return date.toLocaleString('th-TH', { dateStyle: 'short', timeStyle: 'medium' })
}

export function formatDateShort(value) {
  const date = toDate(value)
  if (!date) return '-'
  return date.toLocaleString('th-TH', { dateStyle: 'short', timeStyle: 'short' })
}

export function formatTime(value) {
  const date = toDate(value)
  if (!date) return '-'
  return date.toLocaleTimeString('th-TH', { hour: '2-digit', minute: '2-digit' })
}

// Recent-clip lists: time only for today's clips, date + time otherwise.
export function formatClipTime(value, now = new Date()) {
  const date = toDate(value)
  if (!date) return '-'
  return date.toDateString() === now.toDateString() ? formatTime(date) : formatDateShort(date)
}

export function formatBytes(bytes) {
  const value = Number(bytes)
  if (!Number.isFinite(value) || value < 0) return '-'
  if (value >= GB) return `${(value / GB).toFixed(2)} GB`
  if (value >= MB) return `${(value / MB).toFixed(1)} MB`
  if (value >= 1024) return `${Math.round(value / 1024)} KB`
  return `${Math.round(value)} B`
}

export function formatFreeSpace(bytes) {
  if (typeof bytes !== 'number' || !Number.isFinite(bytes)) return ''
  return `${(bytes / GB).toFixed(1)} GB`
}

export function formatVideoFormat(video) {
  if (!video) return ''
  const width = Number(video.width)
  const height = Number(video.height)
  if (!width || !height) return ''
  const fpsValue = Number(video.fps ?? video.frameRate)
  const fps = Number.isFinite(fpsValue) && fpsValue > 0 ? ` · ${Math.round(fpsValue)} fps` : ''
  return `${width}×${height}${fps}`
}

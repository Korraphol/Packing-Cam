export const WEEKDAY_LABELS = ['อา', 'จ', 'อ', 'พ', 'พฤ', 'ศ', 'ส']

const THAI_MONTHS = [
  'มกราคม',
  'กุมภาพันธ์',
  'มีนาคม',
  'เมษายน',
  'พฤษภาคม',
  'มิถุนายน',
  'กรกฎาคม',
  'สิงหาคม',
  'กันยายน',
  'ตุลาคม',
  'พฤศจิกายน',
  'ธันวาคม',
]

function parseMonthParts(monthKey) {
  const match = /^(\d{4})-(\d{2})$/.exec(String(monthKey ?? '').trim())
  if (!match) return null
  const year = Number(match[1])
  const month = Number(match[2])
  if (month < 1 || month > 12) return null
  return { year, month }
}

export function formatMonthLabel(monthKey) {
  const parts = parseMonthParts(monthKey)
  if (!parts) return String(monthKey ?? '')
  return `${THAI_MONTHS[parts.month - 1]} ${parts.year} (${monthKey})`
}

export function monthDateRange(monthKey) {
  const parts = parseMonthParts(monthKey)
  if (!parts) return { from: '', to: '' }
  const daysInMonth = new Date(parts.year, parts.month, 0).getDate()
  const mm = String(parts.month).padStart(2, '0')
  const dd = String(daysInMonth).padStart(2, '0')
  return {
    from: `${parts.year}-${mm}-01`,
    to: `${parts.year}-${mm}-${dd}`,
  }
}

export function formatCompactBytes(bytes) {
  if (typeof bytes !== 'number' || !Number.isFinite(bytes) || bytes < 0) return '0 MB'
  const gb = bytes / (1024 * 1024 * 1024)
  if (gb >= 1) return `${gb.toFixed(2)} GB`
  const mb = bytes / (1024 * 1024)
  return `${mb.toFixed(1)} MB`
}

export function buildMonthGrid(monthKey, days = []) {
  const parts = parseMonthParts(monthKey)
  if (!parts) {
    return { monthKey: '', label: '', leadingBlanks: 0, cells: [] }
  }
  const { year, month } = parts
  const daysInMonth = new Date(year, month, 0).getDate()
  const leadingBlanks = new Date(year, month - 1, 1).getDay()
  const mm = String(month).padStart(2, '0')

  const dayLookup = new Map()
  for (const item of days) {
    if (item && typeof item.date === 'string') {
      dayLookup.set(item.date, item)
    }
  }

  const cells = []
  for (let day = 1; day <= daysInMonth; day += 1) {
    const dd = String(day).padStart(2, '0')
    const dateKey = `${year}-${mm}-${dd}`
    const info = dayLookup.get(dateKey)
    const count = info?.count ?? 0
    const bytes = info?.bytes ?? 0
    cells.push({
      day,
      dateKey,
      count,
      bytes,
      hasVideos: count > 0,
    })
  }

  return {
    monthKey,
    label: formatMonthLabel(monthKey),
    leadingBlanks,
    cells,
  }
}

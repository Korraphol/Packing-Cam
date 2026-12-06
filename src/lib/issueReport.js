// Pure helpers for the problem-report dialog ("รายงานปัญหา"). The Rust backend collects
// logs / machine info, masks private data and posts the GitHub issue.

export const HEARTBEAT_INTERVAL_MS = 5000
export const PUBLIC_ISSUE_DISCLOSURE_TEXT =
  'รายงานนี้จะถูกเผยแพร่เป็นสาธารณะบน github.com ทุกคนบนอินเทอร์เน็ตสามารถอ่านได้'

const KINDS = {
  manual: {
    heading: 'รายงานปัญหา',
    intro: 'เล่าสิ่งที่เกิดขึ้น โปรแกรมจะแนบ log การทำงานและข้อมูลเครื่องให้อัตโนมัติ',
    defaultTitle: '',
    tone: 'info',
  },
  panic: {
    heading: 'โปรแกรมเกิดข้อผิดพลาดร้ายแรง',
    intro: 'ระบบตรวจพบข้อผิดพลาดภายในโปรแกรม ช่วยส่งรายงานเพื่อให้ผู้พัฒนาแก้ไขได้',
    defaultTitle: 'โปรแกรมเกิดข้อผิดพลาดร้ายแรง',
    tone: 'error',
  },
  startup_failure: {
    heading: 'เปิดโปรแกรมไม่สำเร็จในครั้งก่อน',
    intro: 'โปรแกรมเปิดไม่ขึ้นในการใช้งานครั้งก่อน ช่วยส่งรายงานเพื่อให้ผู้พัฒนาตรวจสอบ',
    defaultTitle: 'เปิดโปรแกรมไม่สำเร็จ',
    tone: 'error',
  },
  hang: {
    heading: 'โปรแกรมค้าง / ไม่ตอบสนอง',
    intro: 'ระบบตรวจพบว่าโปรแกรมหยุดตอบสนองไประยะหนึ่ง ช่วยบอกว่าตอนนั้นกำลังทำอะไรอยู่',
    defaultTitle: 'โปรแกรมค้าง ไม่ตอบสนอง',
    tone: 'warning',
  },
  unclean_exit: {
    heading: 'โปรแกรมปิดตัวเองโดยไม่ได้ตั้งใจ',
    intro:
      'การใช้งานครั้งก่อนจบลงโดยไม่ได้ปิดโปรแกรมตามปกติ (แครช ถูกปิดจาก Task Manager ไฟดับ หรือเครื่องรีสตาร์ท)',
    defaultTitle: 'โปรแกรมปิดตัวเองโดยไม่ได้ตั้งใจ',
    tone: 'warning',
  },
  ui_error: {
    heading: 'หน้าจอโปรแกรมเกิดข้อผิดพลาด',
    intro: 'ระบบตรวจพบข้อผิดพลาดบนหน้าจอโปรแกรม ช่วยส่งรายงานเพื่อให้ผู้พัฒนาแก้ไขได้',
    defaultTitle: 'หน้าจอโปรแกรมเกิดข้อผิดพลาด',
    tone: 'error',
  },
}

// Most severe first: the dialog headline follows the worst pending incident.
const KIND_PRIORITY = ['panic', 'startup_failure', 'hang', 'unclean_exit', 'ui_error']

export function describeReportKind(kind) {
  return KINDS[kind] ?? KINDS.manual
}

export function primaryIncidentKind(incidents) {
  if (!Array.isArray(incidents) || incidents.length === 0) return 'manual'
  const kinds = new Set(incidents.map((item) => item?.kind))
  return KIND_PRIORITY.find((kind) => kinds.has(kind)) ?? 'manual'
}

function isIncident(value) {
  return Boolean(value && typeof value === 'object' && typeof value.id === 'string' && value.id)
}

/** Adds or replaces (same id — e.g. a hang that recovered) incidents, oldest first. */
export function mergeIncidents(current, incoming) {
  const byId = new Map()
  for (const item of Array.isArray(current) ? current : []) {
    if (isIncident(item)) byId.set(item.id, item)
  }
  for (const item of Array.isArray(incoming) ? incoming : [incoming]) {
    if (isIncident(item)) byId.set(item.id, item)
  }
  return [...byId.values()].sort((a, b) => a.id.localeCompare(b.id))
}

export function removeIncidents(current, ids) {
  const drop = new Set(ids)
  return (Array.isArray(current) ? current : []).filter((item) => !drop.has(item?.id))
}

/** Incidents the user has not postponed with "ไว้ทีหลัง" yet. */
export function unsnoozedIncidents(incidents, snoozedIds) {
  const snoozed = snoozedIds instanceof Set ? snoozedIds : new Set(snoozedIds ?? [])
  return (Array.isArray(incidents) ? incidents : []).filter((item) => !snoozed.has(item?.id))
}

/**
 * The report pops up by itself only when it cannot swallow barcode scans: never on the
 * station tab, never while a clip is starting / recording / saving, nor over another dialog.
 */
export function canAutoOpenReport({
  busy = false,
  view = '',
  dialogOpen = false,
  otherModalOpen = false,
} = {}) {
  return view !== 'station' && !busy && !dialogOpen && !otherModalOpen
}

export function createReportId() {
  const randomUuid = globalThis.crypto?.randomUUID?.()
  if (typeof randomUuid === 'string' && randomUuid) {
    return randomUuid.slice(0, 80)
  }
  const timePart = Date.now().toString(36)
  const randPart = Math.random().toString(36).slice(2, 10)
  return `rpt-${timePart}-${randPart}`.slice(0, 80)
}

export function canSubmitIssueReport({ sending = false, publicConsent = false } = {}) {
  return !sending && Boolean(publicConsent)
}

export function requiresCustomEndpointConfirmation({
  nextEndpoint = '',
  savedEndpoint = '',
} = {}) {
  const next = String(nextEndpoint ?? '').trim()
  const saved = String(savedEndpoint ?? '').trim()
  return Boolean(next && next !== saved)
}

const MAX_CONTEXT_VALUE = 300

/** Flat `{ key: string }` map of UI state attached to the report (no empty values). */
export function buildReportContext(fields) {
  const out = {}
  for (const [key, raw] of Object.entries(fields ?? {})) {
    if (!/^[A-Za-z0-9_]{1,40}$/.test(key)) continue
    if (raw === null || raw === undefined || raw === '') continue
    let value
    if (typeof raw === 'string') value = raw
    else if (typeof raw === 'number' || typeof raw === 'boolean') value = String(raw)
    else {
      try {
        value = JSON.stringify(raw)
      } catch {
        continue
      }
    }
    // eslint-disable-next-line no-control-regex
    value = value.replace(/[\u0000-\u001f\u007f]/g, ' ').trim()
    if (!value) continue
    out[key] = value.length > MAX_CONTEXT_VALUE ? `${value.slice(0, MAX_CONTEXT_VALUE - 1)}…` : value
  }
  return out
}

/** `{ message, stack }` from an Error, ErrorEvent, PromiseRejectionEvent or plain value. */
export function normalizeUiError(input) {
  let error = input
  if (input && typeof input === 'object' && 'reason' in input && !(input instanceof Error)) {
    error = input.reason
  } else if (input && typeof input === 'object' && 'error' in input && input.error) {
    error = input.error
  }
  if (error instanceof Error) {
    return { message: `${error.name}: ${error.message}`.trim(), stack: String(error.stack || '') }
  }
  if (input && typeof input === 'object' && typeof input.message === 'string') {
    const where = input.filename ? ` (${input.filename}:${input.lineno ?? 0})` : ''
    return { message: `${input.message}${where}`, stack: '' }
  }
  if (typeof error === 'string') return { message: error, stack: '' }
  try {
    return { message: JSON.stringify(error) ?? String(error), stack: '' }
  } catch {
    return { message: String(error), stack: '' }
  }
}

const IGNORABLE_UI_ERRORS = [
  /ResizeObserver loop/i,
  /^Script error\.?$/i,
  // Rejected Tauri commands are already shown to the user by the caller.
  /^กรุณาเปิดใช้งานผ่านโปรแกรม Packing Cam/,
]

export function isIgnorableUiError(message) {
  const text = String(message ?? '').trim()
  if (!text) return true
  return IGNORABLE_UI_ERRORS.some((pattern) => pattern.test(text))
}

const ENDPOINT_SOURCES = {
  bundled: 'ค่าเริ่มต้นที่ฝังในโปรแกรม',
  config: 'ตั้งค่าเอง',
  env: 'ตัวแปรแวดล้อม (ENV)',
  none: 'ยังไม่ได้ตั้งค่า',
}

export function describeIssueEndpointSource(source) {
  return ENDPOINT_SOURCES[source] ?? ENDPOINT_SOURCES.none
}

/** Summarizes how problem reports will be delivered based on `RuntimeInfo`. */
export function describeIssueDeliveryStatus(runtimeInfo) {
  const repo = runtimeInfo?.issueRepo || 'Korraphol/Packing-Cam'
  const endpoint = runtimeInfo?.issueEndpoint || ''
  const endpointSource = runtimeInfo?.issueEndpointSource || (endpoint ? 'config' : 'none')
  const hasToken = Boolean(runtimeInfo?.hasIssueToken)
  const hasRelay = Boolean(runtimeInfo?.hasIssueRelay || endpoint)
  const canSubmitDirectly =
    typeof runtimeInfo?.canSubmitDirectly === 'boolean'
      ? runtimeInfo.canSubmitDirectly
      : hasToken || hasRelay

  if (hasToken) {
    return {
      mode: 'token',
      hasToken,
      hasRelay,
      canSubmitDirectly,
      endpoint,
      endpointSource,
      tag: 'ส่งตรง (GitHub Token)',
      description: `ส่งเข้า ${repo} โดยตรงผ่าน GitHub Token`,
    }
  }
  if (hasRelay) {
    return {
      mode: 'relay',
      hasToken,
      hasRelay,
      canSubmitDirectly,
      endpoint,
      endpointSource,
      tag: 'พร้อมส่งตรงอัตโนมัติ',
      description: `ส่งเข้า GitHub Issues อัตโนมัติผ่านตัวกลางส่งรายงาน (${describeIssueEndpointSource(endpointSource)})`,
    }
  }
  return {
    mode: 'browser',
    hasToken,
    hasRelay,
    canSubmitDirectly,
    endpoint,
    endpointSource,
    tag: 'ส่งผ่านเบราว์เซอร์',
    description: 'ยังไม่ได้ตั้งค่าตัวกลางส่งรายงานหรือ Token — จะบันทึกไฟล์รายงานและเปิดหน้า GitHub ให้ส่งเอง',
  }
}

/** "ส่งรายงานแล้ว" / "เปิด GitHub แล้ว" message after a successful submit. */
export function describeSubmitResult(result) {
  if (!result || typeof result !== 'object') return ''
  if (result.method === 'api' || result.method === 'relay') {
    const number = result.issueNumber ? ` #${result.issueNumber}` : ''
    return `ส่งรายงานเข้า GitHub Issue${number} เรียบร้อยแล้ว ขอบคุณที่ช่วยแจ้งปัญหา`
  }
  const where = result.savedPath ? ` ที่ ${result.savedPath}` : ''
  return `บันทึกไฟล์รายงานไว้${where} และเปิดหน้า GitHub แล้ว — กรุณาลากไฟล์รายงานไปแนบในช่องข้อความ แล้วกด Submit new issue`
}

export function describeExportResult(result) {
  if (!result || typeof result !== 'object' || !result.path) return ''
  const masked = result.redacted
    ? 'ปิดบังเลขออเดอร์ ชื่อผู้บันทึก และชื่อผู้ใช้ Windows แล้ว'
    : 'ไม่ได้ปิดบังข้อมูลส่วนตัว — ตรวจสอบก่อนส่งต่อ'
  return `บันทึกไฟล์ log ไว้ที่ ${result.path} (${masked}) — ส่งไฟล์นี้ทาง LINE อีเมล หรือแฟลชไดรฟ์ได้เลย`
}

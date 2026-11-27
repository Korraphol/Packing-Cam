export const WORK_URL_STORAGE_KEY = 'packing-cam.work-url'
export const EFLOW_HOST = 'cloudapp.eflowsys.com'
export const EFLOW_PROXY_PORT = 3002

export function normalizeUrl(value) {
  const trimmed = String(value ?? '').trim()
  if (!trimmed) return ''
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(trimmed) && !/^https?:\/\//i.test(trimmed)) {
    return ''
  }
  const candidate = /^https?:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`
  try {
    const parsed = new URL(candidate)
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return ''
    return parsed.href
  } catch {
    return ''
  }
}

export function resolveFrameUrl(value) {
  try {
    const parsed = new URL(String(value ?? ''))
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return ''
    if (parsed.hostname !== EFLOW_HOST) return parsed.href
    const host = typeof window !== 'undefined' ? window.location.hostname : 'localhost'
    return `http://${host}:${EFLOW_PROXY_PORT}${parsed.pathname}${parsed.search}${parsed.hash}`
  } catch {
    return ''
  }
}

export function loadWorkUrl() {
  try {
    return normalizeUrl(localStorage.getItem(WORK_URL_STORAGE_KEY) || '')
  } catch {
    return ''
  }
}

export function saveWorkUrl(value) {
  try {
    if (!value) localStorage.removeItem(WORK_URL_STORAGE_KEY)
    else localStorage.setItem(WORK_URL_STORAGE_KEY, value)
  } catch {
    // localStorage may be unavailable; the in-memory URL still works.
  }
}

export const WORK_URL_STORAGE_KEY = 'packing-cam.work-url'
export const EFLOW_HOST = 'cloudapp.eflowsys.com'

export function normalizeUrl(value) {
  const input = String(value ?? '')
  if (/[\u0000-\u001f\u007f]/.test(input)) return ''
  const raw = input.trim()
  if (!raw) return ''
  if (/^[a-z][a-z0-9+.-]*:/i.test(raw) && !/^https:\/\//i.test(raw)) {
    return ''
  }
  const withScheme = /^https:\/\//i.test(raw) ? raw : `https://${raw}`
  try {
    const parsed = new URL(withScheme)
    if (parsed.protocol !== 'https:' || !parsed.hostname) return ''
    return parsed.toString()
  } catch {
    return ''
  }
}

export function isEflowUrl(value) {
  const normalized = normalizeUrl(value)
  if (!normalized) return false
  try {
    return new URL(normalized).hostname.toLowerCase() === EFLOW_HOST
  } catch {
    return false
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
  const normalized = normalizeUrl(value)
  try {
    if (normalized) {
      localStorage.setItem(WORK_URL_STORAGE_KEY, normalized)
    } else {
      localStorage.removeItem(WORK_URL_STORAGE_KEY)
    }
  } catch {
    // localStorage may be unavailable; ignore.
  }
  return normalized
}

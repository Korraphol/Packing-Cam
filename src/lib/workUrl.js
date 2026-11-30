export const WORK_URL_STORAGE_KEY = 'packing-cam.work-url'
export const EFLOW_HOST = 'cloudapp.eflowsys.com'

function isIpLiteral(hostname) {
  const clean = hostname.toLowerCase().replace(/\.$/, '')
  if (!clean) return true
  if (clean.startsWith('[') && clean.endsWith(']')) return true
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(clean)) return true
  if (clean.includes(':')) return true
  return false
}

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
    if (parsed.username || parsed.password) return ''
    const host = parsed.hostname.toLowerCase().replace(/\.$/, '')
    if (!host || host === 'localhost' || host.endsWith('.localhost') || host.endsWith('.local')) {
      return ''
    }
    if (isIpLiteral(host)) return ''
    return parsed.toString()
  } catch {
    return ''
  }
}

export function isAllowedWorkHost(value, allowedHosts = [EFLOW_HOST]) {
  const normalized = normalizeUrl(value)
  if (!normalized) return false
  try {
    const host = new URL(normalized).hostname.toLowerCase().replace(/\.$/, '')
    const list = (Array.isArray(allowedHosts) ? allowedHosts : [EFLOW_HOST])
      .map((item) => String(item ?? '').trim().replace(/^\./, '').toLowerCase())
      .filter(Boolean)
    return list.some((allowed) => host === allowed || host.endsWith(`.${allowed}`))
  } catch {
    return false
  }
}

export function isEflowUrl(value) {
  return isAllowedWorkHost(value, [EFLOW_HOST])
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

export function clearWorkUrl() {
  try {
    localStorage.removeItem(WORK_URL_STORAGE_KEY)
  } catch {
    // localStorage may be unavailable; ignore.
  }
}

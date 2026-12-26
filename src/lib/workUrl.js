export const WORK_URL_STORAGE_KEY = 'packing-cam.work-url'
export const EFLOW_HOST = 'cloudapp.eflowsys.com'
export const MAX_WORK_URL_LEN = 2048

export const WORK_SITE_PRESETS = [
  { name: 'EFLOW', url: 'https://cloudapp.eflowsys.com' },
  { name: 'Shopee Seller', url: 'https://seller.shopee.co.th' },
  { name: 'Lazada Seller', url: 'https://sellercenter.lazada.co.th' },
  { name: 'TikTok Shop', url: 'https://seller-th.tiktok.com' },
]

// Two-label public suffixes that are too broad to allowlist as a whole domain.
const PUBLIC_TWO_LABEL_SUFFIXES = new Set([
  'co.th',
  'or.th',
  'ac.th',
  'go.th',
  'in.th',
  'mi.th',
  'net.th',
  'com.sg',
  'org.sg',
  'net.sg',
  'edu.sg',
  'gov.sg',
  'co.uk',
  'org.uk',
  'ac.uk',
  'gov.uk',
  'me.uk',
  'net.uk',
  'com.au',
  'net.au',
  'org.au',
  'edu.au',
  'gov.au',
  'co.jp',
  'ne.jp',
  'or.jp',
  'ac.jp',
  'go.jp',
  'com.my',
  'net.my',
  'org.my',
  'gov.my',
  'edu.my',
  'com.vn',
  'net.vn',
  'org.vn',
  'gov.vn',
  'edu.vn',
  'co.id',
  'or.id',
  'ac.id',
  'go.id',
  'web.id',
  'com.ph',
  'net.ph',
  'org.ph',
  'gov.ph',
  'com.hk',
  'org.hk',
  'edu.hk',
  'gov.hk',
  'com.tw',
  'org.tw',
  'net.tw',
  'edu.tw',
  'gov.tw',
  'com.cn',
  'net.cn',
  'org.cn',
  'gov.cn',
  'edu.cn',
  'co.kr',
  'or.kr',
  'go.kr',
  'ac.kr',
  'co.in',
  'net.in',
  'org.in',
  'gov.in',
  'ac.in',
  'co.nz',
  'net.nz',
  'org.nz',
  'govt.nz',
  'com.br',
  'net.br',
  'org.br',
  'gov.br',
])

function isIpLiteral(hostname) {
  const clean = hostname.toLowerCase().replace(/\.$/, '')
  if (!clean) return true
  if (clean.startsWith('[') && clean.endsWith(']')) return true
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(clean)) return true
  if (clean.includes(':')) return true
  return false
}

function isValidPublicHost(host) {
  if (!host || host.length > 253) return false
  if (host === 'localhost' || host.endsWith('.localhost') || host.endsWith('.local')) {
    return false
  }
  if (isIpLiteral(host)) return false
  if (!host.includes('.')) return false

  const labels = host.split('.')
  if (labels.length < 2) return false
  for (const label of labels) {
    if (!label || label.length > 63) return false
    if (label.startsWith('-') || label.endsWith('-')) return false
    if (!/^[a-z0-9-]+$/.test(label)) return false
  }

  const tld = labels[labels.length - 1]
  // Valid TLD: >= 2 non-numeric chars (ASCII alpha TLD or punycode xn--...).
  if (tld.length < 2) return false
  if (/^[a-z]{2,}$/.test(tld)) return true
  if (/^xn--[a-z0-9-]{2,}$/.test(tld) && /[a-z]/.test(tld.slice(4))) return true
  return false
}

export function normalizeUrl(value) {
  const input = String(value ?? '')
  if (/[\u0000-\u001f\u007f]/.test(input)) return ''
  const raw = input.trim()
  if (!raw || raw.length > MAX_WORK_URL_LEN) return ''
  if (/^[a-z][a-z0-9+.-]*:/i.test(raw) && !/^https:\/\//i.test(raw)) {
    return ''
  }
  const withScheme = /^https:\/\//i.test(raw) ? raw : `https://${raw}`
  try {
    const parsed = new URL(withScheme)
    if (parsed.protocol !== 'https:' || !parsed.hostname) return ''
    if (parsed.username || parsed.password) return ''
    const host = parsed.hostname.toLowerCase().replace(/\.$/, '')
    if (!isValidPublicHost(host)) return ''
    const result = parsed.toString()
    if (result.length > MAX_WORK_URL_LEN) return ''
    return result
  } catch {
    return ''
  }
}

export function normalizeAllowedHost(raw) {
  const input = String(raw ?? '')
  if (/[\u0000-\u001f\u007f]/.test(input)) return ''
  const trimmed = input.trim()
  if (!trimmed || /\s/.test(trimmed) || trimmed.includes('*')) return ''
  if (trimmed.length > MAX_WORK_URL_LEN) return ''

  let candidate = trimmed
  if (/^[a-z][a-z0-9+.-]*:/i.test(candidate)) {
    if (!/^https:\/\//i.test(candidate)) return ''
  } else {
    if (candidate.startsWith('..')) return ''
    if (candidate.startsWith('.')) candidate = candidate.slice(1)
    if (!candidate) return ''
    candidate = `https://${candidate}`
  }

  try {
    const parsed = new URL(candidate)
    if (parsed.protocol !== 'https:' || !parsed.hostname) return ''
    if (parsed.username || parsed.password) return ''
    const host = parsed.hostname.toLowerCase().replace(/\.$/, '')
    if (!isValidPublicHost(host)) return ''
    if (PUBLIC_TWO_LABEL_SUFFIXES.has(host)) return ''
    return host
  } catch {
    return ''
  }
}

export function isAllowedWorkHost(value, allowedHosts = [EFLOW_HOST], restrictHosts = true) {
  const normalized = normalizeUrl(value)
  if (!normalized) return false
  if (!restrictHosts) return true
  try {
    const host = new URL(normalized).hostname.toLowerCase().replace(/\.$/, '')
    const list = (Array.isArray(allowedHosts) ? allowedHosts : [EFLOW_HOST])
      .map((item) => normalizeAllowedHost(item))
      .filter(Boolean)
    return list.some((allowed) => host === allowed || host.endsWith(`.${allowed}`))
  } catch {
    return false
  }
}

export function getWorkSiteLabel(url) {
  const normalized = normalizeUrl(url)
  if (!normalized) return ''
  try {
    return new URL(normalized).hostname.toLowerCase().replace(/\.$/, '')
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

export function clearWorkUrl() {
  try {
    localStorage.removeItem(WORK_URL_STORAGE_KEY)
  } catch {
    // localStorage may be unavailable; ignore.
  }
}

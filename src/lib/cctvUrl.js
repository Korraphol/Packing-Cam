function isBlockedCctvIp(hostname) {
  const clean = hostname.toLowerCase().replace(/\.$/, '').replace(/^\[|\]$/g, '')
  if (!clean) return true
  if (clean === '::' || clean === '::1') return true
  if (clean.startsWith('fe80:')) return true
  if (/^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(clean)) return true
  if (clean === '0.0.0.0') return true
  if (/^169\.254\.\d{1,3}\.\d{1,3}$/.test(clean)) return true
  return false
}

export function validateCctvUrl(value) {
  const input = String(value ?? '')
  if (/[\u0000-\u001f\u007f]/.test(input)) return ''
  const raw = input.trim()
  if (!raw || raw.length > 512) return ''
  if (!/^(rtsp|rtsps|http|https):\/\//i.test(raw)) return ''
  try {
    const parsed = new URL(raw)
    if (!['rtsp:', 'rtsps:', 'http:', 'https:'].includes(parsed.protocol)) return ''
    if (!parsed.hostname) return ''
    const host = parsed.hostname.toLowerCase().replace(/\.$/, '')
    if (host === 'localhost' || host.endsWith('.localhost')) return ''
    if (isBlockedCctvIp(host)) return ''
    return parsed.toString()
  } catch {
    return ''
  }
}

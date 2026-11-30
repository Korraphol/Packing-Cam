function isBlockedIpv4Tuple(octets) {
  const [a, b] = octets
  if (a === 127 || a === 0) return true
  if (a === 169 && b === 254) return true
  return false
}

function parseIpv4Dotted(part) {
  const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(part)
  if (!m) return null
  const nums = m.slice(1).map((x) => Number(x))
  if (nums.some((n) => n < 0 || n > 255)) return null
  return nums
}

function isBlockedCctvIp(hostname) {
  const clean = hostname.toLowerCase().replace(/\.$/, '').replace(/^\[|\]$/g, '')
  if (!clean) return true
  if (clean === '::' || clean === '::1') return true
  if (clean.startsWith('fe80:')) return true

  const directV4 = parseIpv4Dotted(clean)
  if (directV4) return isBlockedIpv4Tuple(directV4)

  const mappedDotted = /^::(?:ffff:)?(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})$/.exec(clean)
  if (mappedDotted) {
    const octets = parseIpv4Dotted(mappedDotted[1])
    if (octets && isBlockedIpv4Tuple(octets)) return true
  }

  const mappedHex = /^::(?:ffff:)?([0-9a-f]{1,4}):([0-9a-f]{1,4})$/.exec(clean)
  if (mappedHex) {
    const hi = parseInt(mappedHex[1], 16)
    const lo = parseInt(mappedHex[2], 16)
    const octets = [(hi >> 8) & 0xff, hi & 0xff, (lo >> 8) & 0xff, lo & 0xff]
    if (isBlockedIpv4Tuple(octets)) return true
  }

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

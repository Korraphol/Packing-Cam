// Standard Windows Thai Kedmanee (kbdth0) <-> US QWERTY conversion for USB keyboard-wedge
// barcode/QR scanners when Windows input language is accidentally left on Thai (R9 / D4).

const THAI_CHAR_RE = /[\u0E00-\u0E7F]/
const ASCII_LETTER_RE = /[A-Za-z]/
// Clearly inverted CapsLock pattern like "oRDER-123" or "sHOP99":
// starts with a single lowercase letter followed by 2+ uppercase letters and no later lowercase.
const INVERTED_CAPSLOCK_RE = /^[a-z][A-Z]{2,}(?:[^a-z]*)$/

// Complete 94-entry (47 keys x unshifted/shifted) Windows Thai Kedmanee -> US QWERTY map.
// Every value in Thai Kedmanee is unique, making this mapping bijective.
export const KEDMANEE_TO_QWERTY = Object.freeze({
  // Row 1 — unshifted (`1234567890-=)
  _: '`',
  'ๅ': '1',
  '/': '2',
  '-': '3',
  'ภ': '4',
  'ถ': '5',
  'ุ': '6',
  'ึ': '7',
  'ค': '8',
  'ต': '9',
  'จ': '0',
  'ข': '-',
  'ช': '=',

  // Row 1 — shifted (~!@#$%^&*()_+)
  '%': '~',
  '+': '!',
  '๑': '@',
  '๒': '#',
  '๓': '$',
  '๔': '%',
  'ู': '^',
  '฿': '&',
  '๕': '*',
  '๖': '(',
  '๗': ')',
  '๘': '_',
  '๙': '+',

  // Row 2 — unshifted (qwertyuiop[]\)
  'ๆ': 'q',
  'ไ': 'w',
  'ำ': 'e',
  'พ': 'r',
  'ะ': 't',
  'ั': 'y',
  'ี': 'u',
  'ร': 'i',
  'น': 'o',
  'ย': 'p',
  'บ': '[',
  'ล': ']',
  'ฃ': '\\',

  // Row 2 — shifted (QWERTYUIOP{}|)
  '๐': 'Q',
  '"': 'W',
  'ฎ': 'E',
  'ฑ': 'R',
  'ธ': 'T',
  'ํ': 'Y',
  '๊': 'U',
  'ณ': 'I',
  'ฯ': 'O',
  'ญ': 'P',
  'ฐ': '{',
  ',': '}',
  'ฅ': '|',

  // Row 3 — unshifted (asdfghjkl;')
  'ฟ': 'a',
  'ห': 's',
  'ก': 'd',
  'ด': 'f',
  'เ': 'g',
  '้': 'h',
  '่': 'j',
  'า': 'k',
  'ส': 'l',
  'ว': ';',
  'ง': "'",

  // Row 3 — shifted (ASDFGHJKL:")
  'ฤ': 'A',
  'ฆ': 'S',
  'ฏ': 'D',
  'โ': 'F',
  'ฌ': 'G',
  '็': 'H',
  '๋': 'J',
  'ษ': 'K',
  'ศ': 'L',
  'ซ': ':',
  '.': '"',

  // Row 4 — unshifted (zxcvbnm,./)
  'ผ': 'z',
  'ป': 'x',
  'แ': 'c',
  'อ': 'v',
  'ิ': 'b',
  'ื': 'n',
  'ท': 'm',
  'ม': ',',
  'ใ': '.',
  'ฝ': '/',

  // Row 4 — shifted (ZXCVBNM<>?)
  '(': 'Z',
  ')': 'X',
  'ฉ': 'C',
  'ฮ': 'V',
  'ฺ': 'B',
  '์': 'N',
  '?': 'M',
  'ฒ': '<',
  'ฬ': '>',
  'ฦ': '?',
})

export function hasThaiChars(value) {
  return typeof value === 'string' && THAI_CHAR_RE.test(value)
}

export function convertKedmaneeToQwerty(value) {
  const input = String(value ?? '')
  let out = ''
  for (const ch of input) {
    out += KEDMANEE_TO_QWERTY[ch] ?? ch
  }
  return out
}

export function isLikelyInvertedCapsLock(value) {
  if (typeof value !== 'string') return false
  const trimmed = value.trim()
  if (!trimmed || THAI_CHAR_RE.test(trimmed)) return false
  return INVERTED_CAPSLOCK_RE.test(trimmed)
}

function isPureKedmaneeInput(value) {
  if (ASCII_LETTER_RE.test(value)) return false
  for (const ch of value) {
    if (/\s/.test(ch)) continue
    if (!Object.prototype.hasOwnProperty.call(KEDMANEE_TO_QWERTY, ch)) {
      return false
    }
  }
  return true
}

export function normalizeScannedCode(rawValue, { capsLockOn = false } = {}) {
  const original = String(rawValue ?? '').trim()
  if (!original) {
    return {
      code: '',
      rejected: false,
      converted: false,
      original: '',
      thaiDetected: false,
      capsLockSuspected: false,
      warning: '',
    }
  }

  if (hasThaiChars(original)) {
    if (!isPureKedmaneeInput(original)) {
      return {
        code: '',
        rejected: true,
        converted: false,
        original,
        thaiDetected: true,
        capsLockSuspected: false,
        warning: `พบรหัสที่มีภาษาไทยปนอักขระอื่น (${original}) — ไม่แปลงรหัสอัตโนมัติ กรุณาสลับแป้นเป็น EN แล้วสแกนใหม่`,
      }
    }

    const code = convertKedmaneeToQwerty(original).trim()
    const invertedCaps = isLikelyInvertedCapsLock(code)
    const capsLockSuspected = invertedCaps || (Boolean(capsLockOn) && ASCII_LETTER_RE.test(code))
    const capsNote = capsLockSuspected ? ' และปิด Caps Lock' : ''
    return {
      code,
      rejected: false,
      converted: true,
      original,
      thaiDetected: true,
      capsLockSuspected,
      warning: `ตรวจพบแป้นพิมพ์ภาษาไทย — แปลงรหัสเป็น ${code} อัตโนมัติ (กรุณาสลับแป้นเป็น EN${capsNote})`,
    }
  }

  const invertedCaps = isLikelyInvertedCapsLock(original)
  const capsLockSuspected = invertedCaps || (Boolean(capsLockOn) && ASCII_LETTER_RE.test(original))
  const warning = capsLockSuspected
    ? `ตรวจพบอาจเปิด Caps Lock ค้างอยู่ (${original}) — กรุณาตรวจสอบปุ่ม Caps Lock`
    : ''

  return {
    code: original,
    rejected: false,
    converted: false,
    original,
    thaiDetected: false,
    capsLockSuspected,
    warning,
  }
}

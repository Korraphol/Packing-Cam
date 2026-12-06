import assert from 'node:assert/strict'
import test from 'node:test'
import {
  KEDMANEE_TO_QWERTY,
  convertKedmaneeToQwerty,
  hasThaiChars,
  isLikelyInvertedCapsLock,
  normalizeScannedCode,
} from './kedmanee.js'

test('KEDMANEE_TO_QWERTY covers all 94 standard US keyboard characters (47 keys x unshifted/shifted) uniquely', () => {
  const entries = Object.entries(KEDMANEE_TO_QWERTY)
  assert.equal(entries.length, 94)

  const expectedQwerty = new Set(
    '`1234567890-=~!@#$%^&*()_+qwertyuiop[]\\QWERTYUIOP{}|asdfghjkl;\'ASDFGHJKL:"zxcvbnm,./ZXCVBNM<>?'.split(
      '',
    ),
  )
  const actualQwerty = new Set(entries.map(([, qwerty]) => qwerty))
  assert.equal(actualQwerty.size, 94)
  for (const ch of expectedQwerty) {
    assert.ok(actualQwerty.has(ch), `missing QWERTY target: ${ch}`)
  }
})

test('convertKedmaneeToQwerty converts realistic warehouse order codes typed on Thai layout', () => {
  // ORD-123 -> ฯฑฏขๅ/-
  assert.equal(convertKedmaneeToQwerty('ฯฑฏขๅ/-'), 'ORD-123')
  // SO-26110042 -> ฆฯข/ุๅๅจจภ/
  assert.equal(convertKedmaneeToQwerty('ฆฯข/ุๅๅจจภ/'), 'SO-26110042')
  // TH0123456789 -> ธ็ข? no hyphen: ธ็จๅ/-ภถุึคต
  assert.equal(convertKedmaneeToQwerty('ธ็จๅ/-ภถุึคต'), 'TH0123456789')
  // ZXM-123 -> ()?ขๅ/-
  assert.equal(convertKedmaneeToQwerty('()?ขๅ/-'), 'ZXM-123')
  // W-23 -> "ข/-
  assert.equal(convertKedmaneeToQwerty('"ข/-'), 'W-23')
  // Lowercase order code: ord-987 -> นพกขตคึ
  assert.equal(convertKedmaneeToQwerty('นพกขตคึ'), 'ord-987')
  // Shifted symbols: ORD_#1 -> ฯฑฏ๘๒ๅ
  assert.equal(convertKedmaneeToQwerty('ฯฑฏ๘๒ๅ'), 'ORD_#1')
  // Mixed with numpad digits (unmapped ASCII digits stay intact)
  assert.equal(convertKedmaneeToQwerty('ฯฑฏข123'), 'ORD-123')
})

test('normalizeScannedCode auto-converts Thai Kedmanee input with clear Thai notice (D4)', () => {
  const result = normalizeScannedCode('  ฯฑฏขๅ/-  ')
  assert.equal(result.code, 'ORD-123')
  assert.equal(result.converted, true)
  assert.equal(result.thaiDetected, true)
  assert.equal(result.original, 'ฯฑฏขๅ/-')
  assert.match(result.warning, /แป้นพิมพ์ภาษาไทย/)
  assert.match(result.warning, /ORD-123/)
  assert.match(result.warning, /EN/)
})

test('normalizeScannedCode leaves valid ASCII order codes completely untouched without false warnings', () => {
  for (const valid of ['ORD-123', 'SO-26110042', 'ord-123', 'Order-123', '8851234567890', 'A/B-23_9']) {
    const res = normalizeScannedCode(valid)
    assert.equal(res.code, valid)
    assert.equal(res.converted, false)
    assert.equal(res.thaiDetected, false)
    assert.equal(res.capsLockSuspected, false)
    assert.equal(res.warning, '')
  }
})

test('CapsLock detection flags inverted-case patterns and active CapsLock on alphabetic codes without mutating code', () => {
  assert.equal(isLikelyInvertedCapsLock('oRDER-123'), true)
  assert.equal(isLikelyInvertedCapsLock('sHOP99'), true)
  assert.equal(isLikelyInvertedCapsLock('ORD-123'), false)
  assert.equal(isLikelyInvertedCapsLock('Order-123'), false)
  assert.equal(isLikelyInvertedCapsLock('iPhone15'), false)
  assert.equal(isLikelyInvertedCapsLock('ord-123'), false)

  const inverted = normalizeScannedCode('oRDER-123')
  assert.equal(inverted.code, 'oRDER-123')
  assert.equal(inverted.converted, false)
  assert.equal(inverted.capsLockSuspected, true)
  assert.match(inverted.warning, /Caps Lock/)

  // Explicit CapsLock modifier active on alphabetic code warns without changing code.
  const withMod = normalizeScannedCode('so-1234', { capsLockOn: true })
  assert.equal(withMod.code, 'so-1234')
  assert.equal(withMod.capsLockSuspected, true)
  assert.match(withMod.warning, /Caps Lock/)

  // Pure numeric barcode with CapsLock ON does NOT produce a noisy warning.
  const numericCaps = normalizeScannedCode('8851234567890', { capsLockOn: true })
  assert.equal(numericCaps.code, '8851234567890')
  assert.equal(numericCaps.capsLockSuspected, false)
  assert.equal(numericCaps.warning, '')
})

test('hasThaiChars and empty input handling', () => {
  assert.equal(hasThaiChars('ORD-123'), false)
  assert.equal(hasThaiChars('ฯฑฏ'), true)
  assert.equal(hasThaiChars(''), false)
  assert.equal(hasThaiChars(null), false)

  const empty = normalizeScannedCode('   ')
  assert.equal(empty.code, '')
  assert.equal(empty.rejected, false)
  assert.equal(empty.converted, false)
  assert.equal(empty.warning, '')
})

test('normalizeScannedCode rejects mixed Thai + ASCII/non-Kedmanee inputs instead of mangling (T42)', () => {
  for (const mixed of ['ORD-123 ส่งด่วน', 'TH-ผผ12', '1234 ส่งด่วน', 'ฯฑฏข123']) {
    const res = normalizeScannedCode(mixed)
    assert.equal(res.code, '')
    assert.equal(res.rejected, true)
    assert.equal(res.converted, false)
    assert.equal(res.original, mixed)
    assert.equal(res.thaiDetected, true)
    assert.equal(res.capsLockSuspected, false)
    assert.match(res.warning, /ไม่แปลงรหัสอัตโนมัติ|EN/)
  }
})

test('normalizeScannedCode detects inverted CapsLock on converted pure Kedmanee code (T42)', () => {
  // "นฑฏฎฑขๅ/-" -> "oRDER-123" (inverted CapsLock pattern after Kedmanee conversion)
  const inverted = normalizeScannedCode('นฑฏฎฑขๅ/-')
  assert.equal(inverted.code, 'oRDER-123')
  assert.equal(inverted.rejected, false)
  assert.equal(inverted.converted, true)
  assert.equal(inverted.thaiDetected, true)
  assert.equal(inverted.capsLockSuspected, true)
  assert.match(inverted.warning, /Caps Lock/)

  // Pure numeric Kedmanee conversion with capsLockOn does not falsely warn on CapsLock.
  const numericOnly = normalizeScannedCode('ๅ/-ภถ', { capsLockOn: true })
  assert.equal(numericOnly.code, '12345')
  assert.equal(numericOnly.rejected, false)
  assert.equal(numericOnly.converted, true)
  assert.equal(numericOnly.capsLockSuspected, false)
})

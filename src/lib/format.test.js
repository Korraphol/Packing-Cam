import assert from 'node:assert/strict'
import test from 'node:test'
import {
  formatBytes,
  formatClipTime,
  formatDateShort,
  formatElapsed,
  formatFreeSpace,
  formatTime,
  formatVideoFormat,
} from './format.js'

test('formatElapsed shows mm:ss and switches to h:mm:ss after an hour', () => {
  assert.equal(formatElapsed(0), '00:00')
  assert.equal(formatElapsed(65_400), '01:05')
  assert.equal(formatElapsed(59 * 60_000 + 59_999), '59:59')
  assert.equal(formatElapsed(3_600_000), '1:00:00')
  assert.equal(formatElapsed(2 * 3_600_000 + 3 * 60_000 + 4_000), '2:03:04')
  assert.equal(formatElapsed(-5), '00:00')
  assert.equal(formatElapsed(undefined), '00:00')
})

test('formatBytes picks a readable unit', () => {
  assert.equal(formatBytes(512), '512 B')
  assert.equal(formatBytes(2048), '2 KB')
  assert.equal(formatBytes(5 * 1024 * 1024), '5.0 MB')
  assert.equal(formatBytes(3 * 1024 * 1024 * 1024), '3.00 GB')
  assert.equal(formatBytes(-1), '-')
  assert.equal(formatBytes('x'), '-')
})

test('formatFreeSpace returns empty string for unknown values', () => {
  assert.equal(formatFreeSpace(undefined), '')
  assert.equal(formatFreeSpace(null), '')
  assert.equal(formatFreeSpace(10 * 1024 * 1024 * 1024), '10.0 GB')
})

test('formatDateShort tolerates invalid input', () => {
  assert.equal(formatDateShort(''), '-')
  assert.equal(formatDateShort('not-a-date'), '-')
  assert.notEqual(formatDateShort('2026-12-01T10:00:00Z'), '-')
})

test('formatVideoFormat accepts both fps and frameRate fields', () => {
  assert.equal(formatVideoFormat({ width: 1920, height: 1080, fps: 30 }), '1920×1080 · 30 fps')
  assert.equal(formatVideoFormat({ width: 1280, height: 720, frameRate: 29.97 }), '1280×720 · 30 fps')
  assert.equal(formatVideoFormat({ width: 1280, height: 720 }), '1280×720')
  assert.equal(formatVideoFormat(null), '')
  assert.equal(formatVideoFormat({ width: 0, height: 0 }), '')
})

test('formatClipTime omits the date for clips recorded today', () => {
  const now = new Date(2026, 11, 1, 15, 0, 0)
  const today = new Date(2026, 11, 1, 9, 30, 0)
  const yesterday = new Date(2026, 10, 30, 9, 30, 0)
  assert.equal(formatClipTime(today, now), formatTime(today))
  assert.equal(formatClipTime(yesterday, now), formatDateShort(yesterday))
  assert.equal(formatClipTime('bad', now), '-')
})

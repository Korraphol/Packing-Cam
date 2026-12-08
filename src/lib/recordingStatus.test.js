import assert from 'node:assert/strict'
import test from 'node:test'
import {
  VIDEO_QUALITY_OPTIONS,
  computeTargetBitrateBps,
  describeAuditStatus,
  describeAutoStopReason,
  describeRecordSignature,
  describeVideoOrigin,
  estimateRemainingRecordingHours,
  evaluateAutoCleanupThreshold,
  formatEstimatedBitrate,
  formatMaxRecording,
  formatRemainingHours,
} from './recordingStatus.js'

const GIB = 1024 * 1024 * 1024

test('describeAutoStopReason explains each backend reason', () => {
  assert.match(describeAutoStopReason('max_duration'), /เวลาสูงสุด/)
  assert.match(describeAutoStopReason('disk_low'), /ดิสก์/)
  assert.match(describeAutoStopReason('camera_disconnected'), /กล้อง/)
  assert.match(describeAutoStopReason('format_changed'), /รูปแบบภาพ/)
  assert.match(describeAutoStopReason('stop_timeout'), /เบื้องหลัง/)
  assert.match(describeAutoStopReason('something-new'), /อัตโนมัติ/)
})

test('describeRecordSignature flags tampered and unverifiable records and marks invalid as blocking export (S55)', () => {
  const valid = describeRecordSignature('valid')
  assert.equal(valid.ok, true)
  assert.equal(valid.blocksExport, false)

  const unsigned = describeRecordSignature('unsigned')
  assert.equal(unsigned.ok, true)
  assert.equal(unsigned.blocksExport, false)
  assert.match(unsigned.text, /ก่อนเปิดใช้ระบบลงนาม/)

  const invalid = describeRecordSignature('invalid')
  assert.equal(invalid.ok, false)
  assert.equal(invalid.blocksExport, true)
  assert.equal(invalid.tone, 'error')
  assert.match(invalid.text, /ไม่อนุญาตให้ส่งออก/)
  assert.equal(describeRecordSignature('Invalid').blocksExport, true)

  const unverifiable = describeRecordSignature('unverifiable')
  assert.equal(unverifiable.ok, false)
  assert.equal(unverifiable.blocksExport, false)
  assert.equal(unverifiable.tone, 'warning')
  assert.match(unverifiable.text, /key_rotated/)
  assert.equal(describeRecordSignature('Unverifiable').tone, 'warning')
  assert.equal(describeRecordSignature('Unverifiable').blocksExport, false)

  assert.equal(describeRecordSignature(undefined).ok, false)
})

test('describeVideoOrigin maps reconciled and legacy origins (T24)', () => {
  const rec = describeVideoOrigin('reconciled')
  assert.equal(rec.label, 'นำเข้าจากไฟล์')
  assert.equal(rec.tone, 'info')

  const leg = describeVideoOrigin('legacy')
  assert.equal(leg.label, 'รุ่นเก่า')
  assert.equal(leg.tone, 'neutral')

  assert.equal(describeVideoOrigin('recorded'), null)
  assert.equal(describeVideoOrigin(''), null)
  assert.equal(describeVideoOrigin(undefined), null)
})

test('describeAuditStatus reports broken chains and rotated keys', () => {
  assert.equal(describeAuditStatus({ entries: 3, valid: true, unverifiableEntries: 0 }).ok, true)
  assert.match(
    describeAuditStatus({ entries: 3, valid: true, unverifiableEntries: 2 }).text,
    /กุญแจเดิม/,
  )
  const broken = describeAuditStatus({ entries: 5, valid: false, firstInvalidId: 4 })
  assert.equal(broken.ok, false)
  assert.match(broken.text, /#4/)
  assert.equal(describeAuditStatus(null).ok, false)
})

test('formatMaxRecording handles unlimited and invalid values', () => {
  assert.equal(formatMaxRecording(60), 'สูงสุด 60 นาที/คลิป')
  assert.equal(formatMaxRecording(0), 'ไม่จำกัดเวลา')
  assert.equal(formatMaxRecording('x'), 'ไม่จำกัดเวลา')
  assert.equal(formatMaxRecording(undefined), '')
  assert.equal(formatMaxRecording(null), '')
})

test('evaluateAutoCleanupThreshold warns when threshold exceeds 50% of total disk or current free space (S52)', () => {
  assert.equal(evaluateAutoCleanupThreshold(0, { diskFreeBytes: 50 * GIB, diskTotalBytes: 200 * GIB }), null)
  assert.equal(evaluateAutoCleanupThreshold(20, { diskFreeBytes: 100 * GIB, diskTotalBytes: 500 * GIB }), null)

  // Exceeds 50% of total disk space.
  const highTotal = evaluateAutoCleanupThreshold(300, {
    diskFreeBytes: 350 * GIB,
    diskTotalBytes: 500 * GIB,
  })
  assert.ok(highTotal)
  assert.equal(highTotal.tone, 'warning')
  assert.equal(highTotal.exceedsHalfTotal, true)
  assert.equal(highTotal.exceedsCurrentFree, false)
  assert.match(highTotal.text, /50%/)
  assert.match(highTotal.text, /3 วัน/)

  // Exceeds current free space even when total disk is unknown.
  const highFree = evaluateAutoCleanupThreshold(80, {
    diskFreeBytes: 50 * GIB,
    diskTotalBytes: null,
  })
  assert.ok(highFree)
  assert.equal(highFree.exceedsHalfTotal, false)
  assert.equal(highFree.exceedsCurrentFree, true)
  assert.match(highFree.text, /พื้นที่ว่างปัจจุบัน/)
  assert.match(highFree.text, /3 วัน/)
})

test('VIDEO_QUALITY_OPTIONS exposes compact, balanced, and high presets', () => {
  assert.deepEqual(
    VIDEO_QUALITY_OPTIONS.map((item) => item.value),
    ['compact', 'balanced', 'high'],
  )
  for (const item of VIDEO_QUALITY_OPTIONS) {
    assert.ok(item.label.length > 0)
    assert.ok(item.description.length > 0)
  }
})

test('computeTargetBitrateBps matches shared bitrate formula across resolutions, fps, and quality', () => {
  assert.equal(computeTargetBitrateBps('720p', 30, 'balanced'), 1_400_000)
  assert.equal(computeTargetBitrateBps('1080p', 30, 'balanced'), 2_500_000)
  assert.equal(computeTargetBitrateBps('1440p', 30, 'balanced'), 4_500_000)
  assert.equal(computeTargetBitrateBps('4k', 30, 'balanced'), 7_500_000)
  assert.equal(computeTargetBitrateBps('4K', 30, 'balanced'), 7_500_000)

  // Quality multipliers
  assert.equal(computeTargetBitrateBps('1080p', 30, 'compact'), 1_650_000)
  assert.equal(computeTargetBitrateBps('1080p', 30, 'high'), 3_750_000)

  // FPS scaling & clamping
  assert.equal(computeTargetBitrateBps('1080p', 15, 'balanced'), 1_650_000)
  assert.equal(computeTargetBitrateBps('1080p', 20, 'balanced'), 1_950_000)
  assert.equal(computeTargetBitrateBps('1080p', 60, 'balanced'), 3_800_000)
  assert.equal(computeTargetBitrateBps('720p', 1, 'compact'), 450_000)
  assert.equal(computeTargetBitrateBps('4k', 120, 'high'), 17_450_000)

  // Fallbacks for unknown or invalid inputs
  assert.equal(computeTargetBitrateBps('unknown', 0, 'unknown'), 2_500_000)
  assert.equal(computeTargetBitrateBps(undefined, NaN, undefined), 2_500_000)
})

test('formatEstimatedBitrate formats Thai MB/min and GB/hour estimate', () => {
  const est = formatEstimatedBitrate('1080p', 30, 'balanced')
  assert.match(est, /^~\d+\.\d MB\/นาที · ~\d+\.\d{2} GB\/ชม\.$/)
  const compactEst = formatEstimatedBitrate('1080p', 15, 'compact')
  assert.match(compactEst, /^~\d+\.\d MB\/นาที · ~\d+\.\d{2} GB\/ชม\.$/)
  assert.notEqual(est, compactEst)
})

test('estimateRemainingRecordingHours and formatRemainingHours calculate capacity after 500 MB reserve', () => {
  assert.equal(estimateRemainingRecordingHours(undefined, '1080p'), null)
  assert.equal(estimateRemainingRecordingHours(400 * 1024 * 1024, '1080p'), 0)
  assert.equal(formatRemainingHours(400 * 1024 * 1024, '1080p'), 'อัดเพิ่มไม่ได้ (< 500 MB)')
  const approx10h = 11.25 * GIB + 500 * 1024 * 1024
  const hours = estimateRemainingRecordingHours(approx10h, '1080p')
  assert.ok(hours > 10 && hours < 11)
  assert.match(formatRemainingHours(approx10h, '1080p'), /อัดได้อีก ~\d+\.\d ชม\./)

  // Lower fps / compact quality extends remaining recording hours.
  const compactHours = estimateRemainingRecordingHours(approx10h, '1080p', 15, 'compact')
  const highHours = estimateRemainingRecordingHours(approx10h, '1080p', 60, 'high')
  assert.ok(compactHours > hours)
  assert.ok(highHours < hours)
})

test('signature and audit descriptions carry a tone for the message bar', () => {
  assert.equal(describeRecordSignature('valid').tone, 'success')
  assert.equal(describeRecordSignature('unsigned').tone, 'info')
  assert.equal(describeRecordSignature('invalid').tone, 'error')
  assert.equal(describeRecordSignature('unverifiable').tone, 'warning')
  assert.equal(describeRecordSignature('???').tone, 'warning')
  assert.equal(describeAuditStatus({ entries: 2, valid: true, unverifiableEntries: 0 }).tone, 'success')
  assert.equal(describeAuditStatus({ entries: 2, valid: true, unverifiableEntries: 1 }).tone, 'warning')
  assert.equal(describeAuditStatus({ entries: 2, valid: false, firstInvalidId: 1 }).tone, 'error')
})

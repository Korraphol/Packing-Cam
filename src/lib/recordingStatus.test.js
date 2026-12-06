import assert from 'node:assert/strict'
import test from 'node:test'
import {
  describeAuditStatus,
  describeAutoStopReason,
  describeRecordSignature,
  describeVideoOrigin,
  estimateRemainingRecordingHours,
  evaluateAutoCleanupThreshold,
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

test('estimateRemainingRecordingHours and formatRemainingHours calculate capacity after 500 MB reserve', () => {
  assert.equal(estimateRemainingRecordingHours(undefined, '1080p'), null)
  assert.equal(estimateRemainingRecordingHours(400 * 1024 * 1024, '1080p'), 0)
  assert.equal(formatRemainingHours(400 * 1024 * 1024, '1080p'), 'อัดเพิ่มไม่ได้ (< 500 MB)')
  const approx10h = 22.5 * 1024 * 1024 * 1024 + 500 * 1024 * 1024
  const hours = estimateRemainingRecordingHours(approx10h, '1080p')
  assert.ok(hours > 10 && hours < 11)
  assert.match(formatRemainingHours(approx10h, '1080p'), /อัดได้อีก ~\d+\.\d ชม\./)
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

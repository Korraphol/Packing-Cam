import assert from 'node:assert/strict'
import test from 'node:test'
import {
  describeAuditStatus,
  describeAutoStopReason,
  describeRecordSignature,
  estimateRemainingRecordingHours,
  formatMaxRecording,
  formatRemainingHours,
} from './recordingStatus.js'

test('describeAutoStopReason explains each backend reason', () => {
  assert.match(describeAutoStopReason('max_duration'), /เวลาสูงสุด/)
  assert.match(describeAutoStopReason('disk_low'), /ดิสก์/)
  assert.match(describeAutoStopReason('camera_disconnected'), /กล้อง/)
  assert.match(describeAutoStopReason('something-new'), /อัตโนมัติ/)
})

test('describeRecordSignature flags tampered and unverifiable records', () => {
  assert.equal(describeRecordSignature('valid').ok, true)
  assert.equal(describeRecordSignature('unsigned').ok, true)
  assert.equal(describeRecordSignature('invalid').ok, false)
  assert.equal(describeRecordSignature('unverifiable').ok, false)
  assert.equal(describeRecordSignature(undefined).ok, false)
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

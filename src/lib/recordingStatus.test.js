import assert from 'node:assert/strict'
import test from 'node:test'
import {
  describeAuditStatus,
  describeAutoStopReason,
  describeRecordSignature,
  formatMaxRecording,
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

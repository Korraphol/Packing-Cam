import assert from 'node:assert/strict'
import test from 'node:test'
import { describeUpdateProgress, summarizeReleaseNotes } from './updateStatus.js'

test('describeUpdateProgress formats stages and download sizes', () => {
  assert.match(describeUpdateProgress({ stage: 'checking' }).text, /ตรวจสอบเวอร์ชัน/)
  assert.match(describeUpdateProgress({ stage: 'checksum' }).text, /SHA256SUMS/)
  const dl = describeUpdateProgress({
    stage: 'downloading',
    downloadedBytes: 5 * 1024 * 1024,
    totalBytes: 10 * 1024 * 1024,
    percent: 50,
  })
  assert.equal(dl.percent, 50)
  assert.match(dl.text, /50%/)
  assert.equal(describeUpdateProgress({ stage: 'verifying' }).percent, 100)
})

test('summarizeReleaseNotes strips markdown headings and caps lines', () => {
  const md = `
## Packing Cam v1.0.14

- แก้บั๊กสแกน
- เพิ่มปฏิทิน
- ปรับปรุงระบบอัปเดต
- รายการที่ 4
- รายการที่ 5
`
  const summary = summarizeReleaseNotes(md, 3)
  const lines = summary.split('\n')
  assert.equal(lines.length, 4)
  assert.equal(lines[0], 'Packing Cam v1.0.14')
  assert.equal(lines[1], '• แก้บั๊กสแกน')
  assert.equal(lines[3], '…')
})

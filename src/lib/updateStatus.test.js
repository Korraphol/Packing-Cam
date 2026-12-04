import assert from 'node:assert/strict'
import test from 'node:test'
import {
  IN_APP_UPDATE_DISABLED_NOTICE,
  describeUpdateProgress,
  isSafeReleaseUrl,
  normalizeUpdateCapabilities,
  summarizeReleaseNotes,
} from './updateStatus.js'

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

test('normalizeUpdateCapabilities defaults inAppUpdateEnabled to false and updateRepoReadOnly to true (D1 & D2)', () => {
  assert.deepEqual(normalizeUpdateCapabilities(null, null), {
    inAppUpdateEnabled: false,
    updateRepoReadOnly: true,
  })
  assert.deepEqual(normalizeUpdateCapabilities({}, {}), {
    inAppUpdateEnabled: false,
    updateRepoReadOnly: true,
  })
  assert.deepEqual(
    normalizeUpdateCapabilities(null, { inAppUpdateEnabled: true, updateRepoReadOnly: true }),
    {
      inAppUpdateEnabled: true,
      updateRepoReadOnly: true,
    },
  )
  assert.deepEqual(
    normalizeUpdateCapabilities(
      { inAppUpdateEnabled: false, updateRepoReadOnly: true },
      { inAppUpdateEnabled: true, updateRepoReadOnly: false },
    ),
    {
      inAppUpdateEnabled: false,
      updateRepoReadOnly: true,
    },
  )
  assert.match(IN_APP_UPDATE_DISABLED_NOTICE, /ใบรับรอง/)
  assert.match(IN_APP_UPDATE_DISABLED_NOTICE, /กุญแจ/)
})

test('isSafeReleaseUrl allows only HTTPS github.com URLs without credentials', () => {
  assert.equal(
    isSafeReleaseUrl('https://github.com/Korraphol/Packing-Cam/releases/tag/v1.0.15'),
    'https://github.com/Korraphol/Packing-Cam/releases/tag/v1.0.15',
  )
  assert.equal(isSafeReleaseUrl('http://github.com/Korraphol/Packing-Cam/releases'), '')
  assert.equal(isSafeReleaseUrl('https://evil.example/releases'), '')
  assert.equal(isSafeReleaseUrl('https://user:pass@github.com/Korraphol/Packing-Cam'), '')
  assert.equal(isSafeReleaseUrl('javascript:alert(1)'), '')
  assert.equal(isSafeReleaseUrl(''), '')
  assert.equal(isSafeReleaseUrl(null), '')
})

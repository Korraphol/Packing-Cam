import assert from 'node:assert/strict'
import test from 'node:test'
import {
  describeUninstallMethod,
  formatBytes,
  formatUpdateProgress,
} from './maintenance.js'

test('formatBytes formats bytes, KB, MB, GB and guards invalid input', () => {
  assert.equal(formatBytes(-5), '0 B')
  assert.equal(formatBytes(null), '0 B')
  assert.equal(formatBytes(512), '512 B')
  assert.equal(formatBytes(1536), '1.5 KB')
  assert.equal(formatBytes(2.5 * 1024 * 1024), '2.5 MB')
  assert.equal(formatBytes(1.5 * 1024 * 1024 * 1024), '1.50 GB')
})

test('formatUpdateProgress describes each stage in Thai', () => {
  assert.equal(formatUpdateProgress(null), '')
  assert.equal(
    formatUpdateProgress({
      stage: 'downloading',
      downloaded: 512 * 1024,
      total: 1024 * 1024,
      percent: 50,
    }),
    'กำลังดาวน์โหลดอัปเดต 512.0 KB / 1.0 MB (50%)',
  )
  assert.equal(
    formatUpdateProgress({ stage: 'downloading', downloaded: 2048, total: null, percent: null }),
    'กำลังดาวน์โหลดอัปเดต 2.0 KB...',
  )
  assert.equal(formatUpdateProgress({ stage: 'installing' }), 'กำลังติดตั้งอัปเดต...')
  assert.equal(formatUpdateProgress({ stage: 'restarting' }), 'กำลังรีสตาร์ตโปรแกรม...')
  assert.equal(
    formatUpdateProgress({ stage: 'error' }),
    'การอัปเดตถูกยกเลิกหรือเกิดข้อผิดพลาด',
  )
})

test('describeUninstallMethod returns clear labels', () => {
  assert.match(describeUninstallMethod('nsis'), /NSIS/)
  assert.match(describeUninstallMethod('msi'), /MSI/)
  assert.match(describeUninstallMethod('windows-settings'), /Apps & Features/)
  assert.match(describeUninstallMethod('unsupported'), /Windows/)
})

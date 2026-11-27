import test from 'node:test'
import assert from 'node:assert/strict'
import { normalizeUrl, resolveFrameUrl } from './workUrl.js'

test('normalizeUrl normalizes valid URLs and rejects unsafe schemes', () => {
  assert.equal(normalizeUrl('cloudapp.eflowsys.com/app'), 'https://cloudapp.eflowsys.com/app')
  assert.equal(normalizeUrl('http://127.0.0.1:8080/pack'), 'http://127.0.0.1:8080/pack')
  assert.equal(normalizeUrl('   '), '')
  assert.equal(normalizeUrl('javascript:alert(1)'), '')
  assert.equal(normalizeUrl('data:text/html,<script>alert(1)</script>'), '')
  assert.equal(normalizeUrl('file:///etc/passwd'), '')
})

test('resolveFrameUrl maps EFLOW host to local proxy port and rejects unsafe schemes', () => {
  assert.equal(
    resolveFrameUrl('https://cloudapp.eflowsys.com/cm_login/index?a=1#h'),
    'http://localhost:3002/cm_login/index?a=1#h',
  )
  assert.equal(resolveFrameUrl('https://example.com/wms'), 'https://example.com/wms')
  assert.equal(resolveFrameUrl('javascript:alert(1)'), '')
})

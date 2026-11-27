import test from 'node:test'
import assert from 'node:assert/strict'
import { isEflowUrl, normalizeUrl } from './workUrl.js'

test('normalizeUrl allows HTTPS URLs and rejects HTTP and unsafe schemes', () => {
  assert.equal(normalizeUrl('cloudapp.eflowsys.com/app'), 'https://cloudapp.eflowsys.com/app')
  assert.equal(normalizeUrl('https://example.com/wms?a=1'), 'https://example.com/wms?a=1')
  assert.equal(normalizeUrl('   '), '')
  assert.equal(normalizeUrl('http://127.0.0.1:8080/pack'), '')
  assert.equal(normalizeUrl('http://example.com'), '')
  assert.equal(normalizeUrl('javascript:alert(1)'), '')
  assert.equal(normalizeUrl('data:text/html,<script>alert(1)</script>'), '')
  assert.equal(normalizeUrl('file:///etc/passwd'), '')
  assert.equal(normalizeUrl('https://example.com/\n'), '')
})

test('isEflowUrl detects cloudapp.eflowsys.com safely', () => {
  assert.equal(isEflowUrl('https://cloudapp.eflowsys.com/cm_login/index'), true)
  assert.equal(isEflowUrl('https://example.com/wms'), false)
  assert.equal(isEflowUrl('http://cloudapp.eflowsys.com'), false)
})

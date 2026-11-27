import test from 'node:test'
import assert from 'node:assert/strict'
import { isAllowedWorkHost, isEflowUrl, normalizeUrl } from './workUrl.js'

test('normalizeUrl allows safe HTTPS URLs and rejects HTTP, userinfo, IPs, and unsafe schemes', () => {
  assert.equal(normalizeUrl('cloudapp.eflowsys.com/app'), 'https://cloudapp.eflowsys.com/app')
  assert.equal(normalizeUrl('https://example.com/wms?a=1'), 'https://example.com/wms?a=1')
  assert.equal(normalizeUrl('   '), '')
  assert.equal(normalizeUrl('http://127.0.0.1:8080/pack'), '')
  assert.equal(normalizeUrl('http://example.com'), '')
  assert.equal(normalizeUrl('javascript:alert(1)'), '')
  assert.equal(normalizeUrl('data:text/html,<script>alert(1)</script>'), '')
  assert.equal(normalizeUrl('file:///etc/passwd'), '')
  assert.equal(normalizeUrl('https://example.com/\n'), '')
  assert.equal(normalizeUrl('https://eflow@evil.example/app'), '')
  assert.equal(normalizeUrl('https://user:pass@cloudapp.eflowsys.com/'), '')
  assert.equal(normalizeUrl('https://127.0.0.1:8443/'), '')
  assert.equal(normalizeUrl('https://192.168.1.50/'), '')
  assert.equal(normalizeUrl('https://[::1]/'), '')
  assert.equal(normalizeUrl('https://localhost/app'), '')
  assert.equal(normalizeUrl('https://printer.local/'), '')
})

test('isAllowedWorkHost and isEflowUrl enforce allowed domain list', () => {
  assert.equal(isEflowUrl('https://cloudapp.eflowsys.com/cm_login/index'), true)
  assert.equal(isEflowUrl('https://example.com/wms'), false)
  assert.equal(isEflowUrl('http://cloudapp.eflowsys.com'), false)
  assert.equal(
    isAllowedWorkHost('https://sub.cloudapp.eflowsys.com/app', ['cloudapp.eflowsys.com']),
    true,
  )
  assert.equal(
    isAllowedWorkHost('https://evil-cloudapp.eflowsys.com.attacker.tld/', ['cloudapp.eflowsys.com']),
    false,
  )
})

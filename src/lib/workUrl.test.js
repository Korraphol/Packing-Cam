import test from 'node:test'
import assert from 'node:assert/strict'
import * as workUrl from './workUrl.js'
import {
  MAX_WORK_URL_LEN,
  WORK_SITE_PRESETS,
  getWorkSiteLabel,
  isAllowedWorkHost,
  normalizeAllowedHost,
  normalizeUrl,
} from './workUrl.js'

test('normalizeUrl allows safe HTTPS URLs and rejects HTTP, userinfo, IPs, single-label, and unsafe schemes', () => {
  assert.equal(normalizeUrl('cloudapp.eflowsys.com/app'), 'https://cloudapp.eflowsys.com/app')
  assert.equal(normalizeUrl('https://example.com/wms?a=1'), 'https://example.com/wms?a=1')
  assert.equal(normalizeUrl('https://seller.shopee.co.th/'), 'https://seller.shopee.co.th/')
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
  assert.equal(normalizeUrl('https://sub.localhost/app'), '')
  assert.equal(normalizeUrl('https://printer.local/'), '')
  assert.equal(normalizeUrl('https://intranet/app'), '')
  assert.equal(normalizeUrl('intranet'), '')
  assert.equal(normalizeUrl('https://example.123/'), '')
  assert.equal(normalizeUrl('https://example.a/'), '')
  const tooLong = `https://example.com/${'a'.repeat(MAX_WORK_URL_LEN)}`
  assert.equal(normalizeUrl(tooLong), '')
})

test('isAllowedWorkHost enforces allowed domain list when restrictHosts is true (default)', () => {
  assert.equal(isAllowedWorkHost('https://cloudapp.eflowsys.com/cm_login/index'), true)
  assert.equal(isAllowedWorkHost('https://example.com/wms'), false)
  assert.equal(isAllowedWorkHost('http://cloudapp.eflowsys.com'), false)
  assert.equal(
    isAllowedWorkHost('https://sub.cloudapp.eflowsys.com/app', ['cloudapp.eflowsys.com']),
    true,
  )
  assert.equal(
    isAllowedWorkHost('https://evil-cloudapp.eflowsys.com.attacker.tld/', ['cloudapp.eflowsys.com']),
    false,
  )
  assert.equal(isAllowedWorkHost('https://seller.shopee.co.th/', [], true), false)
})

test('isAllowedWorkHost permits any valid public HTTPS site when restrictHosts is false', () => {
  assert.equal(isAllowedWorkHost('https://seller.shopee.co.th/', ['cloudapp.eflowsys.com'], false), true)
  assert.equal(isAllowedWorkHost('https://sellercenter.lazada.co.th/', [], false), true)
  assert.equal(isAllowedWorkHost('http://seller.shopee.co.th/', [], false), false)
  assert.equal(isAllowedWorkHost('https://localhost/app', [], false), false)
  assert.equal(isAllowedWorkHost('https://192.168.1.10/', [], false), false)
  assert.equal(isAllowedWorkHost('https://intranet/pack', [], false), false)
})

test('normalizeAllowedHost accepts valid domains and https URLs and rejects unsafe/broad entries', () => {
  assert.equal(normalizeAllowedHost('shopee.co.th'), 'shopee.co.th')
  assert.equal(normalizeAllowedHost('.eflowsys.com'), 'eflowsys.com')
  assert.equal(normalizeAllowedHost('https://Seller.Shopee.co.th/portal/product'), 'seller.shopee.co.th')
  assert.equal(normalizeAllowedHost('https://cloudapp.eflowsys.com/'), 'cloudapp.eflowsys.com')

  assert.equal(normalizeAllowedHost(''), '')
  assert.equal(normalizeAllowedHost('http://shopee.co.th'), '')
  assert.equal(normalizeAllowedHost('javascript:alert(1)'), '')
  assert.equal(normalizeAllowedHost('user:pass@shopee.co.th'), '')
  assert.equal(normalizeAllowedHost('https://user@shopee.co.th'), '')
  assert.equal(normalizeAllowedHost('*.shopee.co.th'), '')
  assert.equal(normalizeAllowedHost('localhost'), '')
  assert.equal(normalizeAllowedHost('printer.local'), '')
  assert.equal(normalizeAllowedHost('127.0.0.1'), '')
  assert.equal(normalizeAllowedHost('[::1]'), '')
  assert.equal(normalizeAllowedHost('intranet'), '')
  assert.equal(normalizeAllowedHost('co.th'), '')
  assert.equal(normalizeAllowedHost('com.sg'), '')
  assert.equal(normalizeAllowedHost('co.uk'), '')
  assert.equal(normalizeAllowedHost('..eflowsys.com'), '')
  assert.equal(normalizeAllowedHost('example.com\n'), '')
})

test('getWorkSiteLabel returns clean hostname or empty string', () => {
  assert.equal(getWorkSiteLabel('https://Seller.Shopee.co.th/orders'), 'seller.shopee.co.th')
  assert.equal(getWorkSiteLabel('cloudapp.eflowsys.com/app'), 'cloudapp.eflowsys.com')
  assert.equal(getWorkSiteLabel('http://example.com'), '')
  assert.equal(getWorkSiteLabel(''), '')
})

test('WORK_SITE_PRESETS are all valid HTTPS URLs', () => {
  assert.ok(WORK_SITE_PRESETS.length >= 4)
  for (const preset of WORK_SITE_PRESETS) {
    assert.ok(preset.name.length > 0)
    assert.ok(normalizeUrl(preset.url))
  }
})

test('dead saveWorkUrl and isEflowUrl helpers are removed (T48)', () => {
  assert.equal('saveWorkUrl' in workUrl, false)
  assert.equal('isEflowUrl' in workUrl, false)
})

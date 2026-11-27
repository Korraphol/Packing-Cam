import test from 'node:test'
import assert from 'node:assert/strict'
import { rewriteAbsoluteUrls, rewriteCookie, rewriteReferer } from './eflow-proxy.js'

test('rewriteReferer maps proxy origin back to target origin', () => {
  assert.equal(
    rewriteReferer('http://localhost:3002/cm_login/index?x=1#top', 'http://localhost:3002'),
    'https://cloudapp.eflowsys.com/cm_login/index?x=1#top',
  )
})

test('rewriteReferer falls back to target origin root when missing or external', () => {
  assert.equal(rewriteReferer(undefined, 'http://localhost:3002'), 'https://cloudapp.eflowsys.com/')
  assert.equal(
    rewriteReferer('https://evil.example/page', 'http://localhost:3002'),
    'https://cloudapp.eflowsys.com/',
  )
})

test('rewriteCookie strips Domain and Secure and converts SameSite=None to Lax', () => {
  const raw = 'ASP.NET_SessionId=abc123; Path=/; Domain=cloudapp.eflowsys.com; Secure; HttpOnly; SameSite=None'
  const rewritten = rewriteCookie(raw)
  assert.doesNotMatch(rewritten, /Domain=/i)
  assert.doesNotMatch(rewritten, /;\s*Secure/i)
  assert.match(rewritten, /SameSite=Lax/i)
  assert.match(rewritten, /HttpOnly/i)
})

test('rewriteAbsoluteUrls rewrites plain, JSON-escaped, and protocol-relative URLs', () => {
  const html = [
    '<a href="https://cloudapp.eflowsys.com/app">link</a>',
    '<script>var u = "https:\\/\\/cloudapp.eflowsys.com\\/api";</script>',
    '<img src="//cloudapp.eflowsys.com/logo.png">',
  ].join('\n')

  const result = rewriteAbsoluteUrls(html, 'http://localhost:3002')
  assert.match(result, /http:\/\/localhost:3002\/app/)
  assert.match(result, /http:\\\/\\\/localhost:3002\\\/api/)
  assert.match(result, /\/\/localhost:3002\/logo\.png/)
})

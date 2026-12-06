import assert from 'node:assert/strict'
import test from 'node:test'
import {
  PUBLIC_ISSUE_DISCLOSURE_TEXT,
  buildReportContext,
  canAutoOpenReport,
  canSubmitIssueReport,
  createReportId,
  describeExportResult,
  describeIssueDeliveryStatus,
  describeIssueEndpointSource,
  describeReportKind,
  describeSubmitResult,
  isIgnorableUiError,
  mergeIncidents,
  normalizeUiError,
  primaryIncidentKind,
  removeIncidents,
  requiresCustomEndpointConfirmation,
  unsnoozedIncidents,
} from './issueReport.js'

const hang = { id: '20261204-101500-hang-aaaa1111', kind: 'hang', summary: 'ค้าง' }
const unclean = { id: '20261204-090000-unclean-exit-bbbb2222', kind: 'unclean_exit', summary: 'ปิด' }
const panic = { id: '20261204-110000-panic-cccc3333', kind: 'panic', summary: 'boom' }

test('primaryIncidentKind picks the most severe pending incident', () => {
  assert.equal(primaryIncidentKind([]), 'manual')
  assert.equal(primaryIncidentKind(null), 'manual')
  assert.equal(primaryIncidentKind([unclean, hang]), 'hang')
  assert.equal(primaryIncidentKind([unclean, hang, panic]), 'panic')
  assert.equal(primaryIncidentKind([{ id: 'x', kind: 'weird' }]), 'manual')
})

test('describeReportKind falls back to the manual report text', () => {
  assert.equal(describeReportKind('hang').defaultTitle, 'โปรแกรมค้าง ไม่ตอบสนอง')
  assert.equal(describeReportKind('nope').heading, 'รายงานปัญหา')
})

test('mergeIncidents de-duplicates by id, replaces updated ones and keeps order', () => {
  const recovered = { ...hang, summary: 'ค้าง 25 วินาที แล้วกลับมาทำงานต่อ' }
  const merged = mergeIncidents([hang, unclean], [recovered, panic, null, { kind: 'no-id' }])
  assert.deepEqual(
    merged.map((i) => i.id),
    [unclean.id, hang.id, panic.id],
  )
  assert.equal(merged.find((i) => i.id === hang.id).summary, recovered.summary)
  assert.deepEqual(mergeIncidents(null, panic), [panic])
  assert.deepEqual(removeIncidents(merged, [hang.id, panic.id]), [unclean])
})

test('unsnoozedIncidents hides incidents postponed with "later"', () => {
  assert.deepEqual(unsnoozedIncidents([hang, panic], new Set([hang.id])), [panic])
  assert.deepEqual(unsnoozedIncidents([hang], [hang.id]), [])
  assert.deepEqual(unsnoozedIncidents([hang], undefined), [hang])
})

test('canAutoOpenReport never interrupts station tab, recording, or another dialog', () => {
  assert.equal(canAutoOpenReport({}), true)
  assert.equal(canAutoOpenReport({ view: 'station' }), false)
  assert.equal(canAutoOpenReport({ busy: true }), false)
  assert.equal(canAutoOpenReport({ dialogOpen: true }), false)
  assert.equal(canAutoOpenReport({ otherModalOpen: true }), false)
})

test('public disclosure, consent gate, reportId, and custom endpoint confirmation helpers (T16/T36/T39)', () => {
  assert.equal(
    PUBLIC_ISSUE_DISCLOSURE_TEXT,
    'รายงานนี้จะถูกเผยแพร่เป็นสาธารณะบน github.com ทุกคนบนอินเทอร์เน็ตสามารถอ่านได้',
  )
  assert.equal(canSubmitIssueReport({ sending: false, publicConsent: false }), false)
  assert.equal(canSubmitIssueReport({ sending: true, publicConsent: true }), false)
  assert.equal(canSubmitIssueReport({ sending: false, publicConsent: true }), true)

  const id1 = createReportId()
  const id2 = createReportId()
  assert.ok(id1.length > 0 && id1.length <= 80)
  assert.match(id1, /^[A-Za-z0-9_-]+$/)
  assert.notEqual(id1, id2)

  assert.equal(
    requiresCustomEndpointConfirmation({
      nextEndpoint: 'https://custom.example/v1/report',
      savedEndpoint: 'https://default.workers.dev/v1/report',
    }),
    true,
  )
  assert.equal(
    requiresCustomEndpointConfirmation({
      nextEndpoint: 'https://default.workers.dev/v1/report',
      savedEndpoint: 'https://default.workers.dev/v1/report',
    }),
    false,
  )
  assert.equal(
    requiresCustomEndpointConfirmation({ nextEndpoint: '   ', savedEndpoint: '' }),
    false,
  )
})

test('buildReportContext keeps flat, short, printable values only', () => {
  const ctx = buildReportContext({
    view: 'station',
    fps: 30,
    ready: false,
    empty: '',
    missing: null,
    'bad key': 'x',
    actualVideo: { width: 1920, height: 1080 },
    note: `a\u0007b\n${'x'.repeat(400)}`,
  })
  assert.equal(ctx.view, 'station')
  assert.equal(ctx.fps, '30')
  assert.equal(ctx.ready, 'false')
  assert.equal(ctx.actualVideo, '{"width":1920,"height":1080}')
  assert.equal('empty' in ctx, false)
  assert.equal('missing' in ctx, false)
  assert.equal('bad key' in ctx, false)
  assert.equal(ctx.note.length, 300)
  assert.ok(!/[\u0000-\u001f]/.test(ctx.note))
})

test('normalizeUiError understands errors, events, rejections and strings', () => {
  const err = new TypeError('x is undefined')
  assert.equal(normalizeUiError(err).message, 'TypeError: x is undefined')
  assert.ok(normalizeUiError(err).stack.includes('x is undefined'))
  assert.equal(normalizeUiError({ error: err, message: 'ignored' }).message, 'TypeError: x is undefined')
  assert.equal(normalizeUiError({ reason: 'nope' }).message, 'nope')
  assert.equal(normalizeUiError({ reason: new Error('async') }).message, 'Error: async')
  assert.equal(
    normalizeUiError({ message: 'Uncaught', filename: 'app.js', lineno: 7 }).message,
    'Uncaught (app.js:7)',
  )
  assert.equal(normalizeUiError(42).message, '42')
})

test('isIgnorableUiError skips noise', () => {
  assert.equal(isIgnorableUiError('ResizeObserver loop completed with undelivered notifications.'), true)
  assert.equal(isIgnorableUiError('Script error.'), true)
  assert.equal(isIgnorableUiError(''), true)
  assert.equal(isIgnorableUiError('TypeError: x is undefined'), false)
})

test('describeSubmitResult explains api, relay and browser outcomes', () => {
  assert.match(describeSubmitResult({ method: 'api', issueNumber: 12 }), /ส่งรายงานเข้า GitHub Issue #12 เรียบร้อยแล้ว/)
  assert.match(describeSubmitResult({ method: 'relay', issueNumber: 45 }), /ส่งรายงานเข้า GitHub Issue #45 เรียบร้อยแล้ว/)
  assert.equal(
    describeSubmitResult({ method: 'relay' }),
    'ส่งรายงานเข้า GitHub Issue เรียบร้อยแล้ว ขอบคุณที่ช่วยแจ้งปัญหา',
  )
  const browser = describeSubmitResult({ method: 'browser', savedPath: 'C:\\r\\report.md' })
  assert.match(browser, /report\.md/)
  assert.match(browser, /Submit new issue/)
  assert.equal(describeSubmitResult(null), '')
})

test('describeIssueEndpointSource maps bundled, config, env and none', () => {
  assert.equal(describeIssueEndpointSource('bundled'), 'ค่าเริ่มต้นที่ฝังในโปรแกรม')
  assert.equal(describeIssueEndpointSource('config'), 'ตั้งค่าเอง')
  assert.equal(describeIssueEndpointSource('env'), 'ตัวแปรแวดล้อม (ENV)')
  assert.equal(describeIssueEndpointSource('none'), 'ยังไม่ได้ตั้งค่า')
  assert.equal(describeIssueEndpointSource(''), 'ยังไม่ได้ตั้งค่า')
})

test('describeIssueDeliveryStatus distinguishes token, relay and browser modes', () => {
  const tokenWins = describeIssueDeliveryStatus({
    issueRepo: 'Org/Repo',
    hasIssueToken: true,
    hasIssueRelay: true,
    issueEndpoint: 'https://relay.example.workers.dev/v1/report',
    issueEndpointSource: 'bundled',
    canSubmitDirectly: true,
  })
  assert.equal(tokenWins.mode, 'token')
  assert.equal(tokenWins.tag, 'ส่งตรง (GitHub Token)')
  assert.equal(tokenWins.canSubmitDirectly, true)
  assert.match(tokenWins.description, /Org\/Repo/)

  const relayOnly = describeIssueDeliveryStatus({
    issueRepo: 'Korraphol/Packing-Cam',
    hasIssueToken: false,
    hasIssueRelay: true,
    issueEndpoint: 'https://relay.example.workers.dev/v1/report',
    issueEndpointSource: 'bundled',
    canSubmitDirectly: true,
  })
  assert.equal(relayOnly.mode, 'relay')
  assert.equal(relayOnly.tag, 'พร้อมส่งตรงอัตโนมัติ')
  assert.equal(relayOnly.canSubmitDirectly, true)
  assert.match(relayOnly.description, /ค่าเริ่มต้นที่ฝังในโปรแกรม/)

  const browserOnly = describeIssueDeliveryStatus({
    issueRepo: 'Korraphol/Packing-Cam',
    hasIssueToken: false,
    hasIssueRelay: false,
    issueEndpoint: '',
    issueEndpointSource: 'none',
    canSubmitDirectly: false,
  })
  assert.equal(browserOnly.mode, 'browser')
  assert.equal(browserOnly.tag, 'ส่งผ่านเบราว์เซอร์')
  assert.equal(browserOnly.canSubmitDirectly, false)
  assert.match(browserOnly.description, /เบราว์เซอร์|หน้า GitHub/)
})

test('describeExportResult shows where the log was saved', () => {
  const masked = describeExportResult({ path: 'D:\\ส่งIT\\PackingCam-log.txt', redacted: true })
  assert.match(masked, /PackingCam-log\.txt/)
  assert.match(masked, /ปิดบัง/)
  assert.match(describeExportResult({ path: 'x.txt', redacted: false }), /ไม่ได้ปิดบัง/)
  assert.equal(describeExportResult(null), '')
  assert.equal(describeExportResult({}), '')
})

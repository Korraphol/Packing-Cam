import assert from 'node:assert/strict'
import test from 'node:test'
import {
  AUTO_REFRESH_MIN_INTERVAL_MS,
  HISTORY_MAX_LIMIT,
  buildClipPresenceQuery,
  computeHasMore,
  computeRefreshLimit,
  formatClipMissingNotice,
  isClipMissingFromProbe,
  isMissingClipError,
  isSameVideoSnapshot,
  isVideoInLoadedWindow,
  reconcileLastVideo,
  reconcileSelectedVideo,
  shouldAutoRefresh,
} from './historySync.js'

function clip(id, createdAt, overrides = {}) {
  return {
    id,
    order: overrides.order ?? `ORD-${id}`,
    operator: overrides.operator ?? 'Ann',
    station: overrides.station ?? 'PACK-01',
    width: 1920,
    height: 1080,
    fps: 30,
    duration_ms: 15_000,
    bytes: 5_000_000,
    file: overrides.file ?? `videos/2026/12/04/ORD-${id}.mp4`,
    url: overrides.url ?? `http://127.0.0.1:9999/media/tok/videos/2026/12/04/ORD-${id}.mp4`,
    created_at: createdAt,
    ended_at: createdAt,
    pinned: overrides.pinned ?? false,
    sha256: overrides.sha256 ?? `hash-${id}`,
  }
}

test('computeRefreshLimit preserves loaded pages within bounds', () => {
  assert.equal(computeRefreshLimit(0, 30), 30)
  assert.equal(computeRefreshLimit(12, 30), 30)
  assert.equal(computeRefreshLimit(60, 30), 60)
  assert.equal(computeRefreshLimit(250, 30), HISTORY_MAX_LIMIT)
  assert.equal(computeRefreshLimit(Number.NaN, 30), 30)
})

test('computeHasMore prefers explicit backend hasMore and falls back to page size', () => {
  assert.equal(computeHasMore({ items: [clip(1, '2026-12-04T10:00:00Z')], hasMore: true }, 30), true)
  assert.equal(
    computeHasMore({ items: Array.from({ length: 30 }, (_, i) => clip(i, '2026-12-04T10:00:00Z')), hasMore: false }, 30),
    false,
  )
  assert.equal(computeHasMore({ items: [], has_more: true }, 30), true)
  assert.equal(
    computeHasMore({ items: Array.from({ length: 30 }, (_, i) => clip(i, '2026-12-04T10:00:00Z')) }, 30),
    true,
  )
  assert.equal(computeHasMore({ items: [clip(1, '2026-12-04T10:00:00Z')] }, 30), false)
})

test('isVideoInLoadedWindow compares (created_at DESC, id DESC) boundaries accurately', () => {
  const items = [
    clip(10, '2026-12-04T10:10:00Z'),
    clip(8, '2026-12-04T10:05:00Z'),
  ]
  assert.equal(isVideoInLoadedWindow(clip(9, '2026-12-04T10:08:00Z'), items), true)
  assert.equal(isVideoInLoadedWindow(clip(9, '2026-12-04T10:05:00Z'), items), true)
  assert.equal(isVideoInLoadedWindow(clip(8, '2026-12-04T10:05:00Z'), items), true)
  assert.equal(isVideoInLoadedWindow(clip(7, '2026-12-04T10:05:00Z'), items), false)
  assert.equal(isVideoInLoadedWindow(clip(99, '2026-12-04T10:04:00Z'), items), false)
  assert.equal(isVideoInLoadedWindow(clip(1, '2026-12-04T10:04:00Z'), []), false)
})

test('reconcileSelectedVideo preserves exact object reference when unchanged', () => {
  const selected = clip(5, '2026-12-04T10:05:00Z')
  const refreshedCopy = clip(5, '2026-12-04T10:05:00Z')
  assert.equal(isSameVideoSnapshot(selected, refreshedCopy), true)

  const res = reconcileSelectedVideo(selected, [refreshedCopy], { hasMore: false })
  assert.equal(res.removed, false)
  assert.equal(res.selected, selected, 'must preserve reference to avoid disturbing video playback')
})

test('reconcileSelectedVideo updates selected object when metadata changed', () => {
  const selected = clip(5, '2026-12-04T10:05:00Z', { pinned: false })
  const updated = clip(5, '2026-12-04T10:05:00Z', { pinned: true })

  const res = reconcileSelectedVideo(selected, [updated], { hasMore: false })
  assert.equal(res.removed, false)
  assert.equal(res.selected, updated)
  assert.equal(res.selected.pinned, true)
})

test('reconcileSelectedVideo clears clip deleted from unfiltered list (complete or within page window)', () => {
  const a = clip(3, '2026-12-04T10:03:00Z')
  const b = clip(2, '2026-12-04T10:02:00Z')
  const c = clip(1, '2026-12-04T10:01:00Z')

  // Complete unfiltered list (hasMore: false)
  const completeRes = reconcileSelectedVideo(b, [a, c], { hasMore: false, filtersActive: false })
  assert.deepEqual(completeRes, { selected: null, removed: true })

  // Paginated unfiltered list (hasMore: true), b is newer than tail c
  const windowedRes = reconcileSelectedVideo(b, [a, c], { hasMore: true, filtersActive: false })
  assert.deepEqual(windowedRes, { selected: null, removed: true })

  // Paginated unfiltered list (hasMore: true), older clip beyond loaded tail is NOT falsely cleared
  const older = clip(0, '2026-12-04T09:00:00Z')
  const beyondRes = reconcileSelectedVideo(older, [a, c], { hasMore: true, filtersActive: false })
  assert.equal(beyondRes.removed, false)
  assert.equal(beyondRes.selected, older)
})

test('reconcileSelectedVideo handles filtered refreshes without falsely clearing clips on filter change', () => {
  const a = clip(3, '2026-12-04T10:03:00Z')
  const b = clip(2, '2026-12-04T10:02:00Z')

  // Same filter refresh where selected clip vanished -> cleared
  const sameFilterRes = reconcileSelectedVideo(a, [], {
    hasMore: false,
    filtersActive: true,
    prevItems: [a, b],
  })
  assert.deepEqual(sameFilterRes, { selected: null, removed: true })

  // New filter applied (prevItems empty) where selected clip simply does not match new filter -> preserved
  const newFilterRes = reconcileSelectedVideo(a, [b], {
    hasMore: false,
    filtersActive: true,
    prevItems: [],
  })
  assert.equal(newFilterRes.removed, false)
  assert.equal(newFilterRes.selected, a)
})

test('reconcileSelectedVideo handles clips opened from recent while History has another filter', () => {
  const fromRecent = clip(10, '2026-12-04T12:00:00Z')
  const other = clip(1, '2026-12-01T08:00:00Z')

  // Still present in recent -> preserved with same ref
  const stillThere = reconcileSelectedVideo(fromRecent, [other], {
    hasMore: false,
    filtersActive: true,
    prevItems: [other],
    recent: [clip(10, '2026-12-04T12:00:00Z')],
    prevRecent: [fromRecent],
  })
  assert.equal(stillThere.removed, false)
  assert.equal(stillThere.selected, fromRecent)

  // Deleted externally -> vanishes from recent -> cleared
  const vanished = reconcileSelectedVideo(fromRecent, [other], {
    hasMore: false,
    filtersActive: true,
    prevItems: [other],
    recent: [other],
    prevRecent: [fromRecent, other],
    recentLimit: 8,
  })
  assert.deepEqual(vanished, { selected: null, removed: true })
})

test('reconcileSelectedVideo honors forceMissingFile immediately', () => {
  const a = clip(5, '2026-12-04T10:05:00Z')
  const res = reconcileSelectedVideo(a, [a], { forceMissingFile: a.file })
  assert.deepEqual(res, { selected: null, removed: true })
})

test('reconcileLastVideo clears missing lastVideo and preserves unchanged reference', () => {
  const latest = clip(12, '2026-12-04T12:00:00Z')
  const older = clip(11, '2026-12-04T11:00:00Z')

  assert.equal(reconcileLastVideo(latest, [clip(12, '2026-12-04T12:00:00Z'), older]), latest)
  assert.equal(reconcileLastVideo(latest, [older], { recentLimit: 8 }), null)
  assert.equal(reconcileLastVideo(latest, [latest], { forceMissingFile: latest.file }), null)

  // Older than full recent window -> not falsely cleared
  const ancient = clip(1, '2026-12-01T01:00:00Z')
  const fullRecent = Array.from({ length: 8 }, (_, i) =>
    clip(20 - i, `2026-12-04T1${i}:00:00Z`),
  )
  assert.equal(reconcileLastVideo(ancient, fullRecent, { recentLimit: 8 }), ancient)
})

test('isMissingClipError matches missing-file/record errors and rejects unrelated errors', () => {
  assert.equal(isMissingClipError('ไม่พบไฟล์วิดีโอในเครื่อง'), true)
  assert.equal(isMissingClipError('ไม่พบโฟลเดอร์เก็บวิดีโอ'), true)
  assert.equal(
    isMissingClipError(new Error('ไม่พบไฟล์วิดีโอในเครื่อง — คลิปอาจถูกลบหรือย้ายออกไปแล้ว')),
    true,
  )
  assert.equal(isMissingClipError('ไม่พบข้อมูลคลิปในฐานข้อมูล'), true)
  assert.equal(isMissingClipError('ไม่พบไฟล์ต้นฉบับสำหรับส่งออก'), true)
  assert.equal(isMissingClipError('ENOENT: no such file or directory'), true)
  assert.equal(isMissingClipError('The system cannot find the file specified.'), true)
  assert.equal(isMissingClipError('The system cannot find the path specified.'), true)

  assert.equal(isMissingClipError('ไม่สามารถส่งออก: ค่า SHA-256 ของไฟล์ไม่ตรงกับที่บันทึกไว้'), false)
  assert.equal(isMissingClipError('เปิด Explorer ไม่สำเร็จ: access denied'), false)
  assert.equal(isMissingClipError(''), false)
  assert.equal(isMissingClipError(null), false)
})

test('shouldAutoRefresh enforces view filter, inFlight lock, throttle interval, and force override', () => {
  assert.equal(
    shouldAutoRefresh({ now: 5000, lastRefreshAt: 1000, view: 'history', inFlight: false }),
    true,
  )
  assert.equal(
    shouldAutoRefresh({
      now: 1000 + AUTO_REFRESH_MIN_INTERVAL_MS - 1,
      lastRefreshAt: 1000,
      view: 'history',
      inFlight: false,
    }),
    false,
  )
  assert.equal(
    shouldAutoRefresh({
      now: 1100,
      lastRefreshAt: 1000,
      view: 'history',
      inFlight: false,
      force: true,
    }),
    true,
  )
  assert.equal(
    shouldAutoRefresh({ now: 5000, lastRefreshAt: 0, view: 'history', inFlight: true, force: true }),
    false,
  )
  assert.equal(
    shouldAutoRefresh({ now: 5000, lastRefreshAt: 0, view: 'settings', inFlight: false, force: true }),
    false,
  )
  assert.equal(
    shouldAutoRefresh({ now: 5000, lastRefreshAt: 0, view: 'station', inFlight: false }),
    true,
  )
})

test('formatClipMissingNotice formats Thai notice with or without order code', () => {
  assert.match(formatClipMissingNotice({ order: 'ORD-42' }), /ORD-42/)
  assert.match(formatClipMissingNotice({ order: 'ORD-42' }), /ถูกลบหรือย้ายออกจากโฟลเดอร์/)
  assert.match(formatClipMissingNotice(null), /ไม่พบไฟล์คลิปที่เลือกแล้ว/)
})

test('buildClipPresenceQuery and isClipMissingFromProbe verify clip existence accurately', () => {
  const target = clip(5, '2026-12-04T10:05:00+00:00')
  const q = buildClipPresenceQuery(target)
  assert.equal(q.order, 'ORD-5')
  assert.equal(q.limit, 50)
  assert.equal(q.beforeCreatedAt, '2026-12-04T10:05:01.000Z')

  // Unparseable timestamp falls back to max limit without cursor
  const qFallback = buildClipPresenceQuery({ order: 'ORD-X', created_at: '' })
  assert.equal(qFallback.beforeCreatedAt, null)
  assert.equal(qFallback.limit, HISTORY_MAX_LIMIT)

  // Present -> not missing
  assert.equal(isClipMissingFromProbe(target, { items: [target], hasMore: false }, 50), false)
  // Present in DB but flagged missing on disk -> missing
  assert.equal(
    isClipMissingFromProbe(target, { items: [{ ...target, missing: true }], hasMore: false }, 50),
    true,
  )
  // Absent and complete -> missing
  assert.equal(isClipMissingFromProbe(target, { items: [], hasMore: false }, 50), true)
  // Absent but window spans past target -> missing
  assert.equal(
    isClipMissingFromProbe(
      target,
      { items: [clip(4, '2026-12-04T10:04:00+00:00')], hasMore: true },
      50,
    ),
    true,
  )
  // Absent and hasMore true, all returned items are newer than target -> inconclusive (not missing)
  assert.equal(
    isClipMissingFromProbe(
      target,
      { items: [clip(9, '2026-12-04T10:09:00+00:00')], hasMore: true },
      50,
    ),
    false,
  )
})

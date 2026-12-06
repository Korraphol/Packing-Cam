export const AUTO_REFRESH_MIN_INTERVAL_MS = 1200
export const HISTORY_MAX_LIMIT = 200

const VIDEO_COMPARE_FIELDS = [
  'id',
  'order',
  'operator',
  'station',
  'width',
  'height',
  'fps',
  'duration_ms',
  'bytes',
  'file',
  'url',
  'created_at',
  'ended_at',
  'pinned',
  'sha256',
  'origin',
  'missing',
]

const MISSING_CLIP_PATTERNS = [
  'ไม่พบไฟล์วิดีโอในเครื่อง',
  'ไม่พบโฟลเดอร์เก็บวิดีโอ',
  'ไม่พบข้อมูลคลิปในฐานข้อมูล',
  'ไม่พบไฟล์ต้นฉบับสำหรับส่งออก',
  'ไม่พบตำแหน่งไฟล์ใน shell',
  'ไม่พบคลิป',
  'enoent',
  'file not found',
  'no such file',
  'cannot find the file',
  'cannot find the path',
]

export function computeRefreshLimit(
  loadedCount,
  pageSize = 30,
  maxLimit = HISTORY_MAX_LIMIT,
) {
  const safeMax = Number.isFinite(maxLimit) && maxLimit > 0 ? Math.trunc(maxLimit) : HISTORY_MAX_LIMIT
  const safePage = Number.isFinite(pageSize) && pageSize > 0 ? Math.trunc(pageSize) : 30
  const safeLoaded =
    Number.isFinite(loadedCount) && loadedCount > 0 ? Math.trunc(loadedCount) : 0
  return Math.min(safeMax, Math.max(safePage, safeLoaded))
}

export function computeHasMore(data, requestedLimit) {
  if (typeof data?.hasMore === 'boolean') return data.hasMore
  if (typeof data?.has_more === 'boolean') return data.has_more
  const items = Array.isArray(data?.items) ? data.items : []
  return Number.isFinite(requestedLimit) && requestedLimit > 0 && items.length >= requestedLimit
}

export function isSameVideoSnapshot(a, b) {
  if (a === b) return true
  if (!a || !b || typeof a !== 'object' || typeof b !== 'object') return false
  for (const field of VIDEO_COMPARE_FIELDS) {
    if (a[field] !== b[field]) return false
  }
  return true
}

export function isVideoInLoadedWindow(video, items) {
  if (!video || !Array.isArray(items) || items.length === 0) return false
  const tail = items[items.length - 1]
  if (!tail || typeof video.created_at !== 'string' || typeof tail.created_at !== 'string') {
    return false
  }
  if (video.created_at > tail.created_at) return true
  if (video.created_at < tail.created_at) return false
  if (typeof video.id === 'number' && typeof tail.id === 'number') {
    return video.id >= tail.id
  }
  return true
}

export function reconcileSelectedVideo(
  selected,
  items = [],
  {
    hasMore = false,
    filtersActive = false,
    prevItems = [],
    recent = null,
    prevRecent = [],
    recentLimit = 8,
    forceMissingFile = '',
  } = {},
) {
  if (!selected) return { selected: null, removed: false }

  if (forceMissingFile && selected.file === forceMissingFile) {
    return { selected: null, removed: true }
  }

  const list = Array.isArray(items) ? items : []
  const freshInList = list.find((item) => item && item.file === selected.file)
  if (freshInList) {
    return {
      selected: isSameVideoSnapshot(selected, freshInList) ? selected : freshInList,
      removed: false,
    }
  }

  const recentList = Array.isArray(recent) ? recent : null
  if (recentList) {
    const freshInRecent = recentList.find((item) => item && item.file === selected.file)
    if (freshInRecent) {
      return {
        selected: isSameVideoSnapshot(selected, freshInRecent) ? selected : freshInRecent,
        removed: false,
      }
    }
  }

  if (!filtersActive) {
    if (!hasMore || isVideoInLoadedWindow(selected, list)) {
      return { selected: null, removed: true }
    }
  }

  const wasInPrevItems =
    Array.isArray(prevItems) && prevItems.some((item) => item && item.file === selected.file)
  if (wasInPrevItems && (!hasMore || list.length === 0 || isVideoInLoadedWindow(selected, list))) {
    return { selected: null, removed: true }
  }

  const wasInPrevRecent =
    Array.isArray(prevRecent) && prevRecent.some((item) => item && item.file === selected.file)
  if (
    recentList &&
    wasInPrevRecent &&
    (recentList.length < recentLimit || isVideoInLoadedWindow(selected, recentList))
  ) {
    return { selected: null, removed: true }
  }

  return { selected, removed: false }
}

export function reconcileLastVideo(
  lastVideo,
  recent,
  { recentLimit = 8, forceMissingFile = '' } = {},
) {
  if (!lastVideo) return null
  if (forceMissingFile && lastVideo.file === forceMissingFile) return null
  if (!Array.isArray(recent)) return lastVideo

  const fresh = recent.find((item) => item && item.file === lastVideo.file)
  if (fresh) {
    return isSameVideoSnapshot(lastVideo, fresh) ? lastVideo : fresh
  }

  if (recent.length < recentLimit || isVideoInLoadedWindow(lastVideo, recent)) {
    return null
  }

  return lastVideo
}

export function isMissingClipError(errorOrMessage) {
  const raw =
    typeof errorOrMessage === 'string'
      ? errorOrMessage
      : String(errorOrMessage?.message ?? errorOrMessage ?? '')
  const normalized = raw.trim().toLowerCase()
  if (!normalized) return false
  return MISSING_CLIP_PATTERNS.some((pattern) => normalized.includes(pattern))
}

export function shouldAutoRefresh({
  now,
  lastRefreshAt = 0,
  minIntervalMs = AUTO_REFRESH_MIN_INTERVAL_MS,
  inFlight = false,
  view = 'station',
  force = false,
} = {}) {
  if (view !== 'history' && view !== 'station') return false
  if (inFlight) return false
  if (force) return true
  if (!Number.isFinite(now)) return false
  return now - lastRefreshAt >= minIntervalMs
}

export function formatClipMissingNotice(video) {
  const order = String(video?.order ?? '').trim()
  if (order) {
    return `ไม่พบไฟล์คลิปของออเดอร์ ${order} แล้ว (อาจถูกลบหรือย้ายออกจากโฟลเดอร์) — อัปเดตรายการให้ตรงกับไฟล์จริงแล้ว`
  }
  return 'ไม่พบไฟล์คลิปที่เลือกแล้ว (อาจถูกลบหรือย้ายออกจากโฟลเดอร์) — อัปเดตรายการให้ตรงกับไฟล์จริงแล้ว'
}

export function buildClipPresenceQuery(video) {
  const parsed = Date.parse(video?.created_at ?? '')
  const beforeCreatedAt = Number.isFinite(parsed) ? new Date(parsed + 1000).toISOString() : null
  return {
    order: video?.order || '',
    limit: beforeCreatedAt ? 50 : HISTORY_MAX_LIMIT,
    offset: 0,
    beforeCreatedAt,
    beforeId: null,
  }
}

export function isClipMissingFromProbe(video, data, requestedLimit = 50) {
  if (!video?.file) return false
  const items = Array.isArray(data?.items) ? data.items : []
  const found = items.find((item) => item && item.file === video.file)
  if (found) return Boolean(found.missing)
  const hasMore = computeHasMore(data, requestedLimit)
  if (!hasMore) return true
  return isVideoInLoadedWindow(video, items)
}

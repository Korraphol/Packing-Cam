// Dev-only simulated backend for previewing the UI in a normal browser.
// Loaded by main.jsx only when `import.meta.env.DEV` and the URL has `?mock`, so it is
// never part of the production bundle. Shapes follow src-tauri/src/commands.rs DTOs.

import { version as APP_VERSION } from '../../package.json'
import {
  EFLOW_HOST,
  getWorkSiteLabel,
  isAllowedWorkHost,
  normalizeAllowedHost,
  normalizeUrl,
} from '../lib/workUrl.js'

const GB = 1024 * 1024 * 1024
const OPERATORS = ['สมชาย ใจดี', 'Nok', 'EMP-0142', 'วิภาวรรณ']
const STATIONS = ['PACK-01', 'PACK-02']

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms))
}

function fakeHash(seed) {
  let out = ''
  let x = Math.imul(seed, 2654435761) >>> 0
  for (let i = 0; i < 64; i += 1) {
    x = (Math.imul(x, 1103515245) + 12345) >>> 0
    out += ((x >>> 16) % 16).toString(16)
  }
  return out
}

function pad(n) {
  return String(n).padStart(2, '0')
}

function makeVideo(id, createdAt, overrides = {}) {
  const durationMs = overrides.duration_ms ?? 25_000 + ((id * 7919) % 240_000)
  const order = overrides.order ?? `SO-2611${pad(id % 97)}${String(1000 + id).slice(-4)}`
  const d = new Date(createdAt)
  const file = `${d.getFullYear()}/${pad(d.getMonth() + 1)}/${pad(d.getDate())}/${order}_${pad(
    d.getHours(),
  )}${pad(d.getMinutes())}${pad(d.getSeconds())}_${fakeHash(id).slice(0, 8)}.mp4`
  return {
    id,
    order,
    operator: overrides.operator ?? OPERATORS[id % OPERATORS.length],
    station: overrides.station ?? STATIONS[id % STATIONS.length],
    width: 1920,
    height: 1080,
    fps: 30,
    duration_ms: durationMs,
    bytes: Math.round((5_000_000 / 8) * (durationMs / 1000)),
    file,
    url: '',
    created_at: new Date(createdAt).toISOString(),
    ended_at: new Date(createdAt + durationMs).toISOString(),
    pinned: overrides.pinned ?? id % 11 === 0,
    sha256: fakeHash(id + 17),
    origin: overrides.origin ?? (id === 1 ? 'legacy' : id === 2 ? 'reconciled' : 'recorded'),
    missing: overrides.missing ?? false,
  }
}

function seedVideos(count) {
  const items = []
  let t = Date.now() - 20 * 60_000
  for (let id = count; id >= 1; id -= 1) {
    items.push(makeVideo(id, t))
    t -= 6 * 60_000 + ((id * 104729) % (50 * 60_000))
  }
  return items
}

function makePreviewDataUrl() {
  const canvas = document.createElement('canvas')
  canvas.width = 960
  canvas.height = 540
  const ctx = canvas.getContext('2d')
  const grad = ctx.createLinearGradient(0, 0, 960, 540)
  grad.addColorStop(0, '#3b3f45')
  grad.addColorStop(1, '#1d2024')
  ctx.fillStyle = grad
  ctx.fillRect(0, 0, 960, 540)
  ctx.fillStyle = '#8a6a43'
  ctx.fillRect(330, 170, 300, 220)
  ctx.fillStyle = '#a5845a'
  ctx.fillRect(330, 170, 300, 46)
  ctx.fillStyle = '#e9e2d4'
  ctx.fillRect(420, 280, 120, 60)
  ctx.fillStyle = '#222'
  for (let x = 428; x < 532; x += 6) ctx.fillRect(x, 288, x % 4 ? 2 : 4, 40)
  ctx.fillStyle = 'rgba(255,255,255,0.35)'
  ctx.font = '600 22px sans-serif'
  ctx.fillText('MOCK CAMERA — dev preview', 340, 470)
  return canvas.toDataURL('image/jpeg', 0.85)
}

export function installTauriMock() {
  if (window.__TAURI_INTERNALS__) return

  const callbacks = new Map()
  let nextCallbackId = 1
  const listeners = new Map()
  let nextEventId = 1
  const failNext = new Map()

  const state = {
    videoDir: 'D:\\PackingCam\\videos',
    workUrl: '',
    workSites: [],
    restrictWorkHosts: false,
    allowedWorkHosts: [EFLOW_HOST],
    cameraSource: 'usb',
    cctvUrl: '',
    videoQuality: 'balanced',
    cameraFocusMode: 'auto',
    cameraFocusValue: null,
    retentionDays: 30,
    maxRecordingMinutes: 60,
    autoCleanupMinFreeGb: 0,
    diskFreeBytes: 186.4 * GB,
    diskTotalBytes: 500 * GB,
    updateRepo: 'Korraphol/Packing-Cam',
    hasUpdateToken: false,
    issueRepo: 'Korraphol/Packing-Cam',
    hasIssueToken: false,
    issueRedact: true,
    issueEndpoint: '',
    issueEndpointSource: 'none',
    incidents: [],
    issueCount: 0,
    inAppUpdateEnabled: false,
    updateRepoReadOnly: true,
    recoveredFiles: 0,
    camera: null,
    cameraGen: 0,
    recording: null,
    videos: seedVideos(47),
    nextId: 1000,
    theme: null,
    calls: [],
  }
  const previewUrl = makePreviewDataUrl()
  const cameras = [
    { id: 'usb-c920', label: 'HD Pro Webcam C920' },
    { id: 'usb-generic', label: 'USB2.0 Camera' },
  ]

  function runtimeInfo() {
    return {
      mode: 'desktop',
      appVersion: APP_VERSION,
      uninstallMethod: 'nsis',
      previewUrl,
      videoDir: state.videoDir,
      retentionDays: state.retentionDays,
      diskFreeBytes: state.diskFreeBytes,
      diskTotalBytes: state.diskTotalBytes,
      workUrl: state.workUrl,
      workSites: state.workSites.map((site) => ({ ...site })),
      restrictWorkHosts: state.restrictWorkHosts,
      allowedWorkHosts: [...state.allowedWorkHosts],
      cameraSource: state.cameraSource,
      cctvUrl: state.cctvUrl,
      videoQuality: state.videoQuality,
      cameraFocusMode: state.cameraFocusMode,
      cameraFocusValue: state.cameraFocusValue,
      maxRecordingMinutes: state.maxRecordingMinutes,
      autoCleanupMinFreeGb: state.autoCleanupMinFreeGb,
      updateRepo: state.updateRepo,
      hasUpdateToken: state.hasUpdateToken,
      issueRepo: state.issueRepo,
      hasIssueToken: state.hasIssueToken,
      issueRedact: state.issueRedact,
      issueEndpoint: state.issueEndpoint,
      issueEndpointSource: state.issueEndpointSource,
      hasIssueRelay: Boolean(state.issueEndpoint),
      canSubmitDirectly: Boolean(state.hasIssueToken || state.issueEndpoint),
      inAppUpdateEnabled: state.inAppUpdateEnabled,
      updateRepoReadOnly: state.updateRepoReadOnly,
      configLoadDegraded: false,
      configLoadError: null,
      recoveredFiles: state.recoveredFiles,
      logDir: 'C:\\Users\\packer\\AppData\\Local\\PackingCam\\logs',
      activeRecording: state.recording
        ? {
            order: state.recording.order,
            startedAtMs: state.recording.startedAtMs,
            width: 1920,
            height: 1080,
            fps: 30,
            deviceLabel: cameras[0].label,
          }
        : null,
    }
  }

  function mockIncident(kind, summary) {
    const now = new Date()
    const stamp = now.toISOString().replace(/[-:T]/g, '').slice(0, 14)
    return {
      id: `${stamp.slice(0, 8)}-${stamp.slice(8)}-${kind.replace('_', '-')}-${Math.random().toString(16).slice(2, 10)}`,
      kind,
      occurredAt: now.toISOString(),
      appVersion: APP_VERSION,
      sessionId: 'mock',
      summary,
      details: '',
    }
  }

  function unsupportedFocusState() {
    return {
      supported: false,
      supportsAuto: false,
      supportsManual: false,
      mode: 'unsupported',
      value: 0,
      min: 0,
      max: 0,
      step: 1,
      defaultValue: 0,
    }
  }

  function currentFocusState() {
    if (state.camera?.source !== 'usb' || state.camera?.device?.id !== 'usb-c920') {
      return unsupportedFocusState()
    }
    const mode = state.cameraFocusMode === 'manual' ? 'manual' : 'auto'
    const min = 0
    const max = 250
    const step = 5
    const defaultValue = 30
    const rawVal = typeof state.cameraFocusValue === 'number' ? state.cameraFocusValue : defaultValue
    const clamped = Math.min(max, Math.max(min, rawVal))
    const value = Math.round((clamped - min) / step) * step + min
    return {
      supported: true,
      supportsAuto: true,
      supportsManual: true,
      mode,
      value,
      min,
      max,
      step,
      defaultValue,
    }
  }

  function emit(event, payload) {
    for (const callbackId of (listeners.get(event) ?? new Map()).values()) {
      callbacks.get(callbackId)?.({ event, id: 0, payload })
    }
  }

  function listVideos(args) {
    const query = String(args.order ?? '').trim().toLowerCase()
    let items = [...state.videos].sort(
      (a, b) => b.created_at.localeCompare(a.created_at) || b.id - a.id,
    )
    if (query) {
      items = items.filter((v) =>
        [v.order, v.operator, v.station].some((field) => field.toLowerCase().includes(query)),
      )
    }
    const dayKey = (iso) => {
      const d = new Date(iso)
      return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`
    }
    if (args.dateFrom) items = items.filter((v) => dayKey(v.created_at) >= args.dateFrom)
    if (args.dateTo) items = items.filter((v) => dayKey(v.created_at) <= args.dateTo)
    if (args.beforeCreatedAt) {
      items = items.filter(
        (v) =>
          v.created_at < args.beforeCreatedAt ||
          (v.created_at === args.beforeCreatedAt && v.id < (args.beforeId ?? Infinity)),
      )
    }
    const limit = Number(args.limit) || 50
    return {
      items: items.slice(0, limit),
      retention_days: state.retentionDays,
      hasMore: items.length > limit,
    }
  }

  const handlers = {
    get_runtime_info: () => runtimeInfo(),
    list_cameras: async () => {
      await sleep(120)
      return cameras
    },
    start_camera: async (args) => {
      await sleep(450)
      state.cameraGen += 1
      if (args.sourceType === 'cctv') {
        state.camera = { source: 'cctv' }
        return {
          width: args.width,
          height: args.height,
          fps: args.fps,
          deviceLabel: 'CCTV',
          deviceFallback: false,
          formatFallback: false,
          cameraGen: state.cameraGen,
          focus: unsupportedFocusState(),
        }
      }
      const found = cameras.find((c) => c.id === args.deviceId)
      const device = found ?? cameras[0]
      const fallback = args.width > 1920
      state.camera = { source: 'usb', device }
      return {
        width: fallback ? 1920 : args.width,
        height: fallback ? 1080 : args.height,
        fps: fallback ? 30 : args.fps,
        deviceLabel: device.label,
        deviceFallback: Boolean(args.deviceId) && !found,
        formatFallback: fallback,
        cameraGen: state.cameraGen,
        focus: currentFocusState(),
      }
    },
    stop_camera: () => {
      state.camera = null
      return null
    },
    start_recording: async (args) => {
      await sleep(250)
      if (state.recording) throw new Error('กำลังอัดคลิปอยู่แล้ว')
      if (!state.camera) throw new Error('กล้องยังไม่พร้อม')
      state.recording = {
        order: args.order,
        operator: args.operator,
        station: args.station,
        startedAtMs: Date.now(),
      }
      return null
    },
    stop_recording: async () => {
      if (!state.recording) throw new Error('ไม่มีคลิปที่กำลังอัด')
      const rec = state.recording
      await sleep(900)
      state.recording = null
      state.nextId += 1
      const video = makeVideo(state.nextId, rec.startedAtMs, {
        order: rec.order,
        operator: rec.operator,
        station: rec.station,
        duration_ms: Date.now() - rec.startedAtMs,
        pinned: false,
      })
      state.videos.push(video)
      state.diskFreeBytes -= video.bytes
      return video
    },
    list_videos: (args) => listVideos(args),
    list_video_dates: () => {
      const monthMap = new Map()
      const dayMap = new Map()
      for (const v of state.videos) {
        const d = new Date(v.created_at)
        const month = `${d.getFullYear()}-${pad(d.getMonth() + 1)}`
        const day = `${month}-${pad(d.getDate())}`
        const m = monthMap.get(month) ?? { month, count: 0, bytes: 0 }
        m.count += 1
        m.bytes += v.bytes
        monthMap.set(month, m)
        const dy = dayMap.get(day) ?? { date: day, count: 0, bytes: 0 }
        dy.count += 1
        dy.bytes += v.bytes
        dayMap.set(day, dy)
      }
      return {
        months: [...monthMap.values()].sort((a, b) => b.month.localeCompare(a.month)),
        days: [...dayMap.values()].sort((a, b) => b.date.localeCompare(a.date)),
      }
    },
    toggle_pin_video: (args) => {
      const video = state.videos.find((v) => v.id === args.id)
      if (!video) {
        emit('videos-changed', null)
        throw new Error('ไม่พบไฟล์วิดีโอในเครื่อง — คลิปอาจถูกลบหรือย้ายออกไปแล้ว')
      }
      video.pinned = Boolean(args.pinned)
      return null
    },
    open_video_in_explorer: (args) => {
      const video = state.videos.find((v) => v.file === args.file)
      if (!video) {
        emit('videos-changed', null)
        throw new Error('ไม่พบไฟล์วิดีโอในเครื่อง')
      }
      return null
    },
    export_video_as: async (args) => {
      await sleep(300)
      const video = state.videos.find((v) => v.file === args.file)
      if (!video || video.missing) {
        emit('videos-changed', null)
        throw new Error('ไม่พบไฟล์วิดีโอในเครื่อง')
      }
      return `C:\\Users\\packer\\Desktop\\${String(args.file).split('/').pop()}`
    },
    verify_video_integrity: async (args) => {
      await sleep(600)
      const video = state.videos.find((v) => v.file === args.file)
      if (!video || video.missing) {
        emit('videos-changed', null)
        throw new Error('ไม่พบไฟล์วิดีโอในเครื่อง')
      }
      return {
        valid: true,
        expected: video.sha256 ?? '',
        actual: video.sha256 ?? '',
        recordSignature: video.record_signature ?? (video.id < 5 ? 'unsigned' : 'valid'),
      }
    },
    verify_audit_log: async () => {
      await sleep(500)
      return { entries: state.videos.length * 2 + 3, valid: true, firstInvalidId: null, unverifiableEntries: 0 }
    },
    pick_video_dir: () => 'E:\\PackingCam\\videos',
    open_video_dir: () => null,
    set_video_dir: (args) => {
      const path = String(args.path ?? '').trim()
      if (!/^[a-zA-Z]:\\/.test(path)) throw new Error('โฟลเดอร์ต้องเป็น path แบบเต็ม เช่น D:\\PackingCam\\videos')
      state.videoDir = path
      return runtimeInfo()
    },
    set_work_url: (args) => {
      const raw = String(args.url ?? '').trim()
      if (!raw) {
        state.workUrl = ''
        return runtimeInfo()
      }
      const normalized = normalizeUrl(raw)
      if (!normalized) {
        throw new Error('URL เว็บงานไม่ถูกต้อง (ต้องเป็น https:// และห้ามใช้ userinfo, IP หรือ localhost)')
      }
      if (state.restrictWorkHosts && !isAllowedWorkHost(normalized, state.allowedWorkHosts, true)) {
        throw new Error(`โดเมนไม่อยู่ในรายการที่อนุญาต (${state.allowedWorkHosts.join(', ')})`)
      }
      state.workUrl = normalized
      return runtimeInfo()
    },
    set_work_site_settings: (args) => {
      const nextRestrict =
        typeof args.restrictWorkHosts === 'boolean'
          ? args.restrictWorkHosts
          : state.restrictWorkHosts

      let nextHosts = [...state.allowedWorkHosts]
      if (Array.isArray(args.allowedWorkHosts)) {
        const seenHosts = new Set()
        nextHosts = []
        for (const item of args.allowedWorkHosts) {
          const normalizedHost = normalizeAllowedHost(item)
          if (!normalizedHost) {
            throw new Error(`โดเมนไม่ถูกต้องหรือไม่ปลอดภัย: ${String(item ?? '')}`)
          }
          if (!seenHosts.has(normalizedHost)) {
            seenHosts.add(normalizedHost)
            nextHosts.push(normalizedHost)
          }
        }
        if (nextHosts.length > 50) {
          throw new Error('จำกัดรายการโดเมนที่อนุญาตได้สูงสุด 50 โดเมน')
        }
      }
      if (nextRestrict && nextHosts.length === 0) {
        throw new Error('ต้องมีโดเมนที่อนุญาตอย่างน้อย 1 รายการเมื่อเปิดโหมดจำกัดโดเมน')
      }

      let nextSites = state.workSites.map((site) => ({ ...site }))
      if (Array.isArray(args.workSites)) {
        if (args.workSites.length > 20) {
          throw new Error('บันทึกเว็บงานได้สูงสุด 20 รายการ')
        }
        const seenIds = new Set()
        nextSites = args.workSites.map((site, index) => {
          const normalizedSiteUrl = normalizeUrl(site?.url)
          if (!normalizedSiteUrl) {
            throw new Error(`URL ของเว็บงานไม่ถูกต้อง: ${String(site?.url ?? '')}`)
          }
          let id = String(site?.id ?? '').trim() || `site-${index + 1}`
          while (seenIds.has(id)) id = `${id}-${index + 1}`
          seenIds.add(id)
          const name =
            Array.from(String(site?.name ?? '').trim()).slice(0, 48).join('') ||
            getWorkSiteLabel(normalizedSiteUrl)
          return { id, name, url: normalizedSiteUrl }
        })
      }

      let nextUrl = state.workUrl
      if (args.workUrl !== null && args.workUrl !== undefined) {
        const raw = String(args.workUrl).trim()
        if (!raw) {
          nextUrl = ''
        } else {
          const normalized = normalizeUrl(raw)
          if (!normalized) {
            throw new Error('URL เว็บงานไม่ถูกต้อง (ต้องเป็น https:// และห้ามใช้ userinfo, IP หรือ localhost)')
          }
          if (nextRestrict && !isAllowedWorkHost(normalized, nextHosts, true)) {
            throw new Error(`โดเมนไม่อยู่ในรายการที่อนุญาต (${nextHosts.join(', ')})`)
          }
          nextUrl = normalized
        }
      }

      state.restrictWorkHosts = nextRestrict
      state.allowedWorkHosts = nextHosts
      state.workSites = nextSites
      state.workUrl = nextUrl
      return runtimeInfo()
    },
    set_camera_source: (args) => {
      if (state.recording) throw new Error('กรุณาจบคลิปที่กำลังอัดก่อนเปลี่ยนแหล่งสัญญาณกล้อง')
      const url = String(args.cctvUrl ?? '').trim()
      if ((args.sourceType === 'cctv' || url) && !/^(rtsps?|https?):\/\/[^/\s]+/i.test(url)) {
        throw new Error('URL กล้อง CCTV ไม่ถูกต้อง')
      }
      state.cameraSource = args.sourceType === 'cctv' ? 'cctv' : 'usb'
      state.cctvUrl = url
      return runtimeInfo()
    },
    set_video_quality: (args) => {
      if (state.recording) throw new Error('กรุณาจบคลิปที่กำลังอัดก่อนเปลี่ยนคุณภาพวิดีโอ')
      const quality = String(args.quality ?? '').trim().toLowerCase()
      if (!['compact', 'balanced', 'high'].includes(quality)) {
        throw new Error('ระดับคุณภาพวิดีโอไม่ถูกต้อง')
      }
      state.videoQuality = quality
      return runtimeInfo()
    },
    get_camera_focus: () => currentFocusState(),
    set_camera_focus: (args) => {
      if (state.recording) throw new Error('กรุณาจบคลิปที่กำลังอัดก่อนปรับโฟกัสกล้อง')
      const current = currentFocusState()
      if (!current.supported) {
        throw new Error('กล้องที่เชื่อมต่ออยู่ไม่รองรับการปรับโฟกัส')
      }
      const mode = String(args.mode ?? '').trim().toLowerCase()
      if (mode !== 'auto' && mode !== 'manual') {
        throw new Error('โหมดโฟกัสไม่ถูกต้อง (ต้องเป็น auto หรือ manual)')
      }
      state.cameraFocusMode = mode
      if (mode === 'manual') {
        const raw =
          typeof args.value === 'number' && Number.isFinite(args.value)
            ? args.value
            : (state.cameraFocusValue ?? current.defaultValue)
        const clamped = Math.min(current.max, Math.max(current.min, raw))
        const stepped =
          Math.round((clamped - current.min) / current.step) * current.step + current.min
        state.cameraFocusValue = stepped
      }
      return currentFocusState()
    },
    set_recording_policy: (args) => {
      state.retentionDays = args.retentionDays
      state.maxRecordingMinutes = args.maxRecordingMinutes
      state.autoCleanupMinFreeGb = args.autoCleanupMinFreeGb
      return runtimeInfo()
    },
    sync_work_webview: () => null,
    launch_uninstaller: () => 'กำลังเปิดตัวถอนการติดตั้ง... (mock)',
    check_for_update: async () => {
      await sleep(250)
      return {
        currentVersion: APP_VERSION,
        latestVersion: APP_VERSION,
        updateAvailable: false,
        releaseUrl: `https://github.com/${state.updateRepo}/releases`,
        releaseNotes: '',
        publishedAt: '',
        installerName: '',
        installerSize: 0,
        installerKind: 'nsis',
        inAppUpdateEnabled: state.inAppUpdateEnabled,
        updateRepoReadOnly: state.updateRepoReadOnly,
      }
    },
    set_update_settings: (args) => {
      if (args.repo && String(args.repo).trim() && String(args.repo).trim() !== state.updateRepo) {
        throw new Error('ไม่สามารถแก้ที่อยู่ repo อัปเดตจากหน้าจอได้ — กรุณาแก้ในไฟล์ config.json โดยตรง')
      }
      if (args.clearToken) {
        state.hasUpdateToken = false
      } else if (args.token && String(args.token).trim()) {
        state.hasUpdateToken = true
      }
      return runtimeInfo()
    },
    get_pending_incidents: () => [...state.incidents],
    dismiss_incidents: (args) => {
      const drop = new Set(args.ids ?? [])
      state.incidents = state.incidents.filter((item) => !drop.has(item.id))
      return null
    },
    record_ui_error: (args) => {
      const incident = mockIncident('ui_error', `หน้าจอโปรแกรมเกิดข้อผิดพลาด: ${args.message}`)
      state.incidents.push(incident)
      return incident
    },
    ui_heartbeat: () => null,
    preview_issue_report: async (args) => {
      await sleep(200)
      const req = args.request ?? {}
      const reportId = req.reportId || `mock-${Date.now().toString(36)}`
      const activeOrder = req.activeOrder || req.context?.activeOrder || ''
      const queuedOrder = req.queuedOrder || req.context?.queuedOrder || ''
      const redactOrder = (text) => {
        if (!state.issueRedact || !text) return text
        let out = String(text)
        for (const order of [activeOrder, queuedOrder]) {
          if (order) out = out.split(order).join('[REDACTED_ORDER]')
        }
        return out
      }
      return {
        title: redactOrder(`[รายงานปัญหา] ${req.title} · v${APP_VERSION}`),
        text: redactOrder(
          `# [รายงานปัญหา] ${req.title}\n\n### รายละเอียดจากผู้ใช้\n\n${req.description || '_ผู้ใช้ไม่ได้ระบุรายละเอียด_'}\n\n### เครื่องที่ใช้งาน\n\n| ชื่อเครื่อง | ${state.issueRedact ? '[REDACTED_HOST]' : 'PACK-PC-01'} |\n| ระบบปฏิบัติการ | Windows 11 Pro 23H2 (build 22631.4602) x86_64 |\n\n### สถานะโปรแกรม (ui)\n\n${JSON.stringify(req.context, null, 2)}\n\n${req.includeLogs ? '### Log\n\n2026-12-04T10:00:00 INFO Packing Cam starting (mock)' : '_ผู้ใช้เลือกไม่แนบ log_'}`,
        ),
        repo: state.issueRepo,
        redact: state.issueRedact,
        hasToken: state.hasIssueToken,
        commentCount: 0,
        reportId,
      }
    },
    submit_issue_report: async (args) => {
      await sleep(400)
      const ids = new Set(args.request?.incidentIds ?? [])
      state.incidents = state.incidents.filter((item) => !ids.has(item.id))
      const reportId = args.request?.reportId || `mock-${Date.now().toString(36)}`
      if (args.mode !== 'browser') {
        if (state.hasIssueToken) {
          state.issueCount += 1
          return {
            method: 'api',
            issueUrl: `https://github.com/${state.issueRepo}/issues/${100 + state.issueCount}`,
            issueNumber: 100 + state.issueCount,
            savedPath: 'C:\\Users\\packer\\AppData\\Local\\PackingCam\\reports\\report-mock.md',
            reportId,
            warning: null,
          }
        }
        if (state.issueEndpoint) {
          state.issueCount += 1
          return {
            method: 'relay',
            issueUrl: `https://github.com/${state.issueRepo}/issues/${100 + state.issueCount}`,
            issueNumber: 100 + state.issueCount,
            savedPath: 'C:\\Users\\packer\\AppData\\Local\\PackingCam\\reports\\report-mock.md',
            reportId,
            warning: null,
          }
        }
        if (args.mode === 'api') {
          throw new Error('ยังไม่ได้ตั้งค่าตัวกลางส่งรายงานหรือ GitHub Token')
        }
      }
      return {
        method: 'browser',
        issueUrl: null,
        issueNumber: null,
        savedPath: 'C:\\Users\\packer\\AppData\\Local\\PackingCam\\reports\\report-mock.md',
        reportId,
        warning: null,
      }
    },
    set_issue_report_settings: (args) => {
      if (args.repo && !/^[A-Za-z0-9-]+\/[A-Za-z0-9._-]+$/.test(String(args.repo).trim())) {
        throw new Error('รูปแบบชื่อ GitHub repository ไม่ถูกต้อง (ต้องเป็น owner/repo เช่น Korraphol/Packing-Cam)')
      }
      if (args.clearEndpoint) {
        state.issueEndpoint = ''
        state.issueEndpointSource = 'none'
      } else if (args.endpoint && String(args.endpoint).trim()) {
        const ep = String(args.endpoint).trim()
        if (!/^https:\/\/[^/\s]+/i.test(ep)) {
          throw new Error('URL ตัวกลางส่งรายงานต้องขึ้นต้นด้วย https://')
        }
        state.issueEndpoint = ep
        state.issueEndpointSource = 'config'
      }
      if (args.repo) state.issueRepo = String(args.repo).trim()
      if (args.clearToken) state.hasIssueToken = false
      else if (args.token && String(args.token).trim()) state.hasIssueToken = true
      if (typeof args.redact === 'boolean') state.issueRedact = args.redact
      return runtimeInfo()
    },
    open_issue_report_link: () => null,
    export_logs: async () => {
      await new Promise((resolve) => setTimeout(resolve, 300))
      return {
        path: `C:\\Users\\packer\\Desktop\\PackingCam-log-PACK-PC-01-${new Date()
          .toISOString()
          .slice(0, 19)
          .replace(/[-:]/g, '')
          .replace('T', '-')}.txt`,
        bytes: 184_320,
        redacted: state.issueRedact,
      }
    },
    install_update: async () => {
      if (!state.inAppUpdateEnabled) {
        throw new Error(
          'ปิดการติดตั้งอัปเดตในโปรแกรมชั่วคราว เนื่องจากเวอร์ชันนี้ยังไม่ได้ผูกกุญแจหรือใบรับรองผู้เผยแพร่ — กรุณาดาวน์โหลดจากหน้า GitHub Release โดยตรง',
        )
      }
      await sleep(300)
      return 'กำลังอัปเดตและรีสตาร์ทโปรแกรม... (mock)'
    },
    'plugin:event|listen': (args) => {
      const eventId = nextEventId
      nextEventId += 1
      if (!listeners.has(args.event)) listeners.set(args.event, new Map())
      listeners.get(args.event).set(eventId, args.handler)
      return eventId
    },
    'plugin:event|unlisten': (args) => {
      listeners.get(args.event)?.delete(args.eventId)
      return null
    },
    'plugin:window|set_theme': (args) => {
      state.theme = args.value ?? null
      return null
    },
  }

  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener(event, eventId) {
      listeners.get(event)?.delete(eventId)
    },
  }

  window.__TAURI_INTERNALS__ = {
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: { windowLabel: 'main', label: 'main' },
    },
    transformCallback(callback, once = false) {
      const id = nextCallbackId
      nextCallbackId += 1
      callbacks.set(id, (payload) => {
        if (once) callbacks.delete(id)
        return callback?.(payload)
      })
      return id
    },
    unregisterCallback(id) {
      callbacks.delete(id)
    },
    convertFileSrc(path) {
      return path
    },
    async invoke(cmd, args = {}) {
      state.calls.push({ cmd, args, at: Date.now() })
      const forced = failNext.get(cmd)
      if (forced) {
        failNext.delete(cmd)
        await sleep(50)
        throw forced
      }
      const handler = handlers[cmd]
      if (!handler) throw new Error(`mock: unknown command ${cmd}`)
      return handler(args)
    },
  }

  // Console helpers for manual testing, e.g.
  //   __packingCamMock.emit('camera-disconnected', 'สายกล้องหลุด')
  //   __packingCamMock.failNext('stop_recording', 'ดิสก์เต็ม')
  //   __packingCamMock.removeVideo(file, { notify: true })
  window.__packingCamMock = {
    state,
    emit,
    // __packingCamMock.incident('hang', 'หน้าต่างโปรแกรมค้างประมาณ 25 วินาที แล้วกลับมาทำงานต่อ')
    incident(kind = 'hang', summary = 'หน้าต่างโปรแกรมค้างประมาณ 25 วินาที แล้วกลับมาทำงานต่อ') {
      const item = mockIncident(kind, summary)
      state.incidents.push(item)
      emit('app-incident', item)
      return item
    },
    failNext(cmd, message) {
      failNext.set(cmd, message)
    },
    removeVideo(file, { notify = false } = {}) {
      const idx = state.videos.findIndex((v) => v.file === file)
      if (idx < 0) return false
      state.videos.splice(idx, 1)
      if (notify) emit('videos-changed', null)
      return true
    },
    markMissing(file, missing = true, { notify = false } = {}) {
      const video = state.videos.find((v) => v.file === file)
      if (!video) return false
      video.missing = Boolean(missing)
      if (notify) emit('videos-changed', null)
      return true
    },
  }
}

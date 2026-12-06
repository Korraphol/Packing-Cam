export const DEFAULT_SCAN_DEBOUNCE_MS = 1500

export function getCameraStatusText({ ready, phase, activeOrder }) {
  if (phase === 'stopping') return 'กำลังบันทึกไฟล์...'
  if (phase === 'starting') return 'กำลังเริ่มบันทึก...'
  if (phase === 'recording') return `กำลังบันทึก ${activeOrder}`
  if (!ready) return 'กำลังรอกล้อง'
  return 'กล้องพร้อม'
}

export function getScanBannerState({ phase, activeOrder, queuedOrder }) {
  if (phase === 'stopping') {
    return {
      isRecording: false,
      label: 'กำลังบันทึกไฟล์',
      order: queuedOrder ? `รอเริ่ม ${queuedOrder} ต่อ...` : 'รอสักครู่...',
      hint: queuedOrder
        ? `บันทึกคลิปก่อนหน้าเสร็จแล้วจะเริ่มอัด ${queuedOrder} อัตโนมัติ`
        : 'กำลังปิดไฟล์และคำนวณ SHA-256 กรุณารอสักครู่',
    }
  }
  if (phase === 'starting') {
    return {
      isRecording: false,
      label: 'กำลังเริ่มบันทึก',
      order: activeOrder || 'กำลังเปิดไฟล์...',
      hint: 'กำลังเตรียมไฟล์ MP4 กรุณารอสักครู่',
    }
  }
  if (phase === 'recording') {
    return {
      isRecording: true,
      label: 'กำลังบันทึก',
      order: activeOrder,
      hint: null,
    }
  }
  return {
    isRecording: false,
    label: 'พร้อมสแกน',
    order: 'สแกนบาร์โค้ด/QR เพื่อเริ่ม',
    hint: 'ยิงด้วยเครื่องสแกนบาร์โค้ด USB หรือพิมพ์เลขออเดอร์',
  }
}

function combineNotice(primary, secondary) {
  if (primary && secondary) return `${primary} · ${secondary}`
  return primary || secondary || ''
}

export function createScanController({
  startRecording,
  stopRecording,
  getRuntimeInfo,
  now = () => Date.now(),
  debounceMs = DEFAULT_SCAN_DEBOUNCE_MS,
  onStateChange = () => {},
  onClipSaved = () => {},
} = {}) {
  let state = {
    phase: 'idle', // 'idle' | 'starting' | 'recording' | 'stopping'
    activeOrder: '',
    startedAt: 0,
    queuedOrder: '',
    ready: false,
    error: '',
    notice: '',
    lastVideo: null,
  }

  let syncEpoch = 0
  let lastStopCode = ''
  let lastStopAt = 0

  function emit() {
    onStateChange({ ...state })
  }

  function update(patch) {
    const prevPhase = state.phase
    const prevOrder = state.activeOrder
    state = { ...state, ...patch }
    if (state.phase !== prevPhase || state.activeOrder !== prevOrder) {
      syncEpoch += 1
    }
    emit()
    return { ...state }
  }

  function getSyncEpoch() {
    return syncEpoch
  }

  function isDuplicateStopScan(code) {
    return Boolean(
      code &&
        lastStopCode &&
        code === lastStopCode &&
        now() - lastStopAt < debounceMs,
    )
  }

  function setReady(ready) {
    if (state.ready === Boolean(ready)) return { ...state }
    return update({ ready: Boolean(ready) })
  }

  function setError(error) {
    return update({ error: String(error || '') })
  }

  function setNotice(notice) {
    return update({ notice: String(notice || '') })
  }

  function setLastVideo(lastVideo) {
    return update({ lastVideo })
  }

  function cancelQueuedOrder() {
    if (!state.queuedOrder) return { ...state }
    const cancelled = state.queuedOrder
    return update({
      queuedOrder: '',
      notice: `ยกเลิกออเดอร์ที่รอ (${cancelled}) แล้ว`,
    })
  }

  function applyActiveRecording(active, { force = false } = {}) {
    if (!force && (state.phase === 'stopping' || state.phase === 'starting')) {
      return { ...state }
    }
    if (active && typeof active.order === 'string' && active.order) {
      return update({
        phase: 'recording',
        activeOrder: active.order,
        startedAt: typeof active.startedAtMs === 'number' ? active.startedAtMs : now(),
        ready: true,
      })
    }
    if (force ? state.phase !== 'idle' : state.phase === 'recording') {
      return update({
        phase: 'idle',
        activeOrder: '',
        startedAt: 0,
        ...(force ? { queuedOrder: '' } : {}),
      })
    }
    return { ...state }
  }

  function syncActiveRecording(activeRec, requestEpoch) {
    if (typeof requestEpoch === 'number' && requestEpoch !== syncEpoch) {
      return { ...state }
    }
    return applyActiveRecording(activeRec, { force: false })
  }

  function syncFromRuntimeInfo(info, requestEpoch) {
    return syncActiveRecording(info?.activeRecording ?? null, requestEpoch)
  }

  async function reconcileFromBackend(expectedEpoch = syncEpoch) {
    if (typeof getRuntimeInfo !== 'function') {
      return { ok: false, stale: false, recording: false }
    }
    try {
      const info = await getRuntimeInfo()
      if (syncEpoch !== expectedEpoch) {
        return { ok: false, stale: true, recording: state.phase === 'recording' }
      }
      applyActiveRecording(info?.activeRecording ?? null, { force: true })
      return {
        ok: true,
        stale: false,
        recording: Boolean(info?.activeRecording?.order),
      }
    } catch {
      return { ok: false, stale: false, recording: false }
    }
  }

  function fireOnClipSaved(video) {
    try {
      Promise.resolve(onClipSaved(video)).catch(() => {})
    } catch {
      // Refresh errors are handled by caller; never block scan transitions.
    }
  }

  async function startOrderNow(code, { initialNotice = '', extraPatch = {} } = {}) {
    if (!state.ready) {
      return update({
        ...extraPatch,
        phase: 'idle',
        activeOrder: '',
        startedAt: 0,
        queuedOrder: '',
        error: extraPatch.notReadyError || 'กล้องยังไม่พร้อม — รอสักครู่แล้วลองใหม่',
      })
    }

    const startPatch = {
      ...extraPatch,
      phase: 'starting',
      activeOrder: code,
      startedAt: 0,
      queuedOrder: '',
      error: '',
      notice: initialNotice,
    }
    delete startPatch.notReadyError
    update(startPatch)
    const reqEpoch = syncEpoch

    try {
      await startRecording(code)
      if (syncEpoch !== reqEpoch) {
        await reconcileFromBackend(syncEpoch)
        return { ...state }
      }
      if (code !== lastStopCode) {
        lastStopCode = ''
        lastStopAt = 0
      }
      return update({
        phase: 'recording',
        activeOrder: code,
        startedAt: now(),
        error: '',
        notice: initialNotice,
      })
    } catch (err) {
      if (syncEpoch !== reqEpoch) {
        await reconcileFromBackend(syncEpoch)
        return { ...state }
      }
      const msg = err?.message || String(err)
      const rec = await reconcileFromBackend(reqEpoch)
      if (rec.stale) {
        return { ...state }
      }
      if (rec.recording) {
        return update({
          error: `เริ่มบันทึกไม่สำเร็จ: ${msg}`,
        })
      }
      return update({
        phase: 'idle',
        activeOrder: '',
        startedAt: 0,
        error: `เริ่มบันทึกไม่สำเร็จ: ${msg}`,
      })
    }
  }

  async function stopRecordingNow({ stopNotice = '' } = {}) {
    if (state.phase !== 'recording') {
      return { ...state }
    }
    const stoppingOrder = state.activeOrder
    lastStopCode = stoppingOrder
    lastStopAt = now()

    update({
      phase: 'stopping',
      notice: stopNotice,
    })
    const reqEpoch = syncEpoch

    try {
      const video = await stopRecording()
      if (syncEpoch !== reqEpoch) {
        if (video) {
          update({ lastVideo: video })
          fireOnClipSaved(video)
        }
        return { ...state }
      }
      const nextQueued = state.queuedOrder
      const savedLastVideo = video ?? state.lastVideo

      if (nextQueued) {
        if (state.ready) {
          // Transition directly stopping -> starting without exposing an idle gap,
          // and start the queued order BEFORE refreshing lists (without awaiting refresh).
          const startPromise = startOrderNow(nextQueued, {
            extraPatch: { lastVideo: savedLastVideo },
          })
          fireOnClipSaved(video)
          return await startPromise
        }

        update({
          phase: 'idle',
          activeOrder: '',
          startedAt: 0,
          queuedOrder: '',
          lastVideo: savedLastVideo,
          error: `บันทึกคลิปเสร็จแล้ว แต่กล้องยังไม่พร้อมเริ่ม ${nextQueued} — กรุณาสแกนอีกครั้ง`,
          notice: '',
        })
        fireOnClipSaved(video)
        return { ...state }
      }

      // Preserve any notice set during stopping (e.g. D3 new-code warning, R4 duplicate-stop notice,
      // or cancelled-queue confirmation) instead of wiping it to ''.
      const finalNotice = state.notice || stopNotice
      update({
        phase: 'idle',
        activeOrder: '',
        startedAt: 0,
        queuedOrder: '',
        lastVideo: savedLastVideo,
        error: '',
        notice: finalNotice,
      })
      fireOnClipSaved(video)
    } catch (err) {
      if (syncEpoch !== reqEpoch) {
        return { ...state }
      }
      const msg = err?.message || String(err)
      const droppedQueue = state.queuedOrder
      lastStopCode = ''
      lastStopAt = 0
      const rec = await reconcileFromBackend(reqEpoch)
      if (rec.stale) {
        return { ...state }
      }
      const queueNotice = droppedQueue
        ? `ยกเลิกคิวออเดอร์ ${droppedQueue} — กรุณาสแกนใหม่`
        : ''
      if (rec.recording) {
        update({
          queuedOrder: '',
          notice: queueNotice,
          error: `จบคลิปไม่สำเร็จ: ${msg}`,
        })
      } else {
        update({
          phase: 'idle',
          activeOrder: '',
          startedAt: 0,
          queuedOrder: '',
          notice: queueNotice,
          error: msg,
        })
      }
    }
    return { ...state }
  }

  async function submitScan(rawValue, { notice: preNotice = '' } = {}) {
    const code = String(rawValue ?? '').trim()
    if (!code) return { ...state }

    if (state.phase === 'starting') {
      return update({
        notice: combineNotice('กำลังเริ่มบันทึก กรุณารอสักครู่', preNotice),
      })
    }

    if (state.phase === 'stopping') {
      // T11 (P1): during stopping, unconditionally reject re-scans of lastStopCode
      // regardless of how long finalizing takes (do NOT gate on debounceMs).
      if (code && lastStopCode && code === lastStopCode) {
        return update({
          notice: combineNotice(`สแกนซ้ำ — ข้ามรหัสที่เพิ่งสั่งจบ (${code})`, preNotice),
        })
      }
      return update({
        queuedOrder: code,
        notice: combineNotice(
          `กำลังบันทึกไฟล์ — จะเริ่มบันทึก ${code} อัตโนมัติเมื่อบันทึกเสร็จ`,
          preNotice,
        ),
      })
    }

    if (state.phase === 'recording') {
      if (code === state.activeOrder) {
        if (now() - state.startedAt < debounceMs) {
          return update({
            notice: combineNotice(
              `สแกนซ้ำเร็วเกินไป — ยังคงบันทึก ${state.activeOrder} ต่อ (สแกนอีกครั้งหลัง 1.5 วินาที หรือกดปุ่ม จบคลิป)`,
              preNotice,
            ),
          })
        }
        return stopRecordingNow({ stopNotice: preNotice })
      }

      // Owner decision D3 (R7): different order code scanned while recording ->
      // stop current recording and warn operator to scan the new code again (do NOT auto-queue).
      const d3Notice = `หยุดคลิป ${state.activeOrder} แล้ว — กรุณาสแกน ${code} อีกครั้งเพื่อเริ่มอัดใหม่`
      return stopRecordingNow({ stopNotice: combineNotice(d3Notice, preNotice) })
    }

    // phase === 'idle'
    if (isDuplicateStopScan(code)) {
      return update({
        notice: combineNotice(`สแกนซ้ำ — ข้ามรหัสที่เพิ่งสั่งจบ (${code})`, preNotice),
      })
    }

    if (!state.ready) {
      return update({
        error: 'กล้องยังไม่พร้อม — รอสักครู่แล้วลองใหม่',
        notice: preNotice,
      })
    }

    return startOrderNow(code, { initialNotice: preNotice })
  }

  function handleLateFinalize({ reasonText = '', video = null, error = '' } = {}) {
    const nextNotice = video
      ? `${reasonText || 'บันทึกคลิปในเบื้องหลังเสร็จแล้ว'} — บันทึกคลิป ${video.order} แล้ว`
      : reasonText || state.notice
    const nextError = error
      ? `${reasonText || 'บันทึกคลิปในเบื้องหลังไม่สำเร็จ'}: ${error}`
      : state.error
    return update({
      lastVideo: video ?? state.lastVideo,
      notice: nextNotice,
      error: nextError,
    })
  }

  function handleRecordingStoppedEarly({ reasonText = '', order = '' } = {}) {
    if (state.phase === 'idle') {
      return { ...state }
    }
    if (order && state.activeOrder && order !== state.activeOrder) {
      return { ...state }
    }
    const droppedQueue = state.queuedOrder
    const targetOrder = order || state.activeOrder
    const stopMsg = reasonText
      ? `${reasonText}${targetOrder ? ` (${targetOrder})` : ''} — กำลังบันทึกไฟล์ในเบื้องหลัง`
      : `หยุดอัดคลิป${targetOrder ? ` ${targetOrder}` : ''} แล้ว — กำลังบันทึกไฟล์ในเบื้องหลัง`
    const queueNotice = droppedQueue ? `ยกเลิกคิวออเดอร์ ${droppedQueue} — กรุณาสแกนใหม่` : ''
    return update({
      phase: 'idle',
      activeOrder: '',
      startedAt: 0,
      queuedOrder: '',
      notice: combineNotice(stopMsg, queueNotice),
    })
  }

  function handleAutoStopped({ reasonText = '', video = null, error = '', order = '' } = {}) {
    const eventOrder = order || video?.order || ''
    if (state.phase !== 'idle' && eventOrder && state.activeOrder && eventOrder !== state.activeOrder) {
      return handleLateFinalize({ reasonText, video, error })
    }
    const droppedQueue = state.queuedOrder
    const baseNotice = video ? `${reasonText} — บันทึกคลิป ${video.order} แล้ว` : ''
    const queueNotice = droppedQueue ? `ยกเลิกคิวออเดอร์ ${droppedQueue} — กรุณาสแกนใหม่` : ''
    const nextNotice = combineNotice(baseNotice, queueNotice)
    const nextError = error ? `${reasonText}: ${error}` : state.error
    return update({
      phase: 'idle',
      activeOrder: '',
      startedAt: 0,
      queuedOrder: '',
      lastVideo: video ?? state.lastVideo,
      notice: nextNotice,
      error: nextError,
    })
  }

  return {
    getState: () => ({ ...state }),
    getSyncEpoch,
    setReady,
    setError,
    setNotice,
    setLastVideo,
    cancelQueuedOrder,
    syncActiveRecording,
    syncFromRuntimeInfo,
    submitScan,
    stopRecordingNow,
    handleAutoStopped,
    handleRecordingStoppedEarly,
    handleLateFinalize,
  }
}

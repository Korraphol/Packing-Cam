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

  function emit() {
    onStateChange({ ...state })
  }

  function update(patch) {
    state = { ...state, ...patch }
    emit()
    return { ...state }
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

  function syncFromRuntimeInfo(info) {
    const active = info?.activeRecording
    if (active && typeof active.order === 'string' && active.order) {
      return update({
        phase: 'recording',
        activeOrder: active.order,
        startedAt: typeof active.startedAtMs === 'number' ? active.startedAtMs : now(),
        ready: true,
      })
    }
    if (state.phase === 'recording') {
      return update({
        phase: 'idle',
        activeOrder: '',
        startedAt: 0,
      })
    }
    return { ...state }
  }

  async function reconcileFromBackend() {
    if (typeof getRuntimeInfo !== 'function') return false
    try {
      const info = await getRuntimeInfo()
      syncFromRuntimeInfo(info)
      return Boolean(info?.activeRecording?.order)
    } catch {
      return false
    }
  }

  async function stopRecordingNow() {
    if (state.phase !== 'recording') {
      return { ...state }
    }
    update({
      phase: 'stopping',
      notice: '',
    })

    try {
      const video = await stopRecording()
      const nextQueued = state.queuedOrder
      update({
        phase: 'idle',
        activeOrder: '',
        startedAt: 0,
        queuedOrder: '',
        lastVideo: video ?? state.lastVideo,
        error: '',
        notice: '',
      })
      await onClipSaved(video)
      if (nextQueued) {
        if (state.ready) {
          await submitScan(nextQueued)
        } else {
          update({
            error: `บันทึกคลิปเสร็จแล้ว แต่กล้องยังไม่พร้อมเริ่ม ${nextQueued} — กรุณาสแกนอีกครั้ง`,
          })
        }
      }
    } catch (err) {
      const msg = err?.message || String(err)
      const stillRecording = await reconcileFromBackend()
      if (stillRecording) {
        update({
          queuedOrder: '',
          error: `จบคลิปไม่สำเร็จ: ${msg}`,
        })
      } else {
        update({
          phase: 'idle',
          activeOrder: '',
          startedAt: 0,
          queuedOrder: '',
          error: msg,
        })
      }
    }
    return { ...state }
  }

  async function submitScan(rawValue) {
    const code = String(rawValue ?? '').trim()
    if (!code) return { ...state }

    if (state.phase === 'starting') {
      return update({
        notice: 'กำลังเริ่มบันทึก กรุณารอสักครู่',
      })
    }

    if (state.phase === 'stopping') {
      return update({
        queuedOrder: code,
        notice: `กำลังบันทึกไฟล์ — จะเริ่มบันทึก ${code} อัตโนมัติเมื่อบันทึกเสร็จ`,
      })
    }

    if (state.phase === 'recording') {
      if (code === state.activeOrder && now() - state.startedAt < debounceMs) {
        return update({
          notice: `สแกนซ้ำเร็วเกินไป — ยังคงบันทึก ${state.activeOrder} ต่อ (สแกนอีกครั้งหลัง 1.5 วินาที หรือกดปุ่ม จบคลิป)`,
        })
      }
      return stopRecordingNow()
    }

    if (!state.ready) {
      return update({
        error: 'กล้องยังไม่พร้อม — รอสักครู่แล้วลองใหม่',
      })
    }

    update({
      phase: 'starting',
      activeOrder: code,
      error: '',
      notice: '',
    })

    try {
      await startRecording(code)
      return update({
        phase: 'recording',
        activeOrder: code,
        startedAt: now(),
        error: '',
        notice: '',
      })
    } catch (err) {
      const msg = err?.message || String(err)
      const isRecording = await reconcileFromBackend()
      if (isRecording) {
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

  function handleAutoStopped({ reasonText = '', video = null, error = '' } = {}) {
    const nextNotice = video ? `${reasonText} — บันทึกคลิป ${video.order} แล้ว` : ''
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
    setReady,
    setError,
    setNotice,
    setLastVideo,
    syncFromRuntimeInfo,
    submitScan,
    stopRecordingNow,
    handleAutoStopped,
  }
}

import assert from 'node:assert/strict'
import test from 'node:test'
import {
  createScanController,
  getCameraStatusText,
  getScanBannerState,
} from './scanMachine.js'

function deferred() {
  let resolve
  let reject
  const promise = new Promise((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

test('Scenario A: double scan while starting only calls startRecording once and stopRecordingNow stops cleanly', async () => {
  let startCalls = 0
  let stopCalls = 0
  const gate = deferred()
  let clock = 1000

  const ctrl = createScanController({
    now: () => clock,
    startRecording: async () => {
      startCalls += 1
      await gate.promise
    },
    stopRecording: async () => {
      stopCalls += 1
      return { order: 'ORD-1', url: 'http://127.0.0.1/1.mp4' }
    },
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl.setReady(true)

  const first = ctrl.submitScan('ORD-1')
  assert.equal(ctrl.getState().phase, 'starting')

  // Second scan arrives 400ms later while startRecording is still in flight.
  clock += 400
  await ctrl.submitScan('ORD-1')
  assert.equal(startCalls, 1)
  assert.match(ctrl.getState().notice, /กำลังเริ่มบันทึก/)

  gate.resolve()
  await first
  assert.equal(ctrl.getState().phase, 'recording')
  assert.equal(ctrl.getState().activeOrder, 'ORD-1')

  await ctrl.stopRecordingNow()
  assert.equal(stopCalls, 1)
  assert.equal(ctrl.getState().phase, 'idle')
  assert.equal(ctrl.getState().activeOrder, '')
})

test('Scenario B: syncFromRuntimeInfo restores active recording after reload and allows stopRecordingNow', async () => {
  let stopCalls = 0
  const ctrl = createScanController({
    startRecording: async () => {},
    stopRecording: async () => {
      stopCalls += 1
      return { order: 'ORD-RELOAD' }
    },
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })

  ctrl.syncFromRuntimeInfo({
    activeRecording: {
      order: 'ORD-RELOAD',
      startedAtMs: 5000,
    },
  })

  assert.equal(ctrl.getState().phase, 'recording')
  assert.equal(ctrl.getState().activeOrder, 'ORD-RELOAD')
  assert.equal(ctrl.getState().ready, true)

  await ctrl.stopRecordingNow()
  assert.equal(stopCalls, 1)
  assert.equal(ctrl.getState().phase, 'idle')
})

test('Scenario C: scanning ORD-2 during stopping queues ORD-2 and starts it once save completes', async () => {
  const startedOrders = []
  const stopGate = deferred()
  let clock = 10_000

  const ctrl = createScanController({
    now: () => clock,
    startRecording: async (order) => {
      startedOrders.push(order)
    },
    stopRecording: async () => {
      await stopGate.promise
      return { order: 'ORD-1' }
    },
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl.setReady(true)

  await ctrl.submitScan('ORD-1')
  clock += 3000

  const stopping = ctrl.submitScan('ORD-2')
  assert.equal(ctrl.getState().phase, 'stopping')
  // D3: first scan of ORD-2 while recording does NOT auto-queue ORD-2.
  assert.equal(ctrl.getState().queuedOrder, '')

  // Operator explicitly scans ORD-2 again while saving — queued as single order.
  await ctrl.submitScan('ORD-2')
  assert.equal(ctrl.getState().queuedOrder, 'ORD-2')
  assert.match(ctrl.getState().notice, /จะเริ่มบันทึก ORD-2 อัตโนมัติ/)

  stopGate.resolve()
  await stopping

  assert.deepEqual(startedOrders, ['ORD-1', 'ORD-2'])
  assert.equal(ctrl.getState().phase, 'recording')
  assert.equal(ctrl.getState().activeOrder, 'ORD-2')
  assert.equal(ctrl.getState().queuedOrder, '')
})

test('Scenario D: same-order double scan within 1500ms is ignored, after 1500ms stops, stop button ignores debounce', async () => {
  let stopCalls = 0
  let clock = 1000
  const ctrl = createScanController({
    now: () => clock,
    startRecording: async () => {},
    stopRecording: async () => {
      stopCalls += 1
      return { order: 'ORD-DBL' }
    },
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl.setReady(true)

  await ctrl.submitScan('ORD-DBL')
  clock += 500
  await ctrl.submitScan('ORD-DBL')
  assert.equal(stopCalls, 0)
  assert.equal(ctrl.getState().phase, 'recording')
  assert.match(ctrl.getState().notice, /สแกนซ้ำเร็วเกินไป/)

  // Manual Stop button bypasses start debounce even within 1500ms.
  await ctrl.stopRecordingNow()
  assert.equal(stopCalls, 1)
  assert.equal(ctrl.getState().phase, 'idle')

  // Immediately re-scanning the just-stopped code within 1500ms is ignored (R4 idle debounce).
  clock += 300
  await ctrl.submitScan('ORD-DBL')
  assert.equal(ctrl.getState().phase, 'idle')
  assert.match(ctrl.getState().notice, /สแกนซ้ำ/)

  // After debounceMs passes, scanning ORD-DBL starts again, then after 1500ms stops.
  clock += 1300
  await ctrl.submitScan('ORD-DBL')
  assert.equal(ctrl.getState().phase, 'recording')
  clock += 1600
  await ctrl.submitScan('ORD-DBL')
  assert.equal(stopCalls, 2)
  assert.equal(ctrl.getState().phase, 'idle')
})

test('Scenario E & F: scan when !ready reports error; failed startRecording reconciles backend recording state', async () => {
  const ctrl = createScanController({
    startRecording: async () => {
      throw new Error('กำลังอัดวิดีโออยู่แล้ว')
    },
    stopRecording: async () => ({ order: 'ORD-LIVE' }),
    getRuntimeInfo: async () => ({
      activeRecording: { order: 'ORD-LIVE', startedAtMs: 1234 },
    }),
  })

  await ctrl.submitScan('ORD-X')
  assert.match(ctrl.getState().error, /กล้องยังไม่พร้อม/)
  assert.equal(ctrl.getState().phase, 'idle')

  ctrl.setReady(true)
  await ctrl.submitScan('ORD-Y')
  assert.equal(ctrl.getState().phase, 'recording')
  assert.equal(ctrl.getState().activeOrder, 'ORD-LIVE')
})

test('Scenario G: status and banner prioritize stopping over recording', () => {
  assert.equal(
    getCameraStatusText({ ready: true, phase: 'stopping', activeOrder: 'ORD-1' }),
    'กำลังบันทึกไฟล์...',
  )
  assert.equal(
    getCameraStatusText({ ready: true, phase: 'recording', activeOrder: 'ORD-1' }),
    'กำลังบันทึก ORD-1',
  )
  const banner = getScanBannerState({
    phase: 'stopping',
    activeOrder: 'ORD-1',
    queuedOrder: 'ORD-2',
  })
  assert.equal(banner.label, 'กำลังบันทึกไฟล์')
  assert.equal(banner.isRecording, false)
  assert.match(banner.order, /ORD-2/)
})

test('Appendix A #1 (R4): duplicate scan of ORD-1 during stopping and idle within debounce is ignored', async () => {
  const ipc = []
  const stopGate = deferred()
  let clock = 1000

  const ctrl = createScanController({
    now: () => clock,
    startRecording: async (order) => {
      ipc.push(`start:${order}`)
    },
    stopRecording: async () => {
      ipc.push('stop:ORD-1')
      await stopGate.promise
      return { order: 'ORD-1' }
    },
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl.setReady(true)

  await ctrl.submitScan('ORD-1')
  assert.equal(ctrl.getState().phase, 'recording')

  clock += 60_000
  const stopping = ctrl.submitScan('ORD-1')
  assert.equal(ctrl.getState().phase, 'stopping')

  // Scanner double-fires ORD-1 300ms later during stopping.
  clock += 300
  await ctrl.submitScan('ORD-1')
  assert.equal(ctrl.getState().queuedOrder, '')
  assert.match(ctrl.getState().notice, /สแกนซ้ำ/)

  stopGate.resolve()
  await stopping

  assert.deepEqual(ipc, ['start:ORD-1', 'stop:ORD-1'])
  assert.equal(ctrl.getState().phase, 'idle')
  assert.match(ctrl.getState().notice, /สแกนซ้ำ/)

  // Another duplicate scan 200ms later while idle (500ms since stop) is also ignored.
  clock += 200
  await ctrl.submitScan('ORD-1')
  assert.deepEqual(ipc, ['start:ORD-1', 'stop:ORD-1'])
  assert.equal(ctrl.getState().phase, 'idle')
  assert.match(ctrl.getState().notice, /สแกนซ้ำ/)
})

test('Appendix A #2 (R7 / D3): scanning ORD-2 while recording ORD-1 stops ORD-1 and warns to scan ORD-2 again without auto-queuing', async () => {
  const ipc = []
  let clock = 1000

  const ctrl = createScanController({
    now: () => clock,
    startRecording: async (order) => {
      ipc.push(`start:${order}`)
    },
    stopRecording: async () => {
      ipc.push('stop:ORD-1')
      return { order: 'ORD-1' }
    },
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl.setReady(true)

  await ctrl.submitScan('ORD-1')
  clock += 60_000
  await ctrl.submitScan('ORD-2')

  assert.deepEqual(ipc, ['start:ORD-1', 'stop:ORD-1'])
  assert.equal(ctrl.getState().phase, 'idle')
  assert.equal(ctrl.getState().queuedOrder, '')
  assert.match(ctrl.getState().notice, /หยุดคลิป ORD-1 แล้ว/)
  assert.match(ctrl.getState().notice, /สแกน ORD-2 อีกครั้ง/)
})

test('Appendix A #3 (R4): queued ORD-2 starts immediately BEFORE slow onClipSaved finishes and duplicate ORD-2 scan keeps recording', async () => {
  const ipc = []
  const observedPhases = []
  const stopGate = deferred()
  const refreshGate = deferred()
  let clock = 10_000
  let refreshFinished = false

  const ctrl = createScanController({
    now: () => clock,
    startRecording: async (order) => {
      ipc.push(`start:${order}`)
    },
    stopRecording: async () => {
      ipc.push('stop:ORD-1')
      await stopGate.promise
      return { order: 'ORD-1' }
    },
    onStateChange: (s) => observedPhases.push(`${s.phase}:${s.activeOrder}:${s.queuedOrder}`),
    onClipSaved: async () => {
      await refreshGate.promise
      refreshFinished = true
    },
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl.setReady(true)

  await ctrl.submitScan('ORD-1')
  clock += 5000
  const stopping = ctrl.submitScan('ORD-1')
  assert.equal(ctrl.getState().phase, 'stopping')

  // Queue ORD-2 during stopping.
  clock += 200
  await ctrl.submitScan('ORD-2')
  assert.equal(ctrl.getState().queuedOrder, 'ORD-2')

  // Release stopGate while refreshGate stays pending (slow 2s refresh).
  observedPhases.length = 0
  stopGate.resolve()
  await stopping

  // ORD-2 MUST already be recording BEFORE onClipSaved finishes, with NO idle gap.
  assert.equal(refreshFinished, false)
  assert.deepEqual(ipc, ['start:ORD-1', 'stop:ORD-1', 'start:ORD-2'])
  assert.equal(ctrl.getState().phase, 'recording')
  assert.equal(ctrl.getState().activeOrder, 'ORD-2')
  assert.deepEqual(observedPhases, ['starting:ORD-2:', 'recording:ORD-2:'])

  // Operator scans ORD-2 again while slow refresh is still running.
  clock += 300
  await ctrl.submitScan('ORD-2')
  assert.deepEqual(ipc, ['start:ORD-1', 'stop:ORD-1', 'start:ORD-2'])
  assert.equal(ctrl.getState().phase, 'recording')
  assert.equal(ctrl.getState().activeOrder, 'ORD-2')

  // Finish slow refresh after 2s; recording stays intact.
  clock += 2000
  refreshGate.resolve()
  await refreshGate.promise
  assert.equal(ctrl.getState().phase, 'recording')
  assert.equal(ctrl.getState().activeOrder, 'ORD-2')
})

test('Appendix A #4 (R4 + D3): queued ORD-2 starts first during slow refresh, then ORD-3 triggers D3 stop+warn on ORD-2', async () => {
  const ipc = []
  let activeBackend = ''
  const stopGate1 = deferred()
  const refreshGate = deferred()
  let clock = 10_000

  const ctrl = createScanController({
    now: () => clock,
    startRecording: async (order) => {
      if (activeBackend) throw new Error('already recording')
      activeBackend = order
      ipc.push(`start:${order}`)
    },
    stopRecording: async () => {
      const stopped = activeBackend
      ipc.push(`stop:${stopped}`)
      if (stopped === 'ORD-1') {
        await stopGate1.promise
      }
      activeBackend = ''
      return { order: stopped }
    },
    onClipSaved: async () => {
      await refreshGate.promise
    },
    getRuntimeInfo: async () => ({
      activeRecording: activeBackend ? { order: activeBackend, startedAtMs: clock } : null,
    }),
  })
  ctrl.setReady(true)

  await ctrl.submitScan('ORD-1')
  clock += 5000
  const stopping1 = ctrl.submitScan('ORD-1')
  clock += 200
  await ctrl.submitScan('ORD-2')

  stopGate1.resolve()
  await stopping1

  // ORD-2 is now recording while refreshGate is still pending.
  assert.equal(ctrl.getState().phase, 'recording')
  assert.equal(ctrl.getState().activeOrder, 'ORD-2')

  // Scan ORD-3 during slow refresh -> D3 stops ORD-2 and warns to scan ORD-3 again.
  clock += 400
  await ctrl.submitScan('ORD-3')

  refreshGate.resolve()
  await refreshGate.promise

  assert.deepEqual(ipc, ['start:ORD-1', 'stop:ORD-1', 'start:ORD-2', 'stop:ORD-2'])
  assert.equal(ctrl.getState().phase, 'idle')
  assert.match(ctrl.getState().notice, /หยุดคลิป ORD-2 แล้ว/)
  assert.match(ctrl.getState().notice, /สแกน ORD-3 อีกครั้ง/)
})

test('Appendix A #5 (R8): stale get_runtime_info response from before startRecording is ignored', async () => {
  let clock = 1000
  const ctrl = createScanController({
    now: () => clock,
    startRecording: async () => {},
    stopRecording: async () => ({ order: 'ORD-1' }),
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl.setReady(true)

  // Request sent while idle.
  const requestEpoch = ctrl.getSyncEpoch()

  // Meanwhile ORD-1 starts recording.
  await ctrl.submitScan('ORD-1')
  assert.equal(ctrl.getState().phase, 'recording')
  assert.equal(ctrl.getState().activeOrder, 'ORD-1')
  assert.ok(ctrl.getSyncEpoch() > requestEpoch)

  // Earlier get_runtime_info returns activeRecording: null after ORD-1 started.
  ctrl.syncActiveRecording(null, requestEpoch)
  assert.equal(ctrl.getState().phase, 'recording')
  assert.equal(ctrl.getState().activeOrder, 'ORD-1')

  // Also ensure stopping is never regressed back to recording even without epoch.
  const stopGate = deferred()
  const ctrl2 = createScanController({
    now: () => clock,
    startRecording: async () => {},
    stopRecording: async () => {
      await stopGate.promise
      return { order: 'ORD-9' }
    },
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl2.setReady(true)
  await ctrl2.submitScan('ORD-9')
  const stopPromise = ctrl2.stopRecordingNow()
  assert.equal(ctrl2.getState().phase, 'stopping')

  ctrl2.syncActiveRecording({ order: 'ORD-9', startedAtMs: clock })
  assert.equal(ctrl2.getState().phase, 'stopping')

  stopGate.resolve()
  await stopPromise
  assert.equal(ctrl2.getState().phase, 'idle')
})

test('cancelQueuedOrder clears queued order during stopping and prevents auto-start', async () => {
  const ipc = []
  const stopGate = deferred()
  let clock = 1000

  const ctrl = createScanController({
    now: () => clock,
    startRecording: async (order) => {
      ipc.push(`start:${order}`)
    },
    stopRecording: async () => {
      ipc.push('stop:ORD-1')
      await stopGate.promise
      return { order: 'ORD-1' }
    },
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl.setReady(true)

  await ctrl.submitScan('ORD-1')
  clock += 3000
  const stopping = ctrl.submitScan('ORD-1')
  await ctrl.submitScan('ORD-2')
  assert.equal(ctrl.getState().queuedOrder, 'ORD-2')

  ctrl.cancelQueuedOrder()
  assert.equal(ctrl.getState().queuedOrder, '')
  assert.match(ctrl.getState().notice, /ยกเลิกออเดอร์ที่รอ/)

  stopGate.resolve()
  await stopping

  assert.deepEqual(ipc, ['start:ORD-1', 'stop:ORD-1'])
  assert.equal(ctrl.getState().phase, 'idle')
  assert.match(ctrl.getState().notice, /ยกเลิกออเดอร์ที่รอ/)
})

test('queued order when camera disconnects during stopping reports error and transitions cleanly to idle', async () => {
  const stopGate = deferred()
  let startCalls = 0
  let clock = 1000

  const ctrl = createScanController({
    now: () => clock,
    startRecording: async () => {
      startCalls += 1
    },
    stopRecording: async () => {
      await stopGate.promise
      return { order: 'ORD-1' }
    },
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl.setReady(true)

  await ctrl.submitScan('ORD-1')
  clock += 3000
  const stopping = ctrl.submitScan('ORD-1')
  await ctrl.submitScan('ORD-2')
  assert.equal(ctrl.getState().queuedOrder, 'ORD-2')

  // Camera disconnects while saving.
  ctrl.setReady(false)
  stopGate.resolve()
  await stopping

  assert.equal(startCalls, 1)
  assert.equal(ctrl.getState().phase, 'idle')
  assert.equal(ctrl.getState().queuedOrder, '')
  assert.match(ctrl.getState().error, /กล้องยังไม่พร้อมเริ่ม ORD-2/)
})

test('stopRecording failure reconciles with backend and clears duplicate stop lock', async () => {
  let backendRecording = true
  let failStop = true
  let clock = 1000

  const ctrl = createScanController({
    now: () => clock,
    startRecording: async () => {
      backendRecording = true
    },
    stopRecording: async () => {
      if (failStop) {
        throw new Error('disk write failed')
      }
      backendRecording = false
      return { order: 'ORD-ERR' }
    },
    getRuntimeInfo: async () => ({
      activeRecording: backendRecording ? { order: 'ORD-ERR', startedAtMs: 1000 } : null,
    }),
  })
  ctrl.setReady(true)

  await ctrl.submitScan('ORD-ERR')
  clock += 3000
  await ctrl.submitScan('ORD-ERR')

  // Still recording on backend -> reconciled back to recording with clear error.
  assert.equal(ctrl.getState().phase, 'recording')
  assert.equal(ctrl.getState().activeOrder, 'ORD-ERR')
  assert.match(ctrl.getState().error, /จบคลิปไม่สำเร็จ/)

  // Retrying immediately succeeds because lastStopCode was cleared on failure.
  failStop = false
  clock += 100
  await ctrl.submitScan('ORD-ERR')
  assert.equal(ctrl.getState().phase, 'idle')
  assert.equal(ctrl.getState().error, '')
})

test('handleAutoStopped resets state, increments syncEpoch, and reports reason + video', async () => {
  const ctrl = createScanController({
    startRecording: async () => {},
    stopRecording: async () => ({ order: 'ORD-1' }),
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl.setReady(true)
  await ctrl.submitScan('ORD-1')
  const beforeEpoch = ctrl.getSyncEpoch()

  ctrl.handleAutoStopped({
    reasonText: 'พื้นที่ดิสก์ใกล้เต็ม ระบบจึงจบคลิปให้อัตโนมัติ',
    video: { order: 'ORD-1', file: '2026/12/04/ORD-1.mp4' },
  })

  assert.equal(ctrl.getState().phase, 'idle')
  assert.equal(ctrl.getState().activeOrder, '')
  assert.equal(ctrl.getState().queuedOrder, '')
  assert.equal(ctrl.getState().lastVideo?.order, 'ORD-1')
  assert.match(ctrl.getState().notice, /บันทึกคลิป ORD-1 แล้ว/)
  assert.ok(ctrl.getSyncEpoch() > beforeEpoch)
})

test('submitScan preserves Kedmanee pre-notice across start and D3 transitions', async () => {
  let clock = 1000
  const ctrl = createScanController({
    now: () => clock,
    startRecording: async () => {},
    stopRecording: async () => ({ order: 'ORD-1' }),
    getRuntimeInfo: async () => ({ activeRecording: null }),
  })
  ctrl.setReady(true)

  await ctrl.submitScan('ORD-1', {
    notice: 'ตรวจพบแป้นพิมพ์ภาษาไทย — แปลงรหัสเป็น ORD-1 อัตโนมัติ',
  })
  assert.equal(ctrl.getState().phase, 'recording')
  assert.match(ctrl.getState().notice, /แป้นพิมพ์ภาษาไทย/)

  clock += 3000
  await ctrl.submitScan('ORD-2', {
    notice: 'ตรวจพบแป้นพิมพ์ภาษาไทย — แปลงรหัสเป็น ORD-2 อัตโนมัติ',
  })
  assert.equal(ctrl.getState().phase, 'idle')
  assert.match(ctrl.getState().notice, /หยุดคลิป ORD-1 แล้ว/)
  assert.match(ctrl.getState().notice, /แป้นพิมพ์ภาษาไทย/)
})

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

  // Scan ORD-2 again while saving — queued as single order, never concatenated.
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

  // Manual Stop button bypasses debounce even within 1500ms.
  await ctrl.stopRecordingNow()
  assert.equal(stopCalls, 1)
  assert.equal(ctrl.getState().phase, 'idle')

  // Start again and wait past debounceMs.
  await ctrl.submitScan('ORD-DBL')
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

import assert from 'node:assert/strict'
import { afterEach, test } from 'node:test'
import { isTauriRuntime, tauriInvoke } from './tauri.js'

const originalWindow = globalThis.window

afterEach(() => {
  if (originalWindow === undefined) {
    delete globalThis.window
  } else {
    globalThis.window = originalWindow
  }
})

test('isTauriRuntime returns false when __TAURI_INTERNALS__ is absent', () => {
  delete globalThis.window
  assert.equal(isTauriRuntime(), false)

  globalThis.window = {}
  assert.equal(isTauriRuntime(), false)
})

test('isTauriRuntime detects __TAURI_INTERNALS__.invoke withGlobalTauri false', () => {
  globalThis.window = {
    __TAURI_INTERNALS__: {
      invoke: async () => null,
    },
  }
  assert.equal(isTauriRuntime(), true)
})

test('tauriInvoke rejects outside desktop runtime and propagates string errors', async () => {
  globalThis.window = {}
  await assert.rejects(() => tauriInvoke('get_runtime_info'), /เดสก์ท็อป/)

  globalThis.window = {
    __TAURI_INTERNALS__: {
      invoke: async () => {
        throw 'ไม่พบกล้องที่เชื่อมต่ออยู่'
      },
    },
  }
  await assert.rejects(() => tauriInvoke('list_cameras'), /ไม่พบกล้องที่เชื่อมต่ออยู่/)
})

import test from 'node:test'
import assert from 'node:assert/strict'
import { isTauriRuntime, tauriInvoke } from './tauri.js'

test('isTauriRuntime returns false in non-Tauri environments', () => {
  const prevWindow = globalThis.window
  try {
    delete globalThis.window
    assert.equal(isTauriRuntime(), false)

    globalThis.window = {}
    assert.equal(isTauriRuntime(), false)
  } finally {
    if (prevWindow === undefined) delete globalThis.window
    else globalThis.window = prevWindow
  }
})

test('isTauriRuntime detects Tauri global and tauriInvoke forwards command and errors', async () => {
  const prevWindow = globalThis.window
  try {
    globalThis.window = {
      __TAURI__: {
        core: {
          invoke: async (cmd, args) => {
            if (cmd === 'fail') throw 'custom tauri error'
            return { cmd, args }
          },
        },
      },
    }

    assert.equal(isTauriRuntime(), true)
    const ok = await tauriInvoke('ping', { value: 42 })
    assert.deepEqual(ok, { cmd: 'ping', args: { value: 42 } })

    await assert.rejects(() => tauriInvoke('fail'), /custom tauri error/)
  } finally {
    if (prevWindow === undefined) delete globalThis.window
    else globalThis.window = prevWindow
  }
})

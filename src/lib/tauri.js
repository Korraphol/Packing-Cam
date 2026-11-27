import { invoke } from '@tauri-apps/api/core'

export function isTauriRuntime() {
  if (typeof window === 'undefined') return false
  return typeof window.__TAURI_INTERNALS__?.invoke === 'function'
}

export async function tauriInvoke(cmd, args = {}) {
  if (!isTauriRuntime()) {
    throw new Error('กรุณาเปิดใช้งานผ่านโปรแกรม Packing Cam บนเดสก์ท็อปเท่านั้น')
  }

  try {
    return await invoke(cmd, args)
  } catch (err) {
    if (err instanceof Error) throw err
    throw new Error(typeof err === 'string' ? err : JSON.stringify(err))
  }
}

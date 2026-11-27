export function isTauriRuntime() {
  if (typeof window === 'undefined') return false
  return Boolean(window.__TAURI__?.core?.invoke || window.__TAURI_INTERNALS__?.invoke)
}

export async function tauriInvoke(cmd, args = {}) {
  const invoke =
    typeof window !== 'undefined'
      ? window.__TAURI__?.core?.invoke || window.__TAURI_INTERNALS__?.invoke
      : null

  if (typeof invoke !== 'function') {
    throw new Error('ไม่ได้รันอยู่ในโหมดโปรแกรมเดสก์ท็อป (Tauri)')
  }

  try {
    return await invoke(cmd, args)
  } catch (err) {
    if (err instanceof Error) throw err
    throw new Error(typeof err === 'string' ? err : JSON.stringify(err))
  }
}

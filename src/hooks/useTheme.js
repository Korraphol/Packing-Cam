import { getCurrentWindow } from '@tauri-apps/api/window'
import { useEffect, useState } from 'react'
import { isTauriRuntime } from '../lib/tauri.js'
import {
  applyThemeToDocument,
  loadThemePreference,
  normalizeThemePreference,
  resolveTheme,
  saveThemePreference,
  systemPrefersDark,
} from '../lib/theme.js'

// Match the native Windows title bar to the app theme (null = follow Windows).
async function syncNativeWindowTheme(preference) {
  if (!isTauriRuntime()) return
  try {
    await getCurrentWindow().setTheme(preference === 'system' ? null : preference)
  } catch {
    // Older WebView2 / missing permission: the page theme still applies.
  }
}

export function useTheme() {
  const [preference, setPreferenceState] = useState(() => loadThemePreference())
  const [systemDark, setSystemDark] = useState(() => systemPrefersDark())

  useEffect(() => {
    let media = null
    try {
      media = globalThis.matchMedia?.('(prefers-color-scheme: dark)') ?? null
    } catch {
      media = null
    }
    if (!media) return undefined
    const onChange = (event) => setSystemDark(event.matches)
    media.addEventListener('change', onChange)
    setSystemDark(media.matches)
    return () => media.removeEventListener('change', onChange)
  }, [])

  const resolved = resolveTheme(preference, systemDark)

  useEffect(() => {
    applyThemeToDocument(resolved)
  }, [resolved])

  useEffect(() => {
    saveThemePreference(preference)
    void syncNativeWindowTheme(preference)
  }, [preference])

  function setPreference(next) {
    setPreferenceState(normalizeThemePreference(next))
  }

  return { preference, resolved, setPreference }
}

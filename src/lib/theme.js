// Light/dark theme preference for the desktop UI.
// The preference is a per-station UI convenience, so it lives in localStorage
// (like the other camera/operator settings) rather than in config.json.

export const THEME_STORAGE_KEY = 'packing-cam.theme'
export const THEME_PREFERENCES = ['system', 'light', 'dark']

export function normalizeThemePreference(value) {
  return THEME_PREFERENCES.includes(value) ? value : 'system'
}

export function resolveTheme(preference, systemPrefersDark) {
  const pref = normalizeThemePreference(preference)
  if (pref === 'system') return systemPrefersDark ? 'dark' : 'light'
  return pref
}

// Quick toggle in the navigation rail: flip whatever is currently shown.
export function toggledThemePreference(resolvedTheme) {
  return resolvedTheme === 'dark' ? 'light' : 'dark'
}

function defaultStorage() {
  try {
    return globalThis.localStorage ?? null
  } catch {
    return null
  }
}

export function loadThemePreference(storage = defaultStorage()) {
  try {
    return normalizeThemePreference(storage?.getItem(THEME_STORAGE_KEY))
  } catch {
    return 'system'
  }
}

export function saveThemePreference(preference, storage = defaultStorage()) {
  const pref = normalizeThemePreference(preference)
  try {
    if (pref === 'system') {
      storage?.removeItem(THEME_STORAGE_KEY)
    } else {
      storage?.setItem(THEME_STORAGE_KEY, pref)
    }
  } catch {
    // Storage may be unavailable; the theme still applies for this session.
  }
  return pref
}

export function systemPrefersDark() {
  try {
    return Boolean(globalThis.matchMedia?.('(prefers-color-scheme: dark)').matches)
  } catch {
    return false
  }
}

export function applyThemeToDocument(resolvedTheme, doc = globalThis.document) {
  if (!doc?.documentElement) return
  doc.documentElement.dataset.theme = resolvedTheme === 'dark' ? 'dark' : 'light'
}

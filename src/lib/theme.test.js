import assert from 'node:assert/strict'
import test from 'node:test'
import {
  THEME_STORAGE_KEY,
  applyThemeToDocument,
  loadThemePreference,
  normalizeThemePreference,
  resolveTheme,
  saveThemePreference,
  toggledThemePreference,
} from './theme.js'

function memoryStorage(initial = {}) {
  const data = new Map(Object.entries(initial))
  return {
    getItem: (key) => (data.has(key) ? data.get(key) : null),
    setItem: (key, value) => data.set(key, String(value)),
    removeItem: (key) => data.delete(key),
    data,
  }
}

test('normalizeThemePreference falls back to system for unknown values', () => {
  assert.equal(normalizeThemePreference('dark'), 'dark')
  assert.equal(normalizeThemePreference('light'), 'light')
  assert.equal(normalizeThemePreference('system'), 'system')
  assert.equal(normalizeThemePreference('blue'), 'system')
  assert.equal(normalizeThemePreference(null), 'system')
})

test('resolveTheme follows the OS only when preference is system', () => {
  assert.equal(resolveTheme('system', true), 'dark')
  assert.equal(resolveTheme('system', false), 'light')
  assert.equal(resolveTheme('light', true), 'light')
  assert.equal(resolveTheme('dark', false), 'dark')
  assert.equal(resolveTheme('garbage', true), 'dark')
})

test('toggledThemePreference flips the theme that is currently shown', () => {
  assert.equal(toggledThemePreference('dark'), 'light')
  assert.equal(toggledThemePreference('light'), 'dark')
})

test('theme preference round-trips through storage and system clears the key', () => {
  const storage = memoryStorage()
  assert.equal(loadThemePreference(storage), 'system')
  saveThemePreference('dark', storage)
  assert.equal(storage.getItem(THEME_STORAGE_KEY), 'dark')
  assert.equal(loadThemePreference(storage), 'dark')
  saveThemePreference('system', storage)
  assert.equal(storage.getItem(THEME_STORAGE_KEY), null)
  assert.equal(loadThemePreference(memoryStorage({ [THEME_STORAGE_KEY]: '"dark"' })), 'system')
})

test('theme storage errors never throw', () => {
  const broken = {
    getItem() {
      throw new Error('denied')
    },
    setItem() {
      throw new Error('denied')
    },
    removeItem() {
      throw new Error('denied')
    },
  }
  assert.equal(loadThemePreference(broken), 'system')
  assert.equal(saveThemePreference('light', broken), 'light')
  assert.equal(loadThemePreference(null), 'system')
})

test('applyThemeToDocument writes data-theme on the root element', () => {
  const doc = { documentElement: { dataset: {} } }
  applyThemeToDocument('dark', doc)
  assert.equal(doc.documentElement.dataset.theme, 'dark')
  applyThemeToDocument('anything-else', doc)
  assert.equal(doc.documentElement.dataset.theme, 'light')
})

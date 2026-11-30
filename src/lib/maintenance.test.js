import assert from 'node:assert/strict'
import test from 'node:test'
import { describeUninstallMethod } from './maintenance.js'

test('describeUninstallMethod returns clear labels', () => {
  assert.match(describeUninstallMethod('nsis'), /NSIS/)
  assert.match(describeUninstallMethod('msi'), /MSI/)
  assert.match(describeUninstallMethod('windows-settings'), /Apps & Features/)
  assert.match(describeUninstallMethod('unsupported'), /Windows/)
})

import test from 'node:test'
import assert from 'node:assert/strict'
import { generateKeyPairSync } from 'node:crypto'
import { signLicensePayload, verifyLicenseKey, LicenseError } from './license.js'

const { publicKey, privateKey } = generateKeyPairSync('ed25519')
process.env.LICENSE_PUBLIC_KEY = publicKey.export({ type: 'spki', format: 'pem' })
const privatePem = privateKey.export({ type: 'pkcs8', format: 'pem' })

function payload(overrides = {}) {
  return {
    product: 'packing-cam',
    id: 'test-license',
    licensee: 'Test User',
    issuedAt: new Date().toISOString(),
    expiresAt: new Date(Date.now() + 86_400_000).toISOString(),
    ...overrides,
  }
}

test('signed license verifies and returns the payload', () => {
  const key = signLicensePayload(payload(), privatePem)
  const result = verifyLicenseKey(key)
  assert.equal(result.licensee, 'Test User')
})

test('tampered license is rejected', () => {
  const key = signLicensePayload(payload(), privatePem)
  const [body, signature] = key.split('.')
  const tampered = `${body.slice(0, -1)}A.${signature}`
  assert.throws(() => verifyLicenseKey(tampered), (err) => {
    assert.equal(err.code, 'INVALID_SIGNATURE')
    return true
  })
})

test('expired license is rejected', () => {
  const key = signLicensePayload(
    payload({ expiresAt: new Date(Date.now() - 86_400_000).toISOString() }),
    privatePem,
  )
  assert.throws(() => verifyLicenseKey(key), (err) => {
    assert.ok(err instanceof LicenseError)
    assert.equal(err.code, 'EXPIRED')
    return true
  })
})

test('license for another product is rejected', () => {
  const key = signLicensePayload(payload({ product: 'other-app' }), privatePem)
  assert.throws(() => verifyLicenseKey(key), (err) => {
    assert.equal(err.code, 'WRONG_PRODUCT')
    return true
  })
})

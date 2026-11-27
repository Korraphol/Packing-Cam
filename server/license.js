import { readFileSync } from 'node:fs'
import { readFile, writeFile } from 'node:fs/promises'
import { createPublicKey, sign, verify } from 'node:crypto'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const PRODUCT = 'packing-cam'
const DEFAULT_PUBLIC_KEY = fileURLToPath(new URL('./license-public.pem', import.meta.url))

let cachedKeySource = null
let cachedPublicKey = null

export class LicenseError extends Error {
  constructor(code, message) {
    super(message)
    this.code = code
  }
}

function licenseFilePath() {
  return process.env.LICENSE_FILE || join(process.cwd(), 'license.json')
}

function publicKey() {
  const source = process.env.LICENSE_PUBLIC_KEY || DEFAULT_PUBLIC_KEY
  if (cachedPublicKey && cachedKeySource === source) {
    return cachedPublicKey
  }
  const key = source.includes('BEGIN PUBLIC KEY')
    ? createPublicKey(source)
    : createPublicKey(readFileSync(source))
  cachedKeySource = source
  cachedPublicKey = key
  return key
}

function decodePart(value) {
  return Buffer.from(value, 'base64url')
}

export function parseLicenseKey(key) {
  if (typeof key !== 'string') throw new LicenseError('INVALID_KEY', 'license key ไม่ถูกต้อง')
  const parts = key.trim().split('.')
  if (parts.length !== 2 || !parts[0] || !parts[1]) {
    throw new LicenseError('INVALID_KEY', 'license key ไม่ถูกต้อง')
  }
  return { body: parts[0], signature: parts[1] }
}

export function verifyLicenseKey(key) {
  const { body, signature } = parseLicenseKey(key)
  const payloadBuffer = decodePart(body)
  const signatureBuffer = decodePart(signature)
  let valid = false
  try {
    valid = verify(null, payloadBuffer, publicKey(), signatureBuffer)
  } catch {
    valid = false
  }
  if (!valid) throw new LicenseError('INVALID_SIGNATURE', 'license key ไม่ผ่านการตรวจสอบ')

  let payload
  try {
    payload = JSON.parse(payloadBuffer.toString('utf8'))
  } catch {
    throw new LicenseError('INVALID_PAYLOAD', 'ข้อมูล license ไม่ถูกต้อง')
  }

  if (payload?.product !== PRODUCT) {
    throw new LicenseError('WRONG_PRODUCT', 'license นี้ไม่ได้ออกให้ผลิตภัณฑ์นี้')
  }
  if (!payload.licensee || typeof payload.licensee !== 'string') {
    throw new LicenseError('INVALID_PAYLOAD', 'license ไม่มีชื่อผู้ถือ')
  }
  if (payload.expiresAt) {
    const expires = Date.parse(payload.expiresAt)
    if (!Number.isFinite(expires) || expires <= Date.now()) {
      throw new LicenseError('EXPIRED', 'license หมดอายุแล้ว')
    }
  }

  return payload
}

export function signLicensePayload(payload, privateKeyPem) {
  const payloadBuffer = Buffer.from(JSON.stringify(payload), 'utf8')
  const body = payloadBuffer.toString('base64url')
  const signature = sign(null, payloadBuffer, privateKeyPem).toString('base64url')
  return `${body}.${signature}`
}

export async function readLicenseStatus() {
  const base = {
    product: PRODUCT,
    enforced: isEnforced(),
    licensed: false,
    valid: false,
  }

  let stored
  try {
    stored = JSON.parse(await readFile(licenseFilePath(), 'utf8'))
  } catch (err) {
    if (err?.code === 'ENOENT') {
      return { ...base, reason: 'NOT_ACTIVATED', message: 'ยังไม่ได้เปิดใช้งาน license' }
    }
    return { ...base, reason: 'LICENSE_FILE_INVALID', message: 'อ่านไฟล์ license ไม่ได้' }
  }

  try {
    const payload = verifyLicenseKey(stored?.key)
    const daysLeft = payload.expiresAt
      ? Math.max(0, Math.ceil((Date.parse(payload.expiresAt) - Date.now()) / 86_400_000))
      : null
    return {
      ...base,
      licensed: true,
      valid: true,
      licenseId: payload.id ?? null,
      licensee: payload.licensee,
      issuedAt: payload.issuedAt ?? null,
      expiresAt: payload.expiresAt ?? null,
      daysLeft,
      activatedAt: stored.activated_at ?? null,
    }
  } catch (err) {
    const code = err instanceof LicenseError ? err.code : 'INVALID_LICENSE'
    return {
      ...base,
      reason: code,
      message: err instanceof Error ? err.message : 'license ไม่ถูกต้อง',
    }
  }
}

export async function activateLicense(key) {
  const payload = verifyLicenseKey(key)
  await writeFile(
    licenseFilePath(),
    JSON.stringify(
      {
        key: key.trim(),
        product: PRODUCT,
        licensee: payload.licensee,
        activated_at: new Date().toISOString(),
      },
      null,
      2,
    ),
    { mode: 0o600 },
  )
  return readLicenseStatus()
}

export function isEnforced() {
  return process.env.LICENSE_ENFORCE === 'true'
}

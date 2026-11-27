#!/usr/bin/env node
// ออก license key สำหรับ Packing Cam
// ตัวอย่าง:
//   npm run license:issue -- --name "Korraphol Dararattanasilp" --days 365

import { readFile } from 'node:fs/promises'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { randomUUID } from 'node:crypto'
import { signLicensePayload } from '../server/license.js'

function arg(name, fallback = '') {
  const index = process.argv.indexOf(`--${name}`)
  return index >= 0 ? process.argv[index + 1] : fallback
}

const name = arg('name').trim()
if (!name) {
  console.error('ต้องระบุ --name "ชื่อผู้ถือ license"')
  process.exit(1)
}

const days = Number(arg('days', '365'))
if (!Number.isFinite(days) || days <= 0) {
  console.error('--days ต้องเป็นตัวเลขมากกว่า 0')
  process.exit(1)
}

const privateKeyPath = arg('private-key', join(homedir(), '.packing-cam-license-private.pem'))
const issuedAt = new Date()
const expiresAt = arg('expires')
  ? new Date(arg('expires'))
  : new Date(issuedAt.getTime() + days * 86_400_000)

if (Number.isNaN(expiresAt.getTime())) {
  console.error('--expires ต้องเป็นวันที่ที่อ่านได้ เช่น 2027-11-27')
  process.exit(1)
}

const payload = {
  product: 'packing-cam',
  id: arg('id', randomUUID()),
  licensee: name,
  issuedAt: issuedAt.toISOString(),
  expiresAt: expiresAt.toISOString(),
}

const privateKey = await readFile(privateKeyPath, 'utf8')
const key = signLicensePayload(payload, privateKey)

console.log('Packing Cam license')
console.log(`licensee : ${payload.licensee}`)
console.log(`issuedAt : ${payload.issuedAt}`)
console.log(`expiresAt: ${payload.expiresAt}`)
console.log('')
console.log(key)

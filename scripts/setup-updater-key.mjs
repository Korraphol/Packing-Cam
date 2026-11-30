import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

const repoRoot = path.resolve(import.meta.dirname, '..')
const defaultKeyPath = path.join(os.homedir(), '.tauri', 'packing-cam-updater.key')
const targetKeyPath = path.resolve(process.argv[2] || defaultKeyPath)

const relToRepo = path.relative(repoRoot, targetKeyPath)
if (!relToRepo.startsWith('..') && !path.isAbsolute(relToRepo)) {
  console.error('ข้อผิดพลาด: ห้ามเก็บ private key ไว้ภายในโฟลเดอร์โปรเจกต์ (repo)')
  process.exit(1)
}

fs.mkdirSync(path.dirname(targetKeyPath), { recursive: true })

const npxCmd = process.platform === 'win32' ? 'npx.cmd' : 'npx'
const result = spawnSync(
  npxCmd,
  ['--no-install', 'tauri', 'signer', 'generate', '-w', targetKeyPath],
  { stdio: 'inherit', cwd: repoRoot },
)

if (result.status !== 0) {
  process.exit(result.status ?? 1)
}

const pubKeyPath = `${targetKeyPath}.pub`
if (!fs.existsSync(pubKeyPath)) {
  console.error(`ไม่พบไฟล์ public key ที่ ${pubKeyPath}`)
  process.exit(1)
}

const pubKey = fs.readFileSync(pubKeyPath, 'utf8').trim()
if (!pubKey) {
  console.error('ไฟล์ public key ว่างเปล่า')
  process.exit(1)
}

const tauriConfPath = path.join(repoRoot, 'src-tauri', 'tauri.conf.json')
const tauriConf = JSON.parse(fs.readFileSync(tauriConfPath, 'utf8'))
tauriConf.plugins ??= {}
tauriConf.plugins.updater ??= {}
tauriConf.plugins.updater.pubkey = pubKey
fs.writeFileSync(tauriConfPath, `${JSON.stringify(tauriConf, null, 2)}\n`, 'utf8')

console.log('\nสำเร็จ: บันทึก public key ลงใน src-tauri/tauri.conf.json แล้ว')
console.log(`ไฟล์ Private Key (ห้าม commit): ${targetKeyPath}`)
console.log(`ไฟล์ Public Key: ${pubKeyPath}`)
console.log('\nขั้นตอนถัดไปสำหรับ GitHub Actions:')
console.log('1. เปิด GitHub Repository -> Settings -> Secrets and variables -> Actions')
console.log('2. เพิ่ม Secret ชื่อ TAURI_SIGNING_PRIVATE_KEY โดยคัดลอกเนื้อหาจากไฟล์ Private Key ด้านบน')
console.log('3. หากตั้งรหัสผ่านให้ key ให้เพิ่ม Secret ชื่อ TAURI_SIGNING_PRIVATE_KEY_PASSWORD ด้วย')
console.log('4. commit และ push การเปลี่ยนแปลงของ src-tauri/tauri.conf.json')

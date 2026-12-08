import { formatFreeSpace } from './format.js'

const AUTO_STOP_REASONS = {
  max_duration: 'คลิปยาวถึงเวลาสูงสุดที่ตั้งไว้ ระบบจึงจบคลิปให้อัตโนมัติ',
  disk_low: 'พื้นที่ดิสก์ใกล้เต็ม ระบบจึงจบคลิปให้อัตโนมัติ',
  camera_disconnected: 'กล้องขาดการเชื่อมต่อ ระบบจึงจบคลิปและเก็บส่วนที่บันทึกได้ไว้',
  format_changed: 'รูปแบบภาพหรือความละเอียดของกล้องเปลี่ยนระหว่างบันทึก ระบบจึงจบคลิปและเก็บส่วนที่บันทึกได้ไว้',
  stop_timeout: 'การจบคลิปใช้เวลานานกว่าปกติ ระบบบันทึกคลิปเสร็จในเบื้องหลังและเก็บข้อมูลไว้แล้ว',
}

export const MIN_AUTO_CLEANUP_CLIP_AGE_DAYS = 3

export function describeAutoStopReason(reason) {
  return AUTO_STOP_REASONS[reason] ?? 'ระบบจบคลิปให้อัตโนมัติ'
}

const RECORD_SIGNATURES = {
  valid: {
    status: 'valid',
    ok: true,
    blocksExport: false,
    tone: 'success',
    badgeLabel: 'ลายเซ็นถูกต้อง',
    text: 'ข้อมูลคลิปในฐานข้อมูลไม่ถูกแก้ไขนอกโปรแกรม (ลายเซ็นถูกต้อง)',
  },
  invalid: {
    status: 'invalid',
    ok: false,
    blocksExport: true,
    tone: 'error',
    badgeLabel: 'ลายเซ็นไม่ถูกต้อง (ห้ามส่งออก)',
    text: 'คำเตือน: ข้อมูลคลิปในฐานข้อมูลถูกแก้ไขนอกโปรแกรมหรือลายเซ็นไม่ถูกต้อง — ระบบไม่อนุญาตให้ส่งออกคลิปนี้',
  },
  unsigned: {
    status: 'unsigned',
    ok: true,
    blocksExport: false,
    tone: 'info',
    badgeLabel: 'ก่อนระบบลงนาม',
    text: 'คลิปรุ่นเก่าที่บันทึกก่อนเปิดใช้ระบบลงนามข้อมูล (ก่อนจุดเริ่มลงนาม)',
  },
  unverifiable: {
    status: 'unverifiable',
    ok: false,
    blocksExport: false,
    tone: 'warning',
    badgeLabel: 'ตรวจลายเซ็นไม่ได้ (ส่งออกได้)',
    text: 'ตรวจลายเซ็นไม่ได้ เนื่องจากไม่พบกุญแจเดิมในชุดกุญแจลงนาม (ดู audit log หัวข้อ key_rotated) — สามารถส่งออกได้หาก SHA-256 ถูกต้อง',
  },
}

export function describeRecordSignature(status) {
  const key = typeof status === 'string' ? status.trim().toLowerCase() : ''
  return (
    RECORD_SIGNATURES[key] ?? {
      status: 'unknown',
      ok: false,
      blocksExport: false,
      tone: 'warning',
      badgeLabel: 'ไม่ทราบสถานะลายเซ็น',
      text: 'ไม่ทราบสถานะลายเซ็นของข้อมูลคลิป',
    }
  )
}

const VIDEO_ORIGINS = {
  reconciled: {
    kind: 'reconciled',
    label: 'นำเข้าจากไฟล์',
    tone: 'info',
    title: 'คลิปที่นำเข้าจากการสแกนไฟล์ในโฟลเดอร์',
  },
  legacy: {
    kind: 'legacy',
    label: 'รุ่นเก่า',
    tone: 'neutral',
    title: 'คลิปรุ่นเก่าก่อนระบบบันทึกที่มา',
  },
}

export function describeVideoOrigin(origin) {
  const key = typeof origin === 'string' ? origin.trim().toLowerCase() : ''
  return VIDEO_ORIGINS[key] ?? null
}

export function describeAuditStatus(status) {
  if (!status || typeof status.entries !== 'number') {
    return { ok: false, tone: 'error', text: 'ไม่สามารถอ่านผลการตรวจ audit log' }
  }
  if (!status.valid) {
    return {
      ok: false,
      tone: 'error',
      text: `audit log ถูกแก้ไขหรือลบบางรายการ (พบความผิดปกติที่รายการ #${status.firstInvalidId ?? '?'})`,
    }
  }
  const note =
    status.unverifiableEntries > 0
      ? ` · ${status.unverifiableEntries} รายการลงนามด้วยกุญแจเดิมที่ถูกเปลี่ยน`
      : ''
  return {
    ok: true,
    tone: note ? 'warning' : 'success',
    text: `audit log ต่อเนื่องครบ ${status.entries} รายการ${note}`,
  }
}

export function formatMaxRecording(minutes) {
  if (minutes === undefined || minutes === null || minutes === '') return ''
  const value = Number(minutes)
  if (!Number.isFinite(value) || value <= 0) return 'ไม่จำกัดเวลา'
  return `สูงสุด ${value} นาที/คลิป`
}

export const VIDEO_QUALITY_OPTIONS = [
  {
    value: 'compact',
    label: 'ประหยัดพื้นที่',
    description: 'ไฟล์เล็กลง ~35% เหมาะสำหรับเก็บคลิประยะยาว',
  },
  {
    value: 'balanced',
    label: 'สมดุล (แนะนำ)',
    description: 'คมชัดพอเหมาะ อ่านใบปะหน้า/บาร์โค้ดได้ชัดและประหยัดพื้นที่',
  },
  {
    value: 'high',
    label: 'คมชัดสูง',
    description: 'บิตเรตสูงกว่าปกติ 1.5× เก็บรายละเอียดสูงสุด (ใช้พื้นที่มากขึ้น)',
  },
]

const BASE_BITRATES_BPS = {
  '720p': 1_400_000,
  '1080p': 2_500_000,
  '1440p': 4_500_000,
  '4k': 7_500_000,
}

const QUALITY_BITRATE_MULTIPLIERS = {
  compact: 0.65,
  balanced: 1.0,
  high: 1.5,
}

const MIN_TARGET_BITRATE_BPS = 350_000
const MAX_TARGET_BITRATE_BPS = 18_000_000
const BITRATE_ROUND_STEP_BPS = 50_000
const DISK_RESERVE_BYTES = 500 * 1024 * 1024
const MIB = 1024 * 1024
const GIB = 1024 * 1024 * 1024

export function computeTargetBitrateBps(resolutionId, fps = 30, videoQuality = 'balanced') {
  const resKey = typeof resolutionId === 'string' ? resolutionId.trim().toLowerCase() : ''
  const qualityKey = typeof videoQuality === 'string' ? videoQuality.trim().toLowerCase() : ''
  const base = BASE_BITRATES_BPS[resKey] ?? BASE_BITRATES_BPS['1080p']
  const qualityMult =
    QUALITY_BITRATE_MULTIPLIERS[qualityKey] ?? QUALITY_BITRATE_MULTIPLIERS.balanced
  const fpsClamped = Math.min(120, Math.max(1, Number(fps) || 30))
  const fpsFactor = Math.min(1.55, Math.max(0.5, Math.pow(fpsClamped / 30, 0.6)))
  const raw = base * qualityMult * fpsFactor
  const rounded = Math.round(raw / BITRATE_ROUND_STEP_BPS) * BITRATE_ROUND_STEP_BPS
  return Math.min(MAX_TARGET_BITRATE_BPS, Math.max(MIN_TARGET_BITRATE_BPS, rounded))
}

export function formatEstimatedBitrate(resolutionId, fps = 30, videoQuality = 'balanced') {
  const bps = computeTargetBitrateBps(resolutionId, fps, videoQuality)
  const bytesPerSec = bps / 8
  const mbPerMin = (bytesPerSec * 60) / MIB
  const gbPerHour = (bytesPerSec * 3600) / GIB
  return `~${mbPerMin.toFixed(1)} MB/นาที · ~${gbPerHour.toFixed(2)} GB/ชม.`
}

export function evaluateAutoCleanupThreshold(
  minFreeGb,
  { diskFreeBytes = null, diskTotalBytes = null } = {},
) {
  const gb = Number(minFreeGb)
  if (!Number.isFinite(gb) || gb <= 0) return null

  const thresholdBytes = gb * GIB
  const hasTotal =
    typeof diskTotalBytes === 'number' && Number.isFinite(diskTotalBytes) && diskTotalBytes > 0
  const hasFree =
    typeof diskFreeBytes === 'number' && Number.isFinite(diskFreeBytes) && diskFreeBytes >= 0

  const exceedsHalfTotal = hasTotal && thresholdBytes > diskTotalBytes * 0.5
  const exceedsCurrentFree = hasFree && thresholdBytes > diskFreeBytes

  if (!exceedsHalfTotal && !exceedsCurrentFree) return null

  const reasons = []
  if (exceedsHalfTotal) {
    reasons.push(
      `เกณฑ์ ${gb} GB สูงกว่า 50% ของความจุดิสก์ทั้งหมด (${formatFreeSpace(diskTotalBytes)})`,
    )
  }
  if (exceedsCurrentFree) {
    reasons.push(
      `เกณฑ์ ${gb} GB สูงกว่าพื้นที่ว่างปัจจุบัน (${formatFreeSpace(diskFreeBytes)}) ระบบจะเริ่มล้างคลิปเก่าทันทีในรอบตรวจถัดไป`,
    )
  }

  return {
    tone: 'warning',
    exceedsHalfTotal,
    exceedsCurrentFree,
    text: `${reasons.join(' และ ')} · หมายเหตุ: ระบบปกป้องคลิปที่อายุน้อยกว่า ${MIN_AUTO_CLEANUP_CLIP_AGE_DAYS} วัน คลิปของวันนี้ และคลิปที่ปักหมุดไว้เสมอ`,
  }
}

export function estimateRemainingRecordingHours(
  freeBytes,
  resolutionId = '1080p',
  fps = 30,
  videoQuality = 'balanced',
) {
  if (typeof freeBytes !== 'number' || !Number.isFinite(freeBytes) || freeBytes < 0) {
    return null
  }
  const usable = Math.max(0, freeBytes - DISK_RESERVE_BYTES)
  if (usable === 0) return 0
  const bps = computeTargetBitrateBps(resolutionId, fps, videoQuality)
  const bytesPerHour = (bps / 8) * 3600
  return usable / bytesPerHour
}

export function formatRemainingHours(
  freeBytes,
  resolutionId = '1080p',
  fps = 30,
  videoQuality = 'balanced',
) {
  const hours = estimateRemainingRecordingHours(freeBytes, resolutionId, fps, videoQuality)
  if (hours === null) return ''
  if (hours <= 0) return 'อัดเพิ่มไม่ได้ (< 500 MB)'
  if (hours < 1) {
    const mins = Math.max(1, Math.floor(hours * 60))
    return `อัดได้อีก ~${mins} นาที`
  }
  return `อัดได้อีก ~${hours.toFixed(1)} ชม.`
}

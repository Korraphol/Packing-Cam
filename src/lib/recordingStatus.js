const AUTO_STOP_REASONS = {
  max_duration: 'คลิปยาวถึงเวลาสูงสุดที่ตั้งไว้ ระบบจึงจบคลิปให้อัตโนมัติ',
  disk_low: 'พื้นที่ดิสก์ใกล้เต็ม ระบบจึงจบคลิปให้อัตโนมัติ',
  camera_disconnected: 'กล้องขาดการเชื่อมต่อ ระบบจึงจบคลิปและเก็บส่วนที่บันทึกได้ไว้',
}

export function describeAutoStopReason(reason) {
  return AUTO_STOP_REASONS[reason] ?? 'ระบบจบคลิปให้อัตโนมัติ'
}

const RECORD_SIGNATURES = {
  valid: {
    ok: true,
    tone: 'success',
    text: 'ข้อมูลคลิปในฐานข้อมูลไม่ถูกแก้ไขนอกโปรแกรม (ลายเซ็นถูกต้อง)',
  },
  invalid: {
    ok: false,
    tone: 'error',
    text: 'คำเตือน: ข้อมูลคลิปในฐานข้อมูลถูกแก้ไขนอกโปรแกรม (ลายเซ็นไม่ตรง)',
  },
  unsigned: { ok: true, tone: 'info', text: 'คลิปรุ่นเก่าที่บันทึกก่อนมีระบบลงนามข้อมูล' },
  unverifiable: {
    ok: false,
    tone: 'warning',
    text: 'ตรวจลายเซ็นไม่ได้ เพราะกุญแจลงนามถูกเปลี่ยน (ดู audit log หัวข้อ key_rotated)',
  },
}

export function describeRecordSignature(status) {
  return (
    RECORD_SIGNATURES[status] ?? {
      ok: false,
      tone: 'warning',
      text: 'ไม่ทราบสถานะลายเซ็นของข้อมูลคลิป',
    }
  )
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

const BITRATES_BPS = {
  '720p': 3_000_000,
  '1080p': 5_000_000,
  '1440p': 8_000_000,
  '4k': 12_000_000,
}
const DISK_RESERVE_BYTES = 500 * 1024 * 1024

export function estimateRemainingRecordingHours(freeBytes, resolutionId = '1080p') {
  if (typeof freeBytes !== 'number' || !Number.isFinite(freeBytes) || freeBytes < 0) {
    return null
  }
  const usable = Math.max(0, freeBytes - DISK_RESERVE_BYTES)
  if (usable === 0) return 0
  const bps = BITRATES_BPS[resolutionId] ?? BITRATES_BPS['1080p']
  const bytesPerHour = (bps / 8) * 3600
  return usable / bytesPerHour
}

export function formatRemainingHours(freeBytes, resolutionId = '1080p') {
  const hours = estimateRemainingRecordingHours(freeBytes, resolutionId)
  if (hours === null) return ''
  if (hours <= 0) return 'อัดเพิ่มไม่ได้ (< 500 MB)'
  if (hours < 1) {
    const mins = Math.max(1, Math.floor(hours * 60))
    return `อัดได้อีก ~${mins} นาที`
  }
  return `อัดได้อีก ~${hours.toFixed(1)} ชม.`
}

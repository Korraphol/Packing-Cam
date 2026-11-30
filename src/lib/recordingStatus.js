const AUTO_STOP_REASONS = {
  max_duration: 'คลิปยาวถึงเวลาสูงสุดที่ตั้งไว้ ระบบจึงจบคลิปให้อัตโนมัติ',
  disk_low: 'พื้นที่ดิสก์ใกล้เต็ม ระบบจึงจบคลิปให้อัตโนมัติ',
  camera_disconnected: 'กล้องขาดการเชื่อมต่อ ระบบจึงจบคลิปและเก็บส่วนที่บันทึกได้ไว้',
}

export function describeAutoStopReason(reason) {
  return AUTO_STOP_REASONS[reason] ?? 'ระบบจบคลิปให้อัตโนมัติ'
}

const RECORD_SIGNATURES = {
  valid: { ok: true, text: '✓ ข้อมูลคลิปในฐานข้อมูลไม่ถูกแก้ไขนอกโปรแกรม (ลายเซ็นถูกต้อง)' },
  invalid: {
    ok: false,
    text: '✕ คำเตือน: ข้อมูลคลิปในฐานข้อมูลถูกแก้ไขนอกโปรแกรม (ลายเซ็นไม่ตรง)',
  },
  unsigned: { ok: true, text: 'ℹ︎ คลิปรุ่นเก่าที่บันทึกก่อนมีระบบลงนามข้อมูล' },
  unverifiable: {
    ok: false,
    text: '⚠︎ ตรวจลายเซ็นไม่ได้ เพราะกุญแจลงนามถูกเปลี่ยน (ดู audit log หัวข้อ key_rotated)',
  },
}

export function describeRecordSignature(status) {
  return RECORD_SIGNATURES[status] ?? { ok: false, text: '⚠︎ ไม่ทราบสถานะลายเซ็นของข้อมูลคลิป' }
}

export function describeAuditStatus(status) {
  if (!status || typeof status.entries !== 'number') {
    return { ok: false, text: 'ไม่สามารถอ่านผลการตรวจ audit log' }
  }
  if (!status.valid) {
    return {
      ok: false,
      text: `✕ audit log ถูกแก้ไขหรือลบบางรายการ (พบความผิดปกติที่รายการ #${status.firstInvalidId ?? '?'})`,
    }
  }
  const note =
    status.unverifiableEntries > 0
      ? ` · ${status.unverifiableEntries} รายการลงนามด้วยกุญแจเดิมที่ถูกเปลี่ยน`
      : ''
  return { ok: true, text: `✓ audit log ต่อเนื่องครบ ${status.entries} รายการ${note}` }
}

export function formatMaxRecording(minutes) {
  if (minutes === undefined || minutes === null || minutes === '') return ''
  const value = Number(minutes)
  if (!Number.isFinite(value) || value <= 0) return 'ไม่จำกัดเวลา'
  return `สูงสุด ${value} นาที/คลิป`
}

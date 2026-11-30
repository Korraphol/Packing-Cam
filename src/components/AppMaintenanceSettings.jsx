import { useState } from 'react'
import { describeUninstallMethod } from '../lib/maintenance.js'

export default function AppMaintenanceSettings({
  appVersion,
  uninstallMethod,
  recording,
  saving,
  onLaunchUninstall,
}) {
  const [confirmUninstall, setConfirmUninstall] = useState(false)
  const [uninstalling, setUninstalling] = useState(false)
  const [uninstallStatus, setUninstallStatus] = useState('')
  const [uninstallError, setUninstallError] = useState('')

  const busy = recording || saving || uninstalling

  async function handleConfirmUninstall() {
    setUninstalling(true)
    setUninstallError('')
    setUninstallStatus('')
    try {
      const msg = await onLaunchUninstall()
      setUninstallStatus(msg || 'กำลังเปิดตัวถอนการติดตั้ง...')
      setConfirmUninstall(false)
    } catch (err) {
      setUninstallError(err.message)
    } finally {
      setUninstalling(false)
    }
  }

  return (
    <section className="maintenance-settings">
      <div className="work-site-head">
        <h3>การอัปเกรดและถอนการติดตั้ง</h3>
        <span className="version-pill">{appVersion ? `v${appVersion}` : '—'}</span>
      </div>

      <div className="maintenance-block">
        <p className="maintenance-title">การอัปเดตเวอร์ชัน (ติดตั้งทับ)</p>
        <p className="work-site-hint">
          ดาวน์โหลดตัวติดตั้งเวอร์ชันใหม่ (.exe หรือ .msi) จาก GitHub Releases แล้วรันติดตั้งทับได้เลย
          ค่าตั้งค่า ไฟล์วิดีโอ (.mp4) และฐานข้อมูลประวัติคลิปจะยังคงอยู่ครบ
        </p>
      </div>

      <div className="maintenance-block">
        <div className="maintenance-row">
          <div>
            <p className="maintenance-title">ถอนการติดตั้งโปรแกรม (Uninstall)</p>
            <p className="work-site-hint">
              วิธี: {describeUninstallMethod(uninstallMethod)} · ไฟล์วิดีโอ (.mp4) และฐานข้อมูลประวัติคลิปจะไม่ถูกลบ
            </p>
          </div>
          {!confirmUninstall && (
            <button
              type="button"
              className="danger small"
              disabled={busy}
              onClick={() => {
                setUninstallError('')
                setUninstallStatus('')
                setConfirmUninstall(true)
              }}
            >
              ถอนการติดตั้ง
            </button>
          )}
        </div>

        {confirmUninstall && (
          <div className="uninstall-confirm">
            <p>
              ยืนยันการเปิดตัวถอนการติดตั้ง Packing Cam? โปรแกรมจะปิดตัวเองเพื่อถอนการติดตั้ง
              (ไฟล์วิดีโอและฐานข้อมูลจะยังคงอยู่)
            </p>
            <div className="work-site-actions">
              <button
                type="button"
                className="danger small"
                disabled={busy}
                onClick={() => void handleConfirmUninstall()}
              >
                {uninstalling ? 'กำลังเปิด...' : 'ยืนยันถอนการติดตั้ง'}
              </button>
              <button
                type="button"
                className="secondary small"
                disabled={uninstalling}
                onClick={() => setConfirmUninstall(false)}
              >
                ยกเลิก
              </button>
            </div>
          </div>
        )}

        {uninstallStatus && <p className="work-site-ok">{uninstallStatus}</p>}
        {uninstallError && <p className="result result-error">{uninstallError}</p>}
      </div>
    </section>
  )
}

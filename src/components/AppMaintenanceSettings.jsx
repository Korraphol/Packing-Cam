import { useState } from 'react'
import {
  describeUninstallMethod,
  formatUpdateProgress,
} from '../lib/maintenance.js'

export default function AppMaintenanceSettings({
  appVersion,
  updaterConfigured,
  uninstallMethod,
  recording,
  saving,
  updateInfo,
  checkingUpdate,
  updating,
  updateProgress,
  updateError,
  onCheckUpdate,
  onInstallUpdate,
  onLaunchUninstall,
}) {
  const [confirmUninstall, setConfirmUninstall] = useState(false)
  const [uninstalling, setUninstalling] = useState(false)
  const [uninstallStatus, setUninstallStatus] = useState('')
  const [uninstallError, setUninstallError] = useState('')

  const progressText = formatUpdateProgress(updateProgress)
  const busy = recording || saving || updating || uninstalling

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
        <h3>อัปเดตเวอร์ชันและถอนการติดตั้ง</h3>
        <span className="version-pill">v{appVersion || '1.0.6'}</span>
      </div>

      <div className="maintenance-block">
        <div className="maintenance-row">
          <span className="maintenance-label">
            {updaterConfigured
              ? 'ตรวจสอบอัปเดตจาก GitHub Releases'
              : 'ยังไม่ได้ตั้งค่า Public Key สำหรับอัปเดตอัตโนมัติ'}
          </span>
          <button
            type="button"
            className="secondary small"
            disabled={checkingUpdate || updating}
            onClick={onCheckUpdate}
          >
            {checkingUpdate ? 'กำลังตรวจ...' : 'ตรวจหาอัปเดต'}
          </button>
        </div>

        {updateInfo && !updateInfo.available && (
          <p className="work-site-ok">
            โปรแกรมเป็นเวอร์ชันล่าสุดแล้ว (v{updateInfo.currentVersion})
          </p>
        )}

        {updateInfo?.available && (
          <div className="update-available-box">
            <div className="maintenance-row">
              <strong>พบเวอร์ชันใหม่ v{updateInfo.version}</strong>
              {updateInfo.date && <span className="muted-mini">{updateInfo.date}</span>}
            </div>
            {updateInfo.body && <p className="update-notes">{updateInfo.body}</p>}
            <div className="work-site-actions">
              <button
                type="button"
                className="primary small"
                disabled={busy}
                onClick={onInstallUpdate}
              >
                {updating ? 'กำลังอัปเดต...' : `อัปเดตเป็น v${updateInfo.version}`}
              </button>
            </div>
          </div>
        )}

        {updating && progressText && (
          <div className="update-progress-wrap">
            <p className="work-site-hint">{progressText}</p>
            {typeof updateProgress?.percent === 'number' && (
              <div className="update-progress-bar">
                <div
                  className="update-progress-fill"
                  style={{ width: `${updateProgress.percent}%` }}
                />
              </div>
            )}
          </div>
        )}

        {updateError && <p className="result result-error">{updateError}</p>}
      </div>

      <div className="maintenance-block maintenance-uninstall">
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

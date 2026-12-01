import { useState } from 'react'
import { verifyAuditLog } from '../lib/api.js'
import { describeUninstallMethod } from '../lib/maintenance.js'
import { describeAuditStatus } from '../lib/recordingStatus.js'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'
import { FormMessage, SettingRow, SettingsGroup } from './SettingsLayout.jsx'

export default function AppMaintenanceSettings({
  appVersion,
  uninstallMethod,
  recording,
  saving,
  onLaunchUninstall,
  recoveredFiles = 0,
  videoDir = '',
  logDir = '',
  onOpenLicense,
}) {
  const [confirmUninstall, setConfirmUninstall] = useState(false)
  const [uninstalling, setUninstalling] = useState(false)
  const [uninstallMessage, setUninstallMessage] = useState(null)
  const [auditChecking, setAuditChecking] = useState(false)
  const [auditResult, setAuditResult] = useState(null)

  const busy = recording || saving || uninstalling

  async function handleVerifyAudit() {
    setAuditChecking(true)
    try {
      setAuditResult(describeAuditStatus(await verifyAuditLog()))
    } catch (err) {
      setAuditResult({ ok: false, tone: 'error', text: err.message })
    } finally {
      setAuditChecking(false)
    }
  }

  async function handleConfirmUninstall() {
    setUninstalling(true)
    setUninstallMessage(null)
    try {
      const msg = await onLaunchUninstall()
      setUninstallMessage({ tone: 'success', text: msg || 'กำลังเปิดตัวถอนการติดตั้ง...' })
      setConfirmUninstall(false)
    } catch (err) {
      setUninstallMessage({ tone: 'error', text: err.message })
    } finally {
      setUninstalling(false)
    }
  }

  const recoveredDir = videoDir ? `${videoDir}\\recovered` : 'recovered'

  return (
    <>
      <SettingsGroup
        id="integrity"
        icon="shield"
        title="ความถูกต้องของข้อมูล"
        description="ทุกคลิปถูกลงนามในฐานข้อมูล และการบันทึก/ปักหมุด/ส่งออก/ลบ ถูกเก็บใน audit log"
      >
        <SettingRow
          title="ตรวจสอบ audit log"
          description="ตรวจว่าประวัติการทำงานต่อเนื่องครบ และไม่ถูกแก้ไขนอกโปรแกรม"
        >
          <button
            type="button"
            className="btn"
            disabled={auditChecking}
            onClick={() => void handleVerifyAudit()}
          >
            <Icon name="shield" size={15} />
            {auditChecking ? 'กำลังตรวจ...' : 'ตรวจ audit log'}
          </button>
        </SettingRow>
        {(auditResult || recoveredFiles > 0) && (
          <div className="setting-row-messages">
            {auditResult && <InfoBar tone={auditResult.tone}>{auditResult.text}</InfoBar>}
            {recoveredFiles > 0 && (
              <InfoBar tone="warning" title={`พบไฟล์คลิปที่กู้คืน ${recoveredFiles} ไฟล์`}>
                จากการบันทึกที่ไม่สมบูรณ์ ในโฟลเดอร์ <code className="selectable">{recoveredDir}</code>{' '}
                — ตรวจสอบและสำรองไว้ก่อนครบระยะเก็บรักษา
              </InfoBar>
            )}
          </div>
        )}
        {logDir && (
          <SettingRow title="ไฟล์ log สำหรับตรวจปัญหา" stacked>
            <code className="path-text selectable">{logDir}</code>
          </SettingRow>
        )}
      </SettingsGroup>

      <SettingsGroup
        id="about"
        icon="info"
        title="เกี่ยวกับโปรแกรม"
        aside={<span className="tag">{appVersion ? `v${appVersion}` : '—'}</span>}
      >
        <SettingRow
          title="Packing Cam · Desktop Edition"
          description="© 2026 Korraphol Dararattanasilp · All rights reserved"
        >
          <button type="button" className="btn" onClick={onOpenLicense}>
            <Icon name="document" size={15} />
            ข้อตกลงการใช้งาน
          </button>
        </SettingRow>
        <SettingRow
          title="อัปเดตเวอร์ชัน"
          description="ดาวน์โหลดตัวติดตั้งเวอร์ชันใหม่ (.exe หรือ .msi) จาก GitHub Releases แล้วติดตั้งทับได้เลย — ค่าตั้งค่า ไฟล์วิดีโอ และฐานข้อมูลประวัติคลิปยังอยู่ครบ"
        />
        <SettingRow
          title="ถอนการติดตั้ง"
          description={`วิธี: ${describeUninstallMethod(uninstallMethod)} · ไฟล์วิดีโอ (.mp4) และฐานข้อมูลประวัติคลิปจะไม่ถูกลบ`}
        >
          {!confirmUninstall && (
            <button
              type="button"
              className="btn btn-danger-outline"
              disabled={busy}
              onClick={() => {
                setUninstallMessage(null)
                setConfirmUninstall(true)
              }}
            >
              ถอนการติดตั้ง...
            </button>
          )}
        </SettingRow>
        {(confirmUninstall || uninstallMessage) && (
          <div className="setting-row-messages">
            {confirmUninstall && (
              <InfoBar
                tone="error"
                title="ยืนยันการถอนการติดตั้ง Packing Cam?"
                action={
                  <div className="toolbar-group">
                    <button
                      type="button"
                      className="btn btn-danger btn-sm"
                      disabled={busy}
                      onClick={() => void handleConfirmUninstall()}
                    >
                      {uninstalling ? 'กำลังเปิด...' : 'ยืนยัน'}
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={uninstalling}
                      onClick={() => setConfirmUninstall(false)}
                    >
                      ยกเลิก
                    </button>
                  </div>
                }
              >
                โปรแกรมจะปิดตัวเองเพื่อถอนการติดตั้ง (ไฟล์วิดีโอและฐานข้อมูลยังคงอยู่)
              </InfoBar>
            )}
            <FormMessage message={uninstallMessage} />
          </div>
        )}
      </SettingsGroup>
    </>
  )
}

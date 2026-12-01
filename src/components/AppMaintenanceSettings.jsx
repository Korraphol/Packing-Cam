import { useEffect, useState } from 'react'
import { setUpdateSettings, verifyAuditLog } from '../lib/api.js'
import { formatBytes } from '../lib/format.js'
import { describeUninstallMethod } from '../lib/maintenance.js'
import { describeAuditStatus } from '../lib/recordingStatus.js'
import { describeUpdateProgress, summarizeReleaseNotes } from '../lib/updateStatus.js'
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
  updateInfo = null,
  updateChecking = false,
  updating = false,
  updateProgress = null,
  updateMessage = null,
  updateCheckedManually = false,
  updateRepo = '',
  hasUpdateToken = false,
  onRuntimeInfo,
  onCheckForUpdate,
  onInstallUpdate,
}) {
  const [confirmUninstall, setConfirmUninstall] = useState(false)
  const [uninstalling, setUninstalling] = useState(false)
  const [uninstallMessage, setUninstallMessage] = useState(null)
  const [auditChecking, setAuditChecking] = useState(false)
  const [auditResult, setAuditResult] = useState(null)
  const [repoInput, setRepoInput] = useState(updateRepo || 'Korraphol/Packing-Cam')
  const [tokenInput, setTokenInput] = useState('')
  const [sourceSaving, setSourceSaving] = useState(false)
  const [sourceMessage, setSourceMessage] = useState(null)

  useEffect(() => {
    setRepoInput(updateRepo || 'Korraphol/Packing-Cam')
  }, [updateRepo])

  const busy = recording || saving || uninstalling || updating || sourceSaving
  const progressDisplay = updating ? describeUpdateProgress(updateProgress) : null
  const notesSummary = updateInfo?.releaseNotes
    ? summarizeReleaseNotes(updateInfo.releaseNotes, 4)
    : ''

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

  async function handleSaveUpdateSource(event) {
    event.preventDefault()
    setSourceSaving(true)
    setSourceMessage(null)
    try {
      const next = await setUpdateSettings({
        repo: repoInput.trim(),
        token: tokenInput.trim() || null,
        clearToken: false,
      })
      onRuntimeInfo?.(next)
      setRepoInput(next.updateRepo || 'Korraphol/Packing-Cam')
      setTokenInput('')
      setSourceMessage({
        tone: 'success',
        text: next.hasUpdateToken
          ? 'บันทึกแหล่งอัปเดตและ Token (เข้ารหัส DPAPI) แล้ว'
          : 'บันทึกแหล่งอัปเดตแล้ว',
      })
    } catch (err) {
      setSourceMessage({ tone: 'error', text: err.message })
    } finally {
      setSourceSaving(false)
    }
  }

  async function handleClearUpdateToken() {
    setSourceSaving(true)
    setSourceMessage(null)
    try {
      const next = await setUpdateSettings({ clearToken: true })
      onRuntimeInfo?.(next)
      setTokenInput('')
      setSourceMessage({ tone: 'info', text: 'ล้าง GitHub Token แล้ว' })
    } catch (err) {
      setSourceMessage({ tone: 'error', text: err.message })
    } finally {
      setSourceSaving(false)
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
          description="© 2026 Korraphol Dararattanasilp · Open Source (MIT License)"
        >
          <button type="button" className="btn" onClick={onOpenLicense}>
            <Icon name="document" size={15} />
            ข้อตกลงการใช้งาน
          </button>
        </SettingRow>
        <SettingRow
          title="อัปเดตเวอร์ชัน"
          description="ตรวจหาเวอร์ชันใหม่จาก GitHub Releases, ตรวจ SHA-256 และติดตั้งทับอัตโนมัติ (ค่าตั้งค่า ไฟล์วิดีโอ และฐานข้อมูลยังอยู่ครบ)"
        >
          <div className="toolbar-group">
            <button
              type="button"
              className="btn"
              disabled={updateChecking || updating}
              onClick={() => onCheckForUpdate?.()}
            >
              <Icon name="refresh" size={15} />
              {updateChecking ? 'กำลังตรวจ...' : 'ตรวจหาอัปเดต'}
            </button>
            {updateInfo?.updateAvailable && (
              <button
                type="button"
                className="btn btn-accent"
                disabled={busy}
                onClick={() => onInstallUpdate?.()}
              >
                <Icon name="save" size={15} />
                {updating
                  ? 'กำลังอัปเดต...'
                  : `อัปเดตเลย (v${updateInfo.latestVersion})`}
              </button>
            )}
          </div>
        </SettingRow>
        {(progressDisplay || updateInfo || updateMessage) && (
          <div className="setting-row-messages">
            {progressDisplay && (
              <div className="update-progress">
                <div className="update-progress-head">
                  <span>{progressDisplay.text}</span>
                </div>
                <progress
                  className="update-progress-bar"
                  max={100}
                  value={progressDisplay.percent ?? undefined}
                  aria-label={progressDisplay.text}
                />
              </div>
            )}
            {!updating && updateInfo?.updateAvailable && (
              <InfoBar
                tone="info"
                title={`พบเวอร์ชันใหม่ v${updateInfo.latestVersion} (${updateInfo.installerKind === 'msi' ? 'MSI' : 'NSIS'} · ${formatBytes(updateInfo.installerSize)})`}
              >
                {notesSummary ? (
                  <pre className="update-notes-preview">{notesSummary}</pre>
                ) : (
                  'กดปุ่ม "อัปเดตเลย" เพื่อดาวน์โหลด ตรวจ SHA-256 และติดตั้งอัตโนมัติ'
                )}
              </InfoBar>
            )}
            {!updating && updateCheckedManually && updateInfo && !updateInfo.updateAvailable && (
              <InfoBar tone="success">
                คุณใช้งานเวอร์ชันล่าสุดอยู่แล้ว (v{updateInfo.currentVersion})
              </InfoBar>
            )}
            <FormMessage message={updateMessage} />
          </div>
        )}
        <details className="update-source-config">
          <summary className="update-source-summary">
            <span>แหล่งอัปเดต (สำหรับ GitHub Repo แบบส่วนตัว)</span>
            {hasUpdateToken && <span className="tag">ตั้งค่า Token แล้ว</span>}
          </summary>
          <form className="update-source-form" onSubmit={(event) => void handleSaveUpdateSource(event)}>
            <label className="update-source-field" htmlFor="update-repo-input">
              <span className="update-source-label">GitHub Repository (owner/repo)</span>
              <input
                id="update-repo-input"
                className="input mono"
                value={repoInput}
                disabled={busy}
                onChange={(event) => {
                  setRepoInput(event.target.value)
                  setSourceMessage(null)
                }}
                placeholder="Korraphol/Packing-Cam"
                autoComplete="off"
                spellCheck={false}
              />
            </label>
            <label className="update-source-field" htmlFor="update-token-input">
              <span className="update-source-label">GitHub Token (สิทธิ์ Contents: Read — เฉพาะ Repo ส่วนตัว)</span>
              <input
                id="update-token-input"
                type="password"
                className="input mono"
                value={tokenInput}
                disabled={busy}
                onChange={(event) => {
                  setTokenInput(event.target.value)
                  setSourceMessage(null)
                }}
                placeholder={
                  hasUpdateToken
                    ? 'บันทึก Token ไว้แล้ว (เว้นว่างหากไม่เปลี่ยน)'
                    : 'github_pat_... (เว้นว่างได้หาก Repo เป็น Public)'
                }
                autoComplete="new-password"
                spellCheck={false}
              />
            </label>
            <div className="toolbar-group">
              <button type="submit" className="btn btn-sm" disabled={busy}>
                <Icon name="save" size={14} />
                {sourceSaving ? 'กำลังบันทึก...' : 'บันทึกแหล่งอัปเดต'}
              </button>
              {hasUpdateToken && (
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busy}
                  onClick={() => void handleClearUpdateToken()}
                >
                  ล้าง Token
                </button>
              )}
            </div>
            <p className="update-source-hint">
              หากใช้ Public Repository ไม่จำเป็นต้องใส่ Token · Token ที่บันทึกจะถูกเข้ารหัส DPAPI ต่อผู้ใช้ Windows และไม่แสดงกลับบนหน้าจอ
            </p>
            <FormMessage message={sourceMessage} />
          </form>
        </details>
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

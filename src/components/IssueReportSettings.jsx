import { useEffect, useState } from 'react'
import { exportLogs, setIssueReportSettings } from '../lib/api.js'
import { describeExportResult } from '../lib/issueReport.js'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'
import { FormMessage, SettingRow, SettingsGroup } from './SettingsLayout.jsx'

// Settings → "รายงานปัญหา": open the report dialog, and (admin) the destination repository,
// the GitHub token (Issues: write, stored with DPAPI) and privacy masking.
export default function IssueReportSettings({ runtimeInfo, onRuntimeInfo, onOpenReport }) {
  const savedRepo = runtimeInfo?.issueRepo || 'Korraphol/Packing-Cam'
  const hasToken = Boolean(runtimeInfo?.hasIssueToken)
  const redact = runtimeInfo?.issueRedact !== false
  const [repoInput, setRepoInput] = useState(savedRepo)
  const [tokenInput, setTokenInput] = useState('')
  const [saving, setSaving] = useState(false)
  const [message, setMessage] = useState(null)
  const [exporting, setExporting] = useState(false)
  const [exportMessage, setExportMessage] = useState(null)

  useEffect(() => {
    setRepoInput(savedRepo)
  }, [savedRepo])

  async function apply(changes, successText) {
    setSaving(true)
    setMessage(null)
    try {
      const next = await setIssueReportSettings(changes)
      onRuntimeInfo?.(next)
      setMessage({ tone: 'success', text: successText })
      return true
    } catch (err) {
      setMessage({ tone: 'error', text: err.message })
      return false
    } finally {
      setSaving(false)
    }
  }

  async function handleExport() {
    setExporting(true)
    setExportMessage(null)
    try {
      const res = await exportLogs()
      if (res) setExportMessage({ tone: 'success', text: describeExportResult(res) })
    } catch (err) {
      setExportMessage({ tone: 'error', text: err.message })
    } finally {
      setExporting(false)
    }
  }

  async function handleSave(event) {
    event.preventDefault()
    const changes = {}
    const repo = repoInput.trim()
    if (repo && repo !== savedRepo) changes.repo = repo
    if (tokenInput.trim()) changes.token = tokenInput.trim()
    if (!changes.repo && !changes.token) return
    if (await apply(changes, 'บันทึกการตั้งค่ารายงานปัญหาแล้ว')) setTokenInput('')
  }

  const dirty = (repoInput.trim() && repoInput.trim() !== savedRepo) || tokenInput.trim()

  return (
    <SettingsGroup
      id="report"
      icon="bug"
      title="รายงานปัญหา"
      description="ส่งปัญหาเข้า GitHub Issues พร้อม log การทำงานและข้อมูลเครื่อง · เมื่อโปรแกรมค้าง ปิดตัวเอง หรือเกิดข้อผิดพลาด จะมีหน้าต่างให้กดรายงานอัตโนมัติ"
      aside={hasToken ? <span className="tag">ตั้งค่า Token แล้ว</span> : null}
    >
      <SettingRow
        title="รายงานปัญหาตอนนี้"
        description={
          hasToken
            ? `ส่งเข้า ${savedRepo} โดยตรง`
            : 'ยังไม่ได้ตั้ง Token — จะบันทึกไฟล์รายงานและเปิดหน้า GitHub ให้ส่งเอง'
        }
      >
        <button type="button" className="btn" onClick={onOpenReport}>
          <Icon name="bug" size={15} />
          รายงานปัญหา...
        </button>
      </SettingRow>
      <SettingRow
        title="ดึง log ออกมาเป็นไฟล์"
        description="เลือกที่บันทึกเอง (เช่น Desktop หรือแฟลชไดรฟ์) ได้ไฟล์ .txt ที่มีข้อมูลเครื่องและ log ทั้งหมด สำหรับส่งต่อทาง LINE หรืออีเมล"
      >
        <button type="button" className="btn" disabled={exporting} onClick={() => void handleExport()}>
          <Icon name="save" size={15} />
          {exporting ? 'กำลังบันทึก...' : 'บันทึก log เป็นไฟล์...'}
        </button>
      </SettingRow>
      {exportMessage && (
        <div className="setting-row-messages">
          <InfoBar tone={exportMessage.tone} onDismiss={() => setExportMessage(null)}>
            <span className="selectable">{exportMessage.text}</span>
          </InfoBar>
        </div>
      )}
      <SettingRow
        title="ปิดบังข้อมูลส่วนตัวก่อนส่ง"
        description="ปิดบังเลขออเดอร์ ชื่อผู้บันทึก และชื่อผู้ใช้ Windows ใน log — ควรเปิดไว้เสมอเมื่อ repo เป็นสาธารณะ (รหัสผ่านและ Token ถูกปิดบังเสมอ)"
      >
        <label className="report-check" htmlFor="issue-redact-toggle">
          <input
            id="issue-redact-toggle"
            type="checkbox"
            checked={redact}
            disabled={saving}
            onChange={(event) =>
              void apply(
                { redact: event.target.checked },
                event.target.checked ? 'เปิดการปิดบังข้อมูลแล้ว' : 'ปิดการปิดบังข้อมูลแล้ว',
              )
            }
          />
          <span>{redact ? 'เปิด' : 'ปิด'}</span>
        </label>
      </SettingRow>
      <details className="update-source-config">
        <summary className="update-source-summary">
          <span>ปลายทางและ GitHub Token (สำหรับผู้ดูแลระบบ)</span>
        </summary>
        <form className="update-source-form" onSubmit={(event) => void handleSave(event)}>
          <label className="update-source-field" htmlFor="issue-repo-input">
            <span className="update-source-label">GitHub Repository ที่รับรายงาน (owner/repo)</span>
            <input
              id="issue-repo-input"
              className="input mono"
              value={repoInput}
              disabled={saving}
              onChange={(event) => {
                setRepoInput(event.target.value)
                setMessage(null)
              }}
              autoComplete="off"
              spellCheck={false}
            />
          </label>
          <label className="update-source-field" htmlFor="issue-token-input">
            <span className="update-source-label">
              GitHub Token (fine-grained · เฉพาะ repo นี้ · สิทธิ์ Issues: Read and write)
            </span>
            <input
              id="issue-token-input"
              type="password"
              className="input mono"
              value={tokenInput}
              disabled={saving}
              onChange={(event) => {
                setTokenInput(event.target.value)
                setMessage(null)
              }}
              placeholder={hasToken ? 'บันทึก Token ไว้แล้ว (เว้นว่างหากไม่เปลี่ยน)' : 'github_pat_...'}
              autoComplete="new-password"
              spellCheck={false}
            />
          </label>
          <div className="toolbar-group">
            <button type="submit" className="btn btn-sm" disabled={saving || !dirty}>
              <Icon name="save" size={14} />
              {saving ? 'กำลังบันทึก...' : 'บันทึก'}
            </button>
            {hasToken && (
              <button
                type="button"
                className="btn btn-sm"
                disabled={saving}
                onClick={() => void apply({ clearToken: true }, 'ล้าง Token รายงานปัญหาแล้ว')}
              >
                ล้าง Token
              </button>
            )}
          </div>
          <p className="update-source-hint">
            Token ถูกเข้ารหัส DPAPI ต่อผู้ใช้ Windows ในไฟล์ issue-token.bin และไม่แสดงกลับบนหน้าจอ ·
            ใช้ Token แยกจาก Token อัปเดต และให้สิทธิ์เฉพาะ Issues เท่านั้น
          </p>
          <FormMessage message={message} />
        </form>
      </details>
    </SettingsGroup>
  )
}

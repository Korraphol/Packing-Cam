import { useEffect, useState } from 'react'
import { exportLogs, setIssueReportSettings } from '../lib/api.js'
import {
  describeExportResult,
  describeIssueDeliveryStatus,
  describeIssueEndpointSource,
} from '../lib/issueReport.js'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'
import { FormMessage, SettingRow, SettingsGroup } from './SettingsLayout.jsx'

// Settings → "รายงานปัญหา": open the report dialog, and (admin) configure the relay
// endpoint, destination repository, optional GitHub token (DPAPI) and privacy masking.
export default function IssueReportSettings({ runtimeInfo, onRuntimeInfo, onOpenReport }) {
  const savedRepo = runtimeInfo?.issueRepo || 'Korraphol/Packing-Cam'
  const delivery = describeIssueDeliveryStatus(runtimeInfo)
  const { hasToken, endpoint: savedEndpoint, endpointSource } = delivery
  const redact = runtimeInfo?.issueRedact !== false
  const [endpointInput, setEndpointInput] = useState(savedEndpoint)
  const [repoInput, setRepoInput] = useState(savedRepo)
  const [tokenInput, setTokenInput] = useState('')
  const [saving, setSaving] = useState(false)
  const [message, setMessage] = useState(null)
  const [exporting, setExporting] = useState(false)
  const [exportMessage, setExportMessage] = useState(null)

  useEffect(() => {
    setRepoInput(savedRepo)
  }, [savedRepo])

  useEffect(() => {
    setEndpointInput(savedEndpoint)
  }, [savedEndpoint])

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
    const endpoint = endpointInput.trim()
    const repo = repoInput.trim()
    if (endpoint && endpoint !== savedEndpoint) changes.endpoint = endpoint
    if (repo && repo !== savedRepo) changes.repo = repo
    if (tokenInput.trim()) changes.token = tokenInput.trim()
    if (!changes.endpoint && !changes.repo && !changes.token) return
    if (await apply(changes, 'บันทึกการตั้งค่ารายงานปัญหาแล้ว')) setTokenInput('')
  }

  const dirty = Boolean(
    (endpointInput.trim() && endpointInput.trim() !== savedEndpoint) ||
      (repoInput.trim() && repoInput.trim() !== savedRepo) ||
      tokenInput.trim(),
  )

  return (
    <SettingsGroup
      id="report"
      icon="bug"
      title="รายงานปัญหา"
      description="ส่งปัญหาเข้า GitHub Issues พร้อม log การทำงานและข้อมูลเครื่อง · เมื่อโปรแกรมค้าง ปิดตัวเอง หรือเกิดข้อผิดพลาด จะมีหน้าต่างให้กดรายงานอัตโนมัติ"
      aside={<span className="tag">{delivery.tag}</span>}
    >
      <SettingRow title="รายงานปัญหาตอนนี้" description={delivery.description}>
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
          <span>ตัวกลางส่งรายงาน ปลายทาง และ GitHub Token (สำหรับผู้ดูแลระบบ)</span>
        </summary>
        <form className="update-source-form" onSubmit={(event) => void handleSave(event)}>
          <label className="update-source-field" htmlFor="issue-endpoint-input">
            <span className="update-source-label">
              URL ตัวกลางส่งรายงาน (Issue Relay Endpoint · HTTPS) · แหล่งที่มา:{' '}
              {describeIssueEndpointSource(endpointSource)}
            </span>
            <input
              id="issue-endpoint-input"
              className="input mono"
              value={endpointInput}
              disabled={saving}
              onChange={(event) => {
                setEndpointInput(event.target.value)
                setMessage(null)
              }}
              placeholder="https://packing-cam-issue-relay.<your-subdomain>.workers.dev/v1/report"
              autoComplete="off"
              spellCheck={false}
            />
          </label>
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
              GitHub Token (ไม่บังคับ · ใช้แทนตัวกลาง · fine-grained สิทธิ์ Issues: Read and write)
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
            {endpointSource === 'config' && (
              <button
                type="button"
                className="btn btn-sm"
                disabled={saving}
                onClick={() =>
                  void apply({ clearEndpoint: true }, 'ล้าง URL ตัวกลางส่งรายงานที่ตั้งค่าเองแล้ว')
                }
              >
                ล้างค่ากำหนดเอง
              </button>
            )}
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
            หากมี URL ตัวกลางส่งรายงาน โปรแกรมจะส่งรายงานเข้า GitHub Issues อัตโนมัติโดยไม่ต้องตั้ง Token
            บนแต่ละเครื่อง · หากตั้ง GitHub Token ไว้จะใช้ส่งตรงแทนตัวกลาง (เข้ารหัส DPAPI ต่อผู้ใช้ Windows
            ในไฟล์ issue-token.bin และไม่แสดงกลับบนหน้าจอ)
          </p>
          <FormMessage message={message} />
        </form>
      </details>
    </SettingsGroup>
  )
}

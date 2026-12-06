import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import {
  dismissIncidents,
  exportLogs,
  openIssueReportLink,
  previewIssueReport,
  submitIssueReport,
} from '../lib/api.js'
import {
  PUBLIC_ISSUE_DISCLOSURE_TEXT,
  canSubmitIssueReport,
  createReportId,
  describeExportResult,
  describeReportKind,
  describeSubmitResult,
} from '../lib/issueReport.js'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'

/**
 * "รายงานปัญหา" dialog. Opened by the user (kind `manual`) or by the app after a crash,
 * hang, unclean exit or UI error (`incidents` non-empty, `auto`).
 *
 * `onClose(outcome)` — `later` (keep incidents for next time), `dismissed` (incidents
 * deleted) or `submitted`.
 */
export default function ReportIssueDialog({
  open,
  kind = 'manual',
  incidents = [],
  auto = false,
  hasToken = false,
  hasRelay = false,
  canSubmitDirectly,
  issueEndpoint = '',
  repo = '',
  redact = true,
  activeOrder = '',
  queuedOrder = '',
  getContext,
  onClose,
}) {
  const directSubmit =
    typeof canSubmitDirectly === 'boolean'
      ? canSubmitDirectly
      : Boolean(hasToken || hasRelay || issueEndpoint)
  const info = describeReportKind(kind)
  const [title, setTitle] = useState('')
  const [description, setDescription] = useState('')
  const [includeLogs, setIncludeLogs] = useState(true)
  const [publicConsent, setPublicConsent] = useState(false)
  const [sending, setSending] = useState(false)
  const [error, setError] = useState('')
  const [canFallback, setCanFallback] = useState(false)
  const [result, setResult] = useState(null)
  const [preview, setPreview] = useState({ open: false, loading: false, payload: null, error: '' })
  const [linkCopied, setLinkCopied] = useState(false)
  const [exporting, setExporting] = useState(false)
  const [exportMessage, setExportMessage] = useState(null)
  const cardRef = useRef(null)
  const titleRef = useRef(null)
  const onCloseRef = useRef(onClose)
  const busyRef = useRef(false)
  const resultRef = useRef(null)
  const previewReqSeqRef = useRef(0)
  const prevPreviewOpenRef = useRef(false)
  const buildRequestRef = useRef(null)
  const reportIdRef = useRef('')
  const incidentIds = incidents.map((item) => item.id)
  const incidentKey = incidentIds.join('|')
  const buildRequest = () => {
    const baseContext = typeof getContext === 'function' ? getContext() : {}
    const context = {
      ...baseContext,
      ...(activeOrder ? { activeOrder } : {}),
      ...(queuedOrder ? { queuedOrder } : {}),
    }
    return {
      kind,
      title: title.trim() || info.defaultTitle,
      description: description.trim(),
      includeLogs,
      incidentIds,
      reportId: reportIdRef.current,
      ...(activeOrder ? { activeOrder } : {}),
      ...(queuedOrder ? { queuedOrder } : {}),
      context,
    }
  }
  useLayoutEffect(() => {
    onCloseRef.current = onClose
    busyRef.current = sending || exporting
    resultRef.current = result
    buildRequestRef.current = buildRequest
  })

  // Fresh form every time the dialog opens.
  useEffect(() => {
    if (!open) return
    reportIdRef.current = createReportId()
    setTitle('')
    setDescription('')
    setIncludeLogs(true)
    setPublicConsent(false)
    setSending(false)
    setError('')
    setCanFallback(false)
    setResult(null)
    setPreview({ open: false, loading: false, payload: null, error: '' })
    setLinkCopied(false)
    setExporting(false)
    setExportMessage(null)
  }, [open])

  useEffect(() => {
    if (!open) return undefined
    const previouslyFocused = document.activeElement
    // A dialog that opened by itself must not grab barcode-scanner keystrokes into a text
    // field: focus the dialog itself; the user clicks a field to type.
    const focusFrame = requestAnimationFrame(() => {
      if (auto) cardRef.current?.focus()
      else titleRef.current?.focus()
    })
    const handleKeyDown = (event) => {
      if (event.key === 'Escape' && !busyRef.current) {
        event.preventDefault()
        onCloseRef.current?.(resultRef.current ? 'submitted' : 'later')
      }
    }
    window.addEventListener('keydown', handleKeyDown)
    return () => {
      cancelAnimationFrame(focusFrame)
      window.removeEventListener('keydown', handleKeyDown)
      if (previouslyFocused instanceof HTMLElement && previouslyFocused.isConnected) {
        previouslyFocused.focus()
      }
    }
  }, [open, auto])

  // Keep the preview in sync whenever the details panel is open and form inputs change.
  useEffect(() => {
    if (!open || !preview.open || result) {
      prevPreviewOpenRef.current = false
      return undefined
    }
    const justOpened = !prevPreviewOpenRef.current
    prevPreviewOpenRef.current = true
    const seq = ++previewReqSeqRef.current
    let cancelled = false

    const run = async () => {
      setPreview((prev) => (prev.open ? { ...prev, loading: true, error: '' } : prev))
      try {
        const res = await previewIssueReport(buildRequestRef.current())
        if (!cancelled && seq === previewReqSeqRef.current) {
          if (typeof res?.reportId === 'string' && res.reportId) {
            reportIdRef.current = res.reportId
          }
          setPreview((prev) =>
            prev.open ? { open: true, loading: false, payload: res, error: '' } : prev,
          )
        }
      } catch (err) {
        if (!cancelled && seq === previewReqSeqRef.current) {
          setPreview((prev) =>
            prev.open ? { open: true, loading: false, payload: null, error: err.message } : prev,
          )
        }
      }
    }

    if (justOpened) {
      void run()
      return () => {
        cancelled = true
      }
    }

    const timer = setTimeout(() => {
      void run()
    }, 300)
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [open, preview.open, result, title, description, includeLogs, kind, incidentKey, activeOrder, queuedOrder])

  if (!open) return null

  async function handleSubmit(mode = 'auto') {
    if (!canSubmitIssueReport({ sending, publicConsent })) return
    setSending(true)
    setError('')
    if (mode !== 'browser') setCanFallback(false)
    try {
      const res = await submitIssueReport(buildRequest(), mode)
      setCanFallback(false)
      setResult(res)
    } catch (err) {
      setError(err.message)
      setCanFallback((prev) => directSubmit && (mode !== 'browser' || prev))
    } finally {
      setSending(false)
    }
  }

  // Save the log as a file the user sends by hand; the dialog (and incidents) stay put.
  async function handleExport() {
    if (sending || exporting) return
    setExporting(true)
    setExportMessage(null)
    try {
      const res = await exportLogs({
        description: description.trim(),
        context: typeof getContext === 'function' ? getContext() : {},
      })
      if (res) setExportMessage({ tone: 'success', text: describeExportResult(res) })
    } catch (err) {
      setExportMessage({ tone: 'error', text: err.message })
    } finally {
      setExporting(false)
    }
  }

  async function handleDismiss() {
    if (sending) return
    try {
      if (incidentIds.length) await dismissIncidents(incidentIds)
    } catch {
      // Not fatal: the incident simply shows up again next time.
    }
    onClose?.('dismissed')
  }

  function togglePreview(nextOpen) {
    setPreview((prev) => (nextOpen ? { ...prev, open: true } : { ...prev, open: false, loading: false }))
  }

  async function handleCopyLink() {
    if (!result?.issueUrl) return
    try {
      await navigator.clipboard?.writeText(result.issueUrl)
      setLinkCopied(true)
      setTimeout(() => setLinkCopied(false), 2500)
    } catch {
      // The link stays selectable on screen.
    }
  }

  const destination = repo || 'Korraphol/Packing-Cam'

  return (
    <div
      className="modal-backdrop"
      role="presentation"
      onClick={(event) => {
        if (event.target === event.currentTarget && !sending && !auto) {
          onClose?.(result ? 'submitted' : 'later')
        }
      }}
    >
      <div
        ref={cardRef}
        className="modal-card report-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="report-dialog-title"
        tabIndex={-1}
      >
        <div className="modal-header">
          <div>
            <h2 id="report-dialog-title">{info.heading}</h2>
            <p className="modal-subtitle">ส่งเข้า GitHub Issues · {destination}</p>
          </div>
          <button
            type="button"
            className="btn btn-subtle btn-icon"
            title="ปิด (Esc)"
            aria-label="ปิด"
            disabled={sending}
            onClick={() => onClose?.(result ? 'submitted' : 'later')}
          >
            <Icon name="close" size={16} />
          </button>
        </div>

        <div className="report-dialog-body">
          {result ? (
            <>
              <InfoBar tone="success" title="ส่งรายงานแล้ว">
                {describeSubmitResult(result)}
              </InfoBar>
              {result.warning && <InfoBar tone="warning">{result.warning}</InfoBar>}
              {result.issueUrl && (
                <div className="report-link-row">
                  <code className="selectable">{result.issueUrl}</code>
                  <div className="toolbar-group">
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => void openIssueReportLink(result.issueUrl).catch((err) => setError(err.message))}
                    >
                      <Icon name="globe" size={14} />
                      เปิดใน GitHub
                    </button>
                    <button type="button" className="btn btn-sm" onClick={() => void handleCopyLink()}>
                      {linkCopied ? 'คัดลอกแล้ว' : 'คัดลอกลิงก์'}
                    </button>
                  </div>
                </div>
              )}
              {error && <InfoBar tone="error">{error}</InfoBar>}
            </>
          ) : (
            <>
              <InfoBar tone={info.tone}>{info.intro}</InfoBar>

              <InfoBar tone="warning" title="แจ้งเตือนความเป็นส่วนตัว">
                {PUBLIC_ISSUE_DISCLOSURE_TEXT} — กรุณาอย่าพิมพ์ชื่อลูกค้า ที่อยู่ เบอร์โทร หรือรหัสผ่านลงในช่องข้อความ
              </InfoBar>

              {incidents.length > 0 && (
                <ul className="report-incidents" aria-label="เหตุการณ์ที่ตรวจพบ">
                  {incidents.map((item) => (
                    <li key={item.id}>
                      <span className="report-incident-time">
                        {formatIncidentTime(item.occurredAt)}
                      </span>
                      <span className="selectable">{item.summary}</span>
                    </li>
                  ))}
                </ul>
              )}

              <label className="report-field" htmlFor="report-title">
                <span className="report-label">หัวข้อ</span>
                <input
                  id="report-title"
                  ref={titleRef}
                  className="input"
                  value={title}
                  maxLength={120}
                  disabled={sending}
                  placeholder={info.defaultTitle || 'เช่น กดจบคลิปแล้วโปรแกรมค้าง'}
                  autoComplete="off"
                  onChange={(event) => setTitle(event.target.value)}
                />
              </label>
              <label className="report-field" htmlFor="report-description">
                <span className="report-label">เกิดอะไรขึ้น / ตอนนั้นกำลังทำอะไรอยู่</span>
                <textarea
                  id="report-description"
                  className="input report-textarea"
                  value={description}
                  maxLength={5000}
                  rows={5}
                  disabled={sending}
                  placeholder="เช่น สแกนออเดอร์แล้วภาพกล้องค้าง กดจบคลิปไม่ได้ ต้องปิดโปรแกรมจาก Task Manager"
                  onChange={(event) => setDescription(event.target.value)}
                />
              </label>

              <label className="report-check" htmlFor="report-include-logs">
                <input
                  id="report-include-logs"
                  type="checkbox"
                  checked={includeLogs}
                  disabled={sending}
                  onChange={(event) => setIncludeLogs(event.target.checked)}
                />
                <span>แนบ log การทำงานของโปรแกรม (แนะนำ)</span>
              </label>

              <p className="report-note">
                แนบให้อัตโนมัติ: ชื่อเครื่อง ยี่ห้อ/รุ่น CPU RAM เวอร์ชัน Windows และ WebView2,
                เวอร์ชันโปรแกรม สถานะกล้อง และ log ล่าสุด
                {redact
                  ? ' — เลขออเดอร์ ชื่อผู้บันทึก และชื่อผู้ใช้ Windows จะถูกปิดบังก่อนส่ง'
                  : ' — ไม่ได้เปิดการปิดบังข้อมูล (เหมาะกับ repo ส่วนตัวเท่านั้น)'}
                {directSubmit
                  ? hasToken
                    ? ' · ส่งตรงเข้า GitHub Issues ทันทีผ่าน Token ที่ตั้งค่าไว้'
                    : ' · ส่งตรงเข้า GitHub Issues อัตโนมัติ ไม่ต้องตั้งค่า Token'
                  : ' · ยังไม่ได้ตั้งค่าตัวกลางส่งรายงานหรือ Token จึงจะบันทึกไฟล์รายงานและเปิดหน้า GitHub ให้แนบไฟล์และกดส่งเอง'}
              </p>

              <div className="report-export-row">
                <span className="report-note">
                  ไม่สะดวกส่งเข้า GitHub? บันทึก log ทั้งหมดเป็นไฟล์ แล้วส่งต่อเองทาง LINE หรืออีเมล
                </span>
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={sending || exporting}
                  onClick={() => void handleExport()}
                >
                  <Icon name="save" size={14} />
                  {exporting ? 'กำลังบันทึก...' : 'บันทึก log เป็นไฟล์...'}
                </button>
              </div>
              {exportMessage && (
                <InfoBar tone={exportMessage.tone} onDismiss={() => setExportMessage(null)}>
                  <span className="selectable">{exportMessage.text}</span>
                </InfoBar>
              )}

              <details
                className="report-preview"
                open={preview.open}
                onToggle={(event) => {
                  if (event.currentTarget.open !== preview.open) {
                    togglePreview(event.currentTarget.open)
                  }
                }}
              >
                <summary>ดูข้อมูลทั้งหมดที่จะส่ง</summary>
                {preview.loading && (
                  <p className="report-note">
                    {preview.payload ? 'กำลังอัปเดตตัวอย่างข้อมูล...' : 'กำลังรวบรวมข้อมูล...'}
                  </p>
                )}
                {preview.error && <InfoBar tone="error">{preview.error}</InfoBar>}
                {preview.payload && (
                  <div className="report-preview-payload">
                    <div className="report-preview-meta">
                      <div>
                        <strong>หัวข้อที่ส่งจริง:</strong>{' '}
                        <span className="selectable">{preview.payload.title}</span>
                      </div>
                      <div>
                        <strong>ปลายทาง:</strong> {preview.payload.repo || destination} ·{' '}
                        <strong>ปิดบังข้อมูล:</strong> {preview.payload.redact ? 'เปิด' : 'ปิด'}
                        {preview.payload.commentCount > 0
                          ? ` · ความคิดเห็น log เพิ่มเติม: ${preview.payload.commentCount}`
                          : ''}
                      </div>
                      <div className="mono">
                        <strong>reportId:</strong>{' '}
                        <span className="selectable">{preview.payload.reportId || reportIdRef.current}</span>
                      </div>
                    </div>
                    <pre className="report-preview-text selectable">{preview.payload.text}</pre>
                  </div>
                )}
              </details>

              <label className="report-check report-consent" htmlFor="report-public-consent">
                <input
                  id="report-public-consent"
                  type="checkbox"
                  checked={publicConsent}
                  disabled={sending}
                  onChange={(event) => setPublicConsent(event.target.checked)}
                />
                <span>
                  รับทราบว่า{PUBLIC_ISSUE_DISCLOSURE_TEXT} และตรวจสอบแล้วว่าไม่มีข้อมูลส่วนบุคคลที่ไม่ต้องการเผยแพร่
                </span>
              </label>

              {error && (
                <InfoBar
                  tone="error"
                  title="ส่งรายงานไม่สำเร็จ"
                  action={
                    canFallback ? (
                      <button
                        type="button"
                        className="btn btn-sm"
                        disabled={!canSubmitIssueReport({ sending, publicConsent })}
                        onClick={() => void handleSubmit('browser')}
                      >
                        ส่งผ่านเว็บเบราว์เซอร์แทน
                      </button>
                    ) : null
                  }
                >
                  {error}
                </InfoBar>
              )}
            </>
          )}
        </div>

        <div className="modal-footer">
          {result ? (
            <button type="button" className="btn btn-accent" onClick={() => onClose?.('submitted')}>
              เสร็จสิ้น
            </button>
          ) : (
            <>
              {incidents.length > 0 && (
                <button
                  type="button"
                  className="btn btn-subtle report-footer-left"
                  disabled={sending}
                  onClick={() => void handleDismiss()}
                >
                  ไม่ต้องรายงาน
                </button>
              )}
              <button type="button" className="btn" disabled={sending} onClick={() => onClose?.('later')}>
                {incidents.length > 0 ? 'ไว้ทีหลัง' : 'ยกเลิก'}
              </button>
              <button
                type="button"
                className="btn btn-accent"
                disabled={!canSubmitIssueReport({ sending, publicConsent })}
                onClick={() => void handleSubmit('auto')}
              >
                <Icon name={directSubmit ? 'send' : 'globe'} size={15} />
                {sending ? 'กำลังส่ง...' : directSubmit ? 'ส่งรายงาน' : 'ส่งผ่าน GitHub'}
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  )
}

function formatIncidentTime(iso) {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  return date.toLocaleString('th-TH', {
    day: 'numeric',
    month: 'short',
    hour: '2-digit',
    minute: '2-digit',
  })
}

import { useState } from 'react'
import { openWorkWindow } from '../lib/api.js'
import { isAllowedWorkHost, isEflowUrl, normalizeUrl } from '../lib/workUrl.js'

export default function BrowserPanel({ url = '', allowedHosts = [] }) {
  const [windowError, setWindowError] = useState('')
  const [opening, setOpening] = useState(false)
  const frameUrl = url ? normalizeUrl(url) : ''
  const hostAllowed = Boolean(
    frameUrl && (!allowedHosts.length || isAllowedWorkHost(frameUrl, allowedHosts)),
  )
  const isEflow = Boolean(frameUrl && isEflowUrl(frameUrl))

  async function handleOpenWorkWindow() {
    if (!frameUrl) return
    setWindowError('')
    setOpening(true)
    try {
      await openWorkWindow(frameUrl)
    } catch (err) {
      setWindowError(err.message)
    } finally {
      setOpening(false)
    }
  }

  return (
    <section className="card browser-panel">
      <div className="browser-bar">
        <div className="browser-url" title={frameUrl || 'ยังไม่ได้ตั้งค่าลิงก์เว็บงาน'}>
          {frameUrl || 'ยังไม่ได้ตั้งค่าลิงก์เว็บงาน — เปิดแท็บ "ตั้งค่า" ด้านขวาเพื่อใส่ URL'}
        </div>
        <div className="browser-actions">
          {frameUrl && (
            <button
              type="button"
              className="primary small"
              disabled={opening || !hostAllowed}
              onClick={handleOpenWorkWindow}
            >
              {opening ? 'กำลังเปิด...' : 'เปิดหน้าต่างเว็บงาน'}
            </button>
          )}
        </div>
      </div>

      {windowError && <p className="result result-error">{windowError}</p>}

      <div className="browser-frame">
        <div className="browser-empty">
          <p className="browser-empty-title">หน้าต่างเว็บงานแยกแบบปลอดภัย (Unprivileged HTTPS)</p>
          {frameUrl ? (
            <>
              <p className="muted">
                เพื่อความปลอดภัย (Strict CSP / แยกสิทธิ์ IPC) ระบบงานจะเปิดในหน้าต่าง{' '}
                <strong>work-site</strong> แยกต่างหาก โดยคุกกี้และเซสชัน{' '}
                {isEflow ? 'EFLOW' : 'HTTPS'} จะทำงานแบบ first-party เต็มรูปแบบ
              </p>
              {!hostAllowed && (
                <p className="result result-error">
                  URL ปัจจุบันไม่อยู่ใน allowlist ({allowedHosts.join(', ')})
                </p>
              )}
              <div className="browser-empty-actions">
                <button
                  type="button"
                  className="primary"
                  disabled={opening || !hostAllowed}
                  onClick={handleOpenWorkWindow}
                >
                  {isEflow ? 'เปิดหน้าต่าง EFLOW' : 'เปิดหน้าต่างเว็บงาน'}
                </button>
              </div>
            </>
          ) : (
            <p className="muted">
              ไปที่แท็บ <strong>ตั้งค่า</strong> → <strong>ลิงก์เว็บงาน</strong> เพื่อบันทึก URL
              ที่ใช้งานประจำ (ต้องเป็น https:// ตาม allowlist)
            </p>
          )}
        </div>
      </div>
    </section>
  )
}

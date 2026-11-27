import { useEffect, useRef, useState } from 'react'
import { openWorkWindow } from '../lib/api.js'
import { isEflowUrl, normalizeUrl } from '../lib/workUrl.js'

export default function BrowserPanel({ url = '' }) {
  const [reloadKey, setReloadKey] = useState(0)
  const [fullscreen, setFullscreen] = useState(false)
  const [windowError, setWindowError] = useState('')
  const panelRef = useRef(null)
  const frameUrl = url ? normalizeUrl(url) : ''
  const isEflow = Boolean(frameUrl && isEflowUrl(frameUrl))

  useEffect(() => {
    function sync() {
      setFullscreen(document.fullscreenElement === panelRef.current)
    }
    document.addEventListener('fullscreenchange', sync)
    return () => document.removeEventListener('fullscreenchange', sync)
  }, [])

  async function toggleFullscreen() {
    if (!panelRef.current) return
    if (document.fullscreenElement) {
      await document.exitFullscreen().catch(() => {})
      return
    }
    await panelRef.current.requestFullscreen?.().catch(() => {})
  }

  async function handleOpenWorkWindow() {
    if (!frameUrl) return
    setWindowError('')
    try {
      await openWorkWindow(frameUrl)
    } catch (err) {
      setWindowError(err.message)
    }
  }

  return (
    <section
      ref={panelRef}
      className={fullscreen ? 'card browser-panel browser-fullscreen' : 'card browser-panel'}
    >
      <div className="browser-bar">
        <div className="browser-url" title={frameUrl || 'ยังไม่ได้ตั้งค่าลิงก์เว็บงาน'}>
          {frameUrl || 'ยังไม่ได้ตั้งค่าลิงก์เว็บงาน — เปิดแท็บ "ตั้งค่า" ด้านขวาเพื่อใส่ URL ของระบบงาน'}
        </div>
        <div className="browser-actions">
          {frameUrl && (
            <>
              <button
                type="button"
                className="primary small"
                onClick={handleOpenWorkWindow}
                title="เปิดในหน้าต่างแยก (แนะนำสำหรับเว็บที่ต้องจำสถานะล็อกอิน/คุกกี้)"
              >
                เปิดหน้าต่างเว็บงาน
              </button>
              <button
                type="button"
                className="secondary small"
                onClick={() => setReloadKey((k) => k + 1)}
              >
                รีเฟรช
              </button>
            </>
          )}
          <button type="button" className="secondary small" onClick={toggleFullscreen}>
            {fullscreen ? 'ออกจากเต็มจอ' : 'เต็มจอ'}
          </button>
        </div>
      </div>

      {windowError && <p className="result result-error">{windowError}</p>}

      {isEflow && (
        <div className="browser-notice">
          <span>
            ระบบ EFLOW ({new URL(frameUrl).hostname}) ใช้คุกกี้แบบ first-party — กด{' '}
            <strong>เปิดหน้าต่างเว็บงาน</strong> เพื่อล็อกอินและใช้งานได้เต็มรูปแบบ
          </span>
          <button type="button" className="primary small" onClick={handleOpenWorkWindow}>
            เปิดหน้าต่าง EFLOW
          </button>
        </div>
      )}

      <div className="browser-frame">
        {frameUrl ? (
          <iframe
            key={reloadKey}
            src={frameUrl}
            title="เว็บงาน"
            sandbox="allow-forms allow-scripts allow-same-origin allow-popups"
            referrerPolicy="no-referrer"
          />
        ) : (
          <div className="browser-empty">
            <p className="browser-empty-title">พื้นที่แสดงระบบงาน (WMS / EFLOW)</p>
            <p className="muted">
              ไปที่แท็บ <strong>ตั้งค่า</strong> → <strong>ลิงก์เว็บงาน</strong> เพื่อบันทึก URL
              ที่ใช้งานประจำ (ต้องขึ้นต้นด้วย https://)
            </p>
          </div>
        )}
      </div>
    </section>
  )
}

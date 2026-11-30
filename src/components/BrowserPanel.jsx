import { useCallback, useEffect, useRef, useState } from 'react'
import { syncWorkWebview } from '../lib/api.js'
import { isTauriRuntime } from '../lib/tauri.js'
import { isAllowedWorkHost, normalizeUrl } from '../lib/workUrl.js'

export default function BrowserPanel({ url = '', allowedHosts = [], hidden = false }) {
  const frameRef = useRef(null)
  const rafRef = useRef(0)
  const [windowError, setWindowError] = useState('')
  const frameUrl = url ? normalizeUrl(url) : ''
  const hostAllowed = Boolean(
    frameUrl && (!allowedHosts.length || isAllowedWorkHost(frameUrl, allowedHosts)),
  )

  const syncBounds = useCallback(
    async (action = null) => {
      if (!isTauriRuntime()) return
      const el = frameRef.current
      if (!frameUrl || !hostAllowed) {
        try {
          await syncWorkWebview({
            url: '',
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            visible: false,
            action: null,
          })
        } catch {
          // Ignore close errors when unconfigured.
        }
        return
      }

      if (hidden || !el) {
        try {
          await syncWorkWebview({
            url: frameUrl,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            visible: false,
            action: null,
          })
        } catch {
          // Ignore hide errors.
        }
        return
      }

      const rect = el.getBoundingClientRect()
      const visible = rect.width >= 80 && rect.height >= 80
      try {
        setWindowError('')
        await syncWorkWebview({
          url: frameUrl,
          x: Math.max(0, Math.round(rect.left)),
          y: Math.max(0, Math.round(rect.top)),
          width: Math.max(0, Math.round(rect.width)),
          height: Math.max(0, Math.round(rect.height)),
          visible,
          action,
        })
      } catch (err) {
        setWindowError(err.message)
      }
    },
    [frameUrl, hostAllowed, hidden],
  )

  useEffect(() => {
    const scheduleSync = () => {
      if (rafRef.current) cancelAnimationFrame(rafRef.current)
      rafRef.current = requestAnimationFrame(() => {
        void syncBounds(null)
      })
    }

    scheduleSync()

    const el = frameRef.current
    const observer =
      typeof ResizeObserver !== 'undefined' && el
        ? new ResizeObserver(() => scheduleSync())
        : null
    if (observer && el) observer.observe(el)

    window.addEventListener('resize', scheduleSync)
    window.addEventListener('scroll', scheduleSync, true)

    return () => {
      if (rafRef.current) cancelAnimationFrame(rafRef.current)
      if (observer) observer.disconnect()
      window.removeEventListener('resize', scheduleSync)
      window.removeEventListener('scroll', scheduleSync, true)
    }
  }, [syncBounds])

  return (
    <section className="card browser-panel">
      <div className="browser-bar">
        <div className="browser-url" title={frameUrl || 'ยังไม่ได้ตั้งค่าลิงก์เว็บงาน'}>
          {frameUrl || 'ยังไม่ได้ตั้งค่าลิงก์เว็บงาน — เปิดแท็บ "ตั้งค่า" ด้านขวาเพื่อใส่ URL'}
        </div>
        {frameUrl && hostAllowed && (
          <div className="browser-actions">
            <button
              type="button"
              className="secondary small"
              onClick={() => void syncBounds('reload')}
            >
              รีโหลด
            </button>
            <button
              type="button"
              className="secondary small"
              onClick={() => void syncBounds('home')}
            >
              หน้าแรก
            </button>
          </div>
        )}
      </div>

      {windowError && <p className="result result-error">{windowError}</p>}

      <div ref={frameRef} className="browser-frame">
        {(!frameUrl || !hostAllowed) && (
          <div className="browser-empty">
            <p className="browser-empty-title">พื้นที่เว็บงานภายในโปรแกรม (HTTPS-only)</p>
            {frameUrl ? (
              <p className="result result-error">
                URL ปัจจุบันไม่อยู่ใน allowlist ({allowedHosts.join(', ')})
              </p>
            ) : (
              <p className="muted">
                ไปที่แท็บ <strong>ตั้งค่า</strong> → <strong>ลิงก์เว็บงาน</strong> เพื่อบันทึก URL
                ที่ใช้งานประจำ (ต้องเป็น https:// ตาม allowlist)
              </p>
            )}
          </div>
        )}
      </div>
    </section>
  )
}

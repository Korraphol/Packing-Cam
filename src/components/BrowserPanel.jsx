import { useCallback, useEffect, useRef, useState } from 'react'
import { syncWorkWebview } from '../lib/api.js'
import { isTauriRuntime } from '../lib/tauri.js'
import { isAllowedWorkHost, normalizeUrl } from '../lib/workUrl.js'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'

// The work site is a separate native (unprivileged) webview that Rust lays over the
// `.browser-frame` element; this component only reports where that element is.
export default function BrowserPanel({
  url = '',
  allowedHosts = [],
  hidden = false,
  onOpenSettings = null,
}) {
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

  // Hide the native webview if this panel ever unmounts, otherwise it would keep
  // floating over whatever view replaces it.
  useEffect(
    () => () => {
      if (!isTauriRuntime()) return
      void syncWorkWebview({
        url: '',
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        visible: false,
        action: null,
      }).catch(() => {})
    },
    [],
  )

  const configured = Boolean(frameUrl && hostAllowed)

  return (
    <section className="browser-panel">
      <div className="pane-toolbar browser-bar">
        <Icon name="globe" size={16} className="browser-bar-icon" />
        <div className="browser-url" title={frameUrl || 'ยังไม่ได้ตั้งค่าลิงก์เว็บงาน'}>
          {frameUrl || 'ยังไม่ได้ตั้งค่าลิงก์เว็บงาน'}
        </div>
        {configured && (
          <div className="toolbar-group">
            <button
              type="button"
              className="btn btn-subtle btn-sm"
              title="โหลดหน้าเว็บงานใหม่"
              onClick={() => void syncBounds('reload')}
            >
              <Icon name="refresh" size={15} />
              รีโหลด
            </button>
            <button
              type="button"
              className="btn btn-subtle btn-sm"
              title="กลับไปหน้าแรกของเว็บงาน"
              onClick={() => void syncBounds('home')}
            >
              <Icon name="home" size={15} />
              หน้าแรก
            </button>
          </div>
        )}
      </div>

      {windowError && (
        <div className="browser-error">
          <InfoBar tone="error" onDismiss={() => setWindowError('')}>
            {windowError}
          </InfoBar>
        </div>
      )}

      <div ref={frameRef} className="browser-frame">
        {!configured && (
          <div className="empty-state">
            <div className="empty-state-icon">
              <Icon name="globe" size={28} strokeWidth={1.4} />
            </div>
            <p className="empty-state-title">พื้นที่เว็บงานภายในโปรแกรม</p>
            {frameUrl ? (
              <p className="empty-state-text text-danger">
                URL ปัจจุบันไม่อยู่ในรายการโดเมนที่อนุญาต ({allowedHosts.join(', ')})
              </p>
            ) : (
              <p className="empty-state-text">
                บันทึก URL ของระบบงานที่ใช้ประจำ (https:// ตาม allowlist) เพื่อเปิดใช้งานควบคู่กับกล้อง
              </p>
            )}
            {onOpenSettings && (
              <button type="button" className="btn btn-accent" onClick={onOpenSettings}>
                ตั้งค่าลิงก์เว็บงาน
              </button>
            )}
          </div>
        )}
      </div>
    </section>
  )
}

import { useCallback, useEffect, useRef, useState } from 'react'
import { syncWorkWebview } from '../lib/api.js'
import { isTauriRuntime } from '../lib/tauri.js'
import { getWorkSiteLabel, isAllowedWorkHost, normalizeUrl } from '../lib/workUrl.js'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'

// The work site is a separate native (unprivileged) webview that Rust lays over the
// `.browser-frame` element; this component only reports where that element is.
export default function BrowserPanel({
  url = '',
  workSites = [],
  restrictHosts = false,
  allowedHosts = [],
  hidden = false,
  onSelectSite = null,
  onOpenSettings = null,
}) {
  const frameRef = useRef(null)
  const rafRef = useRef(0)
  const [windowError, setWindowError] = useState('')
  const [switchingUrl, setSwitchingUrl] = useState('')

  const frameUrl = url ? normalizeUrl(url) : ''
  const hostAllowed = Boolean(
    frameUrl && isAllowedWorkHost(frameUrl, allowedHosts, restrictHosts),
  )
  const activeSite = frameUrl
    ? workSites.find((site) => normalizeUrl(site.url) === frameUrl) ?? null
    : null
  const showBookmarkStrip = workSites.length > 1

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
  }, [syncBounds, showBookmarkStrip, windowError])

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

  async function handleSelectSite(nextUrl) {
    if (!onSelectSite || !nextUrl) return
    setWindowError('')
    setSwitchingUrl(nextUrl)
    try {
      await onSelectSite(nextUrl)
    } catch (err) {
      setWindowError(err?.message || String(err || 'ไม่สามารถเปลี่ยนเว็บงานได้'))
    } finally {
      setSwitchingUrl('')
    }
  }

  const configured = Boolean(frameUrl && hostAllowed)

  return (
    <section className="browser-panel">
      <div className="pane-toolbar browser-bar">
        <Icon name="globe" size={16} className="browser-bar-icon" />
        <div
          className="browser-url"
          title={
            activeSite?.name
              ? `${activeSite.name} — ${frameUrl}`
              : frameUrl || 'ยังไม่ได้ตั้งค่าลิงก์เว็บงาน'
          }
        >
          {activeSite?.name && <span className="browser-site-name">{activeSite.name}</span>}
          <span className="browser-url-text">
            {frameUrl || 'ยังไม่ได้ตั้งค่าลิงก์เว็บงาน'}
          </span>
        </div>
        <div className="toolbar-group">
          {configured && (
            <>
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
            </>
          )}
          {onOpenSettings && (
            <button
              type="button"
              className="btn btn-subtle btn-sm"
              title="จัดการเว็บงานและการอนุญาตโดเมน"
              onClick={onOpenSettings}
            >
              <Icon name="settings" size={14} />
              ตั้งค่า
            </button>
          )}
        </div>
      </div>

      {showBookmarkStrip && (
        <nav className="browser-bookmarks" aria-label="สลับเว็บงานที่บันทึกไว้">
          {workSites.map((site) => {
            const siteUrl = normalizeUrl(site.url)
            const isActive = Boolean(frameUrl && siteUrl === frameUrl)
            const siteAllowed = Boolean(
              siteUrl && isAllowedWorkHost(siteUrl, allowedHosts, restrictHosts),
            )
            const label = site.name || getWorkSiteLabel(siteUrl) || site.url
            const busy = switchingUrl === siteUrl
            return (
              <button
                key={site.id || siteUrl}
                type="button"
                className={`browser-bookmark-btn${isActive ? ' is-active' : ''}${
                  !siteAllowed ? ' is-blocked' : ''
                }`}
                disabled={!siteAllowed || busy}
                aria-current={isActive ? 'page' : undefined}
                title={
                  siteAllowed
                    ? `${label} (${siteUrl})`
                    : `${label} — ถูกจำกัดโดยรายการโดเมนที่อนุญาต (${allowedHosts.join(', ')})`
                }
                onClick={() => {
                  if (siteAllowed && !isActive) void handleSelectSite(siteUrl)
                }}
              >
                {!siteAllowed && <Icon name="warning" size={12} />}
                <span className="truncate">{label}</span>
              </button>
            )
          })}
        </nav>
      )}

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
            {frameUrl ? (
              <>
                <p className="empty-state-title">โดเมนนี้ถูกจำกัดโดยรายการที่อนุญาต</p>
                <p className="empty-state-text text-danger">
                  URL ปัจจุบัน ({getWorkSiteLabel(frameUrl) || frameUrl}) ไม่อยู่ในรายการโดเมนที่อนุญาต
                  {allowedHosts.length ? ` (${allowedHosts.join(', ')})` : ''}
                </p>
                {onOpenSettings && (
                  <button type="button" className="btn btn-accent" onClick={onOpenSettings}>
                    ตั้งค่าเว็บงานและโดเมนที่อนุญาต
                  </button>
                )}
              </>
            ) : workSites.length > 0 ? (
              <>
                <p className="empty-state-title">เลือกเว็บงานที่ต้องการเปิด</p>
                <p className="empty-state-text">
                  เลือกจากรายการเว็บงานที่บันทึกไว้ด้านล่าง หรือจัดการเพิ่มเติมในหน้าตั้งค่า
                </p>
                <div className="browser-empty-sites">
                  {workSites.map((site) => {
                    const siteUrl = normalizeUrl(site.url)
                    const siteAllowed = Boolean(
                      siteUrl && isAllowedWorkHost(siteUrl, allowedHosts, restrictHosts),
                    )
                    const label = site.name || getWorkSiteLabel(siteUrl) || site.url
                    return (
                      <button
                        key={site.id || siteUrl}
                        type="button"
                        className={`btn${siteAllowed ? ' btn-accent' : ''}`}
                        disabled={!siteAllowed || switchingUrl === siteUrl}
                        title={
                          siteAllowed
                            ? siteUrl
                            : `ถูกจำกัดโดยรายการโดเมนที่อนุญาต (${allowedHosts.join(', ')})`
                        }
                        onClick={() => void handleSelectSite(siteUrl)}
                      >
                        <Icon name={siteAllowed ? 'globe' : 'warning'} size={14} />
                        {label}
                      </button>
                    )
                  })}
                </div>
                {onOpenSettings && (
                  <button type="button" className="btn btn-subtle" onClick={onOpenSettings}>
                    จัดการเว็บงานในตั้งค่า
                  </button>
                )}
              </>
            ) : (
              <>
                <p className="empty-state-title">พื้นที่เว็บงานภายในโปรแกรม</p>
                <p className="empty-state-text">
                  รองรับเว็บงาน HTTPS ทุกเว็บ (เช่น EFLOW, Shopee, Lazada, TikTok Shop)
                  และสามารถบันทึกหลายเว็บเพื่อสลับใช้งานคู่กับกล้องได้ในหน้าตั้งค่า
                </p>
                {onOpenSettings && (
                  <button type="button" className="btn btn-accent" onClick={onOpenSettings}>
                    ตั้งค่าเว็บงาน
                  </button>
                )}
              </>
            )}
          </div>
        )}
      </div>
    </section>
  )
}

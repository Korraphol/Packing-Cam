import { useEffect, useRef, useState } from 'react'
import { resolveFrameUrl } from '../lib/workUrl.js'

export default function BrowserPanel({ url = '' }) {
  const [reloadKey, setReloadKey] = useState(0)
  const [fullscreen, setFullscreen] = useState(false)
  const panelRef = useRef(null)
  const frameUrl = url ? resolveFrameUrl(url) : ''
  const isProxied = Boolean(url && frameUrl !== url)

  useEffect(() => {
    const onChange = () => setFullscreen(document.fullscreenElement === panelRef.current)
    document.addEventListener('fullscreenchange', onChange)
    return () => document.removeEventListener('fullscreenchange', onChange)
  }, [])

  async function toggleFullscreen() {
    if (document.fullscreenElement) {
      await document.exitFullscreen()
      return
    }
    await panelRef.current?.requestFullscreen?.()
  }

  return (
    <section className="browser-panel" ref={panelRef}>
      <div className="browser-bar">
        <span className="browser-label" title={isProxied ? 'โหลดผ่าน EFLOW proxy' : url}>
          เว็บงาน
        </span>
        {url && (
          <div className="browser-bar-actions">
            <button
              className="secondary small"
              type="button"
              onClick={() => setReloadKey((value) => value + 1)}
            >
              โหลดใหม่
            </button>
            <button className="secondary small" type="button" onClick={toggleFullscreen}>
              {fullscreen ? 'ออกเต็มจอ' : 'เต็มจอ'}
            </button>
            <a href={url} target="_blank" rel="noreferrer" className="browser-external">
              เปิดแท็บใหม่
            </a>
          </div>
        )}
      </div>

      <div className="browser-frame">
        {frameUrl ? (
          <iframe
            key={reloadKey}
            src={frameUrl}
            title="เว็บงาน"
          />
        ) : (
          <div className="browser-empty">
            <p>ยังไม่ได้ตั้งค่าเว็บงาน</p>
            <p className="muted small-note">
              ไปที่แท็บ “ตั้งค่า” แล้วใส่ลิงก์ครั้งเดียว ครั้งถัดไปจะเปิดให้อัตโนมัติ
            </p>
          </div>
        )}
      </div>
    </section>
  )
}

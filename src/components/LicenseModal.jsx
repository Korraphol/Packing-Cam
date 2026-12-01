import { useEffect, useLayoutEffect, useRef } from 'react'
import licenseText from '../../LICENSE?raw'
import Icon from './Icon.jsx'

export default function LicenseModal({ open, onClose }) {
  const closeRef = useRef(null)
  // The parent passes a new onClose every render (the recording timer re-renders it twice a
  // second); keep the effect keyed on `open` only so focus is not yanked around.
  const onCloseRef = useRef(onClose)
  useLayoutEffect(() => {
    onCloseRef.current = onClose
  })

  useEffect(() => {
    if (!open) return undefined
    const previouslyFocused = document.activeElement
    closeRef.current?.focus()
    const handleKeyDown = (event) => {
      if (event.key === 'Escape') {
        onCloseRef.current()
      }
    }
    window.addEventListener('keydown', handleKeyDown)
    return () => {
      window.removeEventListener('keydown', handleKeyDown)
      if (previouslyFocused instanceof HTMLElement && previouslyFocused.isConnected) {
        previouslyFocused.focus()
      }
    }
  }, [open])

  if (!open) return null

  const text = licenseText.trim()

  return (
    <div
      className="modal-backdrop"
      role="presentation"
      onClick={(event) => {
        if (event.target === event.currentTarget) {
          onClose()
        }
      }}
    >
      <div
        className="modal-card"
        role="dialog"
        aria-modal="true"
        aria-labelledby="license-modal-title"
      >
        <div className="modal-header">
          <div>
            <h2 id="license-modal-title">ข้อตกลงการใช้งานและลิขสิทธิ์</h2>
            <p className="modal-subtitle">© 2026 Korraphol Dararattanasilp · Open Source (MIT License)</p>
          </div>
          <button
            ref={closeRef}
            type="button"
            className="btn btn-subtle btn-icon"
            title="ปิด (Esc)"
            aria-label="ปิด"
            onClick={onClose}
          >
            <Icon name="close" size={16} />
          </button>
        </div>
        <pre className="license-text selectable">
          {text || 'ยังไม่มีข้อความข้อตกลงการใช้งานในเวอร์ชันนี้'}
        </pre>
        <div className="modal-footer">
          <button type="button" className="btn btn-accent" onClick={onClose}>
            ปิด
          </button>
        </div>
      </div>
    </div>
  )
}

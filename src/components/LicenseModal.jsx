import { useEffect } from 'react'
import licenseText from '../../LICENSE?raw'

export default function LicenseModal({ open, onClose }) {
  useEffect(() => {
    if (!open) return undefined
    const handleKeyDown = (event) => {
      if (event.key === 'Escape') {
        onClose()
      }
    }
    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [open, onClose])

  if (!open) return null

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
            <p className="modal-subtitle">
              © 2026 Korraphol Dararattanasilp · ใช้งานฟรีเฉพาะองค์กรที่สังกัด (ผ่อนผัน 30 วัน)
            </p>
          </div>
          <button type="button" className="secondary" onClick={onClose}>
            ปิด
          </button>
        </div>
        <pre className="license-text">{licenseText}</pre>
      </div>
    </div>
  )
}

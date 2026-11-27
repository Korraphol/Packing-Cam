import { useEffect, useState } from 'react'
import { activateLicense, getLicense } from '../lib/api.js'

function formatDate(value) {
  if (!value) return 'ไม่หมดอายุ'
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? value : date.toLocaleDateString('th-TH')
}

export default function LicenseSettings({ onStatusChange }) {
  const [status, setStatus] = useState(null)
  const [key, setKey] = useState('')
  const [loading, setLoading] = useState(true)
  const [activating, setActivating] = useState(false)
  const [message, setMessage] = useState('')

  useEffect(() => {
    let cancelled = false
    getLicense()
      .then((data) => {
        if (!cancelled) {
          setStatus(data)
          onStatusChange?.(data)
        }
      })
      .catch((err) => {
        if (!cancelled) setMessage(err.message)
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [onStatusChange])

  async function submit(event) {
    event.preventDefault()
    const value = key.trim()
    if (!value) return
    setActivating(true)
    setMessage('')
    try {
      const next = await activateLicense(value)
      setStatus(next)
      onStatusChange?.(next)
      setKey('')
      setMessage('เปิดใช้งาน license สำเร็จ')
    } catch (err) {
      setMessage(err.message)
    } finally {
      setActivating(false)
    }
  }

  if (loading) {
    return <p className="license-muted">กำลังตรวจสอบ license...</p>
  }

  return (
    <section className="license-settings">
      <div className="license-head">
        <h3>License</h3>
        <span className={`license-badge ${status?.valid ? 'valid' : 'invalid'}`}>
          {status?.valid ? 'เปิดใช้งานแล้ว' : 'ยังไม่เปิดใช้งาน'}
        </span>
      </div>

      {status?.valid ? (
        <dl className="license-details">
          <div>
            <dt>ผู้ถือ license</dt>
            <dd>{status.licensee}</dd>
          </div>
          <div>
            <dt>หมดอายุ</dt>
            <dd>
              {formatDate(status.expiresAt)}
              {status.daysLeft !== null && status.daysLeft !== undefined
                ? ` · เหลือ ${status.daysLeft} วัน`
                : ''}
            </dd>
          </div>
          {status.enforced && <p className="license-muted">โหมดบังคับใช้ license เปิดอยู่</p>}
        </dl>
      ) : (
        <form className="license-form" onSubmit={submit}>
          <label>
            License key
            <input
              value={key}
              onChange={(event) => setKey(event.target.value)}
              placeholder="วาง license key ที่ได้รับ"
              autoComplete="off"
              spellCheck="false"
            />
          </label>
          <button className="primary small" type="submit" disabled={activating || !key.trim()}>
            {activating ? 'กำลังเปิดใช้งาน...' : 'เปิดใช้งาน'}
          </button>
          {status?.message && <p className="license-muted">{status.message}</p>}
          {status?.enforced && (
            <p className="license-warning">
              ระบบนี้บังคับใช้ license — ต้องเปิดใช้งานก่อนบันทึกภาพ/วิดีโอ
            </p>
          )}
        </form>
      )}

      {message && <p className={message.includes('สำเร็จ') ? 'license-ok' : 'license-error'}>{message}</p>}
    </section>
  )
}

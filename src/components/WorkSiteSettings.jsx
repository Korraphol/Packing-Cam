import { useEffect, useState } from 'react'
import { isAllowedWorkHost, normalizeUrl } from '../lib/workUrl.js'

export default function WorkSiteSettings({ url, allowedHosts = [], onSave }) {
  const [input, setInput] = useState(url || '')
  const [message, setMessage] = useState('')
  const [isError, setIsError] = useState(false)
  const [saving, setSaving] = useState(false)

  useEffect(() => {
    setInput(url || '')
  }, [url])

  async function submit(event) {
    event.preventDefault()
    const raw = input.trim()
    if (!raw) {
      await handlePersist('')
      return
    }
    const normalized = normalizeUrl(raw)
    if (!normalized) {
      setIsError(true)
      setMessage('URL ไม่ถูกต้อง (ต้องเป็น https:// และห้ามใช้ userinfo หรือ IP/localhost)')
      return
    }
    if (allowedHosts.length && !isAllowedWorkHost(normalized, allowedHosts)) {
      setIsError(true)
      setMessage(`โดเมนไม่อยู่ในรายการที่อนุญาต (${allowedHosts.join(', ')})`)
      return
    }
    await handlePersist(normalized)
  }

  async function handlePersist(nextUrl) {
    setSaving(true)
    setMessage('')
    setIsError(false)
    try {
      const saved = await onSave(nextUrl)
      setInput(saved || '')
      setMessage(
        saved ? 'บันทึกลิงก์ลง config.json แล้ว' : 'ล้างลิงก์เว็บงานแล้ว',
      )
    } catch (err) {
      setIsError(true)
      setMessage(err.message)
    } finally {
      setSaving(false)
    }
  }

  return (
    <section className="work-site-settings">
      <div className="work-site-head">
        <h3>ลิงก์เว็บงาน</h3>
        {url && <span className="work-site-saved">บันทึกไว้แล้ว</span>}
      </div>

      <form className="work-site-form" onSubmit={submit}>
        <label>
          URL ของระบบงาน (HTTPS ตาม Allowlist)
          <input
            value={input}
            disabled={saving}
            onChange={(event) => {
              setInput(event.target.value)
              setMessage('')
              setIsError(false)
            }}
            placeholder="https://cloudapp.eflowsys.com"
            autoComplete="off"
            spellCheck="false"
          />
        </label>
        <div className="work-site-actions">
          <button className="primary small" type="submit" disabled={saving}>
            บันทึก
          </button>
          {url && (
            <button
              className="secondary small"
              type="button"
              disabled={saving}
              onClick={() => handlePersist('')}
            >
              ล้าง
            </button>
          )}
        </div>
      </form>

      <p className="work-site-hint">
        โดเมนที่อนุญาต: <code>{allowedHosts.length ? allowedHosts.join(', ') : 'cloudapp.eflowsys.com'}</code>
      </p>
      {message && (
        <p className={isError ? 'result result-error' : 'work-site-ok'}>{message}</p>
      )}
    </section>
  )
}

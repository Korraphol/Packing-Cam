import { useEffect, useState } from 'react'
import { isAllowedWorkHost, normalizeUrl } from '../lib/workUrl.js'
import { FormMessage, SettingRow } from './SettingsLayout.jsx'

export default function WorkSiteSettings({ url, allowedHosts = [], onSave }) {
  const [input, setInput] = useState(url || '')
  const [message, setMessage] = useState(null)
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
      setMessage({
        tone: 'error',
        text: 'URL ไม่ถูกต้อง (ต้องเป็น https:// และห้ามใช้ userinfo หรือ IP/localhost)',
      })
      return
    }
    if (allowedHosts.length && !isAllowedWorkHost(normalized, allowedHosts)) {
      setMessage({
        tone: 'error',
        text: `โดเมนไม่อยู่ในรายการที่อนุญาต (${allowedHosts.join(', ')})`,
      })
      return
    }
    await handlePersist(normalized)
  }

  async function handlePersist(nextUrl) {
    setSaving(true)
    setMessage(null)
    try {
      const saved = await onSave(nextUrl)
      setInput(saved || '')
      setMessage({
        tone: 'success',
        text: saved ? 'บันทึกลิงก์เว็บงานแล้ว' : 'ล้างลิงก์เว็บงานแล้ว',
      })
    } catch (err) {
      setMessage({ tone: 'error', text: err.message })
    } finally {
      setSaving(false)
    }
  }

  return (
    <SettingRow
      title="URL ของระบบงาน"
      description={`เปิดแสดงคู่กับกล้องในหน้าสถานี · เฉพาะ https:// ในโดเมนที่อนุญาต: ${
        allowedHosts.length ? allowedHosts.join(', ') : 'cloudapp.eflowsys.com'
      }`}
      htmlFor="work-url-input"
      stacked
    >
      <form className="inline-form" onSubmit={submit}>
        <input
          id="work-url-input"
          className="input input-grow"
          value={input}
          disabled={saving}
          onChange={(event) => {
            setInput(event.target.value)
            setMessage(null)
          }}
          placeholder="https://cloudapp.eflowsys.com"
          autoComplete="off"
          spellCheck="false"
        />
        <button className="btn btn-accent" type="submit" disabled={saving}>
          บันทึก
        </button>
        {url && (
          <button
            className="btn"
            type="button"
            disabled={saving}
            onClick={() => void handlePersist('')}
          >
            ล้าง
          </button>
        )}
      </form>
      <FormMessage message={message} />
    </SettingRow>
  )
}

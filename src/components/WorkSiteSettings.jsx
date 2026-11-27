import { useEffect, useState } from 'react'
import { normalizeUrl } from '../lib/workUrl.js'

export default function WorkSiteSettings({ url, onSave }) {
  const [input, setInput] = useState(url || '')
  const [message, setMessage] = useState('')
  const [isError, setIsError] = useState(false)

  useEffect(() => {
    setInput(url || '')
  }, [url])

  function submit(event) {
    event.preventDefault()
    const raw = input.trim()
    if (!raw) {
      onSave('')
      setIsError(false)
      setMessage('ล้างลิงก์แล้ว')
      return
    }
    const normalized = normalizeUrl(raw)
    if (!normalized) {
      setIsError(true)
      setMessage('URL ไม่ถูกต้อง หรือไม่ได้ใช้ https://')
      return
    }
    onSave(normalized)
    setInput(normalized)
    setIsError(false)
    setMessage('บันทึกลิงก์แล้ว — จะโหลดให้อัตโนมัติครั้งถัดไป')
  }

  function clear() {
    setInput('')
    onSave('')
    setIsError(false)
    setMessage('ล้างลิงก์แล้ว')
  }

  return (
    <section className="work-site-settings">
      <div className="work-site-head">
        <h3>ลิงก์เว็บงาน</h3>
        {url && <span className="work-site-saved">บันทึกไว้แล้ว</span>}
      </div>

      <form className="work-site-form" onSubmit={submit}>
        <label>
          URL ของระบบงาน (HTTPS เท่านั้น)
          <input
            value={input}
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
          <button className="primary small" type="submit">
            บันทึก
          </button>
          {url && (
            <button className="secondary small" type="button" onClick={clear}>
              ล้าง
            </button>
          )}
        </div>
      </form>

      <p className="work-site-hint">
        ใส่ครั้งเดียว จะถูกจำไว้ในเครื่องนี้และเปิดด้วย https:// เพื่อความปลอดภัย
      </p>
      {message && (
        <p className={isError ? 'result result-error' : 'work-site-ok'}>{message}</p>
      )}
    </section>
  )
}

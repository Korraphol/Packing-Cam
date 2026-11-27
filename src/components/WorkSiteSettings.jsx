import { useEffect, useState } from 'react'

export default function WorkSiteSettings({ url, onSave }) {
  const [input, setInput] = useState(url || '')
  const [message, setMessage] = useState('')

  useEffect(() => {
    setInput(url || '')
  }, [url])

  function submit(event) {
    event.preventDefault()
    onSave(input)
    setMessage(input.trim() ? 'บันทึกลิงก์แล้ว — จะเปิดอัตโนมัติครั้งถัดไป' : 'ล้างลิงก์แล้ว')
  }

  function clear() {
    setInput('')
    onSave('')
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
          URL ของระบบงาน
          <input
            value={input}
            onChange={(event) => {
              setInput(event.target.value)
              setMessage('')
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
        ใส่ครั้งเดียว จะถูกจำไว้ในเครื่องนี้และโหลดให้อัตโนมัติเมื่อเปิดแอป
      </p>
      {message && <p className="work-site-ok">{message}</p>}
    </section>
  )
}

import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import licenseText from '../../LICENSE?raw'
import noticesText from '../../THIRD_PARTY_NOTICES.md?raw'
import Icon from './Icon.jsx'

const TABS = [
  { id: 'mit', label: 'ลิขสิทธิ์ (MIT)' },
  { id: 'notices', label: 'Third-Party Notices' },
]

export default function LicenseModal({ open, onClose }) {
  const [activeTab, setActiveTab] = useState('mit')
  const closeRef = useRef(null)
  const tabRefs = useRef({})
  const textBoxRef = useRef(null)
  // The parent passes a new onClose every render (the recording timer re-renders it twice a
  // second); keep the effect keyed on `open` only so focus is not yanked around.
  const onCloseRef = useRef(onClose)
  useLayoutEffect(() => {
    onCloseRef.current = onClose
  })

  useEffect(() => {
    if (!open) return undefined
    setActiveTab('mit')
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

  const text = (activeTab === 'notices' ? noticesText : licenseText).trim()

  function selectTab(nextId, { focus = false } = {}) {
    setActiveTab(nextId)
    if (textBoxRef.current) {
      textBoxRef.current.scrollTop = 0
    }
    if (focus) {
      tabRefs.current[nextId]?.focus()
    }
  }

  function handleTabKeyDown(event, index) {
    if (event.key === 'ArrowRight') {
      event.preventDefault()
      selectTab(TABS[(index + 1) % TABS.length].id, { focus: true })
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault()
      selectTab(TABS[(index - 1 + TABS.length) % TABS.length].id, { focus: true })
    } else if (event.key === 'Home') {
      event.preventDefault()
      selectTab(TABS[0].id, { focus: true })
    } else if (event.key === 'End') {
      event.preventDefault()
      selectTab(TABS[TABS.length - 1].id, { focus: true })
    }
  }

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
        <div className="license-tabs" role="tablist" aria-label="หมวดเอกสารลิขสิทธิ์">
          {TABS.map((tab, index) => {
            const selected = activeTab === tab.id
            return (
              <button
                key={tab.id}
                ref={(el) => {
                  tabRefs.current[tab.id] = el
                }}
                id={`license-tab-${tab.id}`}
                type="button"
                role="tab"
                aria-selected={selected}
                aria-controls="license-tabpanel"
                tabIndex={selected ? 0 : -1}
                className={`license-tab${selected ? ' is-selected' : ''}`}
                onClick={() => selectTab(tab.id)}
                onKeyDown={(event) => handleTabKeyDown(event, index)}
              >
                {tab.label}
              </button>
            )
          })}
        </div>
        <pre
          ref={textBoxRef}
          id="license-tabpanel"
          role="tabpanel"
          aria-labelledby={`license-tab-${activeTab}`}
          tabIndex={0}
          className="license-text selectable"
        >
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

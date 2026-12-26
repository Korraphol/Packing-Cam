import { useState } from 'react'
import {
  EFLOW_HOST,
  WORK_SITE_PRESETS,
  getWorkSiteLabel,
  isAllowedWorkHost,
  normalizeAllowedHost,
  normalizeUrl,
} from '../lib/workUrl.js'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'
import { FormMessage, Segmented, SettingRow } from './SettingsLayout.jsx'

const MAX_WORK_SITES = 20
const MAX_ALLOWED_HOSTS = 50
const MAX_WORK_SITE_NAME_CHARS = 48

const POLICY_OPTIONS = [
  { value: 'open', label: 'เปิดทุกเว็บ HTTPS (แนะนำ)' },
  { value: 'restricted', label: 'จำกัดเฉพาะโดเมนที่อนุญาต' },
]

function createSiteId() {
  return `site-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`
}

export default function WorkSiteSettings({
  url = '',
  workSites = [],
  restrictHosts = false,
  allowedHosts = [],
  onSaveSettings,
  onSelectUrl,
}) {
  const [newName, setNewName] = useState('')
  const [newUrl, setNewUrl] = useState('')
  const [siteMessage, setSiteMessage] = useState(null)
  const [siteBusy, setSiteBusy] = useState(false)

  const [editingId, setEditingId] = useState('')
  const [editName, setEditName] = useState('')
  const [editUrl, setEditUrl] = useState('')

  const [hostInput, setHostInput] = useState('')
  const [policyMessage, setPolicyMessage] = useState(null)
  const [policyBusy, setPolicyBusy] = useState(false)

  const activeUrl = url ? normalizeUrl(url) : ''
  const activeInList = Boolean(
    activeUrl && workSites.some((site) => normalizeUrl(site.url) === activeUrl),
  )

  async function handleAddSite(event) {
    event.preventDefault()
    setSiteMessage(null)

    if (workSites.length >= MAX_WORK_SITES) {
      setSiteMessage({
        tone: 'error',
        text: `บันทึกเว็บงานได้สูงสุด ${MAX_WORK_SITES} รายการ`,
      })
      return
    }

    const normalized = normalizeUrl(newUrl)
    if (!normalized) {
      setSiteMessage({
        tone: 'error',
        text: 'URL ไม่ถูกต้อง (ต้องเป็น https:// โดเมนสาธารณะ และห้ามใช้ userinfo, IP หรือ localhost)',
      })
      return
    }

    if (workSites.some((site) => normalizeUrl(site.url) === normalized)) {
      setSiteMessage({ tone: 'error', text: 'เว็บงานนี้มีอยู่ในรายการแล้ว' })
      return
    }

    const cleanName =
      Array.from(newName.trim()).slice(0, MAX_WORK_SITE_NAME_CHARS).join('') ||
      getWorkSiteLabel(normalized)
    const nextSites = [
      ...workSites,
      { id: createSiteId(), name: cleanName, url: normalized },
    ]
    const canAutoActivate =
      !activeUrl && isAllowedWorkHost(normalized, allowedHosts, restrictHosts)

    setSiteBusy(true)
    try {
      await onSaveSettings({
        workSites: nextSites,
        workUrl: canAutoActivate ? normalized : undefined,
      })
      setNewName('')
      setNewUrl('')
      if (canAutoActivate) {
        setSiteMessage({ tone: 'success', text: `เพิ่มและเปิดใช้งาน "${cleanName}" แล้ว` })
      } else if (!activeUrl && restrictHosts && !isAllowedWorkHost(normalized, allowedHosts, true)) {
        setSiteMessage({
          tone: 'info',
          text: `บันทึก "${cleanName}" แล้ว แต่โดเมนนี้ยังไม่อยู่ในรายการที่อนุญาต — เพิ่มโดเมนด้านล่างเพื่อเปิดใช้งาน`,
        })
      } else {
        setSiteMessage({ tone: 'success', text: `เพิ่มเว็บงาน "${cleanName}" แล้ว` })
      }
    } catch (err) {
      setSiteMessage({ tone: 'error', text: err.message })
    } finally {
      setSiteBusy(false)
    }
  }

  async function handleQuickAddPreset(preset) {
    setSiteMessage(null)
    const normalized = normalizeUrl(preset.url)
    if (!normalized) return
    if (workSites.some((site) => normalizeUrl(site.url) === normalized)) return
    if (workSites.length >= MAX_WORK_SITES) {
      setSiteMessage({
        tone: 'error',
        text: `บันทึกเว็บงานได้สูงสุด ${MAX_WORK_SITES} รายการ`,
      })
      return
    }

    const nextSites = [
      ...workSites,
      { id: createSiteId(), name: preset.name, url: normalized },
    ]
    const canAutoActivate =
      !activeUrl && isAllowedWorkHost(normalized, allowedHosts, restrictHosts)

    setSiteBusy(true)
    try {
      await onSaveSettings({
        workSites: nextSites,
        workUrl: canAutoActivate ? normalized : undefined,
      })
      if (canAutoActivate) {
        setSiteMessage({ tone: 'success', text: `เพิ่มและเปิดใช้งาน "${preset.name}" แล้ว` })
      } else if (!activeUrl && restrictHosts && !isAllowedWorkHost(normalized, allowedHosts, true)) {
        setSiteMessage({
          tone: 'info',
          text: `บันทึก "${preset.name}" แล้ว — เพิ่มโดเมนด้านล่างเพื่อเปิดใช้งาน`,
        })
      } else {
        setSiteMessage({ tone: 'success', text: `เพิ่มเว็บงาน "${preset.name}" แล้ว` })
      }
    } catch (err) {
      setSiteMessage({ tone: 'error', text: err.message })
    } finally {
      setSiteBusy(false)
    }
  }

  async function handleSaveActiveToBookmarks() {
    if (!activeUrl || activeInList) return
    setSiteMessage(null)
    if (workSites.length >= MAX_WORK_SITES) {
      setSiteMessage({
        tone: 'error',
        text: `บันทึกเว็บงานได้สูงสุด ${MAX_WORK_SITES} รายการ`,
      })
      return
    }
    const label = getWorkSiteLabel(activeUrl)
    const nextSites = [
      ...workSites,
      { id: createSiteId(), name: label, url: activeUrl },
    ]
    setSiteBusy(true)
    try {
      await onSaveSettings({ workSites: nextSites })
      setSiteMessage({ tone: 'success', text: `บันทึก "${label}" ลงรายการเว็บงานแล้ว` })
    } catch (err) {
      setSiteMessage({ tone: 'error', text: err.message })
    } finally {
      setSiteBusy(false)
    }
  }

  async function handleActivateSite(siteUrl) {
    setSiteMessage(null)
    const normalized = normalizeUrl(siteUrl)
    if (!normalized) return
    if (restrictHosts && !isAllowedWorkHost(normalized, allowedHosts, true)) {
      setSiteMessage({
        tone: 'error',
        text: `โดเมนนี้ไม่อยู่ในรายการที่อนุญาต (${allowedHosts.join(', ')}) — กรุณาเพิ่มโดเมนด้านล่างก่อนเปิดใช้งาน`,
      })
      return
    }
    setSiteBusy(true)
    try {
      await onSelectUrl(normalized)
      setSiteMessage({ tone: 'success', text: 'เปลี่ยนเว็บงานที่ใช้งานอยู่แล้ว' })
    } catch (err) {
      setSiteMessage({ tone: 'error', text: err.message })
    } finally {
      setSiteBusy(false)
    }
  }

  async function handleCloseActiveSite() {
    setSiteMessage(null)
    setSiteBusy(true)
    try {
      await onSelectUrl('')
      setSiteMessage({
        tone: 'info',
        text: 'ปิดเว็บงานที่เปิดอยู่แล้ว (รายการเว็บงานที่บันทึกไว้ยังคงอยู่)',
      })
    } catch (err) {
      setSiteMessage({ tone: 'error', text: err.message })
    } finally {
      setSiteBusy(false)
    }
  }

  function startEdit(site) {
    setEditingId(site.id)
    setEditName(site.name || '')
    setEditUrl(site.url || '')
    setSiteMessage(null)
  }

  function cancelEdit() {
    setEditingId('')
    setEditName('')
    setEditUrl('')
  }

  async function handleSaveEdit(event) {
    event.preventDefault()
    setSiteMessage(null)
    const normalized = normalizeUrl(editUrl)
    if (!normalized) {
      setSiteMessage({
        tone: 'error',
        text: 'URL ไม่ถูกต้อง (ต้องเป็น https:// โดเมนสาธารณะ และห้ามใช้ userinfo, IP หรือ localhost)',
      })
      return
    }
    if (
      workSites.some(
        (site) => site.id !== editingId && normalizeUrl(site.url) === normalized,
      )
    ) {
      setSiteMessage({ tone: 'error', text: 'URL นี้ซ้ำกับเว็บงานอื่นในรายการ' })
      return
    }

    const original = workSites.find((site) => site.id === editingId)
    if (!original) {
      cancelEdit()
      return
    }
    const wasActive = Boolean(activeUrl && normalizeUrl(original.url) === activeUrl)
    const activeUrlChanged = wasActive && normalized !== activeUrl
    if (activeUrlChanged && restrictHosts && !isAllowedWorkHost(normalized, allowedHosts, true)) {
      setSiteMessage({
        tone: 'error',
        text: `โดเมนใหม่ไม่อยู่ในรายการที่อนุญาต (${allowedHosts.join(', ')}) — กรุณาเพิ่มโดเมนก่อนหรือปิดโหมดจำกัดโดเมน`,
      })
      return
    }

    const cleanName =
      Array.from(editName.trim()).slice(0, MAX_WORK_SITE_NAME_CHARS).join('') ||
      getWorkSiteLabel(normalized)
    const nextSites = workSites.map((site) =>
      site.id === editingId ? { ...site, name: cleanName, url: normalized } : site,
    )

    setSiteBusy(true)
    try {
      await onSaveSettings({
        workSites: nextSites,
        workUrl: activeUrlChanged ? normalized : undefined,
      })
      cancelEdit()
      setSiteMessage({ tone: 'success', text: `บันทึกการแก้ไข "${cleanName}" แล้ว` })
    } catch (err) {
      setSiteMessage({ tone: 'error', text: err.message })
    } finally {
      setSiteBusy(false)
    }
  }

  async function handleDeleteSite(site) {
    setSiteMessage(null)
    const nextSites = workSites.filter((item) => item.id !== site.id)
    const wasActive = Boolean(activeUrl && normalizeUrl(site.url) === activeUrl)

    setSiteBusy(true)
    try {
      await onSaveSettings({
        workSites: nextSites,
        workUrl: wasActive ? '' : undefined,
      })
      if (editingId === site.id) cancelEdit()
      setSiteMessage({ tone: 'info', text: `ลบเว็บงาน "${site.name}" แล้ว` })
    } catch (err) {
      setSiteMessage({ tone: 'error', text: err.message })
    } finally {
      setSiteBusy(false)
    }
  }

  async function handleToggleRestrict(nextMode) {
    const nextRestrict = nextMode === 'restricted'
    if (nextRestrict === restrictHosts) return
    setPolicyMessage(null)
    setPolicyBusy(true)
    try {
      let seededHosts
      if (nextRestrict && allowedHosts.length === 0) {
        const fromSites = []
        for (const site of workSites) {
          const host = normalizeAllowedHost(site.url)
          if (host && !fromSites.includes(host)) fromSites.push(host)
        }
        seededHosts = fromSites.length > 0 ? fromSites : [EFLOW_HOST]
      }
      await onSaveSettings({
        restrictWorkHosts: nextRestrict,
        allowedWorkHosts: seededHosts,
      })
      setPolicyMessage({
        tone: 'success',
        text: nextRestrict
          ? 'เปิดโหมดจำกัดเฉพาะโดเมนที่อนุญาตแล้ว'
          : 'เปลี่ยนเป็นโหมดเปิดทุกเว็บ HTTPS แล้ว',
      })
    } catch (err) {
      setPolicyMessage({ tone: 'error', text: err.message })
    } finally {
      setPolicyBusy(false)
    }
  }

  async function handleAddHost(event) {
    event.preventDefault()
    setPolicyMessage(null)
    const normalized = normalizeAllowedHost(hostInput)
    if (!normalized) {
      setPolicyMessage({
        tone: 'error',
        text: 'โดเมนไม่ถูกต้อง (เช่น shopee.co.th หรือ https://seller.shopee.co.th · ห้ามใช้ http://, *, IP, localhost หรือโดเมนระดับบนอย่าง co.th)',
      })
      return
    }
    if (allowedHosts.includes(normalized)) {
      setPolicyMessage({ tone: 'error', text: `โดเมน "${normalized}" มีอยู่ในรายการแล้ว` })
      return
    }
    if (allowedHosts.length >= MAX_ALLOWED_HOSTS) {
      setPolicyMessage({
        tone: 'error',
        text: `เพิ่มโดเมนที่อนุญาตได้สูงสุด ${MAX_ALLOWED_HOSTS} รายการ`,
      })
      return
    }

    setPolicyBusy(true)
    try {
      await onSaveSettings({
        allowedWorkHosts: [...allowedHosts, normalized],
      })
      setHostInput('')
      setPolicyMessage({ tone: 'success', text: `เพิ่มโดเมน "${normalized}" แล้ว` })
    } catch (err) {
      setPolicyMessage({ tone: 'error', text: err.message })
    } finally {
      setPolicyBusy(false)
    }
  }

  async function handleRemoveHost(host) {
    setPolicyMessage(null)
    if (restrictHosts && allowedHosts.length <= 1) {
      setPolicyMessage({
        tone: 'error',
        text: 'ต้องมีโดเมนที่อนุญาตอย่างน้อย 1 รายการเมื่อเปิดโหมดจำกัดโดเมน',
      })
      return
    }
    const nextHosts = allowedHosts.filter((item) => item !== host)
    setPolicyBusy(true)
    try {
      await onSaveSettings({ allowedWorkHosts: nextHosts })
      setPolicyMessage({ tone: 'info', text: `ลบโดเมน "${host}" แล้ว` })
    } catch (err) {
      setPolicyMessage({ tone: 'error', text: err.message })
    } finally {
      setPolicyBusy(false)
    }
  }

  async function handleImportHostsFromSites() {
    setPolicyMessage(null)
    const toAdd = []
    for (const site of workSites) {
      const host = normalizeAllowedHost(site.url)
      if (!host) continue
      if (isAllowedWorkHost(`https://${host}`, allowedHosts, true)) continue
      if (!toAdd.includes(host)) toAdd.push(host)
    }
    if (toAdd.length === 0) {
      setPolicyMessage({
        tone: 'info',
        text: 'โดเมนของเว็บงานที่บันทึกไว้ทั้งหมดได้รับอนุญาตอยู่แล้ว',
      })
      return
    }
    if (allowedHosts.length + toAdd.length > MAX_ALLOWED_HOSTS) {
      setPolicyMessage({
        tone: 'error',
        text: `รวมแล้วเกินจำนวนสูงสุด ${MAX_ALLOWED_HOSTS} โดเมน`,
      })
      return
    }

    setPolicyBusy(true)
    try {
      await onSaveSettings({
        allowedWorkHosts: [...allowedHosts, ...toAdd],
      })
      setPolicyMessage({
        tone: 'success',
        text: `เพิ่มโดเมนจากเว็บงานที่บันทึกไว้ ${toAdd.length} รายการแล้ว (${toAdd.join(', ')})`,
      })
    } catch (err) {
      setPolicyMessage({ tone: 'error', text: err.message })
    } finally {
      setPolicyBusy(false)
    }
  }

  return (
    <>
      {/* Section A: Bookmarks / Multi-site */}
      <SettingRow
        title={`รายการเว็บงาน (${workSites.length}/${MAX_WORK_SITES})`}
        description="บันทึกหลายเว็บงานเพื่อสลับใช้งานได้ทันทีจากแถบด้านบนของหน้าสถานี · รองรับเฉพาะ https://"
        stacked
      >
        {activeUrl && (
          <div className="work-site-active-bar">
            <div className="work-site-active-info">
              <span className="tag tag-accent tag-compact">กำลังเปิดอยู่</span>
              <span className="mono truncate" title={activeUrl}>
                {activeUrl}
              </span>
            </div>
            <div className="toolbar-group">
              {!activeInList && workSites.length < MAX_WORK_SITES && (
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={siteBusy}
                  onClick={() => void handleSaveActiveToBookmarks()}
                >
                  บันทึกเข้ารายการ
                </button>
              )}
              <button
                type="button"
                className="btn btn-sm"
                disabled={siteBusy}
                onClick={() => void handleCloseActiveSite()}
              >
                ปิดเว็บงานที่เปิดอยู่
              </button>
            </div>
          </div>
        )}

        {workSites.length > 0 && (
          <ul className="work-site-list">
            {workSites.map((site) => {
              const normalized = normalizeUrl(site.url)
              const isActive = Boolean(activeUrl && normalized === activeUrl)
              const isBlocked = Boolean(
                restrictHosts && !isAllowedWorkHost(site.url, allowedHosts, true),
              )
              const isEditing = editingId === site.id

              if (isEditing) {
                return (
                  <li key={site.id} className="work-site-item is-editing">
                    <form className="work-site-edit-form" onSubmit={(e) => void handleSaveEdit(e)}>
                      <input
                        className="input work-site-name-input"
                        value={editName}
                        disabled={siteBusy}
                        maxLength={MAX_WORK_SITE_NAME_CHARS}
                        onChange={(e) => setEditName(e.target.value)}
                        placeholder="ชื่อเว็บ (ไม่บังคับ)"
                        aria-label="ชื่อเว็บงาน"
                        autoComplete="off"
                      />
                      <input
                        className="input input-grow mono"
                        value={editUrl}
                        disabled={siteBusy}
                        onChange={(e) => setEditUrl(e.target.value)}
                        placeholder="https://..."
                        aria-label="URL เว็บงาน"
                        autoComplete="off"
                        spellCheck="false"
                      />
                      <div className="toolbar-group">
                        <button type="submit" className="btn btn-accent btn-sm" disabled={siteBusy}>
                          บันทึก
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm"
                          disabled={siteBusy}
                          onClick={cancelEdit}
                        >
                          ยกเลิก
                        </button>
                      </div>
                    </form>
                  </li>
                )
              }

              return (
                <li
                  key={site.id}
                  className={`work-site-item${isActive ? ' is-active' : ''}`}
                >
                  <div className="work-site-meta">
                    <div className="work-site-title-row">
                      <span className="work-site-name truncate">
                        {site.name || getWorkSiteLabel(site.url)}
                      </span>
                      {isActive && (
                        <span className="tag tag-accent tag-compact">ใช้งานอยู่</span>
                      )}
                      {isBlocked && (
                        <span className="tag tag-warning tag-compact">ถูกจำกัดโดเมน</span>
                      )}
                    </div>
                    <span className="work-site-url mono truncate" title={site.url}>
                      {site.url}
                    </span>
                  </div>
                  <div className="toolbar-group">
                    {!isActive && (
                      <button
                        type="button"
                        className="btn btn-sm"
                        disabled={siteBusy || isBlocked}
                        title={
                          isBlocked
                            ? 'โดเมนนี้ไม่อยู่ในรายการที่อนุญาต'
                            : 'เปิดใช้งานเว็บงานนี้ในหน้าสถานี'
                        }
                        onClick={() => void handleActivateSite(site.url)}
                      >
                        เปิดใช้งาน
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn btn-subtle btn-sm"
                      disabled={siteBusy}
                      onClick={() => startEdit(site)}
                    >
                      แก้ไข
                    </button>
                    <button
                      type="button"
                      className="btn btn-subtle btn-danger-outline btn-sm"
                      disabled={siteBusy}
                      onClick={() => void handleDeleteSite(site)}
                    >
                      ลบ
                    </button>
                  </div>
                </li>
              )
            })}
          </ul>
        )}

        <form className="work-site-add-form" onSubmit={(e) => void handleAddSite(e)}>
          <input
            id="work-site-name-input"
            className="input work-site-name-input"
            value={newName}
            disabled={siteBusy || workSites.length >= MAX_WORK_SITES}
            maxLength={MAX_WORK_SITE_NAME_CHARS}
            onChange={(e) => {
              setNewName(e.target.value)
              setSiteMessage(null)
            }}
            placeholder="ชื่อเว็บ (ไม่บังคับ)"
            aria-label="ชื่อเว็บงานใหม่"
            autoComplete="off"
          />
          <input
            id="work-url-input"
            className="input input-grow mono"
            value={newUrl}
            disabled={siteBusy || workSites.length >= MAX_WORK_SITES}
            onChange={(e) => {
              setNewUrl(e.target.value)
              setSiteMessage(null)
            }}
            placeholder="https://seller.shopee.co.th"
            aria-label="URL เว็บงานใหม่"
            autoComplete="off"
            spellCheck="false"
          />
          <button
            className="btn btn-accent"
            type="submit"
            disabled={siteBusy || !newUrl.trim() || workSites.length >= MAX_WORK_SITES}
          >
            เพิ่มเว็บงาน
          </button>
        </form>

        <div className="work-site-presets">
          <span className="work-site-presets-label">เพิ่มด่วน:</span>
          {WORK_SITE_PRESETS.map((preset) => {
            const exists = workSites.some(
              (site) => normalizeUrl(site.url) === normalizeUrl(preset.url),
            )
            return (
              <button
                key={preset.url}
                type="button"
                className={`btn btn-sm work-preset-chip${exists ? ' is-added' : ''}`}
                disabled={siteBusy || exists || workSites.length >= MAX_WORK_SITES}
                title={exists ? `${preset.name} อยู่ในรายการแล้ว` : `เพิ่ม ${preset.url}`}
                onClick={() => void handleQuickAddPreset(preset)}
              >
                <Icon name={exists ? 'success' : 'globe'} size={13} />
                {preset.name}
              </button>
            )
          })}
        </div>

        <FormMessage message={siteMessage} />
      </SettingRow>

      {/* Section B: Domain Allowlist Policy */}
      <SettingRow
        title="นโยบายการอนุญาตโดเมน"
        description="เลือกว่าจะอนุญาตเว็บงาน HTTPS สาธารณะทุกเว็บ หรือจำกัดเฉพาะโดเมนที่กำหนดไว้"
      >
        <Segmented
          label="นโยบายการอนุญาตโดเมน"
          value={restrictHosts ? 'restricted' : 'open'}
          options={POLICY_OPTIONS}
          disabled={policyBusy}
          onChange={(val) => void handleToggleRestrict(val)}
        />
      </SettingRow>

      <div className="setting-row-messages work-policy-note">
        <InfoBar tone="info">
          หน้าต่างเว็บงานทำงานแยกส่วน (ไม่มีสิทธิ์เรียก Tauri IPC ของโปรแกรม)
          และบล็อกการดาวน์โหลดไฟล์ สิทธิ์กล้อง/ไมค์/ตำแหน่ง รวมถึง <code>http://</code>,{' '}
          <code>localhost</code>, <code>.local</code> และ IP address เสมอในทุกโหมด
        </InfoBar>
        {!restrictHosts && <FormMessage message={policyMessage} />}
      </div>

      {restrictHosts && (
        <SettingRow
          title={`โดเมนที่อนุญาต (${allowedHosts.length})`}
          description="อนุญาตโดเมนย่อยให้อัตโนมัติ (เช่น shopee.co.th จะเปิด seller.shopee.co.th ได้ด้วย)"
          htmlFor="work-allowed-host-input"
          stacked
        >
          <div className="work-host-chips">
            {allowedHosts.map((host) => (
              <span key={host} className="work-host-chip">
                <span className="mono">{host}</span>
                <button
                  type="button"
                  className="work-host-chip-remove"
                  disabled={policyBusy}
                  aria-label={`ลบโดเมน ${host}`}
                  title={`ลบ ${host}`}
                  onClick={() => void handleRemoveHost(host)}
                >
                  <Icon name="close" size={12} />
                </button>
              </span>
            ))}
          </div>

          <form className="inline-form work-host-add-form" onSubmit={(e) => void handleAddHost(e)}>
            <input
              id="work-allowed-host-input"
              className="input input-grow mono"
              value={hostInput}
              disabled={policyBusy || allowedHosts.length >= MAX_ALLOWED_HOSTS}
              onChange={(e) => {
                setHostInput(e.target.value)
                setPolicyMessage(null)
              }}
              placeholder="เช่น shopee.co.th หรือ https://seller.shopee.co.th"
              autoComplete="off"
              spellCheck="false"
            />
            <button
              type="submit"
              className="btn btn-accent"
              disabled={policyBusy || !hostInput.trim() || allowedHosts.length >= MAX_ALLOWED_HOSTS}
            >
              เพิ่มโดเมน
            </button>
          </form>

          {workSites.length > 0 && (
            <div className="work-host-actions">
              <button
                type="button"
                className="btn btn-sm"
                disabled={policyBusy}
                onClick={() => void handleImportHostsFromSites()}
              >
                <Icon name="globe" size={13} />
                เพิ่มโดเมนจากเว็บงานที่บันทึกไว้
              </button>
            </div>
          )}

          <FormMessage message={policyMessage} />
        </SettingRow>
      )}
    </>
  )
}

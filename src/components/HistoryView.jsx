import { useRef } from 'react'
import { formatBytes, formatDateShort, formatElapsed } from '../lib/format.js'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'
import VideoDetail from './VideoDetail.jsx'

export default function HistoryView({
  history,
  hasMore,
  loading,
  error,
  search,
  onSearchChange,
  dateFrom,
  onDateFromChange,
  dateTo,
  onDateToChange,
  onSearch,
  onReset,
  onLoadMore,
  selected,
  onSelect,
  onTogglePin,
  retentionDays,
}) {
  const rowRefs = useRef([])
  const filtersActive = Boolean(search || dateFrom || dateTo)
  const selectedIndex = selected ? history.findIndex((item) => item.file === selected.file) : -1

  function moveSelection(delta) {
    if (!history.length) return
    const start = selectedIndex < 0 ? (delta > 0 ? -1 : history.length) : selectedIndex
    const next = Math.min(history.length - 1, Math.max(0, start + delta))
    onSelect(history[next])
    const row = rowRefs.current[next]
    if (row) {
      row.focus()
      row.scrollIntoView({ block: 'nearest' })
    }
  }

  function handleListKeyDown(event) {
    if (event.key === 'ArrowDown') {
      event.preventDefault()
      moveSelection(1)
    } else if (event.key === 'ArrowUp') {
      event.preventDefault()
      moveSelection(-1)
    } else if (event.key === 'Home') {
      event.preventDefault()
      moveSelection(-history.length)
    } else if (event.key === 'End') {
      event.preventDefault()
      moveSelection(history.length)
    }
  }

  const retentionText =
    retentionDays === 0
      ? 'ไม่ลบคลิปอัตโนมัติ'
      : `ลบอัตโนมัติหลัง ${retentionDays ?? 30} วัน (ยกเว้นคลิปที่ปักหมุด)`

  return (
    <div className="history-view">
      <section className="history-list-pane">
        <header className="view-header">
          <div>
            <h1 className="view-title">คลิปย้อนหลัง</h1>
            <p className="view-subtitle">{retentionText}</p>
          </div>
        </header>

        <form
          className="filter-bar"
          onSubmit={(event) => {
            event.preventDefault()
            onSearch()
          }}
        >
          <label className="search-box">
            <Icon name="search" size={15} />
            <input
              value={search}
              onChange={(event) => onSearchChange(event.target.value)}
              placeholder="ค้นหาออเดอร์ / ผู้บันทึก / สถานี"
              aria-label="ค้นหาคลิป"
              spellCheck="false"
            />
          </label>
          <label className="date-field">
            <span>ตั้งแต่</span>
            <input
              type="date"
              value={dateFrom}
              max={dateTo || undefined}
              onChange={(event) => onDateFromChange(event.target.value)}
            />
          </label>
          <label className="date-field">
            <span>ถึง</span>
            <input
              type="date"
              value={dateTo}
              min={dateFrom || undefined}
              onChange={(event) => onDateToChange(event.target.value)}
            />
          </label>
          <button className="btn btn-accent btn-sm" type="submit" disabled={loading}>
            ค้นหา
          </button>
          {filtersActive && (
            <button className="btn btn-subtle btn-sm" type="button" onClick={onReset}>
              ล้างตัวกรอง
            </button>
          )}
        </form>

        {error && (
          <div className="pane-message">
            <InfoBar tone="error">{error}</InfoBar>
          </div>
        )}

        <div className="data-table">
          <div className="data-table-head" aria-hidden="true">
            <span>ออเดอร์</span>
            <span>วันที่ · เวลา</span>
            <span className="num">ความยาว</span>
            <span>ผู้บันทึก</span>
            <span>สถานี</span>
            <span className="num">ขนาด</span>
          </div>
          <div
            className="data-table-body"
            role="listbox"
            aria-label="รายการคลิป"
            onKeyDown={handleListKeyDown}
          >
            {history.map((item, index) => {
              const active = selected?.file === item.file
              return (
                <button
                  key={item.file}
                  ref={(el) => {
                    rowRefs.current[index] = el
                  }}
                  type="button"
                  role="option"
                  aria-selected={active}
                  tabIndex={active || (selectedIndex < 0 && index === 0) ? 0 : -1}
                  className={`data-row${active ? ' is-selected' : ''}`}
                  onClick={() => onSelect(item)}
                >
                  <span className="cell-order">
                    <span className="truncate">{item.order}</span>
                    {item.pinned && (
                      <span className="pin-mark" title="ปักหมุดกันลบ">
                        <Icon name="pin" size={12} />
                      </span>
                    )}
                  </span>
                  <span className="truncate">{formatDateShort(item.created_at)}</span>
                  <span className="num">{formatElapsed(item.duration_ms)}</span>
                  <span className="truncate">{item.operator || '-'}</span>
                  <span className="truncate">{item.station || '-'}</span>
                  <span className="num">{formatBytes(item.bytes)}</span>
                </button>
              )
            })}

            {!history.length && !loading && (
              <div className="empty-state empty-state-inline">
                <Icon name="clips" size={26} strokeWidth={1.4} />
                <p className="empty-state-title">
                  {filtersActive ? 'ไม่พบคลิปที่ตรงกับตัวกรอง' : 'ยังไม่มีคลิป'}
                </p>
              </div>
            )}
            {loading && !history.length && (
              <div className="empty-state empty-state-inline">
                <span className="spinner" aria-hidden="true" />
                <p className="empty-state-text">กำลังโหลด...</p>
              </div>
            )}
          </div>
        </div>

        <footer className="pane-footer">
          <span className="text-secondary">
            {history.length ? `แสดง ${history.length} รายการ${hasMore ? ' (ยังมีเพิ่มเติม)' : ''}` : ''}
          </span>
          {hasMore && (
            <button
              type="button"
              className="btn btn-sm"
              disabled={loading}
              onClick={onLoadMore}
            >
              {loading ? 'กำลังโหลด...' : 'โหลดเพิ่มเติม'}
            </button>
          )}
        </footer>
      </section>

      <section className="history-detail-pane">
        {selected ? (
          <VideoDetail key={selected.file} video={selected} onTogglePin={onTogglePin} />
        ) : (
          <div className="empty-state">
            <div className="empty-state-icon">
              <Icon name="play" size={26} />
            </div>
            <p className="empty-state-title">เลือกคลิปเพื่อเล่นและดูรายละเอียด</p>
            <p className="empty-state-text">ใช้ปุ่มลูกศร ↑ ↓ เพื่อเลื่อนระหว่างคลิปได้</p>
          </div>
        )}
      </section>
    </div>
  )
}

import { useEffect, useRef, useState } from 'react'
import {
  WEEKDAY_LABELS,
  buildMonthGrid,
  formatCompactBytes,
  formatMonthLabel,
  monthDateRange,
} from '../lib/calendarBrowser.js'
import { formatBytes, formatDateShort, formatElapsed } from '../lib/format.js'
import { describeVideoOrigin } from '../lib/recordingStatus.js'
import Icon from './Icon.jsx'
import InfoBar from './InfoBar.jsx'
import VideoDetail from './VideoDetail.jsx'

export default function HistoryView({
  history,
  hasMore,
  loading,
  error,
  notice = '',
  onDismissNotice = null,
  search,
  onSearchChange,
  dateFrom,
  onDateFromChange,
  dateTo,
  onDateToChange,
  onSelectDateRange,
  videoCalendar = { months: [], days: [] },
  onSearch,
  onReset,
  onRefresh = null,
  onLoadMore,
  selected,
  onSelect,
  onTogglePin,
  onClipMissing = null,
  onPlaybackError = null,
  onOpenedExternal = null,
  retentionDays,
}) {
  const rowRefs = useRef([])
  const [calendarOpen, setCalendarOpen] = useState(true)
  const [selectedMonth, setSelectedMonth] = useState('')
  const [onlyMissing, setOnlyMissing] = useState(false)
  const months = videoCalendar?.months ?? []
  const days = videoCalendar?.days ?? []

  useEffect(() => {
    if (!months.length) {
      setSelectedMonth('')
      return
    }
    if (!selectedMonth || !months.some((m) => m.month === selectedMonth)) {
      setSelectedMonth(months[0].month)
    }
  }, [months, selectedMonth])

  const activeMonth = selectedMonth || months[0]?.month || ''
  const monthGrid = activeMonth ? buildMonthGrid(activeMonth, days) : null
  const missingCount = history.reduce((count, item) => count + (item?.missing ? 1 : 0), 0)
  const displayedHistory = onlyMissing ? history.filter((item) => Boolean(item?.missing)) : history
  const filtersActive = Boolean(search || dateFrom || dateTo || onlyMissing)
  const selectedIndex = selected
    ? displayedHistory.findIndex((item) => item.file === selected.file)
    : -1

  function moveSelection(delta) {
    if (!displayedHistory.length) return
    const start = selectedIndex < 0 ? (delta > 0 ? -1 : displayedHistory.length) : selectedIndex
    const next = Math.min(displayedHistory.length - 1, Math.max(0, start + delta))
    onSelect(displayedHistory[next])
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
      moveSelection(-displayedHistory.length)
    } else if (event.key === 'End') {
      event.preventDefault()
      moveSelection(displayedHistory.length)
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
          {onRefresh && (
            <button
              type="button"
              className="btn btn-subtle btn-sm"
              disabled={loading}
              title="ตรวจสอบไฟล์ในโฟลเดอร์และอัปเดตรายการคลิป"
              onClick={onRefresh}
            >
              <Icon name="refresh" size={14} />
              {loading ? 'กำลังโหลด...' : 'รีเฟรช'}
            </button>
          )}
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
          <label className="filter-toggle" htmlFor="history-missing-only">
            <input
              id="history-missing-only"
              type="checkbox"
              checked={onlyMissing}
              onChange={(event) => setOnlyMissing(event.target.checked)}
            />
            <span>
              ไม่พบไฟล์ในดิสก์
              {missingCount > 0 ? ` (${missingCount})` : ''}
            </span>
          </label>
          <button className="btn btn-accent btn-sm" type="submit" disabled={loading}>
            ค้นหา
          </button>
          {filtersActive && (
            <button
              className="btn btn-subtle btn-sm"
              type="button"
              onClick={() => {
                setOnlyMissing(false)
                onReset()
              }}
            >
              ล้างตัวกรอง
            </button>
          )}
        </form>

        {months.length > 0 && (
          <div className="calendar-browser">
            <div className="calendar-bar">
              <div className="calendar-bar-left">
                <span className="calendar-title">ปฏิทินเดือน / วันที่</span>
                <select
                  className="calendar-select"
                  aria-label="เลือกเดือนที่บันทึก"
                  value={activeMonth}
                  onChange={(event) => setSelectedMonth(event.target.value)}
                >
                  {months.map((m) => (
                    <option key={m.month} value={m.month}>
                      {formatMonthLabel(m.month)} · {m.count} คลิป ({formatCompactBytes(m.bytes)})
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={loading || !activeMonth}
                  onClick={() => {
                    const range = monthDateRange(activeMonth)
                    onSelectDateRange?.(range.from, range.to)
                  }}
                >
                  ทั้งเดือน
                </button>
                {(dateFrom || dateTo) && (
                  <button
                    type="button"
                    className="btn btn-subtle btn-sm"
                    disabled={loading}
                    onClick={() => onSelectDateRange?.('', '')}
                  >
                    แสดงทั้งหมด
                  </button>
                )}
              </div>
              <button
                type="button"
                className="btn btn-subtle btn-sm"
                onClick={() => setCalendarOpen((v) => !v)}
              >
                {calendarOpen ? 'ซ่อนปฏิทิน' : 'แสดงปฏิทิน'}
              </button>
            </div>

            {calendarOpen && monthGrid && (
              <div className="calendar-grid" role="grid" aria-label={monthGrid.label}>
                {WEEKDAY_LABELS.map((label) => (
                  <div key={label} className="calendar-weekday" aria-hidden="true">
                    {label}
                  </div>
                ))}
                {Array.from({ length: monthGrid.leadingBlanks }, (_, idx) => (
                  <div key={`blank-${idx}`} className="calendar-blank" aria-hidden="true" />
                ))}
                {monthGrid.cells.map((cell) => {
                  const isSelected = dateFrom === cell.dateKey && dateTo === cell.dateKey
                  const cls = [
                    'calendar-day',
                    cell.hasVideos ? 'has-videos' : '',
                    isSelected ? 'is-selected' : '',
                  ]
                    .filter(Boolean)
                    .join(' ')
                  return (
                    <button
                      key={cell.dateKey}
                      type="button"
                      className={cls}
                      disabled={loading || (!cell.hasVideos && !isSelected)}
                      title={
                        cell.hasVideos
                          ? `${cell.dateKey}: ${cell.count} คลิป (${formatCompactBytes(cell.bytes)})`
                          : `${cell.dateKey}: ไม่มีคลิป`
                      }
                      onClick={() => {
                        if (isSelected) {
                          onSelectDateRange?.('', '')
                        } else {
                          onSelectDateRange?.(cell.dateKey, cell.dateKey)
                        }
                      }}
                    >
                      <span className="calendar-day-num">{cell.day}</span>
                      {cell.hasVideos && <span className="calendar-count">{cell.count}</span>}
                    </button>
                  )
                })}
              </div>
            )}
          </div>
        )}

        {error && (
          <div className="pane-message">
            <InfoBar tone="error">{error}</InfoBar>
          </div>
        )}
        {notice && (
          <div className="pane-message">
            <InfoBar tone="info" onDismiss={onDismissNotice}>
              {notice}
            </InfoBar>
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
            {displayedHistory.map((item, index) => {
              const active = selected?.file === item.file
              const originBadge = describeVideoOrigin(item.origin)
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
                  className={`data-row${active ? ' is-selected' : ''}${item.missing ? ' is-missing' : ''}`}
                  onClick={() => onSelect(item)}
                >
                  <span className="cell-order">
                    <span className="truncate">{item.order}</span>
                    {item.missing && (
                      <span className="tag tag-warning tag-compact" title="ไม่พบไฟล์ในดิสก์">
                        ไม่พบไฟล์ในดิสก์
                      </span>
                    )}
                    {originBadge && (
                      <span
                        className={`tag tag-compact${originBadge.tone === 'info' ? ' tag-info' : ''}`}
                        title={originBadge.title}
                      >
                        {originBadge.label}
                      </span>
                    )}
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

            {!displayedHistory.length && !loading && (
              <div className="empty-state empty-state-inline">
                <Icon name="clips" size={26} strokeWidth={1.4} />
                <p className="empty-state-title">
                  {filtersActive ? 'ไม่พบคลิปที่ตรงกับตัวกรอง' : 'ยังไม่มีคลิป'}
                </p>
                {filtersActive && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => {
                      setOnlyMissing(false)
                      onReset()
                    }}
                  >
                    แสดงคลิปทั้งหมด
                  </button>
                )}
              </div>
            )}
            {loading && !displayedHistory.length && (
              <div className="empty-state empty-state-inline">
                <span className="spinner" aria-hidden="true" />
                <p className="empty-state-text">กำลังโหลด...</p>
              </div>
            )}
          </div>
        </div>

        <footer className="pane-footer">
          <span className="text-secondary">
            {displayedHistory.length
              ? `แสดง ${displayedHistory.length} รายการ${onlyMissing && history.length !== displayedHistory.length ? ` (จาก ${history.length})` : ''}${hasMore ? ' (ยังมีเพิ่มเติม)' : ''}`
              : ''}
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
          <VideoDetail
            key={selected.file}
            video={selected}
            onTogglePin={onTogglePin}
            onClipMissing={onClipMissing}
            onPlaybackError={onPlaybackError}
            onOpenedExternal={onOpenedExternal}
          />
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

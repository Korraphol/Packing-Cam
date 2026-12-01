import assert from 'node:assert/strict'
import test from 'node:test'
import {
  buildMonthGrid,
  formatCompactBytes,
  formatMonthLabel,
  monthDateRange,
} from './calendarBrowser.js'

test('formatMonthLabel and monthDateRange format Thai labels and leap years accurately', () => {
  assert.equal(formatMonthLabel('2026-12'), 'ธันวาคม 2026 (2026-12)')
  assert.deepEqual(monthDateRange('2026-12'), { from: '2026-12-01', to: '2026-12-31' })
  assert.deepEqual(monthDateRange('2024-02'), { from: '2024-02-01', to: '2024-02-29' })
  assert.deepEqual(monthDateRange('2026-02'), { from: '2026-02-01', to: '2026-02-28' })
})

test('formatCompactBytes formats MB and GB cleanly', () => {
  assert.equal(formatCompactBytes(12.4 * 1024 * 1024), '12.4 MB')
  assert.equal(formatCompactBytes(1.25 * 1024 * 1024 * 1024), '1.25 GB')
})

test('buildMonthGrid maps day counts and leading blanks for December 2026', () => {
  const grid = buildMonthGrid('2026-12', [
    { date: '2026-12-01', month: '2026-12', count: 3, bytes: 3000 },
    { date: '2026-12-15', month: '2026-12', count: 1, bytes: 1000 },
  ])
  // 2026-12-01 is Tuesday -> Sunday(0), Monday(1) => 2 leading blanks.
  assert.equal(grid.leadingBlanks, 2)
  assert.equal(grid.cells.length, 31)
  assert.equal(grid.cells[0].dateKey, '2026-12-01')
  assert.equal(grid.cells[0].count, 3)
  assert.equal(grid.cells[0].hasVideos, true)
  assert.equal(grid.cells[1].hasVideos, false)
  assert.equal(grid.cells[14].dateKey, '2026-12-15')
  assert.equal(grid.cells[14].count, 1)
})

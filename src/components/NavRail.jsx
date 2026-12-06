import Icon from './Icon.jsx'

const VIEWS = [
  { id: 'station', label: 'สถานี', icon: 'camera', shortcut: 'Ctrl+1' },
  { id: 'history', label: 'คลิป', icon: 'clips', shortcut: 'Ctrl+2' },
]

function RailButton({
  active = false,
  icon,
  label,
  title,
  onClick,
  badge = false,
  badgeCount = 0,
}) {
  return (
    <button
      type="button"
      className={`rail-button${active ? ' is-active' : ''}`}
      aria-current={active ? 'page' : undefined}
      title={title}
      onClick={onClick}
    >
      <span className="rail-icon">
        <Icon name={icon} size={20} />
        {badgeCount > 0 ? (
          <span className="rail-badge-count" aria-label={`${badgeCount} เหตุการณ์รอรายงาน`}>
            {badgeCount > 9 ? '9+' : badgeCount}
          </span>
        ) : (
          badge && <span className="rail-badge" aria-hidden="true" />
        )}
      </span>
      <span className="rail-label">{label}</span>
    </button>
  )
}

export default function NavRail({
  view,
  onNavigate,
  recording = false,
  reportBadgeCount = 0,
  resolvedTheme,
  onToggleTheme,
  onOpenReport = null,
}) {
  const nextThemeLabel = resolvedTheme === 'dark' ? 'โหมดสว่าง' : 'โหมดมืด'
  const reportTitle =
    reportBadgeCount > 0
      ? `รายงานปัญหา (${reportBadgeCount} เหตุการณ์รอรายงาน)`
      : 'รายงานปัญหา (ส่งเข้า GitHub Issues พร้อม log)'
  return (
    <nav className="nav-rail" aria-label="เมนูหลัก">
      <div className="rail-brand" title="Packing Cam">
        <Icon name="package" size={18} strokeWidth={2} />
      </div>

      {VIEWS.map((item) => (
        <RailButton
          key={item.id}
          active={view === item.id}
          icon={item.icon}
          label={item.label}
          title={`${item.label} (${item.shortcut})`}
          badge={item.id === 'station' && recording}
          onClick={() => onNavigate(item.id)}
        />
      ))}

      <div className="rail-spacer" />

      {onOpenReport && (
        <RailButton
          icon="bug"
          label="รายงาน"
          title={reportTitle}
          badgeCount={reportBadgeCount}
          onClick={onOpenReport}
        />
      )}

      <RailButton
        icon={resolvedTheme === 'dark' ? 'sun' : 'moon'}
        label={resolvedTheme === 'dark' ? 'สว่าง' : 'มืด'}
        title={`เปลี่ยนเป็น${nextThemeLabel}`}
        onClick={onToggleTheme}
      />
      <RailButton
        active={view === 'settings'}
        icon="settings"
        label="ตั้งค่า"
        title="ตั้งค่า (Ctrl+3)"
        onClick={() => onNavigate('settings')}
      />
    </nav>
  )
}

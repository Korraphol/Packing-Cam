import Icon from './Icon.jsx'

const VIEWS = [
  { id: 'station', label: 'สถานี', icon: 'camera', shortcut: 'Ctrl+1' },
  { id: 'history', label: 'คลิป', icon: 'clips', shortcut: 'Ctrl+2' },
]

function RailButton({ active = false, icon, label, title, onClick, badge = false }) {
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
        {badge && <span className="rail-badge" aria-hidden="true" />}
      </span>
      <span className="rail-label">{label}</span>
    </button>
  )
}

export default function NavRail({
  view,
  onNavigate,
  recording = false,
  resolvedTheme,
  onToggleTheme,
  onOpenReport = null,
}) {
  const nextThemeLabel = resolvedTheme === 'dark' ? 'โหมดสว่าง' : 'โหมดมืด'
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
          title="รายงานปัญหา (ส่งเข้า GitHub Issues พร้อม log)"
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

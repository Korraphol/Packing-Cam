import Icon from './Icon.jsx'

const TONE_ICON = {
  info: 'info',
  success: 'success',
  warning: 'warning',
  error: 'error',
}

// Fluent-style message bar used for inline notices, warnings and errors.
export default function InfoBar({ tone = 'info', title = '', children, onDismiss = null, action = null }) {
  return (
    <div className={`infobar infobar-${tone}`} role={tone === 'error' ? 'alert' : 'status'}>
      <Icon name={TONE_ICON[tone] ?? 'info'} size={16} className="infobar-icon" />
      <div className="infobar-body">
        {title && <strong className="infobar-title">{title}</strong>}
        {children && <span className="infobar-text">{children}</span>}
      </div>
      {action}
      {onDismiss && (
        <button
          type="button"
          className="btn btn-subtle btn-icon btn-sm infobar-close"
          title="ปิดข้อความ"
          aria-label="ปิดข้อความ"
          onClick={onDismiss}
        >
          <Icon name="close" size={14} />
        </button>
      )}
    </div>
  )
}

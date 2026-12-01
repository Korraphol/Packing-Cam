import Icon from './Icon.jsx'

export function SettingsGroup({ id, icon, title, description = '', aside = null, children }) {
  return (
    <section className="settings-group" id={`settings-${id}`} data-section={id}>
      <header className="settings-group-head">
        {icon && (
          <span className="settings-group-icon">
            <Icon name={icon} size={18} />
          </span>
        )}
        <div className="settings-group-titles">
          <h2>{title}</h2>
          {description && <p>{description}</p>}
        </div>
        {aside}
      </header>
      <div className="settings-card">{children}</div>
    </section>
  )
}

// One line of a settings card: label/description on the left, control on the right.
// `stacked` puts the control under the label for wide inputs.
export function SettingRow({ title, description = '', htmlFor, stacked = false, children }) {
  const Label = htmlFor ? 'label' : 'div'
  return (
    <div className={`setting-row${stacked ? ' is-stacked' : ''}`}>
      <Label className="setting-label" htmlFor={htmlFor}>
        <span className="setting-title">{title}</span>
        {description && <span className="setting-description">{description}</span>}
      </Label>
      <div className="setting-control">{children}</div>
    </div>
  )
}

export function Segmented({ value, options, onChange, disabled = false, label }) {
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          role="radio"
          aria-checked={value === option.value}
          className={`segmented-item${value === option.value ? ' is-selected' : ''}`}
          disabled={disabled}
          onClick={() => {
            if (value !== option.value) onChange(option.value)
          }}
        >
          {option.icon && <Icon name={option.icon} size={15} />}
          {option.label}
        </button>
      ))}
    </div>
  )
}

export function FormMessage({ message }) {
  if (!message?.text) return null
  return (
    <p className={`form-message is-${message.tone || 'info'}`} role={message.tone === 'error' ? 'alert' : 'status'}>
      <Icon name={message.tone === 'error' ? 'error' : message.tone === 'success' ? 'success' : 'info'} size={14} />
      <span>{message.text}</span>
    </p>
  )
}

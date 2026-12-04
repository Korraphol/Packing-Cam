import { Component } from 'react'
import { getRuntimeInfo, recordUiError, sendUiHeartbeat } from '../lib/api.js'
import { HEARTBEAT_INTERVAL_MS, normalizeUiError } from '../lib/issueReport.js'
import { isTauriRuntime } from '../lib/tauri.js'
import Icon from './Icon.jsx'
import ReportIssueDialog from './ReportIssueDialog.jsx'

// Last line of defence: a render error would otherwise leave a blank window. Shows what
// happened, offers to report it, and reloads the UI (recording keeps running in the
// backend and is re-synced after reload).
export default class ErrorBoundary extends Component {
  constructor(props) {
    super(props)
    this.state = { error: null, incident: null, runtime: null, reportOpen: false }
  }

  static getDerivedStateFromError(error) {
    return { error }
  }

  componentDidCatch(error, info) {
    if (!isTauriRuntime()) return
    // App's heartbeat unmounted with it; keep the hang watchdog from flagging this screen.
    if (!this.heartbeat) {
      const beat = () => sendUiHeartbeat(document.visibilityState === 'visible').catch(() => {})
      beat()
      this.heartbeat = setInterval(beat, HEARTBEAT_INTERVAL_MS)
    }
    const { message, stack } = normalizeUiError(error)
    const fullStack = `${stack}\n\ncomponent stack:${info?.componentStack ?? ''}`
    recordUiError(message, fullStack, 'react')
      .then((incident) => {
        if (incident) this.setState({ incident })
      })
      .catch(() => {})
    getRuntimeInfo()
      .then((runtime) => this.setState({ runtime }))
      .catch(() => {})
  }

  componentWillUnmount() {
    clearInterval(this.heartbeat)
  }

  render() {
    const { error, incident, runtime, reportOpen } = this.state
    if (!error) return this.props.children

    return (
      <div className="crash-screen">
        <div className="crash-card">
          <Icon name="error" size={32} />
          <h1>หน้าจอโปรแกรมเกิดข้อผิดพลาด</h1>
          <p>
            การบันทึกวิดีโอที่กำลังทำงานอยู่ยังไม่หยุด กดโหลดหน้าจอใหม่เพื่อใช้งานต่อ
            และช่วยกดรายงานปัญหาเพื่อให้ผู้พัฒนาแก้ไขได้
          </p>
          <code className="crash-message selectable">{String(error?.message || error)}</code>
          <div className="toolbar-group">
            <button type="button" className="btn btn-accent" onClick={() => this.setState({ reportOpen: true })}>
              <Icon name="bug" size={15} />
              รายงานปัญหา
            </button>
            <button type="button" className="btn" onClick={() => window.location.reload()}>
              <Icon name="refresh" size={15} />
              โหลดหน้าจอใหม่
            </button>
          </div>
        </div>
        <ReportIssueDialog
          open={reportOpen}
          kind="ui_error"
          incidents={incident ? [incident] : []}
          hasToken={Boolean(runtime?.hasIssueToken)}
          hasRelay={Boolean(runtime?.hasIssueRelay)}
          canSubmitDirectly={
            typeof runtime?.canSubmitDirectly === 'boolean'
              ? runtime.canSubmitDirectly
              : Boolean(runtime?.hasIssueToken || runtime?.hasIssueRelay)
          }
          issueEndpoint={runtime?.issueEndpoint || ''}
          repo={runtime?.issueRepo || ''}
          redact={runtime?.issueRedact !== false}
          getContext={() => ({ crashedIn: 'react-render', message: String(error?.message || '') })}
          onClose={(outcome) =>
            this.setState({
              reportOpen: false,
              incident: outcome === 'later' ? incident : null,
            })
          }
        />
      </div>
    )
  }
}

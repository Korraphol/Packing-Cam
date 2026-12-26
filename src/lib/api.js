import { tauriInvoke } from './tauri.js'

export function listVideos(
  paramsOrOrder = '',
  limit = 50,
  offset = 0,
) {
  if (paramsOrOrder && typeof paramsOrOrder === 'object') {
    const {
      order = '',
      dateFrom = null,
      dateTo = null,
      limit: objLimit = 50,
      offset: objOffset = 0,
      beforeCreatedAt = null,
      beforeId = null,
    } = paramsOrOrder
    return tauriInvoke('list_videos', {
      order,
      dateFrom: dateFrom || null,
      dateTo: dateTo || null,
      limit: objLimit,
      offset: objOffset,
      beforeCreatedAt: beforeCreatedAt || null,
      beforeId: typeof beforeId === 'number' ? beforeId : null,
    })
  }
  return tauriInvoke('list_videos', { order: paramsOrOrder, limit, offset })
}

export function listVideoDates() {
  return tauriInvoke('list_video_dates')
}

export function getRuntimeInfo() {
  return tauriInvoke('get_runtime_info')
}

export function listNativeCameras() {
  return tauriInvoke('list_cameras')
}

export function startNativeCamera(config) {
  return tauriInvoke('start_camera', config)
}

export function stopNativeCamera(expectedGen = null) {
  return tauriInvoke('stop_camera', { expectedGen })
}

export function startNativeRecording(meta) {
  return tauriInvoke('start_recording', meta)
}

export function stopNativeRecording() {
  return tauriInvoke('stop_recording')
}

export function togglePinVideo(id, pinned) {
  return tauriInvoke('toggle_pin_video', { id, pinned })
}

export function openVideoInExplorer(file) {
  return tauriInvoke('open_video_in_explorer', { file })
}

export function exportVideoAs(file) {
  return tauriInvoke('export_video_as', { file })
}

export function verifyVideoIntegrity(file) {
  return tauriInvoke('verify_video_integrity', { file })
}

export function verifyAuditLog() {
  return tauriInvoke('verify_audit_log')
}

export function pickNativeVideoDir() {
  return tauriInvoke('pick_video_dir')
}

export function openNativeVideoDir() {
  return tauriInvoke('open_video_dir')
}

export function setVideoDir(path) {
  return tauriInvoke('set_video_dir', { path })
}

export function setWorkUrl(url) {
  return tauriInvoke('set_work_url', { url })
}

export function setWorkSiteSettings({
  workUrl = undefined,
  workSites = undefined,
  restrictWorkHosts = undefined,
  allowedWorkHosts = undefined,
} = {}) {
  return tauriInvoke('set_work_site_settings', {
    workUrl: workUrl === undefined ? null : workUrl,
    workSites: workSites === undefined ? null : workSites,
    restrictWorkHosts: restrictWorkHosts === undefined ? null : restrictWorkHosts,
    allowedWorkHosts: allowedWorkHosts === undefined ? null : allowedWorkHosts,
  })
}

export function setCameraSource(sourceType, cctvUrl) {
  return tauriInvoke('set_camera_source', { sourceType, cctvUrl })
}

export function setVideoQuality(quality) {
  return tauriInvoke('set_video_quality', { quality })
}

export function getCameraFocus() {
  return tauriInvoke('get_camera_focus')
}

export function setCameraFocus({ mode, value = null } = {}) {
  return tauriInvoke('set_camera_focus', { mode, value })
}

export function setRecordingPolicy(
  retentionDays,
  maxRecordingMinutes,
  autoCleanupMinFreeGb = 0,
) {
  return tauriInvoke('set_recording_policy', {
    retentionDays,
    maxRecordingMinutes,
    autoCleanupMinFreeGb,
  })
}

export function syncWorkWebview(params) {
  return tauriInvoke('sync_work_webview', params)
}

export function launchUninstaller() {
  return tauriInvoke('launch_uninstaller')
}

export function checkForUpdate() {
  return tauriInvoke('check_for_update')
}

export function setUpdateSettings({ token = null, clearToken = false } = {}) {
  return tauriInvoke('set_update_settings', { repo: null, token, clearToken })
}

export function installUpdate() {
  return tauriInvoke('install_update')
}

// Problem reports (GitHub Issues) — see src-tauri/src/issue_report/
export function getPendingIncidents() {
  return tauriInvoke('get_pending_incidents')
}

export function dismissIncidents(ids) {
  return tauriInvoke('dismiss_incidents', { ids })
}

export function recordUiError(message, stack = '', source = 'window') {
  return tauriInvoke('record_ui_error', { message, stack, source })
}

export function sendUiHeartbeat(visible) {
  return tauriInvoke('ui_heartbeat', { visible })
}

export function previewIssueReport(request) {
  return tauriInvoke('preview_issue_report', {
    request: {
      ...request,
      reportId: request?.reportId || undefined,
      activeOrder: request?.activeOrder || undefined,
      queuedOrder: request?.queuedOrder || undefined,
    },
  })
}

export function submitIssueReport(request, mode = 'auto') {
  return tauriInvoke('submit_issue_report', {
    request: {
      ...request,
      reportId: request?.reportId || undefined,
      activeOrder: request?.activeOrder || undefined,
      queuedOrder: request?.queuedOrder || undefined,
    },
    mode,
  })
}

export function setIssueReportSettings({
  repo = null,
  token = null,
  clearToken = false,
  redact = null,
  endpoint = null,
  clearEndpoint = false,
} = {}) {
  return tauriInvoke('set_issue_report_settings', {
    repo,
    token,
    clearToken,
    redact,
    endpoint,
    clearEndpoint,
  })
}

export function openIssueReportLink(url) {
  return tauriInvoke('open_issue_report_link', { url })
}

// Save dialog → `.txt` with machine info + the full log, for sending by hand.
// Resolves `null` when the user cancels the dialog.
export function exportLogs({ description = '', context = null } = {}) {
  return tauriInvoke('export_logs', { description, context })
}

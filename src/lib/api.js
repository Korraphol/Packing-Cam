import { tauriInvoke } from './tauri.js'

export function listVideos(order = '', limit = 50, offset = 0) {
  return tauriInvoke('list_videos', { order, limit, offset })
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

export function stopNativeCamera() {
  return tauriInvoke('stop_camera')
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

export function setCameraSource(sourceType, cctvUrl, options = {}) {
  return tauriInvoke('set_camera_source', {
    sourceType,
    cctvUrl,
    cctvUsername: options.cctvUsername ?? null,
    cctvPassword: options.cctvPassword ?? null,
    clearCctvPassword: options.clearCctvPassword ?? false,
  })
}

export function openWorkWindow(url) {
  return tauriInvoke('open_work_window', { url })
}

export function launchUninstaller() {
  return tauriInvoke('launch_uninstaller')
}

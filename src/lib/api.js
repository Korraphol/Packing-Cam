import { isTauriRuntime, tauriInvoke } from './tauri.js'

export async function saveCapture(dataUrl) {
  const res = await fetch('/api/captures', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ image: dataUrl }),
  })

  const body = await res.json().catch(() => ({}))
  if (!res.ok) {
    throw new Error(body?.error?.message ?? `HTTP ${res.status}`)
  }
  return body.data
}

export async function saveVideo(blob, order, durationMs, meta = {}) {
  const params = new URLSearchParams({
    order,
    duration: String(Math.max(0, Math.round(durationMs))),
    operator: meta.operator ?? '',
    station: meta.station ?? '',
    width: String(meta.width ?? 0),
    height: String(meta.height ?? 0),
    fps: String(meta.fps ?? 0),
  })

  const res = await fetch(`/api/videos?${params.toString()}`, {
    method: 'POST',
    headers: {
      'Content-Type': blob.type || 'video/webm',
    },
    body: blob,
  })

  const body = await res.json().catch(() => ({}))
  if (!res.ok) {
    throw new Error(body?.error?.message ?? `HTTP ${res.status}`)
  }
  return body.data
}

export async function listVideos(order = '', limit = 50) {
  if (isTauriRuntime()) {
    return tauriInvoke('list_videos', { order, limit })
  }
  const params = new URLSearchParams({
    order,
    limit: String(limit),
  })
  const res = await fetch(`/api/videos?${params.toString()}`)
  const body = await res.json().catch(() => ({}))
  if (!res.ok) {
    throw new Error(body?.error?.message ?? `HTTP ${res.status}`)
  }
  return body.data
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

export function pickNativeVideoDir() {
  return tauriInvoke('pick_video_dir')
}

export function openNativeVideoDir() {
  return tauriInvoke('open_video_dir')
}

export function setVideoDir(path) {
  return tauriInvoke('set_video_dir', { path })
}

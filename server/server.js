// ชั้น API — รับภาพ/วิดีโอจากหน้าเว็บและบันทึกลง captures/ หรือ videos/
// หน้าเว็บไม่เขียนไฟล์เอง; ทุกอย่างผ่าน API นี้

import { createServer } from 'node:http'
import { spawn } from 'node:child_process'
import { createReadStream, createWriteStream } from 'node:fs'
import { mkdir, readdir, readFile, rename, stat, unlink, writeFile } from 'node:fs/promises'
import { extname, join, resolve, sep } from 'node:path'
import { randomBytes } from 'node:crypto'
import { pathToFileURL } from 'node:url'
import { activateLicense, isEnforced, LicenseError, readLicenseStatus } from './license.js'

const HOST = '127.0.0.1'
const PORT = Number(process.env.PORT ?? 3001)
const CAPTURES_DIR = join(process.cwd(), 'captures')
const VIDEOS_DIR = join(process.cwd(), 'videos')
const DIST_DIR = join(process.cwd(), 'dist')
const MAX_BODY = 15 * 1024 * 1024
const MAX_IMAGE = 12 * 1024 * 1024
const MAX_VIDEO = 200 * 1024 * 1024
const ORPHAN_TEMP_MAX_AGE_MS = 60 * 60 * 1000
const RETENTION_DAYS = Number.isFinite(Number(process.env.RETENTION_DAYS))
  ? Number(process.env.RETENTION_DAYS)
  : 30
const FFMPEG = process.env.FFMPEG_PATH || 'ffmpeg'

const STATIC_MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.mjs': 'application/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.ico': 'image/x-icon',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
}

function sendJson(res, status, body) {
  res.writeHead(status, { 'Content-Type': 'application/json; charset=utf-8' })
  res.end(JSON.stringify(body))
}

function sendError(res, status, code, message) {
  sendJson(res, status, { error: { code, message } })
}

function readJson(req) {
  return new Promise((resolvePromise, reject) => {
    let raw = ''
    let finished = false
    req.on('data', (chunk) => {
      if (finished) return
      raw += chunk
      if (Buffer.byteLength(raw) > MAX_BODY) {
        finished = true
        reject(new Error('BODY_TOO_LARGE'))
        req.destroy()
      }
    })
    req.on('end', () => {
      if (finished) return
      finished = true
      if (!raw) return resolvePromise({})
      try {
        resolvePromise(JSON.parse(raw))
      } catch {
        reject(new Error('INVALID_JSON'))
      }
    })
    req.on('error', (err) => {
      if (!finished) {
        finished = true
        reject(err)
      }
    })
  })
}

function writeRequestToFile(req, filePath, maxBytes) {
  return new Promise((resolvePromise, reject) => {
    const out = createWriteStream(filePath)
    let total = 0
    let settled = false

    const fail = (err) => {
      if (settled) return
      settled = true
      out.destroy()
      void unlink(filePath).catch(() => {})
      reject(err)
    }

    req.on('data', (chunk) => {
      if (settled) return
      total += chunk.length
      if (total > maxBytes) {
        req.destroy()
        fail(new Error('BODY_TOO_LARGE'))
        return
      }
      if (!out.write(chunk)) {
        req.pause()
      }
    })

    out.on('drain', () => {
      if (!settled) req.resume()
    })

    req.on('end', () => {
      if (settled) return
      if (total === 0) {
        fail(new Error('EMPTY_VIDEO'))
        return
      }
      out.end()
    })

    req.on('aborted', () => fail(new Error('REQUEST_ABORTED')))
    req.on('error', fail)
    out.on('error', fail)

    out.on('finish', () => {
      if (settled) return
      settled = true
      resolvePromise(total)
    })
  })
}

function stamp() {
  const d = new Date()
  const pad = (n) => String(n).padStart(2, '0')
  return `${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}`
}

function stampFile() {
  const d = new Date()
  const pad = (n) => String(n).padStart(2, '0')
  return `${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}-${String(d.getMilliseconds()).padStart(3, '0')}`
}

function safeOrder(order) {
  return (
    order
      .replace(/[^A-Za-z0-9._-]+/g, '-')
      .replace(/^[-.]+|[-.]+$/g, '')
      .slice(0, 48) || 'order'
  )
}

function transcodeToMp4(inputPath, outputPath, ffmpegPath = FFMPEG) {
  return new Promise((resolvePromise, reject) => {
    const child = spawn(
      ffmpegPath,
      [
        '-y',
        '-i',
        inputPath,
        '-c:v',
        'libx264',
        '-preset',
        'veryfast',
        '-crf',
        '23',
        '-pix_fmt',
        'yuv420p',
        '-movflags',
        '+faststart',
        '-an',
        outputPath,
      ],
      { stdio: ['ignore', 'ignore', 'pipe'] },
    )

    let stderr = ''
    const timer = setTimeout(() => {
      child.kill('SIGKILL')
      reject(new Error('TRANSCODE_TIMEOUT'))
    }, 10 * 60 * 1000)

    child.stderr.on('data', (chunk) => {
      stderr = `${stderr}${chunk}`.slice(-2000)
    })
    child.on('error', (err) => {
      clearTimeout(timer)
      reject(err)
    })
    child.on('close', (code) => {
      clearTimeout(timer)
      if (code === 0) resolvePromise()
      else reject(new Error(`TRANSCODE_FAILED: ${stderr.slice(-500)}`))
    })
  })
}

function parseRange(rangeHeader, size) {
  const match = /^bytes=(\d*)-(\d*)$/.exec(String(rangeHeader).trim())
  if (!match) return null

  const [, rawStart, rawEnd] = match
  if (!rawStart && !rawEnd) return null

  if (!rawStart) {
    const suffix = Number(rawEnd)
    if (!Number.isSafeInteger(suffix) || suffix <= 0) return null
    const start = Math.max(0, size - suffix)
    return { start, end: size - 1 }
  }

  const start = Number(rawStart)
  const end = rawEnd ? Number(rawEnd) : size - 1
  if (
    !Number.isSafeInteger(start) ||
    !Number.isSafeInteger(end) ||
    start < 0 ||
    start > end ||
    end >= size
  ) {
    return null
  }
  return { start, end }
}

function pipeStreamToResponse(stream, res) {
  res.on('close', () => stream.destroy())
  stream.on('error', () => {
    if (!res.headersSent) {
      sendError(res, 500, 'READ_ERROR', 'อ่านไฟล์วิดีโอไม่สำเร็จ')
    } else {
      res.destroy()
    }
  })
  stream.pipe(res)
}

async function sendVideo(req, res, videosDir, name) {
  if (!/^[A-Za-z0-9._-]+\.(webm|mp4)$/.test(name)) {
    return sendError(res, 400, 'INVALID_NAME', 'ชื่อไฟล์ไม่ถูกต้อง')
  }

  const filePath = join(videosDir, name)
  let info
  try {
    info = await stat(filePath)
    if (!info.isFile()) throw new Error('NOT_FILE')
  } catch {
    return sendError(res, 404, 'NOT_FOUND', 'ไม่พบวิดีโอ')
  }

  const contentType = name.endsWith('.mp4') ? 'video/mp4' : 'video/webm'
  const size = info.size

  if (req.method === 'HEAD') {
    res.writeHead(200, {
      'Content-Type': contentType,
      'Content-Length': size,
      'Accept-Ranges': 'bytes',
      'Cache-Control': 'no-store',
    })
    return res.end()
  }

  const rangeHeader = req.headers.range
  if (rangeHeader) {
    if (size === 0) {
      res.writeHead(416, { 'Content-Range': 'bytes */0' })
      return res.end()
    }
    const range = parseRange(rangeHeader, size)
    if (!range) {
      res.writeHead(416, { 'Content-Range': `bytes */${size}` })
      return res.end()
    }
    const length = range.end - range.start + 1
    res.writeHead(206, {
      'Content-Type': contentType,
      'Content-Range': `bytes ${range.start}-${range.end}/${size}`,
      'Content-Length': length,
      'Accept-Ranges': 'bytes',
      'Cache-Control': 'no-store',
    })
    return pipeStreamToResponse(createReadStream(filePath, range), res)
  }

  res.writeHead(200, {
    'Content-Type': contentType,
    'Content-Length': size,
    'Accept-Ranges': 'bytes',
    'Cache-Control': 'no-store',
  })
  return pipeStreamToResponse(createReadStream(filePath), res)
}

async function readVideoIndex(videosDir) {
  let names = []
  try {
    names = await readdir(videosDir)
  } catch {
    return []
  }

  const items = []
  for (const name of names.filter((entry) => entry.endsWith('.json'))) {
    try {
      const meta = JSON.parse(await readFile(join(videosDir, name), 'utf8'))
      if (!meta?.file || !/^[A-Za-z0-9._-]+\.(webm|mp4)$/.test(meta.file)) continue
      items.push({
        ...meta,
        file: `videos/${meta.file}`,
        url: `/videos/${meta.file}`,
      })
    } catch {
      // Ignore a partially written or malformed sidecar.
    }
  }
  return items
}

export async function cleanupOldVideos(videosDir = VIDEOS_DIR, retentionDays = RETENTION_DAYS) {
  let names = []
  try {
    names = await readdir(videosDir)
  } catch {
    return 0
  }

  let removed = 0
  const now = Date.now()

  for (const name of names) {
    if (/\.(source\.webm|tmp\.mp4)$/.test(name)) {
      try {
        const tempPath = join(videosDir, name)
        const info = await stat(tempPath)
        if (now - info.mtimeMs > ORPHAN_TEMP_MAX_AGE_MS) {
          await unlink(tempPath).catch(() => {})
          removed += 1
        }
      } catch {
        // Ignore stat/unlink race.
      }
    }
  }

  if (!retentionDays) return removed
  const cutoff = now - retentionDays * 24 * 60 * 60 * 1000

  for (const name of names.filter((entry) => entry.endsWith('.json'))) {
    try {
      const metaPath = join(videosDir, name)
      const meta = JSON.parse(await readFile(metaPath, 'utf8'))
      const createdAt = Date.parse(meta?.created_at)
      if (!Number.isFinite(createdAt) || createdAt >= cutoff) continue
      if (meta?.file && /^[A-Za-z0-9._-]+\.(webm|mp4)$/.test(meta.file)) {
        await unlink(join(videosDir, meta.file)).catch(() => {})
      }
      await unlink(metaPath).catch(() => {})
      removed += 1
    } catch {
      // Ignore malformed sidecars.
    }
  }

  return removed
}

async function tryServeStatic(res, distDir, pathname) {
  const root = resolve(distDir)
  const indexPath = join(root, 'index.html')
  try {
    const indexStat = await stat(indexPath)
    if (!indexStat.isFile()) return false
  } catch {
    return false
  }

  let decodedPath = pathname
  try {
    decodedPath = decodeURIComponent(pathname)
  } catch {
    return false
  }

  const relPath = decodedPath === '/' ? 'index.html' : decodedPath.replace(/^\/+/, '')
  let target = resolve(root, relPath)
  if (target !== root && !target.startsWith(root + sep)) {
    return false
  }

  let targetStat
  try {
    targetStat = await stat(target)
    if (targetStat.isDirectory()) {
      target = join(target, 'index.html')
      targetStat = await stat(target)
    }
  } catch {
    if (extname(relPath)) return false
    target = indexPath
    targetStat = await stat(target)
  }

  if (!targetStat.isFile()) return false
  const mime = STATIC_MIME[extname(target).toLowerCase()] || 'application/octet-stream'
  res.writeHead(200, {
    'Content-Type': mime,
    'Content-Length': targetStat.size,
  })
  pipeStreamToResponse(createReadStream(target), res)
  return true
}

export function createApp(options = {}) {
  const capturesDir = options.capturesDir ?? CAPTURES_DIR
  const videosDir = options.videosDir ?? VIDEOS_DIR
  const retentionDays = options.retentionDays ?? RETENTION_DAYS
  const ffmpegPath = options.ffmpegPath ?? FFMPEG
  const distDir = options.distDir ?? DIST_DIR

  return createServer(async (req, res) => {
    const url = new URL(req.url ?? '/', `http://${req.headers.host ?? HOST}`)

    if (req.method === 'GET' && url.pathname === '/api/health') {
      return sendJson(res, 200, {
        data: { status: 'ok', service: 'packing-cam' },
      })
    }

    if (req.method === 'GET' && url.pathname === '/api/license') {
      return sendJson(res, 200, { data: await readLicenseStatus() })
    }

    if (req.method === 'POST' && url.pathname === '/api/license') {
      try {
        const body = await readJson(req)
        const key = typeof body.key === 'string' ? body.key.trim() : ''
        if (!key) {
          return sendError(res, 400, 'MISSING_LICENSE_KEY', 'ต้องระบุ license key')
        }
        return sendJson(res, 201, { data: await activateLicense(key) })
      } catch (err) {
        const code = err instanceof LicenseError ? err.code : 'INVALID_LICENSE'
        const message = err instanceof Error ? err.message : 'เปิดใช้งาน license ไม่สำเร็จ'
        return sendError(res, 400, code, message)
      }
    }

    if (req.method === 'POST' && url.pathname === '/api/captures' && isEnforced()) {
      const license = await readLicenseStatus()
      if (!license.valid) {
        return sendError(res, 402, 'LICENSE_REQUIRED', 'ต้องเปิดใช้งาน license ก่อนบันทึกภาพ')
      }
    }

    if (req.method === 'POST' && url.pathname === '/api/videos' && isEnforced()) {
      const license = await readLicenseStatus()
      if (!license.valid) {
        return sendError(res, 402, 'LICENSE_REQUIRED', 'ต้องเปิดใช้งาน license ก่อนบันทึกวิดีโอ')
      }
    }

    if (req.method === 'GET' && url.pathname === '/api/videos') {
      const query = (url.searchParams.get('order') ?? '').trim().toLowerCase()
      const rawLimit = Number(url.searchParams.get('limit') ?? 50)
      const limit = Number.isFinite(rawLimit)
        ? Math.max(1, Math.min(Math.floor(rawLimit), 100))
        : 50

      const items = (await readVideoIndex(videosDir))
        .filter((item) => {
          if (!query) return true
          return String(item.order ?? '').toLowerCase().includes(query)
        })
        .sort((a, b) => Date.parse(b.created_at ?? 0) - Date.parse(a.created_at ?? 0))
        .slice(0, limit)

      return sendJson(res, 200, { data: { items, retention_days: retentionDays } })
    }

    if ((req.method === 'GET' || req.method === 'HEAD') && url.pathname.startsWith('/videos/')) {
      let name = ''
      try {
        name = decodeURIComponent(url.pathname.slice('/videos/'.length))
      } catch {
        return sendError(res, 400, 'INVALID_NAME', 'ชื่อไฟล์ไม่ถูกต้อง')
      }
      return sendVideo(req, res, videosDir, name)
    }

    if (req.method === 'POST' && url.pathname === '/api/captures') {
      try {
        const body = await readJson(req)
        const image = typeof body.image === 'string' ? body.image : ''
        const match = image.match(/^data:image\/(png|jpeg|webp);base64,([A-Za-z0-9+/=]+)$/)
        if (!match) {
          return sendError(res, 400, 'INVALID_IMAGE', 'ต้องส่งภาพเป็น data URL ของ png, jpeg หรือ webp')
        }

        const ext = match[1] === 'jpeg' ? 'jpg' : match[1]
        const buffer = Buffer.from(match[2], 'base64')
        if (!buffer.length) {
          return sendError(res, 400, 'EMPTY_IMAGE', 'ภาพว่าง')
        }
        if (buffer.length > MAX_IMAGE) {
          return sendError(res, 413, 'IMAGE_TOO_LARGE', 'ภาพใหญ่เกิน 12 MB')
        }

        await mkdir(capturesDir, { recursive: true })
        const name = `capture-${stamp()}-${randomBytes(3).toString('hex')}.${ext}`
        await writeFile(join(capturesDir, name), buffer)

        return sendJson(res, 201, {
          data: { file: `captures/${name}`, bytes: buffer.length },
        })
      } catch (err) {
        const code = err instanceof Error ? err.message : 'UNKNOWN'
        if (code === 'BODY_TOO_LARGE') {
          return sendError(res, 413, code, 'request ใหญ่เกิน 15 MB')
        }
        if (code === 'INVALID_JSON') {
          return sendError(res, 400, code, 'JSON ไม่ถูกต้อง')
        }
        return sendError(res, 500, 'INTERNAL_ERROR', 'บันทึกภาพไม่สำเร็จ')
      }
    }

    if (req.method === 'POST' && url.pathname === '/api/videos') {
      let tempPath = ''
      try {
        const order = (url.searchParams.get('order') ?? '').trim()
        if (!order) {
          return sendError(res, 400, 'MISSING_ORDER', 'ต้องระบุเลขออเดอร์')
        }

        const operator = (url.searchParams.get('operator') ?? '').trim().slice(0, 80)
        const station = (url.searchParams.get('station') ?? '').trim().slice(0, 80)
        const width = Number(url.searchParams.get('width') ?? 0) || 0
        const height = Number(url.searchParams.get('height') ?? 0) || 0
        const fps = Number(url.searchParams.get('fps') ?? 0) || 0

        const mime = (req.headers['content-type'] ?? '').split(';')[0].trim().toLowerCase()
        if (mime !== 'video/webm' && mime !== 'video/mp4') {
          return sendError(res, 415, 'UNSUPPORTED_MEDIA', 'รองรับเฉพาะ video/webm หรือ video/mp4')
        }

        const rawDuration = Number(url.searchParams.get('duration') ?? 0)
        const durationMs = Number.isFinite(rawDuration)
          ? Math.max(0, Math.min(rawDuration, 24 * 60 * 60 * 1000))
          : 0

        const base = `${safeOrder(order)}-${stampFile()}`
        const name = `${base}.mp4`
        const metaName = `${base}.json`
        const finalPath = join(videosDir, name)

        await mkdir(videosDir, { recursive: true })

        if (mime === 'video/mp4') {
          tempPath = join(videosDir, `${base}.tmp.mp4`)
          await writeRequestToFile(req, tempPath, MAX_VIDEO)
          await rename(tempPath, finalPath)
          tempPath = ''
        } else {
          tempPath = join(videosDir, `${base}.source.webm`)
          await writeRequestToFile(req, tempPath, MAX_VIDEO)
          try {
            await transcodeToMp4(tempPath, finalPath, ffmpegPath)
          } catch (err) {
            console.error('[transcode]', err instanceof Error ? err.message : err)
            await unlink(finalPath).catch(() => {})
            throw new Error('TRANSCODE_FAILED')
          } finally {
            await unlink(tempPath).catch(() => {})
            tempPath = ''
          }
        }

        const output = await stat(finalPath)
        await writeFile(
          join(videosDir, metaName),
          JSON.stringify(
            {
              order,
              operator,
              station,
              width,
              height,
              fps,
              duration_ms: Math.round(durationMs),
              mime: 'video/mp4',
              source_mime: mime,
              bytes: output.size,
              created_at: new Date().toISOString(),
              file: name,
            },
            null,
            2,
          ),
        )

        return sendJson(res, 201, {
          data: {
            file: `videos/${name}`,
            url: `/videos/${name}`,
            order,
            operator,
            station,
            width,
            height,
            fps,
            bytes: output.size,
            duration_ms: Math.round(durationMs),
          },
        })
      } catch (err) {
        if (tempPath) await unlink(tempPath).catch(() => {})
        const code = err instanceof Error ? err.message : 'UNKNOWN'
        if (code === 'BODY_TOO_LARGE') {
          return sendError(res, 413, code, 'วิดีโอใหญ่เกิน 200 MB')
        }
        if (code === 'EMPTY_VIDEO') {
          return sendError(res, 400, code, 'วิดีโอว่าง')
        }
        if (code === 'TRANSCODE_FAILED') {
          return sendError(res, 500, 'TRANSCODE_FAILED', 'แปลงวิดีโอเป็น MP4 ไม่สำเร็จ')
        }
        return sendError(res, 500, 'INTERNAL_ERROR', 'บันทึกวิดีโอไม่สำเร็จ')
      }
    }

    if (req.method === 'GET' && !url.pathname.startsWith('/api/') && !url.pathname.startsWith('/videos/')) {
      const served = await tryServeStatic(res, distDir, url.pathname)
      if (served) return
    }

    return sendError(res, 404, 'NOT_FOUND', 'ไม่พบ endpoint นี้')
  })
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const server = createApp()
  server.listen(PORT, HOST, () => {
    console.log(`packing-cam API listening on http://${HOST}:${PORT}`)
    console.log(`video retention: ${RETENTION_DAYS || 'disabled'} day(s)`)
  })

  void cleanupOldVideos().then((removed) => {
    if (removed) console.log(`cleanup: removed ${removed} expired/temp video file(s)`)
  })

  const cleanupTimer = setInterval(() => {
    void cleanupOldVideos().then((removed) => {
      if (removed) console.log(`cleanup: removed ${removed} expired/temp video file(s)`)
    })
  }, 6 * 60 * 60 * 1000)
  cleanupTimer.unref()
}

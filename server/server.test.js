import test from 'node:test'
import assert from 'node:assert/strict'
import { generateKeyPairSync } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { mkdtemp, readFile, rm, stat, utimes, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { cleanupOldVideos, createApp } from './server.js'
import { signLicensePayload } from './license.js'

const HAS_FFMPEG = spawnSync('ffmpeg', ['-version'], { stdio: 'ignore' }).status === 0

async function withServer(fn, options = {}) {
  const workDir = await mkdtemp(join(tmpdir(), 'packing-cam-test-'))
  const capturesDir = join(workDir, 'captures')
  const videosDir = join(workDir, 'videos')
  const server = createApp({ capturesDir, videosDir, ...options })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address()
  try {
    return await fn(`http://127.0.0.1:${port}`, { workDir, capturesDir, videosDir })
  } finally {
    await new Promise((resolve) => server.close(resolve))
    await rm(workDir, { recursive: true, force: true }).catch(() => {})
  }
}

test('GET /api/health returns ok', async () => {
  await withServer(async (base) => {
    const res = await fetch(`${base}/api/health`)
    assert.equal(res.status, 200)
    const body = await res.json()
    assert.equal(body.data.status, 'ok')
    assert.equal(body.data.service, 'packing-cam')
  })
})

test('POST /api/captures saves a png data URL', async () => {
  const png = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Wl2nH0AAAAASUVORK5CYII='
  await withServer(async (base, { capturesDir }) => {
    const res = await fetch(`${base}/api/captures`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ image: png }),
    })
    assert.equal(res.status, 201)
    const body = await res.json()
    assert.match(body.data.file, /^captures\/capture-.*\.png$/)
    assert.ok(body.data.bytes > 0)
    const savedName = body.data.file.replace(/^captures\//, '')
    const saved = await stat(join(capturesDir, savedName))
    assert.equal(saved.size, body.data.bytes)
  })
})

test('POST /api/captures rejects invalid data', async () => {
  await withServer(async (base) => {
    const res = await fetch(`${base}/api/captures`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ image: 'not-an-image' }),
    })
    assert.equal(res.status, 400)
  })
})

test('POST /api/videos saves a raw mp4 and serves it back with Range and HEAD support', async () => {
  const payload = Buffer.from('0123456789abcdef')
  await withServer(async (base) => {
    const res = await fetch(
      `${base}/api/videos?order=ORD-123&duration=1500&operator=Ann&station=PACK-01&width=1920&height=1080&fps=30`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'video/mp4' },
        body: payload,
      },
    )
    assert.equal(res.status, 201)

    const body = await res.json()
    assert.match(body.data.file, /^videos\/ORD-123-\d{8}-\d{6}-\d{3}\.mp4$/)
    assert.equal(body.data.order, 'ORD-123')
    assert.equal(body.data.operator, 'Ann')
    assert.equal(body.data.station, 'PACK-01')
    assert.equal(body.data.width, 1920)
    assert.equal(body.data.height, 1080)
    assert.equal(body.data.fps, 30)
    assert.equal(body.data.duration_ms, 1500)

    const listRes = await fetch(`${base}/api/videos?order=ORD-123`)
    assert.equal(listRes.status, 200)
    const listBody = await listRes.json()
    assert.ok(listBody.data.items.some((item) => item.file === body.data.file))
    assert.equal(listBody.data.retention_days, 30)

    const headRes = await fetch(`${base}${body.data.url}`, { method: 'HEAD' })
    assert.equal(headRes.status, 200)
    assert.equal(headRes.headers.get('content-length'), String(payload.length))
    assert.equal(headRes.headers.get('accept-ranges'), 'bytes')

    const videoRes = await fetch(`${base}${body.data.url}`)
    assert.equal(videoRes.status, 200)
    assert.match(videoRes.headers.get('content-type') ?? '', /^video\/mp4/)
    assert.equal((await videoRes.arrayBuffer()).byteLength, payload.length)

    const partialRes = await fetch(`${base}${body.data.url}`, {
      headers: { Range: 'bytes=0-3' },
    })
    assert.equal(partialRes.status, 206)
    assert.equal(partialRes.headers.get('content-range'), `bytes 0-3/${payload.length}`)
    assert.equal(partialRes.headers.get('content-length'), '4')
    assert.equal(await partialRes.text(), '0123')

    const oobRes = await fetch(`${base}${body.data.url}`, {
      headers: { Range: 'bytes=9999-' },
    })
    assert.equal(oobRes.status, 416)
    assert.equal(oobRes.headers.get('content-range'), `bytes */${payload.length}`)
  })
})

test('POST /api/videos requires an order code', async () => {
  await withServer(async (base) => {
    const res = await fetch(`${base}/api/videos`, {
      method: 'POST',
      headers: { 'Content-Type': 'video/webm' },
      body: Buffer.from('x'),
    })
    assert.equal(res.status, 400)
  })
})

test('POST /api/videos converts webm to mp4', { skip: !HAS_FFMPEG }, async () => {
  const dir = await mkdtemp(join(tmpdir(), 'packing-cam-'))
  const source = join(dir, 'tiny.webm')
  const made = spawnSync(
    'ffmpeg',
    [
      '-y',
      '-f',
      'lavfi',
      '-i',
      'color=c=black:s=64x64:d=0.3',
      '-c:v',
      'libvpx',
      '-f',
      'webm',
      source,
    ],
    { encoding: 'utf8' },
  )
  assert.equal(made.status, 0, made.stderr)

  try {
    const payload = await readFile(source)
    await withServer(async (base) => {
      const res = await fetch(`${base}/api/videos?order=ORD-WEBM&duration=300`, {
        method: 'POST',
        headers: { 'Content-Type': 'video/webm' },
        body: payload,
      })
      assert.equal(res.status, 201)

      const body = await res.json()
      assert.match(body.data.file, /^videos\/ORD-WEBM-\d{8}-\d{6}-\d{3}\.mp4$/)
      assert.ok(body.data.bytes > 0)

      const videoRes = await fetch(`${base}${body.data.url}`)
      assert.equal(videoRes.status, 200)
      assert.match(videoRes.headers.get('content-type') ?? '', /^video\/mp4/)
    })
  } finally {
    await rm(dir, { recursive: true, force: true }).catch(() => {})
  }
})

test('GET/POST /api/license and LICENSE_ENFORCE=true block and allow video saves', async () => {
  const prevEnforce = process.env.LICENSE_ENFORCE
  const prevFile = process.env.LICENSE_FILE
  const prevPub = process.env.LICENSE_PUBLIC_KEY

  const { publicKey, privateKey } = generateKeyPairSync('ed25519')
  const pubPem = publicKey.export({ type: 'spki', format: 'pem' })
  const privPem = privateKey.export({ type: 'pkcs8', format: 'pem' })

  await withServer(async (base, { workDir }) => {
    process.env.LICENSE_ENFORCE = 'true'
    process.env.LICENSE_FILE = join(workDir, 'license.json')
    process.env.LICENSE_PUBLIC_KEY = pubPem

    try {
      const statusBefore = await fetch(`${base}/api/license`)
      assert.equal(statusBefore.status, 200)
      const beforeJson = await statusBefore.json()
      assert.equal(beforeJson.data.enforced, true)
      assert.equal(beforeJson.data.valid, false)

      const blocked = await fetch(`${base}/api/videos?order=ORD-LOCK`, {
        method: 'POST',
        headers: { 'Content-Type': 'video/mp4' },
        body: Buffer.from('mp4'),
      })
      assert.equal(blocked.status, 402)
      const blockedJson = await blocked.json()
      assert.equal(blockedJson.error.code, 'LICENSE_REQUIRED')

      const key = signLicensePayload(
        {
          product: 'packing-cam',
          id: 'lic-1',
          licensee: 'Warehouse QA',
          issuedAt: new Date().toISOString(),
          expiresAt: new Date(Date.now() + 86_400_000).toISOString(),
        },
        privPem,
      )

      const activateRes = await fetch(`${base}/api/license`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ key }),
      })
      assert.equal(activateRes.status, 201)
      const activateJson = await activateRes.json()
      assert.equal(activateJson.data.valid, true)
      assert.equal(activateJson.data.licensee, 'Warehouse QA')

      const allowed = await fetch(`${base}/api/videos?order=ORD-LOCK`, {
        method: 'POST',
        headers: { 'Content-Type': 'video/mp4' },
        body: Buffer.from('mp4'),
      })
      assert.equal(allowed.status, 201)
    } finally {
      if (prevEnforce === undefined) delete process.env.LICENSE_ENFORCE
      else process.env.LICENSE_ENFORCE = prevEnforce

      if (prevFile === undefined) delete process.env.LICENSE_FILE
      else process.env.LICENSE_FILE = prevFile

      if (prevPub === undefined) delete process.env.LICENSE_PUBLIC_KEY
      else process.env.LICENSE_PUBLIC_KEY = prevPub
    }
  })
})

test('cleanupOldVideos deletes expired videos and old orphaned temp files while keeping recent videos', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'packing-cam-cleanup-'))
  try {
    const oldDate = new Date(Date.now() - 40 * 86_400_000).toISOString()
    const recentDate = new Date().toISOString()

    await writeFile(join(dir, 'old.mp4'), 'old-video')
    await writeFile(join(dir, 'old.json'), JSON.stringify({ file: 'old.mp4', created_at: oldDate }))

    await writeFile(join(dir, 'fresh.mp4'), 'fresh-video')
    await writeFile(join(dir, 'fresh.json'), JSON.stringify({ file: 'fresh.mp4', created_at: recentDate }))

    const orphanPath = join(dir, 'stuck.source.webm')
    await writeFile(orphanPath, 'partial')
    const twoHoursAgo = new Date(Date.now() - 2 * 60 * 60 * 1000)
    await utimes(orphanPath, twoHoursAgo, twoHoursAgo)

    const removed = await cleanupOldVideos(dir, 30)
    assert.equal(removed, 2)

    await assert.rejects(() => stat(join(dir, 'old.mp4')))
    await assert.rejects(() => stat(join(dir, 'old.json')))
    await assert.rejects(() => stat(orphanPath))
    const kept = await stat(join(dir, 'fresh.mp4'))
    assert.ok(kept.isFile())
  } finally {
    await rm(dir, { recursive: true, force: true }).catch(() => {})
  }
})

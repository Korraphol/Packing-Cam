// Reverse proxy สำหรับ cloudapp.eflowsys.com โดยเฉพาะ
// เหตุผล: ระบบเดิมใช้ ASP.NET session cookie แบบ SameSite=Lax
// เมื่อฝังใน iframe คนละ site (localhost -> cloudapp.eflowsys.com)
// Chrome จะไม่ส่ง cookie ทำให้หน้า login สั่ง reload ซ้ำทุก ~3 วินาที
//
// proxy นี้ทำให้หน้าเว็บถูกเสิร์ฟจาก host เดียวกับตัวแอป (คนละ port)
// cookie จึงเป็น first-party และ session ทำงานได้ตามปกติ
//
// ไม่ได้ bypass authentication และไม่ proxies โดเมนอื่น

import { createServer } from 'node:http'
import { request as httpsRequest } from 'node:https'
import { pathToFileURL } from 'node:url'

const TARGET_HOST = 'cloudapp.eflowsys.com'
const TARGET_ORIGIN = `https://${TARGET_HOST}`
const HOST = process.env.EFLOW_PROXY_HOST ?? '127.0.0.1'
const PORT = Number(process.env.EFLOW_PROXY_PORT ?? 3002)
const MAX_HTML = 8 * 1024 * 1024

export function rewriteCookie(cookie) {
  return cookie
    .replace(/;\s*Domain=[^;]+/gi, '')
    .replace(/;\s*Secure/gi, '')
    .replace(/;\s*SameSite=None/gi, '; SameSite=Lax')
}

export function rewriteAbsoluteUrls(value, proxyOrigin) {
  return value
    .replaceAll(`https://${TARGET_HOST}`, proxyOrigin)
    .replaceAll(`http://${TARGET_HOST}`, proxyOrigin)
    .replaceAll(`https:\\/\\/${TARGET_HOST}`, proxyOrigin.replaceAll('/', '\\/'))
    .replaceAll(`http:\\/\\/${TARGET_HOST}`, proxyOrigin.replaceAll('/', '\\/'))
    .replaceAll(`//${TARGET_HOST}`, `//${new URL(proxyOrigin).host}`)
}

export function rewriteReferer(referer, proxyOrigin) {
  if (!referer) return `${TARGET_ORIGIN}/`
  try {
    const refererUrl = new URL(referer)
    const proxyUrl = new URL(proxyOrigin)
    if (refererUrl.host === proxyUrl.host) {
      return `${TARGET_ORIGIN}${refererUrl.pathname}${refererUrl.search}${refererUrl.hash}`
    }
    if (refererUrl.host === TARGET_HOST) {
      return `${TARGET_ORIGIN}${refererUrl.pathname}${refererUrl.search}${refererUrl.hash}`
    }
  } catch {
    return `${TARGET_ORIGIN}/`
  }
  return `${TARGET_ORIGIN}/`
}

function proxyOriginFor(req) {
  const host = req.headers.host || `localhost:${PORT}`
  return `http://${host}`
}

function copyRequestHeaders(req) {
  const headers = { ...req.headers }
  headers.host = TARGET_HOST
  headers.origin = TARGET_ORIGIN
  headers.referer = rewriteReferer(headers.referer, proxyOriginFor(req))
  // ไม่รับ compression เพื่อให้ rewrite HTML ได้ง่าย
  headers['accept-encoding'] = 'identity'
  return headers
}

function sendGatewayError(res, message) {
  if (res.headersSent || res.writableEnded) {
    res.destroy()
    return
  }
  try {
    res.writeHead(502, { 'Content-Type': 'text/plain; charset=utf-8' })
    res.end(`EFLOW proxy error: ${message}`)
  } catch {
    res.destroy()
  }
}

export function createProxyApp() {
  return createServer((req, res) => {
    const proxyOrigin = proxyOriginFor(req)
    const options = {
      hostname: TARGET_HOST,
      port: 443,
      path: req.url || '/',
      method: req.method,
      headers: copyRequestHeaders(req),
      rejectUnauthorized: true,
    }

    const upstream = httpsRequest(options, (upstreamRes) => {
      let aborted = false

      upstreamRes.on('error', (err) => {
        if (aborted) return
        aborted = true
        if (res.headersSent) res.destroy()
        else sendGatewayError(res, err.message)
      })
      upstreamRes.on('aborted', () => {
        aborted = true
        res.destroy()
      })

      const headers = { ...upstreamRes.headers }
      delete headers['content-security-policy']
      delete headers['content-security-policy-report-only']
      delete headers['x-frame-options']
      delete headers['content-length']
      delete headers['content-encoding']
      delete headers['transfer-encoding']

      if (headers.location) {
        headers.location = rewriteAbsoluteUrls(headers.location, proxyOrigin)
      }
      if (headers['set-cookie']) {
        const cookies = Array.isArray(headers['set-cookie'])
          ? headers['set-cookie']
          : [String(headers['set-cookie'])]
        headers['set-cookie'] = cookies.map(rewriteCookie)
      }

      const contentType = String(upstreamRes.headers['content-type'] || '')
      const isHtml = contentType.toLowerCase().includes('text/html')

      if (!isHtml) {
        res.writeHead(upstreamRes.statusCode || 502, headers)
        upstreamRes.pipe(res)
        return
      }

      const chunks = []
      let size = 0

      upstreamRes.on('data', (chunk) => {
        if (aborted) return
        size += chunk.length
        if (size > MAX_HTML) {
          aborted = true
          upstreamRes.destroy()
          sendGatewayError(res, 'HTML response too large')
          return
        }
        chunks.push(chunk)
      })

      upstreamRes.on('end', () => {
        if (aborted) return
        const body = rewriteAbsoluteUrls(Buffer.concat(chunks).toString('utf8'), proxyOrigin)
        const buffer = Buffer.from(body, 'utf8')
        headers['content-length'] = String(buffer.length)
        res.writeHead(upstreamRes.statusCode || 502, headers)
        res.end(buffer)
      })
    })

    upstream.on('error', (err) => sendGatewayError(res, err.message))
    res.on('close', () => upstream.destroy())
    req.on('aborted', () => upstream.destroy())
    req.pipe(upstream)
  })
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const server = createProxyApp()
  server.listen(PORT, HOST, () => {
    console.log(`EFLOW proxy listening on http://${HOST}:${PORT} -> ${TARGET_ORIGIN}`)
  })
}

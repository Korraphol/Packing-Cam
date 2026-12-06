/**
 * Packing-Cam Issue Relay — Zero-dependency Cloudflare Worker (ESM)
 *
 * Accepts sanitized issue reports from the Packing-Cam desktop app and creates
 * GitHub Issues (plus optional follow-up log comments) in the server-pinned
 * target repository using a GitHub App installation token (recommended) or a
 * fallback server-side GitHub token.
 */

export const SERVICE_NAME = 'packing-cam-issue-relay';
export const MAX_BODY_BYTES = 262_144; // 256 KB
export const MAX_TITLE_CHARS = 200;
export const MAX_GITHUB_TITLE_CHARS = 256;
export const MAX_BODY_CHARS = 64_000;
export const MAX_COMMENTS = 3;
export const MAX_COMMENT_CHARS = 64_000;
export const MAX_REPORT_ID_CHARS = 80;
export const DEFAULT_RATE_LIMIT_MAX = 5;
export const DEFAULT_RATE_LIMIT_WINDOW_SEC = 600;
export const DEFAULT_RATE_LIMITER_WINDOW_SEC = 60;
export const DEFAULT_DAILY_REPORT_LIMIT = 100;
export const DEFAULT_IDEMPOTENCY_TTL_SEC = 86_400; // 24 hours
export const DEFAULT_IDEMPOTENCY_MAX_ENTRIES = 1024;
export const MAX_RATE_LIMIT_BUCKETS = 2048;

export const UNAUTHENTICATED_BANNER =
  '> ⚠️ รายงานนี้ส่งผ่านระบบอัตโนมัติโดยผู้ส่งที่ไม่ได้ยืนยันตัวตน — โปรดตรวจสอบเนื้อหาก่อนดำเนินการ\n\n';

const GITHUB_API_BASE = 'https://api.github.com';
const USER_AGENT = 'Packing-Cam-Issue-Relay/1.0';
const APP_VERSION_RE = /^[0-9A-Za-z._+-]{1,32}$/;
const GITHUB_SEGMENT_RE = /^[A-Za-z0-9_.-]{1,100}$/;
const GITHUB_APP_ID_RE = /^[A-Za-z0-9._-]{1,64}$/;
const GITHUB_INSTALLATION_ID_RE = /^\d{1,20}$/;
const TOKEN_REFRESH_MARGIN_MS = 60_000;
const MS_PER_DAY = 86_400_000;

export const ALLOWED_KINDS = Object.freeze([
  'manual',
  'panic',
  'startup_failure',
  'hang',
  'unclean_exit',
  'ui_error',
]);

export const ALLOWED_LABELS = Object.freeze([
  'bug',
  'crash',
  'packing-cam-report',
  'manual',
  'panic',
  'startup-failure',
  'hang',
  'unclean-exit',
  'ui-error',
  'user-report',
]);

const ALLOWED_KIND_SET = new Set(ALLOWED_KINDS);
const ALLOWED_LABEL_SET = new Set(ALLOWED_LABELS);

const BASE_HEADERS = Object.freeze({
  'Content-Type': 'application/json; charset=utf-8',
  'Cache-Control': 'no-store',
  'X-Content-Type-Options': 'nosniff',
});

/**
 * Create a JSON Response with hardened headers.
 */
function jsonResponse(body, status = 200, extraHeaders = undefined) {
  const headers = new Headers(BASE_HEADERS);
  if (extraHeaders) {
    for (const [key, value] of Object.entries(extraHeaders)) {
      if (value !== undefined && value !== null) {
        headers.set(key, String(value));
      }
    }
  }
  return new Response(JSON.stringify(body), { status, headers });
}

/**
 * Constant-time UTF-8 string equality comparison.
 */
export function timingSafeEqual(a, b) {
  if (typeof a !== 'string' || typeof b !== 'string') {
    return false;
  }
  const encoder = new TextEncoder();
  const bytesA = encoder.encode(a);
  const bytesB = encoder.encode(b);
  const maxLen = Math.max(bytesA.length, bytesB.length);
  let diff = bytesA.length ^ bytesB.length;
  for (let i = 0; i < maxLen; i += 1) {
    const byteA = i < bytesA.length ? bytesA[i] : 0;
    const byteB = i < bytesB.length ? bytesB[i] : 0;
    diff |= byteA ^ byteB;
  }
  return diff === 0;
}

/**
 * Clamp a string to maxChars UTF-16 code units without splitting a surrogate pair.
 */
export function clampChars(text, maxChars) {
  if (typeof text !== 'string' || maxChars <= 0) {
    return '';
  }
  if (text.length <= maxChars) {
    return text;
  }
  let end = maxChars;
  const lastCode = text.charCodeAt(end - 1);
  if (lastCode >= 0xd800 && lastCode <= 0xdbff) {
    end -= 1;
  }
  return text.slice(0, end);
}

/**
 * Defang an http(s) URL so it renders as a non-clickable code span in GFM.
 */
function defangUrl(rawUrl) {
  const defanged = rawUrl
    .replace(/^https:\/\//i, 'hxxps://')
    .replace(/^http:\/\//i, 'hxxp://')
    .replace(/`/g, '%60');
  return `\`${defanged}\``;
}

/**
 * Neutralize untrusted Markdown to prevent mention spam, cross-repo issue
 * references, and clickable phishing links in public GitHub Issues.
 */
export function neutralizeMarkdown(text) {
  if (typeof text !== 'string') {
    return '';
  }

  // 1. Defang markdown links & images: [label](https://...) / ![alt](<https://...>)
  let out = text.replace(
    /!?\[([^\]]*)\]\(\s*<?(https?:\/\/(?:[^\s<>()]+|\([^\s<>()]*\))+)>?(?:\s+(?:"[^"]*"|'[^']*'))?\s*\)/gi,
    (_match, label, url) => `${label} (${defangUrl(url)})`
  );

  // 2. Defang angle-bracket autolinks: <https://...>
  out = out.replace(
    /<(https?:\/\/[^>\s]+)>/gi,
    (_match, url) => defangUrl(url)
  );

  // 3. Defang remaining bare http(s):// URLs, preserving trailing sentence punctuation
  out = out.replace(/https?:\/\/[^\s<>"'`]+/gi, (match) => {
    let core = match;
    let trailing = '';
    while (core.length > 0) {
      const last = core[core.length - 1];
      if (last === '.' || last === ',' || last === ';' || last === ':' || last === '!' || last === '?') {
        trailing = last + trailing;
        core = core.slice(0, -1);
        continue;
      }
      if (last === ')') {
        const opens = (core.match(/\(/g) || []).length;
        const closes = (core.match(/\)/g) || []).length;
        if (closes > opens) {
          trailing = last + trailing;
          core = core.slice(0, -1);
          continue;
        }
      }
      break;
    }
    if (!/^https?:\/\/\S+/i.test(core)) {
      return match;
    }
    return `${defangUrl(core)}${trailing}`;
  });

  // 4. Neutralize @mentions without doubling existing @\u200B escapes
  out = out.replace(/@(?!\u200B)/g, '@\u200B');

  // 5. Neutralize GitHub #123 and owner/repo#123 issue/PR references
  out = out.replace(/#(?=\d)/g, '#\u200B');

  return out;
}

/**
 * Parse an IPv6 address into 8 16-bit integer groups, or return null if invalid.
 */
function parseIpv6Groups(raw) {
  let addr = raw.trim();
  if (addr.startsWith('[') && addr.endsWith(']')) {
    addr = addr.slice(1, -1);
  }
  const zoneIdx = addr.indexOf('%');
  if (zoneIdx !== -1) {
    addr = addr.slice(0, zoneIdx);
  }
  if (!addr || addr.includes(':::')) {
    return null;
  }

  const doubleColonParts = addr.split('::');
  if (doubleColonParts.length > 2) {
    return null;
  }

  const parseSegmentList = (segment, allowIpv4Tail) => {
    if (segment === '') {
      return [];
    }
    const parts = segment.split(':');
    const groups = [];
    for (let i = 0; i < parts.length; i += 1) {
      const part = parts[i];
      if (allowIpv4Tail && i === parts.length - 1 && part.includes('.')) {
        const octets = part.split('.');
        if (octets.length !== 4) {
          return null;
        }
        const nums = [];
        for (const octet of octets) {
          if (!/^\d{1,3}$/.test(octet)) {
            return null;
          }
          const val = Number(octet);
          if (val < 0 || val > 255) {
            return null;
          }
          nums.push(val);
        }
        groups.push((nums[0] << 8) | nums[1]);
        groups.push((nums[2] << 8) | nums[3]);
      } else {
        if (!/^[0-9a-fA-F]{1,4}$/.test(part)) {
          return null;
        }
        groups.push(Number.parseInt(part, 16));
      }
    }
    return groups;
  };

  if (doubleColonParts.length === 2) {
    const left = parseSegmentList(doubleColonParts[0], false);
    const right = parseSegmentList(doubleColonParts[1], true);
    if (!left || !right) {
      return null;
    }
    const missing = 8 - (left.length + right.length);
    if (missing < 1) {
      return null;
    }
    return [...left, ...new Array(missing).fill(0), ...right];
  }

  const all = parseSegmentList(addr, true);
  if (!all || all.length !== 8) {
    return null;
  }
  return all;
}

/**
 * Normalize a client IP for rate-limiting: IPv6 addresses are grouped by /64
 * prefix so an attacker rotating host bits within one allocation shares one bucket.
 */
export function normalizeClientIpKey(ip) {
  if (typeof ip !== 'string') {
    return 'unknown';
  }
  const trimmed = ip.trim();
  if (!trimmed) {
    return 'unknown';
  }
  if (!trimmed.includes(':')) {
    return trimmed;
  }
  const groups = parseIpv6Groups(trimmed);
  if (!groups) {
    return trimmed.toLowerCase();
  }
  const prefix = groups
    .slice(0, 4)
    .map((g) => g.toString(16))
    .join(':');
  return `${prefix}::/64`;
}

/**
 * Validate and split a GitHub "owner/repo" string.
 */
export function parseGithubRepo(rawRepo) {
  if (typeof rawRepo !== 'string') {
    return null;
  }
  const trimmed = rawRepo.trim();
  const parts = trimmed.split('/');
  if (parts.length !== 2) {
    return null;
  }
  const [owner, repo] = parts;
  if (
    !GITHUB_SEGMENT_RE.test(owner) ||
    !GITHUB_SEGMENT_RE.test(repo) ||
    owner === '.' ||
    owner === '..' ||
    repo === '.' ||
    repo === '..'
  ) {
    return null;
  }
  return { owner, repo };
}

/**
 * Filter labels strictly against ALLOWED_LABELS, deduplicate, and always ensure
 * 'packing-cam-report' is present.
 */
export function sanitizeLabels(rawLabels) {
  const seen = new Set();
  const result = [];

  if (Array.isArray(rawLabels)) {
    for (const item of rawLabels) {
      if (typeof item !== 'string') {
        continue;
      }
      const normalized = item.trim().toLowerCase();
      if (ALLOWED_LABEL_SET.has(normalized) && !seen.has(normalized)) {
        seen.add(normalized);
        result.push(normalized);
      }
    }
  }

  if (!seen.has('packing-cam-report')) {
    result.push('packing-cam-report');
  }

  return result;
}

/**
 * Validate the JSON payload submitted to the relay.
 */
export function validatePayload(payload) {
  if (payload === null || typeof payload !== 'object' || Array.isArray(payload)) {
    return { ok: false, error: 'Payload must be a JSON object' };
  }

  if (payload.schemaVersion !== 1) {
    return { ok: false, error: 'Unsupported schemaVersion (expected 1)' };
  }

  if (typeof payload.kind !== 'string' || !ALLOWED_KIND_SET.has(payload.kind)) {
    return { ok: false, error: 'Invalid report kind' };
  }

  if (typeof payload.title !== 'string') {
    return { ok: false, error: 'Title must be a string' };
  }
  const title = payload.title.trim();
  if (title.length < 1 || title.length > MAX_TITLE_CHARS) {
    return {
      ok: false,
      error: `Title must be between 1 and ${MAX_TITLE_CHARS} characters`,
    };
  }

  if (typeof payload.body !== 'string') {
    return { ok: false, error: 'Body must be a string' };
  }
  if (payload.body.trim().length < 1 || payload.body.length > MAX_BODY_CHARS) {
    return {
      ok: false,
      error: `Body must be between 1 and ${MAX_BODY_CHARS} characters`,
    };
  }

  let comments = [];
  if (payload.comments !== undefined && payload.comments !== null) {
    if (!Array.isArray(payload.comments)) {
      return { ok: false, error: 'Comments must be an array of strings' };
    }
    if (payload.comments.length > MAX_COMMENTS) {
      return {
        ok: false,
        error: `At most ${MAX_COMMENTS} follow-up comments are allowed`,
      };
    }
    comments = [];
    for (let i = 0; i < payload.comments.length; i += 1) {
      const comment = payload.comments[i];
      if (
        typeof comment !== 'string' ||
        comment.trim().length < 1 ||
        comment.length > MAX_COMMENT_CHARS
      ) {
        return {
          ok: false,
          error: `Comment ${i + 1} must be a non-empty string up to ${MAX_COMMENT_CHARS} characters`,
        };
      }
      comments.push(comment);
    }
  }

  if (
    payload.labels !== undefined &&
    payload.labels !== null &&
    !Array.isArray(payload.labels)
  ) {
    return { ok: false, error: 'Labels must be an array' };
  }
  const labels = sanitizeLabels(payload.labels);

  let appVersion = null;
  if (payload.appVersion !== undefined && payload.appVersion !== null) {
    if (
      typeof payload.appVersion !== 'string' ||
      !APP_VERSION_RE.test(payload.appVersion)
    ) {
      return { ok: false, error: 'Invalid appVersion format' };
    }
    appVersion = payload.appVersion;
  }

  let reportId = null;
  if (payload.reportId !== undefined && payload.reportId !== null) {
    if (
      typeof payload.reportId !== 'string' ||
      payload.reportId.length > MAX_REPORT_ID_CHARS
    ) {
      return {
        ok: false,
        error: `reportId must be a string up to ${MAX_REPORT_ID_CHARS} characters`,
      };
    }
    reportId = payload.reportId;
  }

  return {
    ok: true,
    value: {
      schemaVersion: 1,
      kind: payload.kind,
      title,
      body: payload.body,
      comments,
      labels,
      appVersion,
      reportId,
    },
  };
}

/**
 * Safely read a request body as UTF-8 text while strictly enforcing maxBytes
 * on the actual stream bytes (never trusting Content-Length alone).
 */
export async function readBodyWithLimit(request, maxBytes = MAX_BODY_BYTES) {
  const contentLengthHeader = request.headers.get('Content-Length');
  if (contentLengthHeader !== null) {
    const declared = Number(contentLengthHeader);
    if (Number.isFinite(declared) && declared > maxBytes) {
      return { ok: false, tooLarge: true };
    }
  }

  if (!request.body) {
    return { ok: true, text: '' };
  }

  const reader = request.body.getReader();
  const chunks = [];
  let totalBytes = 0;

  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) {
        break;
      }
      if (!value || value.byteLength === 0) {
        continue;
      }
      totalBytes += value.byteLength;
      if (totalBytes > maxBytes) {
        await reader.cancel().catch(() => {});
        return { ok: false, tooLarge: true };
      }
      chunks.push(value);
    }
  } finally {
    try {
      reader.releaseLock();
    } catch {
      // Ignore if stream is already closed/cancelled.
    }
  }

  const merged = new Uint8Array(totalBytes);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }

  const text = new TextDecoder('utf-8').decode(merged);
  return { ok: true, text };
}

/**
 * Parse a positive integer env var with fallback.
 */
function parsePositiveInt(raw, fallback) {
  if (raw === undefined || raw === null || raw === '') {
    return fallback;
  }
  const parsed = Number.parseInt(String(raw).trim(), 10);
  if (!Number.isFinite(parsed) || parsed <= 0) {
    return fallback;
  }
  return parsed;
}

/**
 * Compute UTC YYYY-MM-DD key and seconds remaining until next UTC midnight.
 */
function getUtcDayWindow(nowMs) {
  const utcDay = new Date(nowMs).toISOString().slice(0, 10);
  const nextMidnightMs = (Math.floor(nowMs / MS_PER_DAY) + 1) * MS_PER_DAY;
  const retryAfterSec = Math.max(1, Math.ceil((nextMidnightMs - nowMs) / 1000));
  return { utcDay, retryAfterSec };
}

/**
 * In-memory bounded sliding-window rate limiter (fallback when no Cloudflare
 * native RATE_LIMITER binding is configured).
 */
export function createInMemoryRateLimiter(maxBuckets = MAX_RATE_LIMIT_BUCKETS) {
  const buckets = new Map();

  function pruneExpired(cutoff) {
    for (const [key, timestamps] of buckets) {
      const recent = timestamps.filter((ts) => ts > cutoff);
      if (recent.length === 0) {
        buckets.delete(key);
      } else if (recent.length !== timestamps.length) {
        buckets.set(key, recent);
      }
    }
  }

  return {
    check(key, maxRequests, windowMs, nowMs) {
      const cutoff = nowMs - windowMs;
      const existing = buckets.get(key) || [];
      const recent = existing.filter((ts) => ts > cutoff);

      if (recent.length >= maxRequests) {
        const oldest = recent[0];
        const retryAfterSec = Math.max(
          1,
          Math.ceil((oldest + windowMs - nowMs) / 1000)
        );
        // Refresh key position so active limited keys aren't prematurely evicted
        buckets.delete(key);
        buckets.set(key, recent);
        return { allowed: false, retryAfterSec };
      }

      recent.push(nowMs);
      buckets.delete(key);
      buckets.set(key, recent);

      if (buckets.size > maxBuckets) {
        pruneExpired(cutoff);
        while (buckets.size > maxBuckets) {
          const oldestKey = buckets.keys().next().value;
          if (oldestKey === undefined) {
            break;
          }
          buckets.delete(oldestKey);
        }
      }

      return { allowed: true, retryAfterSec: 0 };
    },
    size() {
      return buckets.size;
    },
  };
}

/**
 * In-memory UTC-day global report quota tracker (fallback when RELAY_STATE KV
 * is not bound).
 */
export function createDailyQuotaTracker() {
  let activeDay = '';
  let count = 0;

  return {
    consume(limit, nowMs) {
      const { utcDay, retryAfterSec } = getUtcDayWindow(nowMs);
      if (utcDay !== activeDay) {
        activeDay = utcDay;
        count = 0;
      }
      if (count >= limit) {
        return { allowed: false, count, utcDay, retryAfterSec };
      }
      count += 1;
      return { allowed: true, count, utcDay, retryAfterSec: 0 };
    },
    currentCount(nowMs) {
      const { utcDay } = getUtcDayWindow(nowMs);
      return utcDay === activeDay ? count : 0;
    },
  };
}

/**
 * Bounded in-memory LRU cache with TTL for reportId idempotency.
 */
export function createIdempotencyStore({
  maxEntries = DEFAULT_IDEMPOTENCY_MAX_ENTRIES,
  ttlMs = DEFAULT_IDEMPOTENCY_TTL_SEC * 1000,
} = {}) {
  const entries = new Map();

  function pruneExpired(nowMs) {
    for (const [key, entry] of entries) {
      if (entry.expiresAtMs <= nowMs) {
        entries.delete(key);
      }
    }
  }

  return {
    get(key, nowMs) {
      const entry = entries.get(key);
      if (!entry) {
        return null;
      }
      if (entry.expiresAtMs <= nowMs) {
        entries.delete(key);
        return null;
      }
      entries.delete(key);
      entries.set(key, entry);
      return entry.value;
    },
    set(key, value, nowMs) {
      if (entries.size >= maxEntries) {
        pruneExpired(nowMs);
        while (entries.size >= maxEntries) {
          const oldestKey = entries.keys().next().value;
          if (oldestKey === undefined) {
            break;
          }
          entries.delete(oldestKey);
        }
      }
      entries.delete(key);
      entries.set(key, {
        value,
        expiresAtMs: nowMs + ttlMs,
      });
    },
    size() {
      return entries.size;
    },
  };
}

/**
 * Base64url-encode a Uint8Array without padding.
 */
function base64UrlEncodeBytes(bytes) {
  let binary = '';
  for (let i = 0; i < bytes.length; i += 1) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

/**
 * Base64url-encode a JSON-serializable object.
 */
function base64UrlEncodeJson(value) {
  const bytes = new TextEncoder().encode(JSON.stringify(value));
  return base64UrlEncodeBytes(bytes);
}

/**
 * Decode a PKCS#8 PEM private key into DER bytes.
 */
function decodePkcs8Pem(rawPem) {
  const normalized = rawPem.replace(/\\n/g, '\n').trim();
  const match = normalized.match(
    /-----BEGIN PRIVATE KEY-----([\s\S]*?)-----END PRIVATE KEY-----/
  );
  if (!match) {
    throw new Error('Invalid PKCS#8 private key PEM');
  }
  const base64Body = match[1].replace(/\s+/g, '');
  if (!base64Body) {
    throw new Error('Empty PKCS#8 private key PEM');
  }
  const binary = atob(base64Body);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

/**
 * Create a short-lived RS256 GitHub App JWT signed with Web Crypto.
 */
export async function createGithubAppJwt({ appId, privateKeyPem, nowMs }) {
  const keyBytes = decodePkcs8Pem(privateKeyPem);
  const cryptoKey = await globalThis.crypto.subtle.importKey(
    'pkcs8',
    keyBytes,
    { name: 'RSASSA-PKCS1-v1_5', hash: 'SHA-256' },
    false,
    ['sign']
  );

  const nowSec = Math.floor(nowMs / 1000);
  const headerSegment = base64UrlEncodeJson({ alg: 'RS256', typ: 'JWT' });
  const payloadSegment = base64UrlEncodeJson({
    iat: nowSec - 60,
    exp: nowSec + 540,
    iss: appId,
  });
  const signingInput = `${headerSegment}.${payloadSegment}`;
  const signature = await globalThis.crypto.subtle.sign(
    'RSASSA-PKCS1-v1_5',
    cryptoKey,
    new TextEncoder().encode(signingInput)
  );
  return `${signingInput}.${base64UrlEncodeBytes(new Uint8Array(signature))}`;
}

/**
 * Resolve GitHub auth configuration from env (either complete GitHub App
 * credentials or fallback GITHUB_TOKEN).
 */
function resolveGithubAuthConfig(env) {
  const appId = typeof env?.GITHUB_APP_ID === 'string' ? env.GITHUB_APP_ID.trim() : '';
  const installationId =
    typeof env?.GITHUB_APP_INSTALLATION_ID === 'string'
      ? env.GITHUB_APP_INSTALLATION_ID.trim()
      : '';
  const privateKeyPem =
    typeof env?.GITHUB_APP_PRIVATE_KEY === 'string'
      ? env.GITHUB_APP_PRIVATE_KEY.trim()
      : '';
  const patToken =
    typeof env?.GITHUB_TOKEN === 'string' ? env.GITHUB_TOKEN.trim() : '';

  const hasAnyApp = Boolean(appId || installationId || privateKeyPem);
  const hasAllApp = Boolean(appId && installationId && privateKeyPem);

  if (hasAllApp) {
    if (
      !GITHUB_APP_ID_RE.test(appId) ||
      !GITHUB_INSTALLATION_ID_RE.test(installationId)
    ) {
      return { ok: false };
    }
    return {
      ok: true,
      mode: 'app',
      appId,
      installationId,
      privateKeyPem,
    };
  }

  if (hasAnyApp) {
    return { ok: false };
  }

  if (patToken) {
    return { ok: true, mode: 'pat', token: patToken };
  }

  return { ok: false };
}

/**
 * Determine whether a non-201 GitHub issue creation response warrants a single
 * retry without labels.
 *
 * Retries ONLY on:
 * - HTTP 422
 * - HTTP 403 whose response indicates label or permission validation failure
 *   (explicitly NOT retrying on 403 rate-limit, abuse, or bad-token errors).
 */
async function shouldRetryWithoutLabels(res) {
  if (res.status === 422) {
    return true;
  }
  if (res.status !== 403) {
    return false;
  }

  const remaining = res.headers?.get('x-ratelimit-remaining');
  if (remaining === '0' || res.headers?.has('retry-after')) {
    return false;
  }

  const rawBody = await res.text().catch(() => '');
  let combined = rawBody;
  try {
    const parsed = JSON.parse(rawBody);
    const parts = [];
    if (typeof parsed?.message === 'string') {
      parts.push(parsed.message);
    }
    if (Array.isArray(parsed?.errors)) {
      for (const err of parsed.errors) {
        if (typeof err === 'string') {
          parts.push(err);
        } else if (err && typeof err === 'object') {
          if (typeof err.field === 'string') parts.push(err.field);
          if (typeof err.message === 'string') parts.push(err.message);
          if (typeof err.code === 'string') parts.push(err.code);
        }
      }
    }
    if (parts.length > 0) {
      combined = parts.join(' ');
    }
  } catch {
    // Keep rawBody text
  }

  const normalized = combined.toLowerCase();
  if (
    /rate limit|secondary rate|abuse|exceeded|bad credentials|bad token|invalid token|token.*expired|suspended|blocked|archived/.test(
      normalized
    )
  ) {
    return false;
  }

  return /label|labels|permission|triage|collaborator|resource not accessible|validation failed/.test(
    normalized
  );
}

/**
 * Check Content-Type header is application/json (with optional parameters).
 */
function isJsonContentType(headerValue) {
  if (typeof headerValue !== 'string') {
    return false;
  }
  const mediaType = headerValue.split(';')[0].trim().toLowerCase();
  return mediaType === 'application/json';
}

/**
 * Read JSON safely from optional RELAY_STATE KV binding.
 */
async function readKvJson(kv, key) {
  if (!kv || typeof kv.get !== 'function') {
    return null;
  }
  try {
    const raw = await kv.get(key);
    if (raw === null || raw === undefined) {
      return null;
    }
    return typeof raw === 'string' ? JSON.parse(raw) : raw;
  } catch {
    return null;
  }
}

/**
 * Create the Worker fetch handler with injectable dependencies for unit tests.
 */
export function createHandler(options = {}) {
  const fetchImpl = options.fetchImpl || ((...args) => globalThis.fetch(...args));
  const now = options.now || (() => Date.now());
  const inMemoryLimiter =
    options.rateLimiter || createInMemoryRateLimiter(options.maxBuckets);
  const dailyQuotaTracker =
    options.dailyQuotaTracker || createDailyQuotaTracker();
  const idempotencyStore =
    options.idempotencyStore || createIdempotencyStore();

  // Cached GitHub App installation token (scoped to this handler instance)
  let cachedAppToken = null;

  async function obtainGithubToken(authConfig) {
    if (authConfig.mode === 'pat') {
      return { ok: true, token: authConfig.token };
    }

    const currentMs = now();
    const cacheKey = `${authConfig.appId}:${authConfig.installationId}:${authConfig.privateKeyPem}`;
    if (
      cachedAppToken &&
      cachedAppToken.cacheKey === cacheKey &&
      cachedAppToken.expiresAtMs - TOKEN_REFRESH_MARGIN_MS > currentMs
    ) {
      return { ok: true, token: cachedAppToken.token };
    }

    let jwt;
    try {
      jwt = await createGithubAppJwt({
        appId: authConfig.appId,
        privateKeyPem: authConfig.privateKeyPem,
        nowMs: currentMs,
      });
    } catch {
      return {
        ok: false,
        status: 500,
        code: 'misconfigured',
        error: 'Relay is not configured',
      };
    }

    const tokenEndpoint = `${GITHUB_API_BASE}/app/installations/${authConfig.installationId}/access_tokens`;
    let tokenRes;
    try {
      tokenRes = await fetchImpl(tokenEndpoint, {
        method: 'POST',
        headers: {
          Authorization: `Bearer ${jwt}`,
          Accept: 'application/vnd.github+json',
          'X-GitHub-Api-Version': '2022-11-28',
          'User-Agent': USER_AGENT,
        },
      });
    } catch {
      return {
        ok: false,
        status: 502,
        code: 'upstream_error',
        error: 'Failed to contact GitHub API',
      };
    }

    if (tokenRes.status !== 201 && tokenRes.status !== 200) {
      return {
        ok: false,
        status: 502,
        code: 'upstream_error',
        error: `GitHub App token exchange returned HTTP ${tokenRes.status}`,
      };
    }

    let tokenData;
    try {
      tokenData = await tokenRes.json();
    } catch {
      return {
        ok: false,
        status: 502,
        code: 'upstream_error',
        error: 'Invalid response from GitHub API',
      };
    }

    const accessToken =
      typeof tokenData?.token === 'string' ? tokenData.token.trim() : '';
    if (!accessToken) {
      return {
        ok: false,
        status: 502,
        code: 'upstream_error',
        error: 'Unexpected token payload from GitHub API',
      };
    }

    const parsedExpiry = Date.parse(tokenData?.expires_at);
    const expiresAtMs = Number.isFinite(parsedExpiry)
      ? parsedExpiry
      : currentMs + 50 * 60_000;

    cachedAppToken = {
      cacheKey,
      token: accessToken,
      expiresAtMs,
    };

    return { ok: true, token: accessToken };
  }

  async function checkAndConsumeDailyQuota(env, dailyLimit, nowMs) {
    const { utcDay, retryAfterSec } = getUtcDayWindow(nowMs);
    const kv = env?.RELAY_STATE;
    if (kv && typeof kv.get === 'function' && typeof kv.put === 'function') {
      const kvKey = `daily-count:${utcDay}`;
      try {
        const raw = await kv.get(kvKey);
        const current = raw === null || raw === undefined
          ? 0
          : Number.parseInt(String(raw).trim(), 10);
        const safeCount = Number.isFinite(current) && current >= 0 ? current : 0;
        if (safeCount >= dailyLimit) {
          return { allowed: false, retryAfterSec };
        }
        await kv.put(kvKey, String(safeCount + 1), {
          expirationTtl: Math.max(60, retryAfterSec + 3600),
        });
        return { allowed: true, retryAfterSec: 0 };
      } catch {
        // Fall back to in-memory UTC-day tracker on KV error
      }
    }
    return dailyQuotaTracker.consume(dailyLimit, nowMs);
  }

  return async function handleRequest(request, env = {}, _ctx = undefined) {
    let pathname;
    try {
      pathname = new URL(request.url).pathname;
    } catch {
      return jsonResponse({ error: 'Invalid request URL', code: 'invalid_payload' }, 400);
    }

    const method = (request.method || 'GET').toUpperCase();

    // Health check route (never exposes secrets or token presence)
    if (pathname === '/health') {
      if (method !== 'GET') {
        return jsonResponse(
          { error: 'Method not allowed', code: 'method_not_allowed' },
          405,
          { Allow: 'GET' }
        );
      }
      return jsonResponse({ ok: true, service: SERVICE_NAME }, 200);
    }

    // Issue report submission routes
    if (pathname !== '/' && pathname !== '/v1/report') {
      return jsonResponse({ error: 'Not found', code: 'not_found' }, 404);
    }

    if (method !== 'POST') {
      return jsonResponse(
        { error: 'Method not allowed', code: 'method_not_allowed' },
        405,
        { Allow: 'POST' }
      );
    }

    // Optional shared intake key check (constant-time)
    const configuredKey =
      typeof env?.INTAKE_KEY === 'string' ? env.INTAKE_KEY.trim() : '';
    if (configuredKey.length > 0) {
      const providedKey = request.headers.get('X-Packing-Cam-Key') || '';
      if (!timingSafeEqual(providedKey, configuredKey)) {
        return jsonResponse({ error: 'Unauthorized', code: 'unauthorized' }, 401);
      }
    }

    // Rate limiting (prefer Cloudflare native binding, fall back to in-memory)
    const rateLimitMax = parsePositiveInt(env?.RATE_LIMIT_MAX, DEFAULT_RATE_LIMIT_MAX);
    const rateLimitWindowSec = parsePositiveInt(
      env?.RATE_LIMIT_WINDOW_SEC,
      DEFAULT_RATE_LIMIT_WINDOW_SEC
    );
    const rateLimiterWindowSec = parsePositiveInt(
      env?.RATE_LIMITER_WINDOW_SEC,
      DEFAULT_RATE_LIMITER_WINDOW_SEC
    );
    const clientIpKey = normalizeClientIpKey(request.headers.get('CF-Connecting-IP'));

    if (env?.RATE_LIMITER && typeof env.RATE_LIMITER.limit === 'function') {
      try {
        const outcome = await env.RATE_LIMITER.limit({ key: clientIpKey });
        if (!outcome || !outcome.success) {
          return jsonResponse(
            {
              error: 'Too many reports submitted. Please try again later.',
              code: 'rate_limited',
            },
            429,
            { 'Retry-After': String(rateLimiterWindowSec) }
          );
        }
      } catch {
        // If native limiter throws unexpectedly, fall back to in-memory limiter
        const check = inMemoryLimiter.check(
          clientIpKey,
          rateLimitMax,
          rateLimitWindowSec * 1000,
          now()
        );
        if (!check.allowed) {
          return jsonResponse(
            {
              error: 'Too many reports submitted. Please try again later.',
              code: 'rate_limited',
            },
            429,
            { 'Retry-After': String(check.retryAfterSec) }
          );
        }
      }
    } else {
      const check = inMemoryLimiter.check(
        clientIpKey,
        rateLimitMax,
        rateLimitWindowSec * 1000,
        now()
      );
      if (!check.allowed) {
        return jsonResponse(
          {
            error: 'Too many reports submitted. Please try again later.',
            code: 'rate_limited',
          },
          429,
          { 'Retry-After': String(check.retryAfterSec) }
        );
      }
    }

    // Require application/json Content-Type
    if (!isJsonContentType(request.headers.get('Content-Type'))) {
      return jsonResponse(
        {
          error: 'Content-Type must be application/json',
          code: 'invalid_payload',
        },
        415
      );
    }

    // Enforce raw body byte limit safely on the stream
    const bodyResult = await readBodyWithLimit(request, MAX_BODY_BYTES);
    if (!bodyResult.ok) {
      return jsonResponse(
        {
          error: `Payload exceeds maximum size of ${MAX_BODY_BYTES} bytes`,
          code: 'invalid_payload',
        },
        413
      );
    }

    // Parse JSON
    let parsedJson;
    try {
      parsedJson = JSON.parse(bodyResult.text);
    } catch {
      return jsonResponse(
        { error: 'Malformed JSON body', code: 'invalid_payload' },
        400
      );
    }

    // Validate schema
    const validated = validatePayload(parsedJson);
    if (!validated.ok) {
      return jsonResponse(
        { error: validated.error, code: 'invalid_payload' },
        400
      );
    }

    // Validate server-side configuration (pinned repo & GitHub auth)
    const repoInfo = parseGithubRepo(env?.GITHUB_REPO);
    const authConfig = resolveGithubAuthConfig(env);
    if (!repoInfo || !authConfig.ok) {
      return jsonResponse(
        { error: 'Relay is not configured', code: 'misconfigured' },
        500
      );
    }

    const { title, body, comments, labels, reportId } = validated.value;
    const normalizedReportId =
      typeof reportId === 'string' && reportId.trim().length > 0
        ? reportId.trim()
        : null;
    const repoSlug = `${repoInfo.owner}/${repoInfo.repo}`;
    const idempotencyKey = normalizedReportId
      ? `report:${repoSlug}:${normalizedReportId}`
      : null;

    // Deduplicate by reportId before consuming daily quota or hitting GitHub
    if (idempotencyKey) {
      const currentMs = now();
      let cached = idempotencyStore.get(idempotencyKey, currentMs);
      if (!cached && env?.RELAY_STATE) {
        const kvCached = await readKvJson(env.RELAY_STATE, idempotencyKey);
        if (
          kvCached &&
          Number.isInteger(kvCached.issueNumber) &&
          kvCached.issueNumber > 0 &&
          typeof kvCached.issueUrl === 'string' &&
          kvCached.issueUrl.startsWith('https://github.com/')
        ) {
          cached = {
            issueNumber: kvCached.issueNumber,
            issueUrl: kvCached.issueUrl,
          };
          idempotencyStore.set(idempotencyKey, cached, currentMs);
        }
      }
      if (cached) {
        return jsonResponse(
          {
            ok: true,
            issueNumber: cached.issueNumber,
            issueUrl: cached.issueUrl,
            deduplicated: true,
          },
          200
        );
      }
    }

    // Global UTC daily cap across all callers
    const dailyLimit = parsePositiveInt(
      env?.DAILY_REPORT_LIMIT,
      DEFAULT_DAILY_REPORT_LIMIT
    );
    const dailyQuota = await checkAndConsumeDailyQuota(env, dailyLimit, now());
    if (!dailyQuota.allowed) {
      return jsonResponse(
        {
          error: 'Daily report limit reached. Please try again tomorrow.',
          code: 'rate_limited',
        },
        429,
        { 'Retry-After': String(dailyQuota.retryAfterSec) }
      );
    }

    // Obtain GitHub API token (GitHub App installation token or PAT)
    const tokenResult = await obtainGithubToken(authConfig);
    if (!tokenResult.ok) {
      return jsonResponse(
        { error: tokenResult.error, code: tokenResult.code },
        tokenResult.status
      );
    }

    // Neutralize untrusted Markdown and prepend unauthenticated-sender banner
    const safeTitle = clampChars(neutralizeMarkdown(title), MAX_GITHUB_TITLE_CHARS);
    const safeBody = clampChars(
      `${UNAUTHENTICATED_BANNER}${neutralizeMarkdown(body)}`,
      MAX_BODY_CHARS
    );
    const safeComments = comments.map((comment) =>
      clampChars(neutralizeMarkdown(comment), MAX_COMMENT_CHARS)
    );

    const issuesEndpoint = `${GITHUB_API_BASE}/repos/${repoInfo.owner}/${repoInfo.repo}/issues`;
    const githubHeaders = {
      Authorization: `Bearer ${tokenResult.token}`,
      Accept: 'application/vnd.github+json',
      'Content-Type': 'application/json; charset=utf-8',
      'X-GitHub-Api-Version': '2022-11-28',
      'User-Agent': USER_AGENT,
    };

    const postIssue = async (includeLabels) => {
      const payload =
        includeLabels && labels.length > 0
          ? { title: safeTitle, body: safeBody, labels }
          : { title: safeTitle, body: safeBody };
      return fetchImpl(issuesEndpoint, {
        method: 'POST',
        headers: githubHeaders,
        body: JSON.stringify(payload),
      });
    };

    let issueRes;
    try {
      issueRes = await postIssue(labels.length > 0);
      if (labels.length > 0 && (await shouldRetryWithoutLabels(issueRes))) {
        issueRes = await postIssue(false);
      }
    } catch {
      return jsonResponse(
        { error: 'Failed to contact GitHub API', code: 'upstream_error' },
        502
      );
    }

    if (issueRes.status !== 201) {
      return jsonResponse(
        {
          error: `GitHub API returned HTTP ${issueRes.status}`,
          code: 'upstream_error',
        },
        502
      );
    }

    let issueData;
    try {
      issueData = await issueRes.json();
    } catch {
      return jsonResponse(
        { error: 'Invalid response from GitHub API', code: 'upstream_error' },
        502
      );
    }

    const issueNumber = issueData?.number;
    const issueUrl = issueData?.html_url;
    if (
      !Number.isInteger(issueNumber) ||
      issueNumber <= 0 ||
      typeof issueUrl !== 'string' ||
      !issueUrl.startsWith('https://github.com/')
    ) {
      return jsonResponse(
        { error: 'Unexpected issue payload from GitHub API', code: 'upstream_error' },
        502
      );
    }

    // Post optional follow-up comments; failures become a non-fatal warning
    let failedComments = 0;
    if (safeComments.length > 0) {
      const commentsEndpoint = `${issuesEndpoint}/${issueNumber}/comments`;
      for (const commentBody of safeComments) {
        try {
          const commentRes = await fetchImpl(commentsEndpoint, {
            method: 'POST',
            headers: githubHeaders,
            body: JSON.stringify({ body: commentBody }),
          });
          if (commentRes.status !== 201 && commentRes.status !== 200) {
            failedComments += 1;
          }
        } catch {
          failedComments += 1;
        }
      }
    }

    // Record successful reportId for idempotent retries
    if (idempotencyKey) {
      const record = { issueNumber, issueUrl };
      idempotencyStore.set(idempotencyKey, record, now());
      if (env?.RELAY_STATE && typeof env.RELAY_STATE.put === 'function') {
        try {
          await env.RELAY_STATE.put(idempotencyKey, JSON.stringify(record), {
            expirationTtl: DEFAULT_IDEMPOTENCY_TTL_SEC,
          });
        } catch {
          // Non-fatal: in-memory idempotency cache is still populated
        }
      }
    }

    const warning =
      failedComments > 0
        ? `Issue created, but ${failedComments} of ${safeComments.length} follow-up log comment(s) could not be posted.`
        : null;

    return jsonResponse(
      {
        issueNumber,
        issueUrl,
        warning,
      },
      201
    );
  };
}

const defaultHandler = createHandler();

export default {
  fetch(request, env, ctx) {
    return defaultHandler(request, env, ctx);
  },
};

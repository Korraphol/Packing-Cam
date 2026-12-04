/**
 * Packing-Cam Issue Relay — Zero-dependency Cloudflare Worker (ESM)
 *
 * Accepts sanitized issue reports from the Packing-Cam desktop app and creates
 * GitHub Issues (plus optional follow-up log comments) in the server-pinned
 * target repository using a server-side GitHub token.
 */

export const SERVICE_NAME = 'packing-cam-issue-relay';
export const MAX_BODY_BYTES = 262_144; // 256 KB
export const MAX_TITLE_CHARS = 200;
export const MAX_BODY_CHARS = 64_000;
export const MAX_COMMENTS = 3;
export const MAX_COMMENT_CHARS = 64_000;
export const MAX_REPORT_ID_CHARS = 80;
export const DEFAULT_RATE_LIMIT_MAX = 5;
export const DEFAULT_RATE_LIMIT_WINDOW_SEC = 600;
export const MAX_RATE_LIMIT_BUCKETS = 2048;

const GITHUB_API_BASE = 'https://api.github.com';
const USER_AGENT = 'Packing-Cam-Issue-Relay/1.0';
const APP_VERSION_RE = /^[0-9A-Za-z._+-]{1,32}$/;
const GITHUB_SEGMENT_RE = /^[A-Za-z0-9_.-]{1,100}$/;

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
 * Create the Worker fetch handler with injectable dependencies for unit tests.
 */
export function createHandler(options = {}) {
  const fetchImpl = options.fetchImpl || ((...args) => globalThis.fetch(...args));
  const now = options.now || (() => Date.now());
  const inMemoryLimiter =
    options.rateLimiter || createInMemoryRateLimiter(options.maxBuckets);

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
    const clientIp = (request.headers.get('CF-Connecting-IP') || '').trim() || 'unknown';

    if (env?.RATE_LIMITER && typeof env.RATE_LIMITER.limit === 'function') {
      try {
        const outcome = await env.RATE_LIMITER.limit({ key: clientIp });
        if (!outcome || !outcome.success) {
          return jsonResponse(
            {
              error: 'Too many reports submitted. Please try again later.',
              code: 'rate_limited',
            },
            429,
            { 'Retry-After': String(rateLimitWindowSec) }
          );
        }
      } catch {
        // If native limiter throws unexpectedly, fall back to in-memory limiter
        const check = inMemoryLimiter.check(
          clientIp,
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
        clientIp,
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

    // Validate server-side configuration (pinned repo & GitHub token)
    const githubToken =
      typeof env?.GITHUB_TOKEN === 'string' ? env.GITHUB_TOKEN.trim() : '';
    const repoInfo = parseGithubRepo(env?.GITHUB_REPO);
    if (!githubToken || !repoInfo) {
      return jsonResponse(
        { error: 'Relay is not configured', code: 'misconfigured' },
        500
      );
    }

    const { title, body, comments, labels } = validated.value;
    const issuesEndpoint = `${GITHUB_API_BASE}/repos/${repoInfo.owner}/${repoInfo.repo}/issues`;
    const githubHeaders = {
      Authorization: `Bearer ${githubToken}`,
      Accept: 'application/vnd.github+json',
      'Content-Type': 'application/json; charset=utf-8',
      'X-GitHub-Api-Version': '2022-11-28',
      'User-Agent': USER_AGENT,
    };

    const postIssue = async (includeLabels) => {
      const payload = includeLabels && labels.length > 0
        ? { title, body, labels }
        : { title, body };
      return fetchImpl(issuesEndpoint, {
        method: 'POST',
        headers: githubHeaders,
        body: JSON.stringify(payload),
      });
    };

    let issueRes;
    try {
      issueRes = await postIssue(labels.length > 0);
      if ((issueRes.status === 422 || issueRes.status === 403) && labels.length > 0) {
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
    if (comments.length > 0) {
      const commentsEndpoint = `${issuesEndpoint}/${issueNumber}/comments`;
      for (const commentBody of comments) {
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

    const warning =
      failedComments > 0
        ? `Issue created, but ${failedComments} of ${comments.length} follow-up log comment(s) could not be posted.`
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

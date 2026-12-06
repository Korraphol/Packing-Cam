import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import crypto from 'node:crypto';

import workerDefault, {
  ALLOWED_LABELS,
  MAX_BODY_BYTES,
  MAX_BODY_CHARS,
  SERVICE_NAME,
  UNAUTHENTICATED_BANNER,
  clampChars,
  createDailyQuotaTracker,
  createHandler,
  createIdempotencyStore,
  createInMemoryRateLimiter,
  normalizeClientIpKey,
  neutralizeMarkdown,
  parseGithubRepo,
  sanitizeLabels,
  timingSafeEqual,
  validatePayload,
} from '../src/index.js';

const BASE_ENV = {
  GITHUB_REPO: 'Korraphol/Packing-Cam',
  GITHUB_TOKEN: 'ghp_test_secret_token_do_not_leak_9999',
  RATE_LIMIT_MAX: '5',
  RATE_LIMIT_WINDOW_SEC: '600',
};

function makeValidPayload(overrides = {}) {
  return {
    schemaVersion: 1,
    kind: 'manual',
    title: '[Bug] Camera preview freezes after reconnect',
    body: '## Description\nCamera froze after USB cable reconnect.',
    comments: [],
    labels: ['bug', 'packing-cam-report', 'user-report'],
    appVersion: '1.0.18',
    reportId: 'rep-20261205-001',
    ...overrides,
  };
}

function makeJsonRequest(
  payload,
  {
    url = 'https://relay.example.workers.dev/v1/report',
    method = 'POST',
    headers = {},
    rawBody = undefined,
  } = {}
) {
  const body =
    rawBody !== undefined ? rawBody : JSON.stringify(payload);
  return new Request(url, {
    method,
    headers: {
      'Content-Type': 'application/json; charset=utf-8',
      'CF-Connecting-IP': '203.0.113.10',
      ...headers,
    },
    body: method === 'GET' || method === 'HEAD' ? undefined : body,
  });
}

function jsonFetchResponse(body, status = 201, extraHeaders = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      'Content-Type': 'application/json',
      ...extraHeaders,
    },
  });
}

function createMockKv() {
  const store = new Map();
  return {
    store,
    async get(key) {
      return store.has(key) ? store.get(key) : null;
    },
    async put(key, value) {
      store.set(key, String(value));
    },
  };
}

function generateTestRsaKeyPair() {
  return crypto.generateKeyPairSync('rsa', {
    modulusLength: 2048,
    publicKeyEncoding: { type: 'spki', format: 'pem' },
    privateKeyEncoding: { type: 'pkcs8', format: 'pem' },
  });
}

function decodeBase64UrlJson(segment) {
  const padded = segment.replace(/-/g, '+').replace(/_/g, '/');
  return JSON.parse(Buffer.from(padded, 'base64').toString('utf8'));
}

describe('pure helpers', () => {
  it('timingSafeEqual handles equal, different, unequal-length, and non-string inputs', () => {
    assert.equal(timingSafeEqual('secret-key-123', 'secret-key-123'), true);
    assert.equal(timingSafeEqual('secret-key-123', 'secret-key-124'), false);
    assert.equal(timingSafeEqual('short', 'much-longer-string'), false);
    assert.equal(timingSafeEqual('', ''), true);
    assert.equal(timingSafeEqual('abc', null), false);
    assert.equal(timingSafeEqual(undefined, 'abc'), false);
  });

  it('parseGithubRepo validates owner/repo format strictly', () => {
    assert.deepEqual(parseGithubRepo('Korraphol/Packing-Cam'), {
      owner: 'Korraphol',
      repo: 'Packing-Cam',
    });
    assert.equal(parseGithubRepo('  owner.1/repo_2-test  ')?.repo, 'repo_2-test');
    assert.equal(parseGithubRepo(''), null);
    assert.equal(parseGithubRepo('noslash'), null);
    assert.equal(parseGithubRepo('a/b/c'), null);
    assert.equal(parseGithubRepo('../repo'), null);
    assert.equal(parseGithubRepo('owner/..'), null);
    assert.equal(parseGithubRepo('owner/bad repo'), null);
  });

  it('sanitizeLabels filters strictly against allowlist, deduplicates, and ensures packing-cam-report', () => {
    assert.deepEqual(
      sanitizeLabels(['bug', 'crash', 'EVIL-LABEL', 'BUG', 'security', 123, 'user-report']),
      ['bug', 'crash', 'user-report', 'packing-cam-report']
    );
    assert.deepEqual(sanitizeLabels([]), ['packing-cam-report']);
    assert.deepEqual(sanitizeLabels(undefined), ['packing-cam-report']);
    assert.ok(ALLOWED_LABELS.includes('crash'));
    assert.ok(ALLOWED_LABELS.includes('packing-cam-report'));
  });

  it('validatePayload accepts valid payloads and rejects invalid fields', () => {
    const valid = validatePayload(makeValidPayload());
    assert.equal(valid.ok, true);
    assert.equal(valid.value.title, '[Bug] Camera preview freezes after reconnect');

    assert.equal(validatePayload(null).ok, false);
    assert.equal(validatePayload([]).ok, false);
    assert.equal(validatePayload(makeValidPayload({ schemaVersion: 2 })).ok, false);
    assert.equal(validatePayload(makeValidPayload({ kind: 'unknown' })).ok, false);
    assert.equal(validatePayload(makeValidPayload({ title: '   ' })).ok, false);
    assert.equal(validatePayload(makeValidPayload({ title: 'x'.repeat(201) })).ok, false);
    assert.equal(validatePayload(makeValidPayload({ body: '   ' })).ok, false);
    assert.equal(validatePayload(makeValidPayload({ body: 'a'.repeat(64_001) })).ok, false);
    assert.equal(
      validatePayload(makeValidPayload({ comments: ['1', '2', '3', '4'] })).ok,
      false
    );
    assert.equal(validatePayload(makeValidPayload({ comments: ['   '] })).ok, false);
    assert.equal(
      validatePayload(makeValidPayload({ comments: ['a'.repeat(64_001)] })).ok,
      false
    );
    assert.equal(validatePayload(makeValidPayload({ labels: 'bug' })).ok, false);
    assert.equal(
      validatePayload(makeValidPayload({ appVersion: '1.0.0; rm -rf /' })).ok,
      false
    );
    assert.equal(
      validatePayload(makeValidPayload({ reportId: 'r'.repeat(81) })).ok,
      false
    );
  });

  it('in-memory rate limiter bounds bucket count', () => {
    const limiter = createInMemoryRateLimiter(3);
    for (let i = 0; i < 10; i += 1) {
      const res = limiter.check(`198.51.100.${i}`, 5, 60_000, 1000 + i);
      assert.equal(res.allowed, true);
    }
    assert.ok(limiter.size() <= 3);
  });

  it('neutralizeMarkdown neutralizes @mentions, #issue refs, and URLs idempotently', () => {
    // @mentions & preserving already-escaped @\u200B
    assert.equal(
      neutralizeMarkdown('Ping @alice, @org/team, and already @\u200Bbob'),
      'Ping @\u200Balice, @\u200Borg/team, and already @\u200Bbob'
    );

    // #123 and owner/repo#123 cross-references while preserving headings
    assert.equal(
      neutralizeMarkdown('## Description\nSee #123, Korraphol/Packing-Cam#45, and #\u200B99'),
      '## Description\nSee #\u200B123, Korraphol/Packing-Cam#\u200B45, and #\u200B99'
    );

    // Markdown links, deceptive URL labels, images, autolinks, and bare URLs
    const rawLinks = [
      'Click [here](https://evil.example/login?x=1).',
      'Fake [https://github.com/safe](https://phish.example/steal)',
      'Pixel ![tracker](http://track.example/p.png)',
      'Auto <https://auto.example/path>',
      'Bare https://bare.example/a(b)/c. And http://plain.example/test!',
    ].join('\n');
    const neutralized = neutralizeMarkdown(rawLinks);

    assert.equal(/https?:\/\//i.test(neutralized), false);
    assert.ok(neutralized.includes('`hxxps://evil.example/login?x=1`'));
    assert.ok(neutralized.includes('`hxxps://github.com/safe` (`hxxps://phish.example/steal`)'));
    assert.ok(neutralized.includes('`hxxp://track.example/p.png`'));
    assert.ok(neutralized.includes('`hxxps://auto.example/path`'));
    assert.ok(neutralized.includes('`hxxps://bare.example/a(b)/c`.'));
    assert.ok(neutralized.includes('`hxxp://plain.example/test`!'));

    // Idempotent when called twice
    assert.equal(neutralizeMarkdown(neutralized), neutralized);
  });

  it('clampChars respects maxChars without splitting UTF-16 surrogate pairs', () => {
    const text = 'abc😀xyz'; // '😀' is 2 code units at indices 3..4
    assert.equal(clampChars(text, 4), 'abc');
    assert.equal(clampChars(text, 5), 'abc😀');
    assert.equal(clampChars(text, 100), text);
  });

  it('normalizeClientIpKey groups IPv6 addresses by /64 prefix and leaves IPv4 intact', () => {
    assert.equal(normalizeClientIpKey('203.0.113.10'), '203.0.113.10');
    assert.equal(normalizeClientIpKey('  '), 'unknown');
    assert.equal(normalizeClientIpKey(null), 'unknown');

    const a = normalizeClientIpKey('2001:0db8:85a3:0001::1');
    const b = normalizeClientIpKey('2001:db8:85a3:1:ffff:aaaa:bbbb:cccc');
    const c = normalizeClientIpKey('2001:db8:85a3:2::1');
    assert.equal(a, '2001:db8:85a3:1::/64');
    assert.equal(a, b);
    assert.notEqual(a, c);
    assert.equal(normalizeClientIpKey('[fe80::1%eth0]'), 'fe80:0:0:0::/64');
    assert.equal(normalizeClientIpKey('::1'), '0:0:0:0::/64');
  });

  it('createDailyQuotaTracker enforces limit per UTC day and resets on next day', () => {
    const tracker = createDailyQuotaTracker();
    const day1 = Date.UTC(2026, 11, 5, 23, 59, 0);
    const day2 = Date.UTC(2026, 11, 6, 0, 0, 1);

    assert.equal(tracker.consume(2, day1).allowed, true);
    assert.equal(tracker.consume(2, day1).allowed, true);
    const blocked = tracker.consume(2, day1);
    assert.equal(blocked.allowed, false);
    assert.equal(blocked.retryAfterSec, 60);

    // Resets at UTC midnight
    assert.equal(tracker.consume(2, day2).allowed, true);
    assert.equal(tracker.currentCount(day2), 1);
  });

  it('createIdempotencyStore enforces bounded LRU eviction and TTL expiry', () => {
    const store = createIdempotencyStore({ maxEntries: 2, ttlMs: 10_000 });
    store.set('k1', { issueNumber: 1 }, 1000);
    store.set('k2', { issueNumber: 2 }, 1000);
    // Touch k1 so k2 becomes least recently used
    assert.deepEqual(store.get('k1', 2000), { issueNumber: 1 });
    store.set('k3', { issueNumber: 3 }, 2000);

    assert.equal(store.size(), 2);
    assert.equal(store.get('k2', 2000), null);
    assert.deepEqual(store.get('k1', 2000), { issueNumber: 1 });

    // TTL expiration
    assert.equal(store.get('k1', 11_000), null);
  });
});

describe('HTTP routes & security', () => {
  it('GET /health returns 200 without leaking secrets or token status', async () => {
    const handler = createHandler();
    const res = await handler(
      new Request('https://relay.example.workers.dev/health', { method: 'GET' }),
      { ...BASE_ENV, INTAKE_KEY: 'super-secret-intake' }
    );
    assert.equal(res.status, 200);
    const bodyText = await res.text();
    assert.deepEqual(JSON.parse(bodyText), { ok: true, service: SERVICE_NAME });
    assert.equal(bodyText.includes('GITHUB_TOKEN'), false);
    assert.equal(bodyText.includes('ghp_test'), false);
    assert.equal(bodyText.includes('super-secret-intake'), false);
    assert.equal(res.headers.get('X-Content-Type-Options'), 'nosniff');
  });

  it('rejects wrong methods and unknown paths with 405 / 404 JSON', async () => {
    const handler = createHandler();

    const postHealth = await handler(
      new Request('https://relay.example.workers.dev/health', { method: 'POST' }),
      BASE_ENV
    );
    assert.equal(postHealth.status, 405);
    assert.equal(postHealth.headers.get('Allow'), 'GET');

    const getRoot = await handler(
      new Request('https://relay.example.workers.dev/', { method: 'GET' }),
      BASE_ENV
    );
    assert.equal(getRoot.status, 405);
    assert.equal(getRoot.headers.get('Allow'), 'POST');

    const putReport = await handler(
      new Request('https://relay.example.workers.dev/v1/report', { method: 'PUT' }),
      BASE_ENV
    );
    assert.equal(putReport.status, 405);

    const notFound = await handler(
      new Request('https://relay.example.workers.dev/v2/unknown', { method: 'POST' }),
      BASE_ENV
    );
    assert.equal(notFound.status, 404);
    assert.equal((await notFound.json()).code, 'not_found');
  });

  it('enforces INTAKE_KEY when configured (missing / wrong -> 401, valid -> 201)', async () => {
    const fetchCalls = [];
    const handler = createHandler({
      fetchImpl: async (url, init) => {
        fetchCalls.push({ url, init });
        return jsonFetchResponse(
          { number: 42, html_url: 'https://github.com/Korraphol/Packing-Cam/issues/42' },
          201
        );
      },
    });
    const envWithKey = { ...BASE_ENV, INTAKE_KEY: 'station-intake-key-xyz' };

    const missingKeyRes = await handler(makeJsonRequest(makeValidPayload()), envWithKey);
    assert.equal(missingKeyRes.status, 401);
    assert.equal((await missingKeyRes.json()).code, 'unauthorized');

    const wrongKeyRes = await handler(
      makeJsonRequest(makeValidPayload(), {
        headers: { 'X-Packing-Cam-Key': 'wrong-key' },
      }),
      envWithKey
    );
    assert.equal(wrongKeyRes.status, 401);
    assert.equal((await wrongKeyRes.json()).code, 'unauthorized');
    assert.equal(fetchCalls.length, 0);

    const validKeyRes = await handler(
      makeJsonRequest(makeValidPayload(), {
        headers: { 'X-Packing-Cam-Key': 'station-intake-key-xyz' },
      }),
      envWithKey
    );
    assert.equal(validKeyRes.status, 201);
    const data = await validKeyRes.json();
    assert.equal(data.issueNumber, 42);
    assert.equal(fetchCalls.length, 1);
  });

  it('rejects non-JSON Content-Type', async () => {
    const handler = createHandler();
    const res = await handler(
      new Request('https://relay.example.workers.dev/v1/report', {
        method: 'POST',
        headers: { 'Content-Type': 'text/plain' },
        body: JSON.stringify(makeValidPayload()),
      }),
      BASE_ENV
    );
    assert.equal(res.status, 415);
    assert.equal((await res.json()).code, 'invalid_payload');
  });

  it('rejects oversize body (>256 KB) even without trusting Content-Length', async () => {
    const handler = createHandler();

    // Case 1: streamed chunks exceeding MAX_BODY_BYTES without Content-Length header
    const chunk = new Uint8Array(65_536).fill(0x61); // 64 KB of 'a'
    const stream = new ReadableStream({
      start(controller) {
        for (let i = 0; i < 5; i += 1) {
          controller.enqueue(chunk); // 320 KB total
        }
        controller.close();
      },
    });
    const streamReq = new Request('https://relay.example.workers.dev/', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: stream,
      duplex: 'half',
    });
    const streamRes = await handler(streamReq, BASE_ENV);
    assert.equal(streamRes.status, 413);
    assert.equal((await streamRes.json()).code, 'invalid_payload');

    // Case 2: direct string > MAX_BODY_BYTES
    const bigBody = JSON.stringify({
      ...makeValidPayload(),
      extra: 'x'.repeat(MAX_BODY_BYTES),
    });
    const strRes = await handler(
      makeJsonRequest(null, { rawBody: bigBody }),
      BASE_ENV
    );
    assert.equal(strRes.status, 413);
    assert.equal((await strRes.json()).code, 'invalid_payload');
  });

  it('rejects malformed JSON and invalid schema with 400 invalid_payload', async () => {
    const handler = createHandler();

    const malformed = await handler(
      makeJsonRequest(null, { rawBody: '{not valid json' }),
      BASE_ENV
    );
    assert.equal(malformed.status, 400);
    assert.equal((await malformed.json()).code, 'invalid_payload');

    const badSchema = await handler(
      makeJsonRequest(makeValidPayload({ schemaVersion: 99 })),
      BASE_ENV
    );
    assert.equal(badSchema.status, 400);
    assert.equal((await badSchema.json()).code, 'invalid_payload');
  });

  it('returns 500 misconfigured when auth config or GITHUB_REPO is missing or partial', async () => {
    const handler = createHandler();

    const noToken = await handler(makeJsonRequest(makeValidPayload()), {
      GITHUB_REPO: 'Korraphol/Packing-Cam',
    });
    assert.equal(noToken.status, 500);
    assert.deepEqual(await noToken.json(), {
      error: 'Relay is not configured',
      code: 'misconfigured',
    });

    const partialApp = await handler(makeJsonRequest(makeValidPayload()), {
      GITHUB_REPO: 'Korraphol/Packing-Cam',
      GITHUB_APP_ID: '12345',
      GITHUB_APP_INSTALLATION_ID: '67890',
    });
    assert.equal(partialApp.status, 500);
    assert.equal((await partialApp.json()).code, 'misconfigured');

    const badRepo = await handler(makeJsonRequest(makeValidPayload()), {
      GITHUB_REPO: 'invalid-repo',
      GITHUB_TOKEN: 'ghp_test',
    });
    assert.equal(badRepo.status, 500);
    assert.equal((await badRepo.json()).code, 'misconfigured');
  });

  it('enforces in-memory sliding-window rate limiting with 429 and Retry-After', async () => {
    let clock = 1_700_000_000_000;
    const handler = createHandler({
      now: () => clock,
      fetchImpl: async () =>
        jsonFetchResponse(
          { number: 7, html_url: 'https://github.com/Korraphol/Packing-Cam/issues/7' },
          201
        ),
    });
    const env = { ...BASE_ENV, RATE_LIMIT_MAX: '2', RATE_LIMIT_WINDOW_SEC: '60' };

    const r1 = await handler(makeJsonRequest(makeValidPayload({ reportId: 'rl-1' })), env);
    assert.equal(r1.status, 201);

    clock += 5_000;
    const r2 = await handler(makeJsonRequest(makeValidPayload({ reportId: 'rl-2' })), env);
    assert.equal(r2.status, 201);

    clock += 5_000;
    const r3 = await handler(makeJsonRequest(makeValidPayload({ reportId: 'rl-3' })), env);
    assert.equal(r3.status, 429);
    const retryAfter = Number(r3.headers.get('Retry-After'));
    assert.ok(retryAfter >= 45 && retryAfter <= 55, `unexpected Retry-After: ${retryAfter}`);
    assert.equal((await r3.json()).code, 'rate_limited');

    // Different IP is still allowed
    const rOtherIp = await handler(
      makeJsonRequest(makeValidPayload({ reportId: 'rl-4' }), {
        headers: { 'CF-Connecting-IP': '198.51.100.22' },
      }),
      env
    );
    assert.equal(rOtherIp.status, 201);

    // After window slides past r1, original IP is allowed again
    clock += 55_000;
    const rAfterWindow = await handler(
      makeJsonRequest(makeValidPayload({ reportId: 'rl-5' })),
      env
    );
    assert.equal(rAfterWindow.status, 201);
  });

  it('groups IPv6 clients by /64 prefix for rate limiting', async () => {
    const handler = createHandler({
      fetchImpl: async () =>
        jsonFetchResponse(
          { number: 12, html_url: 'https://github.com/Korraphol/Packing-Cam/issues/12' },
          201
        ),
    });
    const env = { ...BASE_ENV, RATE_LIMIT_MAX: '2', RATE_LIMIT_WINDOW_SEC: '600' };

    const r1 = await handler(
      makeJsonRequest(makeValidPayload({ reportId: 'v6-1' }), {
        headers: { 'CF-Connecting-IP': '2001:db8:abcd:0001::1' },
      }),
      env
    );
    assert.equal(r1.status, 201);

    const r2 = await handler(
      makeJsonRequest(makeValidPayload({ reportId: 'v6-2' }), {
        headers: { 'CF-Connecting-IP': '2001:0db8:abcd:1:aaaa:bbbb:cccc:dddd' },
      }),
      env
    );
    assert.equal(r2.status, 201);

    // Third IP within the same /64 is rate limited
    const r3 = await handler(
      makeJsonRequest(makeValidPayload({ reportId: 'v6-3' }), {
        headers: { 'CF-Connecting-IP': '2001:db8:abcd:1::9999' },
      }),
      env
    );
    assert.equal(r3.status, 429);

    // Different /64 prefix is allowed
    const r4 = await handler(
      makeJsonRequest(makeValidPayload({ reportId: 'v6-4' }), {
        headers: { 'CF-Connecting-IP': '2001:db8:abcd:2::1' },
      }),
      env
    );
    assert.equal(r4.status, 201);
  });

  it('uses Cloudflare RATE_LIMITER binding with normalized IPv6 /64 key and Retry-After 60', async () => {
    const keysSeen = [];
    const handler = createHandler({
      fetchImpl: async () =>
        jsonFetchResponse(
          { number: 9, html_url: 'https://github.com/Korraphol/Packing-Cam/issues/9' },
          201
        ),
    });

    const envLimited = {
      ...BASE_ENV,
      RATE_LIMITER: {
        async limit({ key }) {
          keysSeen.push(key);
          return { success: false };
        },
      },
    };
    const res = await handler(
      makeJsonRequest(makeValidPayload(), {
        headers: { 'CF-Connecting-IP': '2001:db8:1:2::42' },
      }),
      envLimited
    );
    assert.equal(res.status, 429);
    assert.equal((await res.json()).code, 'rate_limited');
    assert.equal(res.headers.get('Retry-After'), '60');
    assert.deepEqual(keysSeen, ['2001:db8:1:2::/64']);

    // Respects explicit RATE_LIMITER_WINDOW_SEC override
    const resCustom = await handler(makeJsonRequest(makeValidPayload()), {
      ...envLimited,
      RATE_LIMITER_WINDOW_SEC: '90',
    });
    assert.equal(resCustom.status, 429);
    assert.equal(resCustom.headers.get('Retry-After'), '90');
  });

  it('enforces global daily cap (in-memory and RELAY_STATE KV)', async () => {
    const fixedNow = Date.UTC(2026, 11, 5, 12, 0, 0);
    let issueSeq = 100;
    const handler = createHandler({
      now: () => fixedNow,
      fetchImpl: async () => {
        issueSeq += 1;
        return jsonFetchResponse(
          {
            number: issueSeq,
            html_url: `https://github.com/Korraphol/Packing-Cam/issues/${issueSeq}`,
          },
          201
        );
      },
    });

    const envMem = { ...BASE_ENV, DAILY_REPORT_LIMIT: '2', RATE_LIMIT_MAX: '50' };
    const m1 = await handler(
      makeJsonRequest(makeValidPayload({ reportId: 'cap-1' }), {
        headers: { 'CF-Connecting-IP': '198.51.100.1' },
      }),
      envMem
    );
    assert.equal(m1.status, 201);

    const m2 = await handler(
      makeJsonRequest(makeValidPayload({ reportId: 'cap-2' }), {
        headers: { 'CF-Connecting-IP': '198.51.100.2' },
      }),
      envMem
    );
    assert.equal(m2.status, 201);

    // Different IP still blocked by global daily cap
    const m3 = await handler(
      makeJsonRequest(makeValidPayload({ reportId: 'cap-3' }), {
        headers: { 'CF-Connecting-IP': '198.51.100.3' },
      }),
      envMem
    );
    assert.equal(m3.status, 429);
    assert.equal((await m3.json()).code, 'rate_limited');
    assert.equal(m3.headers.get('Retry-After'), String(12 * 3600));

    // Shared RELAY_STATE KV enforces cap across separate handler instances
    const sharedKv = createMockKv();
    const makeIsolatedHandler = () =>
      createHandler({
        now: () => fixedNow,
        fetchImpl: async () =>
          jsonFetchResponse(
            { number: 300, html_url: 'https://github.com/Korraphol/Packing-Cam/issues/300' },
            201
          ),
      });
    const envKv = {
      ...BASE_ENV,
      DAILY_REPORT_LIMIT: '1',
      RATE_LIMIT_MAX: '50',
      RELAY_STATE: sharedKv,
    };

    const k1 = await makeIsolatedHandler()(
      makeJsonRequest(makeValidPayload({ reportId: 'kv-cap-1' })),
      envKv
    );
    assert.equal(k1.status, 201);
    assert.equal(sharedKv.store.get('daily-count:2026-12-05'), '1');

    const k2 = await makeIsolatedHandler()(
      makeJsonRequest(makeValidPayload({ reportId: 'kv-cap-2' })),
      envKv
    );
    assert.equal(k2.status, 429);
  });
});

describe('GitHub Issue submission flow', () => {
  it('neutralizes markdown, prepends unauthenticated banner, and clamps body to MAX_BODY_CHARS', async () => {
    const calls = [];
    const handler = createHandler({
      fetchImpl: async (url, init) => {
        calls.push({ url, method: init.method, headers: init.headers, body: JSON.parse(init.body) });
        if (url.endsWith('/issues')) {
          return jsonFetchResponse(
            { number: 123, html_url: 'https://github.com/Korraphol/Packing-Cam/issues/123' },
            201
          );
        }
        return jsonFetchResponse({ id: 555 }, 201);
      },
    });

    const payload = makeValidPayload({
      kind: 'panic',
      title: 'Crash @admin on #42 [link](https://evil.example/t)',
      body: 'See @security and Korraphol/Packing-Cam#77 or https://phish.example/a',
      labels: ['bug', 'crash', 'unauthorized-admin-label'],
      comments: ['Comment ping @bob #10 http://bad.example/log'],
    });
    const res = await handler(
      makeJsonRequest(payload, { url: 'https://relay.example.workers.dev/' }),
      BASE_ENV
    );
    assert.equal(res.status, 201);
    assert.deepEqual(await res.json(), {
      issueNumber: 123,
      issueUrl: 'https://github.com/Korraphol/Packing-Cam/issues/123',
      warning: null,
    });

    assert.equal(calls.length, 2);
    assert.equal(calls[0].url, 'https://api.github.com/repos/Korraphol/Packing-Cam/issues');
    assert.equal(calls[0].headers.Authorization, `Bearer ${BASE_ENV.GITHUB_TOKEN}`);
    assert.equal(calls[0].headers['X-GitHub-Api-Version'], '2022-11-28');
    assert.equal(calls[0].headers['User-Agent'], 'Packing-Cam-Issue-Relay/1.0');
    assert.deepEqual(calls[0].body.labels, ['bug', 'crash', 'packing-cam-report']);

    // Title neutralized
    assert.equal(calls[0].body.title.includes('@admin'), false);
    assert.equal(calls[0].body.title.includes('#42'), false);
    assert.equal(/https?:\/\//i.test(calls[0].body.title), false);
    assert.ok(calls[0].body.title.includes('@\u200Badmin'));
    assert.ok(calls[0].body.title.includes('#\u200B42'));

    // Body has banner + neutralized content
    assert.ok(calls[0].body.body.startsWith(UNAUTHENTICATED_BANNER));
    assert.equal(calls[0].body.body.includes('@security'), false);
    assert.equal(calls[0].body.body.includes('#77'), false);
    assert.equal(/https?:\/\//i.test(calls[0].body.body), false);
    assert.ok(calls[0].body.body.includes('@\u200Bsecurity'));
    assert.ok(calls[0].body.body.includes('Korraphol/Packing-Cam#\u200B77'));

    // Comment neutralized
    assert.equal(calls[1].url, 'https://api.github.com/repos/Korraphol/Packing-Cam/issues/123/comments');
    assert.equal(calls[1].body.body.includes('@bob'), false);
    assert.equal(calls[1].body.body.includes('#10'), false);
    assert.equal(/https?:\/\//i.test(calls[1].body.body), false);

    // Body at MAX_BODY_CHARS is safely clamped after banner + neutralization
    const maxBodyRes = await handler(
      makeJsonRequest(
        makeValidPayload({
          reportId: 'rep-clamp-test',
          body: 'a'.repeat(MAX_BODY_CHARS),
        })
      ),
      BASE_ENV
    );
    assert.equal(maxBodyRes.status, 201);
    const clampedBody = calls[2].body.body;
    assert.equal(clampedBody.length, MAX_BODY_CHARS);
    assert.ok(clampedBody.startsWith(UNAUTHENTICATED_BANNER));
  });

  it('authenticates via GitHub App RS256 JWT, caches installation token, and refreshes before expiry', async () => {
    const { publicKey, privateKey } = generateTestRsaKeyPair();
    let clock = 1_765_000_000_000;
    let tokenCounter = 0;
    const seenRequests = [];

    const handler = createHandler({
      now: () => clock,
      fetchImpl: async (url, init) => {
        seenRequests.push({ url, init });
        if (url.endsWith('/app/installations/987654/access_tokens')) {
          tokenCounter += 1;
          const expiresAt = new Date(clock + 3_600_000).toISOString();
          return jsonFetchResponse(
            { token: `ghs_app_token_${tokenCounter}`, expires_at: expiresAt },
            201
          );
        }
        return jsonFetchResponse(
          { number: 200 + tokenCounter, html_url: `https://github.com/Korraphol/Packing-Cam/issues/${200 + tokenCounter}` },
          201
        );
      },
    });

    const appEnv = {
      GITHUB_REPO: 'Korraphol/Packing-Cam',
      GITHUB_APP_ID: '112233',
      GITHUB_APP_INSTALLATION_ID: '987654',
      // Test escaped \\n newlines as often stored in wrangler secrets
      GITHUB_APP_PRIVATE_KEY: privateKey.replace(/\n/g, '\\n'),
      RATE_LIMIT_MAX: '20',
    };

    // First report exchanges JWT for installation token
    const r1 = await handler(makeJsonRequest(makeValidPayload({ reportId: 'app-1' })), appEnv);
    assert.equal(r1.status, 201);
    assert.equal(tokenCounter, 1);
    assert.equal(seenRequests.length, 2);

    const tokenCall = seenRequests[0];
    assert.equal(tokenCall.url, 'https://api.github.com/app/installations/987654/access_tokens');
    const authHeader = tokenCall.init.headers.Authorization;
    assert.ok(authHeader.startsWith('Bearer '));
    const jwt = authHeader.slice('Bearer '.length);
    const jwtParts = jwt.split('.');
    assert.equal(jwtParts.length, 3);
    assert.deepEqual(decodeBase64UrlJson(jwtParts[0]), { alg: 'RS256', typ: 'JWT' });
    const jwtPayload = decodeBase64UrlJson(jwtParts[1]);
    assert.equal(jwtPayload.iss, '112233');
    assert.ok(jwtPayload.exp > jwtPayload.iat);

    // Verify RS256 signature with the corresponding public key
    const verifier = crypto.createVerify('RSA-SHA256');
    verifier.update(`${jwtParts[0]}.${jwtParts[1]}`);
    const sigBytes = Buffer.from(
      jwtParts[2].replace(/-/g, '+').replace(/_/g, '/'),
      'base64'
    );
    assert.equal(verifier.verify(publicKey, sigBytes), true);

    // Issue API call used the exchanged ghs_ installation token
    assert.equal(seenRequests[1].init.headers.Authorization, 'Bearer ghs_app_token_1');

    // Second report within validity window reuses cached token (no extra /access_tokens call)
    clock += 10 * 60_000;
    const r2 = await handler(makeJsonRequest(makeValidPayload({ reportId: 'app-2' })), appEnv);
    assert.equal(r2.status, 201);
    assert.equal(tokenCounter, 1);
    assert.equal(seenRequests.length, 3);
    assert.equal(seenRequests[2].init.headers.Authorization, 'Bearer ghs_app_token_1');

    // Within refresh margin (59m30s elapsed on 60m token -> 30s left < 60s margin), refreshes token
    clock += 49 * 60_000 + 30_000;
    const r3 = await handler(makeJsonRequest(makeValidPayload({ reportId: 'app-3' })), appEnv);
    assert.equal(r3.status, 201);
    assert.equal(tokenCounter, 2);
    assert.equal(seenRequests.length, 5);
    assert.equal(seenRequests[4].init.headers.Authorization, 'Bearer ghs_app_token_2');

    // Invalid PEM returns 500 misconfigured without leaking PEM text
    const badPemRes = await handler(
      makeJsonRequest(makeValidPayload({ reportId: 'app-bad-pem' })),
      { ...appEnv, GITHUB_APP_PRIVATE_KEY: 'invalid-pem-secret-material' }
    );
    assert.equal(badPemRes.status, 500);
    const badPemText = await badPemRes.text();
    assert.equal(JSON.parse(badPemText).code, 'misconfigured');
    assert.equal(badPemText.includes('invalid-pem-secret-material'), false);

    // Failed GitHub App token exchange returns sanitized 502 upstream_error
    const failExchangeHandler = createHandler({
      fetchImpl: async () => jsonFetchResponse({ message: 'App revoked' }, 401),
    });
    const failExchangeRes = await failExchangeHandler(
      makeJsonRequest(makeValidPayload({ reportId: 'app-fail-exchange' })),
      appEnv
    );
    assert.equal(failExchangeRes.status, 502);
    assert.equal((await failExchangeRes.json()).code, 'upstream_error');
  });

  it('retries once without labels on 422 or label/permission 403, but NOT on 403 rate-limit/abuse/bad-token', async () => {
    // 1. Retries on 422 and on label/permission 403
    for (const [firstStatus, body] of [
      [422, { message: 'Validation Failed' }],
      [403, { message: 'Label error' }],
      [403, { message: 'Resource not accessible by integration' }],
    ]) {
      const bodies = [];
      let attempt = 0;
      const handler = createHandler({
        fetchImpl: async (_url, init) => {
          attempt += 1;
          bodies.push(JSON.parse(init.body));
          if (attempt === 1) {
            return jsonFetchResponse(body, firstStatus);
          }
          return jsonFetchResponse(
            { number: 88, html_url: 'https://github.com/Korraphol/Packing-Cam/issues/88' },
            201
          );
        },
      });

      const res = await handler(makeJsonRequest(makeValidPayload()), BASE_ENV);
      assert.equal(res.status, 201);
      const json = await res.json();
      assert.equal(json.issueNumber, 88);
      assert.equal(attempt, 2);
      assert.ok(Array.isArray(bodies[0].labels));
      assert.equal('labels' in bodies[1], false);
    }

    // 2. Does NOT retry on 403 rate limit, secondary rate limit, abuse, or bad token
    const noRetryCases = [
      { body: { message: 'API rate limit exceeded' }, headers: { 'x-ratelimit-remaining': '0' } },
      { body: { message: 'You have exceeded a secondary rate limit' }, headers: { 'Retry-After': '60' } },
      { body: { message: 'Abuse detection mechanism triggered' }, headers: {} },
      { body: { message: 'Bad credentials' }, headers: {} },
      { body: { message: 'Forbidden' }, headers: {} },
    ];

    for (const testCase of noRetryCases) {
      let attempt = 0;
      const handler = createHandler({
        fetchImpl: async () => {
          attempt += 1;
          return jsonFetchResponse(testCase.body, 403, testCase.headers);
        },
      });
      const res = await handler(makeJsonRequest(makeValidPayload()), BASE_ENV);
      assert.equal(res.status, 502);
      assert.equal((await res.json()).code, 'upstream_error');
      assert.equal(attempt, 1, `Should not retry for ${JSON.stringify(testCase)}`);
    }
  });

  it('deduplicates repeated reportId submissions (200 deduplicated without creating duplicate issue)', async () => {
    let githubCreateCount = 0;
    const sharedKv = createMockKv();

    const makeTestHandler = () =>
      createHandler({
        fetchImpl: async (url) => {
          if (url.endsWith('/issues')) {
            githubCreateCount += 1;
            return jsonFetchResponse(
              {
                number: 700 + githubCreateCount,
                html_url: `https://github.com/Korraphol/Packing-Cam/issues/${700 + githubCreateCount}`,
              },
              201
            );
          }
          return jsonFetchResponse({ id: 1 }, 201);
        },
      });

    const env = { ...BASE_ENV, DAILY_REPORT_LIMIT: '1', RELAY_STATE: sharedKv };
    const handler1 = makeTestHandler();

    // First submission creates the issue (201)
    const firstRes = await handler1(
      makeJsonRequest(makeValidPayload({ reportId: 'idem-abc-123' })),
      env
    );
    assert.equal(firstRes.status, 201);
    assert.equal((await firstRes.json()).issueNumber, 701);
    assert.equal(githubCreateCount, 1);

    // Retry on same isolate returns 200 deduplicated even though DAILY_REPORT_LIMIT=1 is now full
    const secondRes = await handler1(
      makeJsonRequest(makeValidPayload({ reportId: 'idem-abc-123' })),
      env
    );
    assert.equal(secondRes.status, 200);
    assert.deepEqual(await secondRes.json(), {
      ok: true,
      issueNumber: 701,
      issueUrl: 'https://github.com/Korraphol/Packing-Cam/issues/701',
      deduplicated: true,
    });
    assert.equal(githubCreateCount, 1);

    // Retry hitting a fresh isolate reads from RELAY_STATE KV and also deduplicates
    const handler2 = makeTestHandler();
    const thirdRes = await handler2(
      makeJsonRequest(makeValidPayload({ reportId: 'idem-abc-123' })),
      env
    );
    assert.equal(thirdRes.status, 200);
    assert.deepEqual(await thirdRes.json(), {
      ok: true,
      issueNumber: 701,
      issueUrl: 'https://github.com/Korraphol/Packing-Cam/issues/701',
      deduplicated: true,
    });
    assert.equal(githubCreateCount, 1);

    // Failed upstream 502 is NOT cached so retry proceeds normally
    let failOnce = true;
    const handlerFail = createHandler({
      fetchImpl: async () => {
        if (failOnce) {
          failOnce = false;
          return jsonFetchResponse({ message: 'Internal error' }, 500);
        }
        return jsonFetchResponse(
          { number: 702, html_url: 'https://github.com/Korraphol/Packing-Cam/issues/702' },
          201
        );
      },
    });
    const failedRes = await handlerFail(
      makeJsonRequest(makeValidPayload({ reportId: 'idem-retry-after-502' })),
      BASE_ENV
    );
    assert.equal(failedRes.status, 502);
    const recoveredRes = await handlerFail(
      makeJsonRequest(makeValidPayload({ reportId: 'idem-retry-after-502' })),
      BASE_ENV
    );
    assert.equal(recoveredRes.status, 201);
    assert.equal((await recoveredRes.json()).issueNumber, 702);

    // Empty or null reportId is never deduplicated across separate submissions
    let emptyIdCount = 0;
    const handlerEmptyId = createHandler({
      fetchImpl: async () => {
        emptyIdCount += 1;
        return jsonFetchResponse(
          {
            number: 800 + emptyIdCount,
            html_url: `https://github.com/Korraphol/Packing-Cam/issues/${800 + emptyIdCount}`,
          },
          201
        );
      },
    });
    const e1 = await handlerEmptyId(makeJsonRequest(makeValidPayload({ reportId: '' })), BASE_ENV);
    const e2 = await handlerEmptyId(makeJsonRequest(makeValidPayload({ reportId: null })), BASE_ENV);
    assert.equal(e1.status, 201);
    assert.equal(e2.status, 201);
    assert.equal((await e1.json()).issueNumber, 801);
    assert.equal((await e2.json()).issueNumber, 802);
  });

  it('returns 201 with warning when a follow-up comment fails', async () => {
    let commentCalls = 0;
    const handler = createHandler({
      fetchImpl: async (url) => {
        if (url.endsWith('/issues')) {
          return jsonFetchResponse(
            { number: 55, html_url: 'https://github.com/Korraphol/Packing-Cam/issues/55' },
            201
          );
        }
        commentCalls += 1;
        if (commentCalls === 1) {
          return jsonFetchResponse({ id: 1 }, 201);
        }
        return jsonFetchResponse({ message: 'Server error' }, 500);
      },
    });

    const res = await handler(
      makeJsonRequest(makeValidPayload({ comments: ['chunk 1', 'chunk 2'] })),
      BASE_ENV
    );
    assert.equal(res.status, 201);
    const data = await res.json();
    assert.equal(data.issueNumber, 55);
    assert.equal(data.issueUrl, 'https://github.com/Korraphol/Packing-Cam/issues/55');
    assert.equal(typeof data.warning, 'string');
    assert.ok(data.warning.includes('1 of 2'));
    assert.equal(data.warning.includes(BASE_ENV.GITHUB_TOKEN), false);
  });

  it('returns sanitized 502 on upstream 500, network throw, or invalid 201 payload without leaking token', async () => {
    // Upstream 500 reflecting token in upstream error text
    const handler500 = createHandler({
      fetchImpl: async () =>
        jsonFetchResponse(
          { message: `Failure with ${BASE_ENV.GITHUB_TOKEN}` },
          500
        ),
    });
    const res500 = await handler500(makeJsonRequest(makeValidPayload()), BASE_ENV);
    assert.equal(res500.status, 502);
    const text500 = await res500.text();
    assert.equal(JSON.parse(text500).code, 'upstream_error');
    assert.equal(text500.includes(BASE_ENV.GITHUB_TOKEN), false);

    // Network throw
    const handlerThrow = createHandler({
      fetchImpl: async () => {
        throw new Error(`network fail ${BASE_ENV.GITHUB_TOKEN}`);
      },
    });
    const resThrow = await handlerThrow(makeJsonRequest(makeValidPayload()), BASE_ENV);
    assert.equal(resThrow.status, 502);
    const textThrow = await resThrow.text();
    assert.equal(JSON.parse(textThrow).code, 'upstream_error');
    assert.equal(textThrow.includes(BASE_ENV.GITHUB_TOKEN), false);

    // Invalid 201 payload (number: 0 or non-github URL)
    const handlerBad201 = createHandler({
      fetchImpl: async () =>
        jsonFetchResponse({ number: 0, html_url: 'https://evil.example/issues/0' }, 201),
    });
    const resBad201 = await handlerBad201(makeJsonRequest(makeValidPayload()), BASE_ENV);
    assert.equal(resBad201.status, 502);
    assert.equal((await resBad201.json()).code, 'upstream_error');
  });

  it('default export exposes fetch(request, env, ctx)', async () => {
    assert.equal(typeof workerDefault.fetch, 'function');
    const res = await workerDefault.fetch(
      new Request('https://relay.example.workers.dev/health', { method: 'GET' }),
      BASE_ENV,
      {}
    );
    assert.equal(res.status, 200);
    assert.deepEqual(await res.json(), { ok: true, service: SERVICE_NAME });
  });
});

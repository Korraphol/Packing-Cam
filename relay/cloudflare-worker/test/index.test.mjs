import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import workerDefault, {
  ALLOWED_LABELS,
  MAX_BODY_BYTES,
  SERVICE_NAME,
  createHandler,
  createInMemoryRateLimiter,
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

function jsonFetchResponse(body, status = 201) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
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

  it('returns 500 misconfigured when GITHUB_TOKEN or GITHUB_REPO is missing', async () => {
    const handler = createHandler();

    const noToken = await handler(makeJsonRequest(makeValidPayload()), {
      GITHUB_REPO: 'Korraphol/Packing-Cam',
    });
    assert.equal(noToken.status, 500);
    assert.deepEqual(await noToken.json(), {
      error: 'Relay is not configured',
      code: 'misconfigured',
    });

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

    const r1 = await handler(makeJsonRequest(makeValidPayload()), env);
    assert.equal(r1.status, 201);

    clock += 5_000;
    const r2 = await handler(makeJsonRequest(makeValidPayload()), env);
    assert.equal(r2.status, 201);

    clock += 5_000;
    const r3 = await handler(makeJsonRequest(makeValidPayload()), env);
    assert.equal(r3.status, 429);
    const retryAfter = Number(r3.headers.get('Retry-After'));
    assert.ok(retryAfter >= 45 && retryAfter <= 55, `unexpected Retry-After: ${retryAfter}`);
    assert.equal((await r3.json()).code, 'rate_limited');

    // Different IP is still allowed
    const rOtherIp = await handler(
      makeJsonRequest(makeValidPayload(), {
        headers: { 'CF-Connecting-IP': '198.51.100.22' },
      }),
      env
    );
    assert.equal(rOtherIp.status, 201);

    // After window slides past r1, original IP is allowed again
    clock += 55_000;
    const rAfterWindow = await handler(makeJsonRequest(makeValidPayload()), env);
    assert.equal(rAfterWindow.status, 201);
  });

  it('uses optional Cloudflare RATE_LIMITER binding when provided', async () => {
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
    const res = await handler(makeJsonRequest(makeValidPayload()), envLimited);
    assert.equal(res.status, 429);
    assert.equal((await res.json()).code, 'rate_limited');
    assert.equal(res.headers.get('Retry-After'), '600');
    assert.deepEqual(keysSeen, ['203.0.113.10']);
  });
});

describe('GitHub Issue submission flow', () => {
  it('submits issue + filtered labels + follow-up comments on POST / and POST /v1/report', async () => {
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
      labels: ['bug', 'crash', 'unauthorized-admin-label'],
      comments: ['Log chunk 1', 'Log chunk 2'],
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

    assert.equal(calls.length, 3);
    assert.equal(calls[0].url, 'https://api.github.com/repos/Korraphol/Packing-Cam/issues');
    assert.equal(calls[0].headers.Authorization, `Bearer ${BASE_ENV.GITHUB_TOKEN}`);
    assert.equal(calls[0].headers['X-GitHub-Api-Version'], '2022-11-28');
    assert.equal(calls[0].headers['User-Agent'], 'Packing-Cam-Issue-Relay/1.0');
    assert.deepEqual(calls[0].body.labels, ['bug', 'crash', 'packing-cam-report']);

    assert.equal(
      calls[1].url,
      'https://api.github.com/repos/Korraphol/Packing-Cam/issues/123/comments'
    );
    assert.deepEqual(calls[1].body, { body: 'Log chunk 1' });
    assert.deepEqual(calls[2].body, { body: 'Log chunk 2' });
  });

  it('retries once without labels when GitHub returns 422 or 403', async () => {
    for (const firstStatus of [422, 403]) {
      const bodies = [];
      let attempt = 0;
      const handler = createHandler({
        fetchImpl: async (_url, init) => {
          attempt += 1;
          bodies.push(JSON.parse(init.body));
          if (attempt === 1) {
            return jsonFetchResponse({ message: 'Label error' }, firstStatus);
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

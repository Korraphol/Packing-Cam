import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  checkRepoNotices,
  parseCargoLock,
  parseNoticesMarkdown,
  verifyNoticesSync,
} from './check-notices.mjs';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

function loadRepoFixture() {
  return {
    cargoLockText: fs.readFileSync(path.join(REPO_ROOT, 'src-tauri/Cargo.lock'), 'utf8'),
    cargoTomlText: fs.readFileSync(path.join(REPO_ROOT, 'src-tauri/Cargo.toml'), 'utf8'),
    packageJsonText: fs.readFileSync(path.join(REPO_ROOT, 'package.json'), 'utf8'),
    packageLockText: fs.readFileSync(path.join(REPO_ROOT, 'package-lock.json'), 'utf8'),
    noticesText: fs.readFileSync(path.join(REPO_ROOT, 'THIRD_PARTY_NOTICES.md'), 'utf8'),
  };
}

test('THIRD_PARTY_NOTICES.md matches Cargo.lock, Cargo.toml, package.json, and package-lock.json', () => {
  const result = checkRepoNotices(REPO_ROOT);
  assert.equal(result.ok, true, result.errors.join('\n'));
  assert.ok(result.counts.cargoLockCrates > 300);
  assert.ok(result.counts.packageLockNpm >= 4);

  const parsed = parseNoticesMarkdown(
    fs.readFileSync(path.join(REPO_ROOT, 'THIRD_PARTY_NOTICES.md'), 'utf8'),
  );
  const crateKeys = new Set(parsed.rust.map((r) => `${r.name}@${r.version}`));
  for (const required of [
    'ed25519-dalek@3.0.0',
    'curve25519-dalek@5.1.0',
    'signature@3.0.0',
    'subtle@2.6.1',
    'fiat-crypto@0.3.0',
    'pin-project-lite@0.2.19',
    'jpeg-encoder@0.6.1',
  ]) {
    assert.equal(crateKeys.has(required), true, `Expected ${required} in THIRD_PARTY_NOTICES.md`);
  }
});

test('verifyNoticesSync rejects missing crate, stale version, missing npm package, and missing legal notices', () => {
  const fixture = loadRepoFixture();
  assert.ok(parseCargoLock(fixture.cargoLockText).length > 300);

  const missingCrate = verifyNoticesSync({
    ...fixture,
    noticesText: fixture.noticesText.replace('| ed25519-dalek | 3.0.0 | BSD-3-Clause |', '| removed | 0.0.0 | MIT |'),
  });
  assert.equal(missingCrate.ok, false);
  assert.ok(missingCrate.errors.some((e) => e.includes('ed25519-dalek@3.0.0')));

  const staleCrate = verifyNoticesSync({
    ...fixture,
    noticesText: fixture.noticesText.replace('| pin-project-lite | 0.2.19 |', '| pin-project-lite | 0.2.18 |'),
  });
  assert.equal(staleCrate.ok, false);
  assert.ok(staleCrate.errors.some((e) => e.includes('pin-project-lite@0.2.18')));

  const missingNpm = verifyNoticesSync({
    ...fixture,
    noticesText: fixture.noticesText.replace('| react | 19.3.1 | MIT |', ''),
  });
  assert.equal(missingNpm.ok, false);
  assert.ok(missingNpm.errors.some((e) => e.includes('react@19.3.1')));

  const missingLegal = verifyNoticesSync({
    ...fixture,
    noticesText: fixture.noticesText
      .replace(/Written Offer/gi, 'Notice')
      .replace(/Independent JPEG Group/gi, 'JPEG'),
  });
  assert.equal(missingLegal.ok, false);
  assert.ok(missingLegal.errors.some((e) => e.includes('Written Offer')));
  assert.ok(missingLegal.errors.some((e) => e.includes('Independent JPEG Group')));
});

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  buildManifestPayload,
  collectConfiguredPublicKeys,
  derivePublicKeyHex,
  normalizePublicKeyHex,
  normalizeVersion,
  parsePrivateKey,
  parsePublicKeyHexList,
  signManifestBytes,
  verifyManifestBytes,
  verifyManifestBytesAny,
} from './release-signing-key.mjs';

const SCRIPT_PATH = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  'release-signing-key.mjs',
);

const RFC8032_VECTOR = {
  pkcs8B64: 'MC4CAQAwBQYDK2VwBCIEIJ1hsZ3v/VpguoRK9JLsLMREScVpezJpGXA7rAMcrn9g',
  pubHex: 'd75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a',
  version: '1.0.16',
  sums: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  Packing.Cam_1.0.16_x64-setup.exe\n',
  sig: '9088f806e88656433f97df725ededcc42c65082f42e7d825e936482023901ce220adf44295793b036dad89f1212ae9535a835c3f1bab1ae10816760fe6a0200b',
};

test('RFC 8032 cross-language vector derives exact pubkey, signs, and verifies', () => {
  const privateKey = parsePrivateKey(RFC8032_VECTOR.pkcs8B64);
  assert.equal(privateKey.asymmetricKeyType, 'ed25519');
  assert.equal(derivePublicKeyHex(privateKey), RFC8032_VECTOR.pubHex);

  const sumsBytes = Buffer.from(RFC8032_VECTOR.sums, 'utf8');
  const payload = buildManifestPayload(RFC8032_VECTOR.version, sumsBytes);
  assert.equal(
    payload.toString('utf8'),
    `packing-cam-release-v1\nversion=1.0.16\n${RFC8032_VECTOR.sums}`,
  );

  const actualSig = signManifestBytes(RFC8032_VECTOR.version, sumsBytes, privateKey);
  assert.equal(actualSig, RFC8032_VECTOR.sig);
  assert.equal(
    verifyManifestBytes(RFC8032_VECTOR.version, sumsBytes, RFC8032_VECTOR.sig, RFC8032_VECTOR.pubHex),
    true,
  );
});

test('verifyManifestBytes rejects tampered sums, wrong version, wrong pubkey, and invalid sig format', () => {
  const sumsBytes = Buffer.from(RFC8032_VECTOR.sums, 'utf8');

  const tamperedSums = Buffer.from(RFC8032_VECTOR.sums.replace('aaaa', 'aaab'), 'utf8');
  assert.equal(
    verifyManifestBytes(RFC8032_VECTOR.version, tamperedSums, RFC8032_VECTOR.sig, RFC8032_VECTOR.pubHex),
    false,
  );

  assert.equal(
    verifyManifestBytes('1.0.17', sumsBytes, RFC8032_VECTOR.sig, RFC8032_VECTOR.pubHex),
    false,
  );

  const wrongPub = '0'.repeat(64);
  assert.equal(
    verifyManifestBytes(RFC8032_VECTOR.version, sumsBytes, RFC8032_VECTOR.sig, wrongPub),
    false,
  );

  assert.equal(
    verifyManifestBytes(RFC8032_VECTOR.version, sumsBytes, 'not-a-valid-hex-signature', RFC8032_VECTOR.pubHex),
    false,
  );
  assert.equal(
    verifyManifestBytes(RFC8032_VECTOR.version, sumsBytes, RFC8032_VECTOR.sig.slice(0, 126), RFC8032_VECTOR.pubHex),
    false,
  );
  assert.equal(
    verifyManifestBytes(RFC8032_VECTOR.version, sumsBytes, `${RFC8032_VECTOR.sig}00`, RFC8032_VECTOR.pubHex),
    false,
  );
});

test('normalizePublicKeyHex and normalizeVersion validate and normalize inputs', () => {
  const spacedUpper = RFC8032_VECTOR.pubHex
    .toUpperCase()
    .match(/.{2}/g)
    .join(':');
  assert.equal(normalizePublicKeyHex(`  ${spacedUpper} \n`), RFC8032_VECTOR.pubHex);

  assert.throws(() => normalizePublicKeyHex('abcd'));
  assert.throws(() => normalizePublicKeyHex('g'.repeat(64)));

  assert.equal(normalizeVersion('1.0.16'), '1.0.16');
  assert.equal(normalizeVersion(' v1.0.16 '), '1.0.16');
  assert.throws(() => normalizeVersion('1.0'));
  assert.throws(() => normalizeVersion('1.0.16-beta.1'));
});

test('CLI round-trip: generate, refuse overwrite without --force, sign, verify, and reject mismatched pubkey', () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'packing-cam-signing-test-'));
  try {
    const genOut = execFileSync(
      process.execPath,
      [SCRIPT_PATH, 'generate', '--out-dir', tmpDir],
      { encoding: 'utf8' },
    );

    const keyPath = path.join(tmpDir, 'packing-cam-update-signing.key');
    const pubPath = path.join(tmpDir, 'packing-cam-update-signing.pub');
    assert.equal(fs.existsSync(keyPath), true);
    assert.equal(fs.existsSync(pubPath), true);

    const privateB64 = fs.readFileSync(keyPath, 'utf8').trim();
    const pubHex = fs.readFileSync(pubPath, 'utf8').trim();
    assert.match(pubHex, /^[0-9a-f]{64}$/);
    assert.equal(genOut.includes(pubHex), true);
    assert.equal(genOut.includes(keyPath), true);
    assert.equal(genOut.includes(pubPath), true);
    assert.equal(genOut.includes(privateB64), false);

    assert.throws(() => {
      execFileSync(process.execPath, [SCRIPT_PATH, 'generate', '--out-dir', tmpDir], {
        stdio: 'pipe',
      });
    });

    execFileSync(process.execPath, [SCRIPT_PATH, 'generate', '--out-dir', tmpDir, '--force'], {
      stdio: 'pipe',
    });
    const newPrivateB64 = fs.readFileSync(keyPath, 'utf8').trim();
    const newPubHex = fs.readFileSync(pubPath, 'utf8').trim();

    const sumsPath = path.join(tmpDir, 'SHA256SUMS.txt');
    const sigPath = path.join(tmpDir, 'SHA256SUMS.txt.sig');
    fs.writeFileSync(sumsPath, RFC8032_VECTOR.sums, 'utf8');

    assert.throws(() => {
      execFileSync(
        process.execPath,
        [SCRIPT_PATH, 'sign', '--file', sumsPath, '--out', sigPath, '--version', '1.0.16'],
        {
          env: {
            ...process.env,
            PACKING_CAM_UPDATE_SIGNING_KEY: newPrivateB64,
            PACKING_CAM_UPDATE_PUBLIC_KEY: '0'.repeat(64),
          },
          stdio: 'pipe',
        },
      );
    });

    execFileSync(
      process.execPath,
      [SCRIPT_PATH, 'sign', '--file', sumsPath, '--out', sigPath, '--version', '1.0.16'],
      {
        env: {
          ...process.env,
          PACKING_CAM_UPDATE_SIGNING_KEY: newPrivateB64,
          PACKING_CAM_UPDATE_PUBLIC_KEY: newPubHex,
        },
        stdio: 'pipe',
      },
    );

    const sigContent = fs.readFileSync(sigPath, 'utf8');
    assert.match(sigContent, /^[0-9a-f]{128}\n$/);

    execFileSync(
      process.execPath,
      [SCRIPT_PATH, 'verify', '--file', sumsPath, '--sig', sigPath, '--version', '1.0.16', '--pub', newPubHex],
      { stdio: 'pipe' },
    );

    execFileSync(
      process.execPath,
      [SCRIPT_PATH, 'verify', '--file', sumsPath, '--sig', sigPath, '--version', '1.0.16'],
      {
        env: {
          ...process.env,
          PACKING_CAM_UPDATE_PUBLIC_KEY: newPubHex.toUpperCase(),
        },
        stdio: 'pipe',
      },
    );

  assert.throws(() => {
      execFileSync(
        process.execPath,
        [SCRIPT_PATH, 'verify', '--file', sumsPath, '--sig', sigPath, '--version', '1.0.17', '--pub', newPubHex],
        { stdio: 'pipe' },
      );
    });
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test('multi-key parsing and verification accept primary or backup key and reject untrusted keys', () => {
  const backupPubHex = '3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c';
  const untrustedPubHex = 'fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025';
  const sumsBytes = Buffer.from(RFC8032_VECTOR.sums, 'utf8');

  assert.deepEqual(
    parsePublicKeyHexList(` ${RFC8032_VECTOR.pubHex.toUpperCase()} , ; ${backupPubHex} ; ${RFC8032_VECTOR.pubHex} `),
    [RFC8032_VECTOR.pubHex, backupPubHex],
  );
  assert.throws(() => parsePublicKeyHexList(' , ; '));
  assert.throws(() => parsePublicKeyHexList(`${RFC8032_VECTOR.pubHex}, bad`));

  assert.deepEqual(
    collectConfiguredPublicKeys(RFC8032_VECTOR.pubHex, backupPubHex),
    [RFC8032_VECTOR.pubHex, backupPubHex],
  );
  assert.deepEqual(
    collectConfiguredPublicKeys(RFC8032_VECTOR.pubHex, RFC8032_VECTOR.pubHex),
    [RFC8032_VECTOR.pubHex],
  );

  assert.equal(
    verifyManifestBytesAny(
      RFC8032_VECTOR.version,
      sumsBytes,
      RFC8032_VECTOR.sig,
      `${backupPubHex},${RFC8032_VECTOR.pubHex}`,
    ),
    true,
  );
  assert.equal(
    verifyManifestBytesAny(
      RFC8032_VECTOR.version,
      sumsBytes,
      RFC8032_VECTOR.sig,
      [backupPubHex, untrustedPubHex],
    ),
    false,
  );
});

test('CLI sign and verify support PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY and comma-separated keys', () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'packing-cam-multikey-test-'));
  try {
    const primaryDir = path.join(tmpDir, 'primary');
    const backupDir = path.join(tmpDir, 'backup');
    execFileSync(process.execPath, [SCRIPT_PATH, 'generate', '--out-dir', primaryDir], { stdio: 'pipe' });
    execFileSync(process.execPath, [SCRIPT_PATH, 'generate', '--out-dir', backupDir], { stdio: 'pipe' });

    const primaryPub = fs.readFileSync(path.join(primaryDir, 'packing-cam-update-signing.pub'), 'utf8').trim();
    const backupKey = fs.readFileSync(path.join(backupDir, 'packing-cam-update-signing.key'), 'utf8').trim();
    const backupPub = fs.readFileSync(path.join(backupDir, 'packing-cam-update-signing.pub'), 'utf8').trim();

    const sumsPath = path.join(tmpDir, 'SHA256SUMS.txt');
    const sigPath = path.join(tmpDir, 'SHA256SUMS.txt.sig');
    fs.writeFileSync(sumsPath, RFC8032_VECTOR.sums, 'utf8');

    // Signing with the backup private key succeeds when backup pubkey is configured.
    execFileSync(
      process.execPath,
      [SCRIPT_PATH, 'sign', '--file', sumsPath, '--out', sigPath, '--version', '1.0.20'],
      {
        env: {
          ...process.env,
          PACKING_CAM_UPDATE_SIGNING_KEY: backupKey,
          PACKING_CAM_UPDATE_PUBLIC_KEY: primaryPub,
          PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY: backupPub,
        },
        stdio: 'pipe',
      },
    );

    // Verification succeeds via PACKING_CAM_UPDATE_PUBLIC_KEY + PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY.
    execFileSync(
      process.execPath,
      [SCRIPT_PATH, 'verify', '--file', sumsPath, '--sig', sigPath, '--version', '1.0.20'],
      {
        env: {
          ...process.env,
          PACKING_CAM_UPDATE_PUBLIC_KEY: primaryPub,
          PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY: backupPub,
        },
        stdio: 'pipe',
      },
    );

    // Verification succeeds via comma-separated --pub list.
    execFileSync(
      process.execPath,
      [
        SCRIPT_PATH,
        'verify',
        '--file',
        sumsPath,
        '--sig',
        sigPath,
        '--version',
        '1.0.20',
        '--pub',
        `${primaryPub};${backupPub}`,
      ],
      { stdio: 'pipe' },
    );

    // Verification fails when only unrelated primary key is trusted.
    assert.throws(() => {
      execFileSync(
        process.execPath,
        [SCRIPT_PATH, 'verify', '--file', sumsPath, '--sig', sigPath, '--version', '1.0.20'],
        {
          env: {
            ...process.env,
            PACKING_CAM_UPDATE_PUBLIC_KEY: primaryPub,
            PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY: '',
          },
          stdio: 'pipe',
        },
      );
    });
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

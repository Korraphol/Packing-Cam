#!/usr/bin/env node

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ED25519_SPKI_PREFIX = Buffer.from('302a300506032b6570032100', 'hex');
const ED25519_SPKI_LENGTH = 44;
const DEFAULT_KEY_FILENAME = 'packing-cam-update-signing.key';
const DEFAULT_PUB_FILENAME = 'packing-cam-update-signing.pub';

/**
 * Normalize an Ed25519 public key hex string (64 lowercase hex chars).
 * Strips whitespace and ':' separators before validating.
 */
export function normalizePublicKeyHex(raw) {
  if (typeof raw !== 'string') {
    throw new Error('Public key must be a string.');
  }
  const normalized = raw.replace(/[\s:]/g, '').toLowerCase();
  if (!/^[0-9a-f]{64}$/.test(normalized)) {
    throw new Error('PACKING_CAM_UPDATE_PUBLIC_KEY must be a 64-character hex Ed25519 public key.');
  }
  return normalized;
}

/**
 * Parse one or more comma/semicolon-separated Ed25519 public key hex strings
 * into a deduplicated array of 64-char lowercase hex strings.
 */
export function parsePublicKeyHexList(raw) {
  if (typeof raw !== 'string') {
    throw new Error('Public key list must be a string.');
  }
  const keys = [];
  for (const segment of raw.split(/[,;]/)) {
    const trimmed = segment.trim();
    if (!trimmed) {
      continue;
    }
    const normalized = normalizePublicKeyHex(trimmed);
    if (!keys.includes(normalized)) {
      keys.push(normalized);
    }
  }
  if (keys.length === 0) {
    throw new Error(
      'PACKING_CAM_UPDATE_PUBLIC_KEY must contain at least one 64-character hex Ed25519 public key.',
    );
  }
  return keys;
}

/**
 * Collect deduplicated public keys from primary and optional backup strings.
 */
export function collectConfiguredPublicKeys(primaryRaw, backupRaw) {
  const keys = [];
  for (const source of [primaryRaw, backupRaw]) {
    if (typeof source !== 'string' || source.trim().length === 0) {
      continue;
    }
    for (const key of parsePublicKeyHexList(source)) {
      if (!keys.includes(key)) {
        keys.push(key);
      }
    }
  }
  return keys;
}

/**
 * Normalize a semantic version string to `<major>.<minor>.<patch>` without leading 'v'.
 */
export function normalizeVersion(raw) {
  if (typeof raw !== 'string') {
    throw new Error('Version must be a string.');
  }
  const normalized = raw.trim().replace(/^v/i, '');
  if (!/^\d+\.\d+\.\d+$/.test(normalized)) {
    throw new Error(`Version must match <major>.<minor>.<patch> (got "${raw}").`);
  }
  return normalized;
}

/**
 * Build the canonical Ed25519 release manifest payload:
 *   "packing-cam-release-v1\nversion=<semver>\n" + rawSumsBytes
 */
export function buildManifestPayload(version, rawSumsBytes) {
  const semver = normalizeVersion(version);
  const sumsBuffer =
    typeof rawSumsBytes === 'string'
      ? Buffer.from(rawSumsBytes, 'utf8')
      : Buffer.isBuffer(rawSumsBytes)
        ? rawSumsBytes
        : rawSumsBytes instanceof Uint8Array
          ? Buffer.from(rawSumsBytes)
          : null;

  if (!sumsBuffer) {
    throw new Error('SHA256SUMS payload must be a Buffer, Uint8Array, or string.');
  }

  const header = Buffer.from(`packing-cam-release-v1\nversion=${semver}\n`, 'utf8');
  return Buffer.concat([header, sumsBuffer]);
}

/**
 * Parse an Ed25519 private key from PKCS#8 PEM or single-line PKCS#8 DER Base64.
 */
export function parsePrivateKey(raw) {
  if (typeof raw !== 'string' || !raw.trim()) {
    throw new Error('PACKING_CAM_UPDATE_SIGNING_KEY is empty or missing.');
  }
  const trimmed = raw.trim();
  let keyObject;

  if (trimmed.includes('-----BEGIN')) {
    keyObject = crypto.createPrivateKey({ key: trimmed, format: 'pem' });
  } else {
    const b64 = trimmed.replace(/\s+/g, '');
    const der = Buffer.from(b64, 'base64');
    if (der.length === 0) {
      throw new Error('PACKING_CAM_UPDATE_SIGNING_KEY is not valid Base64.');
    }
    keyObject = crypto.createPrivateKey({ key: der, format: 'der', type: 'pkcs8' });
  }

  if (keyObject.asymmetricKeyType !== 'ed25519') {
    throw new Error(`Expected Ed25519 private key, got ${keyObject.asymmetricKeyType ?? 'unknown'}.`);
  }
  return keyObject;
}

/**
 * Derive the 64-char lowercase hex public key from an Ed25519 private key.
 */
export function derivePublicKeyHex(privateKey) {
  const keyObj = typeof privateKey === 'string' ? parsePrivateKey(privateKey) : privateKey;
  if (!keyObj || keyObj.asymmetricKeyType !== 'ed25519') {
    throw new Error('Expected an Ed25519 KeyObject.');
  }
  const publicKeyObj = crypto.createPublicKey(keyObj);
  const spkiDer = publicKeyObj.export({ type: 'spki', format: 'der' });
  if (
    spkiDer.length !== ED25519_SPKI_LENGTH ||
    !spkiDer.subarray(0, ED25519_SPKI_PREFIX.length).equals(ED25519_SPKI_PREFIX)
  ) {
    throw new Error('Unexpected Ed25519 SPKI DER structure.');
  }
  return spkiDer.subarray(ED25519_SPKI_PREFIX.length).toString('hex');
}

/**
 * Sign canonical manifest bytes and return a 128-char lowercase hex signature.
 */
export function signManifestBytes(version, rawSumsBytes, privateKey) {
  const keyObj = typeof privateKey === 'string' ? parsePrivateKey(privateKey) : privateKey;
  if (!keyObj || keyObj.asymmetricKeyType !== 'ed25519') {
    throw new Error('Expected an Ed25519 KeyObject.');
  }
  const payload = buildManifestPayload(version, rawSumsBytes);
  return crypto.sign(null, payload, keyObj).toString('hex');
}

/**
 * Verify canonical manifest bytes against a 128-char hex signature and 64-char hex public key.
 */
export function verifyManifestBytes(version, rawSumsBytes, sigHex, publicKeyHex) {
  const normalizedPub = normalizePublicKeyHex(publicKeyHex);
  if (typeof sigHex !== 'string') {
    return false;
  }
  const normalizedSig = sigHex.trim().toLowerCase();
  if (!/^[0-9a-f]{128}$/.test(normalizedSig)) {
    return false;
  }

  const spkiDer = Buffer.concat([ED25519_SPKI_PREFIX, Buffer.from(normalizedPub, 'hex')]);
  const pubKeyObj = crypto.createPublicKey({ key: spkiDer, format: 'der', type: 'spki' });
  const payload = buildManifestPayload(version, rawSumsBytes);
  return crypto.verify(null, payload, pubKeyObj, Buffer.from(normalizedSig, 'hex'));
}

/**
 * Verify canonical manifest bytes against any Ed25519 public key in a list
 * (array of hex strings or comma/semicolon-separated hex string).
 */
export function verifyManifestBytesAny(version, rawSumsBytes, sigHex, publicKeyHexes) {
  const keys = Array.isArray(publicKeyHexes)
    ? publicKeyHexes.map((k) => normalizePublicKeyHex(k))
    : parsePublicKeyHexList(publicKeyHexes);
  return keys.some((keyHex) => verifyManifestBytes(version, rawSumsBytes, sigHex, keyHex));
}

function parseCliArgs(argv) {
  const [command, ...rest] = argv;
  if (!command || command === '--help' || command === '-h') {
    return { command: 'help', flags: {} };
  }

  const flags = {};
  for (let i = 0; i < rest.length; i += 1) {
    const token = rest[i];
    if (!token.startsWith('--')) {
      throw new Error(`Unexpected argument: ${token}`);
    }
    const eqIndex = token.indexOf('=');
    if (eqIndex !== -1) {
      const name = token.slice(2, eqIndex);
      const value = token.slice(eqIndex + 1);
      flags[name] = value;
      continue;
    }
    const name = token.slice(2);
    if (name === 'force' || name === 'help') {
      flags[name] = true;
      continue;
    }
    const next = rest[i + 1];
    if (next === undefined || next.startsWith('--')) {
      throw new Error(`Missing value for --${name}`);
    }
    flags[name] = next;
    i += 1;
  }

  return { command, flags };
}

function printUsage() {
  console.log(
    [
      'Usage:',
      '  node scripts/release-signing-key.mjs generate [--out-dir <dir>] [--force]',
      '  node scripts/release-signing-key.mjs sign --file <path> --out <sig-path> --version <semver>',
      '  node scripts/release-signing-key.mjs verify --file <path> --sig <sig-path> --version <semver> [--pub <hex>]',
    ].join('\n'),
  );
}

function runGenerate(flags) {
  const outDir = path.resolve(flags['out-dir'] ?? '.');
  const force = Boolean(flags.force);

  const { publicKey, privateKey } = crypto.generateKeyPairSync('ed25519');
  const spkiDer = publicKey.export({ type: 'spki', format: 'der' });
  if (
    spkiDer.length !== ED25519_SPKI_LENGTH ||
    !spkiDer.subarray(0, ED25519_SPKI_PREFIX.length).equals(ED25519_SPKI_PREFIX)
  ) {
    throw new Error('Generated Ed25519 public key has unexpected SPKI DER prefix.');
  }
  const pubHex = spkiDer.subarray(ED25519_SPKI_PREFIX.length).toString('hex');
  const pkcs8B64 = privateKey.export({ type: 'pkcs8', format: 'der' }).toString('base64');

  fs.mkdirSync(outDir, { recursive: true });
  const keyPath = path.join(outDir, DEFAULT_KEY_FILENAME);
  const pubPath = path.join(outDir, DEFAULT_PUB_FILENAME);

  if (!force) {
    if (fs.existsSync(keyPath)) {
      throw new Error(`Refusing to overwrite existing file without --force: ${keyPath}`);
    }
    if (fs.existsSync(pubPath)) {
      throw new Error(`Refusing to overwrite existing file without --force: ${pubPath}`);
    }
  }

  const writeFlag = force ? 'w' : 'wx';
  fs.writeFileSync(keyPath, `${pkcs8B64}\n`, { encoding: 'utf8', mode: 0o600, flag: writeFlag });
  fs.writeFileSync(pubPath, `${pubHex}\n`, { encoding: 'utf8', mode: 0o644, flag: writeFlag });

  console.log(`สร้างคู่กุญแจ Ed25519 สำหรับลงนามรีลีสเรียบร้อยแล้ว:`);
  console.log(`  Private key file: ${keyPath}`);
  console.log(`  Public key file : ${pubPath}`);
  console.log(`  Public key (hex): ${pubHex}`);
  console.log('');
  console.log('ขั้นตอนตั้งค่าบน GitHub:');
  console.log('  1. GitHub Environment "windows-signing" -> Secrets -> PACKING_CAM_UPDATE_SIGNING_KEY');
  console.log(`     นำเนื้อหาบรรทัดเดียวจากไฟล์ ${keyPath} ไปใส่ (ห้ามแชร์หรือคอมมิตไฟล์นี้เข้า repo)`);
  console.log('  2. GitHub Repository Settings -> Secrets and variables -> Actions -> Variables -> PACKING_CAM_UPDATE_PUBLIC_KEY');
  console.log(`     ใส่ค่า Public key (hex): ${pubHex}`);
}

function runSign(flags) {
  const filePath = flags.file;
  const outPath = flags.out;
  const version = flags.version;

  if (!filePath || !outPath || !version) {
    throw new Error('sign requires --file <path> --out <sig-path> --version <semver>.');
  }

  const privateKey = parsePrivateKey(process.env.PACKING_CAM_UPDATE_SIGNING_KEY ?? '');
  const derivedPubHex = derivePublicKeyHex(privateKey);

  const configuredKeys = collectConfiguredPublicKeys(
    process.env.PACKING_CAM_UPDATE_PUBLIC_KEY,
    process.env.PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY,
  );
  if (configuredKeys.length > 0 && !configuredKeys.includes(derivedPubHex)) {
    throw new Error(
      `Signing private key public key (${derivedPubHex}) does not match PACKING_CAM_UPDATE_PUBLIC_KEY / PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY (${configuredKeys.join(', ')}).`,
    );
  }

  const rawSumsBytes = fs.readFileSync(filePath);
  const sigHex = signManifestBytes(version, rawSumsBytes, privateKey);

  fs.mkdirSync(path.dirname(path.resolve(outPath)), { recursive: true });
  fs.writeFileSync(outPath, `${sigHex}\n`, 'utf8');

  const rereadSums = fs.readFileSync(filePath);
  const rereadSig = fs.readFileSync(outPath, 'utf8');
  if (!verifyManifestBytes(version, rereadSums, rereadSig, derivedPubHex)) {
    throw new Error('Self-verification failed after writing signature file.');
  }

  console.log(`Signed ${filePath} -> ${outPath} (version ${normalizeVersion(version)}, pub ${derivedPubHex})`);
}

function runVerify(flags) {
  const filePath = flags.file;
  const sigPath = flags.sig;
  const version = flags.version;

  if (!filePath || !sigPath || !version) {
    throw new Error('verify requires --file <path> --sig <sig-path> --version <semver>.');
  }

  const keys =
    typeof flags.pub === 'string'
      ? parsePublicKeyHexList(flags.pub)
      : collectConfiguredPublicKeys(
          process.env.PACKING_CAM_UPDATE_PUBLIC_KEY,
          process.env.PACKING_CAM_UPDATE_BACKUP_PUBLIC_KEY,
        );
  if (keys.length === 0) {
    throw new Error('Public key must be provided via --pub or PACKING_CAM_UPDATE_PUBLIC_KEY.');
  }

  const rawSumsBytes = fs.readFileSync(filePath);
  const sigText = fs.readFileSync(sigPath, 'utf8');
  const valid = verifyManifestBytesAny(version, rawSumsBytes, sigText, keys);
  if (!valid) {
    console.error(`Signature verification FAILED for ${filePath} (version ${normalizeVersion(version)}).`);
    process.exitCode = 1;
    return;
  }

  console.log(`Signature verified OK for ${filePath} (version ${normalizeVersion(version)}).`);
}

function main() {
  const { command, flags } = parseCliArgs(process.argv.slice(2));
  if (command === 'help' || flags.help) {
    printUsage();
    return;
  }
  if (command === 'generate') {
    runGenerate(flags);
    return;
  }
  if (command === 'sign') {
    runSign(flags);
    return;
  }
  if (command === 'verify') {
    runVerify(flags);
    return;
  }
  throw new Error(`Unknown command: ${command}`);
}

const isDirectRun =
  Boolean(process.argv[1]) &&
  path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));

if (isDirectRun) {
  try {
    main();
  } catch (err) {
    console.error(err instanceof Error ? err.message : String(err));
    process.exitCode = 1;
  }
}

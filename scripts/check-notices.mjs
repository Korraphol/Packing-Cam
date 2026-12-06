#!/usr/bin/env node

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const CRITICAL_CRYPTO_CRATES = [
  'ed25519-dalek',
  'ed25519',
  'curve25519-dalek',
  'signature',
  'subtle',
  'fiat-crypto',
  'sha2',
];

/**
 * Parse third-party `(name, version)` entries from `src-tauri/Cargo.lock`,
 * excluding the root `packing-cam` package.
 */
export function parseCargoLock(cargoLockText) {
  const packages = [];
  const blocks = String(cargoLockText).split(/\r?\n\[\[package\]\]\r?\n/).slice(1);
  for (const block of blocks) {
    const nameMatch = block.match(/^name\s*=\s*"([^"]+)"/m);
    const versionMatch = block.match(/^version\s*=\s*"([^"]+)"/m);
    if (!nameMatch || !versionMatch) {
      continue;
    }
    const name = nameMatch[1].trim();
    const version = versionMatch[1].trim();
    if (name === 'packing-cam') {
      continue;
    }
    packages.push({ name, version });
  }
  return packages;
}

/**
 * Parse direct crate names from `src-tauri/Cargo.toml` dependency sections.
 */
export function parseCargoTomlDirectDeps(cargoTomlText) {
  const deps = new Set();
  let inDepSection = false;
  for (const rawLine of String(cargoTomlText).split(/\r?\n/)) {
    const line = rawLine.replace(/#.*$/, '').trim();
    if (!line) {
      continue;
    }
    if (line.startsWith('[')) {
      inDepSection =
        /^\[(dependencies|build-dependencies|dev-dependencies)\]$/.test(line) ||
        /^\[target\.[^\]]+\.(dependencies|build-dependencies|dev-dependencies)\]$/.test(line);
      continue;
    }
    if (!inDepSection) {
      continue;
    }
    const eqIdx = line.indexOf('=');
    if (eqIdx === -1) {
      continue;
    }
    const key = line.slice(0, eqIdx).trim().replace(/^["']|["']$/g, '');
    if (key) {
      deps.add(key);
    }
  }
  return [...deps];
}

/**
 * Parse direct npm dependency names from `package.json`.
 */
export function parsePackageJsonDirectDeps(packageJsonText) {
  const parsed = JSON.parse(packageJsonText);
  return [
    ...Object.keys(parsed.dependencies ?? {}),
    ...Object.keys(parsed.devDependencies ?? {}),
  ];
}

/**
 * Parse deduplicated `(name, version, license)` npm packages from `package-lock.json`.
 */
export function parsePackageLock(packageLockText) {
  const parsed = JSON.parse(packageLockText);
  const packages = [];
  const seen = new Set();
  for (const [pkgPath, info] of Object.entries(parsed.packages ?? {})) {
    if (!pkgPath || !info || typeof info.version !== 'string') {
      continue;
    }
    const parts = pkgPath.split('node_modules/');
    const name = parts[parts.length - 1];
    const key = `${name}@${info.version}`;
    if (seen.has(key)) {
      continue;
    }
    seen.add(key);
    packages.push({
      name,
      version: info.version,
      license: info.license ?? '',
      dev: Boolean(info.dev),
    });
  }
  return packages;
}

/**
 * Parse Rust and npm markdown tables from `THIRD_PARTY_NOTICES.md`.
 */
export function parseNoticesMarkdown(noticesText) {
  const rust = [];
  const npm = [];
  let section = null;

  for (const rawLine of String(noticesText).split(/\r?\n/)) {
    const line = rawLine.trim();
    if (line.startsWith('## ')) {
      if (/^##\s+Rust crates/i.test(line)) {
        section = 'rust';
      } else if (/^##\s+npm packages/i.test(line)) {
        section = 'npm';
      } else {
        section = null;
      }
      continue;
    }
    if (!section || !line.startsWith('|')) {
      continue;
    }
    const cells = line
      .split('|')
      .slice(1, -1)
      .map((c) => c.trim());
    if (cells.length < 3) {
      continue;
    }
    const [name, version, license] = cells;
    if (
      !name ||
      name === 'Crate' ||
      name === 'Package' ||
      /^-+$/.test(name) ||
      /^-+$/.test(version)
    ) {
      continue;
    }
    if (section === 'rust') {
      rust.push({ name, version, license });
    } else if (section === 'npm') {
      npm.push({ name, version, license });
    }
  }

  return { rust, npm };
}

/**
 * Verify `THIRD_PARTY_NOTICES.md` matches `Cargo.lock`, `Cargo.toml`,
 * `package.json`, `package-lock.json`, and required legal notices.
 *
 * Returns `{ ok, errors, counts }`.
 */
export function verifyNoticesSync({
  cargoLockText,
  cargoTomlText,
  packageJsonText,
  packageLockText,
  noticesText,
}) {
  const errors = [];

  const lockCrates = parseCargoLock(cargoLockText);
  const directCrates = parseCargoTomlDirectDeps(cargoTomlText);
  const directNpm = parsePackageJsonDirectDeps(packageJsonText);
  const lockNpm = parsePackageLock(packageLockText);
  const notices = parseNoticesMarkdown(noticesText);

  const lockCrateKeys = new Set(lockCrates.map((p) => `${p.name}@${p.version}`));
  const noticeCrateKeys = new Set();
  const noticeCrateNames = new Set();
  for (const row of notices.rust) {
    const key = `${row.name}@${row.version}`;
    noticeCrateKeys.add(key);
    noticeCrateNames.add(row.name);
    if (!row.license || row.license === 'UNKNOWN' || row.license === '-') {
      errors.push(`Rust crate ${key} is missing a license in THIRD_PARTY_NOTICES.md`);
    }
    if (!lockCrateKeys.has(key)) {
      errors.push(`Stale Rust crate in THIRD_PARTY_NOTICES.md not found in Cargo.lock: ${key}`);
    }
  }

  for (const pkg of lockCrates) {
    const key = `${pkg.name}@${pkg.version}`;
    if (!noticeCrateKeys.has(key)) {
      errors.push(`Missing Rust crate from THIRD_PARTY_NOTICES.md: ${key}`);
    }
  }

  for (const crateName of [...directCrates, ...CRITICAL_CRYPTO_CRATES]) {
    if (!noticeCrateNames.has(crateName)) {
      errors.push(`Required Rust crate missing from THIRD_PARTY_NOTICES.md: ${crateName}`);
    }
  }

  const lockNpmKeys = new Set(lockNpm.map((p) => `${p.name}@${p.version}`));
  const noticeNpmKeys = new Set();
  const noticeNpmNames = new Set();
  for (const row of notices.npm) {
    const key = `${row.name}@${row.version}`;
    noticeNpmKeys.add(key);
    noticeNpmNames.add(row.name);
    if (!row.license || row.license === 'UNKNOWN' || row.license === '-') {
      errors.push(`npm package ${key} is missing a license in THIRD_PARTY_NOTICES.md`);
    }
    if (!lockNpmKeys.has(key)) {
      errors.push(`Stale npm package in THIRD_PARTY_NOTICES.md not found in package-lock.json: ${key}`);
    }
  }

  for (const pkg of lockNpm) {
    const key = `${pkg.name}@${pkg.version}`;
    if (!noticeNpmKeys.has(key)) {
      errors.push(`Missing npm package from THIRD_PARTY_NOTICES.md: ${key}`);
    }
  }

  for (const pkgName of directNpm) {
    if (!noticeNpmNames.has(pkgName)) {
      errors.push(`Direct package.json dependency missing from THIRD_PARTY_NOTICES.md: ${pkgName}`);
    }
  }

  if (!/LGPL-2\.1-or-later/i.test(noticesText) || !/Written Offer/i.test(noticesText)) {
    errors.push('THIRD_PARTY_NOTICES.md must include FFmpeg LGPL-2.1-or-later and Written Offer notice');
  }
  if (!/Independent JPEG Group/i.test(noticesText)) {
    errors.push('THIRD_PARTY_NOTICES.md must include the Independent JPEG Group (IJG) notice');
  }

  return {
    ok: errors.length === 0,
    errors,
    counts: {
      cargoLockCrates: lockCrates.length,
      noticeCrates: notices.rust.length,
      packageLockNpm: lockNpm.length,
      noticeNpm: notices.npm.length,
    },
  };
}

export function checkRepoNotices(repoRoot = process.cwd()) {
  const cargoLockText = fs.readFileSync(path.join(repoRoot, 'src-tauri/Cargo.lock'), 'utf8');
  const cargoTomlText = fs.readFileSync(path.join(repoRoot, 'src-tauri/Cargo.toml'), 'utf8');
  const packageJsonText = fs.readFileSync(path.join(repoRoot, 'package.json'), 'utf8');
  const packageLockText = fs.readFileSync(path.join(repoRoot, 'package-lock.json'), 'utf8');
  const noticesText = fs.readFileSync(path.join(repoRoot, 'THIRD_PARTY_NOTICES.md'), 'utf8');

  return verifyNoticesSync({
    cargoLockText,
    cargoTomlText,
    packageJsonText,
    packageLockText,
    noticesText,
  });
}

const isDirectRun =
  Boolean(process.argv[1]) &&
  path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url));

if (isDirectRun) {
  const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const result = checkRepoNotices(repoRoot);
  if (!result.ok) {
    console.error(`THIRD_PARTY_NOTICES.md is out of sync (${result.errors.length} issue(s)):`);
    for (const err of result.errors.slice(0, 30)) {
      console.error(`  - ${err}`);
    }
    if (result.errors.length > 30) {
      console.error(`  ... and ${result.errors.length - 30} more`);
    }
    process.exitCode = 1;
  } else {
    console.log(
      `OK: THIRD_PARTY_NOTICES.md matches ${result.counts.cargoLockCrates} Cargo.lock crates and ${result.counts.packageLockNpm} package-lock.json packages.`,
    );
  }
}

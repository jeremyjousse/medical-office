import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, it } from 'node:test';

import {
  bumpWorkspaceVersions,
  updateCargoLock,
  updatePackageJson,
  updateWorkspaceCargoToml,
  validateSemver,
} from './bump-cargo-version.mjs';

function withTempDir(fn) {
  const dir = mkdtempSync(join(tmpdir(), 'bump-cargo-version-'));
  try {
    return fn(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

describe('bump-cargo-version', () => {
  it('validates semver strings strictly', () => {
    assert.equal(validateSemver('0.9.1'), '0.9.1');
    assert.equal(validateSemver('1.2.3-beta.1'), '1.2.3-beta.1');
    assert.throws(() => validateSemver('v0.9.1'), /Invalid semver/);
    assert.throws(() => validateSemver(''), /Invalid semver/);
    assert.throws(() => validateSemver('0.9'), /Invalid semver/);
  });

  it('updates package.json, Cargo.toml, and Cargo.lock idempotently', () => {
    withTempDir((dir) => {
      const pkgPath = join(dir, 'package.json');
      const cargoTomlPath = join(dir, 'Cargo.toml');
      const cargoLockPath = join(dir, 'Cargo.lock');

      writeFileSync(pkgPath, '{\n  "name": "medical-office",\n  "version": "0.9.0"\n}\n');
      writeFileSync(
        cargoTomlPath,
        '[workspace]\nmembers = ["src-tauri"]\n\n[workspace.package]\ndescription = "App"\nversion = "0.9.0"\nedition = "2021"\n\n[profile.release]\nopt-level = 3\n',
      );
      writeFileSync(
        cargoLockPath,
        '[[package]]\nname = "anyhow"\nversion = "1.0.0"\n\n[[package]]\nname = "medical-office"\nversion = "0.9.0"\n',
      );

      const first = bumpWorkspaceVersions({ version: '0.10.0', rootDir: dir });
      assert.deepEqual(first, { packageJson: true, cargoToml: true, cargoLock: true });

      assert.equal(JSON.parse(readFileSync(pkgPath, 'utf8')).version, '0.10.0');
      assert.match(readFileSync(cargoTomlPath, 'utf8'), /version = "0\.10\.0"/);
      assert.match(
        readFileSync(cargoLockPath, 'utf8'),
        /name = "medical-office"\nversion = "0\.10\.0"/,
      );
      assert.match(readFileSync(cargoLockPath, 'utf8'), /name = "anyhow"\nversion = "1\.0\.0"/);

      const second = bumpWorkspaceVersions({ version: '0.10.0', rootDir: dir });
      assert.deepEqual(second, { packageJson: false, cargoToml: false, cargoLock: false });
    });
  });

  it('throws descriptive errors when expected sections are missing', () => {
    withTempDir((dir) => {
      const pkgPath = join(dir, 'package.json');
      const cargoTomlPath = join(dir, 'Cargo.toml');
      const cargoLockPath = join(dir, 'Cargo.lock');

      writeFileSync(pkgPath, '{"name": "medical-office"}\n');
      writeFileSync(cargoTomlPath, '[workspace]\nmembers = ["src-tauri"]\n');
      writeFileSync(cargoLockPath, '[[package]]\nname = "other"\nversion = "1.0.0"\n');

      assert.throws(() => updatePackageJson(pkgPath, '0.9.1'), /top-level string "version"/);
      assert.throws(
        () => updateWorkspaceCargoToml(cargoTomlPath, '0.9.1'),
        /\[workspace\.package\] version/,
      );
      assert.throws(
        () => updateCargoLock(cargoLockPath, 'medical-office', '0.9.1'),
        /\[\[package\]\] medical-office version/,
      );
    });
  });
});

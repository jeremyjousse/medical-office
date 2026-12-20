import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, it } from 'node:test';

import {
  extractChangelogNotes,
  formatUpdaterArchiveName,
  injectReleaseNotes,
  normalizeAssetName,
  packageReleaseAssets,
} from './package-release-assets.mjs';

function withTempDir(fn) {
  const dir = mkdtempSync(join(tmpdir(), 'package-release-assets-'));
  try {
    return fn(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

describe('package-release-assets', () => {
  it('normalizes spaces and formats universal updater archive names', () => {
    assert.equal(
      normalizeAssetName('Medical Office_0.9.1_universal.dmg'),
      'Medical.Office_0.9.1_universal.dmg',
    );
    assert.equal(
      formatUpdaterArchiveName('Medical Office.app.tar.gz', '0.9.1'),
      'Medical.Office_0.9.1_universal.app.tar.gz',
    );
    assert.equal(
      formatUpdaterArchiveName('Medical Office_0.9.1_universal.app.tar.gz', '0.9.1'),
      'Medical.Office_0.9.1_universal.app.tar.gz',
    );
  });

  it('packages dmg, tar.gz, sig, and latest.json with all macOS platform keys', () => {
    withTempDir((dir) => {
      const bundleDir = join(dir, 'bundle');
      const dmgDir = join(bundleDir, 'dmg');
      const macosDir = join(bundleDir, 'macos');
      const outDir = join(dir, 'release-artifacts');

      mkdirSync(dmgDir, { recursive: true });
      mkdirSync(macosDir, { recursive: true });

      writeFileSync(join(dmgDir, 'Medical Office_0.9.1_universal.dmg'), 'dmg-bytes');
      writeFileSync(join(macosDir, 'Medical Office.app.tar.gz'), 'tar-bytes');
      writeFileSync(join(macosDir, 'Medical Office.app.tar.gz.sig'), 'signed-sig-payload\n');

      const result = packageReleaseAssets({
        version: '0.9.1',
        tag: '0.9.1',
        repo: 'jeremyjousse/medical-office',
        bundleDir,
        outDir,
        pubDate: '2026-12-20T12:00:00.000Z',
      });

      assert.equal(existsSync(join(outDir, 'Medical.Office_0.9.1_universal.dmg')), true);
      assert.equal(existsSync(join(outDir, 'Medical.Office_0.9.1_universal.app.tar.gz')), true);
      assert.equal(existsSync(join(outDir, 'Medical.Office_0.9.1_universal.app.tar.gz.sig')), true);
      assert.equal(existsSync(result.manifest), true);

      const manifest = JSON.parse(readFileSync(result.manifest, 'utf8'));
      assert.equal(manifest.version, '0.9.1');
      assert.equal(manifest.notes, '');
      assert.equal(manifest.pub_date, '2026-12-20T12:00:00.000Z');
      assert.deepEqual(Object.keys(manifest.platforms), [
        'darwin-aarch64',
        'darwin-x86_64',
        'darwin-universal',
        'darwin-aarch64-app',
        'darwin-x86_64-app',
        'darwin-universal-app',
      ]);
      assert.deepEqual(manifest.platforms['darwin-aarch64'], {
        signature: 'signed-sig-payload',
        url: 'https://github.com/jeremyjousse/medical-office/releases/download/0.9.1/Medical.Office_0.9.1_universal.app.tar.gz',
      });
    });
  });

  it('extracts release notes from CHANGELOG.md and injects them into latest.json', () => {
    const changelog = [
      '# [0.10.0](https://example.com/0.9.0...0.10.0) (2026-12-21)',
      '',
      '### Features',
      '',
      '* **ci:** optimize build speed with `"quoted"` & `backtick` notes',
      '',
      '## [0.9.0](https://example.com/0.8.0...0.9.0) (2026-12-20)',
      '',
      '### Bug Fixes',
      '',
      '* old fix',
      '',
    ].join('\n');

    const extracted = extractChangelogNotes(changelog, '0.10.0');
    assert.equal(
      extracted,
      '### Features\n\n* **ci:** optimize build speed with `"quoted"` & `backtick` notes',
    );
    assert.equal(extractChangelogNotes(changelog, 'v0.9.0'), '### Bug Fixes\n\n* old fix');
    assert.equal(extractChangelogNotes(changelog, '9.9.9'), '');

    withTempDir((dir) => {
      const changelogPath = join(dir, 'CHANGELOG.md');
      const manifestPath = join(dir, 'latest.json');
      writeFileSync(changelogPath, changelog);
      writeFileSync(manifestPath, JSON.stringify({ version: '0.10.0', notes: '' }));

      const updated = injectReleaseNotes({
        manifestPath,
        changelogPath,
        version: '0.10.0',
      });
      assert.equal(updated.notes, extracted);
      assert.equal(JSON.parse(readFileSync(manifestPath, 'utf8')).notes, extracted);
    });
  });

  it('fails loudly when required bundle artifacts or signatures are missing', () => {
    withTempDir((dir) => {
      const bundleDir = join(dir, 'bundle');
      mkdirSync(join(bundleDir, 'dmg'), { recursive: true });
      mkdirSync(join(bundleDir, 'macos'), { recursive: true });
      writeFileSync(join(bundleDir, 'dmg', 'Medical Office_0.9.1_universal.dmg'), 'dmg');
      writeFileSync(join(bundleDir, 'macos', 'Medical Office.app.tar.gz'), 'tar');

      assert.throws(
        () =>
          packageReleaseAssets({
            version: '0.9.1',
            repo: 'jeremyjousse/medical-office',
            bundleDir,
            outDir: join(dir, 'out'),
          }),
        /Missing updater signature file/,
      );
    });
  });
});

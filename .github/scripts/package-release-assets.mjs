import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  realpathSync,
  writeFileSync,
} from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const SEMVER_RE = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;
const REPO_RE = /^[^/\s]+\/[^/\s]+$/;

const PLATFORM_KEYS = [
  'darwin-aarch64',
  'darwin-x86_64',
  'darwin-universal',
  'darwin-aarch64-app',
  'darwin-x86_64-app',
  'darwin-universal-app',
];

function findSingleFile(dirPath, suffix, label) {
  if (!existsSync(dirPath)) {
    throw new Error(`Missing ${label} directory: ${dirPath}`);
  }
  const matches = readdirSync(dirPath, { withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name.endsWith(suffix))
    .map((entry) => entry.name)
    .toSorted();

  if (matches.length !== 1) {
    throw new Error(
      `Expected exactly 1 ${label} (*${suffix}) in ${dirPath}, found ${matches.length}`,
    );
  }
  return matches[0];
}

export function normalizeAssetName(fileName) {
  return fileName.replace(/\s+/g, '.');
}

export function formatUpdaterArchiveName(sourceFileName, version) {
  const normalized = normalizeAssetName(sourceFileName);
  if (normalized.includes(`_${version}_`)) {
    return normalized;
  }
  if (!normalized.endsWith('.app.tar.gz')) {
    throw new Error(`Expected .app.tar.gz archive name, got: ${sourceFileName}`);
  }
  const stem = normalized.slice(0, -'.app.tar.gz'.length);
  return `${stem}_${version}_universal.app.tar.gz`;
}

export function extractChangelogNotes(changelogContent, rawVersion) {
  const cleanVersion = rawVersion.replace(/^v/, '');
  const escaped = cleanVersion.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const lines = changelogContent.split(/\r?\n/);

  const startRe = new RegExp(`^#{1,2}\\s+\\[?v?${escaped}\\]?(?:\\(|\\s|$)`);
  const nextReleaseRe = /^#{1,2}\s+\[?v?\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?\]?(?:\(|\s|$)/;

  const startIdx = lines.findIndex((line) => startRe.test(line));
  if (startIdx === -1) {
    return '';
  }

  let endIdx = lines.length;
  for (let i = startIdx + 1; i < lines.length; i += 1) {
    if (nextReleaseRe.test(lines[i])) {
      endIdx = i;
      break;
    }
  }

  return lines
    .slice(startIdx + 1, endIdx)
    .join('\n')
    .trim();
}

export function packageReleaseAssets({
  version,
  tag = version,
  repo,
  bundleDir,
  outDir,
  changelogPath,
  pubDate = new Date().toISOString(),
}) {
  if (!SEMVER_RE.test(version)) {
    throw new Error(`Invalid semver version: ${version}`);
  }
  if (!tag || typeof tag !== 'string') {
    throw new Error('Release tag is required');
  }
  if (!REPO_RE.test(repo)) {
    throw new Error(`Invalid repository slug (expected owner/repo): ${repo}`);
  }

  const dmgDir = join(bundleDir, 'dmg');
  const macosDir = join(bundleDir, 'macos');

  const dmgName = findSingleFile(dmgDir, '.dmg', 'DMG bundle');
  const tarGzName = findSingleFile(macosDir, '.app.tar.gz', 'updater archive');
  const expectedSigName = `${tarGzName}.sig`;
  const sigPath = join(macosDir, expectedSigName);
  if (!existsSync(sigPath)) {
    throw new Error(`Missing updater signature file: ${sigPath}`);
  }

  const signature = readFileSync(sigPath, 'utf8').trim();
  if (!signature) {
    throw new Error(`Empty updater signature file: ${sigPath}`);
  }

  const dmgOutName = normalizeAssetName(dmgName);
  const tarGzOutName = formatUpdaterArchiveName(tarGzName, version);
  const sigOutName = `${tarGzOutName}.sig`;

  mkdirSync(outDir, { recursive: true });
  copyFileSync(join(dmgDir, dmgName), join(outDir, dmgOutName));
  copyFileSync(join(macosDir, tarGzName), join(outDir, tarGzOutName));
  copyFileSync(sigPath, join(outDir, sigOutName));

  const notes =
    changelogPath && existsSync(changelogPath)
      ? extractChangelogNotes(readFileSync(changelogPath, 'utf8'), version)
      : '';

  const downloadUrl = `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(tarGzOutName)}`;
  const platforms = Object.fromEntries(
    PLATFORM_KEYS.map((platform) => [platform, { signature, url: downloadUrl }]),
  );

  const manifest = {
    version,
    notes,
    pub_date: pubDate,
    platforms,
  };

  const manifestPath = join(outDir, 'latest.json');
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`, 'utf8');

  return {
    dmg: join(outDir, dmgOutName),
    archive: join(outDir, tarGzOutName),
    signature: join(outDir, sigOutName),
    manifest: manifestPath,
    manifestData: manifest,
  };
}

export function injectReleaseNotes({ manifestPath, changelogPath, version, notes }) {
  if (!existsSync(manifestPath)) {
    throw new Error(`Missing updater manifest: ${manifestPath}`);
  }

  const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
  let resolvedNotes = typeof notes === 'string' ? notes : '';
  if (!notes && changelogPath && existsSync(changelogPath)) {
    resolvedNotes = extractChangelogNotes(readFileSync(changelogPath, 'utf8'), version);
  }

  manifest.notes = resolvedNotes;
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`, 'utf8');
  return manifest;
}

function parseCliArgs(argv) {
  const [first, ...rest] = argv;
  const command = first === 'package' || first === 'inject-notes' ? first : 'package';
  const args = first === 'package' || first === 'inject-notes' ? rest : argv;
  const options = {};

  for (let i = 0; i < args.length; i += 1) {
    const key = args[i];
    if (!key.startsWith('--')) {
      throw new Error(`Unexpected positional argument: ${key}`);
    }
    const value = args[i + 1];
    if (value === undefined || value.startsWith('--')) {
      throw new Error(`Missing value for ${key}`);
    }
    options[key.slice(2)] = value;
    i += 1;
  }

  return { command, options };
}

function isMainModule() {
  if (!process.argv[1]) {
    return false;
  }
  return pathToFileURL(realpathSync(process.argv[1])).href === import.meta.url;
}

if (isMainModule()) {
  try {
    const { command, options } = parseCliArgs(process.argv.slice(2));
    if (command === 'inject-notes') {
      if (!options.version) {
        throw new Error('Missing required --version flag');
      }
      injectReleaseNotes({
        manifestPath: resolve(options.manifest ?? 'release-artifacts/latest.json'),
        changelogPath: resolve(options.changelog ?? 'CHANGELOG.md'),
        version: options.version,
        notes: options.notes,
      });
    } else {
      if (!options.version || !options.repo) {
        throw new Error(
          'Usage: package-release-assets.mjs package --version <v> --repo <owner/repo>',
        );
      }
      packageReleaseAssets({
        version: options.version,
        tag: options.tag ?? options.version,
        repo: options.repo,
        bundleDir: resolve(
          options['bundle-dir'] ?? 'src-tauri/target/universal-apple-darwin/release/bundle',
        ),
        outDir: resolve(options['out-dir'] ?? 'release-artifacts'),
        changelogPath: options.changelog ? resolve(options.changelog) : undefined,
        pubDate: options['pub-date'],
      });
    }
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  }
}

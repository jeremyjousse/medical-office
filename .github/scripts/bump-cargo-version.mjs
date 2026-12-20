import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const SEMVER_RE = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;
const WORKSPACE_VERSION_RE =
  /(\[workspace\.package\](?:\r?\n(?!\[)[^\r\n]*)*?\r?\nversion\s*=\s*")([^"]+)(")/;

export function validateSemver(rawVersion) {
  if (typeof rawVersion !== 'string' || !SEMVER_RE.test(rawVersion)) {
    throw new Error(`Invalid semver version: ${rawVersion ?? '<missing>'}`);
  }
  return rawVersion;
}

export function updatePackageJson(filePath, nextVersion) {
  validateSemver(nextVersion);
  const content = readFileSync(filePath, 'utf8');
  const pkg = JSON.parse(content);
  if (typeof pkg.version !== 'string') {
    throw new Error(`Could not find top-level string "version" in ${filePath}`);
  }
  if (pkg.version === nextVersion) {
    return false;
  }
  pkg.version = nextVersion;
  writeFileSync(filePath, `${JSON.stringify(pkg, null, 2)}\n`, 'utf8');
  return true;
}

export function updateWorkspaceCargoToml(filePath, nextVersion) {
  validateSemver(nextVersion);
  const content = readFileSync(filePath, 'utf8');
  const match = WORKSPACE_VERSION_RE.exec(content);
  if (!match) {
    throw new Error(`Could not find [workspace.package] version in ${filePath}`);
  }
  if (match[2] === nextVersion) {
    return false;
  }
  const updated = content.replace(WORKSPACE_VERSION_RE, `$1${nextVersion}$3`);
  writeFileSync(filePath, updated, 'utf8');
  return true;
}

export function updateCargoLock(filePath, packageName, nextVersion) {
  validateSemver(nextVersion);
  const content = readFileSync(filePath, 'utf8');
  const escapedName = packageName.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const lockPattern = new RegExp(
    `(\\[\\[package\\]\\]\\r?\\nname = "${escapedName}"\\r?\\nversion = ")([^"]+)(")`,
  );
  const match = lockPattern.exec(content);
  if (!match) {
    throw new Error(`Could not find [[package]] ${packageName} version in ${filePath}`);
  }
  if (match[2] === nextVersion) {
    return false;
  }
  const updated = content.replace(lockPattern, `$1${nextVersion}$3`);
  writeFileSync(filePath, updated, 'utf8');
  return true;
}

export function bumpWorkspaceVersions({
  version,
  rootDir = process.cwd(),
  packageName = 'medical-office',
}) {
  const nextVersion = validateSemver(version);
  return {
    packageJson: updatePackageJson(join(rootDir, 'package.json'), nextVersion),
    cargoToml: updateWorkspaceCargoToml(join(rootDir, 'Cargo.toml'), nextVersion),
    cargoLock: updateCargoLock(join(rootDir, 'Cargo.lock'), packageName, nextVersion),
  };
}

function parseArgs(argv) {
  let version = null;
  let rootDir = process.cwd();

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--dir') {
      const value = argv[i + 1];
      if (!value) {
        throw new Error('Missing value for --dir');
      }
      rootDir = resolve(value);
      i += 1;
    } else if (!arg.startsWith('-') && version === null) {
      version = arg;
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }

  if (!version) {
    throw new Error('Usage: node bump-cargo-version.mjs <version> [--dir <path>]');
  }

  return { version, rootDir };
}

function isMainModule() {
  if (!process.argv[1]) {
    return false;
  }
  return pathToFileURL(realpathSync(process.argv[1])).href === import.meta.url;
}

if (isMainModule()) {
  try {
    const { version, rootDir } = parseArgs(process.argv.slice(2));
    bumpWorkspaceVersions({ version, rootDir });
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  }
}

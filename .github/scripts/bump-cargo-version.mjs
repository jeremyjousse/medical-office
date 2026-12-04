import { readFileSync, writeFileSync } from 'node:fs';

const version = process.argv[2];
if (!version || !/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)) {
  console.error(`Invalid version argument: ${version ?? '<missing>'}`);
  process.exit(1);
}

function updateWorkspaceCargoToml(filePath, nextVersion) {
  const content = readFileSync(filePath, 'utf8');
  const sectionPattern =
    /(\[workspace\.package\](?:\r?\n(?!\[)[^\r\n]*)*?\r?\nversion\s*=\s*")([^"]+)(")/;
  if (!sectionPattern.test(content)) {
    throw new Error(`Could not find [workspace.package] version in ${filePath}`);
  }
  const updated = content.replace(sectionPattern, `$1${nextVersion}$3`);
  writeFileSync(filePath, updated, 'utf8');
}

function updateCargoLock(filePath, packageName, nextVersion) {
  const content = readFileSync(filePath, 'utf8');
  const lockPattern = new RegExp(
    `(\\[\\[package\\]\\]\\r?\\nname = "${packageName}"\\r?\\nversion = ")([^"]+)(")`,
  );
  if (!lockPattern.test(content)) {
    throw new Error(`Could not find [[package]] ${packageName} version in ${filePath}`);
  }
  const updated = content.replace(lockPattern, `$1${nextVersion}$3`);
  writeFileSync(filePath, updated, 'utf8');
}

updateWorkspaceCargoToml('Cargo.toml', version);
updateCargoLock('Cargo.lock', 'medical-office', version);

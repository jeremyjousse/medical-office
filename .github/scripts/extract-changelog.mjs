import { readFileSync } from 'node:fs';

const rawTag = process.argv[2];
const changelogPath = process.argv[3] ?? 'CHANGELOG.md';
if (!rawTag) {
  console.error('Usage: node extract-changelog.mjs <tag> [changelog-path]');
  process.exit(1);
}

const version = rawTag.replace(/^v/, '').replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const content = readFileSync(changelogPath, 'utf8');
const lines = content.split(/\r?\n/);

const startRe = new RegExp(`^#{1,2}\\s+\\[?v?${version}\\]?(?:\\(|\\s|$)`);
const nextReleaseRe = /^#{1,2}\s+\[?v?\d+\.\d+\.\d+/;

const startIdx = lines.findIndex((line) => startRe.test(line));
if (startIdx === -1) {
  process.exit(0);
}

let endIdx = lines.length;
for (let i = startIdx + 1; i < lines.length; i += 1) {
  if (nextReleaseRe.test(lines[i])) {
    endIdx = i;
    break;
  }
}

const section = lines
  .slice(startIdx + 1, endIdx)
  .join('\n')
  .trim();
if (section.length > 0) {
  process.stdout.write(`${section}\n`);
}

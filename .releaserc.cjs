module.exports = {
  branches: ['main'],
  repositoryUrl: 'https://github.com/jeremyjousse/medical-office.git',
  tagFormat: '${version}',
  plugins: [
    '@semantic-release/commit-analyzer',
    '@semantic-release/release-notes-generator',
    '@semantic-release/changelog',
    ['@semantic-release/npm', { npmPublish: false }],
    [
      '@semantic-release/exec',
      {
        prepareCmd:
          'echo "NEXT_RELEASE=${nextRelease.version}" >> $GITHUB_ENV && tomato set workspace.package.version ${nextRelease.version} Cargo.toml && cargo update --workspace --offline',
        publishCmd:
          'echo "released=true" >> $GITHUB_OUTPUT && echo "release_tag=${nextRelease.gitTag}" >> $GITHUB_OUTPUT && echo "release_version=${nextRelease.version}" >> $GITHUB_OUTPUT',
      },
    ],
    [
      '@semantic-release/git',
      {
        assets: [
          'CHANGELOG.md',
          'package.json',
          'pnpm-lock.yaml',
          'Cargo.lock',
          'Cargo.toml',
          'src-tauri/Cargo.toml',
        ],
        message: 'chore(release): ${nextRelease.version} [skip ci]',
      },
    ],
    '@semantic-release/github',
  ],
};

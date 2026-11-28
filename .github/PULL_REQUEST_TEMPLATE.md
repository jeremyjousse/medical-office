# Pull Request

## Changes

## Kind of changes

- [ ] Bugfix
- [ ] Feature
- [ ] Code style update (formatting, local variables)
- [ ] Refactoring (no functional changes, no API changes)
- [ ] Build related changes
- [ ] CI related changes
- [ ] Documentation content changes
- [ ] Tests
- [ ] Other

## Architecture & Verification

- [ ] `rtk mise run verify` passes locally (`format:check`, `lint`, `check`, `test`)
- [ ] Frontend views/components route all Tauri IPC & file dialogs through `src/lib/api.ts` (zero `any`, EN/FR `src/lib/i18n.ts` updated)
- [ ] Rust commands scope queries by `user_id` (`require_active_context`), bind SQL parameters, and wrap multi-step mutations in SQLite transactions
- [ ] Living docs (`AGENTS.md`, `README.md`, `docs/*.md`) updated if architecture, tasks, schema, or IPC contracts changed

## Issue link

Closes #

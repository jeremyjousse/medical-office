# RTK — Command Execution & Output Optimization

Prefix shell commands with `rtk` to reduce token consumption by condensing terminal output:
`rtk git status`, `rtk mise run verify`, `rtk cargo test --workspace`, `rtk pnpm check`, `rtk rg <pattern>`.

Keep the prefix inside chains: `rtk git add . && rtk git status`. Commands RTK has no filter for run as-is, so the prefix is always safe.

## Command Output

Command output is condensed to save tokens, keeping every signal and dropping costly noise. Treat it as the complete result: run commands normally, and batch related commands into one call to avoid extra turns. Truncated results state their recovery path in their own output. Re-run a command as `rtk proxy <cmd>` only when its result is unusable: empty when output was clearly expected, contradicting its exit code, or garbled.

## Medical Office Workflows & Filter Routing

The repository includes project-local filters configured in `.rtk/filters.toml`.

### Unified Task Runner (`mise`)
- `rtk mise run verify` — Run formatting, lint, typecheck, and Rust tests
- `rtk mise run format:check` / `rtk mise run format` — Check or apply `oxfmt` and `cargo fmt`
- `rtk mise run lint` — Run `oxlint` and `cargo clippy`
- `rtk mise run check` — Run `svelte-check` and `cargo check`
- `rtk mise run test` — Run `cargo nextest run --workspace`

### Frontend
- **Typecheck**: `rtk pnpm check` (condenses `svelte-check` diagnostics)
- **Lint**: `rtk pnpm lint` (condenses `oxlint --deny-warnings`)
- **Format**: `rtk pnpm format:check` / `rtk pnpm format`
- **Build**: `rtk pnpm build`
- **Package Management**: `rtk pnpm list`, `rtk pnpm outdated`, `rtk pnpm install`

### Backend & Tauri
- **Tests**: `rtk cargo test --workspace` / `rtk cargo nextest run --workspace`
- **Clippy**: `rtk cargo clippy --workspace --all-targets -- -D warnings`
- **Formatting**: `rtk cargo fmt --check` / `rtk cargo fmt`
- **Typecheck**: `rtk cargo check --workspace`
- **Tauri**: `rtk pnpm tauri dev` / `rtk pnpm tauri build`

### Search & Ripgrep
- **File / Code Search**: `rtk rg <pattern>` (strips unnecessary whitespace, truncates long lines, groups results by file)

### Git & GitHub
- `rtk git status` — compact branch state & staged/unstaged summary
- `rtk git diff` — condensed diff showing only changed lines
- `rtk git log --oneline -10` — compact commit history
- `rtk gh issue view <id>` / `rtk gh pr status` / `rtk gh pr checks` — compact GitHub CLI summaries

## Meta Commands & Troubleshooting
- `rtk gain` / `rtk gain --history` — inspect token savings
- `rtk rewrite "<cmd>"` — test how RTK rewrites a command
- `rtk verify` — verify project-local `.rtk/filters.toml` integrity and inline tests
- `rtk proxy <cmd>` — run a command unfiltered while still tracking usage
- `RTK_DISABLED=1 <cmd>` — bypass RTK proxying for a single execution
